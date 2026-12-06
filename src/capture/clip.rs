//! An isolated copy of the active flight advances on the export clock.

use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP,
};
use windows::core::w;

use crate::camera::Camera;
use crate::deep_field::{self, FieldLayer, Placement, Preview};
use crate::formation_field::FormationField;
use crate::formation_projection::field_layers;
use crate::formation_studio;
use crate::gpu;
use crate::interface::UiRect;
use crate::journey::Journey;
use crate::motion::Motion;
use crate::registry::ExecutionMode;
use crate::render::{ProjectedStar, SoftwareRaster, StudioSky};
use crate::sky::Sky;
use crate::window::{advance_journey, studio_sky_sample_size, studio_sky_viewport};

use super::{Signal, VideoSettings, video::VideoWriter};

pub(crate) struct Flight {
    pub(crate) mode: ExecutionMode,
    pub(crate) camera: Camera,
    pub(crate) journey: Journey,
    pub(crate) catalog: Option<Arc<Sky>>,
    pub(crate) field: Option<FormationField>,
    pub(crate) placement: Option<(Placement, f64)>,
    pub(crate) clock: f64,
    pub(crate) travel_optimization: u8,
    pub(crate) viewport: Viewport,
    pub(crate) scene: Scene,
}

pub(crate) struct Viewport {
    pub(crate) size: [u32; 2],
    pub(crate) controls: Vec<ProjectedStar>,
}

pub(crate) enum Scene {
    Space,
    DeepField {
        panel_right: f32,
        preview: deep_field::Recording,
    },
    Studio {
        viewport: Option<UiRect>,
        recording: Box<formation_studio::Recording>,
    },
}

struct Framing {
    target: [u32; 2],
    size: [u32; 2],
    scale: f32,
    padded: Vec<u32>,
}

impl Framing {
    fn new(target: [u32; 2], source: [u32; 2], preserve: bool) -> Result<Self, String> {
        let [width, height] = target.map(u64::from);
        let [source_width, source_height] = source.map(u64::from);
        if source_width == 0 || source_height == 0 {
            return Err("The recording viewport has no visible pixels.".into());
        }
        let size = if !preserve {
            target
        } else if width * source_height <= height * source_width {
            [
                width as u32,
                (width * source_height / source_width).max(1) as u32,
            ]
        } else {
            [
                (height * source_width / source_height).max(1) as u32,
                height as u32,
            ]
        };
        let scale = (target[0] as f32 / source[0] as f32).min(target[1] as f32 / source[1] as f32);
        let mut padded = Vec::new();
        if size != target {
            let count = width as usize * height as usize;
            padded
                .try_reserve_exact(count)
                .map_err(|error| error.to_string())?;
            padded.resize(count, 0xff00_0000);
        }
        Ok(Self {
            target,
            size,
            scale,
            padded,
        })
    }

    fn frame<'a>(&'a mut self, pixels: &'a [u32]) -> &'a [u32] {
        if self.padded.is_empty() {
            return pixels;
        }
        let [width, height] = self.size.map(|extent| extent as usize);
        let [target_width, target_height] = self.target.map(|extent| extent as usize);
        let left = (target_width - width) / 2;
        let top = (target_height - height) / 2;
        for (row, input) in pixels.chunks_exact(width).enumerate() {
            let start = (top + row) * target_width + left;
            self.padded[start..start + width].copy_from_slice(input);
        }
        &self.padded
    }
}

impl Flight {
    pub(super) fn render(
        self,
        output: &Path,
        settings: VideoSettings,
        signal: &Signal,
    ) -> Result<(), String> {
        self.render_scene(output, settings, signal, true)
    }

    fn render_scene(
        mut self,
        output: &Path,
        settings: VideoSettings,
        signal: &Signal,
        animate_journey: bool,
    ) -> Result<(), String> {
        if signal.cancelled() {
            return Ok(());
        }
        let [output_width, output_height] = settings.size;
        let mut framing = Framing::new(
            settings.size,
            self.viewport.size,
            settings.controls || !matches!(self.scene, Scene::Space),
        )?;
        let size = framing.size;
        let [width, height] = size;
        let mut writer = VideoWriter::new(
            output,
            output_width,
            output_height,
            settings.fps,
            settings.bitrate,
            matches!(self.mode, ExecutionMode::Gpu),
        )?;
        let mut renderer = Frames::new(self.mode, size)?;
        let mut overlay = std::mem::take(&mut self.viewport.controls);
        if settings.controls {
            for particle in &mut overlay {
                particle.center = particle.center.map(|coordinate| coordinate * framing.scale);
                particle.radii = particle.radii.map(|radius| radius * framing.scale);
            }
        } else {
            overlay.clear();
        }
        let mut stars = Vec::new();
        let mut distant = Vec::new();
        let studio_visible = matches!(self.scene, Scene::Studio { .. });
        let studio_rect = match &self.scene {
            Scene::Studio {
                viewport: Some(viewport),
                ..
            } => {
                let [left, top, right, bottom] =
                    [viewport.left, viewport.top, viewport.right, viewport.bottom]
                        .map(|coordinate| coordinate * framing.scale);
                Some(UiRect {
                    left,
                    top,
                    right,
                    bottom,
                })
            }
            _ => None,
        };
        if studio_visible {
            let sample_size = studio_sky_sample_size(size);
            if let Some(custom) = &mut self.field {
                custom.update(&self.camera, size, 0.0);
                if !prepare_volumes(custom, &self.camera, signal)? {
                    return Ok(());
                }
                custom.append_distant(&self.camera, sample_size, &mut distant);
                let layers = field_layers(
                    custom.previews(&self.camera, sample_size),
                    &distant,
                    &mut stars,
                );
                renderer.prepare_studio(sample_size, &stars, Some(&layers))?;
            } else {
                let catalog = self
                    .catalog
                    .as_ref()
                    .ok_or("The recording has no Space environment.")?;
                catalog.project_at(
                    &self.camera,
                    sample_size[0],
                    sample_size[1],
                    &mut stars,
                    Motion::for_travel(self.clock, &self.camera, self.travel_optimization),
                );
                renderer.prepare_studio(sample_size, &stars, None)?;
            }
        } else if animate_journey && !self.journey.is_active() {
            self.journey.toggle(&self.camera);
        }
        let timestep = 1.0 / f64::from(settings.fps);
        #[cfg(test)]
        let mut frame_time = [Duration::ZERO; 3];
        for index in 0..(settings.seconds * settings.fps) {
            if signal.cancelled() {
                return Ok(());
            }
            #[cfg(test)]
            let start = Instant::now();
            let dt = if index == 0 { 0.0 } else { timestep };
            if !studio_visible && dt > 0.0 {
                if animate_journey {
                    let speed = self.field.as_ref().map(FormationField::speed_scale);
                    advance_journey(&mut self.camera, &mut self.journey, speed, dt);
                }
                self.clock += dt;
                if let Some((_, time)) = &mut self.placement {
                    *time += dt;
                }
            }
            let elapsed = f64::from(index) / f64::from(settings.fps);
            let inspected = match &self.scene {
                Scene::Studio { recording, .. } => {
                    studio_rect.and_then(|rect| recording.preview(rect, elapsed))
                }
                Scene::DeepField {
                    panel_right,
                    preview,
                } => preview.preview(size, panel_right * framing.scale, elapsed),
                Scene::Space => None,
            };
            let placed = if !studio_visible && inspected.is_none() {
                self.placement.as_ref().and_then(|(placement, seconds)| {
                    placement.project(&self.camera, size, *seconds)
                })
            } else {
                None
            };
            let mut field = None;
            let mut sky_count = 0;
            stars.clear();
            if let Scene::Studio { recording, .. } = &self.scene {
                if let Some(preview) = &inspected {
                    preview.append_stars(&mut stars);
                }
                if settings.controls
                    && let Some(rect) = studio_rect
                {
                    recording.draw_guides(rect, elapsed, &mut stars);
                }
            } else if let Some(custom) = &mut self.field {
                custom.update(&self.camera, size, dt);
                if !prepare_volumes(custom, &self.camera, signal)? {
                    return Ok(());
                }
                distant.clear();
                custom.append_distant(&self.camera, size, &mut distant);
                let mut previews = custom.previews(&self.camera, size);
                previews.extend(placed.as_ref().copied());
                let layers = field_layers(previews, &distant, &mut stars);
                field = Some(layers);
            } else {
                let sky = self
                    .catalog
                    .as_ref()
                    .ok_or("The recording has no Space environment.")?;
                sky.project_at(
                    &self.camera,
                    width,
                    height,
                    &mut stars,
                    Motion::for_travel(self.clock, &self.camera, self.travel_optimization),
                );
                sky_count = if let Some((preview, depth)) = &placed {
                    stars.sort_unstable_by(|first, second| second.depth.total_cmp(&first.depth));
                    let start = stars.partition_point(|star| star.depth >= *depth);
                    preview.append_stars(&mut stars);
                    start
                } else {
                    stars.len()
                };
                if let Some(inspected) = &inspected {
                    inspected.append_stars(&mut stars);
                }
            }
            stars.extend_from_slice(&overlay);
            #[cfg(test)]
            let projected = Instant::now();
            let preview = inspected
                .as_ref()
                .or_else(|| placed.as_ref().map(|(preview, _)| preview));
            let pixels = if studio_visible {
                renderer.draw_studio(
                    size,
                    &stars,
                    preview,
                    studio_rect.map_or([0; 4], studio_sky_viewport),
                )?
            } else {
                renderer.draw(size, &stars, sky_count, preview, field.as_deref())?
            };
            #[cfg(test)]
            let rendered = Instant::now();
            writer.write_frame(framing.frame(pixels))?;
            #[cfg(test)]
            {
                frame_time[0] += projected - start;
                frame_time[1] += rendered - projected;
                frame_time[2] += rendered.elapsed();
            }
            signal.advance(index + 1);
        }
        #[cfg(test)]
        println!(
            "Capture frame totals · scene preparation {:?} · render/readback {:?} · encoder input {:?}",
            frame_time[0], frame_time[1], frame_time[2],
        );
        writer.finish()
    }
}

fn prepare_volumes(
    field: &mut FormationField,
    camera: &Camera,
    signal: &Signal,
) -> Result<bool, String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if signal.cancelled() {
            return Ok(false);
        }
        if let Some(error) = field.error() {
            return Err(error.into());
        }
        if field.frame_prepared() {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Err("Preparing flight formations exceeded 30 seconds.".into());
        }
        thread::sleep(Duration::from_millis(2));
        field.poll_preparation(camera);
    }
}

enum RenderMode {
    Cpu(SoftwareRaster),
    Gpu {
        renderer: gpu::Renderer,
        _window: CaptureWindow,
    },
}

struct Frames {
    mode: RenderMode,
    pixels: Vec<u32>,
    studio_sky: Option<StudioSky>,
}

impl Frames {
    fn new(mode: ExecutionMode, size: [u32; 2]) -> Result<Self, String> {
        let mode = match mode {
            ExecutionMode::Cpu => RenderMode::Cpu(SoftwareRaster::default()),
            ExecutionMode::Gpu => {
                let window = CaptureWindow::new(size)?;
                let renderer = gpu::Renderer::new(window.0).map_err(|error| error.to_string())?;
                RenderMode::Gpu {
                    renderer,
                    _window: window,
                }
            }
        };
        Ok(Self {
            mode,
            pixels: Vec::new(),
            studio_sky: None,
        })
    }

    fn prepare_studio(
        &mut self,
        size: [u32; 2],
        stars: &[ProjectedStar],
        layers: Option<&[FieldLayer<'_>]>,
    ) -> Result<(), String> {
        match &mut self.mode {
            RenderMode::Cpu(_) => {
                let sky = if let Some(layers) = layers {
                    StudioSky::from_field(size, stars, layers)
                } else {
                    StudioSky::new(size, stars)
                };
                self.studio_sky = Some(sky.map_err(|error| error.to_string())?);
                Ok(())
            }
            RenderMode::Gpu { renderer, .. } => {
                let result = if let Some(layers) = layers {
                    renderer.prepare_studio_field(size, stars, layers)
                } else {
                    renderer.prepare_studio_sky(size, stars)
                };
                result.map_err(|error| error.to_string())
            }
        }
    }

    fn draw_studio(
        &mut self,
        size: [u32; 2],
        stars: &[ProjectedStar],
        preview: Option<&Preview<'_>>,
        viewport: [u32; 4],
    ) -> Result<&[u32], String> {
        let [width, height] = size;
        match &mut self.mode {
            RenderMode::Cpu(raster) => {
                let sky = self
                    .studio_sky
                    .as_mut()
                    .ok_or("The recording has no prepared Formation studio background.")?;
                self.pixels.resize(width as usize * height as usize, 0);
                raster
                    .draw_with_studio_sky(size, sky, stars, preview, viewport, &mut self.pixels)
                    .map_err(|error| error.to_string())?;
            }
            RenderMode::Gpu { renderer, .. } => {
                self.pixels = renderer
                    .capture_with_studio_sky(width, height, stars, preview, viewport)
                    .map_err(|error| error.to_string())?;
            }
        }
        Ok(&self.pixels)
    }

    fn draw(
        &mut self,
        size: [u32; 2],
        stars: &[ProjectedStar],
        sky_count: usize,
        placed: Option<&Preview<'_>>,
        layers: Option<&[FieldLayer<'_>]>,
    ) -> Result<&[u32], String> {
        let [width, height] = size;
        match &mut self.mode {
            RenderMode::Cpu(raster) => {
                self.pixels.resize(width as usize * height as usize, 0);
                let rendered = if let Some(layers) = layers {
                    raster.draw_with_field(size, stars, layers, &mut self.pixels)
                } else {
                    raster.draw_with_formation(size, stars, sky_count, placed, &mut self.pixels)
                };
                rendered.map_err(|error| error.to_string())?;
            }
            RenderMode::Gpu { renderer, .. } => {
                self.pixels = if let Some(layers) = layers {
                    renderer.capture_with_field(width, height, stars, layers)
                } else if placed.is_some() {
                    renderer.capture_with_formation(width, height, stars, sky_count, placed)
                } else {
                    renderer.capture(width, height, stars)
                }
                .map_err(|error| error.to_string())?;
            }
        }
        Ok(&self.pixels)
    }
}

struct CaptureWindow(HWND);

impl CaptureWindow {
    fn new([width, height]: [u32; 2]) -> Result<Self, String> {
        // The worker owns an unshown native window only for its swap chain.
        let handle = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("PixShell capture"),
                WS_POPUP,
                0,
                0,
                width as i32,
                height as i32,
                None,
                None,
                None,
                None,
            )
        }
        .map_err(|error| format!("Could not open the offscreen renderer. {error}"))?;
        Ok(Self(handle))
    }
}

impl Drop for CaptureWindow {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::{
        Controller,
        video::{encoded_luma, observe_recording, verify_recording},
        write_png,
    };
    use crate::interface::{Interface, UiAction, UiStatus};

    #[test]
    fn recording_sizes_keep_the_visible_viewport_and_center_its_padding() {
        let mut frame = Framing::new([8, 6], [4, 4], true).unwrap();
        assert_eq!(frame.size, [6, 6]);
        assert_eq!(frame.scale, 1.5);
        let red = 0xffaa_0000;
        for row in frame.frame(&[red; 36]).chunks_exact(8) {
            assert_eq!(row[0], 0xff00_0000);
            assert_eq!(row[7], 0xff00_0000);
            assert_eq!(row[1..7], [red; 6]);
        }
        let wide = Framing::new([8, 6], [4, 4], false).unwrap();
        assert_eq!(wide.size, [8, 6]);
        assert!(wide.padded.is_empty());
    }

    #[test]
    #[ignore = "requires native Direct3D, Media Foundation and PIXSHELL_CAPTURE_REVIEW_DIR"]
    fn native_capture_exports_png_and_five_second_movies() {
        let directory = std::path::PathBuf::from(
            std::env::var_os("PIXSHELL_CAPTURE_REVIEW_DIR")
                .expect("Provide a capture review directory"),
        );
        std::fs::create_dir_all(&directory).unwrap();
        let library = std::env::var_os("PIXSHELL_CAPTURE_SOURCE")
            .map(pixshell_formation::DeepField::load)
            .unwrap_or_else(pixshell_formation::curated::library)
            .unwrap();
        let library = Arc::new(library);
        let seed = 0x61e1_9270_90b1_1f80;
        let camera = Camera::default();
        let mut field = FormationField::seeded(Arc::clone(&library), &camera, seed);
        let mut journey = Journey::new(seed);
        journey.toggle(&camera);
        let size = [1920, 1080];
        let status = UiStatus {
            renderer: Some(ExecutionMode::Gpu),
            journey_active: journey.is_active(),
            speed_label: journey.relative_speed_label(),
            route_label: journey.style().label().into(),
            camera_angle_label: journey.view_angle().label().into(),
            field_label: Some(format!("{} · {} formations", field.name(), field.len())),
            ..UiStatus::default()
        };
        let (overlay, _) = native_overlay(size, UiAction::Flight, &status);
        let make_flight = |field: &FormationField, controls| Flight {
            mode: ExecutionMode::Gpu,
            camera: camera.clone(),
            journey: journey.clone(),
            catalog: None,
            field: Some(field.capture_copy()),
            placement: None,
            clock: 0.0,
            travel_optimization: 0,
            viewport: Viewport { size, controls },
            scene: Scene::Space,
        };
        let signal = Signal {
            cancelled: std::sync::atomic::AtomicBool::new(false),
            frames: std::sync::atomic::AtomicU32::new(0),
            total: 0,
        };
        field.update(&camera, size, 0.0);
        assert!(prepare_volumes(&mut field, &camera, &signal).unwrap());
        let mut distant = Vec::new();
        field.append_distant(&camera, size, &mut distant);
        let mut stars = Vec::new();
        let layers = field_layers(field.previews(&camera, size), &distant, &mut stars);
        let mut renderer = Frames::new(ExecutionMode::Gpu, size).unwrap();
        let clean = renderer
            .draw(size, &stars, 0, None, Some(&layers))
            .unwrap()
            .to_vec();
        write_png(&directory.join("Screenshot.png"), size, &clean).unwrap();
        stars.extend_from_slice(&overlay);
        let with_controls = renderer
            .draw(size, &stars, 0, None, Some(&layers))
            .unwrap()
            .to_vec();
        assert_ne!(clean, with_controls);
        write_png(
            &directory.join("Screenshot with controls.png"),
            size,
            &with_controls,
        )
        .unwrap();
        drop(renderer);

        for (size, fps, bitrate, controls, name) in [
            (
                [1920, 1080],
                30,
                24_000_000,
                true,
                "Travel with controls.mp4",
            ),
            ([1280, 720], 24, 8_000_000, false, "Space only.mp4"),
        ] {
            let settings = VideoSettings {
                size,
                fps,
                bitrate,
                seconds: 5,
                controls,
            };
            let flight = make_flight(
                &field,
                if controls {
                    overlay.clone()
                } else {
                    Vec::new()
                },
            );
            let path = directory.join(name);
            let mut controller = Controller::default();
            let start = Instant::now();
            controller.pending_video = Some((path.clone(), settings));
            assert_eq!(controller.video_controls(), Some(controls));
            assert_eq!(controller.status().progress, None);
            assert!(
                !controller.status().busy,
                "The opening overlay must not display export progress"
            );
            controller.save_video(flight);
            let deadline = start + Duration::from_secs(180);
            let mut advanced = false;
            loop {
                let status = controller.status();
                if !status.busy {
                    assert!(status.notice.starts_with("Saved "), "{}", status.notice);
                    break;
                }
                advanced |= status.progress.is_some_and(|value| value > 0.0);
                assert!(Instant::now() < deadline, "Native capture did not complete");
                thread::sleep(Duration::from_millis(8));
            }
            assert!(
                advanced,
                "The progress value did not track the video frames"
            );
            let elapsed = start.elapsed();
            if controls {
                observe_recording(&path, size, fps, fps * settings.seconds, |frame, pixels| {
                    if frame == 0 {
                        compare_overlay(pixels, &clean, &with_controls);
                    }
                })
                .unwrap();
            } else {
                verify_recording(&path, size, fps, fps * settings.seconds).unwrap();
            }
            println!(
                "{name} · {} × {} · {fps} fps · {} frames · generated in {elapsed:.2?}",
                size[0],
                size[1],
                fps * settings.seconds
            );
        }
    }

    #[test]
    #[ignore = "requires native Direct3D, Media Foundation and a custom capture source"]
    fn custom_field_motion_captures_fixed_and_traveling_views() {
        let directory = std::path::PathBuf::from(
            std::env::var_os("PIXSHELL_CAPTURE_REVIEW_DIR")
                .expect("Provide a capture review directory"),
        );
        std::fs::create_dir_all(&directory).unwrap();
        let source = std::env::var_os("PIXSHELL_CAPTURE_SOURCE")
            .expect("Provide the custom Deep field library to record");
        let library = Arc::new(pixshell_formation::DeepField::load(source).unwrap());
        let camera = Camera::default();
        let seed = 71;
        let size = [1280, 720];
        let settings = VideoSettings {
            size,
            fps: 24,
            bitrate: 16_000_000,
            seconds: 5,
            controls: false,
        };
        let signal = Signal {
            cancelled: std::sync::atomic::AtomicBool::new(false),
            frames: std::sync::atomic::AtomicU32::new(0),
            total: settings.seconds * settings.fps,
        };
        let mut field = FormationField::seeded(library, &camera, seed);
        field.update(&camera, size, 0.0);
        assert!(prepare_volumes(&mut field, &camera, &signal).unwrap());
        let make_flight = |size| Flight {
            mode: ExecutionMode::Gpu,
            camera: camera.clone(),
            journey: Journey::new(seed),
            catalog: None,
            field: Some(field.capture_copy()),
            placement: None,
            clock: 0.0,
            travel_optimization: 0,
            viewport: Viewport {
                size,
                controls: Vec::new(),
            },
            scene: Scene::Space,
        };
        let path = directory.join("Deep field motion from a fixed camera.mp4");
        assert!(
            !path.try_exists().unwrap(),
            "Choose a new capture review folder"
        );
        make_flight(size)
            .render_scene(&path, settings, &signal, false)
            .unwrap();

        let count = size[0] as usize * size[1] as usize;
        let mut settled = Vec::new();
        let fps = u64::from(settings.fps);
        observe_recording(&path, size, settings.fps, signal.total, |index, pixels| {
            if index == fps {
                settled.extend_from_slice(&pixels[..count]);
            } else if index == 3 * fps || index + 1 == u64::from(signal.total) {
                let differences = settled
                    .iter()
                    .zip(pixels)
                    .map(|(&first, &second)| first.abs_diff(second));
                let mut peak = 0;
                let mut changed = 0;
                let mut substantial = 0;
                for difference in differences {
                    peak = peak.max(difference);
                    changed += usize::from(difference >= 4);
                    substantial += usize::from(difference >= 16);
                }
                println!(
                    "Fixed camera frame {index}: {changed} pixels changed by at least 4 luma levels, {substantial} by at least 16 levels, peak {peak}"
                );
            }
        })
        .unwrap();

        let travel_settings = VideoSettings {
            size: [1920, 1080],
            fps: 30,
            bitrate: 24_000_000,
            seconds: 8,
            controls: false,
        };
        let travel_signal = Signal {
            frames: std::sync::atomic::AtomicU32::new(0),
            total: travel_settings.fps * travel_settings.seconds,
            ..signal
        };
        let path = directory.join("Deep field travel.mp4");
        assert!(
            !path.try_exists().unwrap(),
            "Choose a new capture review folder"
        );
        make_flight(travel_settings.size)
            .render(&path, travel_settings, &travel_signal)
            .unwrap();
        let [width, height] = travel_settings.size;
        let count = width as usize * height as usize;
        let mut previous: Vec<u8> = Vec::new();
        let mut largest_change = (0, 0);
        let mut large_changes = 0;
        observe_recording(
            &path,
            travel_settings.size,
            travel_settings.fps,
            travel_signal.total,
            |index, pixels| {
                let luma = &pixels[..count];
                if index > 0 {
                    let changed = previous
                        .iter()
                        .zip(luma)
                        .filter(|&(&first, &second)| first.abs_diff(second) >= 32)
                        .count();
                    if changed > largest_change.1 {
                        largest_change = (index, changed);
                    }
                    large_changes += usize::from(changed * 100 >= count);
                }
                previous.clear();
                previous.extend_from_slice(luma);
            },
        )
        .unwrap();
        println!(
            "Travel: max large luma change at frame {} across {} of {count} pixels; {large_changes} frames affected at least 1% of the image",
            largest_change.0, largest_change.1
        );
        assert!(
            largest_change.1 > 0,
            "The recorded travel image stayed still"
        );
    }

    #[test]
    #[ignore = "requires native Direct3D, Media Foundation and PIXSHELL_CAPTURE_REVIEW_DIR"]
    fn studio_recording_matches_the_live_view_and_only_animates_the_preview() {
        let directory = std::path::PathBuf::from(
            std::env::var_os("PIXSHELL_CAPTURE_REVIEW_DIR")
                .expect("Provide a capture review directory"),
        );
        std::fs::create_dir_all(&directory).unwrap();
        let seed = 0x72a1_f624_09cc_2a91;
        let mut recipe = pixshell_formation::Recipe::spiral("studio-capture-spiral", seed);
        recipe.motion.rotation_radians_per_second = 0.9;
        recipe.motion.duration_seconds = 1.0;
        recipe.motion.fade_out_seconds = 0.4;
        let library =
            Arc::new(pixshell_formation::DeepField::new("Studio capture", vec![recipe]).unwrap());
        let field_path = directory.join("Studio capture.deepfield");
        library.save(&field_path).unwrap();
        let camera = Camera::default();
        let mut studio = formation_studio::Studio::for_universe(seed);
        studio.open_library(field_path).unwrap();
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if studio.update(true, 0.0, false).can_place {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "The Studio model did not prepare"
            );
            thread::sleep(Duration::from_millis(4));
        }
        studio.perform(
            formation_studio::Action::Play,
            HWND::default(),
            &mut deep_field::Library::default(),
            &camera,
        );
        let status = UiStatus {
            renderer: Some(ExecutionMode::Gpu),
            studio: studio.update(true, 0.0, false),
            ..UiStatus::default()
        };
        assert!(status.studio.playing);
        let size = [960, 540];
        let (controls, rect) = native_overlay(size, UiAction::OpenStudio, &status);
        let rect = rect.expect("Formation studio has a preview viewport");
        let bounds = studio_sky_viewport(rect);
        let mut field = FormationField::seeded(Arc::clone(&library), &camera, seed);
        let signal = Signal {
            cancelled: std::sync::atomic::AtomicBool::new(false),
            frames: std::sync::atomic::AtomicU32::new(0),
            total: 0,
        };
        field.update(&camera, size, 0.0);
        assert!(prepare_volumes(&mut field, &camera, &signal).unwrap());
        let sample_size = studio_sky_sample_size(size);
        let mut distant = Vec::new();
        let mut stars = Vec::new();
        field.append_distant(&camera, sample_size, &mut distant);
        let background = field_layers(field.previews(&camera, sample_size), &distant, &mut stars);
        let mut renderer = Frames::new(ExecutionMode::Gpu, size).unwrap();
        renderer
            .prepare_studio(sample_size, &stars, Some(&background))
            .unwrap();
        stars.clear();
        let live_preview = studio.preview(rect).expect("The native preview is visible");
        live_preview.append_stars(&mut stars);
        let clean = renderer
            .draw_studio(size, &stars, Some(&live_preview), bounds)
            .unwrap()
            .to_vec();
        studio.draw_guides(rect, &mut stars);
        stars.extend_from_slice(&controls);
        let visible = renderer
            .draw_studio(size, &stars, Some(&live_preview), bounds)
            .unwrap()
            .to_vec();
        write_png(
            &directory.join("Studio capture reference.png"),
            size,
            &visible,
        )
        .unwrap();
        drop(renderer);

        let mut journey = Journey::new(seed);
        journey.toggle(&camera);
        let flight = Flight {
            mode: ExecutionMode::Gpu,
            camera,
            journey,
            catalog: None,
            field: Some(field.capture_copy()),
            placement: None,
            clock: 0.0,
            travel_optimization: 0,
            viewport: Viewport { size, controls },
            scene: Scene::Studio {
                viewport: Some(rect),
                recording: Box::new(studio.recording()),
            },
        };
        let settings = VideoSettings {
            size,
            fps: 24,
            bitrate: 16_000_000,
            seconds: 1,
            controls: true,
        };
        let path = directory.join("Formation studio with controls.mp4");
        flight.render(&path, settings, &signal).unwrap();
        let mut first = Vec::new();
        let [left, top, right, bottom] = bounds.map(|coordinate| coordinate as usize);
        let width = size[0] as usize;
        let count = width * size[1] as usize;
        observe_recording(&path, size, settings.fps, settings.fps, |frame, pixels| {
            if frame == 0 {
                compare_overlay(pixels, &clean, &visible);
                first.extend_from_slice(&pixels[..count]);
            } else if frame + 1 == u64::from(settings.fps) {
                let mut inside = 0_u64;
                let mut outside = 0_u64;
                let mut changed_preview_pixels = 0_u64;
                let mut outside_count = 0_u64;
                for (index, (&start, &end)) in first.iter().zip(pixels).enumerate() {
                    let [x, y] = [index % width, index / width];
                    let change = u64::from(end.abs_diff(start));
                    if (left + 8..right - 8).contains(&x) && (top + 8..bottom - 8).contains(&y) {
                        inside += change;
                        changed_preview_pixels += u64::from(change >= 15);
                    } else if x + 12 < left || x >= right + 12 || y + 12 < top || y >= bottom + 12 {
                        outside += change;
                        outside_count += 1;
                    }
                }
                assert!(changed_preview_pixels > 300, "The recorded Studio preview stalled: {inside} difference, {changed_preview_pixels} changed pixels");
                assert!(outside < outside_count * 2, "The Studio background moved: {outside} difference across {outside_count} pixels");
            }
        }).unwrap();
    }

    fn native_overlay(
        size: [u32; 2],
        page: UiAction,
        status: &UiStatus,
    ) -> (Vec<ProjectedStar>, Option<UiRect>) {
        let mut interface = Interface::new();
        interface.set_motion_enabled(false);
        interface.activate(page);
        let layout = interface.layout(size[0], size[1], 96, status);
        let mut overlay = Vec::new();
        interface.draw(&layout, status, &mut overlay).unwrap();
        (overlay, layout.formation_studio_viewport())
    }

    fn compare_overlay(decoded: &[u8], clean: &[u32], visible: &[u32]) {
        let mut count = 0_u64;
        let mut error_from_controls = 0_u64;
        let mut error_from_clean = 0_u64;
        for ((&clean, &control), &decoded) in clean.iter().zip(visible).zip(decoded) {
            let clean = encoded_luma(clean);
            let control = encoded_luma(control);
            if control.abs_diff(clean) >= 28 {
                count += 1;
                error_from_controls += u64::from(control.abs_diff(decoded));
                error_from_clean += u64::from(clean.abs_diff(decoded));
            }
        }
        assert!(
            count > 300,
            "The reference viewport contains too few control pixels: {count}"
        );
        assert!(
            error_from_controls * 3 < error_from_clean,
            "Decoded pixels differ from the actual controls: {error_from_controls} vs clean {error_from_clean}, {count} samples"
        );
    }
}

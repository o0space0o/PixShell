use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io::Write;
use std::mem::size_of;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    E_FAIL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_FAILED, WPARAM,
};
use windows::Win32::Graphics::Direct3D11::D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION;
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, MonitorFromRect, MonitorFromWindow, PAINTSTRUCT, ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TME_NONCLIENT,
    TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_ESCAPE, VK_F8, VK_F9, VK_RETURN, VK_SHIFT,
    VK_SPACE, VK_TAB,
};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RID_INPUT, RIDEV_REMOVE, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Error, PCWSTR, Result, w};

use crate::accessibility;
use crate::camera::Camera;
use crate::capture;
use crate::deep_field;
use crate::formation_field::FormationField;
use crate::formation_projection::field_layers;
use crate::formation_studio;
use crate::interface::{
    CaptionHit, Interface, InterfaceScale, MIN_WINDOW_DIP, UiAction, UiCommand, UiLayout, UiRect,
    UiStatus, caption_hit_after_resize, load_travel_optimization, save_travel_optimization,
};
use crate::journey::Journey;
use crate::motion::Motion;
use crate::official::{self, CaptionAction, Destination, LiveStatus, LiveView, ReleaseCheck};
use crate::registry::ExecutionMode;
use crate::render::{ProjectedStar, SoftwareRaster};
use crate::shortcuts::{Action, Bindings};
use crate::sky::{Sky, universe_seed};
use crate::{cpu, gpu};

const CLASS_NAME: PCWSTR = w!("PixShell astronomic viewport");
const FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);
const MOUSE_RADIANS_PER_COUNT: f64 = 0.002;
const INTERGALACTIC_SPEED_SCALE: f64 = 100_000.0;
const LONG_RANGE_SPEED_SCALE: f64 = 10_000_000.0;
const FIELD_JOURNEY_SPEED_SCALE: f64 = 200_000_000.0;
const WM_MOUSELEAVE: u32 = 0x02a3;
const WM_NCMOUSELEAVE: u32 = 0x02a2;
const REFERENCE_DPI: u32 = 96;

fn client_area_animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    // The animation flag writes one Win32 BOOL to the provided address.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    result.is_ok() && enabled.as_bool()
}

pub fn run(
    mode: ExecutionMode,
    start_journey: bool,
    seed: u64,
    mut studio: formation_studio::Studio,
    start_panel: Option<UiAction>,
    initial_field: Option<Arc<pixshell_formation::DeepField>>,
) -> Result<()> {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? };
    let _apartment = official::Apartment::new()?;
    let window = Window::create()?;
    let mut renderer = Renderer::new(mode, window.handle)?;
    let mut camera = Camera::default();
    let mut custom_field = initial_field.map(|field| open_formation_field(field, &camera, seed));
    let mut catalog = custom_field.is_none().then(|| {
        let loading_started = Instant::now();
        let catalog = Sky::seeded(seed);
        let (regions, galaxies, catalog_bytes) = catalog.catalog_stats();
        let _ = writeln!(
            std::io::stdout().lock(),
            "Loaded the starting galaxy catalog in {:.2} s ({galaxies} galaxies, {regions} regions, {:.2} GiB).",
            loading_started.elapsed().as_secs_f64(),
            catalog_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
        );
        Arc::new(catalog)
    });
    let mut journey = Journey::new(seed);
    if start_journey {
        journey.toggle(&camera);
    }
    let mut interface = Interface::new();
    if let Some(panel) = start_panel {
        interface.set_motion_enabled(false);
        interface.activate(panel);
    }
    interface.set_motion_enabled(client_area_animations_enabled());
    let mut release = ReleaseCheck::start();
    let mut status = UiStatus {
        release: release.status(),
        renderer: Some(mode),
        ..UiStatus::default()
    };
    match InterfaceScale::load() {
        Ok(scale) => status.interface_scale = scale,
        Err(_) => status.notice = Some("Using the default interface scale.".into()),
    }
    match load_travel_optimization() {
        Ok(level) => status.travel_optimization = level,
        Err(_) => {
            status.travel_settings_notice =
                Some("Travel optimization is 0%. Saved settings could not be read.")
        }
    }
    match Bindings::load() {
        Ok(bindings) => {
            window.state.bindings.replace(bindings);
        }
        Err(error) => {
            status.notice = Some(format!("Shortcuts use defaults. {error}"));
        }
    }
    status.bindings = shortcut_rows(&window.state.bindings.borrow());
    let mut live = LiveView::new(window.handle);
    let mut deep_field = deep_field::Library::default();
    let mut capture = capture::Controller::default();
    let mut new_universe: Option<mpsc::Receiver<(u64, Sky)>> = None;
    let mut stars = Vec::new();
    let mut distant = Vec::new();
    let mut live_stars = Vec::new();
    let mut live_sky_size = None;
    let mut studio_sky_size = None;
    let mut studio_was_open = false;
    let mut native_seconds = 0.0;
    let mut last_frame = Instant::now();
    let mut has_frame = false;

    unsafe {
        let _ = ShowWindow(window.handle, SW_SHOW);
    }
    loop {
        if !window.pump_messages() {
            break;
        }
        if window.state.minimized.get() {
            has_frame = false;
            wait_for_input(u32::MAX)?;
            continue;
        }
        let now = Instant::now();
        let elapsed = now.duration_since(last_frame);
        if has_frame
            && elapsed < FRAME_INTERVAL
            && !window.state.reset.get()
            && !window.state.redraw.get()
        {
            let remaining = FRAME_INTERVAL - elapsed;
            wait_for_input(remaining.as_micros().div_ceil(1000) as u32)?;
            continue;
        }
        let seconds = if has_frame {
            elapsed.as_secs_f64().min(0.05)
        } else {
            FRAME_INTERVAL.as_secs_f64()
        };
        if window.state.animation_preference_changed.replace(false) {
            interface.set_motion_enabled(client_area_animations_enabled());
        }
        status.release = release.status();
        window.update_interface(
            &mut interface,
            &mut status,
            &mut live,
            &mut release,
            &mut studio,
        );
        if status.live
            && let Some(action) = live.take_caption_action()
        {
            let command = match action {
                CaptionAction::Return => UiCommand::ReturnNative,
                CaptionAction::Minimize => UiCommand::Minimize,
                CaptionAction::ToggleMaximize => UiCommand::ToggleMaximize,
                CaptionAction::Close => UiCommand::Close,
            };
            window.perform_command(
                command,
                &mut interface,
                &mut status,
                &mut live,
                &mut release,
            );
            if window.state.closing.get() {
                break;
            }
            if window.state.minimized.get() {
                continue;
            }
        }
        if !status.live {
            interface.tick(seconds);
            if let Some(command) = interface.take_command() {
                window.perform_command(
                    command,
                    &mut interface,
                    &mut status,
                    &mut live,
                    &mut release,
                );
            }
            if let Some(action) = status.deep_field_action.take() {
                deep_field.perform(action, window.handle, &camera);
            }
            if let Some(action) = status.studio_action.take() {
                if studio.perform(action, window.handle, &mut deep_field, &camera) {
                    journey.stop();
                    camera.stop_motion();
                    window.state.clear_flight_input();
                }
            }
            if let Some(pack) = studio
                .take_field_request()
                .or_else(|| deep_field.take_field_request())
            {
                camera = Camera::default();
                let field_seed = universe_seed();
                journey.reseed(field_seed);
                window.state.discard_travel_input();
                deep_field.discard_placement();
                native_seconds = 0.0;
                live_sky_size = None;
                studio_sky_size = None;
                new_universe = None;
                custom_field = Some(open_formation_field(pack, &camera, field_seed));
                catalog = None;
                live_stars = Vec::new();
                interface.activate(UiAction::BackToFlight);
            }
            if let Some(seed) = studio.take_universe_request() {
                if new_universe.is_none() {
                    let (send, receive) = mpsc::sync_channel(1);
                    match std::thread::Builder::new()
                        .name("PixShell universe generation".into())
                        .spawn(move || {
                            let _ = send.send((seed, Sky::seeded(seed)));
                        }) {
                        Ok(_) => new_universe = Some(receive),
                        Err(error) => studio.show_notice(error.to_string()),
                    }
                } else {
                    studio.show_notice("The requested universe is already building.");
                }
            }
            if let Some(receiver) = &new_universe {
                match receiver.try_recv() {
                    Ok((seed, sky)) => {
                        let flying = journey.is_active();
                        catalog = Some(Arc::new(sky));
                        camera = Camera::default();
                        journey.reseed(seed);
                        if flying {
                            journey.toggle(&camera);
                        }
                        native_seconds = 0.0;
                        live_sky_size = None;
                        studio_sky_size = None;
                        custom_field = None;
                        deep_field.discard_placement();
                        new_universe = None;
                        studio.show_notice(format!("Universe {seed:016x} is ready."));
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        new_universe = None;
                        studio.show_notice(
                            "Universe generation stopped. You can continue exploring.",
                        );
                    }
                    Err(mpsc::TryRecvError::Empty) => {}
                }
            }
        }
        if let Some(action) = status.capture_action.take() {
            if status.live && matches!(action, capture::Action::Screenshot | capture::Action::Video)
            {
                capture.show_notice("Return to native PixShell to use Capture.");
            } else {
                match action {
                    capture::Action::Screenshot => capture.request_screenshot(window.handle),
                    capture::Action::Video if capture.busy() => {
                        interface.activate(UiAction::OpenCapture);
                    }
                    capture::Action::Video => capture.request_video(window.handle),
                    settings => capture.configure(settings),
                }
            }
        }
        status.capture = capture.status();
        let studio_visible = !status.live && interface.inspecting_formation_studio();
        if !studio_visible {
            studio_sky_size = None;
        }
        if !status.live {
            if !studio_visible
                && window.state.reset.get()
                && let Some(field) = &mut custom_field
            {
                camera = Camera::default();
                journey.stop();
                native_seconds = 0.0;
                window.state.discard_travel_input();
                field.reset(&camera);
            }
            let loading_field = custom_field.as_ref().is_some_and(|field| !field.ready());
            let speed_scale = custom_field.as_ref().map(FormationField::speed_scale);
            if has_frame && !studio_visible && !loading_field {
                native_seconds += seconds;
            }
            window.state.update_native_flight(
                &mut camera,
                &mut journey,
                seconds,
                studio_visible || loading_field,
                studio_was_open || loading_field,
                speed_scale,
            );
        }
        studio_was_open = studio_visible;
        status.deep_field = deep_field.update(
            if studio_visible { 0.0 } else { seconds },
            !status.live && interface.inspecting_deep_field(),
        );
        status.studio = studio.update(studio_visible, seconds, deep_field.has_placement());
        if !window
            .state
            .studio_editing
            .replace(studio_visible && status.studio.editing.is_some())
            && window.state.studio_editing.get()
        {
            window.state.clear_flight_input();
        }
        let (width, height) = window.dimensions()?;
        if width != 0 && height != 0 {
            let size = [width, height];
            if let Some(field) = &mut custom_field
                && !status.live
            {
                field.set_travel_optimization(status.travel_optimization);
                // Studio retains the current field pose while its own timeline continues.
                field.update(
                    &camera,
                    size,
                    if studio_visible || !field.ready() {
                        0.0
                    } else {
                        seconds
                    },
                );
            }
            status.field_label = custom_field.as_ref().map(|field| {
                let (prepared, candidates) = field.progress();
                if let Some(error) = field.error() {
                    error.to_owned()
                } else if !field.ready() {
                    format!("Preparing field {prepared} / {candidates}")
                } else {
                    format!("{} · {} formations", field.name(), field.len())
                }
            });
            status.field_seed = custom_field
                .as_ref()
                .map(|field| format!("{:016x}", field.seed()));
            status.journey_active = journey.is_active();
            status.travel_coordinate_limit = camera.coordinate_limit_reached();
            status.speed_label = if custom_field.is_some() || !journey.is_active() {
                journey.relative_speed_label()
            } else {
                journey.speed_label()
            };
            status.route_label = journey.style().label().into();
            status.camera_angle_label = journey.view_angle().label().into();
            status.maximized = unsafe { IsZoomed(window.handle) }.as_bool();
            if status.live && status.release.verified() {
                status.live_failed = false;
                let live_status = live.status();
                status.live_controls_ready = live_status == LiveStatus::Ready;
                status.live_owns_caption = live.owns_caption();
                status.notice = match live_status {
                    LiveStatus::Loading => Some("Opening Live PixShell".into()),
                    LiveStatus::Failed(reason) => {
                        status.live_failed = true;
                        Some(reason)
                    }
                    LiveStatus::Ready => None,
                    LiveStatus::Idle => Some("Opening Live PixShell".into()),
                };
            }
            let dpi = window_dpi(window.handle);
            let mut layout = interface.layout(width, height, dpi, &status);
            if let Some(bounds) = layout.live_bounds {
                window.align_live(&mut live, &mut status, bounds);
            } else {
                window.state.live_bounds.set(None);
            }
            if layout.web_caption
                && let Err(error) = live.update_caption_maximized(status.maximized)
            {
                let _ = live.status();
                status.live_failed = true;
                status.live_owns_caption = false;
                status.live_controls_ready = false;
                status.notice = Some(error.message().to_string());
                window.state.live_bounds.set(None);
            }
            if status.live_failed && layout.web_caption {
                layout = interface.layout(width, height, dpi, &status);
            }
            if window.update_live_title(layout.web_caption) && layout.web_caption {
                live.focus_content(false);
            }
            if layout.web_caption {
                window.publish_layout(size, layout, &interface);
                window.state.redraw.set(false);
                last_frame = now;
                has_frame = true;
                if window.state.ui_inputs.borrow().is_empty() {
                    wait_for_input(u32::MAX)?;
                }
                continue;
            }
            let native_motion =
                Motion::for_travel(native_seconds, &camera, status.travel_optimization);
            if status.live && custom_field.is_some() {
                stars.clear();
            } else if status.live {
                if live_sky_size != Some([width, height]) {
                    catalog
                        .as_ref()
                        .expect("The default space catalog is available")
                        .project_at(&camera, width, height, &mut live_stars, native_motion);
                    live_sky_size = Some([width, height]);
                }
                // Keep the parked space view behind the native loading or error notice.
                stars.clear();
                stars.extend_from_slice(&live_stars);
            } else if studio_visible {
                live_sky_size = None;
                let ready_count = custom_field.as_ref().map_or(0, |field| field.progress().0);
                let backdrop_key = ([width, height], ready_count);
                if studio_sky_size != Some(backdrop_key) {
                    let size = studio_sky_sample_size([width, height]);
                    if let Some(field) = &custom_field {
                        stars.clear();
                        distant.clear();
                        field.append_distant(&camera, size, &mut distant);
                        let previews = field.previews(&camera, size);
                        let backdrop = field_layers(previews, &distant, &mut stars);
                        renderer.prepare_studio_field(size, &stars, &backdrop)?;
                    } else {
                        catalog
                            .as_ref()
                            .expect("The default space catalog is available")
                            .project_at(&camera, size[0], size[1], &mut stars, native_motion);
                        renderer.prepare_studio_sky(size, &stars)?;
                    }
                    studio_sky_size = Some(backdrop_key);
                }
                stars.clear();
            } else if custom_field.is_some() {
                stars.clear();
            } else {
                live_sky_size = None;
                catalog
                    .as_ref()
                    .expect("The default space catalog is available")
                    .project_at(&camera, width, height, &mut stars, native_motion);
            }
            let studio_viewport = studio_visible
                .then(|| layout.formation_studio_viewport())
                .flatten();
            let inspecting = studio_viewport
                .and_then(|rect| studio.preview(rect))
                .or_else(|| {
                    custom_field
                        .is_none()
                        .then(|| {
                            layout
                                .deep_field_panel()
                                .and_then(|panel| deep_field.preview([width, height], panel.right))
                        })
                        .flatten()
                });
            let placed = (!status.live && !studio_visible && inspecting.is_none())
                .then(|| deep_field.placed_preview(&camera, [width, height]))
                .flatten();
            let sky_count = if let Some((_, depth)) = &placed {
                stars.sort_by(|first, second| second.depth.total_cmp(&first.depth));
                stars.partition_point(|star| star.depth >= *depth)
            } else {
                stars.len()
            };
            let mut preview = None;
            let mut layers = Vec::new();
            let custom_visible = !studio_visible && !status.live && custom_field.is_some();
            if custom_visible {
                let field = custom_field.as_ref().unwrap();
                distant.clear();
                field.append_distant(&camera, size, &mut distant);
                let mut previews = field.previews(&camera, size);
                previews.extend(placed);
                layers = field_layers(previews, &distant, &mut stars);
            } else {
                preview = inspecting
                    .as_ref()
                    .or_else(|| placed.as_ref().map(|(preview, _)| preview));
                if let Some(formation) = preview {
                    formation.append_stars(&mut stars);
                }
            }
            let scene_particles = stars.len();
            if let Some(rect) = studio_viewport {
                studio.draw_guides(rect, &mut stars);
            }
            let control_start = stars.len();
            interface.draw(&layout, &status, &mut stars)?;
            let studio_clip =
                studio_visible.then(|| studio_viewport.map_or([0; 4], studio_sky_viewport));
            let custom_layers = custom_visible.then_some(layers.as_slice());
            if let Some(with_controls) = capture.screenshot_controls() {
                let count = if with_controls {
                    stars.len()
                } else {
                    scene_particles
                };
                let pixels = renderer.capture_frame(
                    size,
                    &stars[..count],
                    sky_count,
                    preview,
                    studio_clip,
                    custom_layers,
                );
                capture.save_screenshot(size, pixels);
            }
            if let Some(with_controls) = capture.video_controls() {
                let scene = if studio_visible {
                    capture::Scene::Studio {
                        viewport: studio_viewport,
                        recording: Box::new(studio.recording()),
                    }
                } else if let Some(panel) = layout.deep_field_panel()
                    && inspecting.is_some()
                    && let Some(preview) = deep_field.recording()
                {
                    capture::Scene::DeepField {
                        panel_right: panel.right,
                        preview,
                    }
                } else {
                    capture::Scene::Space
                };
                let controls = if with_controls {
                    stars[control_start..].to_vec()
                } else {
                    Vec::new()
                };
                capture.save_video(capture::Flight {
                    mode,
                    camera: camera.clone(),
                    journey: journey.clone(),
                    catalog: catalog.clone(),
                    field: custom_field.as_ref().map(FormationField::capture_copy),
                    placement: deep_field.capture_placement(),
                    clock: native_seconds,
                    travel_optimization: status.travel_optimization,
                    viewport: capture::Viewport { size, controls },
                    scene,
                });
            }
            if let Some(viewport) = studio_clip {
                renderer.draw_with_studio_sky(width, height, &stars, preview, viewport)?;
            } else if custom_visible {
                renderer.draw_with_field(width, height, &stars, &layers)?;
            } else {
                renderer.draw(width, height, &stars, sky_count, preview)?;
            }
            window.publish_layout(size, layout, &interface);
        }
        window.state.redraw.set(false);
        last_frame = now;
        has_frame = true;
    }
    Ok(())
}

fn open_formation_field(
    library: Arc<pixshell_formation::DeepField>,
    camera: &Camera,
    seed: u64,
) -> FormationField {
    let field = FormationField::seeded(library, camera, seed);
    let _ = writeln!(
        std::io::stdout().lock(),
        "{} · {} formations · session seed {:016x}",
        field.name(),
        field.len(),
        field.seed()
    );
    field
}

pub(crate) fn studio_sky_sample_size(size: [u32; 2]) -> [u32; 2] {
    size.map(|dimension| dimension.div_ceil(2))
}

pub(crate) fn advance_journey(
    camera: &mut Camera,
    journey: &mut Journey,
    speed_scale: Option<f64>,
    seconds: f64,
) {
    let (heading, rotation, speed) = journey.advance_native(camera, seconds);
    let speed = speed_scale.map_or(speed, |scale| speed * scale / FIELD_JOURNEY_SPEED_SCALE);
    camera.step_along(heading, rotation, speed, seconds);
}

pub(crate) fn studio_sky_viewport(rect: UiRect) -> [u32; 4] {
    [
        rect.left.floor() as u32,
        rect.top.floor() as u32,
        rect.right.ceil() as u32,
        rect.bottom.ceil() as u32,
    ]
}

fn wait_for_input(milliseconds: u32) -> Result<()> {
    let status = unsafe {
        MsgWaitForMultipleObjectsEx(None, milliseconds, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
    };
    if status == WAIT_FAILED {
        return Err(Error::from_thread());
    }
    Ok(())
}

enum Renderer {
    Cpu(Box<cpu::Renderer>),
    Gpu(gpu::Renderer),
}

impl Renderer {
    fn new(mode: ExecutionMode, hwnd: HWND) -> Result<Self> {
        match mode {
            ExecutionMode::Cpu => Ok(Self::Cpu(Box::new(cpu::Renderer::new(hwnd)?))),
            ExecutionMode::Gpu => {
                let renderer = gpu::Renderer::new(hwnd)?;
                let _ = writeln!(
                    std::io::stdout().lock(),
                    "Direct3D 11 hardware adapter: {}",
                    renderer.adapter_name()
                );
                Ok(Self::Gpu(renderer))
            }
        }
    }

    fn prepare_studio_sky(&mut self, size: [u32; 2], stars: &[ProjectedStar]) -> Result<()> {
        match self {
            Self::Cpu(renderer) => renderer.prepare_studio_sky(size, stars),
            Self::Gpu(renderer) => renderer.prepare_studio_sky(size, stars),
        }
    }

    fn prepare_studio_field(
        &mut self,
        size: [u32; 2],
        stars: &[ProjectedStar],
        layers: &[deep_field::FieldLayer<'_>],
    ) -> Result<()> {
        match self {
            Self::Cpu(renderer) => renderer.prepare_studio_field(size, stars, layers),
            Self::Gpu(renderer) => renderer.prepare_studio_field(size, stars, layers),
        }
    }

    fn draw_with_field(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        layers: &[deep_field::FieldLayer<'_>],
    ) -> Result<()> {
        match self {
            Self::Cpu(renderer) => renderer.draw_with_field(width, height, stars, layers),
            Self::Gpu(renderer) => renderer.draw_with_field(width, height, stars, layers),
        }
    }

    fn draw_with_studio_sky(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        preview: Option<&deep_field::Preview<'_>>,
        viewport: [u32; 4],
    ) -> Result<()> {
        match self {
            Self::Cpu(renderer) => {
                renderer.draw_with_studio_sky(width, height, stars, preview, viewport)
            }
            Self::Gpu(renderer) => {
                renderer.draw_with_studio_sky(width, height, stars, preview, viewport)
            }
        }
    }

    fn draw(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        sky_count: usize,
        preview: Option<&deep_field::Preview<'_>>,
    ) -> Result<()> {
        match self {
            Self::Cpu(renderer) => {
                renderer.draw_with_formation(width, height, stars, sky_count, preview)
            }
            Self::Gpu(renderer) => {
                renderer.draw_with_formation(width, height, stars, sky_count, preview)
            }
        }
    }

    fn capture_frame(
        &mut self,
        size: [u32; 2],
        stars: &[ProjectedStar],
        sky_count: usize,
        preview: Option<&deep_field::Preview<'_>>,
        studio_clip: Option<[u32; 4]>,
        field: Option<&[deep_field::FieldLayer<'_>]>,
    ) -> std::result::Result<Vec<u32>, String> {
        let [width, height] = size;
        match self {
            Self::Gpu(renderer) => {
                let pixels = if let Some(viewport) = studio_clip {
                    renderer.capture_with_studio_sky(width, height, stars, preview, viewport)
                } else if let Some(layers) = field {
                    renderer.capture_with_field(width, height, stars, layers)
                } else if preview.is_some() {
                    renderer.capture_with_formation(width, height, stars, sky_count, preview)
                } else {
                    renderer.capture(width, height, stars)
                };
                pixels.map_err(|error| error.to_string())
            }
            Self::Cpu(renderer) => {
                if let Some(viewport) = studio_clip {
                    return renderer
                        .capture_with_studio_sky(width, height, stars, preview, viewport)
                        .map_err(|error| error.to_string());
                }
                let mut raster = SoftwareRaster::default();
                let mut pixels = Vec::new();
                let count = width as usize * height as usize;
                pixels
                    .try_reserve_exact(count)
                    .map_err(|error| error.to_string())?;
                pixels.resize(count, 0);
                let rendered = if let Some(layers) = field {
                    raster.draw_with_field(size, stars, layers, &mut pixels)
                } else {
                    raster.draw_with_formation(size, stars, sky_count, preview, &mut pixels)
                };
                rendered.map_err(|error| error.to_string())?;
                Ok(pixels)
            }
        }
    }
}

struct Window {
    handle: HWND,
    state: Box<WindowState>,
    raw_mouse: Option<RawMouse>,
    _class: WindowClass,
}

impl Window {
    fn create() -> Result<Self> {
        let instance = HINSTANCE(unsafe { GetModuleHandleW(None)? }.0);
        let class = WindowClass::register(instance)?;
        let state = Box::new(WindowState::default());
        state.redraw.set(true);
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor)? };
        let work =
            monitor_work_area(unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST) })?;
        let bounds = initial_window_bounds(work, REFERENCE_DPI);
        let [width, height] = rect_size(bounds);
        let handle = unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW,
                CLASS_NAME,
                w!("PixShell"),
                WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX,
                bounds.left,
                bounds.top,
                width,
                height,
                None,
                None,
                Some(instance),
                Some((&*state as *const WindowState).cast::<c_void>()),
            )?
        };
        let mut window = Self {
            handle,
            state,
            raw_mouse: None,
            _class: class,
        };
        // DWM rounds the top-level window, including the Live PixShell child view.
        let preference = DWMWCP_ROUND;
        if let Err(error) = unsafe {
            DwmSetWindowAttribute(
                window.handle,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const preference).cast(),
                size_of_val(&preference) as u32,
            )
        } {
            let _ = writeln!(
                std::io::stderr().lock(),
                "PixShell: Windows could not set rounded corners. {error}"
            );
        }
        let bounds = initial_window_bounds(work, window_dpi(window.handle));
        let [width, height] = rect_size(bounds);
        unsafe {
            SetWindowPos(
                window.handle,
                None,
                bounds.left,
                bounds.top,
                width,
                height,
                SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
        }
        window.raw_mouse = Some(RawMouse::register(handle)?);
        Ok(window)
    }

    fn pump_messages(&self) -> bool {
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT || self.state.closing.get() {
                    return false;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        !self.state.closing.get()
    }

    fn dimensions(&self) -> Result<(u32, u32)> {
        let mut rect = RECT::default();
        unsafe { GetClientRect(self.handle, &mut rect)? };
        let [width, height] = rect_size(rect).map(|size| size as u32);
        Ok((width, height))
    }

    fn update_interface(
        &self,
        interface: &mut Interface,
        status: &mut UiStatus,
        live: &mut LiveView,
        release: &mut ReleaseCheck,
        studio: &mut formation_studio::Studio,
    ) {
        interface.set_pointer(self.state.pointer.get());
        let inputs = std::mem::take(&mut *self.state.ui_inputs.borrow_mut());
        for input in inputs {
            if !self.state.layout_current.get() {
                match input {
                    UiInput::Tab(_) | UiInput::Enter | UiInput::LiveFocusExit(_) => {
                        self.state.ui_inputs.borrow_mut().push(input);
                        continue;
                    }
                    UiInput::Activate(_) | UiInput::Focus(_) => continue,
                    _ => {}
                }
            }
            let action = match input {
                UiInput::StudioText(character) => {
                    studio.text_input(character);
                    continue;
                }
                UiInput::Rebind(key) => {
                    if let Some(index) = self.state.rebind.get()
                        && let Some(&action) = Action::ALL.get(index)
                    {
                        if key == VK_ESCAPE.0 && action != Action::Exit {
                            self.state.rebind.set(None);
                            status.notice = None;
                        } else {
                            let mut bindings = self.state.bindings.borrow_mut();
                            match bindings.rebind(action, key) {
                                Ok(()) => {
                                    status.bindings = shortcut_rows(&bindings);
                                    status.notice = Some(format!("{} saved", action.name()));
                                    self.state.rebind.set(None);
                                }
                                Err(error) => status.notice = Some(error.to_string()),
                            }
                        }
                    }
                    continue;
                }
                UiInput::Tab(reverse) => {
                    if let Some(layout) = self.state.layout.borrow().as_ref() {
                        let boundary = if reverse {
                            layout.controls.first()
                        } else {
                            layout.controls.last()
                        };
                        if status.live_controls_ready
                            && boundary.is_some_and(|control| {
                                Some(control.action) == interface.focused_action(layout)
                            })
                            && live.focus_content(reverse)
                        {
                            interface.focus_control(layout, None);
                        } else {
                            interface.focus_next(layout, reverse);
                        }
                    }
                    continue;
                }
                UiInput::LiveFocusExit(reverse) => {
                    if status.live_owns_caption {
                        live.focus_content(reverse);
                    } else if status.live_controls_ready
                        && let Some(layout) = self.state.layout.borrow().as_ref()
                    {
                        interface.focus_control(layout, None);
                        interface.focus_next(layout, reverse);
                    }
                    continue;
                }
                UiInput::Focus(action) => {
                    if let Some(layout) = self.state.layout.borrow().as_ref() {
                        interface.focus_control(layout, Some(action));
                    }
                    continue;
                }
                UiInput::Enter => self
                    .state
                    .layout
                    .borrow()
                    .as_ref()
                    .and_then(|layout| interface.focused_action(layout)),
                UiInput::Activate(action) => {
                    if let Some(layout) = self.state.layout.borrow().as_ref()
                        && interface.action_is_available(layout, action)
                    {
                        interface.focus_control(layout, Some(action));
                        Some(action)
                    } else {
                        None
                    }
                }
                UiInput::Shortcut(action) => Some(action),
            };
            let Some(action) = action else { continue };
            if !status.live
                && matches!(
                    action,
                    UiAction::ReturnNative | UiAction::OpenWebsiteInBrowser
                )
            {
                continue;
            }
            if self.state.rebind.take().is_some() {
                status.notice = None;
            }
            if status.live {
                if action == UiAction::ToggleMenu {
                    self.perform_command(
                        UiCommand::ToggleControls,
                        interface,
                        status,
                        live,
                        release,
                    );
                    continue;
                }
                if matches!(
                    action,
                    UiAction::Flight
                        | UiAction::Guide
                        | UiAction::Controls
                        | UiAction::Keyboard
                        | UiAction::Mouse
                        | UiAction::Display
                        | UiAction::About
                        | UiAction::ReplayGuide
                ) {
                    self.return_native(interface, status, live);
                }
            }
            if matches!(action, UiAction::About | UiAction::Back) {
                release.retry();
                status.release = release.status();
            }
            if let Some(command) = interface.activate(action) {
                self.perform_command(command, interface, status, live, release);
            }
        }
        status.rebind = self.state.rebind.get();
        status.travel_optimization_preview = self
            .state
            .pointer
            .get()
            .and_then(|[x, _]| self.state.travel_optimization_drag(x))
            .and_then(|action| match action {
                UiAction::SetTravelOptimization(level) => Some(level),
                _ => None,
            });
    }

    fn perform_command(
        &self,
        command: UiCommand,
        interface: &mut Interface,
        status: &mut UiStatus,
        live: &mut LiveView,
        release: &mut ReleaseCheck,
    ) {
        match command {
            UiCommand::Minimize => unsafe {
                let _ = ShowWindow(self.handle, SW_MINIMIZE);
            },
            UiCommand::ToggleMaximize => unsafe {
                let action = if IsZoomed(self.handle).as_bool() {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                };
                let _ = ShowWindow(self.handle, action);
            },
            UiCommand::Close => self.state.closing.set(true),
            UiCommand::ToggleControls => {
                if status.live {
                    if status.live_controls_ready {
                        let _ = live.toggle_controls();
                    }
                } else {
                    interface.activate(UiAction::ToggleMenu);
                }
            }
            UiCommand::ToggleJourney => self.state.toggle_journey(),
            UiCommand::DeepField(action) => status.deep_field_action = Some(action),
            UiCommand::FormationStudio(action) => status.studio_action = Some(action),
            UiCommand::Capture(action) => status.capture_action = Some(action),
            UiCommand::Slower => self
                .state
                .journey_settings
                .borrow_mut()
                .push(JourneySetting::Slower),
            UiCommand::Faster => self
                .state
                .journey_settings
                .borrow_mut()
                .push(JourneySetting::Faster),
            UiCommand::SetTravelOptimization(level) => {
                status.travel_optimization = level.min(100);
                status.travel_settings_notice =
                    save_travel_optimization(status.travel_optimization)
                        .err()
                        .map(|_| "Travel optimization applies to this session only.");
            }
            UiCommand::CycleRoute => self
                .state
                .journey_settings
                .borrow_mut()
                .push(JourneySetting::CycleRoute),
            UiCommand::CycleCameraAngle => self
                .state
                .journey_settings
                .borrow_mut()
                .push(JourneySetting::CycleCameraAngle),
            UiCommand::Reset => self.state.reset.set(true),
            UiCommand::Rebind(index) => {
                self.state.clear_flight_input();
                self.state.rebind.set(Some(index));
                status.notice = None;
            }
            UiCommand::ResetBindings => {
                let mut bindings = self.state.bindings.borrow_mut();
                match bindings.reset() {
                    Ok(()) => {
                        status.bindings = shortcut_rows(&bindings);
                        status.notice = Some("Default shortcuts restored".into());
                        self.state.clear_flight_input();
                    }
                    Err(error) => status.notice = Some(error.to_string()),
                }
            }
            UiCommand::CycleInterfaceScale => {
                status.interface_scale = status.interface_scale.next();
                status.notice = status
                    .interface_scale
                    .save()
                    .err()
                    .map(|error| format!("Interface scale changed for this session. {error}"));
                self.state.geometry_changed();
            }
            UiCommand::OpenLive => {
                release.retry();
                status.release = release.status();
                status.live = true;
                status.live_failed = false;
                status.live_controls_ready = false;
                status.live_owns_caption = false;
                status.notice = None;
                self.state.clear_flight_input();
            }
            UiCommand::OpenCommunity | UiCommand::OpenGithub | UiCommand::OpenStore => {
                let target = match command {
                    UiCommand::OpenCommunity => Destination::Community,
                    UiCommand::OpenGithub => Destination::Github,
                    _ => Destination::Store,
                };
                status.notice = official::open_external(target)
                    .err()
                    .map(|error| error.message().to_string());
            }
            UiCommand::OpenWebPolicies | UiCommand::OpenWebsiteInBrowser => {
                let destination = if command == UiCommand::OpenWebPolicies {
                    Destination::WebPolicies
                } else if status.release.verified() {
                    Destination::Website
                } else {
                    return;
                };
                status.notice = official::open_external(destination)
                    .err()
                    .map(|error| error.message().to_string());
            }
            UiCommand::ReturnNative => self.return_native(interface, status, live),
        }
    }

    fn align_live(&self, live: &mut LiveView, status: &mut UiStatus, rect: UiRect) {
        let bounds = [
            rect.left.round() as i32,
            rect.top.round() as i32,
            rect.right.round() as i32,
            rect.bottom.round() as i32,
        ];
        let aligned = if self.state.live_bounds.get().is_none() {
            live.show(bounds)
        } else {
            live.resize(bounds)
        };
        let result = aligned.and_then(|()| {
            if self.state.live_parent_moved.replace(false) {
                live.parent_moved()?;
            }
            Ok(())
        });
        if let Err(error) = result {
            self.state.live_bounds.set(None);
            status.live_failed = true;
            status.notice = Some(error.message().to_string());
        } else {
            self.state.live_bounds.set(Some(bounds));
        }
    }

    fn update_live_title(&self, web_caption: bool) -> bool {
        let owned_caption = self
            .state
            .layout
            .borrow()
            .as_ref()
            .is_some_and(|layout| layout.web_caption);
        if web_caption != owned_caption {
            let title = if web_caption {
                w!("PixShell · o0space0o.app")
            } else {
                w!("PixShell")
            };
            if let Err(error) = unsafe { SetWindowTextW(self.handle, title) } {
                let _ = writeln!(
                    std::io::stderr().lock(),
                    "PixShell could not set the window title. {error}"
                );
            }
        }
        web_caption != owned_caption
    }

    fn publish_layout(&self, [width, height]: [u32; 2], layout: UiLayout, interface: &Interface) {
        let focused = interface.focused_action(&layout);
        let focus = layout
            .controls
            .iter()
            .position(|item| Some(item.action) == focused);
        let controls = layout
            .controls
            .iter()
            .map(|item| accessibility::Control {
                name: item.label.clone(),
                bounds: ui_bounds(item.rect),
            })
            .collect();
        let description = layout.description.clone();
        self.state.layout.replace(Some(layout));
        self.state.layout_current.set(true);
        self.state.access.update(
            self.handle,
            [0, 0, width as i32, height as i32],
            controls,
            description,
            focus,
        );
    }

    fn return_native(&self, interface: &mut Interface, status: &mut UiStatus, live: &mut LiveView) {
        live.hide();
        interface.return_from_live();
        status.live = false;
        status.live_failed = false;
        status.live_controls_ready = false;
        status.live_owns_caption = false;
        status.notice = None;
        self.state.live_bounds.set(None);
        self.state.clear_flight_input();
        unsafe {
            let _ = SetFocus(Some(self.handle));
        }
    }
}

fn ui_bounds(rect: UiRect) -> [i32; 4] {
    let left = rect.left.round() as i32;
    let top = rect.top.round() as i32;
    [
        left,
        top,
        rect.right.round() as i32 - left,
        rect.bottom.round() as i32 - top,
    ]
}

fn shortcut_rows(bindings: &Bindings) -> Vec<(String, String)> {
    Action::ALL
        .into_iter()
        .map(|action| (action.name().into(), bindings.key_label(action)))
        .collect()
}

impl Drop for Window {
    fn drop(&mut self) {
        drop(self.raw_mouse.take());
        unsafe {
            let _ = DestroyWindow(self.handle);
        }
    }
}

struct WindowClass(HINSTANCE);

impl WindowClass {
    fn register(instance: HINSTANCE) -> Result<Self> {
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS_NAME,
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
            ..Default::default()
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(Error::from_thread());
        }
        Ok(Self(instance))
    }
}

impl Drop for WindowClass {
    fn drop(&mut self) {
        unsafe {
            let _ = UnregisterClassW(CLASS_NAME, Some(self.0));
        }
    }
}

fn monitor_work_area(monitor: HMONITOR) -> Result<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return Err(Error::new(E_FAIL, "Unable to read display dimensions."));
    }
    Ok(info.rcWork)
}

fn rect_size(bounds: RECT) -> [i32; 2] {
    [
        bounds.right.saturating_sub(bounds.left).max(0),
        bounds.bottom.saturating_sub(bounds.top).max(0),
    ]
}

fn window_dpi(hwnd: HWND) -> u32 {
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => REFERENCE_DPI,
        dpi => dpi,
    }
}

fn dpi_pixels(dip: i32, dpi: u32) -> i32 {
    let reference = i64::from(REFERENCE_DPI);
    ((i64::from(dip) * i64::from(dpi) + reference / 2) / reference) as i32
}

fn initial_window_bounds(work: RECT, dpi: u32) -> RECT {
    let [available_width, available_height] = rect_size(work);
    let width = (available_width * 4 / 5)
        .min(dpi_pixels(1440, dpi))
        .max(available_width.min(dpi_pixels(720, dpi)));
    let height = (available_height * 4 / 5)
        .min(dpi_pixels(900, dpi))
        .max(available_height.min(dpi_pixels(540, dpi)));
    let left = work.left + (available_width - width) / 2;
    let top = work.top + (available_height - height) / 2;
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

fn set_window_limits(limits: &mut MINMAXINFO, work: Option<RECT>, dpi: u32) {
    let texture_limit = D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION as i32;
    let [mut min_width, mut min_height] =
        MIN_WINDOW_DIP.map(|dip| dpi_pixels(dip, dpi).min(texture_limit));
    if let Some(work) = work {
        let [width, height] = rect_size(work);
        min_width = min_width.min(width);
        min_height = min_height.min(height);
    }
    limits.ptMinTrackSize = POINT {
        x: min_width,
        y: min_height,
    };
    // Let Windows translate max position/size between monitors. The actual
    // maximized client rectangle follows the target monitor in WM_NCCALCSIZE.
    limits.ptMaxTrackSize.x = limits.ptMaxTrackSize.x.clamp(min_width, texture_limit);
    limits.ptMaxTrackSize.y = limits.ptMaxTrackSize.y.clamp(min_height, texture_limit);
}

struct RawMouse;

impl RawMouse {
    const DEVICE: RAWINPUTDEVICE = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: windows::Win32::UI::Input::RAWINPUTDEVICE_FLAGS(0),
        hwndTarget: HWND(std::ptr::null_mut()),
    };

    fn register(hwnd: HWND) -> Result<Self> {
        let device = RAWINPUTDEVICE {
            hwndTarget: hwnd,
            ..Self::DEVICE
        };
        unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32)? };
        Ok(Self)
    }

    fn read(handle: isize) -> Option<(i32, i32)> {
        let mut input = RAWINPUT::default();
        let mut length = size_of::<RAWINPUT>() as u32;
        let read = unsafe {
            GetRawInputData(
                HRAWINPUT(handle as *mut c_void),
                RID_INPUT,
                Some((&mut input as *mut RAWINPUT).cast()),
                &mut length,
                size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        if read != size_of::<RAWINPUT>() as u32 || input.header.dwType != RIM_TYPEMOUSE.0 {
            return None;
        }
        let mouse = unsafe { input.data.mouse };
        (mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0).then_some((mouse.lLastX, mouse.lLastY))
    }
}

impl Drop for RawMouse {
    fn drop(&mut self) {
        let device = RAWINPUTDEVICE {
            dwFlags: RIDEV_REMOVE,
            ..Self::DEVICE
        };
        unsafe {
            let _ = RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32);
        }
    }
}

#[derive(Default)]
struct WindowState {
    studio_editing: Cell<bool>,
    closing: Cell<bool>,
    redraw: Cell<bool>,
    animation_preference_changed: Cell<bool>,
    layout_current: Cell<bool>,
    live_parent_moved: Cell<bool>,
    minimized: Cell<bool>,
    keys: Cell<u32>,
    pressed: Cell<u32>,
    reset: Cell<bool>,
    journey_toggle: Cell<bool>,
    journey_settings: RefCell<Vec<JourneySetting>>,
    dragging: Cell<bool>,
    look: Cell<[f64; 2]>,
    pointer: Cell<Option<[f32; 2]>>,
    mouse_tracking: Cell<Option<PointerSpace>>,
    click: Cell<Option<UiAction>>,
    ui_inputs: RefCell<Vec<UiInput>>,
    layout: RefCell<Option<UiLayout>>,
    bindings: RefCell<Bindings>,
    rebind: Cell<Option<usize>>,
    live_bounds: Cell<Option<[i32; 4]>>,
    access: accessibility::Tree,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PointerSpace {
    Client,
    Caption,
}

enum UiInput {
    StudioText(char),
    Activate(UiAction),
    Shortcut(UiAction),
    Focus(UiAction),
    Tab(bool),
    LiveFocusExit(bool),
    Enter,
    Rebind(u16),
}

enum JourneySetting {
    Slower,
    Faster,
    CycleRoute,
    CycleCameraAngle,
}

impl WindowState {
    fn caption_hit(&self, point: POINT, bounds: RECT, dpi: u32) -> CaptionHit {
        let [width, height] = rect_size(bounds).map(|size| size as u32);
        let point = [point.x as f32, point.y as f32];
        let layout = self.layout.borrow();
        if layout.as_ref().is_some_and(|layout| layout.web_caption) {
            return CaptionHit::Client;
        }
        if let Some(layout) = layout.as_ref()
            && self.layout_current.get()
            && layout.matches_geometry([width, height], dpi)
        {
            return layout.caption_hit(point);
        }
        let live = layout.as_ref().is_some_and(|layout| layout.live);
        let preference = layout
            .as_ref()
            .map_or_else(InterfaceScale::default, |layout| layout.interface_scale);
        caption_hit_after_resize(width, height, dpi, preference, live, point)
    }

    fn geometry_changed(&self) {
        self.layout_current.set(false);
        self.click.set(None);
        self.redraw.set(true);
    }

    fn action_at(&self, position: [f32; 2]) -> Option<UiAction> {
        if !self.layout_current.get() {
            return None;
        }
        self.layout
            .borrow()
            .as_ref()
            .and_then(|layout| layout.action_at(position))
    }

    fn travel_optimization_drag(&self, x: f32) -> Option<UiAction> {
        if !self.layout_current.get()
            || !matches!(self.click.get(), Some(UiAction::SetTravelOptimization(_)))
        {
            return None;
        }
        self.layout
            .borrow()
            .as_ref()
            .and_then(|layout| layout.travel_optimization_at(x))
    }

    fn update_pointer(&self, hwnd: HWND, point: POINT, space: PointerSpace) {
        self.pointer.set(Some([point.x as f32, point.y as f32]));
        if self.mouse_tracking.get() != Some(space) {
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: if space == PointerSpace::Caption {
                    TME_LEAVE | TME_NONCLIENT
                } else {
                    TME_LEAVE
                },
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            if unsafe { TrackMouseEvent(&mut tracking) }.is_ok() {
                self.mouse_tracking.set(Some(space));
            }
        }
    }

    fn pointer_left(&self, space: PointerSpace) {
        if self.mouse_tracking.get() == Some(space) {
            self.pointer.set(None);
            self.mouse_tracking.set(None);
            if !matches!(
                self.click.get(),
                Some(UiAction::ToggleMaximize | UiAction::SetTravelOptimization(_))
            ) {
                self.click.set(None);
            }
        }
    }

    fn queue(&self, input: UiInput) {
        self.ui_inputs.borrow_mut().push(input);
        self.redraw.set(true);
    }

    fn key_down(&self, key: u16, repeated: bool) {
        if self.rebind.get().is_some() {
            if !repeated {
                self.queue(UiInput::Rebind(key));
            }
            return;
        }
        if key == VK_TAB.0 {
            self.queue(UiInput::Tab(unsafe { GetKeyState(VK_SHIFT.0.into()) } < 0));
            return;
        }
        if key == VK_ESCAPE.0
            && self
                .layout
                .borrow()
                .as_ref()
                .is_some_and(UiLayout::is_formation_studio)
        {
            if !repeated {
                self.queue(UiInput::Shortcut(UiAction::BackToUniverse));
            }
            return;
        }
        let action = self.bindings.borrow().action(key);
        if key == VK_RETURN.0 || (key == VK_SPACE.0 && action.is_none()) {
            if !repeated {
                self.queue(UiInput::Enter);
            }
            return;
        }
        let Some(action) = action else {
            return;
        };
        if action.is_flight() {
            let bit = action.bit();
            let previous = self.keys.replace(self.keys.get() | bit);
            if !matches!(action, Action::Boost | Action::Cruise) {
                self.pressed.set(self.pressed.get() | (bit & !previous));
            }
        } else if !repeated {
            match action {
                Action::Reset => self.reset.set(true),
                Action::Journey => self.toggle_journey(),
                Action::Slower => self
                    .journey_settings
                    .borrow_mut()
                    .push(JourneySetting::Slower),
                Action::Faster => self
                    .journey_settings
                    .borrow_mut()
                    .push(JourneySetting::Faster),
                Action::Menu => self.queue(UiInput::Shortcut(UiAction::ToggleMenu)),
                Action::Guide => self.queue(UiInput::Shortcut(UiAction::ReplayGuide)),
                Action::Exit => self.closing.set(true),
                _ => {}
            }
        }
    }

    fn toggle_journey(&self) {
        self.journey_toggle.set(!self.journey_toggle.get());
    }

    fn clear_flight_input(&self) {
        self.keys.set(0);
        self.pressed.set(0);
        self.look.set([0.0; 2]);
    }

    fn discard_travel_input(&self) {
        self.clear_flight_input();
        self.reset.set(false);
        self.journey_toggle.set(false);
        self.journey_settings.borrow_mut().clear();
        if self.dragging.replace(false) {
            let _ = unsafe { ReleaseCapture() };
        }
    }

    fn update_native_flight(
        &self,
        camera: &mut Camera,
        journey: &mut Journey,
        seconds: f64,
        studio_open: bool,
        studio_was_open: bool,
        speed_scale: Option<f64>,
    ) {
        for setting in self.journey_settings.borrow_mut().drain(..) {
            match setting {
                JourneySetting::Slower => journey.slower(),
                JourneySetting::Faster => journey.faster(),
                JourneySetting::CycleRoute => journey.cycle_style(),
                JourneySetting::CycleCameraAngle => journey.cycle_view_angle(),
            }
        }
        if studio_open {
            if !studio_was_open {
                camera.stop_motion();
            }
            self.discard_travel_input();
        } else {
            self.step_flight(camera, journey, seconds, speed_scale);
        }
    }

    fn step_flight(
        &self,
        camera: &mut Camera,
        journey: &mut Journey,
        seconds: f64,
        speed_scale: Option<f64>,
    ) {
        let reset = self.reset.replace(false);
        let keys = self.keys.get() | self.pressed.replace(0);
        let (translation, rotation, speed) = flight_input(keys);
        let [yaw, pitch] = self.look.replace([0.0; 2]);
        let toggle = self.journey_toggle.replace(false);
        let manual = translation != [0.0; 3] || rotation != [0.0; 3] || yaw != 0.0 || pitch != 0.0;
        if reset {
            *camera = Camera::default();
        }
        if reset || manual {
            journey.stop();
        } else if toggle {
            journey.toggle(camera);
        }
        if yaw != 0.0 || pitch != 0.0 {
            camera.queue_look(yaw, pitch);
        }
        if journey.is_active() {
            advance_journey(camera, journey, speed_scale, seconds);
        } else if manual || camera.is_moving() {
            let speed = speed_scale.map_or(speed, |scale| speed.min(256.0) * scale);
            camera.step(
                translation,
                rotation,
                speed * journey.manual_speed_ratio(),
                seconds,
            );
        }
    }
}

fn mouse_point(value: LPARAM) -> POINT {
    POINT {
        x: i32::from(value.0 as i16),
        y: i32::from((value.0 >> 16) as i16),
    }
}

fn resize_hit(point: POINT, bounds: RECT, thickness: i32) -> u32 {
    let horizontal = if point.x < thickness {
        -1
    } else {
        i32::from(point.x >= bounds.right - thickness)
    };
    let vertical = if point.y < thickness {
        -1
    } else {
        i32::from(point.y >= bounds.bottom - thickness)
    };
    match (horizontal, vertical) {
        (-1, -1) => HTTOPLEFT,
        (1, -1) => HTTOPRIGHT,
        (-1, 1) => HTBOTTOMLEFT,
        (1, 1) => HTBOTTOMRIGHT,
        (-1, _) => HTLEFT,
        (1, _) => HTRIGHT,
        (_, -1) => HTTOP,
        (_, 1) => HTBOTTOM,
        _ => HTCLIENT,
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // The Window owns this allocation until DestroyWindow returns. Cells allow synchronous re-entry.
    if message == WM_NCCREATE {
        let create = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        }
    }
    let state = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState).as_ref() };
    if let Some(state) = state {
        match message {
            WM_CLOSE => {
                state.closing.set(true);
                return LRESULT(0);
            }
            WM_GETOBJECT if lparam.0 as i32 == OBJID_CLIENT.0 => {
                return state.access.object(hwnd, wparam);
            }
            official::LIVE_FOCUS_EXIT => {
                state.queue(UiInput::LiveFocusExit(wparam.0 != 0));
                return LRESULT(0);
            }
            official::LIVE_CAPTION_WAKE => {
                state.redraw.set(true);
                return LRESULT(0);
            }
            accessibility::INVOKE | accessibility::FOCUS => {
                if state.layout_current.get()
                    && state.access.accepts(lparam.0 as u32, wparam.0)
                    && let Some(control) = state
                        .layout
                        .borrow()
                        .as_ref()
                        .and_then(|layout| layout.controls.get(wparam.0))
                {
                    if message == accessibility::FOCUS {
                        state.queue(UiInput::Focus(control.action));
                    } else {
                        state.queue(UiInput::Activate(control.action));
                    }
                }
                return LRESULT(0);
            }
            WM_NCDESTROY => unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            },
            WM_SIZE => {
                state.minimized.set(wparam.0 == SIZE_MINIMIZED as usize);
                state.geometry_changed();
                return LRESULT(0);
            }
            WM_MOVE | WM_MOVING => {
                state.live_parent_moved.set(true);
                state.redraw.set(true);
            }
            WM_DISPLAYCHANGE => state.geometry_changed(),
            WM_SETTINGCHANGE => {
                state.animation_preference_changed.set(true);
                state.redraw.set(true);
            }
            WM_DPICHANGED => {
                let rect = unsafe { *(lparam.0 as *const RECT) };
                let [width, height] = rect_size(rect);
                state.geometry_changed();
                state.live_parent_moved.set(true);
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rect.left,
                        rect.top,
                        width,
                        height,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                return LRESULT(0);
            }
            WM_NCCALCSIZE => {
                let proposed = if wparam.0 != 0 {
                    unsafe { &mut (*(lparam.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0] }
                } else {
                    unsafe { &mut *(lparam.0 as *mut RECT) }
                };
                if unsafe { IsZoomed(hwnd) }.as_bool() {
                    let monitor = unsafe { MonitorFromRect(proposed, MONITOR_DEFAULTTONEAREST) };
                    if let Ok(work) = monitor_work_area(monitor) {
                        *proposed = work;
                    }
                }
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
                let limits = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                set_window_limits(limits, monitor_work_area(monitor).ok(), window_dpi(hwnd));
                return LRESULT(0);
            }
            WM_NCHITTEST => {
                let mut point = mouse_point(lparam);
                if unsafe { ScreenToClient(hwnd, &mut point) }.as_bool() {
                    let mut bounds = RECT::default();
                    if unsafe { GetClientRect(hwnd, &mut bounds) }.is_ok() {
                        let dpi = window_dpi(hwnd);
                        if !unsafe { IsZoomed(hwnd) }.as_bool() {
                            let edge = dpi_pixels(7, dpi).max(1);
                            let result = resize_hit(point, bounds, edge);
                            if result != HTCLIENT {
                                return LRESULT(result as isize);
                            }
                        }
                        match state.caption_hit(point, bounds, dpi) {
                            CaptionHit::Drag => return LRESULT(HTCAPTION as isize),
                            CaptionHit::Maximize => return LRESULT(HTMAXBUTTON as isize),
                            CaptionHit::Client => {}
                        }
                    }
                }
                return LRESULT(HTCLIENT as isize);
            }
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                unsafe {
                    BeginPaint(hwnd, &mut paint);
                    let _ = EndPaint(hwnd, &paint);
                }
                state.redraw.set(true);
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_KEYDOWN => {
                let key = wparam.0 as u16;
                let repeated = lparam.0 & (1 << 30) != 0;
                if (key == VK_F8.0 || key == VK_F9.0)
                    && unsafe { GetKeyState(VK_CONTROL.0.into()) } < 0
                {
                    if !repeated {
                        let action = if key == VK_F8.0 {
                            capture::Action::Screenshot
                        } else {
                            capture::Action::Video
                        };
                        state.queue(UiInput::Shortcut(UiAction::Capture(action)));
                    }
                } else if !state.studio_editing.get() {
                    state.key_down(key, repeated);
                }
                return LRESULT(0);
            }
            WM_CHAR if state.studio_editing.get() => {
                if let Some(character) = char::from_u32(wparam.0 as u32) {
                    state.queue(UiInput::StudioText(character));
                }
                return LRESULT(0);
            }
            WM_KEYUP | WM_SYSKEYUP => {
                if let Some(action) = state.bindings.borrow().action(wparam.0 as u16) {
                    state.keys.set(state.keys.get() & !action.bit());
                }
                if message == WM_KEYUP {
                    return LRESULT(0);
                }
            }
            WM_MOUSEMOVE => {
                state.update_pointer(hwnd, mouse_point(lparam), PointerSpace::Client);
                if matches!(state.click.get(), Some(UiAction::SetTravelOptimization(_))) {
                    state.redraw.set(true);
                }
            }
            WM_NCMOUSEMOVE => {
                let mut point = mouse_point(lparam);
                if unsafe { ScreenToClient(hwnd, &mut point) }.as_bool() {
                    state.update_pointer(hwnd, point, PointerSpace::Caption);
                }
            }
            WM_MOUSELEAVE => state.pointer_left(PointerSpace::Client),
            WM_NCMOUSELEAVE => state.pointer_left(PointerSpace::Caption),
            WM_NCLBUTTONDOWN if wparam.0 == HTMAXBUTTON as usize => {
                unsafe { SetCapture(hwnd) };
                if unsafe { GetCapture() } == hwnd {
                    state.click.set(Some(UiAction::ToggleMaximize));
                    return LRESULT(0);
                }
            }
            WM_LBUTTONDOWN => {
                let point = mouse_point(lparam);
                let action = state.action_at([point.x as f32, point.y as f32]);
                if matches!(action, Some(UiAction::SetTravelOptimization(_))) {
                    unsafe { SetCapture(hwnd) };
                    state.update_pointer(hwnd, point, PointerSpace::Client);
                    state.redraw.set(true);
                }
                state.click.set(action);
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let point = mouse_point(lparam);
                let action = state.action_at([point.x as f32, point.y as f32]);
                let travel = state.travel_optimization_drag(point.x as f32);
                let pressed = state.click.replace(None);
                if matches!(
                    pressed,
                    Some(UiAction::ToggleMaximize | UiAction::SetTravelOptimization(_))
                ) && unsafe { GetCapture() } == hwnd
                {
                    let _ = unsafe { ReleaseCapture() };
                }
                if let Some(action) =
                    travel.or_else(|| action.filter(|&action| Some(action) == pressed))
                {
                    state.queue(UiInput::Activate(action));
                }
                return LRESULT(0);
            }
            WM_RBUTTONDOWN => {
                let point = mouse_point(lparam);
                if !state.layout_current.get()
                    || state.layout.borrow().as_ref().is_some_and(|layout| {
                        layout.is_formation_studio()
                            || layout.contains_panel([point.x as f32, point.y as f32])
                    })
                {
                    return LRESULT(0);
                }
                unsafe {
                    SetCapture(hwnd);
                }
                state.dragging.set(unsafe { GetCapture() } == hwnd);
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                if state.dragging.replace(false) {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                state.dragging.set(false);
                if matches!(
                    state.click.replace(None),
                    Some(UiAction::SetTravelOptimization(_))
                ) {
                    state.redraw.set(true);
                }
            }
            WM_KILLFOCUS => {
                state.clear_flight_input();
                state.journey_toggle.set(false);
                state.journey_settings.borrow_mut().clear();
                state.look.set([0.0; 2]);
                if (state.dragging.replace(false)
                    || matches!(
                        state.click.replace(None),
                        Some(UiAction::SetTravelOptimization(_))
                    ))
                    && unsafe { GetCapture() } == hwnd
                {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
            }
            WM_INPUT if state.dragging.get() => {
                if let Some((x, y)) = RawMouse::read(lparam.0) {
                    let [yaw, pitch] = state.look.get();
                    state.look.set([
                        yaw + f64::from(x) * MOUSE_RADIANS_PER_COUNT,
                        pitch - f64::from(y) * MOUSE_RADIANS_PER_COUNT,
                    ]);
                }
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn flight_input(keys: u32) -> ([f64; 3], [f64; 3], f64) {
    let down = |action: Action| u8::from(keys & action.bit() != 0) as f64;
    let speed = match (down(Action::Cruise) != 0.0, down(Action::Boost) != 0.0) {
        (true, true) => LONG_RANGE_SPEED_SCALE,
        (true, false) => INTERGALACTIC_SPEED_SCALE,
        (false, true) => 8.0,
        (false, false) => 1.0,
    };
    (
        [
            down(Action::Right) - down(Action::Left),
            down(Action::Up) - down(Action::Down),
            down(Action::Forward) - down(Action::Backward),
        ],
        [
            down(Action::PitchUp) - down(Action::PitchDown),
            down(Action::YawRight) - down(Action::YawLeft),
            down(Action::RollClockwise) - down(Action::RollCounterclockwise),
        ],
        speed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, OnceLock};

    static WINDOW_REVIEW: Mutex<()> = Mutex::new(());

    fn configure_review_dpi() -> Result<()> {
        static DPI: OnceLock<Result<()>> = OnceLock::new();
        DPI.get_or_init(|| unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
        })
        .clone()
    }

    fn write_review_png(path: &std::path::Path, size: [u32; 2], pixels: &[u32]) {
        let file = std::fs::File::create(path).unwrap();
        let mut encoder = png::Encoder::new(file, size[0], size[1]);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let rgb: Vec<u8> = pixels
            .iter()
            .flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8])
            .collect();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&rgb).unwrap();
        writer.finish().unwrap();
    }

    #[test]
    fn initial_window_scales_and_centers_on_a_secondary_work_area() {
        let work = RECT {
            left: -3840,
            top: -40,
            right: 0,
            bottom: 2120,
        };
        let standard = initial_window_bounds(work, 96);
        assert_eq!(rect_size(standard), [1440, 900]);
        let high_dpi = initial_window_bounds(work, 192);
        assert_eq!(rect_size(high_dpi), [2880, 1728]);
        assert_eq!((high_dpi.left, high_dpi.top), (-3360, 176));
    }

    #[test]
    fn native_track_limits_respect_available_work_and_leave_maximize_translation_to_windows() {
        let mut limits = MINMAXINFO {
            ptMaxSize: POINT { x: 1932, y: 1052 },
            ptMaxPosition: POINT { x: -6, y: -6 },
            ptMaxTrackSize: POINT { x: 32_000, y: 8000 },
            ..Default::default()
        };
        for (dpi, minimum) in [(96, (640, 480)), (192, (1280, 960))] {
            set_window_limits(&mut limits, None, dpi);
            assert_eq!((limits.ptMinTrackSize.x, limits.ptMinTrackSize.y), minimum);
        }
        let work = RECT {
            left: -700,
            top: -60,
            right: -80,
            bottom: 410,
        };
        for dpi in [96, 192] {
            set_window_limits(&mut limits, Some(work), dpi);
            assert_eq!(
                (limits.ptMinTrackSize.x, limits.ptMinTrackSize.y),
                (620, 470)
            );
        }
        assert_eq!((limits.ptMaxSize.x, limits.ptMaxSize.y), (1932, 1052));
        assert_eq!((limits.ptMaxPosition.x, limits.ptMaxPosition.y), (-6, -6));
        assert_eq!(
            limits.ptMaxTrackSize.x,
            D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION as i32
        );
    }

    #[test]
    fn resize_rejects_stale_client_hits_and_keeps_the_native_snap_target() {
        let state = WindowState::default();
        let mut ui = Interface::new();
        let status = UiStatus::default();
        state
            .layout
            .replace(Some(ui.layout(1040, 690, 96, &status)));
        state.layout_current.set(true);
        assert_eq!(state.action_at([1020.0, 22.0]), Some(UiAction::Close));
        state.geometry_changed();
        assert_eq!(state.action_at([1020.0, 22.0]), None);
        let bounds = RECT {
            left: 0,
            top: 0,
            right: 640,
            bottom: 360,
        };
        let point = POINT { x: 590, y: 12 };
        assert_eq!(state.caption_hit(point, bounds, 144), CaptionHit::Maximize);
        state
            .layout
            .replace(Some(ui.layout(640, 360, 144, &status)));
        state.layout_current.set(true);
        assert_eq!(state.caption_hit(point, bounds, 144), CaptionHit::Maximize);
    }
    use crate::camera::dot;
    use crate::deep_sky::DeepSky;
    use crate::render::SoftwareRaster;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_A, VK_J};

    #[test]
    fn flight_keys_preserve_signed_axes_and_cancel_opposites() {
        let keys = Action::Left.bit()
            | Action::Up.bit()
            | Action::Forward.bit()
            | Action::Backward.bit()
            | Action::PitchDown.bit()
            | Action::YawRight.bit()
            | Action::RollClockwise.bit()
            | Action::Boost.bit();
        assert_eq!(
            flight_input(keys),
            ([-1.0, 1.0, 0.0], [-1.0, 1.0, 1.0], 8.0)
        );
        assert_eq!(flight_input(0), ([0.0; 3], [0.0; 3], 1.0));
        assert_eq!(
            flight_input(Action::Cruise.bit()).2,
            INTERGALACTIC_SPEED_SCALE
        );
        assert_eq!(
            flight_input(keys | Action::Cruise.bit()).2,
            LONG_RANGE_SPEED_SCALE
        );
    }

    #[test]
    fn formation_studio_pauses_position_and_resumes_the_previous_journey() {
        let state = WindowState::default();
        let mut camera = Camera::default();
        camera.step([0.0, 0.0, 1.0], [0.0, 0.1, 0.0], 1.0, 0.5);
        let mut journey = Journey::new(73);
        journey.toggle(&camera);
        let before = camera.sector_position();
        let forward = camera.view().forward;

        state.update_native_flight(&mut camera, &mut journey, 0.05, true, false, None);
        state.keys.set(Action::Forward.bit());
        state.journey_toggle.set(true);
        state.reset.set(true);
        for _ in 0..60 {
            state.update_native_flight(&mut camera, &mut journey, 0.05, true, true, None);
        }
        assert!(journey.is_active());
        assert_eq!(camera.sector_position(), before);
        assert_eq!(camera.view().forward, forward);
        assert!(!camera.is_moving());

        state.update_native_flight(&mut camera, &mut journey, 0.05, false, true, None);
        assert!(journey.is_active());
        assert_ne!(camera.sector_position(), before);
    }

    #[test]
    fn navigation_settings_take_effect_in_manual_flight() {
        let state = WindowState::default();
        let mut baseline = Camera::default();
        let mut faster = Camera::default();
        let mut cruise = Journey::new(73);
        let mut adjusted = Journey::new(73);
        state.keys.set(Action::Forward.bit());
        state.update_native_flight(&mut baseline, &mut cruise, 0.05, false, false, None);

        state.journey_settings.borrow_mut().extend([
            JourneySetting::Faster,
            JourneySetting::CycleRoute,
            JourneySetting::CycleCameraAngle,
        ]);
        state.update_native_flight(&mut faster, &mut adjusted, 0.05, false, false, None);

        assert!(!adjusted.is_active());
        assert!(adjusted.manual_speed_ratio() > cruise.manual_speed_ratio());
        assert_ne!(adjusted.style(), cruise.style());
        assert_ne!(adjusted.view_angle(), cruise.view_angle());
        assert!(faster.sector_position().1[2] > baseline.sector_position().1[2]);
    }

    #[test]
    #[ignore = "requires a native Direct3D 11 hardware adapter"]
    fn integrated_formation_studio_renders_local_review() -> Result<()> {
        use crate::formation_studio::{Action, Tab};
        use std::{fs, path::PathBuf};

        let _review = WINDOW_REVIEW.lock().unwrap();
        configure_review_dpi()?;
        let window = Window::create()?;
        let camera = Camera::default();
        let catalog = Sky::seeded(71);
        let mut renderer = gpu::Renderer::new(window.handle)?;
        let mut ui = Interface::new();
        ui.set_motion_enabled(false);
        ui.activate(UiAction::OpenUniverse);
        ui.activate(UiAction::OpenStudio);
        assert!(ui.inspecting_formation_studio());

        let root = std::env::var_os("PIXSHELL_STUDIO_REVIEW_DIR").map(PathBuf::from);
        let mut studio = formation_studio::Studio::for_universe(71);
        let mut flight = deep_field::Library::default();
        let mut status = UiStatus {
            renderer: Some(ExecutionMode::Gpu),
            capture: capture::Controller::default().status(),
            ..UiStatus::default()
        };
        studio.update(true, 0.0, false);
        studio.perform(Action::LoadOffline, window.handle, &mut flight, &camera);
        if let Some(directory) = &root {
            fs::create_dir_all(directory).unwrap();
            pixshell_formation::curated::library()
                .unwrap()
                .save(directory.join("Formation studies.deepfield"))
                .unwrap();
            let mut menu = Interface::new();
            menu.set_motion_enabled(false);
            for (size, action, name) in [
                (
                    [1440, 900],
                    UiAction::OpenUniverse,
                    "Universe navigation.png",
                ),
                ([1440, 900], UiAction::Controls, "Controls navigation.png"),
                ([640, 480], UiAction::OpenUniverse, "Compact navigation.png"),
                ([1440, 900], UiAction::OpenCapture, "Capture controls.png"),
                ([1920, 1080], UiAction::OpenNavigation, "Travel.png"),
                ([1920, 1080], UiAction::OpenCapture, "Capture.png"),
            ] {
                menu.activate(action);
                let mut stars = Vec::new();
                catalog.project_at(&camera, size[0], size[1], &mut stars, Motion::new(0.0));
                let sky_count = stars.len();
                let layout = menu.layout(size[0], size[1], 96, &status);
                menu.draw(&layout, &status, &mut stars)?;
                let pixels =
                    renderer.capture_with_formation(size[0], size[1], &stars, sky_count, None)?;
                write_review_png(&directory.join(name), size, &pixels);
            }
            let size = [1920, 1080];
            let mut stars = Vec::new();
            catalog.project_at(&camera, size[0], size[1], &mut stars, Motion::new(0.0));
            let pixels =
                renderer.capture_with_formation(size[0], size[1], &stars, stars.len(), None)?;
            write_review_png(&directory.join("Space.png"), size, &pixels);
        }
        let library = pixshell_formation::curated::library().unwrap();
        let solar = library
            .formations
            .iter()
            .position(|recipe| recipe.id == "solar-photosphere")
            .unwrap();
        for (size, target, tab, name) in [
            ([1920, 1080], 0, Tab::Library, "Formation studio.png"),
            ([1920, 1080], 0, Tab::Motion, "Orbital settings.png"),
            ([1440, 900], 0, Tab::Shape, "Spiral studio.png"),
            ([640, 480], 0, Tab::Library, "Compact studio.png"),
            ([1440, 900], solar, Tab::Shape, "Stellar studio.png"),
        ] {
            studio.perform(
                Action::Tab(Tab::Library),
                window.handle,
                &mut flight,
                &camera,
            );
            studio.perform(Action::Edit(0), window.handle, &mut flight, &camera);
            for character in (target + 1).to_string().chars().chain(['\r']) {
                studio.text_input(character);
            }
            studio.perform(Action::Tab(tab), window.handle, &mut flight, &camera);
            if tab == Tab::Motion {
                studio.perform(Action::PageNext, window.handle, &mut flight, &camera);
            }
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                status.studio = studio.update(true, 0.0, false);
                if status.studio.can_place {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "Studio preparation timed out: {}",
                    status.studio.notice
                );
                std::thread::sleep(Duration::from_millis(12));
            }
            if target == 0 && tab == Tab::Library {
                assert!(status.studio.selection.starts_with("Whirlpool study · "));
                assert!(
                    status
                        .studio
                        .rows
                        .iter()
                        .any(|row| row.label == "Identifier" && row.value == "whirlpool-study")
                );
            }
            let layout = ui.layout(size[0], size[1], 96, &status);
            let rect = layout
                .formation_studio_viewport()
                .expect("Studio should have a preview at this size");
            let preview = studio.preview(rect).expect("The active formation is ready");
            let mut stars = Vec::new();
            let sample_size = studio_sky_sample_size(size);
            catalog.project_at(
                &camera,
                sample_size[0],
                sample_size[1],
                &mut stars,
                Motion::new(0.0),
            );
            renderer.prepare_studio_sky(sample_size, &stars)?;
            stars.clear();
            preview.append_stars(&mut stars);
            studio.draw_guides(rect, &mut stars);
            ui.draw(&layout, &status, &mut stars)?;
            let pixels = renderer.capture_with_studio_sky(
                size[0],
                size[1],
                &stars,
                Some(&preview),
                studio_sky_viewport(rect),
            )?;
            let x = ((rect.left + rect.right) * 0.5) as usize;
            let y = ((rect.top + rect.bottom) * 0.5) as usize;
            assert_ne!(
                pixels[y * size[0] as usize + x] & 0x00ff_ffff,
                0,
                "The formation center must emit light."
            );
            if let Some(directory) = &root {
                write_review_png(&directory.join(name), size, &pixels);
            }
            println!(
                "{name} {} × {} on {}",
                size[0],
                size[1],
                renderer.adapter_name()
            );
        }
        assert!(studio.perform(Action::Place, window.handle, &mut flight, &camera));
        assert!(flight.placed_preview(&camera, [1440, 900]).is_some());

        studio.perform(Action::UseField, window.handle, &mut flight, &camera);
        let authored = studio
            .take_field_request()
            .expect("The studio supplied the edited library");
        assert_eq!(authored.formations.len(), 8);
        let mut field = FormationField::seeded(authored, &camera, 71);
        let size = [1440, 900];
        let deadline = Instant::now() + Duration::from_secs(30);
        while !field.ready() {
            field.update(&camera, size, 0.0);
            assert!(field.error().is_none(), "{:?}", field.error());
            assert!(Instant::now() < deadline, "Field preparation timed out");
            std::thread::sleep(Duration::from_millis(12));
        }
        let mut stars = Vec::new();
        let layers = field_layers(field.previews(&camera, size), &[], &mut stars);
        assert!(
            layers.len() >= 3,
            "The field should show multiple authored formations from home."
        );
        let pixels = renderer.capture_with_field(size[0], size[1], &stars, &layers)?;
        assert_eq!(pixels[0] & 0x00ff_ffff, 0, "The field starts from black.");
        assert!(
            pixels
                .iter()
                .filter(|pixel| **pixel & 0x00ff_ffff != 0)
                .count()
                > 1000
        );
        if let Some(directory) = &root {
            let mut encoder = png::Encoder::new(
                fs::File::create(directory.join("Custom Deep Field.png")).unwrap(),
                size[0],
                size[1],
            );
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            let rgb: Vec<u8> = pixels
                .iter()
                .flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8])
                .collect();
            writer.write_image_data(&rgb).unwrap();
            writer.finish().unwrap();
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires native Direct3D and PIXSHELL_SURVEY_REVIEW_PATH for review captures"]
    fn spiral_handoff_keeps_frames_continuous_across_pauses_and_reentry() -> Result<()> {
        use std::{path::PathBuf, thread};

        let _review = WINDOW_REVIEW.lock().unwrap();
        configure_review_dpi()?;
        let review_path = PathBuf::from(
            std::env::var_os("PIXSHELL_SURVEY_REVIEW_PATH").expect("Provide a review directory"),
        );
        let directory = review_path.parent().unwrap();
        let recipe = pixshell_formation::Recipe::spiral("transition-review", 0x47);
        let receding_scale = f64::from(recipe.scale_light_years) * 1_000.0 / 36.0;
        let library = Arc::new(
            pixshell_formation::DeepField::new("Spiral transition", vec![recipe]).unwrap(),
        );
        let home = Camera::default();
        let mut away = home.clone();
        away.look(std::f64::consts::PI, 0.0);
        let mut distant_camera = home.clone();
        distant_camera.step([0.0, 0.0, -1.0], [0.0; 3], receding_scale, 1.0);
        distant_camera.stop_motion();
        let size = [960, 540];
        let window = Window::create()?;
        let mut renderer = gpu::Renderer::new(window.handle)?;
        let mut field = FormationField::seeded(library, &home, 0x47);
        let mut distant = Vec::new();
        let mut particles = Vec::new();
        let mut frame = |field: &FormationField, camera: &Camera, include_detector: bool| {
            distant.clear();
            particles.clear();
            field.append_distant(camera, size, &mut distant);
            assert!(distant.len() <= 1, "One spiral produced multiple proxies");
            for point in &distant {
                assert_eq!(point.surface, 0, "An unresolved spiral had a surface");
                assert_eq!(point.radii[0], point.radii[1]);
                assert!(
                    point.radii[0] <= 0.5,
                    "An unresolved spiral grew in screen space"
                );
            }
            if !include_detector {
                distant.clear();
            }
            let layers = field_layers(field.previews(camera, size), &distant, &mut particles);
            renderer.capture_with_field(size[0], size[1], &particles, &layers)
        };

        // Inspect the sole authored source at distance without advancing
        // regional generation near the second camera.
        let distant_detection = frame(&field, &distant_camera, true)?;
        assert!(
            (1..=25).contains(&lit_pixel_count(&distant_detection)),
            "The distant spiral did not remain visible as a detector-sized point"
        );

        field.update(&away, size, 0.0);
        assert!(field.ready());
        field.update(&home, size, 0.0);
        let unresolved = frame(&field, &home, true)?;
        assert!(
            (1..=25).contains(&lit_pixel_count(&unresolved)),
            "A spiral at the close pose was missing or had an extended footprint before admission"
        );
        let deadline = Instant::now() + Duration::from_secs(30);
        while !field.frame_prepared() {
            assert!(field.error().is_none(), "{:?}", field.error());
            assert!(Instant::now() < deadline, "Volume preparation stalled");
            thread::sleep(Duration::from_millis(8));
            field.poll_preparation(&home);
        }
        assert_eq!(
            frame(&field, &home, true)?,
            unresolved,
            "A completed volume changed a held frame"
        );
        write_review_png(
            &directory.join("Spiral before admission.png"),
            size,
            &unresolved,
        );

        let mut previous = unresolved;
        let mut maximum_delta = 0;
        for index in 0..96 {
            field.update(&home, size, 1.0 / 60.0);
            let current = frame(&field, &home, true)?;
            let delta = previous
                .iter()
                .zip(&current)
                .map(|(&left, &right)| {
                    [0, 8, 16]
                        .into_iter()
                        .map(|shift| {
                            u64::from(((left >> shift) & 255).abs_diff((right >> shift) & 255))
                        })
                        .sum::<u64>()
                })
                .sum::<u64>();
            maximum_delta = maximum_delta.max(delta);
            if index == 32 {
                let volume_only = frame(&field, &home, false)?;
                assert!(
                    lit_pixel_count(&volume_only) > 100,
                    "The authored volume did not render during admission"
                );
                assert!(
                    current
                        .iter()
                        .zip(&volume_only)
                        .filter(|(actual, volume)| actual != volume)
                        .count()
                        <= 25,
                    "Extended light during admission did not come from the authored volume"
                );
                write_review_png(
                    &directory.join("Spiral during admission.png"),
                    size,
                    &current,
                );
                for _ in 0..4 {
                    field.update(&home, size, 0.0);
                }
                assert_eq!(
                    frame(&field, &home, true)?,
                    current,
                    "The paused transition advanced"
                );
            }
            previous = current;
        }
        assert!(!field.previews(&home, size).is_empty());
        assert_eq!(frame(&field, &home, false)?, previous);
        let settled_energy = previous.iter().copied().map(rgb_sum).sum::<u64>();
        assert!(settled_energy > 0);
        let peak_ratio = maximum_delta as f64 / settled_energy as f64;
        assert!(
            peak_ratio > 0.0 && peak_ratio < 0.07,
            "A single transition frame changed {:.2}% of the settled spiral light",
            100.0 * peak_ratio
        );
        write_review_png(
            &directory.join("Spiral after admission.png"),
            size,
            &previous,
        );

        for _ in 0..120 {
            field.update(&away, size, 1.0 / 60.0);
        }
        assert!(field.previews(&away, size).is_empty());
        for _ in 0..96 {
            field.update(&home, size, 1.0 / 60.0);
        }
        assert!(
            !field.previews(&home, size).is_empty(),
            "The spiral stayed unresolved after returning to view"
        );
        let returned = frame(&field, &home, true)?;
        assert_ne!(
            returned, previous,
            "The spiral's authored animation stopped outside the view"
        );
        write_review_png(
            &directory.join("Spiral after returning to view.png"),
            size,
            &returned,
        );
        println!(
            "Maximum one-frame change {:.2}% of settled spiral light",
            100.0 * peak_ratio
        );
        Ok(())
    }

    fn lit_pixel_count(pixels: &[u32]) -> usize {
        pixels
            .iter()
            .filter(|&&pixel| pixel & 0x00ff_ffff != 0)
            .count()
    }

    fn rgb_sum(pixel: u32) -> u64 {
        [0, 8, 16]
            .into_iter()
            .map(|shift| u64::from((pixel >> shift) & 255))
            .sum()
    }

    #[test]
    #[ignore = "requires a native Direct3D 11 adapter and PIXSHELL_SURVEY_REVIEW_PATH"]
    fn extended_speed_preserves_the_native_field_at_every_optimization_level() -> Result<()> {
        use std::{path::PathBuf, thread};

        let _review = WINDOW_REVIEW.lock().unwrap();
        configure_review_dpi()?;
        let input = PathBuf::from(
            std::env::var_os("PIXSHELL_SURVEY_REVIEW_PATH")
                .expect("Provide the Deep Field library to review"),
        );
        let directory = input.parent().unwrap();
        let library = Arc::new(pixshell_formation::DeepField::load(&input).unwrap());
        let size = [1920, 1080];
        let window = Window::create()?;
        let mut renderer = gpu::Renderer::new(window.handle)?;
        let home = Camera::default();
        let mut field = FormationField::seeded(library, &home, 0x47);
        let mut camera = home;
        let mut journey = Journey::new(0x47);
        for _ in 0..12 {
            journey.faster();
        }
        assert_eq!(journey.manual_speed_ratio(), 1536.0);
        journey.toggle(&camera);
        let scale = field.speed_scale();
        for _ in 0..360 {
            advance_journey(&mut camera, &mut journey, Some(scale), 1.0 / 60.0);
        }
        let position = camera.sector_position();
        assert!(position.0.iter().any(|axis| axis.unsigned_abs() > 100_000));

        let mut distant = Vec::new();
        let mut particles = Vec::new();
        for (level, name) in [
            (0, "Fast travel at 0 percent optimization.png"),
            (50, "Fast travel at 50 percent optimization.png"),
            (100, "Fast travel at 100 percent optimization.png"),
        ] {
            field.set_travel_optimization(level);
            let deadline = Instant::now() + Duration::from_secs(90);
            loop {
                field.update(&camera, size, 1.0 / 60.0);
                assert!(field.error().is_none(), "{:?}", field.error());
                if field.frame_prepared() && !field.previews(&camera, size).is_empty() {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "High-speed field preparation timed out"
                );
                thread::sleep(Duration::from_millis(12));
            }
            assert_eq!(camera.sector_position(), position);
            particles.clear();
            distant.clear();
            field.append_distant(&camera, size, &mut distant);
            assert!(
                distant.len() >= 50,
                "The fast view lost its distant formations"
            );
            let layers = field_layers(field.previews(&camera, size), &distant, &mut particles);
            assert!(!layers.is_empty());
            let frame = renderer.capture_with_field(size[0], size[1], &particles, &layers)?;
            assert!(
                frame
                    .iter()
                    .filter(|pixel| **pixel & 0x00ff_ffff != 0)
                    .count()
                    > 1000
            );
            write_review_png(&directory.join(name), size, &frame);
            println!(
                "{name} · {:.0} ly/s · {} compact emitters · {} resolved volumes on {}",
                camera.travel_speed(),
                distant.len(),
                layers.len(),
                renderer.adapter_name()
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a native Direct3D 11 adapter and PIXSHELL_SURVEY_REVIEW_PATH"]
    fn large_deep_field_renders_from_home_and_along_flight() -> Result<()> {
        use std::path::PathBuf;

        let _review = WINDOW_REVIEW.lock().unwrap();
        configure_review_dpi()?;
        let input = PathBuf::from(
            std::env::var_os("PIXSHELL_SURVEY_REVIEW_PATH")
                .expect("Provide the Deep Field library to review"),
        );
        let library = pixshell_formation::DeepField::load(&input).unwrap();
        assert!(library.formations.len() >= 1000);
        let directory = input.parent().unwrap();
        let window = Window::create()?;
        let mut renderer = gpu::Renderer::new(window.handle)?;
        let mut camera = Camera::default();
        let seed = std::env::var_os("PIXSHELL_SURVEY_REVIEW_SEED")
            .map(|value| {
                crate::formation_commands::seed(&value).expect("A hexadecimal review seed")
            })
            .unwrap_or(0xae12_6437_ee97_1111);
        let mut field = FormationField::seeded(Arc::new(library), &camera, seed);
        assert_eq!(field.seed(), seed);
        let mut journey = Journey::new(seed);
        let Window { state, .. } = &window;
        let size = if std::env::var_os("PIXSHELL_SURVEY_REVIEW_8K").is_some() {
            [7680, 4320]
        } else if std::env::var_os("PIXSHELL_SURVEY_REVIEW_4K").is_some() {
            [3840, 2160]
        } else {
            [1920, 1080]
        };
        let mut stars = Vec::new();
        let mut distant = Vec::new();
        let mut previous = Vec::new();
        let mut previous_elapsed = 0;
        let require_resolved_survey = std::env::var_os("PIXSHELL_SURVEY_REVIEW_RESOLVED").is_some();
        let review_sequence = std::env::var_os("PIXSHELL_SURVEY_REVIEW_SEQUENCE").is_some();
        let write_frame = |filename: &str, frame: &[u32]| {
            write_review_png(&directory.join(filename), size, frame);
        };
        for (elapsed, destination, filename) in [
            (0, None, "Opening field.png"),
            (2, None, "Two seconds into flight.png"),
            (6, None, "Six seconds into flight.png"),
            (54, None, "Beyond the first waypoint.png"),
            (54, Some(([0.8, 0.3, 1.0], 3.0e6)), "Far forward field.png"),
            (
                54,
                Some(([-0.8, 0.6, -1.0], 5.5e6)),
                "Far reverse field.png",
            ),
        ] {
            if let Some((direction, speed)) = destination {
                journey.stop();
                camera = Camera::default();
                camera.step(direction, [0.0; 3], speed, 2.0);
                camera.stop_motion();
                let (sector, _) = camera.sector_position();
                assert!(
                    sector
                        .into_iter()
                        .any(|coordinate| coordinate.abs() > 100_000)
                );
            } else if elapsed > 0 {
                if !journey.is_active() {
                    journey.toggle(&camera);
                }
                let position_before = camera.sector_position();
                for _ in (previous_elapsed * 60)..(elapsed * 60) {
                    let scale = field.speed_scale();
                    state.update_native_flight(
                        &mut camera,
                        &mut journey,
                        1.0 / 60.0,
                        false,
                        false,
                        Some(scale),
                    );
                    field.update(&camera, size, 1.0 / 60.0);
                }
                assert_ne!(camera.sector_position(), position_before);
            }
            let preparation_start = Instant::now();
            let deadline = preparation_start + Duration::from_secs(120);
            loop {
                // A fixed camera still lets retired volumes finish fading.
                // Holding model time as well could leave a fresh result
                // waiting for a cache slot after a direct jump.
                let step = if require_resolved_survey {
                    1.0 / 60.0
                } else {
                    0.0
                };
                field.update(&camera, size, step);
                assert!(field.error().is_none(), "{:?}", field.error());
                let (prepared, required) = field.progress();
                if field.ready()
                    && (prepared == required
                        || (!require_resolved_survey && field.frame_prepared()))
                {
                    break;
                }
                assert!(Instant::now() < deadline, "Field preparation timed out");
                std::thread::sleep(Duration::from_millis(12));
            }
            // These stills audit the settled view rather than the transition
            // at the instant background preparation finishes.
            for _ in 0..52 {
                field.update(&camera, size, 1.0 / 60.0);
            }
            stars.clear();
            distant.clear();
            field.append_distant(&camera, size, &mut distant);
            let layers = field_layers(field.previews(&camera, size), &distant, &mut stars);
            assert!(
                distant.len() >= 50,
                "Only {} compact emitters",
                distant.len()
            );
            let capture_start = Instant::now();
            let frame = renderer.capture_with_field(size[0], size[1], &stars, &layers)?;
            let capture_milliseconds = capture_start.elapsed().as_secs_f64() * 1_000.0;
            assert_ne!(frame, previous);
            let distant_models = layers
                .iter()
                .filter(|layer| layer.preview.volume.resolution() < 120)
                .count();
            let families = field.review_preview_families(&camera, size);
            // A formation changing its sampling grid can occupy two GPU
            // layers for a short transition, while remaining one model.
            let unique_models = families.into_iter().sum::<usize>();
            assert!((unique_models..=unique_models + 1).contains(&layers.len()));
            if require_resolved_survey && destination.is_none() {
                let family_count = families.into_iter().filter(|&count| count > 0).count();
                assert!(
                    distant_models >= 32,
                    "{filename} has only {distant_models} resolved distant formations"
                );
                let required_families = if elapsed <= 6 { 4 } else { 3 };
                assert!(
                    family_count >= required_families,
                    "{filename} resolved only {families:?}"
                );
            }
            println!(
                "{filename}: {distant_models} distant model layers and {} close model layers. Visible families {}",
                layers.len() - distant_models,
                pixshell_formation::SUPPORTED_FAMILIES
                    .iter()
                    .zip(families)
                    .map(|(family, count)| format!("{family:?}: {count}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
            let mut lit = [0; 3];
            for &pixel in &frame {
                let peak = ((pixel >> 16) as u8)
                    .max((pixel >> 8) as u8)
                    .max(pixel as u8);
                for (count, threshold) in lit.iter_mut().zip([20, 48, 96]) {
                    *count += usize::from(peak >= threshold);
                }
            }
            println!(
                "{filename} on {} · {} compact emitters · {} local volumes · {:.2}% lit pixels",
                renderer.adapter_name(),
                distant.len(),
                layers.len(),
                100.0 * lit[0] as f64 / frame.len() as f64
            );
            println!(
                "{:.2}% and {:.2}% of pixels above 48 and 96 sRGB",
                100.0 * lit[1] as f64 / frame.len() as f64,
                100.0 * lit[2] as f64 / frame.len() as f64
            );
            println!(
                "Settling {:.2}s. Hardware capture with readback {capture_milliseconds:.2}ms",
                capture_start
                    .duration_since(preparation_start)
                    .as_secs_f64()
            );
            write_frame(filename, &frame);
            if elapsed == 0 {
                if std::env::var_os("PIXSHELL_SURVEY_REVIEW_COMPACT").is_some() {
                    for layer in &layers {
                        let preview = layer.preview;
                        println!(
                            "Opening volume: {} samples, disk half-height {}, intensity {}, bounds {:?}, {} stellar points",
                            preview.volume.resolution(),
                            preview.volume.disk_sampling_half_height(),
                            preview.intensity,
                            preview.bounds,
                            layer.end - layer.start
                        );
                    }
                    let compact = renderer.capture(size[0], size[1], &distant)?;
                    assert_ne!(
                        frame, compact,
                        "No resolved volume contributed to the opening frame"
                    );
                    write_frame("Opening compact emitters.png", &compact);
                }
                let mut interface = Interface::new();
                interface.set_motion_enabled(false);
                interface.activate(UiAction::Flight);
                interface.activate(UiAction::OpenNavigation);
                let status = UiStatus {
                    speed_label: journey.relative_speed_label(),
                    route_label: journey.style().label().into(),
                    camera_angle_label: journey.view_angle().label().into(),
                    field_seed: Some(format!("{seed:016x}")),
                    ..UiStatus::default()
                };
                let menu = interface.layout(size[0], size[1], 96, &status);
                assert!(menu.description.contains(&format!("{seed:016x}")));
                interface.draw(&menu, &status, &mut stars)?;
                let frame = renderer.capture_with_field(size[0], size[1], &stars, &layers)?;
                write_frame("Navigation controls.png", &frame);
                if review_sequence {
                    review_survey_sequence(
                        directory,
                        state,
                        &mut renderer,
                        &field,
                        &camera,
                        &journey,
                    )?;
                }
            }
            previous = frame;
            previous_elapsed = elapsed;
        }
        Ok(())
    }

    fn review_survey_sequence(
        directory: &std::path::Path,
        state: &WindowState,
        renderer: &mut gpu::Renderer,
        field: &FormationField,
        camera: &Camera,
        journey: &Journey,
    ) -> Result<()> {
        let size = [1920, 1080];
        let step = 1.0 / 60.0;
        // The sequence reuses the visible prepared models and starts from the
        // same exact pose without advancing the main still-capture route.
        let mut field = field.capture_copy();
        let mut camera = camera.clone();
        let mut journey = journey.clone();
        let mut distant = Vec::new();
        let mut particles = Vec::new();
        let mut draw = |field: &FormationField, camera: &Camera| {
            distant.clear();
            particles.clear();
            field.append_distant(camera, size, &mut distant);
            let layers = field_layers(field.previews(camera, size), &distant, &mut particles);
            renderer.capture_with_field(size[0], size[1], &particles, &layers)
        };
        let relative_change = |left: &[u32], right: &[u32]| {
            let changed: u64 = left
                .iter()
                .zip(right)
                .map(|(&left, &right)| {
                    [0, 8, 16]
                        .into_iter()
                        .map(|shift| {
                            u64::from(((left >> shift) & 255).abs_diff((right >> shift) & 255))
                        })
                        .sum::<u64>()
                })
                .sum();
            let signal = right.iter().copied().map(rgb_sum).sum::<u64>().max(1);
            changed as f64 / signal as f64
        };
        field.update(&camera, size, 0.0);
        let first = draw(&field, &camera)?;
        for _ in 0..4 {
            field.update(&camera, size, 0.0);
        }
        assert_eq!(
            draw(&field, &camera)?,
            first,
            "A paused survey frame changed"
        );
        let initial_location = camera.sector_position();
        let mut previous = first;
        let mut largest_stationary_change = 0.0_f64;
        let sequence_start = Instant::now();
        for _ in 0..12 {
            field.update(&camera, size, step);
            let current = draw(&field, &camera)?;
            largest_stationary_change =
                largest_stationary_change.max(relative_change(&previous, &current));
            previous = current;
        }
        let stationary_milliseconds = sequence_start.elapsed().as_secs_f64() * 1_000.0 / 12.0;
        assert_eq!(camera.sector_position(), initial_location);
        assert!(
            largest_stationary_change > 0.0 && largest_stationary_change < 0.15,
            "The live models changed {:.2}% on a fixed-camera sequence frame",
            100.0 * largest_stationary_change
        );
        write_review_png(
            &directory.join("Fixed camera with live formations.png"),
            size,
            &previous,
        );

        journey.toggle(&camera);
        let mut largest_travel_change = 0.0_f64;
        let sequence_start = Instant::now();
        for _ in 0..24 {
            let scale = field.speed_scale();
            state.update_native_flight(&mut camera, &mut journey, step, false, false, Some(scale));
            field.update(&camera, size, step);
            let current = draw(&field, &camera)?;
            largest_travel_change = largest_travel_change.max(relative_change(&previous, &current));
            previous = current;
        }
        let travel_milliseconds = sequence_start.elapsed().as_secs_f64() * 1_000.0 / 24.0;
        assert_ne!(camera.sector_position(), initial_location);
        assert!(
            largest_travel_change > 0.0 && largest_travel_change < 0.25,
            "The image changed {:.2}% on a normal-speed travel sequence frame",
            100.0 * largest_travel_change
        );
        assert!(field.error().is_none(), "{:?}", field.error());
        write_review_png(
            &directory.join("Animated survey under travel.png"),
            size,
            &previous,
        );
        println!(
            "Paused frames identical. 12 fixed-camera and 24 travel steps at 60 Hz. Largest interframe changes {:.2}% and {:.2}%",
            100.0 * largest_stationary_change,
            100.0 * largest_travel_change
        );
        println!(
            "Full HD review mean with readback and RGB comparison: {stationary_milliseconds:.2}ms fixed and {travel_milliseconds:.2}ms in travel"
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires an interactive Windows session with a Direct3D 11 hardware adapter"]
    fn hardware_renderers_agree_on_the_production_catalog() -> Result<()> {
        use windows::Win32::Graphics::Dwm::{DWM_WINDOW_CORNER_PREFERENCE, DwmGetWindowAttribute};

        let _review = WINDOW_REVIEW.lock().unwrap();
        configure_review_dpi()?;
        let window = Window::create()?;
        let mut preference = DWM_WINDOW_CORNER_PREFERENCE::default();
        unsafe {
            DwmGetWindowAttribute(
                window.handle,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw mut preference).cast(),
                size_of_val(&preference) as u32,
            )?;
        }
        assert_eq!(preference, DWMWCP_ROUND);
        let catalog = Sky::seeded(0);
        let (regions, galaxies, _) = catalog.catalog_stats();
        assert!(regions > 140_000 && galaxies > 10_000_000);
        let mut camera = Camera::default();
        let mut reference = SoftwareRaster::default();
        let mut stars = Vec::new();
        let mut gpu = gpu::Renderer::new(window.handle)?;
        let mut origin_frame = Vec::new();
        println!("Hardware adapter: {}", gpu.adapter_name());

        let (target, radius) = DeepSky::new(0).lenticular_target();
        let distance = dot(target, target).sqrt();
        let heading = target.map(|axis| axis / distance);
        let mut unit_travel = Camera::default();
        unit_travel.step([0.0, 0.0, 1.0], [0.0; 3], 1.0, 1.0);
        let travel_per_scale = -unit_travel.view().relative_to_camera([0.0; 3])[2];
        let flyby = |radii: f64| {
            let mut camera = Camera::default();
            let speed = (distance - radii * radius) / travel_per_scale;
            camera.step(heading, [0.0; 3], speed, 1.0);
            let look = heading.map(|axis| axis * radii.signum());
            camera.look(look[0].atan2(look[2]) - 0.065, look[1].asin());
            camera
        };
        let journey_view = |seconds: u32| {
            let mut camera = Camera::default();
            let mut journey = Journey::new(0);
            unsafe {
                SendMessageW(
                    window.handle,
                    WM_KEYDOWN,
                    Some(WPARAM(VK_J.0.into())),
                    Some(LPARAM(0)),
                );
            }
            for _ in 0..seconds * 60 {
                window
                    .state
                    .step_flight(&mut camera, &mut journey, 1.0 / 60.0, None);
            }
            assert!(journey.is_active());
            assert!(camera.region().0[2] >= 32);
            unsafe {
                SendMessageW(
                    window.handle,
                    WM_KEYDOWN,
                    Some(WPARAM(VK_A.0.into())),
                    Some(LPARAM(0)),
                );
                SendMessageW(
                    window.handle,
                    WM_KEYUP,
                    Some(WPARAM(VK_A.0.into())),
                    Some(LPARAM(0)),
                );
            }
            window
                .state
                .step_flight(&mut camera, &mut journey, 1.0 / 60.0, None);
            assert!(!journey.is_active());
            camera
        };

        for (view, (label, width, height)) in [
            ("origin", 1920, 1080),
            ("ultrawide", 3440, 1440),
            ("turned", 1920, 1080),
            ("intergalactic", 1920, 1080),
            ("long range", 5120, 1440),
            ("streamed", 1920, 1080),
            ("flyby approach", 1920, 1080),
            ("flyby crossing", 1920, 1080),
            ("flyby looking back", 1920, 1080),
            ("4K survey", 3840, 2160),
            ("stationary camera after 12 s", 1920, 1080),
            ("journey after 48 s", 3840, 2160),
            ("journey after 5 min", 1920, 1080),
            ("renewed sky at the original heading", 1920, 1080),
            ("volume inclinations and mixed profiles", 1920, 1080),
            ("particle controls and guide over the sky", 1920, 1080),
        ]
        .into_iter()
        .enumerate()
        {
            if view == 3 {
                camera = Camera::default();
                camera.step([1.0, 0.0, 0.5], [0.0; 3], INTERGALACTIC_SPEED_SCALE, 4.0);
            } else if view == 4 {
                camera = Camera::default();
                camera.step([1.0, 0.0, 0.5], [0.0; 3], LONG_RANGE_SPEED_SCALE, 14.4);
            } else if view == 5 {
                camera = Camera::default();
                camera.step([1.0, 0.0, 0.5], [0.0; 3], LONG_RANGE_SPEED_SCALE, 100.0);
            } else if (6..9).contains(&view) {
                camera = flyby([2.0, 0.5, -2.0][view - 6]);
            } else if (9..=10).contains(&view) || view == 15 {
                camera = Camera::default();
            } else if view == 11 {
                camera = journey_view(48);
            } else if view == 12 {
                camera = journey_view(300);
            } else if view == 13 {
                camera = Camera::default();
                camera.step([0.0, 0.0, 1.0], [0.0; 3], 100.0e9 / travel_per_scale, 1.0);
            }
            let motion = Motion::new(match view {
                10 => 12.0,
                11 => 48.0,
                12 => 300.0,
                _ => 0.0,
            });
            let mut reference_frame = vec![0; width as usize * height as usize];
            if view == 14 {
                stars.clear();
                for (i, mix) in [0.35, 0.70, 1.0].into_iter().enumerate() {
                    for (form, inclination) in [0.19, 0.68, 0.97, 0.99].into_iter().enumerate() {
                        stars.push(ProjectedStar::volume(
                            [260.0 + 460.0 * form as f32, 190.0 + 350.0 * i as f32],
                            68.0,
                            [0.88, 0.82, 0.92],
                            [0.894_427_2, 0.447_213_6],
                            0xa542_17a1 + form as u32,
                            mix,
                            inclination,
                        ));
                    }
                }
            } else {
                catalog.project_at(&camera, width, height, &mut stars, motion);
                if view == 15 {
                    let mut interface = Interface::new();
                    let status = UiStatus {
                        journey_active: true,
                        speed_label: Journey::new(0).speed_label(),
                        bindings: shortcut_rows(&Bindings::default()),
                        ..UiStatus::default()
                    };
                    let layout = interface.layout(width, height, 96, &status);
                    assert!(
                        layout
                            .controls
                            .iter()
                            .any(|control| control.action == UiAction::SkipGuide)
                    );
                    interface.draw(&layout, &status, &mut stars)?;
                }
            }
            reference
                .draw(width, height, &stars, &mut reference_frame)
                .unwrap();
            let hardware = gpu.capture(width, height, &stars)?;
            assert_eq!(hardware.len(), reference_frame.len());
            let mut max_delta = 0;
            let mut differing_channels = 0;
            let mut lit = 0;
            for (&actual, &expected) in hardware.iter().zip(&reference_frame) {
                assert_eq!(actual >> 24, 255);
                lit += usize::from(actual & 0x00ff_ffff != 0);
                for shift in [0, 8, 16] {
                    let delta = ((actual >> shift) & 255).abs_diff((expected >> shift) & 255);
                    max_delta = max_delta.max(delta);
                    differing_channels += usize::from(delta != 0);
                }
            }
            println!(
                "{label}, {width}×{height}, {} particles, {lit} lit pixels, {differing_channels} differing channels, maximum RGB delta {max_delta}",
                stars.len()
            );
            assert!(lit > if view >= 3 { 200 } else { 10_000 });
            assert!(max_delta <= 2);
            if view == 0 {
                origin_frame = reference_frame;
            } else if view == 10 || view == 13 {
                assert_ne!(reference_frame, origin_frame);
            }
            gpu.draw(width, height, &stars)?;
            camera.look(0.61, -0.29);
        }

        drop(gpu);
        let mut cpu = cpu::Renderer::new(window.handle)?;
        let (width, height) = window.dimensions()?;
        catalog.project_at(&camera, width, height, &mut stars, Motion::new(12.0));
        cpu.draw(width, height, &stars)?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "window/live_test.rs"]
mod live_test;

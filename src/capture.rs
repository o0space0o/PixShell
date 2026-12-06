//! Native frame export settings, file selection, and job status.

mod clip;
mod video;

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::BufWriter;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::core::{PWSTR, w};

pub(crate) use clip::{Flight, Scene, Viewport};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Screenshot,
    Video,
    Cancel,
    CycleResolution,
    CycleFrameRate,
    CycleDuration,
    ToggleControls,
    CycleQuality,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Status {
    pub(crate) resolution_label: String,
    pub(crate) frame_rate_label: String,
    pub(crate) duration_label: String,
    pub(crate) quality_label: String,
    pub(crate) controls: bool,
    pub(crate) progress: Option<f32>,
    pub(crate) busy: bool,
    pub(crate) notice: String,
}

const RESOLUTIONS: [([u32; 2], &str); 4] = [
    ([1280, 720], "720p"),
    ([1920, 1080], "1080p"),
    ([2560, 1440], "1440p"),
    ([3840, 2160], "4K UHD"),
];
const FRAME_RATES: [u32; 3] = [24, 30, 60];
const DURATIONS: [u32; 6] = [5, 10, 15, 30, 60, 120];
const QUALITIES: [(&str, u32); 3] = [
    ("Standard", 8_000_000),
    ("High", 14_000_000),
    ("Maximum", 24_000_000),
];

#[derive(Clone, Copy)]
struct Settings {
    resolution: usize,
    frame_rate: usize,
    duration: usize,
    quality: usize,
    controls: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            resolution: 1,
            frame_rate: 1,
            duration: 1,
            quality: 1,
            controls: false,
        }
    }
}

impl Settings {
    fn rate_count(self) -> usize {
        if self.resolution == RESOLUTIONS.len() - 1 {
            2
        } else {
            FRAME_RATES.len()
        }
    }

    fn configure(&mut self, action: Action) {
        match action {
            Action::CycleResolution => {
                self.resolution = (self.resolution + 1) % RESOLUTIONS.len();
                self.frame_rate = self.frame_rate.min(self.rate_count() - 1);
            }
            Action::CycleFrameRate => self.frame_rate = (self.frame_rate + 1) % self.rate_count(),
            Action::CycleDuration => self.duration = (self.duration + 1) % DURATIONS.len(),
            Action::CycleQuality => self.quality = (self.quality + 1) % QUALITIES.len(),
            Action::ToggleControls => self.controls = !self.controls,
            Action::Screenshot | Action::Video | Action::Cancel => {}
        }
    }

    fn video(self) -> VideoSettings {
        let size = RESOLUTIONS[self.resolution].0;
        let fps = FRAME_RATES[self.frame_rate];
        let bitrate = u64::from(QUALITIES[self.quality].1)
            * u64::from(size[0])
            * u64::from(size[1])
            * u64::from(fps)
            / (1920 * 1080 * 30);
        VideoSettings {
            size,
            fps,
            bitrate: bitrate.clamp(2_000_000, 96_000_000) as u32,
            seconds: DURATIONS[self.duration],
            controls: self.controls,
        }
    }
}

#[derive(Clone, Copy)]
struct VideoSettings {
    size: [u32; 2],
    fps: u32,
    bitrate: u32,
    seconds: u32,
    controls: bool,
}

#[derive(Default)]
pub(crate) struct Controller {
    settings: Settings,
    pending_png: Option<PathBuf>,
    pending_video: Option<(PathBuf, VideoSettings)>,
    job: Option<Job>,
    notice: String,
}

struct Job {
    signal: Arc<Signal>,
    result: mpsc::Receiver<Outcome>,
    thread: Option<JoinHandle<()>>,
}

struct Signal {
    cancelled: AtomicBool,
    frames: AtomicU32,
    total: u32,
}

impl Signal {
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn advance(&self, count: u32) {
        self.frames.store(count, Ordering::Release);
    }
}

enum Outcome {
    Saved(PathBuf),
    Cancelled,
    Failed(String),
}

impl Controller {
    pub(crate) fn busy(&self) -> bool {
        self.pending_png.is_some() || self.pending_video.is_some() || self.job.is_some()
    }

    pub(crate) fn configure(&mut self, action: Action) {
        if action == Action::Cancel {
            if let Some(job) = &self.job {
                job.signal.cancelled.store(true, Ordering::Release);
                self.notice = "Cancelling export…".into();
            } else if self.pending_png.take().is_some() || self.pending_video.take().is_some() {
                self.notice = "Capture cancelled.".into();
            }
        } else if !self.busy() {
            self.settings.configure(action);
        }
    }

    pub(crate) fn show_notice(&mut self, notice: impl Into<String>) {
        self.notice = notice.into();
    }

    pub(crate) fn request_screenshot(&mut self, hwnd: HWND) {
        if self.busy() {
            return;
        }
        match choose_destination(hwnd, false) {
            Ok(Some(path)) => {
                self.pending_png = Some(path);
            }
            Ok(None) => {}
            Err(error) => self.show_notice(error),
        }
    }

    pub(crate) fn screenshot_controls(&self) -> Option<bool> {
        self.pending_png.as_ref().map(|_| self.settings.controls)
    }

    pub(crate) fn save_screenshot(&mut self, size: [u32; 2], pixels: Result<Vec<u32>, String>) {
        let Some(path) = self.pending_png.take() else {
            return;
        };
        match pixels {
            Ok(pixels) => {
                self.show_notice("Saving PNG…");
                self.start(path, 0, move |staging, _| write_png(staging, size, &pixels));
            }
            Err(error) => self.show_notice(error),
        }
    }

    pub(crate) fn request_video(&mut self, hwnd: HWND) {
        if self.busy() {
            return;
        }
        match choose_destination(hwnd, true) {
            Ok(Some(path)) => {
                self.pending_video = Some((path, self.settings.video()));
            }
            Ok(None) => {}
            Err(error) => self.show_notice(error),
        }
    }

    pub(crate) fn video_controls(&self) -> Option<bool> {
        self.pending_video
            .as_ref()
            .map(|(_, settings)| settings.controls)
    }

    pub(crate) fn save_video(&mut self, flight: Flight) {
        let Some((path, settings)) = self.pending_video.take() else {
            return;
        };
        self.show_notice("Generating MP4…");
        self.start(
            path,
            settings.seconds * settings.fps,
            move |staging, signal| flight.render(staging, settings, signal),
        );
    }

    fn start(
        &mut self,
        path: PathBuf,
        total: u32,
        operation: impl FnOnce(&Path, &Signal) -> Result<(), String> + Send + 'static,
    ) {
        let signal = Arc::new(Signal {
            cancelled: AtomicBool::new(false),
            frames: AtomicU32::new(0),
            total,
        });
        let worker_signal = Arc::clone(&signal);
        let (send, receive) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("PixShell capture".into())
            .spawn(move || {
                let result = (|| {
                    let output = StagedFile::new(&path)?;
                    operation(&output.path, &worker_signal)?;
                    if !worker_signal.cancelled() {
                        return output.publish(&path).map(|()| Outcome::Saved(path));
                    }
                    Ok(Outcome::Cancelled)
                })();
                let outcome = match result {
                    Err(_) if worker_signal.cancelled() => Outcome::Cancelled,
                    Err(error) => Outcome::Failed(error),
                    Ok(outcome) => outcome,
                };
                let _ = send.send(outcome);
            });
        match worker {
            Ok(thread) => {
                self.job = Some(Job {
                    signal,
                    result: receive,
                    thread: Some(thread),
                })
            }
            Err(error) => self.show_notice(format!("Could not start capture. {error}")),
        }
    }

    pub(crate) fn status(&mut self) -> Status {
        let outcome = self
            .job
            .as_ref()
            .and_then(|job| match job.result.try_recv() {
                Ok(value) => Some(value),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Outcome::Failed("Capture stopped unexpectedly.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            });
        if let Some(outcome) = outcome {
            self.job = None;
            self.notice = match outcome {
                Outcome::Saved(path) => format!(
                    "Saved {}.",
                    path.file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy()
                ),
                Outcome::Cancelled => "Capture cancelled.".into(),
                Outcome::Failed(error) => error,
            };
        }
        let configuration = self.settings.video();
        let progress = self.job.as_ref().and_then(|job| {
            (job.signal.total > 0)
                .then(|| job.signal.frames.load(Ordering::Acquire) as f32 / job.signal.total as f32)
        });
        let notice = if progress == Some(1.0) && self.notice == "Generating MP4…" {
            "Finalizing MP4…".into()
        } else {
            self.notice.clone()
        };
        Status {
            resolution_label: RESOLUTIONS[self.settings.resolution].1.into(),
            frame_rate_label: format!("{} fps", configuration.fps),
            duration_label: format!("{} s", configuration.seconds),
            quality_label: QUALITIES[self.settings.quality].0.into(),
            controls: configuration.controls,
            progress,
            busy: self.job.is_some(),
            notice,
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.signal.cancelled.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct StagedFile {
    directory: PathBuf,
    path: PathBuf,
}

impl StagedFile {
    fn new(destination: &Path) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = destination.parent().ok_or("Choose a capture folder.")?;
        let name = destination
            .file_name()
            .ok_or("Choose a capture file name.")?;
        let stamp = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory = parent.join(format!(".PixShell capture-{}-{stamp}", std::process::id()));
        fs::create_dir(&directory)
            .map_err(|error| format!("Could not stage the capture. {error}"))?;
        let path = directory.join(name);
        Ok(Self { directory, path })
    }

    fn publish(&self, destination: &Path) -> Result<(), String> {
        fs::rename(&self.path, destination)
            .map_err(|error| format!("Could not save the capture. {error}"))
    }
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        let _ = fs::remove_dir(&self.directory);
    }
}

fn write_png(path: &Path, [width, height]: [u32; 2], pixels: &[u32]) -> Result<(), String> {
    if width == 0 || height == 0 || pixels.len() != width as usize * height as usize {
        return Err("The screenshot dimensions do not match its pixels.".into());
    }
    let file = File::create(path).map_err(|error| format!("Could not open the PNG. {error}"))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
    let mut stream = writer.stream_writer().map_err(|error| error.to_string())?;
    let mut row = vec![0; width as usize * 3];
    for source in pixels.chunks_exact(width as usize) {
        for (destination, &pixel) in row.chunks_exact_mut(3).zip(source) {
            destination.copy_from_slice(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8]);
        }
        std::io::Write::write_all(&mut stream, &row).map_err(|error| error.to_string())?;
    }
    stream.finish().map_err(|error| error.to_string())?;
    writer.finish().map_err(|error| error.to_string())
}

fn choose_destination(hwnd: HWND, video: bool) -> Result<Option<PathBuf>, String> {
    let mut buffer = vec![0_u16; 32_768];
    let suggestion = if video {
        "PixShell journey.mp4"
    } else {
        "PixShell screenshot.png"
    };
    for (destination, unit) in buffer.iter_mut().zip(suggestion.encode_utf16()) {
        *destination = unit;
    }
    let (filter, extension, title) = if video {
        (
            w!("MP4 video\0*.mp4\0"),
            w!("mp4"),
            w!("Save PixShell video"),
        )
    } else {
        (
            w!("PNG image\0*.png\0"),
            w!("png"),
            w!("Save PixShell screenshot"),
        )
    };
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: filter,
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        lpstrDefExt: extension,
        lpstrTitle: title,
        Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    if unsafe { GetSaveFileNameW(&mut dialog) }.as_bool() {
        let length = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        let path = PathBuf::from(OsString::from_wide(&buffer[..length]));
        let expected = if video { "mp4" } else { "png" };
        if path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case(expected))
        {
            Ok(Some(path))
        } else {
            Err(format!("Choose a .{expected} file name."))
        }
    } else {
        let error = unsafe { CommDlgExtendedError() };
        if error.0 == 0 {
            Ok(None)
        } else {
            Err(format!(
                "The capture save dialog failed (0x{:04x}).",
                error.0
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;
    use std::time::{Duration, Instant};

    fn test_directory(label: &str) -> PathBuf {
        let directory =
            std::env::temp_dir().join(format!("PixShell {label} {}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        directory
    }

    #[test]
    fn video_presets_preserve_frame_count_and_expose_supported_rates() {
        let mut settings = Settings::default();
        assert_eq!(settings.video().fps * settings.video().seconds, 300);
        assert_eq!(settings.video().size, [1920, 1080]);
        settings.configure(Action::CycleFrameRate);
        settings.configure(Action::CycleResolution);
        assert_eq!(settings.video().fps, 60);
        settings.configure(Action::CycleResolution);
        assert_eq!(settings.video().size, [3840, 2160]);
        assert_eq!(settings.video().fps, 30);
        settings.configure(Action::CycleFrameRate);
        assert_eq!(settings.video().fps, 24);
        settings.configure(Action::ToggleControls);
        assert!(settings.video().controls);
    }

    #[test]
    fn png_preserves_native_rows_and_colors() {
        let directory = test_directory("PNG capture verification");
        let file = directory.join("Screenshot.png");
        write_png(&file, [2, 1], &[0xff11_2233, 0x0044_5566]).unwrap();
        assert!(write_png(&file, [0, 0], &[]).is_err());
        let mut reader = png::Decoder::new(BufReader::new(File::open(&file).unwrap()))
            .read_info()
            .unwrap();
        let mut rgba = [0; 6];
        reader.next_frame(&mut rgba).unwrap();
        assert_eq!(rgba, [0x11, 0x22, 0x33, 0x44, 0x55, 0x66]);
        drop(reader);
        fs::remove_file(file).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn cancellation_keeps_existing_content_and_removes_the_staging_file() {
        let directory = test_directory("Capture cancellation verification");
        let output = directory.join("Flight.mp4");
        fs::write(&output, "Existing capture").unwrap();
        let (ready, receive) = mpsc::sync_channel(1);
        let mut controller = Controller::default();
        controller.start(output.clone(), 150, move |path, signal| {
            fs::write(path, "Partial export").map_err(|error| error.to_string())?;
            signal.advance(30);
            let _ = ready.send(());
            while !signal.cancelled() {
                thread::sleep(Duration::from_millis(2));
            }
            Ok(())
        });
        receive.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(controller.status().progress, Some(0.2));
        controller.configure(Action::Cancel);
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let status = controller.status();
            if !status.busy {
                assert_eq!(status.notice, "Capture cancelled.");
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(fs::read_to_string(&output).unwrap(), "Existing capture");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        fs::remove_file(output).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}

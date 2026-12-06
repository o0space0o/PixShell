//! Native fixed-rate H.264 recording through the Windows Media Foundation sink writer.

use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_POINTER, FreeLibrary, HMODULE};
use windows::Win32::Media::MediaFoundation::{
    CODECAPI_AVEncMPVDefaultBPictureCount, IMFAttributes, IMFMediaBuffer, IMFMediaType, IMFSample,
    IMFSinkWriter, IMFSinkWriterEx, IMFTransform, MF_MT_AVG_BITRATE, MF_MT_DEFAULT_STRIDE,
    MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
    MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_MT_TRANSFER_FUNCTION,
    MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SINK_WRITER_DISABLE_THROTTLING,
    MF_SINK_WRITER_STATISTICS, MF_TRANSCODE_CONTAINERTYPE, MF_VERSION, MFMediaType_Video,
    MFNominalRange_16_235, MFSTARTUP_FULL, MFT_CATEGORY_VIDEO_ENCODER,
    MFT_ENUM_HARDWARE_URL_Attribute, MFTranscodeContainerType_MPEG4, MFVideoFormat_H264,
    MFVideoFormat_NV12, MFVideoInterlace_Progressive, MFVideoPrimaries_BT709,
    MFVideoTransFunc_sRGB, MFVideoTransferMatrix_BT709, eAVEncH264VProfile_High,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{Error, GUID, HRESULT, Interface, PCSTR, PCWSTR, Result, s, w};

const TICKS_PER_SECOND: u64 = 10_000_000;
// The software encoder needs several queued pictures before producing output.
// This accommodates ten 4K NV12 pictures while bounding memory at every size.
const MAX_QUEUED_BYTES: u32 = 128 * 1024 * 1024;
const QUEUE_TIMEOUT: Duration = Duration::from_secs(8);

pub(super) struct VideoWriter {
    sink: IMFSinkWriter,
    foundation: Foundation,
    stream: u32,
    width: usize,
    height: usize,
    frames_per_second: u32,
    frame: u64,
    hardware: bool,
}

impl VideoWriter {
    pub(super) fn new(
        path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        bitrate: u32,
        hardware: bool,
    ) -> std::result::Result<Self, String> {
        if !(16..=3840).contains(&width)
            || !(16..=2160).contains(&height)
            || !width.is_multiple_of(2)
            || !height.is_multiple_of(2)
        {
            return Err("Choose an even video size between 16 × 16 and 3840 × 2160.".to_owned());
        }
        if !(1..=60).contains(&fps) || bitrate == 0 {
            return Err("Choose a frame rate from 1 to 60 FPS and a positive bitrate.".to_owned());
        }

        let filename: Vec<u16> = path.as_os_str().encode_wide().collect();
        if filename.is_empty() || filename.contains(&0) {
            return Err("Choose a valid MP4 destination.".to_owned());
        }
        let mut filename = filename;
        filename.push(0);
        let foundation = Foundation::open()
            .map_err(|error| format!("Windows Media Foundation could not start: {error}"))?;

        // The worker drives this writer at render speed. Its own byte ceiling
        // applies backpressure without pacing the job to its playback clock.
        let configure = || -> Result<(IMFSinkWriter, u32)> {
            let attributes = foundation.attributes()?;
            unsafe {
                attributes.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
                attributes.SetUINT32(
                    &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
                    u32::from(hardware),
                )?;
                attributes.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
                let sink = foundation.create_writer(PCWSTR(filename.as_ptr()), &attributes)?;
                let output = video_type(&foundation, &MFVideoFormat_H264, width, height, fps)?;
                output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
                output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
                let stream = sink.AddStream(&output)?;
                let input = video_type(&foundation, &MFVideoFormat_NV12, width, height, fps)?;
                input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width)?;
                let parameters = if hardware {
                    None
                } else {
                    // The Windows software encoder otherwise delays the first
                    // presentation timestamp by one frame in an MP4 export.
                    let parameters = foundation.attributes()?;
                    parameters.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, 0)?;
                    Some(parameters)
                };
                sink.SetInputMediaType(stream, &input, parameters.as_ref())?;
                sink.BeginWriting()?;
                Ok((sink, stream))
            }
        };
        let (sink, stream) = configure().map_err(|error| {
            format!(
                "Windows could not start the {width} × {height}, {fps} FPS H.264 export: {error}"
            )
        })?;

        Ok(Self {
            sink,
            foundation,
            stream,
            width: width as usize,
            height: height as usize,
            frames_per_second: fps,
            frame: 0,
            hardware,
        })
    }

    pub(super) fn write_frame(&mut self, pixels: &[u32]) -> std::result::Result<(), String> {
        let pixel_count = self.width * self.height;
        if pixels.len() != pixel_count {
            return Err("Video frame dimensions changed during export.".to_owned());
        }
        let bytes = (pixel_count + pixel_count / 2) as u32;
        self.wait_for_space(bytes)?;
        let time = frame_time(self.frame, self.frames_per_second);
        let duration = frame_time(self.frame + 1, self.frames_per_second) - time;

        let write = || -> Result<()> {
            let buffer = self.foundation.buffer(bytes)?;
            let mut data = null_mut();
            let mut capacity = 0;
            unsafe {
                buffer.Lock(&mut data, Some(&mut capacity), None)?;
                if data.is_null() || capacity < bytes {
                    buffer.Unlock()?;
                    return Err(Error::new(
                        E_POINTER,
                        "Media Foundation returned an invalid buffer",
                    ));
                }
                let output = std::slice::from_raw_parts_mut(data, bytes as usize);
                to_nv12(pixels, self.width, self.height, output);
                buffer.Unlock()?;
                buffer.SetCurrentLength(bytes)?;
                let sample = self.foundation.sample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(time)?;
                sample.SetSampleDuration(duration)?;
                self.sink.WriteSample(self.stream, &sample)
            }
        };
        write()
            .map_err(|error| format!("Could not encode video frame {}: {error}", self.frame + 1))?;
        if self.frame == 0 && self.uses_hardware() != self.hardware {
            return Err(if self.hardware {
                "Windows did not provide a hardware H.264 encoder for this video preset. Choose CPU mode to export with software encoding."
            } else {
                "Windows selected a hardware encoder while CPU mode was active."
            }.to_owned());
        }
        self.frame += 1;
        Ok(())
    }

    fn uses_hardware(&self) -> bool {
        let Ok(extended) = self.sink.cast::<IMFSinkWriterEx>() else {
            return false;
        };
        for index in 0..8 {
            let mut category = GUID::zeroed();
            let mut transform: Option<IMFTransform> = None;
            unsafe {
                if extended
                    .GetTransformForStream(self.stream, index, Some(&mut category), &mut transform)
                    .is_err()
                {
                    break;
                }
                if category == MFT_CATEGORY_VIDEO_ENCODER
                    && transform
                        .and_then(|transform| transform.GetAttributes().ok())
                        .is_some_and(|attributes| {
                            attributes
                                .GetStringLength(&MFT_ENUM_HARDWARE_URL_Attribute)
                                .is_ok_and(|length| length != 0)
                        })
                {
                    return true;
                }
            }
        }
        false
    }

    fn wait_for_space(&self, frame_size: u32) -> std::result::Result<(), String> {
        let start = Instant::now();
        let mut stats = MF_SINK_WRITER_STATISTICS {
            cb: size_of::<MF_SINK_WRITER_STATISTICS>() as u32,
            ..Default::default()
        };
        loop {
            unsafe { self.sink.GetStatistics(self.stream, &mut stats) }
                .map_err(|error| format!("Could not check the video encoder queue: {error}"))?;
            if stats.dwByteCountQueued <= MAX_QUEUED_BYTES - frame_size {
                return Ok(());
            }
            if start.elapsed() >= QUEUE_TIMEOUT {
                return Err("The Windows video encoder stopped accepting frames.".to_owned());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    pub(super) fn finish(self) -> std::result::Result<(), String> {
        if self.frame == 0 {
            return Err("A video requires at least one captured frame.".to_owned());
        }
        unsafe { self.sink.Finalize() }
            .map_err(|error| format!("Could not finish the MP4 file: {error}"))
    }
}

fn video_type(
    foundation: &Foundation,
    subtype: &GUID,
    width: u32,
    height: u32,
    fps: u32,
) -> Result<IMFMediaType> {
    let media = foundation.media_type()?;
    unsafe {
        media.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        media.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        media.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
        media.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
        media.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        media.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        media.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        media.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        media.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        media.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_sRGB.0 as u32)?;
    }
    Ok(media)
}

fn pair(first: u32, second: u32) -> u64 {
    u64::from(first) << 32 | u64::from(second)
}

fn frame_time(frame: u64, fps: u32) -> i64 {
    (u128::from(frame) * u128::from(TICKS_PER_SECOND) / u128::from(fps)) as i64
}

fn to_nv12(pixels: &[u32], width: usize, height: usize, output: &mut [u8]) {
    let (luma, chroma) = output.split_at_mut(width * height);
    for (row, chroma_row) in chroma.chunks_exact_mut(width).enumerate() {
        let source = row * width * 2;
        let (top, bottom) = pixels[source..source + 2 * width].split_at(width);
        let (top_y, bottom_y) = luma[source..source + 2 * width].split_at_mut(width);
        for column in (0..width).step_by(2) {
            let a = channels(top[column]);
            let b = channels(top[column + 1]);
            let c = channels(bottom[column]);
            let d = channels(bottom[column + 1]);
            top_y[column] = y(a);
            top_y[column + 1] = y(b);
            bottom_y[column] = y(c);
            bottom_y[column + 1] = y(d);

            let red = a[0] + b[0] + c[0] + d[0];
            let green = a[1] + b[1] + c[1] + d[1];
            let blue = a[2] + b[2] + c[2] + d[2];
            // BT.709 studio-range chroma, averaged over this exact 2 × 2 block.
            chroma_row[column] =
                (128 + ((-1649 * red - 5547 * green + 7196 * blue + 32768) >> 16)) as u8;
            chroma_row[column + 1] =
                (128 + ((7196 * red - 6536 * green - 660 * blue + 32768) >> 16)) as u8;
        }
    }
}

#[inline]
fn channels(pixel: u32) -> [i32; 3] {
    [
        ((pixel >> 16) & 255) as i32,
        ((pixel >> 8) & 255) as i32,
        (pixel & 255) as i32,
    ]
}

#[inline]
fn y([red, green, blue]: [i32; 3]) -> u8 {
    (16 + ((2991 * red + 10064 * green + 1016 * blue + 8192) >> 14)) as u8
}

// Keep the codec dependency scoped to export. The desktop still opens on
// Windows installations where the optional Media Foundation feature is absent.
struct SystemLibrary(HMODULE);

impl SystemLibrary {
    fn open(name: PCWSTR) -> Result<Self> {
        unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).map(Self) }
    }

    fn procedure(&self, name: PCSTR) -> Result<unsafe extern "system" fn() -> isize> {
        unsafe { GetProcAddress(self.0, name) }.ok_or_else(Error::from_thread)
    }
}

impl Drop for SystemLibrary {
    fn drop(&mut self) {
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

struct Apartment;

impl Apartment {
    fn open() -> Result<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

type CreateObject = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type CreateAttributes = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
type CreateBuffer = unsafe extern "system" fn(u32, *mut *mut c_void) -> HRESULT;
type CreateWriter =
    unsafe extern "system" fn(PCWSTR, *mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;
type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type Shutdown = unsafe extern "system" fn() -> HRESULT;

struct Foundation {
    create_attributes: CreateAttributes,
    create_media_type: CreateObject,
    create_sample: CreateObject,
    create_buffer: CreateBuffer,
    create_sink_writer: CreateWriter,
    shutdown: Shutdown,
    _read_write: SystemLibrary,
    _platform: SystemLibrary,
    _apartment: Apartment,
}

impl Foundation {
    fn open() -> Result<Self> {
        let apartment = Apartment::open()?;
        let platform = SystemLibrary::open(w!("mfplat.dll"))?;
        let read_write = SystemLibrary::open(w!("mfreadwrite.dll"))?;
        macro_rules! procedure {
            ($library:ident, $symbol:literal, $signature:ty) => {{
                let address = $library.procedure(s!($symbol))?;
                // Each symbol is resolved in its documented Windows DLL and
                // bound to its matching MF API signature.
                unsafe { std::mem::transmute::<_, $signature>(address) }
            }};
        }
        let startup = procedure!(platform, "MFStartup", Startup);
        let create_attributes = procedure!(platform, "MFCreateAttributes", CreateAttributes);
        let create_media_type = procedure!(platform, "MFCreateMediaType", CreateObject);
        let create_sample = procedure!(platform, "MFCreateSample", CreateObject);
        let create_buffer = procedure!(platform, "MFCreateMemoryBuffer", CreateBuffer);
        let create_sink_writer = procedure!(read_write, "MFCreateSinkWriterFromURL", CreateWriter);
        let shutdown = procedure!(platform, "MFShutdown", Shutdown);
        unsafe { startup(MF_VERSION, MFSTARTUP_FULL).ok()? };
        Ok(Self {
            create_attributes,
            create_media_type,
            create_sample,
            create_buffer,
            create_sink_writer,
            shutdown,
            _read_write: read_write,
            _platform: platform,
            _apartment: apartment,
        })
    }

    fn attributes(&self) -> Result<IMFAttributes> {
        self.create(|output| unsafe { (self.create_attributes)(output, 3) })
    }

    fn media_type(&self) -> Result<IMFMediaType> {
        self.create(|output| unsafe { (self.create_media_type)(output) })
    }

    fn sample(&self) -> Result<IMFSample> {
        self.create(|output| unsafe { (self.create_sample)(output) })
    }

    fn buffer(&self, bytes: u32) -> Result<IMFMediaBuffer> {
        self.create(|output| unsafe { (self.create_buffer)(bytes, output) })
    }

    fn create_writer(&self, path: PCWSTR, attributes: &IMFAttributes) -> Result<IMFSinkWriter> {
        self.create(|output| unsafe {
            (self.create_sink_writer)(path, null_mut(), attributes.as_raw(), output)
        })
    }

    fn create<T: Interface>(&self, factory: impl FnOnce(*mut *mut c_void) -> HRESULT) -> Result<T> {
        let mut output = null_mut();
        factory(&mut output).ok()?;
        if output.is_null() {
            Err(Error::new(
                E_POINTER,
                "Media Foundation returned a null object",
            ))
        } else {
            // On success the factory returns one owned reference to T.
            Ok(unsafe { T::from_raw(output) })
        }
    }
}

impl Drop for Foundation {
    fn drop(&mut self) {
        let _ = unsafe { (self.shutdown)() };
    }
}

#[cfg(test)]
pub(super) fn verify_recording(
    path: &Path,
    size: [u32; 2],
    fps: u32,
    frames: u32,
) -> std::result::Result<(), String> {
    observe_recording(path, size, fps, frames, |_, _| {})
}

#[cfg(test)]
pub(super) fn observe_recording(
    path: &Path,
    size: [u32; 2],
    fps: u32,
    frames: u32,
    inspect: impl FnMut(u64, &[u8]),
) -> std::result::Result<(), String> {
    tests::verify_frames(path, size, fps, u64::from(frames), inspect)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
pub(super) fn encoded_luma(pixel: u32) -> u8 {
    y(channels(pixel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use windows::Win32::Media::MediaFoundation::{
        MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM,
        MFCreateSourceReaderFromURL,
    };

    #[test]
    fn nv12_preserves_top_down_rows_and_uses_studio_range() {
        let pixels = [
            0xff00_0000,
            0xffff_ffff,
            0xffff_0000,
            0xffff_0000,
            0xff00_0000,
            0xffff_ffff,
            0xffff_0000,
            0xffff_0000,
            0xff00_00ff,
            0xff00_00ff,
            0xff00_ff00,
            0xff00_ff00,
            0xff00_00ff,
            0xff00_00ff,
            0xff00_ff00,
            0xff00_ff00,
        ];
        let mut converted = [0; 24];
        to_nv12(&pixels, 4, 4, &mut converted);
        assert_eq!(
            &converted[..16],
            &[
                16, 235, 63, 63, 16, 235, 63, 63, 32, 32, 173, 173, 32, 32, 173, 173
            ],
        );
        assert_eq!(&converted[16..], &[128, 128, 102, 240, 240, 118, 42, 26]);
    }

    #[test]
    fn fixed_timestamps_keep_integer_playback_duration() {
        for fps in [24, 30, 60] {
            let differences = (0..fps)
                .map(|frame| {
                    frame_time(u64::from(frame + 1), fps) - frame_time(u64::from(frame), fps)
                })
                .collect::<Vec<_>>();
            assert_eq!(differences.iter().sum::<i64>(), TICKS_PER_SECOND as i64);
            assert!(differences.iter().max().unwrap() - differences.iter().min().unwrap() <= 1);
        }
    }

    #[test]
    #[ignore = "requires Windows Media Foundation encoders and decoders"]
    fn native_encoder_writes_and_decodes_a_fixed_rate_mp4() -> Result<()> {
        encode_and_read([320, 180], 24, 29, 1_500_000, true)
    }

    #[test]
    #[ignore = "requires a Windows Media Foundation H.264 encoder with Full HD and 4K support"]
    fn native_encoder_supports_the_highest_capture_presets() -> Result<()> {
        encode_and_read([1920, 1080], 60, 34, 48_000_000, true)?;
        encode_and_read([2560, 1440], 60, 12, 72_000_000, true)?;
        encode_and_read([3840, 2160], 30, 21, 96_000_000, true)
    }

    #[test]
    #[ignore = "requires the Windows Media Foundation software H.264 encoder"]
    fn cpu_mode_uses_the_software_mp4_encoder() -> Result<()> {
        encode_and_read([320, 180], 30, 17, 1_500_000, false)?;
        encode_and_read([3840, 2160], 30, 22, 96_000_000, false)
    }

    fn encode_and_read(
        [width, height]: [u32; 2],
        fps: u32,
        frames: u64,
        bitrate: u32,
        hardware: bool,
    ) -> Result<()> {
        struct TestFile(std::path::PathBuf);
        impl Drop for TestFile {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let output = TestFile(std::env::temp_dir().join(format!(
            "PixShell encoder verification {width} {height} {fps} {hardware} {}.mp4",
            std::process::id()
        )));
        let path = &output.0;
        let mut writer = VideoWriter::new(path, width, height, fps, bitrate, hardware)
            .unwrap_or_else(|error| panic!("{error}"));
        let start = Instant::now();
        let mut pixels = vec![0_u32; (width * height) as usize];
        for frame in 0..frames {
            let ink = if frame < frames / 2 {
                0xffd0_5030
            } else {
                0xff36_87e2
            };
            pixels.fill(ink);
            for row in pixels
                .chunks_exact_mut(width as usize)
                .take((height / 2) as usize)
            {
                row[..(width / 2) as usize].fill(0xfffc_fcfc);
            }
            writer.write_frame(&pixels).unwrap();
        }
        assert_eq!(writer.uses_hardware(), hardware);
        writer.finish().unwrap();
        let encode_time = start.elapsed();

        let result = verify_frames(path, [width, height], fps, frames, |_, luma| {
            assert!(luma[0] > 225);
            assert!(luma[width as usize - 2] < 180);
        });
        let bytes = fs::metadata(path).unwrap().len();
        println!(
            "{width} × {height}, {fps} FPS, {frames} frames, {bytes} bytes, encoded in {encode_time:?}, hardware transform identifier {hardware}"
        );
        result
    }

    pub(super) fn verify_frames(
        path: &Path,
        [width, height]: [u32; 2],
        fps: u32,
        frames: u64,
        mut verify_luma: impl FnMut(u64, &[u8]),
    ) -> Result<()> {
        let foundation = Foundation::open()?;
        let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        unsafe {
            let reader =
                MFCreateSourceReaderFromURL(PCWSTR(name.as_ptr()), None::<&IMFAttributes>)?;
            let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            let native = reader.GetNativeMediaType(stream, 0)?;
            assert_eq!(native.GetUINT64(&MF_MT_FRAME_SIZE)?, pair(width, height));
            assert_eq!(native.GetUINT64(&MF_MT_FRAME_RATE)?, pair(fps, 1));
            assert_eq!(native.GetGUID(&MF_MT_SUBTYPE)?, MFVideoFormat_H264);
            let input = foundation.media_type()?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            reader.SetCurrentMediaType(stream, None, &input)?;
            let mut frame = 0;
            let mut end = 0;
            loop {
                let mut flags = 0;
                let mut timestamp = 0;
                let mut sample = None;
                reader.ReadSample(
                    stream,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut timestamp),
                    Some(&mut sample),
                )?;
                if let Some(sample) = sample {
                    assert!(frame < frames, "The MP4 contains extra frames");
                    let expected = frame_time(frame, fps);
                    assert!(
                        timestamp.abs_diff(expected) <= 1000,
                        "Frame {frame} has timestamp {timestamp}, expected {expected}"
                    );
                    end = timestamp + sample.GetSampleDuration()?;
                    let buffer = sample.ConvertToContiguousBuffer()?;
                    let mut data = null_mut();
                    let mut length = 0;
                    buffer.Lock(&mut data, None, Some(&mut length))?;
                    let valid = !data.is_null() && length >= width * height;
                    if valid {
                        verify_luma(frame, std::slice::from_raw_parts(data, length as usize));
                    }
                    buffer.Unlock()?;
                    assert!(valid, "The decoder returned an invalid picture buffer");
                    frame += 1;
                }
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
            assert_eq!(frame, frames);
            let duration = frame_time(frames, fps);
            assert!(
                end.abs_diff(duration) <= 1000,
                "The decoded duration is {end}, expected {duration}"
            );
        }
        Ok(())
    }
}

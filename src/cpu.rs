use std::collections::TryReserveError;
use std::mem::size_of;
use std::ptr::{NonNull, null_mut};
use std::slice;

use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_OUTOFMEMORY, HWND};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, ReleaseDC, SRCCOPY,
    SelectObject,
};
use windows::core::{Error, Result};

use crate::deep_field::{FieldLayer, Preview};
use crate::render::{ProjectedStar, SoftwareRaster, StudioSky};

pub struct Renderer {
    hwnd: HWND,
    surface: Option<Surface>,
    raster: SoftwareRaster,
    studio_sky: Option<StudioSky>,
}

impl Renderer {
    pub fn new(hwnd: HWND) -> Result<Self> {
        // Check presentation access when this execution mode is selected.
        let _dc = ClientDc::new(hwnd)?;
        Ok(Self {
            hwnd,
            surface: None,
            raster: SoftwareRaster::default(),
            studio_sky: None,
        })
    }

    #[cfg(test)]
    pub fn draw(&mut self, width: u32, height: u32, stars: &[ProjectedStar]) -> Result<()> {
        self.draw_with_formation(width, height, stars, stars.len(), None)
    }

    pub(crate) fn draw_with_formation(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        sky_count: usize,
        formation: Option<&Preview<'_>>,
    ) -> Result<()> {
        self.draw_frame([width, height], |raster, _, pixels| {
            raster
                .draw_with_formation([width, height], stars, sky_count, formation, pixels)
                .map_err(frame_allocation_error)
        })
    }

    pub(crate) fn prepare_studio_sky(
        &mut self,
        size: [u32; 2],
        sky: &[ProjectedStar],
    ) -> Result<()> {
        if size.contains(&0) {
            return Err(Error::new(
                E_INVALIDARG,
                "Invalid studio background dimensions",
            ));
        }
        let prepared = StudioSky::new(size, sky).map_err(frame_allocation_error)?;
        self.studio_sky = Some(prepared);
        Ok(())
    }

    pub(crate) fn draw_with_field(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        layers: &[FieldLayer<'_>],
    ) -> Result<()> {
        validate_field_layers(stars, layers)?;
        self.draw_frame([width, height], |raster, _, pixels| {
            raster
                .draw_with_field([width, height], stars, layers, pixels)
                .map_err(frame_allocation_error)
        })
    }

    pub(crate) fn prepare_studio_field(
        &mut self,
        size: [u32; 2],
        stars: &[ProjectedStar],
        layers: &[FieldLayer<'_>],
    ) -> Result<()> {
        if size.contains(&0) {
            return Err(Error::new(E_INVALIDARG, "Invalid Studio field dimensions"));
        }
        validate_field_layers(stars, layers)?;
        let prepared =
            StudioSky::from_field(size, stars, layers).map_err(frame_allocation_error)?;
        self.studio_sky = Some(prepared);
        Ok(())
    }

    pub(crate) fn draw_with_studio_sky(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        formation: Option<&Preview<'_>>,
        viewport: [u32; 4],
    ) -> Result<()> {
        self.draw_frame([width, height], |raster, studio_sky, pixels| {
            let sky = studio_sky
                .as_mut()
                .ok_or_else(|| Error::new(E_FAIL, "The studio background is not prepared"))?;
            raster
                .draw_with_studio_sky([width, height], sky, stars, formation, viewport, pixels)
                .map_err(frame_allocation_error)
        })
    }

    pub(crate) fn capture_with_studio_sky(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        formation: Option<&Preview<'_>>,
        viewport: [u32; 4],
    ) -> Result<Vec<u32>> {
        let pixel_count = (width as usize)
            .checked_mul(height as usize)
            .filter(|&count| count > 0)
            .ok_or_else(|| Error::new(E_INVALIDARG, "Invalid Studio capture dimensions"))?;
        let sky = self
            .studio_sky
            .as_mut()
            .ok_or_else(|| Error::new(E_FAIL, "The studio background is not prepared"))?;
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(pixel_count)
            .map_err(frame_allocation_error)?;
        pixels.resize(pixel_count, 0);
        self.raster
            .draw_with_studio_sky(
                [width, height],
                sky,
                stars,
                formation,
                viewport,
                &mut pixels,
            )
            .map_err(frame_allocation_error)?;
        Ok(pixels)
    }

    fn draw_frame(
        &mut self,
        [width, height]: [u32; 2],
        render: impl FnOnce(&mut SoftwareRaster, &mut Option<StudioSky>, &mut [u32]) -> Result<()>,
    ) -> Result<()> {
        if width == 0 || height == 0 {
            return Ok(());
        }

        let dc = ClientDc::new(self.hwnd)?;
        if !self
            .surface
            .as_ref()
            .is_some_and(|surface| surface.size == [width, height])
        {
            self.surface = Some(Surface::new(dc.hdc, width, height)?);
        }
        let surface = self
            .surface
            .as_mut()
            .expect("a CPU presentation surface is available");
        render(&mut self.raster, &mut self.studio_sky, surface.pixels())?;

        // Flush the GDI read before Rust writes to the shared DIB again.
        let copied = unsafe {
            BitBlt(
                dc.hdc,
                0,
                0,
                width as i32,
                height as i32,
                Some(surface.dc),
                0,
                0,
                SRCCOPY,
            )
        };
        let flushed = unsafe { GdiFlush() };
        copied?;
        if !flushed.as_bool() {
            return Err(Error::new(
                E_FAIL,
                "Flushing the CPU presentation to GDI failed",
            ));
        }
        Ok(())
    }
}

fn frame_allocation_error(error: TryReserveError) -> Error {
    Error::new(
        E_OUTOFMEMORY,
        format!("CPU stellar frame allocation failed. {error}"),
    )
}

fn validate_field_layers(stars: &[ProjectedStar], layers: &[FieldLayer<'_>]) -> Result<()> {
    let mut start = 0;
    for layer in layers {
        if !(start..=layer.end).contains(&layer.start) || layer.end > stars.len() {
            return Err(Error::new(
                E_INVALIDARG,
                "Invalid deep field layer boundaries",
            ));
        }
        start = layer.end;
    }
    Ok(())
}

struct ClientDc {
    hwnd: HWND,
    hdc: HDC,
}

impl ClientDc {
    fn new(hwnd: HWND) -> Result<Self> {
        if hwnd.is_invalid() {
            return Err(Error::new(
                E_INVALIDARG,
                "CPU presentation requires a window",
            ));
        }
        let hdc = unsafe { GetDC(Some(hwnd)) };
        if hdc.is_invalid() {
            return Err(Error::new(
                E_FAIL,
                "Acquiring the PixShell window device context failed",
            ));
        }
        Ok(Self { hwnd, hdc })
    }
}

impl Drop for ClientDc {
    fn drop(&mut self) {
        unsafe { ReleaseDC(Some(self.hwnd), self.hdc) };
    }
}

struct Surface {
    size: [u32; 2],
    bitmap: HBITMAP,
    dc: HDC,
    bits: *mut u32,
    pixel_count: usize,
}

impl Surface {
    fn new(target: HDC, width: u32, height: u32) -> Result<Self> {
        let invalid_dimensions = || Error::new(E_INVALIDARG, "Invalid CPU framebuffer dimensions");
        let dib_width = i32::try_from(width).map_err(|_| invalid_dimensions())?;
        let dib_height = i32::try_from(height).map_err(|_| invalid_dimensions())?;
        let size_bytes = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(4))
            .filter(|&bytes| bytes > 0 && (bytes as usize) <= isize::MAX as usize)
            .ok_or_else(invalid_dimensions)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dib_width,
                biHeight: -dib_height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: size_bytes,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits = null_mut();
        let bitmap =
            unsafe { CreateDIBSection(Some(target), &info, DIB_RGB_COLORS, &mut bits, None, 0) }?;
        let mut surface = Self {
            size: [width, height],
            bitmap,
            dc: HDC::default(),
            bits: bits.cast(),
            pixel_count: size_bytes as usize / size_of::<u32>(),
        };

        let Some(bits) = NonNull::new(surface.bits) else {
            return Err(Error::new(
                E_FAIL,
                "Creating the CPU framebuffer returned no pixel memory",
            ));
        };
        // Initialize the DIB allocation before constructing any Rust slice into it.
        unsafe { bits.as_ptr().write_bytes(0, surface.pixel_count) };

        surface.dc = unsafe { CreateCompatibleDC(Some(target)) };
        if surface.dc.is_invalid() {
            return Err(Error::new(
                E_FAIL,
                "Creating the CPU framebuffer device context failed",
            ));
        }
        let selected = unsafe { SelectObject(surface.dc, surface.bitmap.into()) };
        if selected.is_invalid() {
            return Err(Error::new(
                E_FAIL,
                "Selecting the CPU framebuffer into its device context failed",
            ));
        }
        Ok(surface)
    }

    fn pixels(&mut self) -> &mut [u32] {
        // The DIB owns this initialized, DWORD-aligned memory. BitBlt is flushed
        // before any further mutable access and all use stays on the window thread.
        unsafe { slice::from_raw_parts_mut(self.bits, self.pixel_count) }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.is_invalid() {
                let _ = DeleteDC(self.dc);
            }
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

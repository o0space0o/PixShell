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

use crate::render::{ProjectedStar, SoftwareRaster};

pub struct Renderer {
    hwnd: HWND,
    surface: Option<Surface>,
    raster: SoftwareRaster,
}

impl Renderer {
    pub fn new(hwnd: HWND) -> Result<Self> {
        // Check presentation access when this execution mode is selected.
        let _dc = ClientDc::new(hwnd)?;
        Ok(Self {
            hwnd,
            surface: None,
            raster: SoftwareRaster::default(),
        })
    }

    pub fn draw(&mut self, width: u32, height: u32, stars: &[ProjectedStar]) -> Result<()> {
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
        self.raster
            .draw(width, height, stars, surface.pixels())
            .map_err(|error| {
                Error::new(
                    E_OUTOFMEMORY,
                    format!("CPU stellar frame allocation failed: {error}"),
                )
            })?;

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

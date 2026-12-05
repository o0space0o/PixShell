use std::collections::BTreeMap;
use std::mem::size_of;

use windows::Win32::Foundation::{COLORREF, E_FAIL, SIZE};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GdiFlush, GetTextExtentPoint32W, HDC, HGDIOBJ, OUT_TT_PRECIS, SelectObject,
    SetBkColor, SetTextColor, TextOutW, VARIABLE_PITCH,
};
use windows::core::{Error, Result, w};

type CoverageSample = (f32, f32, f32);
const OVERSAMPLE: usize = 3;

struct FontMask {
    width: f32,
    pixels: Vec<CoverageSample>,
}

/// A glyph mask supplies the shape and intensity of each discrete emitter.
/// Space between the emitters remains transparent.
#[derive(Default)]
pub(crate) struct ParticleFont {
    sizes: BTreeMap<(u16, bool), BTreeMap<String, FontMask>>,
    count: usize,
}

impl ParticleFont {
    pub(crate) fn samples(
        &mut self,
        text: &str,
        em: u16,
        strong: bool,
    ) -> Result<(&[CoverageSample], f32)> {
        if self.count >= 512 {
            self.sizes.clear();
            self.count = 0;
        }
        let masks = self.sizes.entry((em, strong)).or_default();
        if !masks.contains_key(text) {
            masks.insert(text.to_string(), rasterize(text, em, strong)?);
            self.count += 1;
        }
        let mask = &masks[text];
        Ok((&mask.pixels, mask.width))
    }
}

fn rasterize(text: &str, em: u16, strong: bool) -> Result<FontMask> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let dc = ScreenContext(unsafe { CreateCompatibleDC(None) });
    if dc.0.is_invalid() {
        return Err(Error::new(E_FAIL, "Could not create particle font context"));
    }
    let font = Object(
        unsafe {
            CreateFontW(
                -(i32::from(em) * OVERSAMPLE as i32),
                0,
                0,
                0,
                if strong { 650 } else { 550 },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_TT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                u32::from(VARIABLE_PITCH.0),
                w!("Segoe UI"),
            )
        }
        .into(),
    );
    let _font = Selected::new(&dc, &font)?;
    let mut extent = SIZE::default();
    unsafe { GetTextExtentPoint32W(dc.0, &wide, &mut extent).ok()? };
    let width = ((extent.cx.max(0) as usize).div_ceil(OVERSAMPLE) + 2) * OVERSAMPLE;
    let height = (extent.cy.max(1) as usize).div_ceil(OVERSAMPLE) * OVERSAMPLE;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut data = std::ptr::null_mut();
    let bitmap = Object(
        unsafe { CreateDIBSection(Some(dc.0), &info, DIB_RGB_COLORS, &mut data, None, 0)? }.into(),
    );
    let _bitmap = Selected::new(&dc, &bitmap)?;
    if data.is_null() {
        return Err(Error::new(
            E_FAIL,
            "Particle text raster has no backing memory",
        ));
    }
    let view = unsafe {
        // The freshly created top-down bitmap owns width * height DWORDs.
        // Flush batched GDI drawing before reading the backing store.
        let length = width * height;
        std::ptr::write_bytes(data.cast::<u32>(), 0, length);
        SetBkColor(dc.0, COLORREF(0));
        SetTextColor(dc.0, COLORREF(0x00ff_ffff));
        TextOutW(dc.0, 0, 0, &wide).ok()?;
        GdiFlush().ok()?;
        std::slice::from_raw_parts(data.cast::<u32>(), length)
    };
    let mut pixels = Vec::new();
    // Alternate the row offset to preserve sloped strokes without making the
    // lettering look like a rectangular display grid. A second, finer pitch
    // keeps the smallest text readable at the minimum window size.
    let pitch = if em < 17 { 1.65 } else { 2.0 };
    let row_pitch = pitch * 0.875;
    let mut row = 0;
    while row as f32 * row_pitch < height as f32 / OVERSAMPLE as f32 {
        let y = (row as f32 + 0.5) * row_pitch;
        let mut x = pitch * if row % 2 == 0 { 0.40 } else { 0.85 };
        while x < width as f32 / OVERSAMPLE as f32 {
            let mut weight = 0.0;
            let mut sample_x = 0.0;
            let mut sample_y = 0.0;
            let half = pitch * 0.52;
            let texel = OVERSAMPLE as f32;
            let rows = ((y - half) * texel).max(0.0) as usize
                ..(((y + half) * texel).ceil() as usize).min(height);
            let columns = ((x - half) * texel).max(0.0) as usize
                ..(((x + half) * texel).ceil() as usize).min(width);
            for iy in rows {
                for ix in columns.clone() {
                    let sample = (view[iy * width + ix] & 255) as f32 / 255.0;
                    weight += sample;
                    sample_x += sample * (ix as f32 + 0.5) / texel;
                    sample_y += sample * (iy as f32 + 0.5) / texel;
                }
            }
            if weight >= 2.0 {
                let center_x = x + (sample_x / weight - x).clamp(-0.45, 0.45) * 0.65;
                let center_y = y + (sample_y / weight - y).clamp(-0.45, 0.45) * 0.65;
                let intensity = (weight / (pitch * texel).powi(2) * 1.55).min(1.0);
                pixels.push((center_x, center_y, intensity));
            }
            x += pitch;
        }
        row += 1;
    }
    Ok(FontMask {
        width: extent.cx as f32 / OVERSAMPLE as f32,
        pixels,
    })
}

struct ScreenContext(HDC);

impl Drop for ScreenContext {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct Object(HGDIOBJ);

impl Drop for Object {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }
}

struct Selected<'a> {
    dc: &'a ScreenContext,
    original: HGDIOBJ,
}

impl<'a> Selected<'a> {
    fn new(dc: &'a ScreenContext, object: &Object) -> Result<Self> {
        let original = unsafe { SelectObject(dc.0, object.0) };
        if object.0.is_invalid() || original.is_invalid() {
            return Err(Error::new(
                E_FAIL,
                "Could not select particle font drawing object",
            ));
        }
        Ok(Self { dc, original })
    }
}

impl Drop for Selected<'_> {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc.0, self.original);
        }
    }
}

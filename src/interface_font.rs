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
    // Sample thin strokes densely, with staggered rows to keep the dots from
    // locking to the display's rectangular pixel grid.
    let compact = em < 17;
    let pitch = if compact { 1.16 } else { 1.25 };
    let row_pitch = if compact { 0.98 } else { 1.10 };
    let pull = if compact { 0.62 } else { 0.45 };
    let texel = OVERSAMPLE as f32;
    let cell_area = pitch * row_pitch * texel * texel;
    let mut row = 0;
    while row as f32 * row_pitch < height as f32 / texel {
        let y = (row as f32 + 0.5) * row_pitch;
        let top = (y - row_pitch * 0.5) * texel;
        let bottom = (y + row_pitch * 0.5) * texel;
        let rows = top as usize..(bottom.ceil() as usize).min(height);
        let mut x = pitch * if row % 2 == 0 { 0.40 } else { -0.10 };
        while x < width as f32 / texel {
            let mut weight = 0.0;
            let mut sample_x = 0.0;
            let mut sample_y = 0.0;
            let left = (x - pitch * 0.5) * texel;
            let right = (x + pitch * 0.5) * texel;
            let columns = left.max(0.0) as usize..(right.ceil() as usize).min(width);
            for iy in rows.clone() {
                let sy = iy as f32;
                let min_y = top.max(sy);
                let max_y = bottom.min(sy + 1.0);
                for ix in columns.clone() {
                    let sx = ix as f32;
                    let min_x = left.max(sx);
                    let max_x = right.min(sx + 1.0);
                    let sample = (view[iy * width + ix] & 255) as f32 / 255.0
                        * (max_x - min_x)
                        * (max_y - min_y);
                    weight += sample;
                    sample_x += sample * (min_x + max_x) * 0.5 / texel;
                    sample_y += sample * (min_y + max_y) * 0.5 / texel;
                }
            }
            let coverage = weight / cell_area;
            if coverage >= 0.07 {
                let cx = x + (sample_x / weight - x).clamp(-0.3, 0.3) * pull;
                let cy = y + (sample_y / weight - y).clamp(-0.3, 0.3) * pull;
                let intensity = (coverage.powf(0.75) * 1.12).min(1.0);
                pixels.push((cx, cy, intensity));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_glyphs_keep_open_counters_and_fractional_particle_centers() {
        let mut font = ParticleFont::default();
        let (samples, width) = font.samples("O", 12, true).unwrap();
        assert!(width > 0.0 && samples.len() > 25);
        assert!(
            samples
                .iter()
                .all(|&(x, y, ink)| { x.is_finite() && y.is_finite() && ink > 0.0 && ink <= 1.0 })
        );
        let mut minimum = [f32::INFINITY; 2];
        let mut maximum = [f32::NEG_INFINITY; 2];
        for &(x, y, _) in samples {
            minimum = [minimum[0].min(x), minimum[1].min(y)];
            maximum = [maximum[0].max(x), maximum[1].max(y)];
        }
        let [cx, cy] = std::array::from_fn(|i| (minimum[i] + maximum[i]) * 0.5);
        assert!(
            samples
                .iter()
                .all(|&(x, y, _)| (x - cx).hypot(y - cy) > 1.0)
        );
        assert!(samples.iter().any(|&(_, _, ink)| ink >= 0.9));
        assert!(samples.iter().any(|&(_, _, ink)| ink < 0.5));
        let off_grid = samples
            .iter()
            .filter(|&&(x, y, _)| (x.fract() - 0.5).abs() > 0.08 && (y.fract() - 0.5).abs() > 0.08)
            .count();
        assert!(off_grid > samples.len() / 2);
    }
}

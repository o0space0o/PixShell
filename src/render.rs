use std::collections::TryReserveError;

use crate::camera::{View, cross, dot};

#[path = "../Formation/src/point_spread.rs"]
mod point_spread;

use point_spread::weight as point_weight;

pub const STAR_SUPPORT: f32 = point_spread::SUPPORT;

/// A point-spread particle in physical pixels and linear-light RGB.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ProjectedStar {
    pub center: [f32; 2],
    /// Horizontal and vertical widths within the emitter's local axes.
    pub radii: [f32; 2],
    pub color: [f32; 3],
    pub(crate) axis: [f32; 2],
    /// Texture blend for a galaxy or pixel-area response for a point source.
    pub(crate) detail: f32,
    pub(crate) surface: u32,
    /// Volume blend, sine of disk inclination, and opacity scale.
    pub(crate) volume: [f32; 3],
    /// Camera-space depth in light-years for ordering around absorbing bodies.
    pub(crate) depth: f32,
    /// Packed old stars, young stars, emission gas, and disk profile.
    pub(crate) compact_palette: [u32; 4],
}

impl ProjectedStar {
    pub(crate) const fn gaussian(center: [f32; 2], radii: [f32; 2], color: [f32; 3]) -> Self {
        Self {
            center,
            radii,
            color,
            axis: [1.0, 0.0],
            detail: 0.0,
            surface: 0,
            volume: [0.0; 3],
            depth: f32::INFINITY,
            compact_palette: [0; 4],
        }
    }

    pub(crate) fn volume(
        center: [f32; 2],
        radius: f32,
        color: [f32; 3],
        axis: [f32; 2],
        surface: u32,
        mix: f32,
        inclination: f32,
    ) -> Self {
        Self {
            center,
            radii: [
                radius,
                radius * crate::galaxy_volume::projected_minor(surface, inclination),
            ],
            color,
            axis,
            detail: 1.0,
            surface,
            volume: [mix, inclination, 1.0],
            depth: f32::INFINITY,
            compact_palette: [0; 4],
        }
    }

    pub(crate) fn extent(&self) -> [f32; 2] {
        let [x, y] = self.axis.map(f32::abs);
        let [rx, ry] = self.radii.map(|radius| STAR_SUPPORT * radius);
        [x * rx + y * ry, y * rx + x * ry]
    }

    pub(crate) fn point_extent(&self, radius: f32) -> f32 {
        STAR_SUPPORT * radius + self.detail * (0.5 + radius)
    }
}

/// Project the intersection of the disk and image planes, accounting for an
/// off-center line of sight. Near face-on, use the disk's authored major axis.
pub(crate) fn volume_basis(
    major: [f64; 3],
    normal: [f64; 3],
    direction: [f64; 3],
    view: &View,
) -> ([f32; 2], f32) {
    let inverse_distance = dot(direction, direction).max(1.0).sqrt().recip();
    let sight = direction.map(|component| component * inverse_distance);
    let line = cross(normal, sight);
    let inclination = dot(line, line).sqrt().min(1.0);
    let reference_weight = (1.0 - inclination * 20.0).max(0.0);
    let tangent = std::array::from_fn(|i| line[i] + reference_weight * major[i]);
    let forward = dot(sight, view.forward);
    let depth = dot(tangent, view.forward);
    let x = forward * dot(tangent, view.right) - depth * dot(sight, view.right);
    let y = depth * dot(sight, view.up) - forward * dot(tangent, view.up);
    let norm = x.hypot(y);
    let axis = if norm > 1e-10 {
        [(x / norm) as f32, (y / norm) as f32]
    } else {
        [1.0, 0.0]
    };
    (axis, inclination as f32)
}

/// Enable detector-area integration when either axis is nearly unresolved.
/// A long diffraction spike can still be undersampled across its narrow axis.
pub(crate) fn stabilize_compact_emitters(emitters: &mut [ProjectedStar]) {
    const FULL_RESPONSE_SIGMA: f32 = 0.80;
    const RESOLVED_SIGMA: f32 = 1.20;

    for emitter in emitters {
        let sigma = emitter.radii[0].min(emitter.radii[1]);
        if emitter.surface != 0 || sigma <= 0.0 || sigma >= RESOLVED_SIGMA {
            continue;
        }

        let t = ((RESOLVED_SIGMA - sigma) / (RESOLVED_SIGMA - FULL_RESPONSE_SIGMA)).min(1.0);
        emitter.detail = t * t * (3.0 - 2.0 * t);
    }
}

#[derive(Default)]
pub struct SoftwareRaster {
    linear: Vec<[f32; 3]>,
    touched: Vec<u64>,
    horizontal: Vec<f32>,
    srgb: SrgbEncoder,
}

pub(crate) struct StudioSky {
    size: [usize; 2],
    linear: Vec<[f32; 3]>,
    scaled_size: [usize; 2],
    scaled: Vec<u32>,
}

// Nine samples of a normalized binomial kernel. Each pass operates on the
// parked linear HDR image, before the studio maps it to display brightness.
const STUDIO_BLUR_WEIGHTS: [f32; 9] = [
    1.0 / 256.0,
    8.0 / 256.0,
    28.0 / 256.0,
    56.0 / 256.0,
    70.0 / 256.0,
    56.0 / 256.0,
    28.0 / 256.0,
    8.0 / 256.0,
    1.0 / 256.0,
];

fn blur_studio_sky(size: [usize; 2], linear: &mut [[f32; 3]]) -> Result<(), TryReserveError> {
    let mut scratch = Vec::new();
    scratch.try_reserve_exact(linear.len())?;
    scratch.resize(linear.len(), [0.0; 3]);
    studio_blur_pass::<true>(size, linear, &mut scratch);
    studio_blur_pass::<false>(size, &scratch, linear);
    Ok(())
}

fn studio_blur_pass<const HORIZONTAL: bool>(
    [width, height]: [usize; 2],
    input: &[[f32; 3]],
    output: &mut [[f32; 3]],
) {
    let paint = |first_row: usize, output: &mut [[f32; 3]]| {
        for (row, pixels) in output.chunks_exact_mut(width).enumerate() {
            let y = first_row + row;
            for (x, pixel) in pixels.iter_mut().enumerate() {
                let mut color = [0.0; 3];
                for (tap, weight) in STUDIO_BLUR_WEIGHTS.into_iter().enumerate() {
                    let delta = tap as isize - 4;
                    let index = if HORIZONTAL {
                        y * width + x.saturating_add_signed(delta).min(width - 1)
                    } else {
                        y.saturating_add_signed(delta).min(height - 1) * width + x
                    };
                    let [red, green, blue] = input[index];
                    color[0] += red * weight;
                    color[1] += green * weight;
                    color[2] += blue * weight;
                }
                *pixel = color;
            }
        }
    };
    if !cfg!(target_arch = "wasm32") && output.len() >= 256 * 256 {
        let workers = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(8);
        let rows_per_worker = height.div_ceil(workers);
        std::thread::scope(|scope| {
            for (worker, rows) in output.chunks_mut(rows_per_worker * width).enumerate() {
                let paint = &paint;
                scope.spawn(move || paint(worker * rows_per_worker, rows));
            }
        });
    } else {
        paint(0, output);
    }
}

impl StudioSky {
    pub(crate) fn new(size: [u32; 2], stars: &[ProjectedStar]) -> Result<Self, TryReserveError> {
        Self::capture(size, |raster, width, height| {
            raster.accumulate(width, height, stars)
        })
    }

    pub(crate) fn from_field(
        size: [u32; 2],
        stars: &[ProjectedStar],
        layers: &[crate::formation_projection::FieldLayer<'_>],
    ) -> Result<Self, TryReserveError> {
        Self::capture(size, |raster, width, height| {
            raster.accumulate_field(width, height, stars, layers)
        })
    }

    fn capture(
        size: [u32; 2],
        draw: impl FnOnce(&mut SoftwareRaster, usize, usize) -> Result<(), TryReserveError>,
    ) -> Result<Self, TryReserveError> {
        let [width, height] = size.map(|extent| extent as usize);
        let mut raster = SoftwareRaster::default();
        raster.reserve_accumulator(width * height)?;
        draw(&mut raster, width, height)?;
        blur_studio_sky([width, height], &mut raster.linear)?;
        Ok(Self {
            size: [width, height],
            linear: raster.linear,
            scaled_size: [0; 2],
            scaled: Vec::new(),
        })
    }

    fn scale_to(&mut self, size: [usize; 2], srgb: &SrgbEncoder) -> Result<(), TryReserveError> {
        if self.scaled_size == size {
            return Ok(());
        }
        let [width, height] = size;
        let count = width * height;
        let horizontal_scale = self.size[0] as f32 / width as f32;
        let vertical_scale = self.size[1] as f32 / height as f32;
        let mut columns = Vec::new();
        columns.try_reserve_exact(width)?;
        columns.extend((0..width).map(|x| SkySampleAxis::new(x, horizontal_scale, self.size[0])));
        self.scaled
            .try_reserve_exact(count.saturating_sub(self.scaled.len()))?;
        self.scaled.resize(count, 0);
        let [low_width, low_height] = self.size;
        let linear = &self.linear;
        let paint = |first_row, pixels: &mut [u32]| {
            for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
                let vertical = SkySampleAxis::new(first_row + y, vertical_scale, low_height);
                for (output, horizontal) in row.iter_mut().zip(&columns) {
                    *output = srgb.pixel(Self::bilinear(linear, low_width, *horizontal, vertical));
                }
            }
        };
        if !cfg!(target_arch = "wasm32") && count >= 1024 * 768 {
            let workers = std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(8);
            let rows_per_worker = height.div_ceil(workers);
            std::thread::scope(|scope| {
                for (worker, rows) in self.scaled.chunks_mut(rows_per_worker * width).enumerate() {
                    let paint = &paint;
                    scope.spawn(move || paint(worker * rows_per_worker, rows));
                }
            });
        } else {
            paint(0, &mut self.scaled);
        }
        self.scaled_size = size;
        Ok(())
    }

    fn linear_at(&self, x: usize, y: usize) -> [f32; 3] {
        let horizontal = SkySampleAxis::new(
            x,
            self.size[0] as f32 / self.scaled_size[0] as f32,
            self.size[0],
        );
        let vertical = SkySampleAxis::new(
            y,
            self.size[1] as f32 / self.scaled_size[1] as f32,
            self.size[1],
        );
        Self::bilinear(&self.linear, self.size[0], horizontal, vertical)
    }

    fn bilinear(
        samples: &[[f32; 3]],
        width: usize,
        horizontal: SkySampleAxis,
        vertical: SkySampleAxis,
    ) -> [f32; 3] {
        let upper_left = samples[vertical.first * width + horizontal.first];
        let upper_right = samples[vertical.first * width + horizontal.second];
        let lower_left = samples[vertical.second * width + horizontal.first];
        let lower_right = samples[vertical.second * width + horizontal.second];
        let light: [f32; 3] = std::array::from_fn(|channel| {
            let top = upper_left[channel]
                + horizontal.weight * (upper_right[channel] - upper_left[channel]);
            let bottom = lower_left[channel]
                + horizontal.weight * (lower_right[channel] - lower_left[channel]);
            top + vertical.weight * (bottom - top)
        });
        let peak = light.into_iter().fold(0.0, f32::max);
        light.map(|value| value * (0.16 / (1.0 + peak)))
    }
}

#[derive(Clone, Copy)]
struct SkySampleAxis {
    first: usize,
    second: usize,
    weight: f32,
}

impl SkySampleAxis {
    fn new(coordinate: usize, scale: f32, extent: usize) -> Self {
        let last = extent - 1;
        let sample = ((coordinate as f32 + 0.5) * scale - 0.5).clamp(0.0, last as f32);
        let first = sample as usize;
        Self {
            first,
            second: (first + 1).min(last),
            weight: sample - first as f32,
        }
    }
}

impl SoftwareRaster {
    /// Renders top-down opaque pixels in the platform's presentation order.
    /// The output slice must have exactly `width * height` pixels.
    pub fn draw(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        pixels: &mut [u32],
    ) -> Result<(), TryReserveError> {
        self.draw_layers(
            [width, height],
            stars,
            pixels,
            |raster, width, height, stars| raster.accumulate(width, height, stars),
        )
    }

    pub(crate) fn draw_with_formation(
        &mut self,
        size: [u32; 2],
        stars: &[ProjectedStar],
        sky_count: usize,
        formation: Option<&crate::formation_projection::Preview<'_>>,
        pixels: &mut [u32],
    ) -> Result<(), TryReserveError> {
        let Some(formation) = formation else {
            return self.draw(size[0], size[1], stars, pixels);
        };
        self.draw_layers(size, stars, pixels, |raster, width, height, stars| {
            let (sky, controls) = stars.split_at(sky_count);
            raster.accumulate(width, height, sky)?;
            raster.accumulate_formation(
                width,
                formation.bounds.map(|coordinate| coordinate as usize),
                formation,
                None,
            );
            raster.accumulate(width, height, controls)
        })
    }

    pub(crate) fn draw_with_field(
        &mut self,
        size: [u32; 2],
        stars: &[ProjectedStar],
        layers: &[crate::formation_projection::FieldLayer<'_>],
        pixels: &mut [u32],
    ) -> Result<(), TryReserveError> {
        self.draw_layers(size, stars, pixels, |raster, width, height, stars| {
            raster.accumulate_field(width, height, stars, layers)
        })
    }

    fn accumulate_field(
        &mut self,
        width: usize,
        height: usize,
        stars: &[ProjectedStar],
        layers: &[crate::formation_projection::FieldLayer<'_>],
    ) -> Result<(), TryReserveError> {
        let mut start = 0;
        for layer in layers {
            self.accumulate(width, height, &stars[start..layer.start])?;
            let [left, top, right, bottom] =
                layer.preview.bounds.map(|coordinate| coordinate as usize);
            self.accumulate_formation(
                width,
                [left, top, right.min(width), bottom.min(height)],
                &layer.preview,
                None,
            );
            self.accumulate(width, height, &stars[layer.start..layer.end])?;
            start = layer.end;
        }
        self.accumulate(width, height, &stars[start..])
    }

    pub(crate) fn draw_with_studio_sky(
        &mut self,
        size: [u32; 2],
        sky: &mut StudioSky,
        stars: &[ProjectedStar],
        formation: Option<&crate::formation_projection::Preview<'_>>,
        viewport: [u32; 4],
        pixels: &mut [u32],
    ) -> Result<(), TryReserveError> {
        let [width, height] = size.map(|extent| extent as usize);
        assert_eq!(width.checked_mul(height), Some(pixels.len()));
        self.reserve_accumulator(pixels.len())?;
        sky.scale_to([width, height], &self.srgb)?;
        let [left, top, right, bottom] = viewport.map(|coordinate| coordinate as usize);
        let left = left.min(width);
        let right = right.clamp(left, width);
        let top = top.min(height);
        let bottom = bottom.clamp(top, height);

        if let Some(formation) = formation {
            let [from_x, from_y, to_x, to_y] =
                formation.bounds.map(|coordinate| coordinate as usize);
            self.accumulate_formation(
                width,
                [
                    from_x.max(left),
                    from_y.max(top),
                    to_x.min(right),
                    to_y.min(bottom),
                ],
                formation,
                Some(sky),
            );
        }
        let result = self.accumulate(width, height, stars);
        pixels.copy_from_slice(&sky.scaled);
        self.write_touched_pixels(pixels, |index, light| {
            let background = sky.linear_at(index % width, index / width);
            std::array::from_fn(|channel| background[channel] + light[channel])
        });
        result
    }

    fn draw_layers(
        &mut self,
        [width, height]: [u32; 2],
        stars: &[ProjectedStar],
        pixels: &mut [u32],
        accumulate: impl FnOnce(
            &mut Self,
            usize,
            usize,
            &[ProjectedStar],
        ) -> Result<(), TryReserveError>,
    ) -> Result<(), TryReserveError> {
        let width = width as usize;
        let height = height as usize;
        assert_eq!(width.checked_mul(height), Some(pixels.len()));

        self.reserve_accumulator(pixels.len())?;
        let result = accumulate(self, width, height, stars);
        pixels.fill(0xff00_0000);
        self.write_touched_pixels(pixels, |_, light| light);
        result
    }

    fn reserve_accumulator(&mut self, count: usize) -> Result<(), TryReserveError> {
        if self.linear.len() < count {
            self.linear.try_reserve_exact(count - self.linear.len())?;
        }
        self.linear.resize(count, [0.0; 3]);

        let blocks = count.div_ceil(64);
        if self.touched.len() < blocks {
            self.touched
                .try_reserve_exact(blocks - self.touched.len())?;
        }
        self.touched.resize(blocks, 0);
        Ok(())
    }

    fn write_touched_pixels(
        &mut self,
        pixels: &mut [u32],
        composite: impl Fn(usize, [f32; 3]) -> [f32; 3],
    ) {
        for (block, map) in self.touched.iter_mut().enumerate() {
            let mut pending = std::mem::take(map);
            while pending != 0 {
                let index = 64 * block + pending.trailing_zeros() as usize;
                pending &= pending - 1;
                let light = std::mem::take(&mut self.linear[index]);
                pixels[index] = self.srgb.pixel(composite(index, light));
            }
        }
    }

    fn accumulate_formation(
        &mut self,
        width: usize,
        [left, top, right, bottom]: [usize; 4],
        formation: &crate::formation_projection::Preview<'_>,
        backdrop: Option<&StudioSky>,
    ) {
        use pixshell_formation::volume::Channels;

        if right <= left || bottom <= top || formation.intensity <= 0.0 {
            return;
        }
        for y in top..bottom {
            for x in left..right {
                let light = formation.volume.transport_pixel(
                    formation.projection,
                    [x as f32 + 0.5, y as f32 + 0.5],
                    Channels::Composite,
                );
                if light.radiance == [0.0; 3] && light.transmission == [1.0; 3] {
                    continue;
                }
                let visible = 1.0
                    - formation.intensity * (1.0 - light.transmission.iter().sum::<f32>() / 3.0);
                let index = y * width + x;
                self.touched[index / 64] |= 1_u64 << (index % 64);
                for (destination, radiance) in self.linear[index].iter_mut().zip(light.radiance) {
                    *destination = *destination * visible
                        + radiance * formation.intensity * formation.exposure;
                }
                if visible < 1.0
                    && let Some(backdrop) = backdrop
                {
                    // The cached sky is added when the touched pixels are resolved. Keep
                    // its extinguished light as a signed delta until the final composite.
                    for (destination, background) in
                        self.linear[index].iter_mut().zip(backdrop.linear_at(x, y))
                    {
                        *destination -= background * (1.0 - visible);
                    }
                }
            }
        }
    }

    fn accumulate(
        &mut self,
        width: usize,
        height: usize,
        stars: &[ProjectedStar],
    ) -> Result<(), TryReserveError> {
        for star in stars {
            if star.surface != 0 {
                self.accumulate_galaxy(width, height, star);
                continue;
            }
            let [center_x, center_y] = star.center;
            let [radius_x, radius_y] = star.radii;
            let x_span = sample_span(center_x, star.point_extent(radius_x), width);
            let y_span = sample_span(center_y, star.point_extent(radius_y), height);
            if x_span.is_empty() || y_span.is_empty() || star.color == [0.0; 3] {
                continue;
            }

            let offset = x_span.start;
            self.horizontal.clear();
            self.horizontal.try_reserve(x_span.len())?;
            self.horizontal.extend(
                x_span.map(|x| point_weight(x as f32 + 0.5 - center_x, radius_x, star.detail)),
            );

            for y in y_span {
                let weight_y = point_weight(y as f32 + 0.5 - center_y, radius_y, star.detail);
                let row_start = y * width + offset;
                let row_end = row_start + self.horizontal.len();
                mark_span(&mut self.touched, row_start, row_end - 1);
                for (channels, &weight_x) in self.linear[row_start..row_end]
                    .iter_mut()
                    .zip(&self.horizontal)
                {
                    let weight = weight_x * weight_y;
                    for (channel, peak) in channels.iter_mut().zip(star.color) {
                        *channel += peak * weight;
                    }
                }
            }
        }
        Ok(())
    }

    fn accumulate_galaxy(&mut self, width: usize, height: usize, star: &ProjectedStar) {
        let [center_x, center_y] = star.center;
        let [extent_x, extent_y] = star.extent();
        let x_span = sample_span(center_x, extent_x, width);
        let y_span = sample_span(center_y, extent_y, height);
        let absorbs = star.volume[0] * star.volume[2] > 0.0;
        if x_span.is_empty() || y_span.is_empty() || (star.color == [0.0; 3] && !absorbs) {
            return;
        }

        for y in y_span.clone() {
            mark_span(
                &mut self.touched,
                y * width + x_span.start,
                y * width + x_span.end - 1,
            );
        }
        let pixels = &mut self.linear[y_span.start * width..y_span.end * width];
        if !cfg!(target_arch = "wasm32")
            && star.volume[0] > 0.0
            && x_span.len() * y_span.len() >= 16_384
        {
            let workers = std::thread::available_parallelism()
                .map_or(1, usize::from)
                .min(8);
            let rows_per_chunk = y_span.len().div_ceil(workers);
            std::thread::scope(|scope| {
                for (index, chunk) in pixels.chunks_mut(rows_per_chunk * width).enumerate() {
                    let first_row = y_span.start + index * rows_per_chunk;
                    let x_span = &x_span;
                    scope.spawn(move || Self::shade_rows(star, width, x_span, first_row, chunk));
                }
            });
        } else {
            Self::shade_rows(star, width, &x_span, y_span.start, pixels);
        }
    }

    fn shade_rows(
        star: &ProjectedStar,
        width: usize,
        x_span: &std::ops::Range<usize>,
        first_row: usize,
        pixels: &mut [[f32; 3]],
    ) {
        let [center_x, center_y] = star.center;
        let [cosine, sine] = star.axis;
        let [major, minor] = star.radii;
        let inv_major = major.recip();
        let inv_minor = minor.recip();
        let palette = crate::galaxy_texture::CompactPalette::decode(star.compact_palette);
        let table = crate::galaxy_texture::decay_table();
        for (row_offset, row) in pixels.chunks_exact_mut(width).enumerate() {
            let dy = (first_row + row_offset) as f32 + 0.5 - center_y;
            for (offset, channels) in row[x_span.clone()].iter_mut().enumerate() {
                let dx = (x_span.start + offset) as f32 + 0.5 - center_x;
                let u = (dx * cosine + dy * sine) * inv_major;
                let v = (dy * cosine - dx * sine) * inv_minor;
                if u.abs() > STAR_SUPPORT || v.abs() > STAR_SUPPORT {
                    continue;
                }
                let [volume_mix, inclination, opacity_scale] = star.volume;
                let profile = [u, v];
                let (shading, transmission) = if volume_mix > 0.0 {
                    let [r, g, b, opacity] =
                        crate::galaxy_volume::sample(profile, star.surface, inclination, minor);
                    let volume = [r, g, b];
                    let shading = if volume_mix == 1.0 {
                        volume
                    } else {
                        let surface = crate::galaxy_texture::sample(
                            profile,
                            star.surface,
                            star.detail,
                            minor,
                            table,
                            palette.as_ref(),
                        );
                        std::array::from_fn(|i| surface[i] + (volume[i] - surface[i]) * volume_mix)
                    };
                    (shading, 1.0 - opacity * opacity_scale * volume_mix)
                } else {
                    let surface = crate::galaxy_texture::sample(
                        profile,
                        star.surface,
                        star.detail,
                        minor,
                        table,
                        palette.as_ref(),
                    );
                    (surface, 1.0)
                };
                for (i, channel) in channels.iter_mut().enumerate() {
                    *channel = *channel * transmission + star.color[i] * shading[i];
                }
            }
        }
    }
}

// Mark an inclusive framebuffer span so final encoding visits pixels in memory order.
fn mark_span(touched: &mut [u64], first: usize, last: usize) {
    let first_block = first / 64;
    let last_block = last / 64;
    let start = u64::MAX << (first % 64);
    let end = u64::MAX >> (63 - last % 64);
    if first_block == last_block {
        touched[first_block] |= start & end;
    } else {
        touched[first_block] |= start;
        touched[first_block + 1..last_block].fill(u64::MAX);
        touched[last_block] |= end;
    }
}

fn sample_span(center: f32, support: f32, length: usize) -> std::ops::Range<usize> {
    // Keep pixel-center tests exact for the f32 coordinates sent to the GPU.
    let center = f64::from(center);
    let support = f64::from(support);
    let first = (center - support - 0.5).ceil() as usize;
    let end = ((center + support - 0.5).floor() + 1.0) as usize;
    first.min(length)..end.min(length)
}

const ENCODER_INTERVALS: usize = 4096;

struct SrgbEncoder {
    first_code: [u8; ENCODER_INTERVALS + 1],
    next_threshold: [f32; 256],
}

impl Default for SrgbEncoder {
    fn default() -> Self {
        // The inverse sRGB function maps each half-code to its exact quantization
        // boundary. A bucket width of 1/4096 is smaller than the minimum spacing
        // of 1/(12.92 * 255), so a bucket can cross at most one boundary.
        let next_threshold = std::array::from_fn(|code| {
            if code == 255 {
                return f32::INFINITY;
            }
            let encoded = (code as f64 + 0.5) / 255.0;
            let linear = if encoded <= 0.040_45 {
                encoded / 12.92
            } else {
                ((encoded + 0.055) / 1.055).powf(2.4)
            };
            let nearest = linear as f32;
            if f64::from(nearest) < linear {
                f32::from_bits(nearest.to_bits() + 1)
            } else {
                nearest
            }
        });
        let mut code = 0;
        let first_code = std::array::from_fn(|bucket| {
            let bucket_start = bucket as f32 / ENCODER_INTERVALS as f32;
            while next_threshold[code] <= bucket_start {
                code += 1;
            }
            code as u8
        });
        Self {
            first_code,
            next_threshold,
        }
    }
}

impl SrgbEncoder {
    fn pixel(&self, [red, green, blue]: [f32; 3]) -> u32 {
        let red = self.encode(red);
        let green = self.encode(green);
        let blue = self.encode(blue);
        if cfg!(target_arch = "wasm32") {
            0xff00_0000 | blue << 16 | green << 8 | red
        } else {
            0xff00_0000 | red << 16 | green << 8 | blue
        }
    }

    fn encode(&self, linear: f32) -> u32 {
        let linear = linear.clamp(0.0, 1.0);
        let bucket = (linear * ENCODER_INTERVALS as f32) as usize;
        let first = usize::from(self.first_code[bucket]);
        first as u32 + u32::from(linear >= self.next_threshold[first])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_field_clears_the_sky_and_applies_occlusion_before_near_particles() {
        use crate::formation_projection::{FieldLayer, Preview};
        use pixshell_formation::volume::{View, Volume};
        use pixshell_formation::{Recipe, compile};

        let size = [80, 64];
        let mut recipe = Recipe::spiral("dust-transmission-check", 71);
        recipe.appearance.stellar_light = 0.0;
        recipe.appearance.arm_light = 0.0;
        recipe.appearance.gas_light = 0.0;
        let dust = Volume::build(&compile(&recipe).unwrap(), 48).unwrap();
        let projection = View::default().projection([40.0, 32.0], 64.0).unwrap();
        let preview = |intensity| Preview {
            revision: 1,
            volume: &dust,
            projection,
            bounds: [0, 0, 80, 64],
            intensity,
            exposure: 1.0,
        };
        let far_to_near = [
            FieldLayer {
                preview: preview(0.0),
                start: 0,
                end: 0,
            },
            FieldLayer {
                preview: preview(1.0),
                start: 1,
                end: 2,
            },
        ];
        let stars = [
            ProjectedStar::gaussian([40.0, 32.0], [15.0, 17.0], [0.58, 0.0, 0.0]),
            ProjectedStar::gaussian([41.0, 30.0], [10.0, 11.0], [0.0, 0.55, 0.0]),
            ProjectedStar::gaussian([35.0, 30.0], [12.0, 9.0], [0.0, 0.0, 0.6]),
        ];
        let mut raster = SoftwareRaster::default();
        let mut pixels = vec![0; (size[0] * size[1]) as usize];
        raster.draw(size[0], size[1], &stars, &mut pixels).unwrap();
        let clear = pixels.clone();
        raster.draw_with_field(size, &[], &[], &mut pixels).unwrap();
        assert!(pixels.iter().all(|&pixel| pixel == 0xff00_0000));

        raster
            .draw_with_field(size, &stars, &far_to_near, &mut pixels)
            .unwrap();
        let cached = StudioSky::from_field(size, &stars, &far_to_near).unwrap();
        let [width, height] = size.map(|dimension| dimension as usize);
        raster
            .accumulate_field(width, height, &stars, &far_to_near)
            .unwrap();
        let mut reference = raster.linear.clone();
        assert!(
            pixels
                .iter()
                .zip(&reference)
                .all(|(&pixel, &light)| { pixel == raster.srgb.pixel(light) })
        );
        blur_studio_sky([width, height], &mut reference).unwrap();
        assert_eq!(cached.linear, reference);
        let mut absorbed = 0;
        for (&direct, &occluded) in clear.iter().zip(&pixels) {
            assert_eq!(direct & 0x0000_ffff, occluded & 0x0000_ffff);
            assert!(direct >= occluded);
            absorbed += usize::from(direct > occluded);
        }
        assert!(absorbed > 20);
    }

    #[test]
    fn studio_blur_conserves_flux_and_softens_the_impulse_on_both_axes() {
        let [width, height] = [31, 23];
        let mut linear = vec![[0.0; 3]; width * height];
        let index = |x, y| (height / 2 + y) * width + (width / 2 + x);
        linear[index(0, 0)] = [2.0, 0.75, 0.125];
        blur_studio_sky([width, height], &mut linear).unwrap();
        let sum = linear.iter().fold([0.0; 3], |sum, color| {
            std::array::from_fn(|channel| sum[channel] + color[channel])
        });
        assert_eq!(sum, [2.0, 0.75, 0.125]);
        assert_eq!(linear[index(2, 0)], linear[index(0, 2)]);
        assert!(linear[index(0, 0)] > linear[index(1, 0)]);
        assert!(linear[index(1, 0)] > linear[index(1, 1)]);
        assert!(linear[index(3, 0)] > linear[index(4, 0)]);
        assert_eq!(linear[index(5, 0)], [0.0; 3]);
    }

    #[test]
    fn studio_sky_softens_only_the_background_and_preserves_it_in_the_viewport() {
        let low_sky = ProjectedStar::gaussian([1.5, 0.5], [0.10; 2], [0.8, 0.5, 0.2]);
        let mut sky = StudioSky::new([4, 2], &[low_sky]).unwrap();
        let mut raster = SoftwareRaster::default();
        let [width, height] = [16, 8];
        let mut pixels = vec![0; (width * height) as usize];
        raster
            .draw_with_studio_sky([width, height], &mut sky, &[], None, [0; 4], &mut pixels)
            .unwrap();
        let untouched = pixels.clone();
        let channels = sky.linear_at(5, 0);
        let peak = 0.8 * ((0.125 * 56.0 + 0.875 * 70.0) / 256.0) * (163.0 / 256.0);
        assert!((channels[0] - peak * 0.16 / (1.0 + peak)).abs() < 1e-6);
        assert!(untouched[1] > 0xff00_0000);
        assert!(untouched[2] < untouched[3] && untouched[3] < untouched[4]);
        let controls = [
            ProjectedStar::gaussian([5.5, 0.5], [0.10; 2], [0.2, 0.1, 0.4]),
            ProjectedStar::gaussian([6.5, 3.5], [0.10; 2], [0.3, 0.7, 0.1]),
        ];
        let viewport = [4, 2, 12, 6];
        raster
            .draw_with_studio_sky(
                [width, height],
                &mut sky,
                &controls,
                None,
                viewport,
                &mut pixels,
            )
            .unwrap();
        let expected =
            std::array::from_fn(|channel| channels[channel] + controls[0].color[channel]);
        assert_eq!(pixels[5], raster.srgb.pixel(expected));
        let inside = sky.linear_at(6, 3);
        assert_eq!(
            pixels[3 * width as usize + 6],
            raster.srgb.pixel(std::array::from_fn(
                |channel| inside[channel] + controls[1].color[channel]
            ))
        );
        assert_eq!(
            pixels[3 * width as usize + 7],
            untouched[3 * width as usize + 7]
        );
        assert_eq!(pixels[4], untouched[4]);

        let mut resized = vec![0; 19 * 10];
        raster
            .draw_with_studio_sky([19, 10], &mut sky, &[], None, [0, 0, 1, 10], &mut resized)
            .unwrap();
        assert_eq!(resized[0], raster.srgb.pixel(sky.linear_at(0, 0)));
        assert_eq!(resized[6], raster.srgb.pixel(sky.linear_at(6, 0)));
        assert_eq!(sky.scaled_size, [19, 10]);
    }

    #[test]
    fn opaque_studio_formation_extinguishes_the_visible_cached_sky() {
        use pixshell_formation::volume::{View, Volume};
        use pixshell_formation::{Recipe, compile};

        let [width, height] = [80, 64];
        let index = |x, y| (y * width + x) as usize;
        let mut sky = StudioSky::new(
            [width / 2, height / 2],
            &[ProjectedStar::gaussian(
                [20.0, 16.0],
                [30.0; 2],
                [0.65, 0.4, 0.2],
            )],
        )
        .unwrap();
        let mut raster = SoftwareRaster::default();
        let mut pixels = vec![0; (width * height) as usize];
        let viewport = [27, 21, 54, 43];
        raster
            .draw_with_studio_sky([width, height], &mut sky, &[], None, viewport, &mut pixels)
            .unwrap();
        let before = pixels.clone();
        let star = compile(&Recipe::star("transparency-reference", 71)).unwrap();
        let volume = Volume::build(&star, 24).unwrap();
        let preview = crate::formation_projection::Preview {
            revision: 1,
            volume: &volume,
            projection: View::default()
                .projection([40.0, 32.0], height as f32)
                .unwrap(),
            bounds: [0, 0, width, height],
            intensity: 1.0,
            exposure: 0.0,
        };
        raster
            .draw_with_studio_sky(
                [width, height],
                &mut sky,
                &[],
                Some(&preview),
                viewport,
                &mut pixels,
            )
            .unwrap();
        assert_ne!(before[index(40, 32)], 0xff00_0000);
        assert_eq!(pixels[index(40, 32)], 0xff00_0000);
        for y in 0..height {
            for x in 0..width {
                if !(27..54).contains(&x) || !(21..43).contains(&y) {
                    assert_eq!(pixels[index(x, y)], before[index(x, y)]);
                }
            }
        }
    }

    #[test]
    fn projected_star_has_a_contiguous_instance_layout() {
        assert_eq!(std::mem::size_of::<ProjectedStar>(), 76);
        assert_eq!(std::mem::offset_of!(ProjectedStar, center), 0);
        assert_eq!(std::mem::offset_of!(ProjectedStar, radii), 8);
        assert_eq!(std::mem::offset_of!(ProjectedStar, color), 16);
        assert_eq!(std::mem::offset_of!(ProjectedStar, axis), 28);
        assert_eq!(std::mem::offset_of!(ProjectedStar, detail), 36);
        assert_eq!(std::mem::offset_of!(ProjectedStar, surface), 40);
        assert_eq!(std::mem::offset_of!(ProjectedStar, volume), 44);
        assert_eq!(std::mem::offset_of!(ProjectedStar, depth), 56);
        assert_eq!(std::mem::offset_of!(ProjectedStar, compact_palette), 60);
    }

    #[test]
    fn a_dust_lane_dims_light_behind_the_volume() {
        let center = [64.5, 64.5];
        let point = ProjectedStar::gaussian(center, [1.0; 2], [0.8; 3]);
        let dust = ProjectedStar::volume(center, 20.0, [0.0; 3], [1.0, 0.0], 4, 1.0, 1.0);
        let mut raster = SoftwareRaster::default();
        let mut pixels = vec![0; 128 * 128];
        raster.draw(128, 128, &[point, dust], &mut pixels).unwrap();
        let attenuated = pixels[64 * 128 + 64] & 255;
        raster.draw(128, 128, &[dust, point], &mut pixels).unwrap();
        let direct = pixels[64 * 128 + 64] & 255;
        assert!(attenuated < direct / 2);
    }

    #[test]
    fn compact_emitters_keep_flux_and_flicker_less_across_pixel_phases() {
        fn phase_variation(emitter: ProjectedStar) -> f32 {
            let mut minimum = f32::INFINITY;
            let mut maximum = 0.0_f32;
            for dx in 0..=50 {
                for dy in 0..=50 {
                    let center = [35.5 + dx as f32 * 0.01, 35.5 + dy as f32 * 0.01];
                    let sum: [f32; 2] = std::array::from_fn(|axis| {
                        let sigma = emitter.radii[axis];
                        sample_span(center[axis], emitter.point_extent(sigma), 72)
                            .map(|pixel| {
                                point_weight(
                                    pixel as f32 + 0.5 - center[axis],
                                    sigma,
                                    emitter.detail,
                                )
                            })
                            .sum()
                    });
                    let flux = emitter.color[0] * sum[0] * sum[1];
                    minimum = minimum.min(flux);
                    maximum = maximum.max(flux);
                }
            }
            (maximum - minimum) / maximum
        }

        let original = ProjectedStar::gaussian([4.5, 4.5], [0.45; 2], [0.1, 0.2, 0.3]);
        let mut wide = ProjectedStar {
            radii: [1.8; 2],
            ..original
        };
        let streak_before = ProjectedStar {
            radii: [0.35, 7.0],
            ..original
        };
        let mut streak = streak_before;
        let mut filtered = original;
        stabilize_compact_emitters(std::slice::from_mut(&mut filtered));
        stabilize_compact_emitters(std::slice::from_mut(&mut wide));
        stabilize_compact_emitters(std::slice::from_mut(&mut streak));
        assert_eq!(filtered.center, original.center);
        assert_eq!(filtered.radii, original.radii);
        assert_eq!(filtered.color, original.color);
        assert_eq!(filtered.detail, 1.0);
        assert_eq!(wide.radii, [1.8; 2]);
        assert_eq!(wide.detail, 0.0);
        assert_eq!(streak.radii, [0.35, 7.0]);
        assert_eq!(streak.detail, 1.0);
        assert_eq!(wide.color, original.color);
        assert_eq!(streak.color, original.color);
        let before = phase_variation(original);
        let after = phase_variation(filtered);
        assert!(before > 0.14);
        assert!(after < 0.001, "{before:.3} before, {after:.6} after");
        let before = phase_variation(streak_before);
        let after = phase_variation(streak);
        assert!(before > 0.20);
        assert!(after < 0.001, "{before:.3} streak before, {after:.6} after");
        let sampled_total: f32 = (-5..=5)
            .map(|pixel| point_weight(pixel as f32 - 0.37, 0.45, 1.0))
            .sum();
        assert!((sampled_total - 0.45 * std::f32::consts::TAU.sqrt()).abs() < 1e-5);
    }

    #[test]
    fn gaussian_uses_pixel_centers_and_clips_at_three_sigma() {
        let mut raster = SoftwareRaster::default();
        let mut pixels = [0; 9 * 9];
        let star = ProjectedStar::gaussian([4.5, 4.5], [1.0; 2], [1.0, 0.0, 0.0]);

        raster.draw(9, 9, &[star], &mut pixels).unwrap();

        assert_eq!(pixels[4 * 9 + 4], 0xffff_0000);
        assert_eq!(pixels[4 * 9 + 3], 0xffcc_0000);
        assert_eq!(pixels[4 * 9 + 5], 0xffcc_0000);
        assert_eq!(pixels[3 * 9 + 4], 0xffcc_0000);
        assert_eq!(pixels[5 * 9 + 5], 0xffa3_0000);
        assert_eq!(pixels[4 * 9 + 7], 0xff1b_0000);
        assert_eq!(pixels[4 * 9 + 8], 0xff00_0000);
    }

    #[test]
    fn anisotropic_gaussian_has_independent_axes_and_cutoffs() {
        let mut raster = SoftwareRaster::default();
        let mut pixels = [0; 21 * 21];
        let star = ProjectedStar::gaussian([10.5, 10.5], [0.5, 3.0], [1.0, 0.0, 0.0]);

        raster.draw(21, 21, &[star], &mut pixels).unwrap();
        assert_eq!(pixels[10 * 21 + 11], 0xff67_0000);
        assert_eq!(pixels[16 * 21 + 10], 0xff67_0000);
        assert_eq!(pixels[10 * 21 + 12], 0xff00_0000);
        assert_eq!(pixels[19 * 21 + 10], 0xff1b_0000);
        assert_eq!(pixels[20 * 21 + 10], 0xff00_0000);
    }

    #[test]
    fn activity_map_marks_exact_spans_across_block_boundaries() {
        let mut touched = [0; 4];
        mark_span(&mut touched, 60, 143);
        mark_span(&mut touched, 153, 155);
        assert_eq!(touched, [0xf000_0000_0000_0000, u64::MAX, 0xe00_ffff, 0]);
    }

    #[test]
    fn exposure_combines_overlapping_stars_in_linear_light() {
        let mut raster = SoftwareRaster::default();
        let mut pixels = [0];
        let star = ProjectedStar::gaussian([0.5, 0.5], [0.25; 2], [0.25, 0.125, 0.6]);

        raster.draw(1, 1, &[star, star], &mut pixels).unwrap();
        assert_eq!(pixels, [0xffbc_89ff]);

        raster.draw(1, 1, &[], &mut pixels).unwrap();
        assert_eq!(pixels, [0xff00_0000]);
    }

    #[test]
    fn offscreen_centers_can_light_edge_pixels_without_wrapping() {
        let mut raster = SoftwareRaster::default();
        let mut pixels = [0; 8];
        let star = ProjectedStar::gaussian([-0.5, 0.5], [0.5; 2], [1.0, 0.0, 0.0]);

        raster.draw(4, 2, &[star], &mut pixels).unwrap();

        assert_eq!(pixels[0], 0xff67_0000);
        assert_eq!(pixels[1], 0xff00_0000);
        assert_eq!(pixels[3], 0xff00_0000);
        assert_eq!(pixels[4], 0xff25_0000);
    }

    #[test]
    fn support_snapping_excludes_pixels_just_beyond_the_cutoff() {
        let mut raster = SoftwareRaster::default();
        let mut pixels = [0; 2056];
        let star = ProjectedStar::gaussian([2056.8337, 0.5], [0.777_903_6; 2], [1.0, 0.0, 0.0]);

        raster.draw(2056, 1, &[star], &mut pixels).unwrap();

        assert_eq!(pixels[2054], 0xff00_0000);
        assert_ne!(pixels[2055], 0xff00_0000);
    }

    #[test]
    fn srgb_encoder_preserves_every_eight_bit_quantization_boundary() {
        let encoder = SrgbEncoder::default();
        for code in 0..255 {
            let higher = encoder.next_threshold[code];
            let lower = f32::from_bits(higher.to_bits() - 1);
            assert_eq!(encoder.encode(lower), code as u32);
            assert_eq!(encoder.encode(higher), code as u32 + 1);
        }
        for step in 0..=u16::MAX {
            let linear = f32::from(step) / f32::from(u16::MAX);
            let input = f64::from(linear);
            let encoded = if input <= 0.003_130_8 {
                12.92 * input
            } else {
                1.055 * input.powf(1.0 / 2.4) - 0.055
            };
            assert_eq!(encoder.encode(linear), (encoded * 255.0).round() as u32);
        }
    }
}

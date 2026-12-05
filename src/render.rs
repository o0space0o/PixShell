use std::collections::TryReserveError;

use crate::camera::{View, cross, dot};

pub const STAR_SUPPORT: f32 = 3.0;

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

/// Enable detector-area integration on nearly unresolved circular cores.
/// Both renderers integrate the intrinsic profile without widening it first.
pub(crate) fn stabilize_compact_emitters(emitters: &mut [ProjectedStar]) {
    const FULL_RESPONSE_SIGMA: f32 = 0.80;
    const RESOLVED_SIGMA: f32 = 1.20;

    for emitter in emitters {
        let [sigma, vertical] = emitter.radii;
        if emitter.surface != 0 || sigma != vertical || sigma <= 0.0 || sigma >= RESOLVED_SIGMA {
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
        let width = width as usize;
        let height = height as usize;
        assert_eq!(width.checked_mul(height), Some(pixels.len()));

        if self.linear.len() < pixels.len() {
            self.linear
                .try_reserve_exact(pixels.len() - self.linear.len())?;
        }
        self.linear.resize(pixels.len(), [0.0; 3]);

        let blocks = pixels.len().div_ceil(64);
        if self.touched.len() < blocks {
            self.touched
                .try_reserve_exact(blocks - self.touched.len())?;
        }
        self.touched.resize(blocks, 0);

        let result = self.accumulate(width, height, stars);
        pixels.fill(0xff00_0000);
        for (block, map) in self.touched.iter_mut().enumerate() {
            let mut pending = std::mem::take(map);
            while pending != 0 {
                let index = 64 * block + pending.trailing_zeros() as usize;
                pending &= pending - 1;
                let [red, green, blue] = std::mem::take(&mut self.linear[index]);
                let red = self.srgb.encode(red);
                let green = self.srgb.encode(green);
                let blue = self.srgb.encode(blue);
                pixels[index] = if cfg!(target_arch = "wasm32") {
                    0xff00_0000 | blue << 16 | green << 8 | red
                } else {
                    0xff00_0000 | red << 16 | green << 8 | blue
                };
            }
        }
        result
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

fn gaussian(delta: f32, sigma: f32) -> f32 {
    let normalized = delta / sigma;
    (-0.5 * normalized * normalized).exp()
}

fn point_weight(delta: f32, sigma: f32, response: f32) -> f32 {
    if response == 0.0 {
        return gaussian(delta, sigma);
    }
    let distance = delta.abs();
    let inverse = std::f32::consts::FRAC_1_SQRT_2 / sigma;
    let upper = error_function((distance + 0.5) * inverse);
    let lower = error_function((distance - 0.5) * inverse);
    let integrated = 1.253_314_1 * sigma * (upper - lower).max(0.0);
    let centered = if response == 1.0 || distance > STAR_SUPPORT * sigma {
        0.0
    } else {
        gaussian(distance, sigma) * (1.0 - response)
    };
    centered + integrated * response
}

/// Abramowitz and Stegun 7.1.26. The shader uses the same coefficients.
fn error_function(x: f32) -> f32 {
    let squared = x * x;
    let t = (1.0 + 0.327_591_1 * x.abs()).recip();
    let polynomial = ((((1.061_405_4 * t - 1.453_152_1) * t + 1.421_413_8) * t - 0.284_496_72) * t
        + 0.254_829_6)
        * t;
    (1.0 - polynomial * (-squared).exp()).copysign(x)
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
    fn projected_star_has_a_contiguous_instance_layout() {
        assert_eq!(std::mem::size_of::<ProjectedStar>(), 60);
        assert_eq!(std::mem::offset_of!(ProjectedStar, center), 0);
        assert_eq!(std::mem::offset_of!(ProjectedStar, radii), 8);
        assert_eq!(std::mem::offset_of!(ProjectedStar, color), 16);
        assert_eq!(std::mem::offset_of!(ProjectedStar, axis), 28);
        assert_eq!(std::mem::offset_of!(ProjectedStar, detail), 36);
        assert_eq!(std::mem::offset_of!(ProjectedStar, surface), 40);
        assert_eq!(std::mem::offset_of!(ProjectedStar, volume), 44);
        assert_eq!(std::mem::offset_of!(ProjectedStar, depth), 56);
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
                    let center = [4.5 + dx as f32 * 0.01, 4.5 + dy as f32 * 0.01];
                    let sum: [f32; 2] = std::array::from_fn(|axis| {
                        let sigma = emitter.radii[axis];
                        sample_span(center[axis], emitter.point_extent(sigma), 10)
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
        let mut streak = ProjectedStar {
            radii: [0.35, 7.0],
            ..original
        };
        let mut filtered = original;
        stabilize_compact_emitters(std::slice::from_mut(&mut filtered));
        stabilize_compact_emitters(std::slice::from_mut(&mut wide));
        stabilize_compact_emitters(std::slice::from_mut(&mut streak));
        assert_eq!(filtered.center, original.center);
        assert_eq!(filtered.radii, original.radii);
        assert_eq!(filtered.color, original.color);
        assert_eq!(filtered.detail, 1.0);
        assert_eq!(wide.radii, [1.8; 2]);
        assert_eq!(streak.radii, [0.35, 7.0]);
        assert_eq!(wide.color, original.color);
        assert_eq!(streak.color, original.color);
        let before = phase_variation(original);
        let after = phase_variation(filtered);
        assert!(before > 0.14);
        assert!(after < 0.001, "{before:.3} before, {after:.6} after");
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

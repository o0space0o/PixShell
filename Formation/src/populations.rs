use std::f32::consts::TAU;

use crate::random::{mix_seed, signed_unit, unit};
use crate::{Recipe, Sample, StarPoint};

const ELLIPTICAL_SEED: u64 = 0xc3bb_a0d7_9698_4b11;
const CLUSTER_SEED: u64 = 0x7d09_9fc5_8cf8_9d79;
const CLUSTER_GRID: usize = 18;
const KERNEL_SUPPORT: f32 = 3.4;

#[derive(Clone, Debug)]
pub(super) struct Elliptical {
    major: [f32; 2],
    inverse_axes: [f32; 3],
    inverse_radius: f32,
    inverse_sersic: f32,
    deprojection: f32,
    sersic_scale: f32,
    inverse_halo_radius_squared: f32,
    light: [f32; 3],
    gradient: f32,
}

impl Elliptical {
    pub(super) fn new(
        recipe: &Recipe,
        axis_ratio: f32,
        thickness: f32,
        sersic_index: f32,
        effective_radius: f32,
    ) -> Self {
        let phase = unit(recipe.seed, ELLIPTICAL_SEED, 0) * TAU;
        let (sin, cos) = phase.sin_cos();
        let inverse_sersic = 1.0 / sersic_index;
        Self {
            major: [cos, sin],
            inverse_axes: [1.0, 1.0 / axis_ratio, 1.0 / thickness],
            inverse_radius: 1.0 / effective_radius,
            inverse_sersic,
            deprojection: 1.0 - 0.6097 * inverse_sersic + 0.05463 * inverse_sersic.powi(2),
            sersic_scale: 2.0 * sersic_index - 1.0 / 3.0 + 0.009_876 * inverse_sersic,
            inverse_halo_radius_squared: (1.74 * effective_radius).recip().powi(2),
            light: recipe
                .appearance
                .stellar_color
                .map(|channel| channel * 24.0 * recipe.appearance.stellar_light),
            gradient: 0.11 + 0.12 * unit(recipe.seed, ELLIPTICAL_SEED, 1),
        }
    }

    pub(super) fn sample(&self, [x, y, z]: [f32; 3]) -> Sample {
        let [cos, sin] = self.major;
        let axes = [x * cos + y * sin, y * cos - x * sin, z];
        let radius_squared: f32 = axes
            .into_iter()
            .zip(self.inverse_axes)
            .map(|(coordinate, scale)| (coordinate * scale).powi(2))
            .sum();
        if radius_squared >= 1.0 {
            return Sample::default();
        }
        let radius = radius_squared.sqrt();
        // A softened Prugniel–Simien deprojection of the Sérsic light profile.
        // The soft central cusp remains finite in both direct and voxel sampling.
        let scaled = (radius_squared * self.inverse_radius.powi(2) + 0.027_f32.powi(2)).sqrt();
        let spheroid = scaled.powf(-self.deprojection)
            * (-self.sersic_scale * scaled.powf(self.inverse_sersic)).exp();
        let halo = 0.0030 * (-radius_squared * self.inverse_halo_radius_squared).exp();
        let density = (spheroid + halo) * (1.0 - ease(0.82, 1.0, radius));
        let blue = 1.0 + self.gradient * ease(0.12, 0.86, radius);
        Sample {
            stars: [
                self.light[0] * density,
                self.light[1] * density,
                self.light[2] * density * blue,
            ],
            ..Sample::default()
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Cluster {
    points: Vec<StarPoint>,
    bins: Vec<Vec<u16>>,
    inverse_core_squared: f32,
    outer_radius_squared: f32,
    unresolved_light: [f32; 3],
}

impl Cluster {
    pub(super) fn new(
        recipe: &Recipe,
        stars: u16,
        core_radius: f32,
        outer_radius: f32,
        giant_fraction: f32,
        temperature_scale: f32,
    ) -> Self {
        let seed = recipe.seed;
        let normalization = f32::from(stars).recip().sqrt() * 25.3;
        let mut points = Vec::with_capacity(usize::from(stars));
        let mut bins = vec![Vec::new(); CLUSTER_GRID.pow(3)];
        for index in 0..stars {
            let stream = mix_seed(seed ^ CLUSTER_SEED ^ u64::from(index));
            let roll = unit(stream, CLUSTER_SEED, 0);
            let red_giant = roll < giant_fraction;
            let visible = unit(stream, CLUSTER_SEED, 1);
            let core = if red_giant {
                core_radius * 0.82
            } else {
                core_radius
            };
            // Invert the Plummer enclosed-mass law, truncated at the tidal radius.
            let mass_at_edge = (outer_radius / outer_radius.hypot(core)).powi(3);
            let fraction = (mass_at_edge * unit(stream, CLUSTER_SEED, 2)).powf(2.0 / 3.0);
            let radius = core * (fraction / (1.0 - fraction)).sqrt();
            let azimuth = unit(stream, CLUSTER_SEED, 3) * TAU;
            let polar = signed_unit(stream, CLUSTER_SEED, 4);
            let planar = (1.0 - polar * polar).sqrt();
            let (sin, cos) = azimuth.sin_cos();
            let position = [
                radius * planar * cos,
                radius * planar * sin,
                radius * polar * 0.94,
            ];
            let temperature_pick = unit(stream, CLUSTER_SEED, 5);
            let [temperature, strength, kernel_sigma] = if red_giant {
                [
                    3_900.0 + 1_300.0 * temperature_pick,
                    3.9 + 12.0 * visible.powi(3),
                    0.0088 + 0.0052 * visible,
                ]
            } else if roll > 0.963 {
                [
                    7_200.0 + 4_900.0 * temperature_pick,
                    3.1 + 4.6 * visible.powi(2),
                    0.0080 + 0.0040 * visible,
                ]
            } else {
                [
                    4_950.0 + 1_400.0 * temperature_pick,
                    0.21 + 3.9 * visible.powi(3),
                    0.0077 + 0.0043 * visible,
                ]
            };
            let temperature_kelvin = temperature * temperature_scale;
            let color = spectral_rgb(temperature_kelvin);
            let density = strength * normalization * (0.0122 / kernel_sigma).powi(3);
            let radiance = std::array::from_fn(|channel| {
                color[channel]
                    * recipe.appearance.stellar_color[channel]
                    * recipe.appearance.stellar_light
                    * density
            });
            let point = StarPoint {
                position,
                temperature_kelvin,
                kernel_sigma,
                radiance,
            };
            let support = kernel_sigma * KERNEL_SUPPORT;
            let lower = position.map(|axis| bin_coordinate(axis - support));
            let upper = position.map(|axis| bin_coordinate(axis + support));
            for z in lower[2]..=upper[2] {
                for y in lower[1]..=upper[1] {
                    for x in lower[0]..=upper[0] {
                        bins[bin_index([x, y, z])].push(index);
                    }
                }
            }
            points.push(point);
        }
        let population_light = f32::from(stars).sqrt() / 640.0_f32.sqrt();
        let unresolved_light = std::array::from_fn(|channel| {
            [0.023, 0.016, 0.011][channel]
                * recipe.appearance.stellar_color[channel]
                * recipe.appearance.stellar_light
                * population_light
        });
        Self {
            points,
            bins,
            inverse_core_squared: core_radius.recip().powi(2),
            outer_radius_squared: outer_radius.powi(2),
            unresolved_light,
        }
    }

    pub(super) fn stars(&self) -> &[StarPoint] {
        &self.points
    }

    pub(super) fn diffuse_sample(&self, [x, y, z]: [f32; 3]) -> Sample {
        let radius_squared = x * x + y * y + (z / 0.94).powi(2);
        if radius_squared >= self.outer_radius_squared {
            return Sample::default();
        }
        let plummer = 1.0 + radius_squared * self.inverse_core_squared;
        let tidal_taper = 1.0
            - ease(
                0.5041 * self.outer_radius_squared,
                self.outer_radius_squared,
                radius_squared,
            );
        let density = tidal_taper / (plummer * plummer * plummer.sqrt());
        Sample {
            stars: self.unresolved_light.map(|peak| peak * density),
            ..Sample::default()
        }
    }

    pub(super) fn sample(&self, position: [f32; 3]) -> Sample {
        let mut sample = self.diffuse_sample(position);
        for &index in &self.bins[bin_index(position.map(bin_coordinate))] {
            let star = &self.points[usize::from(index)];
            let distance_squared: f32 = position
                .into_iter()
                .zip(star.position)
                .map(|(sample, center)| (sample - center).powi(2))
                .sum::<f32>()
                / star.kernel_sigma.powi(2);
            if distance_squared < KERNEL_SUPPORT.powi(2) {
                let intensity = (-0.5 * distance_squared).exp()
                    * (1.0 - ease(2.5_f32.powi(2), KERNEL_SUPPORT.powi(2), distance_squared));
                for channel in 0..3 {
                    sample.stars[channel] += star.radiance[channel] * intensity;
                }
            }
        }
        sample
    }
}

fn bin_coordinate(value: f32) -> usize {
    (((value + 1.0) * 0.5 * CLUSTER_GRID as f32) as usize).min(CLUSTER_GRID - 1)
}

fn bin_index([x, y, z]: [usize; 3]) -> usize {
    (z * CLUSTER_GRID + y) * CLUSTER_GRID + x
}

fn spectral_rgb(temperature: f32) -> [f32; 3] {
    // Sample the Planck spectrum in three visible bands, relative to a
    // 6,500 K white balance. These coefficients are display-linear proxies.
    let response: [f32; 3] = [610.0e-9, 540.0e-9, 460.0e-9].map(|wavelength| {
        let constant = 0.014_387_77 / wavelength;
        (constant / 6_500.0_f32).exp_m1() / (constant / temperature).exp_m1()
    });
    let maximum = response.into_iter().fold(0.0, f32::max);
    response.map(|value| value / maximum)
}

fn ease(start: f32, end: f32, value: f32) -> f32 {
    let t = ((value - start) / (end - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

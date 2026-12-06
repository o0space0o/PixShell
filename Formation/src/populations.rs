use std::f32::consts::TAU;

use crate::random::{mix_seed, signed_unit, unit};
use crate::{ELLIPTICAL_STRUCTURE_REVISION, Recipe, Sample, StarPoint};

const ELLIPTICAL_SEED: u64 = 0xc3bb_a0d7_9698_4b11;
const CLUSTER_SEED: u64 = 0x7d09_9fc5_8cf8_9d79;
const CLUSTER_GRID: usize = 18;
const KERNEL_SUPPORT: f32 = 3.4;
const PROFILE_SAMPLES: usize = 256;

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
    structure: Option<EllipticalStructure>,
}

#[derive(Clone, Debug)]
struct EllipticalStructure {
    populations: Vec<StarPoint>,
    inverse_core_squared: f32,
    inner_population: f32,
    phases: [f32; 2],
    dust_inclination: [f32; 2],
    dust_density: f32,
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
        let light = recipe
            .appearance
            .stellar_color
            .map(|channel| channel * 24.0 * recipe.appearance.stellar_light);
        let structure = (recipe.generator_revision >= ELLIPTICAL_STRUCTURE_REVISION).then(|| {
            let draw = |index| unit(recipe.seed, ELLIPTICAL_SEED, index);
            let peak = light.into_iter().fold(0.0, f32::max);
            let nuclear_color = light.map(|value| 0.62 * value + 0.38 * peak);
            let inclination = 0.17 + 0.85 * draw(7);
            let nucleus = StarPoint {
                position: [0.0; 3],
                temperature_kelvin: 5100.0 + 1600.0 * draw(6),
                kernel_sigma: 0.0065 + 0.009 * draw(3).powf(1.7),
                radiance: nuclear_color.map(|value| value * (0.18 + 0.32 * draw(4))),
            };
            // The nucleus and bright cluster populations can be finer than
            // a voxel. The integrated volume represents the diffuse stars.
            let count = 56 + (draw(10) * 55.0) as usize;
            let mut populations = Vec::with_capacity(count + 1);
            populations.push(nucleus);
            for index in 0..count {
                let random = |channel| draw(16 + 7 * index as u64 + channel);
                let radius = 0.095 + 0.68 * random(0).powf(1.35);
                let height = 2.0 * random(1) - 1.0;
                let plane = radius * (1.0 - height * height).sqrt();
                let (sine, cosine) = (TAU * random(2)).sin_cos();
                let x = plane * cosine;
                let y = plane * sine * axis_ratio;
                let strength = 0.026 + 0.16 * random(3).powi(5);
                let tint = random(4);
                populations.push(StarPoint {
                    position: [
                        x * cos - y * sin,
                        x * sin + y * cos,
                        radius * height * thickness,
                    ],
                    temperature_kelvin: 4200.0 + 2300.0 * tint,
                    kernel_sigma: 0.0045 + 0.0025 * random(5),
                    radiance: light.map(|value| {
                        (value * (0.98 - 0.24 * tint) + peak * 0.22 * tint) * strength
                    }),
                });
            }
            EllipticalStructure {
                populations,
                inverse_core_squared: (0.062 + 0.065 * draw(5)).recip().powi(2),
                inner_population: 0.082 + 0.16 * draw(2),
                phases: [draw(8) * TAU, draw(9) * TAU],
                dust_inclination: [inclination.sin(), inclination.cos()],
                dust_density: recipe.appearance.dust_density,
            }
        });
        Self {
            major: [cos, sin],
            inverse_axes: [1.0, 1.0 / axis_ratio, 1.0 / thickness],
            inverse_radius: 1.0 / effective_radius,
            inverse_sersic,
            deprojection: 1.0 - 0.6097 * inverse_sersic + 0.05463 * inverse_sersic.powi(2),
            sersic_scale: 2.0 * sersic_index - 1.0 / 3.0 + 0.009_876 * inverse_sersic,
            inverse_halo_radius_squared: (1.74 * effective_radius).recip().powi(2),
            light,
            gradient: 0.11 + 0.12 * unit(recipe.seed, ELLIPTICAL_SEED, 1),
            structure,
        }
    }

    pub(super) fn stars(&self) -> &[StarPoint] {
        self.structure
            .as_ref()
            .map_or(&[], |structure| &structure.populations)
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
        let boundary = 1.0 - ease(0.82, 1.0, radius);
        let density = (spheroid + halo) * boundary;
        if let Some(structure) = &self.structure {
            let [u, v, w] = axes;
            let [first, second] = structure.phases;
            // A compact population resolves within the older spheroid. Its
            // central light blends toward ivory, while the envelope retains
            // the older population's authored spectrum.
            let inner = structure.inner_population
                * (1.0 + radius_squared * structure.inverse_core_squared)
                    .recip()
                    .powi(2)
                * boundary;
            let structure_band = ease(0.05, 0.20, radius) * (1.0 - ease(0.61, 0.91, radius));
            let variation =
                (14.2 * u + 7.6 * v + first).sin() * (23.0 * v - 12.0 * w + second).sin();
            let fine_variation = (47.0 * u - 31.0 * v + 12.0 * w + second).sin()
                * (19.0 * u + 52.0 * v - 23.0 * w + first).sin();
            let population = 1.0 + structure_band * (0.21 * variation + 0.12 * fine_variation);
            let warm_gradient = 0.92 - 0.24 * ease(0.12, 0.84, radius);
            let peak = self.light.into_iter().fold(0.0, f32::max);
            let dust = if structure.dust_density > 0.0 {
                let [sin, cos] = structure.dust_inclination;
                let lane_height = cos * w
                    - sin * v
                    - 0.048 * (12.0 * u + first).sin()
                    - 0.023 * (25.0 * u + 8.0 * v + second).sin();
                let fragments =
                    0.2 + 0.8 * (0.5 + 0.5 * (23.0 * u - 31.0 * v + second).sin()).powi(2);
                let support = ease(0.025, 0.11, radius) * (1.0 - ease(0.36, 0.72, radius));
                structure.dust_density
                    * fragments
                    * support
                    * (1.0 - ease(0.008, 0.043, lane_height.abs()))
            } else {
                0.0
            };
            return Sample {
                stars: std::array::from_fn(|channel| {
                    let tint = [1.0, 0.88 + 0.12 * warm_gradient, warm_gradient][channel];
                    density * population * self.light[channel] * tint
                        + inner * (self.light[channel] * 0.40 + peak * 0.60)
                }),
                dust,
                ..Sample::default()
            };
        }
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
    density: Option<KingDensity>,
}

#[derive(Clone, Debug)]
struct KingDensity {
    density: [f32; PROFILE_SAMPLES + 1],
    cumulative: [f32; PROFILE_SAMPLES + 1],
}

impl KingDensity {
    fn new(core_radius: f32, outer_radius: f32) -> Self {
        let edge = (outer_radius / core_radius).hypot(1.0);
        let density_at = |fraction: f32| {
            let scaled_radius = (fraction * outer_radius / core_radius).hypot(1.0);
            let q = (scaled_radius / edge).min(1.0);
            // Abel deprojection of the empirical King surface-density law.
            // The normalization cancels when sampling the enclosed population.
            let density = q.acos() - q * (1.0 - q * q).sqrt();
            density.max(0.0) / scaled_radius.powi(3)
        };
        let center = density_at(0.0).recip();
        let mut cumulative = [0.0; PROFILE_SAMPLES + 1];
        let density = std::array::from_fn(|index| {
            let fraction = index as f32 / PROFILE_SAMPLES as f32;
            if index > 0 {
                let midpoint = (index as f32 - 0.5) / PROFILE_SAMPLES as f32;
                cumulative[index] = cumulative[index - 1] + density_at(midpoint) * midpoint.powi(2);
            }
            density_at(fraction) * center
        });
        Self {
            density,
            cumulative,
        }
    }

    fn radius_fraction(&self, roll: f32) -> f32 {
        let mass = roll * self.cumulative[PROFILE_SAMPLES];
        let upper = self
            .cumulative
            .partition_point(|&sample| sample < mass)
            .clamp(1, PROFILE_SAMPLES);
        let lower_mass = self.cumulative[upper - 1];
        let in_shell = (mass - lower_mass) / (self.cumulative[upper] - lower_mass);
        (upper as f32 - 1.0 + in_shell.clamp(0.0, 1.0)) / PROFILE_SAMPLES as f32
    }

    fn at(&self, radius_fraction: f32) -> f32 {
        let index = radius_fraction * PROFILE_SAMPLES as f32;
        let lower = (index as usize).min(PROFILE_SAMPLES - 1);
        self.density[lower]
            + (self.density[lower + 1] - self.density[lower]) * (index - lower as f32)
    }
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
        let use_empirical_density = recipe.generator_revision >= 3;
        let density = use_empirical_density.then(|| KingDensity::new(core_radius, outer_radius));
        let giant_density =
            use_empirical_density.then(|| KingDensity::new(core_radius * 0.82, outer_radius));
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
            let roll_radius = unit(stream, CLUSTER_SEED, 2);
            let profile = if red_giant { &giant_density } else { &density };
            let radius = if let Some(profile) = profile {
                outer_radius * profile.radius_fraction(roll_radius)
            } else {
                // Earlier recipes preserve their truncated Plummer distribution.
                let mass_at_edge = (outer_radius / outer_radius.hypot(core)).powi(3);
                let fraction = (mass_at_edge * roll_radius).powf(2.0 / 3.0);
                core * (fraction / (1.0 - fraction)).sqrt()
            };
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
            let [temperature, mut strength, kernel_sigma] = if red_giant {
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
            if use_empirical_density {
                strength *= if red_giant {
                    0.68 + 1.50 * visible.powi(6)
                } else {
                    0.42 + 0.55 * visible.powi(2)
                };
            }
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
        let unresolved_exposure = if use_empirical_density { 0.75 } else { 1.0 };
        let unresolved_light = std::array::from_fn(|channel| {
            [0.023, 0.016, 0.011][channel]
                * recipe.appearance.stellar_color[channel]
                * recipe.appearance.stellar_light
                * population_light
                * unresolved_exposure
        });
        Self {
            points,
            bins,
            inverse_core_squared: core_radius.recip().powi(2),
            outer_radius_squared: outer_radius.powi(2),
            unresolved_light,
            density,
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
        let density = if let Some(profile) = &self.density {
            profile.at((radius_squared / self.outer_radius_squared).sqrt())
        } else {
            let plummer = 1.0 + radius_squared * self.inverse_core_squared;
            let tidal_taper = 1.0
                - ease(
                    0.5041 * self.outer_radius_squared,
                    self.outer_radius_squared,
                    radius_squared,
                );
            tidal_taper / (plummer * plummer * plummer.sqrt())
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn king_density_keeps_dense_centers_and_sparse_cores_distinct() {
        let dense = KingDensity::new(0.077, 0.89);
        let sparse = KingDensity::new(0.417, 0.91);
        assert!(dense.at(0.25) < 0.12 * sparse.at(0.25));
        assert!(dense.radius_fraction(0.5) + 0.16 < sparse.radius_fraction(0.5));
        for profile in [dense, sparse] {
            assert!((profile.at(0.0) - 1.0).abs() < 1e-6);
            assert_eq!(profile.at(1.0), 0.0);
            let mut radius = 0.0;
            for count in 1..1_000 {
                let next = profile.radius_fraction(count as f32 / 1000.0);
                assert!(next > radius && next < 1.0);
                radius = next;
            }
        }
    }

    #[test]
    fn king_density_projects_back_to_the_observed_form() {
        let core = 0.17_f32;
        let tidal = 0.91_f32;
        let profile = KingDensity::new(core, tidal);
        let integrate = |radius: f32| {
            let depth = (tidal * tidal - radius * radius).sqrt();
            let step = depth / 512.0;
            (0..512)
                .map(|index| {
                    let z = (index as f32 + 0.5) * step;
                    profile.at(radius.hypot(z) / tidal) * step
                })
                .sum::<f32>()
        };
        let cutoff = (tidal / core).hypot(1.0).recip();
        let center = integrate(0.0);
        for radius in [0.07_f32, 0.17, 0.34, 0.60, 0.82] {
            let expected = (((radius / core).hypot(1.0).recip() - cutoff) / (1.0 - cutoff)).powi(2);
            assert!((integrate(radius) / center - expected).abs() < 0.002);
        }
    }
}

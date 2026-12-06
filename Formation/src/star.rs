//! Visible-light source function on an opaque stellar photosphere.

use std::f32::consts::TAU;

use crate::random::{mix_seed, signed_unit, unit};
use crate::{Recipe, SOLAR_RADIUS_LIGHT_YEARS};

const GRANULE_SEED: u64 = 0x7d7a_3ab9_5cf5_873f;
const ACTIVITY_SEED: u64 = 0x31a0_81ef_7f0e_693d;
const EVOLVED_CONVECTION_REVISION: u32 = 3;

/// Deterministic radiance on the unit sphere. The outer boundary represents the
/// visible photosphere. Its interior is optically thick in visible light.
#[derive(Clone, Debug)]
pub struct Photosphere {
    quiet: [f32; 3],
    spot_tint: [f32; 3],
    limb_darkening: f32,
    convection: Convection,
    activity: f32,
    grain_seed: u32,
    spots: Vec<Spot>,
}

#[derive(Clone, Debug)]
enum Convection {
    Legacy {
        strength: f32,
        frequency: f32,
    },
    Photospheric {
        strength: f32,
        fine_frequency: f32,
        evolved_fraction: f32,
        evolved_frequency: f32,
    },
}

#[derive(Clone, Debug)]
struct Spot {
    center: [f32; 3],
    east: [f32; 3],
    north: [f32; 3],
    radius: f32,
    ellipticity: f32,
    phase: f32,
    structure_seed: u32,
}

impl Photosphere {
    pub(super) fn new(
        recipe: &Recipe,
        temperature_kelvin: f32,
        limb_darkening: f32,
        granulation: f32,
        activity: f32,
    ) -> Self {
        let salt = mix_seed(recipe.seed ^ GRANULE_SEED);
        let quiet_spectrum = spectral_rgb(temperature_kelvin);
        let cool_spectrum = spectral_rgb(temperature_kelvin * 0.79);
        let quiet = std::array::from_fn(|channel| {
            quiet_spectrum[channel]
                * recipe.appearance.stellar_color[channel]
                * recipe.appearance.stellar_light
        });
        let spot_tint = std::array::from_fn(|channel| {
            (cool_spectrum[channel] / quiet_spectrum[channel]).clamp(0.35, 1.05)
        });
        let legacy = recipe.generator_revision < EVOLVED_CONVECTION_REVISION;
        let fine_seed = unit(recipe.seed, GRANULE_SEED, 1);
        let radius_solar = recipe.scale_light_years / SOLAR_RADIUS_LIGHT_YEARS;
        let (convection, activity) = if legacy {
            let cool_envelope = 1.0 - ease(7_150.0, 10_400.0, temperature_kelvin);
            (
                Convection::Legacy {
                    strength: granulation * (0.038 + 0.962 * cool_envelope),
                    frequency: 103.0 + 26.0 * fine_seed,
                },
                activity * (0.30 + 0.70 * cool_envelope),
            )
        } else {
            // Radius and temperature distinguish these display regimes without
            // inferring a luminosity class or mass from appearance alone.
            let nondegenerate = ease(0.04, 0.065, radius_solar);
            let cool_envelope = 1.0 - ease(7_100.0, 11_400.0, temperature_kelvin);
            let cool_giant = 1.0 - ease(4_800.0, 6_700.0, temperature_kelvin);
            let evolved_fraction = ease(0.95, 2.45, radius_solar.log10()) * cool_giant;
            (
                Convection::Photospheric {
                    strength: granulation * cool_envelope * nondegenerate,
                    fine_frequency: 248.0 + 48.0 * fine_seed,
                    evolved_fraction,
                    evolved_frequency: 1.95 + 0.68 * unit(recipe.seed, GRANULE_SEED, 2),
                },
                activity * cool_envelope * nondegenerate * (1.0 - 0.88 * evolved_fraction),
            )
        };
        let count = 3 + (unit(recipe.seed, ACTIVITY_SEED, 1) * 4.0) as usize;
        let spots = if activity == 0.0 {
            Vec::new()
        } else {
            (0..count)
                .flat_map(|group| {
                    let seed = mix_seed(recipe.seed ^ ACTIVITY_SEED ^ group as u64);
                    let longitude = TAU * unit(seed, ACTIVITY_SEED, 1);
                    let latitude = (0.115 + 0.37 * unit(seed, ACTIVITY_SEED, 2))
                        .copysign(signed_unit(seed, ACTIVITY_SEED, 3));
                    let primary = 0.015 + 0.029 * unit(seed, ACTIVITY_SEED, 4).powi(2);
                    let offset = primary * (1.55 + 0.65 * unit(seed, ACTIVITY_SEED, 5));
                    [
                        Spot::new(latitude, longitude, primary, seed),
                        Spot::new(
                            latitude + 0.22 * offset,
                            longitude + offset,
                            primary * 0.66,
                            !seed,
                        ),
                    ]
                })
                .collect()
        };
        Self {
            quiet,
            spot_tint,
            limb_darkening,
            convection,
            activity,
            grain_seed: salt as u32 ^ (salt >> 32) as u32,
            spots,
        }
    }

    pub fn limb_darkening(&self) -> f32 {
        self.limb_darkening
    }

    /// Linear gray-atmosphere limb law, relative to the center of the disk.
    pub fn limb_response(&self, cosine_to_view: f32) -> f32 {
        1.0 - self.limb_darkening * (1.0 - cosine_to_view.clamp(0.0, 1.0))
    }

    /// Disk-center reference radiance for an unresolved optical source.
    pub fn reference_color(&self) -> [f32; 3] {
        match self.convection {
            Convection::Legacy { .. } => self.surface([0.0, 0.0, 1.0], 1.0),
            Convection::Photospheric { .. } => self.quiet,
        }
    }

    /// Display-linear source RGB for a surface direction and viewing angle.
    /// Texture is attached to the rotating model in all three dimensions.
    pub fn surface(&self, normal: [f32; 3], cosine_to_view: f32) -> [f32; 3] {
        let length_squared = dot(normal, normal);
        if !length_squared.is_finite()
            || length_squared <= f32::MIN_POSITIVE
            || !cosine_to_view.is_finite()
        {
            return [0.0; 3];
        }
        let normal = normal.map(|component| component * length_squared.sqrt().recip());
        let variation = self.convection.variation(normal, self.grain_seed);
        let deficit = self.activity
            * self
                .spots
                .iter()
                .map(|spot| spot.deficit(normal))
                .fold(0.0, f32::max);
        let limb = self.limb_response(cosine_to_view);
        std::array::from_fn(|channel| {
            self.quiet[channel]
                * limb
                * variation[channel]
                * (1.0 - deficit)
                * (1.0 + deficit * (self.spot_tint[channel] - 1.0))
        })
    }

    /// Intersect a ray with the opaque surface. A hit blocks background light.
    pub fn trace(&self, origin: [f32; 3], direction: [f32; 3]) -> Option<[f32; 3]> {
        let origin = origin.map(f64::from);
        let direction = direction.map(f64::from);
        let magnitude = direction
            .iter()
            .map(|component| component.powi(2))
            .sum::<f64>()
            .sqrt();
        if !magnitude.is_finite()
            || magnitude <= 0.0
            || origin.iter().any(|value| !value.is_finite())
        {
            return None;
        }
        let direction = direction.map(|component| component / magnitude);
        let distance_to_center: f64 = origin
            .iter()
            .zip(direction)
            .map(|(origin, ray)| -origin * ray)
            .sum();
        let closest: [f64; 3] =
            std::array::from_fn(|axis| origin[axis] + distance_to_center * direction[axis]);
        let discriminant = 1.0
            - closest
                .iter()
                .map(|component| component.powi(2))
                .sum::<f64>();
        if discriminant < 0.0 {
            return None;
        }
        let cosine = discriminant.sqrt();
        if distance_to_center + cosine <= 0.0 {
            return None;
        }
        let side = if distance_to_center - cosine > 0.0 {
            -1.0
        } else {
            1.0
        };
        let normal =
            std::array::from_fn(|axis| (closest[axis] + side * cosine * direction[axis]) as f32);
        Some(self.surface(normal, cosine as f32))
    }
}

impl Convection {
    fn variation(&self, normal: [f32; 3], seed: u32) -> [f32; 3] {
        match *self {
            Self::Legacy {
                strength,
                frequency,
            } if strength > 0.0 => {
                let cells = warped_cells(normal, frequency, seed);
                let granules = grain(normal.map(|axis| 327.0 * axis), seed ^ 0x61d0_49bb);
                let groups = grain(normal.map(|axis| 29.0 * axis), seed ^ 0xa73b_46f2);
                [1.0 + strength
                    * (0.36 * (cells - 0.64) + 0.115 * (granules - 0.5) + 0.075 * (groups - 0.5));
                    3]
            }
            Self::Photospheric {
                strength,
                fine_frequency,
                evolved_fraction,
                evolved_frequency,
            } if strength > 0.0 => {
                let fine = warped_cells(normal, fine_frequency, seed);
                let groups = grain(normal.map(|axis| 37.0 * axis), seed ^ 0xa73b_46f2);
                let small_scale = (1.0 - 0.84 * evolved_fraction)
                    * (0.205 * (fine - 0.64) + 0.026 * (groups - 0.5));
                let large_scale = if evolved_fraction > 0.0 {
                    // Infrared interferometry of pi¹ Gruis resolves granules
                    // around one quarter of the diameter. Supergiants show
                    // large brightness variations at millimeter wavelengths,
                    // so retain an irregular low-order field under the cells.
                    let local = normal.map(|axis| evolved_frequency * axis);
                    let warped = std::array::from_fn(|axis| {
                        let distortion = grain(
                            local.map(|coordinate| coordinate * 0.73 + 12.5 * axis as f32),
                            seed ^ 0xd3c7_70ab,
                        );
                        local[axis] + 0.82 * (distortion - 0.5)
                    });
                    let cells = grain(warped, seed ^ 0x24f7_3b9d);
                    let envelope = grain(normal.map(|axis| 0.86 * axis), seed ^ 0xdc6e_9d2b);
                    let texture = grain(warped.map(|axis| axis * 3.8), seed ^ 0x8bc4_e173);
                    let hotspot = ease(0.47, 0.82, cells) * ease(0.33, 0.76, envelope);
                    evolved_fraction
                        * (1.29 * (cells - 0.50)
                            + 0.47 * (envelope - 0.50)
                            + 0.66 * hotspot
                            + 0.27 * (0.5 + cells) * (texture - 0.50))
                } else {
                    0.0
                };
                [0.85, 1.0, 1.17].map(|sensitivity| {
                    (1.0 + strength * (small_scale + sensitivity * large_scale)).max(0.18)
                })
            }
            _ => [1.0; 3],
        }
    }
}

impl Spot {
    fn new(latitude: f32, longitude: f32, radius: f32, seed: u64) -> Self {
        let (latitude_sin, latitude_cos) = latitude.sin_cos();
        let (longitude_sin, longitude_cos) = longitude.sin_cos();
        Self {
            center: [
                latitude_cos * longitude_cos,
                latitude_cos * longitude_sin,
                latitude_sin,
            ],
            east: [-longitude_sin, longitude_cos, 0.0],
            north: [
                -latitude_sin * longitude_cos,
                -latitude_sin * longitude_sin,
                latitude_cos,
            ],
            radius,
            ellipticity: 0.71 + 0.29 * unit(seed, ACTIVITY_SEED, 6),
            phase: TAU * unit(seed, ACTIVITY_SEED, 7),
            structure_seed: seed as u32 ^ (seed >> 32) as u32,
        }
    }

    fn deficit(&self, normal: [f32; 3]) -> f32 {
        if dot(self.center, normal) < 1.0 - self.radius.powi(2) * 0.84 {
            return 0.0;
        }
        let east = dot(self.east, normal) / self.radius;
        let north = dot(self.north, normal) / (self.ellipticity * self.radius);
        let radius = east.hypot(north);
        let angle = north.atan2(east);
        let curvature = grain([east * 2.8, north * 2.8, self.phase], self.structure_seed);
        let uneven = 0.22 * (curvature - 0.5) + 0.022 * (3.0 * angle + self.phase).sin();
        let umbra = 1.0 - ease(0.32, 0.52, radius + uneven);
        let penumbra = 1.0 - ease(0.56, 1.02, radius - uneven);
        let fibril_phase = 21.0 * angle + self.phase + 4.4 * curvature + 2.1 * radius;
        let fibril = 1.0 + 0.11 * ease(0.35, 0.59, radius) * fibril_phase.cos();
        let pores = grain(
            [east * 9.0, north * 9.0, 3.0],
            self.structure_seed ^ 0x61d0_49bb,
        );
        0.62 * umbra * (1.0 - 0.14 * ease(0.49, 0.92, pores)) + 0.27 * penumbra * fibril
    }
}

fn dot(first: [f32; 3], second: [f32; 3]) -> f32 {
    first[0] * second[0] + first[1] * second[1] + first[2] * second[2]
}

fn ease(start: f32, end: f32, value: f32) -> f32 {
    let t = ((value - start) / (end - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn cell_hash([x, y, z]: [i32; 3], seed: u32) -> u32 {
    let mut hash = seed
        ^ (x as u32).wrapping_mul(0x9e37_79b9)
        ^ (y as u32).wrapping_mul(0x85eb_ca6b)
        ^ (z as u32).wrapping_mul(0xc2b2_ae35);
    hash = (hash ^ (hash >> 16)).wrapping_mul(0x7feb_352d);
    hash = (hash ^ (hash >> 15)).wrapping_mul(0x846c_a68b);
    hash ^ (hash >> 16)
}

fn warped_cells(normal: [f32; 3], frequency: f32, seed: u32) -> f32 {
    let local = normal.map(|axis| frequency * axis);
    let warped = std::array::from_fn(|axis| {
        let offset = 19.0 * axis as f32;
        let texture = grain(
            local.map(|coordinate| coordinate * 1.07 + offset),
            seed ^ 0x7d09_9fc5,
        );
        local[axis] + (texture - 0.5)
    });
    convection(warped, seed)
}

fn convection(position: [f32; 3], seed: u32) -> f32 {
    let floor = position.map(|axis| axis.floor() as i32);
    let part: [f32; 3] = std::array::from_fn(|axis| position[axis] - floor[axis] as f32);
    let mut first = f32::INFINITY;
    let mut second = f32::INFINITY;
    let mut first_bits = 0;
    for z in -1..=1 {
        for y in -1..=1 {
            for x in -1..=1 {
                let offset = [x, y, z];
                let absolute = std::array::from_fn(|axis| floor[axis] + offset[axis]);
                let bits = cell_hash(absolute, seed);
                let displacement: [f32; 3] = std::array::from_fn(|axis| {
                    let jitter = ((bits >> (axis * 8)) & 0xff) as f32 * (0.72 / 255.0);
                    part[axis] - (offset[axis] as f32 + 0.14 + jitter)
                });
                let distance = dot(displacement, displacement);
                if distance < first {
                    second = first;
                    first = distance;
                    first_bits = bits;
                } else {
                    second = second.min(distance);
                }
            }
        }
    }
    let bright = 0.87 + ((first_bits >> 24) as f32) * (0.25 / 255.0);
    let core = 1.06 - 0.18 * first.sqrt().min(1.0);
    bright * core * ease(0.040, 0.27, second.sqrt() - first.sqrt())
}

fn grain(position: [f32; 3], seed: u32) -> f32 {
    let [x, y, z] = position.map(|axis| axis.floor() as i32);
    let [a, b, c] = position.map(|axis| ease(0.0, 1.0, axis - axis.floor()));
    let sample = |x, y, z| (cell_hash([x, y, z], seed) >> 8) as f32 * (1.0 / 16_777_216.0);
    let row = |y, z| sample(x, y, z) * (1.0 - a) + sample(x + 1, y, z) * a;
    let plane = |z| row(y, z) * (1.0 - b) + row(y + 1, z) * b;
    plane(z) * (1.0 - c) + plane(z + 1) * c
}

pub(super) fn spectral_rgb(temperature_kelvin: f32) -> [f32; 3] {
    // Sample the Planck distribution in three visible bands relative to white
    // balance at 6,500 K. Temperature determines hue while authored exposure
    // controls display intensity independently of the physical stellar radius.
    let radiance: [f32; 3] = [610.0e-9, 540.0e-9, 460.0e-9].map(|wavelength| {
        let wavelength_constant = 0.014_387_77 / wavelength;
        (wavelength_constant / 6_500.0_f32).exp_m1()
            / (wavelength_constant / temperature_kelvin).exp_m1()
    });
    let maximum = radiance.into_iter().fold(0.0, f32::max);
    radiance.map(|value| value / maximum)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photosphere(radius_solar: f32, temperature: f32, revision: u32) -> Photosphere {
        let mut recipe = Recipe::star("convection-review", 0x7d09_fc48_c615_0287);
        recipe.scale_light_years = radius_solar * SOLAR_RADIUS_LIGHT_YEARS;
        recipe.generator_revision = revision;
        Photosphere::new(&recipe, temperature, 0.62, 1.0, 0.0)
    }

    fn angular_difference(surface: &Photosphere, separation: f32) -> f32 {
        let mut total = 0.0;
        for index in 0..180 {
            let angle = index as f32 * TAU / 180.0;
            let (sin, cos) = angle.sin_cos();
            let (next_sin, next_cos) = (angle + separation).sin_cos();
            let first = surface.surface([cos, sin, 0.0], 1.0)[0];
            let second = surface.surface([next_cos, next_sin, 0.0], 1.0)[0];
            total += (first - second).abs();
        }
        total / 180.0
    }

    #[test]
    fn evolved_surfaces_have_coherent_cells_on_larger_angular_scales() {
        let giant = photosphere(320.0, 3_900.0, EVOLVED_CONVECTION_REVISION);
        let dwarf = photosphere(0.55, 3_900.0, EVOLVED_CONVECTION_REVISION);
        let near = 0.015;
        let far = 0.46;
        assert!(angular_difference(&giant, far) > 3.0 * angular_difference(&giant, near));
        assert!(angular_difference(&giant, far) > 2.0 * angular_difference(&dwarf, far));
        assert!(angular_difference(&dwarf, near) > 0.55 * angular_difference(&dwarf, far));
        assert_eq!(giant.reference_color(), dwarf.reference_color());
    }

    #[test]
    fn radiative_and_degenerate_photospheres_keep_a_quiet_disk() {
        let mut recipe = Recipe::star("quiet-disk-review", 256);
        for (radius_solar, temperature) in [(0.01, 5_000.0), (12.0, 18_000.0)] {
            recipe.scale_light_years = radius_solar * SOLAR_RADIUS_LIGHT_YEARS;
            let surface = Photosphere::new(&recipe, temperature, 0.61, 1.0, 1.0);
            assert!(surface.spots.is_empty());
            assert_eq!(angular_difference(&surface, 0.64), 0.0);
            assert_eq!(
                surface.surface([0.0, 0.0, 1.0], 1.0),
                surface.reference_color()
            );
        }
    }

    #[test]
    fn earlier_revisions_keep_the_same_fine_pattern_at_every_physical_scale() {
        let giant = photosphere(320.0, 3_900.0, 2);
        let dwarf = photosphere(0.55, 3_900.0, 2);
        assert!(angular_difference(&dwarf, 0.47) > 0.02);
        for index in 0..64 {
            let angle = index as f32 * TAU / 64.0;
            let (sin, cos) = angle.sin_cos();
            assert_eq!(
                giant.surface([cos, sin, 0.0], 1.0),
                dwarf.surface([cos, sin, 0.0], 1.0)
            );
        }
        assert_eq!(giant.reference_color(), giant.surface([0.0, 0.0, 1.0], 1.0));
    }
}

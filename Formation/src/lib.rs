//! Deterministic astronomical formations in normalized local coordinates.
//!
//! The disk lies on the XY plane. Sample the full volume within `[-1, 1]^3`
//! and scale its coordinates by the recipe's light-year radius for placement.
//! Samples are independent of time, camera, output resolution, and sample order.

use std::fmt;

use serde::{Deserialize, Serialize};

pub mod author;
pub mod batch;
pub mod catalog;
pub mod curated;
pub mod format;
pub mod volume;

mod cloud;
mod point_spread;
mod populations;
mod random;
mod spiral;
mod star;
#[cfg(test)]
mod tests;

pub use format::{DeepField, FormatError};
pub use star::Photosphere;

/// The IAU nominal solar radius in Julian light-years.
pub const SOLAR_RADIUS_LIGHT_YEARS: f32 = 7.353_555e-8;
pub const MIN_STAR_RADIUS_LIGHT_YEARS: f32 = 3.0e-10;
pub const MAX_STAR_RADIUS_LIGHT_YEARS: f32 = 2.0e-4;
pub const MIN_STAR_TEMPERATURE_KELVIN: f32 = 2_300.0;
pub const MAX_STAR_TEMPERATURE_KELVIN: f32 = 45_000.0;
pub const MIN_CLOUD_RADIUS_LIGHT_YEARS: f32 = 0.02;
pub const MAX_CLOUD_RADIUS_LIGHT_YEARS: f32 = 4_000.0;
pub const GENERATOR_REVISION: u32 = 4;
pub const ELLIPTICAL_STRUCTURE_REVISION: u32 = 4;
const FIRST_STAR_AND_CLOUD_REVISION: u32 = 2;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    Spiral,
    BarredSpiral,
    Elliptical,
    GlobularCluster,
    Star,
    Cloud,
}

pub const SUPPORTED_FAMILIES: &[Family] = &[
    Family::Spiral,
    Family::BarredSpiral,
    Family::Elliptical,
    Family::GlobularCluster,
    Family::Star,
    Family::Cloud,
];

/// Large-scale geometry of a gas and dust volume.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CloudShape {
    Diffuse,
    Shell,
    NestedShell,
    Bipolar,
    Quadrupolar,
    Torus,
    Barrel,
    BowShock,
    Filaments,
    Pillars,
    Jets,
    FilledCenter,
}

impl CloudShape {
    pub const ALL: &[Self] = &[
        Self::Diffuse,
        Self::Shell,
        Self::NestedShell,
        Self::Bipolar,
        Self::Quadrupolar,
        Self::Torus,
        Self::Barrel,
        Self::BowShock,
        Self::Filaments,
        Self::Pillars,
        Self::Jets,
        Self::FilledCenter,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Diffuse => "Diffuse cloud",
            Self::Shell => "Shell",
            Self::NestedShell => "Nested shells",
            Self::Bipolar => "Bipolar lobes",
            Self::Quadrupolar => "Quadrupolar lobes",
            Self::Torus => "Torus",
            Self::Barrel => "Open barrel",
            Self::BowShock => "Bow shock",
            Self::Filaments => "Filaments",
            Self::Pillars => "Pillars",
            Self::Jets => "Collimated jets",
            Self::FilledCenter => "Filled center",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Winding {
    Logarithmic,
    VariablePitch,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub arms: u8,
    pub winding: Winding,
    pub pitch_degrees: f32,
    pub arm_width: f32,
    pub disk_height: f32,
    pub bulge_radius: f32,
    pub warp: f32,
    pub asymmetry: f32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    /// Older disk and bulge, in linear RGB.
    pub stellar_color: [f32; 3],
    /// Young spiral stars or the secondary ionized component of a cloud, in linear RGB.
    pub young_color: [f32; 3],
    /// Primary emission from star-forming gas or an ionized cloud, in linear RGB.
    pub gas_color: [f32; 3],
    pub stellar_light: f32,
    pub arm_light: f32,
    pub gas_light: f32,
    pub dust_density: f32,
}

/// Shape controls for volumetric clouds, spheroids, stellar populations, and photospheres.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Profile {
    Elliptical {
        axis_ratio: f32,
        thickness: f32,
        sersic_index: f32,
        effective_radius: f32,
    },
    GlobularCluster {
        stars: u16,
        core_radius: f32,
        outer_radius: f32,
        giant_fraction: f32,
        temperature_scale: f32,
    },
    Star {
        temperature_kelvin: f32,
        limb_darkening: f32,
        granulation: f32,
        activity: f32,
    },
    Cloud {
        /// Large-scale support of the gas and dust field.
        shape: CloudShape,
        /// Transverse flattening relative to the longest axis.
        axis_ratio: f32,
        /// Cavity, lobe spacing, or core scale within the selected morphology.
        cavity: f32,
        /// Characteristic width of the shell, ridge, or stream.
        thickness: f32,
        /// Seeded deformation and density contrast.
        structure: f32,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    pub rotation_radians_per_second: f32,
    pub orbit_period_seconds: f32,
    /// Semimajor radius of the formation's orbit, in light-years.
    pub orbit_radius_light_years: f32,
    /// Semiminor radius divided by the semimajor radius.
    #[serde(
        default = "default_orbit_axis_ratio",
        skip_serializing_if = "is_circular_orbit"
    )]
    pub orbit_axis_ratio: f32,
    /// Tilt the orbital plane from local +Y toward local +Z, in radians.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub orbit_inclination_radians: f32,
    /// Rotate the orbit's line of nodes from local +X toward local +Y, in radians.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub orbit_ascending_node_radians: f32,
    /// Reverse orbital phase progression while preserving the authored starting position.
    #[serde(default, skip_serializing_if = "is_false")]
    pub orbit_retrograde: bool,
    pub phase_radians: f32,
    /// Length of the authored transition, on the same local track clock.
    pub duration_seconds: f32,
    pub fade_in_seconds: f32,
    pub fade_out_seconds: f32,
}

fn default_orbit_axis_ratio() -> f32 {
    1.0
}

fn is_circular_orbit(value: &f32) -> bool {
    *value == default_orbit_axis_ratio()
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionPose {
    pub rotation_radians: f32,
    /// Local 3D offset from the authored position, which is the position at time zero.
    pub orbit_offset_light_years: [f32; 3],
    pub intensity: f32,
}

impl Motion {
    /// Evaluate an analytic display-time track without integrating frame deltas.
    pub fn pose_at(&self, seconds: f64) -> MotionPose {
        let seconds = if seconds.is_finite() { seconds } else { 0.0 };
        let tau = std::f64::consts::TAU;
        let phase = f64::from(self.phase_radians);
        let spin = f64::from(self.rotation_radians_per_second);
        let rotation = if spin == 0.0 {
            phase
        } else {
            phase + seconds.rem_euclid(tau / spin.abs()) * spin
        };
        MotionPose {
            rotation_radians: rotation.rem_euclid(tau) as f32,
            orbit_offset_light_years: self.orbit_offset(seconds, phase),
            intensity: self.intensity_at(seconds),
        }
    }

    /// Evaluate only the emission envelope for unresolved sources.
    pub fn intensity_at(&self, seconds: f64) -> f32 {
        let seconds = if seconds.is_finite() { seconds } else { 0.0 };
        fade_progress(seconds, self.fade_in_seconds)
            * fade_progress(
                f64::from(self.duration_seconds) - seconds,
                self.fade_out_seconds,
            )
    }

    fn orbit_offset(&self, seconds: f64, phase: f64) -> [f32; 3] {
        let radius = f64::from(self.orbit_radius_light_years);
        if radius == 0.0 {
            return [0.0; 3];
        }
        let period = f64::from(self.orbit_period_seconds);
        let elapsed = seconds.rem_euclid(period);
        if elapsed == 0.0 {
            return [0.0; 3];
        }
        let arc = elapsed / period * std::f64::consts::TAU;
        let orbit = if self.orbit_retrograde {
            phase - arc
        } else {
            phase + arc
        };
        let (origin_y, origin_x) = phase.sin_cos();
        let (orbit_y, orbit_x) = orbit.sin_cos();
        let x = (orbit_x - origin_x) * radius;
        let y = (orbit_y - origin_y) * radius * f64::from(self.orbit_axis_ratio);
        if self.orbit_inclination_radians == 0.0 && self.orbit_ascending_node_radians == 0.0 {
            return [x as f32, y as f32, 0.0];
        }

        // Tip the ellipse around its line of nodes, then orient that line in
        // the formation's reference plane. Both positions use the same basis.
        let (tilt_sin, tilt_cos) = f64::from(self.orbit_inclination_radians).sin_cos();
        let (node_sin, node_cos) = f64::from(self.orbit_ascending_node_radians).sin_cos();
        let planar_y = y * tilt_cos;
        [
            (x * node_cos - planar_y * node_sin) as f32,
            (x * node_sin + planar_y * node_cos) as f32,
            (y * tilt_sin) as f32,
        ]
    }
}

fn fade_progress(elapsed: f64, duration: f32) -> f32 {
    if duration == 0.0 {
        return 1.0;
    }
    let progress = (elapsed / f64::from(duration)).clamp(0.0, 1.0) as f32;
    progress * progress * (3.0 - 2.0 * progress)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    /// Stable catalog identity. Renaming a recipe does not change its sample values.
    pub id: String,
    #[serde(with = "seed_string")]
    pub seed: u64,
    #[serde(default = "legacy_generator_revision")]
    pub generator_revision: u32,
    pub family: Family,
    pub scale_light_years: f32,
    pub shape: Shape,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Profile>,
    pub appearance: Appearance,
    pub motion: Motion,
}

impl Recipe {
    /// Presents the formation in the interface while retaining its exact file identifier.
    pub fn display_name(&self) -> String {
        let mut name = String::with_capacity(self.id.len());
        for word in self.id.split('-').filter(|word| !word.is_empty()) {
            if !name.is_empty() {
                name.push(' ');
            }
            name.push_str(word);
        }
        if let Some(initial) = name.get_mut(..1) {
            initial.make_ascii_uppercase();
        }
        name
    }

    /// A luminous disk with warm older stars, cool arms and patchy emission gas.
    pub fn spiral(id: impl Into<String>, seed: u64) -> Self {
        Self {
            id: id.into(),
            seed,
            generator_revision: GENERATOR_REVISION,
            family: Family::Spiral,
            scale_light_years: 48_000.0,
            shape: Shape {
                arms: 2,
                winding: Winding::VariablePitch,
                pitch_degrees: 24.0,
                arm_width: 0.067,
                disk_height: 0.040,
                bulge_radius: 0.142,
                warp: 0.048,
                asymmetry: 0.67,
            },
            profile: None,
            appearance: Appearance {
                stellar_color: [1.0, 0.71, 0.46],
                young_color: [0.46, 0.67, 1.0],
                gas_color: [1.0, 0.24, 0.43],
                stellar_light: 1.25,
                arm_light: 2.45,
                gas_light: 3.1,
                dust_density: 27.0,
            },
            motion: Motion {
                rotation_radians_per_second: std::f32::consts::TAU / 120.0,
                orbit_period_seconds: 90.0,
                orbit_radius_light_years: 0.0,
                orbit_axis_ratio: default_orbit_axis_ratio(),
                orbit_inclination_radians: 0.0,
                orbit_ascending_node_radians: 0.0,
                orbit_retrograde: false,
                phase_radians: 0.0,
                duration_seconds: 20.0,
                fade_in_seconds: 0.0,
                fade_out_seconds: 0.0,
            },
        }
    }

    /// A warm elongated stellar bar with arms rooted near the bar tips.
    pub fn barred_spiral(id: impl Into<String>, seed: u64) -> Self {
        let mut recipe = Self::spiral(id, seed);
        recipe.family = Family::BarredSpiral;
        recipe.scale_light_years = 61_000.0;
        recipe.shape.pitch_degrees = 18.0;
        recipe.shape.arm_width = 0.059;
        recipe.shape.bulge_radius = 0.124;
        recipe.appearance.stellar_color = [1.0, 0.79, 0.55];
        recipe.appearance.young_color = [0.40, 0.62, 1.0];
        recipe
    }

    /// An older triaxial stellar population with a compact nucleus.
    pub fn elliptical(id: impl Into<String>, seed: u64) -> Self {
        let mut recipe = Self::spiral(id, seed);
        recipe.family = Family::Elliptical;
        recipe.scale_light_years = 77_000.0;
        recipe.profile = Some(Profile::Elliptical {
            axis_ratio: 0.76,
            thickness: 0.57,
            sersic_index: 3.6,
            effective_radius: 0.31,
        });
        recipe.appearance.stellar_color = [1.0, 0.73, 0.47];
        recipe.appearance.stellar_light = 1.8;
        recipe.appearance.arm_light = 0.0;
        recipe.appearance.gas_light = 0.0;
        recipe.appearance.dust_density = 0.0;
        recipe.motion.rotation_radians_per_second *= 0.65;
        recipe
    }

    /// A representative resolved population in a centrally concentrated cluster.
    pub fn globular_cluster(id: impl Into<String>, seed: u64) -> Self {
        let mut recipe = Self::spiral(id, seed);
        recipe.family = Family::GlobularCluster;
        recipe.scale_light_years = 78.0;
        recipe.profile = Some(Profile::GlobularCluster {
            stars: 640,
            core_radius: 0.29,
            outer_radius: 0.91,
            giant_fraction: 0.11,
            temperature_scale: 1.0,
        });
        recipe.appearance.stellar_color = [1.0; 3];
        recipe.appearance.stellar_light = 1.4;
        recipe.appearance.arm_light = 0.0;
        recipe.appearance.gas_light = 0.0;
        recipe.appearance.dust_density = 0.0;
        recipe.motion.rotation_radians_per_second *= 0.55;
        recipe
    }

    /// A near-solar photosphere at the IAU nominal solar radius and temperature.
    pub fn star(id: impl Into<String>, seed: u64) -> Self {
        let mut recipe = Self::spiral(id, seed);
        recipe.family = Family::Star;
        recipe.scale_light_years = SOLAR_RADIUS_LIGHT_YEARS;
        recipe.profile = Some(Profile::Star {
            temperature_kelvin: 5_772.0,
            limb_darkening: 0.62,
            granulation: 0.80,
            activity: 0.43,
        });
        recipe.appearance.stellar_color = [1.0; 3];
        recipe.appearance.stellar_light = 1.0;
        recipe.appearance.arm_light = 0.0;
        recipe.appearance.gas_light = 0.0;
        recipe.appearance.dust_density = 0.0;
        recipe.motion.rotation_radians_per_second = std::f32::consts::TAU / 95.0;
        recipe
    }

    /// An ionized gas and dust volume with separately editable shape and light.
    pub fn cloud(id: impl Into<String>, seed: u64) -> Self {
        let mut recipe = Self::spiral(id, seed);
        recipe.family = Family::Cloud;
        recipe.scale_light_years = 12.0;
        recipe.profile = Some(Profile::Cloud {
            shape: CloudShape::Diffuse,
            axis_ratio: 0.72,
            cavity: 0.50,
            thickness: 0.11,
            structure: 0.66,
        });
        recipe.appearance.young_color = [0.26, 0.70, 1.0];
        recipe.appearance.gas_color = [1.0, 0.21, 0.35];
        recipe.appearance.stellar_light = 0.0;
        recipe.appearance.arm_light = 2.9;
        recipe.appearance.gas_light = 4.8;
        recipe.appearance.dust_density = 1.8;
        recipe.motion.rotation_radians_per_second *= 0.65;
        recipe
    }

    pub fn validate(&self) -> Result<(), ModelError> {
        if !(legacy_generator_revision()..=GENERATOR_REVISION).contains(&self.generator_revision)
            || (matches!(self.family, Family::Star | Family::Cloud)
                && self.generator_revision < FIRST_STAR_AND_CLOUD_REVISION)
        {
            return Err(ModelError::new(
                "generator_revision",
                "this generator revision is not supported for the formation family",
            ));
        }
        let id = self.id.as_bytes();
        if !(1..=64).contains(&id.len())
            || !id
                .iter()
                .all(|byte| identifier_byte(*byte) || *byte == b'-')
            || !id.first().copied().is_some_and(identifier_byte)
            || !id.last().copied().is_some_and(identifier_byte)
        {
            return Err(ModelError::new(
                "id",
                "use 1–64 lowercase letters, digits or hyphens, beginning and ending with a letter or digit",
            ));
        }
        self.validate_profile()?;
        let shape = &self.shape;
        let appearance = &self.appearance;
        let motion = &self.motion;
        let [min_radius, max_radius] = match self.family {
            Family::Star => [MIN_STAR_RADIUS_LIGHT_YEARS, MAX_STAR_RADIUS_LIGHT_YEARS],
            Family::Cloud => [MIN_CLOUD_RADIUS_LIGHT_YEARS, MAX_CLOUD_RADIUS_LIGHT_YEARS],
            _ => [1.0, 10_000_000.0],
        };
        for (field, value, min, max) in [
            (
                "scale_light_years",
                self.scale_light_years,
                min_radius,
                max_radius,
            ),
            ("shape.pitch_degrees", shape.pitch_degrees, 6.0, 45.0),
            ("shape.arm_width", shape.arm_width, 0.015, 0.16),
            ("shape.disk_height", shape.disk_height, 0.008, 0.22),
            ("shape.bulge_radius", shape.bulge_radius, 0.045, 0.45),
            ("shape.warp", shape.warp, 0.0, 0.18),
            ("shape.asymmetry", shape.asymmetry, 0.0, 1.0),
            (
                "appearance.stellar_light",
                appearance.stellar_light,
                0.0,
                16.0,
            ),
            ("appearance.arm_light", appearance.arm_light, 0.0, 16.0),
            ("appearance.gas_light", appearance.gas_light, 0.0, 16.0),
            (
                "appearance.dust_density",
                appearance.dust_density,
                0.0,
                64.0,
            ),
            (
                "motion.rotation_radians_per_second",
                motion.rotation_radians_per_second,
                -2.0,
                2.0,
            ),
            (
                "motion.orbit_period_seconds",
                motion.orbit_period_seconds,
                1.0,
                360_000.0,
            ),
            (
                "motion.orbit_radius_light_years",
                motion.orbit_radius_light_years,
                0.0,
                10_000_000.0,
            ),
            (
                "motion.orbit_axis_ratio",
                motion.orbit_axis_ratio,
                0.10,
                1.0,
            ),
            (
                "motion.orbit_inclination_radians",
                motion.orbit_inclination_radians,
                0.0,
                std::f32::consts::PI,
            ),
            (
                "motion.orbit_ascending_node_radians",
                motion.orbit_ascending_node_radians,
                -std::f32::consts::TAU,
                std::f32::consts::TAU,
            ),
            (
                "motion.phase_radians",
                motion.phase_radians,
                -std::f32::consts::TAU,
                std::f32::consts::TAU,
            ),
            (
                "motion.duration_seconds",
                motion.duration_seconds,
                1.0,
                360_000.0,
            ),
            (
                "motion.fade_in_seconds",
                motion.fade_in_seconds,
                0.0,
                motion.duration_seconds,
            ),
            (
                "motion.fade_out_seconds",
                motion.fade_out_seconds,
                0.0,
                motion.duration_seconds,
            ),
        ] {
            if !(min..=max).contains(&value) {
                return Err(ModelError::new(
                    field,
                    "value is outside its finite supported range",
                ));
            }
        }
        if motion.fade_in_seconds + motion.fade_out_seconds > motion.duration_seconds {
            return Err(ModelError::new(
                "motion",
                "start and end fades must fit within the transition duration",
            ));
        }
        for (field, color) in [
            ("appearance.stellar_color", appearance.stellar_color),
            ("appearance.young_color", appearance.young_color),
            ("appearance.gas_color", appearance.gas_color),
        ] {
            if !color.iter().all(|value| (0.0..=1.0).contains(value)) {
                return Err(ModelError::new(
                    field,
                    "linear color channels must be between 0 and 1",
                ));
            }
        }
        Ok(())
    }

    fn validate_profile(&self) -> Result<(), ModelError> {
        match (self.family, &self.profile) {
            (Family::Spiral | Family::BarredSpiral, None) => {
                let min_arms = if self.family == Family::BarredSpiral {
                    2
                } else {
                    1
                };
                if !(min_arms..=8).contains(&self.shape.arms) {
                    return Err(ModelError::new(
                        "shape.arms",
                        "use 1–8 arms for a spiral or 2–8 for a barred spiral",
                    ));
                }
            }
            (
                Family::Elliptical,
                Some(Profile::Elliptical {
                    axis_ratio,
                    thickness,
                    sersic_index,
                    effective_radius,
                }),
            ) => {
                for (field, value, min, max) in [
                    ("profile.axis_ratio", *axis_ratio, 0.35, 1.0),
                    ("profile.thickness", *thickness, 0.25, *axis_ratio),
                    ("profile.sersic_index", *sersic_index, 0.75, 8.0),
                    ("profile.effective_radius", *effective_radius, 0.07, 0.65),
                ] {
                    if !(min..=max).contains(&value) {
                        return Err(ModelError::new(
                            field,
                            "value is outside its finite supported range",
                        ));
                    }
                }
            }
            (
                Family::GlobularCluster,
                Some(Profile::GlobularCluster {
                    stars,
                    core_radius,
                    outer_radius,
                    giant_fraction,
                    temperature_scale,
                }),
            ) => {
                if !(64..=2048).contains(stars) {
                    return Err(ModelError::new(
                        "profile.stars",
                        "use 64–2,048 resolved stars",
                    ));
                }
                for (field, value, min, max) in [
                    ("profile.core_radius", *core_radius, 0.075, 0.42),
                    ("profile.outer_radius", *outer_radius, 0.48, 0.94),
                    ("profile.giant_fraction", *giant_fraction, 0.0, 0.45),
                    ("profile.temperature_scale", *temperature_scale, 0.70, 1.30),
                ] {
                    if !(min..=max).contains(&value) {
                        return Err(ModelError::new(
                            field,
                            "value is outside its finite supported range",
                        ));
                    }
                }
            }
            (
                Family::Star,
                Some(Profile::Star {
                    temperature_kelvin,
                    limb_darkening,
                    granulation,
                    activity,
                }),
            ) => {
                for (field, value, min, max) in [
                    (
                        "profile.temperature_kelvin",
                        *temperature_kelvin,
                        MIN_STAR_TEMPERATURE_KELVIN,
                        MAX_STAR_TEMPERATURE_KELVIN,
                    ),
                    ("profile.limb_darkening", *limb_darkening, 0.0, 1.0),
                    ("profile.granulation", *granulation, 0.0, 1.0),
                    ("profile.activity", *activity, 0.0, 1.0),
                ] {
                    if !(min..=max).contains(&value) {
                        return Err(ModelError::new(
                            field,
                            "value is outside its finite supported range",
                        ));
                    }
                }
            }
            (
                Family::Cloud,
                Some(Profile::Cloud {
                    axis_ratio,
                    cavity,
                    thickness,
                    structure,
                    ..
                }),
            ) => {
                for (field, value, min, max) in [
                    ("profile.axis_ratio", *axis_ratio, 0.14, 1.0),
                    ("profile.cavity", *cavity, 0.08, 0.90),
                    ("profile.thickness", *thickness, 0.02, 0.35),
                    ("profile.structure", *structure, 0.0, 1.0),
                ] {
                    if !(min..=max).contains(&value) {
                        return Err(ModelError::new(
                            field,
                            "value is outside its finite supported range",
                        ));
                    }
                }
            }
            _ => {
                return Err(ModelError::new(
                    "profile",
                    "the profile must match the formation family",
                ));
            }
        }
        Ok(())
    }
}

fn identifier_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}

fn legacy_generator_revision() -> u32 {
    1
}

/// Emission and extinction coefficients per normalized unit of ray distance.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub stars: [f32; 3],
    pub gas: [f32; 3],
    pub dust: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StarPoint {
    pub position: [f32; 3],
    pub temperature_kelvin: f32,
    /// An emissive sampling footprint, in formation radii.
    pub kernel_sigma: f32,
    pub radiance: [f32; 3],
}

impl StarPoint {
    /// Integrated luminosity of the stellar kernel in formation-space units.
    pub fn flux(self) -> [f32; 3] {
        let integral =
            std::f32::consts::TAU * std::f32::consts::TAU.sqrt() * self.kernel_sigma.powi(3);
        self.radiance.map(|value| value * integral)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModelError {
    pub field: &'static str,
    pub reason: &'static str,
}

impl ModelError {
    fn new(field: &'static str, reason: &'static str) -> Self {
        Self { field, reason }
    }
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.reason)
    }
}

impl std::error::Error for ModelError {}

/// Compiled coefficients and independently seeded features for one formation.
#[derive(Clone, Debug)]
pub struct Formation {
    recipe: Recipe,
    model: Model,
}

#[derive(Clone, Debug)]
enum Model {
    Spiral(spiral::Spiral),
    Elliptical(populations::Elliptical),
    Cluster(populations::Cluster),
    Star(Photosphere),
    Cloud(cloud::Cloud),
}

pub fn compile(recipe: &Recipe) -> Result<Formation, ModelError> {
    recipe.validate()?;
    let model = match recipe.profile {
        None => Model::Spiral(spiral::Spiral::new(recipe)),
        Some(Profile::Elliptical {
            axis_ratio,
            thickness,
            sersic_index,
            effective_radius,
        }) => Model::Elliptical(populations::Elliptical::new(
            recipe,
            axis_ratio,
            thickness,
            sersic_index,
            effective_radius,
        )),
        Some(Profile::GlobularCluster {
            stars,
            core_radius,
            outer_radius,
            giant_fraction,
            temperature_scale,
        }) => Model::Cluster(populations::Cluster::new(
            recipe,
            stars,
            core_radius,
            outer_radius,
            giant_fraction,
            temperature_scale,
        )),
        Some(Profile::Star {
            temperature_kelvin,
            limb_darkening,
            granulation,
            activity,
        }) => Model::Star(Photosphere::new(
            recipe,
            temperature_kelvin,
            limb_darkening,
            granulation,
            activity,
        )),
        Some(Profile::Cloud {
            shape,
            axis_ratio,
            cavity,
            thickness,
            structure,
        }) => Model::Cloud(cloud::Cloud::new(
            recipe, shape, axis_ratio, cavity, thickness, structure,
        )),
    };
    Ok(Formation {
        recipe: recipe.clone(),
        model,
    })
}

impl Formation {
    pub fn recipe(&self) -> &Recipe {
        &self.recipe
    }

    pub fn arm_count(&self) -> usize {
        match &self.model {
            Model::Spiral(spiral) => spiral.arm_count(),
            _ => 0,
        }
    }

    /// An actual arm centerline, including disk warp. Progress is in `[0, 1]`.
    pub fn arm_point(&self, arm: usize, progress: f32) -> Option<[f32; 3]> {
        if !(0.0..=1.0).contains(&progress) {
            return None;
        }
        match &self.model {
            Model::Spiral(spiral) => spiral.arm_point(&self.recipe.shape, arm, progress),
            _ => None,
        }
    }

    pub fn star_count(&self) -> usize {
        self.stars().len()
    }

    pub fn star(&self, index: usize) -> Option<StarPoint> {
        self.stars().get(index).copied()
    }

    pub fn stars(&self) -> &[StarPoint] {
        match &self.model {
            Model::Spiral(spiral) => spiral.stars(),
            Model::Elliptical(galaxy) => galaxy.stars(),
            Model::Cluster(cluster) => cluster.stars(),
            _ => &[],
        }
    }

    /// Opaque stellar boundary for the renderer to intersect before volume integration.
    pub fn photosphere(&self) -> Option<&Photosphere> {
        match &self.model {
            Model::Star(photosphere) => Some(photosphere),
            _ => None,
        }
    }

    /// Sample the continuous medium while resolving point stars separately.
    pub fn diffuse_sample(&self, local: [f32; 3]) -> Sample {
        if let Model::Cluster(cluster) = &self.model {
            if in_bounds(local) {
                return cluster.diffuse_sample(local);
            }
            return Sample::default();
        }
        self.sample(local)
    }

    /// Emission and dust of the volumetric model. Stellar surfaces use `photosphere`.
    pub fn sample(&self, local: [f32; 3]) -> Sample {
        if in_bounds(local) {
            return match &self.model {
                Model::Spiral(spiral) => spiral.sample(&self.recipe, local),
                Model::Elliptical(galaxy) => galaxy.sample(local),
                Model::Cluster(cluster) => cluster.sample(local),
                Model::Star(_) => Sample::default(),
                Model::Cloud(cloud) => cloud.sample(local),
            };
        }
        Sample::default()
    }
}

fn in_bounds(point: [f32; 3]) -> bool {
    point
        .iter()
        .all(|coordinate| (-1.0..=1.0).contains(coordinate))
}

mod seed_string {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub(super) fn serialize<S: Serializer>(seed: &u64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&format_args!("{seed:016x}"))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
        let seed = String::deserialize(deserializer)?;
        if seed.len() != 16
            || !seed
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(D::Error::custom(
                "expected a sixteen-character lowercase hex seed",
            ));
        }
        u64::from_str_radix(&seed, 16).map_err(D::Error::custom)
    }
}

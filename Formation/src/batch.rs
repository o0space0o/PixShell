//! Generate a complete group of variants from one editable formation recipe.

use std::fmt;

use crate::format::MAX_FORMATIONS;
use crate::{
    Family, MAX_STAR_RADIUS_LIGHT_YEARS, MIN_STAR_RADIUS_LIGHT_YEARS, ModelError, Profile, Recipe,
    SOLAR_RADIUS_LIGHT_YEARS, Winding,
};

/// Zero spread preserves authored numeric parameters. Each variant still has
/// an independent formation seed for the fine structure inside the model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Batch {
    pub seed: u64,
    pub count: usize,
    pub shape: f32,
    pub light: f32,
    pub motion: f32,
}

impl Default for Batch {
    fn default() -> Self {
        Self {
            seed: 1,
            count: 16,
            shape: 0.62,
            light: 0.5,
            motion: 0.0,
        }
    }
}

#[derive(Debug)]
pub enum BatchError {
    Count,
    Spread(&'static str),
    InvalidRecipe(ModelError),
    DarkTemplate,
    Allocation,
}

impl fmt::Display for BatchError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Count => write!(out, "Generate between 1 and {MAX_FORMATIONS} formations."),
            Self::Spread(group) => write!(out, "The {group} spread must be between 0 and 1."),
            Self::InvalidRecipe(error) => error.fmt(out),
            Self::DarkTemplate => {
                out.write_str("The formation needs at least one visible emission channel.")
            }
            Self::Allocation => out.write_str("There is not enough memory for this batch."),
        }
    }
}

impl std::error::Error for BatchError {}

impl Batch {
    pub(crate) fn validate(self, template: &Recipe) -> Result<(), BatchError> {
        if !(1..=MAX_FORMATIONS).contains(&self.count) {
            return Err(BatchError::Count);
        }
        for (group, spread) in [
            ("shape", self.shape),
            ("light", self.light),
            ("motion", self.motion),
        ] {
            if !(0.0..=1.0).contains(&spread) {
                return Err(BatchError::Spread(group));
            }
        }
        template.validate().map_err(BatchError::InvalidRecipe)?;
        let appearance = &template.appearance;
        let emission = [
            (appearance.stellar_light, appearance.stellar_color),
            (appearance.arm_light, appearance.young_color),
            (appearance.gas_light, appearance.gas_color),
        ];
        let channels = if template.profile.is_some() {
            &emission[..1]
        } else {
            &emission[..]
        };
        if !channels
            .iter()
            .any(|(light, color)| *light > 0.0 && color.iter().any(|&value| value > 0.0))
        {
            return Err(BatchError::DarkTemplate);
        }
        Ok(())
    }

    pub fn generate(self, template: &Recipe) -> Result<Vec<Recipe>, BatchError> {
        self.validate(template)?;
        let identity = template
            .id
            .bytes()
            .fold(template.seed, |key, byte| mix(key ^ u64::from(byte)));
        let batch_seed = mix(self.seed ^ identity);
        let mut recipes = Vec::new();
        recipes
            .try_reserve_exact(self.count)
            .map_err(|_| BatchError::Allocation)?;
        for ordinal in 0..self.count {
            let seed = mix(batch_seed.wrapping_add(ordinal as u64));
            let mut recipe = template.clone();
            let stem = template.id[..template.id.len().min(47)].trim_end_matches('-');
            recipe.id = format!("{stem}-{seed:016x}");
            recipe.seed = seed;
            self.vary(&mut recipe, seed);
            recipe.validate().map_err(BatchError::InvalidRecipe)?;
            recipes.push(recipe);
        }
        Ok(recipes)
    }

    fn vary(self, recipe: &mut Recipe, seed: u64) {
        let unit = |salt| (mix(seed ^ salt) >> 40) as f32 * (1.0 / 16_777_216.0);
        let target = |bounds: [f32; 2], salt| lerp(bounds[0], bounds[1], unit(salt));
        let shape = |value, bounds, salt| lerp(value, target(bounds, salt), self.shape);
        let light = |value, bounds, salt| lerp(value, target(bounds, salt), self.light);
        let motion = |value, bounds, salt| lerp(value, target(bounds, salt), self.motion);

        if self.shape > 0.0 {
            if recipe.family != Family::Star {
                recipe.scale_light_years *= (self.shape * (unit(0x3011) - 0.5) * 1.65).exp();
                recipe.scale_light_years = recipe.scale_light_years.clamp(1.0, 10_000_000.0);
            }
            match &mut recipe.profile {
                Some(Profile::Elliptical {
                    axis_ratio,
                    thickness,
                    sersic_index,
                    effective_radius,
                }) => {
                    *axis_ratio = shape(*axis_ratio, [0.47, 0.97], 0x3020);
                    *thickness = shape(*thickness, [0.30, 0.83], 0x3021).min(*axis_ratio);
                    *sersic_index = shape(*sersic_index, [1.9, 6.6], 0x3022);
                    *effective_radius = shape(*effective_radius, [0.14, 0.52], 0x3023);
                }
                Some(Profile::GlobularCluster {
                    stars,
                    core_radius,
                    outer_radius,
                    giant_fraction,
                    temperature_scale,
                }) => {
                    *stars = shape(f32::from(*stars), [192.0, 1920.0], 0x3025).round() as u16;
                    *core_radius = shape(*core_radius, [0.11, 0.33], 0x3026);
                    *outer_radius = shape(*outer_radius, [0.62, 0.91], 0x3027);
                    *giant_fraction = shape(*giant_fraction, [0.02, 0.26], 0x3028);
                    *temperature_scale = shape(*temperature_scale, [0.84, 1.18], 0x3029);
                }
                Some(Profile::Star {
                    temperature_kelvin,
                    limb_darkening,
                    granulation,
                    activity,
                }) => {
                    // A cool-heavy main-sequence mixture for authoring studies,
                    // with enough solar analogs and hot stars for comparison.
                    let roll = unit(0x3030);
                    let temperature_range = if roll < 0.52 {
                        [2_450.0, 3_900.0]
                    } else if roll < 0.87 {
                        [4_100.0, 7_300.0]
                    } else {
                        [8_700.0, 26_000.0]
                    };
                    let temperature = target(temperature_range, 0x3031);
                    *temperature_kelvin =
                        lerp(temperature_kelvin.ln(), temperature.ln(), self.shape).exp();
                    let solar_radii = if temperature < 4_000.0 {
                        0.55 * (temperature / 4_000.0).powf(2.4)
                    } else {
                        (temperature / 5_772.0).powf(1.42)
                    };
                    let radius =
                        solar_radii * SOLAR_RADIUS_LIGHT_YEARS * target([0.72, 1.27], 0x3032);
                    recipe.scale_light_years =
                        lerp(recipe.scale_light_years.ln(), radius.ln(), self.shape)
                            .exp()
                            .clamp(MIN_STAR_RADIUS_LIGHT_YEARS, MAX_STAR_RADIUS_LIGHT_YEARS);
                    *limb_darkening = shape(*limb_darkening, [0.42, 0.76], 0x3033);
                    *granulation = shape(*granulation, [0.45, 0.91], 0x3034);
                    let activity_range = if temperature < 4_000.0 {
                        [0.15, 0.77]
                    } else if temperature > 8_000.0 {
                        [0.00, 0.21]
                    } else {
                        [0.04, 0.63]
                    };
                    *activity = shape(*activity, activity_range, 0x3035);
                }
                None => {
                    let disk = &mut recipe.shape;
                    let min_arms = if recipe.family == Family::BarredSpiral {
                        2.0
                    } else {
                        1.0
                    };
                    let common_arms = min_arms + 5.0 * unit(0x3012).powf(1.9);
                    disk.arms = lerp(f32::from(disk.arms), common_arms, self.shape).round() as u8;
                    if unit(0x3013) < self.shape * 0.38 {
                        disk.winding = match disk.winding {
                            Winding::Logarithmic => Winding::VariablePitch,
                            Winding::VariablePitch => Winding::Logarithmic,
                        };
                    }
                    disk.pitch_degrees = shape(disk.pitch_degrees, [12.0, 38.0], 0x3014);
                    disk.arm_width = shape(disk.arm_width, [0.029, 0.107], 0x3015);
                    disk.disk_height = shape(disk.disk_height, [0.022, 0.082], 0x3016);
                    disk.bulge_radius = shape(disk.bulge_radius, [0.073, 0.265], 0x3017);
                    disk.warp = shape(disk.warp, [0.012, 0.125], 0x3018);
                    disk.asymmetry = shape(disk.asymmetry, [0.20, 0.91], 0x3019);
                }
            }
        }

        if self.light > 0.0 {
            let look = &mut recipe.appearance;
            if recipe.family != Family::Star {
                look.stellar_color[1] = light(look.stellar_color[1], [0.62, 0.89], 0x3050);
                look.stellar_color[2] = light(look.stellar_color[2], [0.48, 0.80], 0x3051);
                look.young_color[0] = light(look.young_color[0], [0.36, 0.79], 0x3052);
                look.young_color[1] = light(look.young_color[1], [0.56, 0.85], 0x3053);
                look.gas_color[1] = light(look.gas_color[1], [0.16, 0.50], 0x3054);
                look.gas_color[2] = light(look.gas_color[2], [0.29, 0.66], 0x3055);
            }
            // A disabled material stays disabled across variants.
            look.stellar_light *= light(1.0, [0.63, 1.44], 0x3056);
            look.arm_light *= light(1.0, [0.54, 1.54], 0x3057);
            look.gas_light *= light(1.0, [0.32, 1.59], 0x3058);
            look.dust_density *= light(1.0, [0.56, 1.52], 0x3059);
            look.stellar_light = look.stellar_light.min(16.0);
            look.arm_light = look.arm_light.min(16.0);
            look.gas_light = look.gas_light.min(16.0);
            look.dust_density = look.dust_density.min(64.0);
        }

        if self.motion > 0.0 {
            let track = &mut recipe.motion;
            track.rotation_radians_per_second *= motion(1.0, [0.58, 1.71], 0x3090);
            track.rotation_radians_per_second = track.rotation_radians_per_second.clamp(-2.0, 2.0);
            track.orbit_period_seconds *= motion(1.0, [0.59, 1.78], 0x3091);
            track.orbit_period_seconds = track.orbit_period_seconds.clamp(1.0, 360_000.0);
            track.orbit_radius_light_years *= motion(1.0, [0.58, 1.44], 0x3092);
            track.orbit_radius_light_years = track.orbit_radius_light_years.min(10_000_000.0);
            track.phase_radians = motion(track.phase_radians, [0.0, std::f32::consts::TAU], 0x3093);
        }
    }
}

fn lerp(first: f32, second: f32, fraction: f32) -> f32 {
    first + (second - first) * fraction
}

fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stellar_batch_spans_spectral_lanes_with_repeatable_small_physical_radii() {
        let template = Recipe::star("stellar-sequence", 477);
        let settings = Batch {
            seed: 782,
            count: 160,
            shape: 1.0,
            ..Batch::default()
        };
        let variants = settings.generate(&template).unwrap();
        assert_eq!(variants, settings.generate(&template).unwrap());
        let mut cool = 0;
        let mut solar = 0;
        let mut hot = 0;
        for recipe in variants {
            let Some(Profile::Star {
                temperature_kelvin, ..
            }) = recipe.profile
            else {
                panic!("batch changed the family");
            };
            if temperature_kelvin < 3_900.0 {
                cool += 1;
                assert!(recipe.scale_light_years < SOLAR_RADIUS_LIGHT_YEARS);
            } else if temperature_kelvin > 8_700.0 {
                hot += 1;
                assert!(recipe.scale_light_years > SOLAR_RADIUS_LIGHT_YEARS);
            } else {
                solar += 1;
            }
            assert_eq!(recipe.appearance.stellar_color, [1.0; 3]);
            recipe.validate().unwrap();
        }
        assert!(cool > 40 && solar > 30 && hot > 9);
    }

    #[test]
    fn extension_preserves_existing_variants_and_has_unique_ids() {
        let recipe = Recipe::spiral("whirlpool", 71);
        let options = Batch {
            seed: 77,
            count: 24,
            ..Batch::default()
        };
        let short = options.generate(&recipe).unwrap();
        let long = Batch {
            count: 1000,
            ..options
        }
        .generate(&recipe)
        .unwrap();
        assert_eq!(short, long[..short.len()]);
        let ids = long
            .iter()
            .map(|recipe| &recipe.id)
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(ids.len(), long.len());
        assert!(
            short
                .iter()
                .any(|item| item.shape.pitch_degrees != recipe.shape.pitch_degrees)
        );
        assert!(
            short
                .iter()
                .any(|item| item.appearance.young_color != recipe.appearance.young_color)
        );
        assert!(short.iter().all(|item| item.motion == recipe.motion));
    }

    #[test]
    fn zero_spread_preserves_controls_and_multiple_barred_arms() {
        let mut recipe = Recipe::barred_spiral("barred", 99);
        recipe.shape.arms = 5;
        let output = Batch {
            seed: 5,
            count: 3,
            shape: 0.0,
            light: 0.0,
            motion: 0.0,
        }
        .generate(&recipe)
        .unwrap();
        for item in output {
            assert_ne!(item.seed, recipe.seed);
            assert_eq!(item.shape, recipe.shape);
            assert_eq!(item.appearance, recipe.appearance);
            assert_eq!(item.scale_light_years, recipe.scale_light_years);
            assert_eq!(item.motion, recipe.motion);
        }
    }

    #[test]
    fn invalid_batches_leave_the_template_available() {
        let recipe = Recipe::spiral("spiral", 8);
        assert!(matches!(
            Batch {
                shape: f32::NAN,
                ..Batch::default()
            }
            .generate(&recipe),
            Err(BatchError::Spread("shape"))
        ));
        assert!(matches!(
            Batch {
                count: 0,
                ..Batch::default()
            }
            .generate(&recipe),
            Err(BatchError::Count)
        ));
        assert_eq!(recipe.seed, 8);
    }
}

//! Generate a complete group of variants from one editable formation recipe.

use std::fmt;

use crate::format::MAX_FORMATIONS;
use crate::{
    Appearance, Family, MAX_CLOUD_RADIUS_LIGHT_YEARS, MAX_STAR_RADIUS_LIGHT_YEARS,
    MIN_CLOUD_RADIUS_LIGHT_YEARS, MIN_STAR_RADIUS_LIGHT_YEARS, ModelError, Profile, Recipe,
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
        let channels = match template.family {
            Family::Elliptical | Family::GlobularCluster | Family::Star => &emission[..1],
            Family::Spiral | Family::BarredSpiral => &emission[..],
            Family::Cloud => &emission[1..],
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
                let [min, max] = if recipe.family == Family::Cloud {
                    [MIN_CLOUD_RADIUS_LIGHT_YEARS, MAX_CLOUD_RADIUS_LIGHT_YEARS]
                } else {
                    [1.0, 10_000_000.0]
                };
                recipe.scale_light_years = recipe.scale_light_years.clamp(min, max);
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
                Some(Profile::Cloud {
                    axis_ratio,
                    cavity,
                    thickness,
                    structure,
                    ..
                }) => {
                    *axis_ratio = shape(*axis_ratio, [0.26, 0.98], 0x30a0);
                    *cavity = shape(*cavity, [0.33, 0.73], 0x30a1);
                    *thickness = shape(*thickness, [0.057, 0.22], 0x30a2);
                    *structure = shape(*structure, [0.22, 0.91], 0x30a3);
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
            let lane = (unit(0x3060) * 100.0) as u32;
            let tone = target([0.0, 0.16], 0x3061);
            let color_spread = self.light * (0.65 + 0.35 * self.light);
            vary_palette(look, recipe.family, lane, tone, color_spread);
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

fn vary_palette(look: &mut Appearance, family: Family, lane: u32, tone: f32, spread: f32) {
    let soften = |color, neutral| mix_color(color, neutral, tone);
    let core_neutral = [0.94, 0.89, 0.80];
    match family {
        Family::Spiral | Family::BarredSpiral => {
            // Select a whole palette so each variant pairs complementary
            // populations and emission colors. Hydrogen dominates the sample.
            let [core, young, gas] = match lane {
                0..=23 => [[0.98, 0.76, 0.49], [0.37, 0.59, 0.99], [0.98, 0.24, 0.43]],
                24..=40 => [[0.97, 0.89, 0.73], [0.91, 0.95, 0.98], [0.94, 0.36, 0.29]],
                41..=56 => [[1.0, 0.61, 0.33], [0.73, 0.83, 0.98], [0.92, 0.28, 0.26]],
                57..=70 => [[0.96, 0.83, 0.62], [0.51, 0.62, 0.96], [0.95, 0.40, 0.62]],
                71..=82 => [[0.94, 0.87, 0.78], [0.62, 0.78, 0.98], [0.92, 0.51, 0.39]],
                // Narrow-band studies can show oxygen-rich regions in cyan
                // or teal. Violet is a composite emphasis on selected knots.
                83..=91 => [[0.97, 0.83, 0.64], [0.53, 0.67, 0.97], [0.31, 0.81, 0.69]],
                92..=96 => [[0.99, 0.70, 0.45], [0.83, 0.90, 0.98], [0.38, 0.72, 0.89]],
                _ => [[0.96, 0.87, 0.71], [0.41, 0.63, 0.97], [0.72, 0.41, 0.86]],
            };
            tint_emission(
                &mut look.stellar_color,
                look.stellar_light,
                soften(core, core_neutral),
                spread,
            );
            tint_emission(
                &mut look.young_color,
                look.arm_light,
                soften(young, [0.87, 0.91, 0.97]),
                spread,
            );
            tint_emission(
                &mut look.gas_color,
                look.gas_light,
                soften(gas, [0.85, 0.83, 0.86]),
                spread,
            );
        }
        Family::Elliptical | Family::GlobularCluster => {
            // The cluster model already assigns thermal colors to individual
            // stars. Its population tint stays close to a neutral white.
            let core = match (family, lane / 25) {
                (Family::Elliptical, 0) => [0.95, 0.89, 0.78],
                (Family::Elliptical, 1) => [0.99, 0.78, 0.54],
                (Family::Elliptical, 2) => [0.96, 0.91, 0.83],
                (Family::Elliptical, _) => [1.0, 0.68, 0.43],
                (_, 0) => [0.96, 0.94, 0.90],
                (_, 1) => [0.99, 0.91, 0.81],
                (_, 2) => [0.95, 0.96, 0.99],
                _ => [1.0, 0.86, 0.73],
            };
            tint_emission(
                &mut look.stellar_color,
                look.stellar_light,
                soften(core, core_neutral),
                spread,
            );
        }
        // Cloud color belongs to the source type. Light spread can still vary emission strength.
        // A photosphere's spectrum follows its temperature.
        Family::Cloud | Family::Star => {}
    }
}

fn tint_emission(color: &mut [f32; 3], intensity: f32, target: [f32; 3], spread: f32) {
    if intensity > 0.0 && *color != [0.0; 3] {
        *color = mix_color(*color, target, spread);
    }
}

fn mix_color(first: [f32; 3], second: [f32; 3], fraction: f32) -> [f32; 3] {
    std::array::from_fn(|channel| lerp(first[channel], second[channel], fraction))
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
    fn full_light_spread_repeats_distinct_optical_palettes() {
        let wide = Batch {
            seed: 319,
            count: 256,
            shape: 0.0,
            light: 1.0,
            motion: 0.0,
        };
        let subtle = Batch { light: 0.2, ..wide };
        for recipe in [
            Recipe::spiral("color-spiral", 71),
            Recipe::barred_spiral("color-bar", 127),
        ] {
            let variants = wide.generate(&recipe).unwrap();
            assert_eq!(variants, wide.generate(&recipe).unwrap());
            let color_roles =
                |look: &Appearance| [look.stellar_color, look.young_color, look.gas_color];
            let authored = color_roles(&recipe.appearance);
            for (full, weak) in variants.iter().zip(subtle.generate(&recipe).unwrap()) {
                assert_eq!(full.seed, weak.seed);
                for ((original, end), near) in authored
                    .into_iter()
                    .flatten()
                    .zip(color_roles(&full.appearance).into_iter().flatten())
                    .zip(color_roles(&weak.appearance).into_iter().flatten())
                {
                    assert!((near - original).abs() <= 0.22 * (end - original).abs() + 1e-6);
                }
            }
            let looks: Vec<_> = variants.iter().map(|recipe| &recipe.appearance).collect();
            assert!(looks.iter().any(|look| look.stellar_color[1] < 0.70));
            assert!(looks.iter().any(|look| look.stellar_color[1] > 0.84));
            assert!(looks.iter().any(|look| look.young_color[0] < 0.46));
            assert!(looks.iter().any(|look| look.young_color[0] > 0.86));
            assert!(looks.iter().any(|look| {
                let [red, green, blue] = look.gas_color;
                red > green + 0.4 && blue > green + 0.1
            }));
            assert!(looks.iter().any(|look| {
                let [red, green, blue] = look.gas_color;
                green > red + 0.25 && green > blue + 0.06
            }));
            assert!(looks.iter().any(|look| {
                let [red, green, blue] = look.gas_color;
                blue > green + 0.1 && green > red + 0.2
            }));
            assert!(looks.iter().any(|look| {
                let [red, green, blue] = look.gas_color;
                red > green + 0.18 && blue > red + 0.10
            }));
        }
    }

    #[test]
    fn palette_variation_preserves_dark_materials_and_thermal_roles() {
        let batch = Batch {
            seed: 182,
            count: 24,
            shape: 0.0,
            light: 1.0,
            motion: 0.0,
        };
        let mut spiral = Recipe::spiral("quiet-disk", 9);
        spiral.appearance.arm_light = 0.0;
        spiral.appearance.gas_color = [0.0; 3];
        spiral.appearance.dust_density = 0.0;
        for item in batch.generate(&spiral).unwrap() {
            assert_eq!(item.appearance.young_color, spiral.appearance.young_color);
            assert_eq!(item.appearance.arm_light, 0.0);
            assert_eq!(item.appearance.gas_color, [0.0; 3]);
            assert_eq!(item.appearance.dust_density, 0.0);
        }
        for recipe in [
            Recipe::elliptical("old-stars", 3),
            Recipe::globular_cluster("cluster-stars", 4),
            Recipe::star("stellar-tint", 5),
        ] {
            let variants = batch.generate(&recipe).unwrap();
            for item in &variants {
                assert_eq!(item.profile, recipe.profile);
                assert_eq!(item.appearance.young_color, recipe.appearance.young_color);
                assert_eq!(item.appearance.gas_color, recipe.appearance.gas_color);
                assert_eq!(item.appearance.gas_light, 0.0);
                assert_eq!(item.appearance.arm_light, 0.0);
            }
            if recipe.family == Family::Star {
                assert!(
                    variants.iter().all(
                        |item| item.appearance.stellar_color == recipe.appearance.stellar_color
                    )
                );
            } else {
                assert!(
                    variants.iter().any(
                        |item| item.appearance.stellar_color != recipe.appearance.stellar_color
                    )
                );
            }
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

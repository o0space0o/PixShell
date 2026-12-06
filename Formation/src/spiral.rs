use std::f32::consts::{PI, TAU};

use crate::random::{mix_seed, signed_unit, unit};
use crate::{Family, Recipe, Sample, Shape, StarPoint, Winding};

const ARM_SEED: u64 = 0x8601_3d18_7d2a_c745;
const DISK_SEED: u64 = 0xca91_4610_3ba4_0ed7;
const RIDGE_SEED: u64 = 0x5638_63bf_6a65_5e79;
const KNOT_SEED: u64 = 0x329e_c198_f310_2a6b;
const ASSOCIATION_SEED: u64 = 0xb9a4_d80e_1237_526f;
const DUST_SEED: u64 = 0x8dd3_e596_4d27_a035;
const RIDGE_CONTROLS: usize = 26;

#[derive(Clone, Debug)]
pub(super) struct Spiral {
    arms: Vec<Arm>,
    phase: f32,
    winding_direction: f32,
    radial_warp: f32,
    bar: bool,
    structured_arms: bool,
    fragmentation: f32,
    legacy_seed: Option<u64>,
    stars: Vec<StarPoint>,
}

#[derive(Clone, Debug)]
struct Arm {
    bar_root: bool,
    phase: f32,
    start: f32,
    end: f32,
    winding: f32,
    twist: f32,
    width: f32,
    luminosity: f32,
    detail: ArmDetail,
}

#[derive(Clone, Debug)]
enum ArmDetail {
    Legacy {
        clump_offset: f32,
    },
    Braided {
        ridges: Box<[[f32; 4]; RIDGE_CONTROLS]>,
        knots: Vec<Knot>,
        grain_seed: u64,
    },
}

impl ArmDetail {
    fn braided(seed: u64, length: f32) -> Self {
        let regions = (length * 17.0).round().clamp(14.0, 42.0) as usize;
        let knots = (0..regions)
            .map(|index| {
                let knot_seed = mix_seed(seed ^ KNOT_SEED ^ index as u64);
                let choose = |channel| unit(knot_seed, KNOT_SEED, channel);
                let strength = choose(0).powi(2);
                Knot {
                    along: index as f32 + 0.14 + 0.72 * choose(1),
                    across: 0.04 + 0.90 * choose(2),
                    length: 0.14 + 0.16 * choose(3),
                    width: 0.15 + 0.18 * choose(4),
                    height: (choose(5) - 0.5) * 0.58,
                    young_light: 0.59 + 3.38 * strength,
                    gas_light: (0.17 + 2.03 * strength) * (0.47 + 0.77 * choose(6)),
                }
            })
            .collect();
        let ridges = Box::new(std::array::from_fn(|index| {
            let ridge_seed = mix_seed(seed ^ RIDGE_SEED ^ index as u64);
            std::array::from_fn(|channel| unit(ridge_seed, RIDGE_SEED, channel as u64))
        }));
        Self::Braided {
            ridges,
            knots,
            grain_seed: mix_seed(seed ^ 0x9835_809c_754b_01d7),
        }
    }
}

/// A stellar association and its nearby ionized gas in coordinates along and
/// across the arm. The along-arm location is measured in stratified bins.
#[derive(Clone, Debug)]
struct Knot {
    along: f32,
    across: f32,
    length: f32,
    width: f32,
    height: f32,
    young_light: f32,
    gas_light: f32,
}

#[derive(Clone, Copy)]
struct DiskLocation {
    plane: [f32; 2],
    radius: f32,
    theta: f32,
    vertical_extent: f32,
    extent: f32,
}

impl Spiral {
    pub(super) fn new(recipe: &Recipe) -> Self {
        let shape = &recipe.shape;
        let bar = recipe.family == Family::BarredSpiral;
        let seed = recipe.seed;
        let legacy_seed = (recipe.generator_revision == 1).then(|| mix_seed(seed ^ RIDGE_SEED));
        let structured_arms = recipe.generator_revision >= 3;
        let fragmentation = if structured_arms {
            let many_arms = ease(3.0, 7.0, f32::from(shape.arms));
            ease(0.35, 0.99, shape.asymmetry) * (0.50 + 0.50 * many_arms)
        } else {
            0.0
        };
        let dominant_arm = (mix_seed(seed ^ ARM_SEED) % u64::from(shape.arms)) as u8;
        let phase = unit(seed, DISK_SEED, 0) * TAU;
        let winding_direction = if unit(seed, DISK_SEED, 1) < 0.5 {
            -1.0
        } else {
            1.0
        };
        let radial_warp = signed_unit(seed, DISK_SEED, 2) * 0.08 * shape.asymmetry;
        let spacing = TAU / f32::from(shape.arms);
        let arms = (0..shape.arms)
            .map(|index| {
                let arm_seed = mix_seed(seed ^ ARM_SEED ^ u64::from(index));
                let bar_root = bar && index < 2;
                let angle = if bar_root {
                    if index == 0 { 0.0 } else { PI }
                } else {
                    let slot = if bar && index == shape.arms / 2 {
                        1
                    } else {
                        index
                    };
                    (f32::from(slot) + 0.16 * shape.asymmetry * signed_unit(arm_seed, ARM_SEED, 0))
                        * spacing
                };
                let start = if bar_root {
                    0.266
                } else {
                    0.166 + 0.065 * shape.asymmetry * unit(arm_seed, ARM_SEED, 1)
                };
                let pitch = shape.pitch_degrees
                    * (1.0 + 0.33 * shape.asymmetry * signed_unit(arm_seed, ARM_SEED, 2));
                let winding = 1.0 / pitch.to_radians().tan();
                let end = 0.90 + 0.095 * shape.asymmetry * signed_unit(arm_seed, ARM_SEED, 3);
                let detail = if legacy_seed.is_some() {
                    ArmDetail::Legacy {
                        clump_offset: unit(arm_seed, ARM_SEED, 7) * 90.0,
                    }
                } else {
                    let length = (end - start) * (1.0 + winding * winding).sqrt();
                    ArmDetail::braided(arm_seed, length)
                };
                let luminosity = 1.0 + 0.53 * shape.asymmetry * signed_unit(arm_seed, ARM_SEED, 6);
                let contrast = if structured_arms {
                    if index == dominant_arm {
                        1.0 + 0.33 * shape.asymmetry
                    } else {
                        1.0 - 0.28 * shape.asymmetry
                    }
                } else {
                    1.0
                };
                Arm {
                    bar_root,
                    phase: phase + angle,
                    start,
                    end,
                    winding,
                    twist: match shape.winding {
                        Winding::Logarithmic => 0.0,
                        Winding::VariablePitch => {
                            0.11 + 0.24 * shape.asymmetry * signed_unit(arm_seed, ARM_SEED, 4)
                        }
                    },
                    width: shape.arm_width
                        * (1.0 + 0.43 * shape.asymmetry * signed_unit(arm_seed, ARM_SEED, 5)),
                    luminosity: luminosity * contrast,
                    detail,
                }
            })
            .collect();
        let mut spiral = Self {
            arms,
            phase,
            winding_direction,
            radial_warp,
            bar,
            structured_arms,
            fragmentation,
            legacy_seed,
            stars: Vec::new(),
        };
        spiral.stars = spiral.resolve_associations(recipe);
        spiral
    }

    pub(super) fn arm_count(&self) -> usize {
        self.arms.len()
    }

    pub(super) fn stars(&self) -> &[StarPoint] {
        &self.stars
    }

    /// Resolve the brightest young stars independently from the gas and dust
    /// volume, so their optical cores survive different voxel and output sizes.
    fn resolve_associations(&self, recipe: &Recipe) -> Vec<StarPoint> {
        let mut stars = Vec::new();
        if recipe.appearance.arm_light == 0.0 {
            return stars;
        }
        let max_angular_width = (0.28 * TAU / self.arms.len() as f32).min(PI / 6.0);
        for arm in &self.arms {
            let ArmDetail::Braided {
                ridges,
                knots,
                grain_seed,
            } = &arm.detail
            else {
                continue;
            };
            for (index, knot) in knots.iter().enumerate() {
                let association = mix_seed(*grain_seed ^ ASSOCIATION_SEED ^ index as u64);
                let richness = unit(association, ASSOCIATION_SEED, 0);
                let members = if self.structured_arms {
                    12 + (30.0 * richness.powi(2)) as u64
                } else {
                    7 + (7.0 * richness) as u64
                };
                for member in 0..members {
                    let seed = mix_seed(association ^ member.wrapping_mul(ASSOCIATION_SEED));
                    let pick = |salt| unit(seed, ASSOCIATION_SEED, salt);
                    let scatter = |first, second| pick(first) + pick(second) - 1.0;
                    let progress =
                        (knot.along + 1.72 * knot.length * scatter(1, 2)) / knots.len() as f32;
                    let radial = ease(0.0, 0.15, progress)
                        * (1.0 - ease(0.67, 1.0, progress))
                        * self.arm_continuity(ridges, progress);
                    if radial <= 0.0 {
                        continue;
                    }
                    let radius = arm.start + progress * (arm.end - arm.start);
                    let angular_scale = radius / (1.0 + arm.winding.powi(2)).sqrt();
                    let width = (arm.width
                        * (0.73 + 0.23 * (PI * progress.clamp(0.0, 1.0)).sin())
                        * (1.0 - 0.53 * ease(0.50, 1.0, progress)))
                    .min(angular_scale * max_angular_width);
                    let drift = self.ridge_drift(ridges, progress);
                    let across = knot.across + 1.41 * knot.width * scatter(3, 4) + drift;
                    let theta = self.arm_angle(arm, radius)
                        + self.winding_direction * across * width / angular_scale;
                    let (y, x) = theta.sin_cos();
                    let thickness = recipe.shape.disk_height * (0.62 + 0.32 * radius);
                    let height = self.midplane(&recipe.shape, radius, theta)
                        + thickness * (knot.height + 0.65 * scatter(5, 6));
                    let temperature_kelvin = 8_100.0 + 29_000.0 * pick(7).powi(2);
                    let kernel_sigma: f32 = 0.005;
                    let stellar_flux = if self.structured_arms {
                        let luminous_members = 0.54 + 0.96 * richness;
                        0.000_000_19 + 0.000_029_0 * luminous_members * pick(8).powi(13)
                    } else {
                        0.000_000_46 + 0.000_010_7 * pick(8).powi(8)
                    };
                    let integrated_light = stellar_flux
                        * recipe.appearance.arm_light
                        * arm.luminosity
                        * radial
                        * (-1.18 * radius).exp();
                    let density = integrated_light / (TAU * TAU.sqrt() * kernel_sigma.powi(3));
                    let spectrum = crate::star::spectral_rgb(temperature_kelvin);
                    stars.push(StarPoint {
                        temperature_kelvin,
                        position: [radius * x, radius * y, height],
                        kernel_sigma,
                        radiance: std::array::from_fn(|channel| {
                            spectrum[channel] * recipe.appearance.young_color[channel] * density
                        }),
                    });
                }
            }
        }
        stars
    }

    pub(super) fn arm_point(&self, shape: &Shape, index: usize, progress: f32) -> Option<[f32; 3]> {
        let arm = self.arms.get(index)?;
        let radius = arm.start + progress * (arm.end - arm.start);
        let theta = self.arm_angle(arm, radius);
        let (y, x) = theta.sin_cos();
        Some([x * radius, y * radius, self.midplane(shape, radius, theta)])
    }

    pub(super) fn sample(&self, recipe: &Recipe, [x, y, z]: [f32; 3]) -> Sample {
        let radius = x.hypot(y);
        if radius >= 1.0 {
            return Sample::default();
        }
        let theta = y.atan2(x);
        let shape = &recipe.shape;
        let appearance = &recipe.appearance;
        let height = z - self.midplane(shape, radius, theta);
        let outer_disk = 1.0 - ease(0.78, 1.0, radius);
        let outer_volume = 1.0 - ease(0.76, 1.0, z.abs());
        let disk_radius = radius * (1.0 + self.radial_warp * (theta - self.phase).sin());

        // The old stellar population is a thicker, smoother disk and bulge.
        // Each component is emissive. Dust extinction is evaluated separately.
        let disk_density = (if self.structured_arms { 0.26 } else { 0.36 })
            * (-4.2 * disk_radius).exp()
            * gaussian(height / (shape.disk_height * (1.3 + 0.45 * radius)))
            * outer_disk;
        let bulge = (radius * radius + (z / 0.64).powi(2)).sqrt() / shape.bulge_radius;
        let bulge_profile = if self.structured_arms {
            (-4.45 * bulge.powf(0.66)).exp()
        } else {
            (-3.65 * bulge.powf(0.58)).exp()
        };
        let bulge_density = 12.0 * bulge_profile * (1.0 - ease(0.43, 0.90, radius));
        let nuclear_density = if self.legacy_seed.is_some() {
            0.0
        } else {
            3.6 * gaussian(radius / (0.11 * shape.bulge_radius))
                * gaussian(z / (0.16 * shape.bulge_radius))
        };
        let bar_density = if self.bar {
            self.bar_density([x, y], height, shape.disk_height)
        } else {
            0.0
        };
        let old_light = (disk_density + bulge_density + bar_density + nuclear_density)
            * appearance.stellar_light
            * outer_volume;
        let mut sample = Sample {
            stars: appearance.stellar_color.map(|channel| channel * old_light),
            ..Sample::default()
        };

        let thin_height = shape.disk_height * (0.62 + 0.32 * radius);
        let vertical_extent = height / thin_height;
        if vertical_extent.abs() >= 4.0 || outer_disk <= 0.0 {
            return sample;
        }

        let extent = outer_disk * outer_volume * (1.0 - ease(3.0, 4.0, vertical_extent.abs()));
        if let Some(detail_seed) = self.legacy_seed {
            let location = DiskLocation {
                plane: [x, y],
                radius,
                theta,
                vertical_extent,
                extent,
            };
            self.sample_legacy_arms(recipe, location, detail_seed, &mut sample);
            return sample;
        }
        if self.bar {
            sample.dust = appearance.dust_density * self.bar_dust([x, y], vertical_extent) * extent;
        }
        let young_height = gaussian(vertical_extent) * extent;
        let gas_height = gaussian(vertical_extent / 1.17) * extent;
        let dust_height = gaussian(vertical_extent / 0.50) * extent;
        let max_angular_width = (0.28 * TAU / self.arms.len() as f32).min(PI / 6.0);

        for arm in &self.arms {
            let ArmDetail::Braided {
                ridges,
                knots,
                grain_seed,
            } = &arm.detail
            else {
                unreachable!("The compiled spiral detail uses a single generator revision");
            };
            let progress = (radius - arm.start) / (arm.end - arm.start);
            let radial = ease(-0.09, 0.11, progress)
                * (1.0 - ease(0.61, 1.01, progress))
                * self.arm_continuity(ridges, progress);
            if radial <= 0.0 {
                continue;
            }
            let delta = wrap_angle(theta - self.arm_angle(arm, radius));
            let angular_scale = radius / (1.0 + arm.winding.powi(2)).sqrt();
            let width = (arm.width
                * (0.73 + 0.23 * (PI * progress.clamp(0.0, 1.0)).sin())
                * (1.0 - 0.53 * ease(0.50, 1.0, progress)))
            .min(angular_scale * max_angular_width);
            let cross = self.winding_direction * delta * angular_scale / width;
            if cross.abs() >= 4.8 {
                continue;
            }

            let [_, activity, separation, extinction] = ridge_controls(ridges, progress);
            let cross = cross - self.ridge_drift(ridges, progress);
            let branch_span = ease(0.19, 0.46, progress) * (1.0 - ease(0.74, 0.96, progress));
            let branch_offset = 0.51 + (0.65 + 0.68 * separation) * branch_span;
            let grain = density_noise(
                [progress * 63.0, cross * 3.4, vertical_extent * 2.3],
                *grain_seed,
            );
            let structure = if self.structured_arms {
                let fibers = density_noise(
                    [
                        progress * 97.0 + 1.7 * grain,
                        cross * 7.4,
                        vertical_extent * 3.9,
                    ],
                    *grain_seed ^ RIDGE_SEED,
                );
                0.14 + 1.55 * ease(0.22, 0.80, 0.66 * grain + 0.34 * fibers)
            } else {
                0.50 + 0.97 * ease(0.19, 0.79, grain)
            };
            let branch = (0.15 + 0.43 * separation)
                * branch_span
                * (0.42 + 0.72 * activity)
                * filament((cross - branch_offset) / 0.30);
            let ridge = if self.structured_arms {
                let inner = filament((cross - 0.13 - 0.28 * (grain - 0.5)) / 0.25);
                let outer = filament((cross - 0.58 - 0.47 * (separation - 0.5)) / 0.27);
                (0.39 + 0.61 * activity) * (0.69 * inner + 0.54 * separation * outer)
            } else {
                (0.46 + 0.53 * activity) * filament((cross - 0.14) / 0.32)
            };
            let broad_light = if self.structured_arms { 0.13 } else { 0.19 };
            let streak = broad_light * filament(cross / 0.76) + structure * (ridge + branch);
            let [young_knots, gas_knots] = knot_light(
                knots,
                progress,
                cross,
                vertical_extent,
                width,
                self.structured_arms,
            );
            let stellar_structure = if self.structured_arms {
                let diffuse_ridge = filament((cross - 0.30) / 0.68);
                0.12 * (0.40 + 0.85 * structure) * young_height * diffuse_ridge
            } else {
                0.0
            };
            let arm_light = 2.05
                * appearance.arm_light
                * arm.luminosity
                * radial
                * (young_height * streak + extent * young_knots * (0.64 + 0.74 * grain))
                * (-1.18 * radius).exp();
            let gas_ridge = filament(cross / 0.35);
            let gas_light = 1.16
                * appearance.gas_light
                * arm.luminosity
                * radial
                * (gas_height * 0.046 * (gas_ridge + branch)
                    + extent * gas_knots * (0.62 + 0.74 * grain));
            let lane = if self.structured_arms {
                0.22 + 0.23 * separation + 0.39 * (grain - 0.5)
            } else {
                0.46 + 0.27 * separation
            };
            let lane_cross = cross + lane;
            let lane_width = 0.20 + 0.07 * extinction;
            let fork_cross = lane_cross + 0.15 + 0.76 * separation * branch_span;
            let fork_strength = 0.13 + 0.64 * ease(0.29, 0.87, extinction);
            let fork = fork_strength * filament(fork_cross / 0.16);
            let dust_column = appearance.dust_density * radial * dust_height;
            let dust = if self.structured_arms {
                let spines = dust_spines(
                    [progress, lane_cross, vertical_extent],
                    lane_width,
                    *grain_seed,
                );
                dust_column
                    * (spines + fork * (0.54 + 0.94 * grain))
                    * (0.30 + 0.90 * extinction + 0.42 * structure)
            } else {
                dust_column
                    * (filament(lane_cross / lane_width) + fork)
                    * (0.34 + 0.72 * extinction + 0.20 * grain)
            };
            sample.dust += dust * (-0.63 * radius).exp();
            for channel in 0..3 {
                sample.stars[channel] += appearance.young_color[channel] * arm_light
                    + appearance.stellar_color[channel]
                        * stellar_structure
                        * appearance.stellar_light
                        * radial;
                sample.gas[channel] += appearance.gas_color[channel] * gas_light;
            }
        }

        sample
    }

    fn ridge_drift(&self, ridges: &[[f32; 4]; RIDGE_CONTROLS], progress: f32) -> f32 {
        let drift = ridge_controls(ridges, progress)[0] - 0.5;
        if self.structured_arms {
            let shear = ridge_controls(ridges, 0.56 * progress + 0.19)[2] - 0.5;
            0.57 * drift + (0.18 + 0.62 * self.fragmentation) * shear
        } else {
            0.44 * drift
        }
    }

    fn arm_continuity(&self, ridges: &[[f32; 4]; RIDGE_CONTROLS], progress: f32) -> f32 {
        if self.fragmentation == 0.0 {
            return 1.0;
        }
        let activity = ridge_controls(ridges, 0.56 * progress + 0.18)[1];
        let occupied = ease(0.27, 0.70, activity);
        1.0 - 0.94 * self.fragmentation * (1.0 - occupied)
    }

    /// Keep the original arm equations for existing Deep Field recipes.
    fn sample_legacy_arms(
        &self,
        recipe: &Recipe,
        location: DiskLocation,
        detail_seed: u64,
        sample: &mut Sample,
    ) {
        let DiskLocation {
            plane: [x, y],
            radius,
            theta,
            vertical_extent,
            extent,
        } = location;
        let shape = &recipe.shape;
        let appearance = &recipe.appearance;
        let large_detail = density_noise([x * 25.0, y * 25.0, 3.3 * vertical_extent], detail_seed);
        let small_detail = density_noise(
            [x * 59.0, y * 59.0, 7.3 * vertical_extent],
            detail_seed ^ RIDGE_SEED,
        );
        let mottling = 0.64 * large_detail + 0.36 * small_detail;
        let young_height = gaussian(vertical_extent) * extent;
        let gas_height = gaussian(vertical_extent / 1.17) * extent;
        let dust_height = gaussian(vertical_extent / 0.50) * extent;
        let max_angular_width = (0.28 * TAU / self.arms.len() as f32).min(PI / 6.0);

        for arm in &self.arms {
            let ArmDetail::Legacy { clump_offset } = arm.detail else {
                unreachable!("The compiled spiral detail uses a single generator revision");
            };
            let progress = (radius - arm.start) / (arm.end - arm.start);
            let radial = ease(-0.09, 0.11, progress) * (1.0 - ease(0.61, 1.01, progress));
            if radial <= 0.0 {
                continue;
            }
            let delta = wrap_angle(theta - self.arm_angle(arm, radius));
            let angular_scale = radius / (1.0 + arm.winding.powi(2)).sqrt();
            let width = (arm.width
                * (0.73 + 0.23 * (PI * progress.clamp(0.0, 1.0)).sin())
                * (1.0 - 0.53 * ease(0.50, 1.0, progress)))
            .min(angular_scale * max_angular_width);
            let cross = delta * angular_scale / width;

            let branch_span = ease(0.25, 0.47, progress) * (1.0 - ease(0.63, 0.91, progress));
            let branch_offset = 0.65 + 1.70 * ease(0.35, 0.88, progress);
            let branch = 0.30
                * shape.asymmetry
                * branch_span
                * filament((cross - self.winding_direction * branch_offset) / 0.58);
            let ridge_drift = 0.45 * (large_detail - 0.5);
            let stellar_ridge = filament((cross - ridge_drift) / 0.41);
            let streak = 0.29 * filament(cross / 0.76)
                + (0.54 + 0.70 * large_detail) * stellar_ridge
                + branch;
            let beading =
                0.73 + 0.27 * (progress * (41.0 + clump_offset * 0.38) + clump_offset).sin();
            let knots = ease(0.44, 0.83, 0.77 * mottling + 0.23 * beading);
            let arm_light = 2.75
                * appearance.arm_light
                * arm.luminosity
                * radial
                * young_height
                * streak
                * (0.22 + 0.70 * mottling + 0.48 * knots)
                * (-1.18 * radius).exp();
            let gas_ridge = filament((cross - self.winding_direction * 0.28 - ridge_drift) / 0.41);
            let gas_light = 1.55
                * appearance.gas_light
                * arm.luminosity
                * radial
                * gas_height
                * (gas_ridge + 0.52 * branch)
                * knots.powi(2);
            let lane_offset = self.winding_direction * (0.54 + 0.19 * small_detail);
            let dust_lane = filament((cross + lane_offset) / 0.24);
            let dust_spurs = 0.38
                * filament((cross + self.winding_direction * 1.20) / 0.16)
                * ease(0.43, 0.81, mottling);
            sample.dust += appearance.dust_density
                * radial
                * dust_height
                * (dust_lane + dust_spurs)
                * (0.21 + 1.16 * ease(0.22, 0.73, mottling))
                * (-0.63 * radius).exp();
            for channel in 0..3 {
                sample.stars[channel] += appearance.young_color[channel] * arm_light;
                sample.gas[channel] += appearance.gas_color[channel] * gas_light;
            }
        }
    }

    fn arm_angle(&self, arm: &Arm, radius: f32) -> f32 {
        let radial_log = (radius.max(arm.start * 0.66) / arm.start).ln();
        // At a bar tip, the inner trajectory begins in the direction of
        // the bar. The spiral turns into its full winding as it leaves the tip.
        let turn = if arm.bar_root {
            0.17 + 0.83 * ease(arm.start, arm.start + 0.17, radius)
        } else {
            1.0
        };
        let flow = radial_log * arm.winding * turn;
        let change_in_pitch = arm.twist * radial_log.powi(2);
        let distortion = self.radial_warp * 1.7 * radial_log * (radius * 6.0 + arm.phase).sin();
        arm.phase + self.winding_direction * (flow + change_in_pitch + distortion)
    }

    fn midplane(&self, shape: &Shape, radius: f32, theta: f32) -> f32 {
        let azimuth = theta - self.phase;
        shape.warp
            * ease(0.29, 0.96, radius)
            * (0.74 * azimuth.sin() + 0.26 * (2.0 * azimuth - 0.46).sin())
    }

    fn bar_density(&self, [x, y]: [f32; 2], height: f32, disk_height: f32) -> f32 {
        let (y_axis, x_axis) = self.phase.sin_cos();
        let along = ((x * x_axis + y * y_axis) / 0.31).abs();
        let across = (y * x_axis - x * y_axis) / (0.061 - 0.017 * ease(0.0, 1.0, along));
        3.85 * (1.0 - ease(0.34, 1.08, along))
            * (-0.62 * along).exp()
            * filament(across)
            * gaussian(height / (disk_height * 1.18))
    }

    fn bar_dust(&self, [x, y]: [f32; 2], vertical_extent: f32) -> f32 {
        let (y_axis, x_axis) = self.phase.sin_cos();
        let along = (x * x_axis + y * y_axis) / 0.31;
        let across = y * x_axis - x * y_axis;
        let reach = along.abs();
        let side = (along * 8.0).clamp(-1.0, 1.0);
        let offset = self.winding_direction * side * (0.037 - 0.022 * ease(0.30, 0.96, reach));
        let lanes =
            filament((across - offset) / 0.013) + 0.34 * filament((across - offset * 1.55) / 0.009);
        0.66 * lanes
            * gaussian(vertical_extent / 0.57)
            * ease(0.07, 0.24, reach)
            * (1.0 - ease(0.79, 1.05, reach))
    }
}

fn ridge_controls(ridges: &[[f32; 4]; RIDGE_CONTROLS], progress: f32) -> [f32; 4] {
    let position = progress.clamp(0.0, 1.0) * (RIDGE_CONTROLS - 1) as f32;
    let left = (position as usize).min(RIDGE_CONTROLS - 2);
    let weight = ease(0.0, 1.0, position - left as f32);
    std::array::from_fn(|channel| {
        let first = ridges[left][channel];
        first + weight * (ridges[left + 1][channel] - first)
    })
}

fn knot_light(
    knots: &[Knot],
    progress: f32,
    across: f32,
    height: f32,
    arm_width: f32,
    structured: bool,
) -> [f32; 2] {
    let along = progress * knots.len() as f32;
    let current = (along as usize).min(knots.len() - 1);
    let start = current.saturating_sub(2);
    let end = (current + 3).min(knots.len());
    let minimum_width = (0.009 / arm_width).min(0.55);
    let mut light = [0.0; 2];
    for knot in &knots[start..end] {
        let radial = (along - knot.along) / knot.length;
        if radial.abs() >= 3.2 * 1.23 {
            continue;
        }
        let width = knot.width.max(minimum_width);
        let offset = across - knot.across;
        let local_height = height - knot.height;
        let stars_squared =
            radial * radial + (offset / width).powi(2) + (local_height / 0.54).powi(2);
        // Gas glows around the association on the inner side of its ridge.
        let gas_squared = (radial / 1.23).powi(2)
            + ((offset + 0.43) / (width * 1.12)).powi(2)
            + (local_height / 0.72).powi(2);
        let stars = compact_density(stars_squared);
        light[0] += knot.young_light
            * if structured {
                // Preserve a diffuse population around the denser association core.
                0.67 * stars + 0.64 * compact_density(2.07 * stars_squared)
            } else {
                stars
            };
        let gas_density = if structured {
            // Strong associations excavate cavities and leave an ionized front.
            let cleared = ease(0.71, 1.6, knot.gas_light);
            let shell = filament((gas_squared.sqrt() - 1.14) / (0.36 - 0.05 * cleared));
            0.58 * (1.0 - 0.73 * cleared) * compact_density(gas_squared) + 0.78 * cleared * shell
        } else {
            compact_density(gas_squared)
        };
        light[1] += knot.gas_light * gas_density;
    }
    light
}

/// Dense, narrow dust strands wander within a broader molecular lane.
/// The seeded column structure varies along the arm and stays confined to it.
fn dust_spines([progress, cross, height]: [f32; 3], width: f32, seed: u64) -> f32 {
    let envelope_width = 1.08 * width;
    if cross.abs() >= 3.7 * envelope_width {
        return 0.0;
    }
    let columns = density_noise(
        [progress * 57.0, cross * 1.43, height * 1.25],
        seed ^ DUST_SEED,
    );
    let drift = (columns - 0.5) * 0.70 * width;
    let core_width = width * (0.48 + 0.26 * columns);
    let core = filament((cross - drift) / core_width);
    let envelope = filament(cross / envelope_width);
    0.49 * envelope + (0.51 + 0.69 * ease(0.29, 0.73, columns)) * core
}

fn wrap_angle(theta: f32) -> f32 {
    (theta + PI).rem_euclid(TAU) - PI
}

fn gaussian(value: f32) -> f32 {
    (-0.5 * value * value).exp()
}

fn filament(value: f32) -> f32 {
    gaussian(value) * (1.0 - ease(2.4, 3.7, value.abs()))
}

fn compact_density(radius_squared: f32) -> f32 {
    if radius_squared >= 10.24 {
        return 0.0;
    }
    (-0.5 * radius_squared).exp() * (1.0 - ease(6.25, 10.24, radius_squared))
}

fn ease(start: f32, end: f32, value: f32) -> f32 {
    let ratio = ((value - start) / (end - start)).clamp(0.0, 1.0);
    ratio * ratio * (3.0 - 2.0 * ratio)
}

fn density_noise([x, y, z]: [f32; 3], seed: u64) -> f32 {
    let left = x.floor() as i32;
    let top = y.floor() as i32;
    let near = z.floor() as i32;
    let u = ease(0.0, 1.0, x - left as f32);
    let v = ease(0.0, 1.0, y - top as f32);
    let w = ease(0.0, 1.0, z - near as f32);
    let at = |a: i32, b: i32, c: i32| {
        let cell = (a as u64).wrapping_mul(0xda94_2042_e4dd_58b5)
            ^ (b as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (c as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        unit(seed ^ cell, RIDGE_SEED, 0)
    };
    let layer = |depth| {
        let upper = at(left, top, depth) * (1.0 - u) + at(left + 1, top, depth) * u;
        let lower = at(left, top + 1, depth) * (1.0 - u) + at(left + 1, top + 1, depth) * u;
        upper * (1.0 - v) + lower * v
    };
    layer(near) * (1.0 - w) + layer(near + 1) * w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_dust_spines_vary_along_the_lane_and_taper_into_its_envelope() {
        let width = 0.24;
        let seed = 41;
        let mut weakest = f32::INFINITY;
        let mut strongest = 0.0_f32;
        for index in 0..=96 {
            let progress = index as f32 / 96.0;
            let core = dust_spines([progress, 0.0, 0.0], width, seed);
            let shoulder = dust_spines([progress, 1.15 * width, 0.0], width, seed);
            let edge = dust_spines([progress, 3.0 * width, 0.0], width, seed);
            weakest = weakest.min(core);
            strongest = strongest.max(core);
            assert!(core > 1.7 * shoulder && shoulder > 3.0 * edge);
            assert_eq!(dust_spines([progress, 4.1 * width, 0.0], width, seed), 0.0);
        }
        assert!(strongest - weakest > 0.25);
    }

    #[test]
    fn flocculent_arms_have_bright_segments_and_quiet_gaps() {
        let grand_design = crate::catalog::get("grand-design-spiral").unwrap();
        let flocculent = crate::catalog::get("flocculent-spiral").unwrap();
        let grand_design = Spiral::new(&grand_design.recipe(grand_design.default_seed()));
        let flocculent = Spiral::new(&flocculent.recipe(flocculent.default_seed()));
        for arm in &grand_design.arms {
            let ArmDetail::Braided { ridges, .. } = &arm.detail else {
                panic!("Grand design arms use structured ridges");
            };
            assert_eq!(grand_design.arm_continuity(ridges, 0.5), 1.0);
        }
        let mut gaps = 0;
        let mut segments = 0;
        for arm in &flocculent.arms {
            let ArmDetail::Braided { ridges, .. } = &arm.detail else {
                panic!("Flocculent arms use structured ridges");
            };
            for step in 0..=32 {
                let strength = flocculent.arm_continuity(ridges, step as f32 / 32.0);
                gaps += usize::from(strength < 0.25);
                segments += usize::from(strength > 0.80);
            }
        }
        assert!(gaps > 20 && segments > 20);
    }

    #[test]
    fn new_spirals_resolve_anchored_stellar_associations_without_changing_legacy_geometry() {
        for seed in [11, 37, 71, 219] {
            let recipe = Recipe::spiral("association-study", seed);
            let model = Spiral::new(&recipe);
            let mut legacy = recipe.clone();
            legacy.generator_revision = 1;
            let old = Spiral::new(&legacy);
            assert!(old.stars().is_empty());
            assert!(model.stars().len() > 200);
            assert_eq!(model.stars(), Spiral::new(&recipe).stars());
            for arm in 0..model.arm_count() {
                for position in [0.0, 0.35, 0.63, 1.0] {
                    assert_eq!(
                        old.arm_point(&recipe.shape, arm, position),
                        model.arm_point(&recipe.shape, arm, position),
                    );
                }
            }
            for star in model.stars() {
                let [x, y, z] = star.position;
                let radius = x.hypot(y);
                assert!(radius < 1.0);
                assert!(
                    (z - model.midplane(&recipe.shape, radius, y.atan2(x))).abs()
                        < recipe.shape.disk_height
                );
            }

            let mut dimmed = recipe.clone();
            dimmed.appearance.arm_light *= 0.5;
            let dimmer = Spiral::new(&dimmed);
            assert_eq!(model.stars().len(), dimmer.stars().len());
            for (star, dim) in model.stars().iter().zip(dimmer.stars()) {
                assert_eq!(star.position, dim.position);
                assert_eq!(star.temperature_kelvin, dim.temperature_kelvin);
                assert_eq!(star.radiance.map(|value| value * 0.5), dim.radiance);
            }
        }
    }
}

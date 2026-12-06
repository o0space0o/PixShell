use std::sync::LazyLock;

#[cfg(test)]
use pixshell_formation::{CloudShape, Shape, Winding};

const EXP_STEPS: f32 = 64.0;
const EXP_LIMIT: usize = 18 * EXP_STEPS as usize;
const CLOUD_SURFACE: u32 = 5;
pub(crate) const GLOBULAR_SURFACE: u32 = 6;
pub(crate) const ELLIPTICAL_SURFACE: u32 = 7;
pub(crate) const SPIRAL_ENVELOPE_SURFACE: u32 = 8;
static EXPONENTS: LazyLock<[f32; EXP_LIMIT + 1]> =
    LazyLock::new(|| std::array::from_fn(|i| (-(i as f32) / EXP_STEPS).exp()));

pub(crate) fn decay_table() -> &'static [f32; EXP_LIMIT + 1] {
    LazyLock::force(&EXPONENTS)
}

#[cfg(test)]
pub(crate) fn cloud_surface(
    shape: CloudShape,
    cavity: f32,
    thickness: f32,
    structure: f32,
    seed: u64,
) -> u32 {
    use CloudShape::*;
    let mode = match shape {
        Diffuse => 0,
        Shell => 1,
        NestedShell => 2,
        Bipolar => 3,
        Quadrupolar => 4,
        Torus => 5,
        Barrel => 6,
        BowShock => 7,
        Filaments => 8,
        Pillars => 9,
        Jets => 10,
        FilledCenter => 11,
    };
    let pack = |value: f32| (value.clamp(0.0, 1.0) * 31.0).round() as u32;
    let material_seed = (seed ^ seed.rotate_left(29) ^ seed.rotate_right(17)) as u32 & 1023;
    CLOUD_SURFACE
        | mode << 3
        | pack((cavity - 0.08) / 0.82) << 7
        | pack((thickness - 0.02) / 0.33) << 12
        | pack(structure) << 17
        | material_seed << 22
}

pub(crate) struct CompactPalette {
    colors: [[f32; 3]; 3],
    arms: u32,
    width: f32,
    asymmetry: f32,
    variable_pitch: bool,
}

impl CompactPalette {
    // Stellar.hlsl reads the same RGB10 values and disk profile from the instance.
    #[cfg(test)]
    pub(crate) fn encode(colors: [[f32; 3]; 3], shape: &Shape) -> [u32; 4] {
        let packed = colors.map(encode_color);
        let width = (((shape.arm_width - 0.015) / 0.145).clamp(0.0, 1.0) * 255.0).round() as u32;
        let asymmetry = (shape.asymmetry * 255.0).round() as u32;
        let variable_pitch = u32::from(shape.winding == Winding::VariablePitch);
        [
            packed[0],
            packed[1],
            packed[2],
            u32::from(shape.arms) | width << 4 | asymmetry << 12 | variable_pitch << 20,
        ]
    }

    #[cfg(test)]
    pub(crate) fn encode_cloud([gas, filaments, _]: [[f32; 3]; 3], dust: f32) -> [u32; 4] {
        [
            encode_color(gas),
            encode_color(filaments),
            encode_color([dust; 3]),
            1,
        ]
    }

    pub(crate) fn decode([old, young, gas, profile]: [u32; 4]) -> Option<Self> {
        (profile != 0).then(|| Self {
            colors: [old, young, gas].map(|color| {
                [0, 10, 20].map(|shift| ((color >> shift) & 1023) as f32 * (1.0 / 1023.0))
            }),
            arms: profile & 15,
            width: ((profile >> 4) & 255) as f32 * (1.0 / 255.0),
            asymmetry: ((profile >> 12) & 255) as f32 * (1.0 / 255.0),
            variable_pitch: (profile >> 20) & 1 != 0,
        })
    }
}

#[cfg(test)]
fn encode_color(color: [f32; 3]) -> u32 {
    let [r, g, b] = color.map(|value| (value.clamp(0.0, 1.0) * 1023.0).round() as u32);
    r | g << 10 | b << 20
}

/// Evaluates the intrinsic light in a resolved galaxy at a normalized disk
/// position. The Direct3D shader evaluates the same profile at pixel centers.
pub(crate) fn sample(
    [x, y]: [f32; 2],
    surface: u32,
    detail: f32,
    minor: f32,
    table: &[f32; EXP_LIMIT + 1],
    palette: Option<&CompactPalette>,
) -> [f32; 3] {
    let r2 = x * x + y * y;
    if r2 >= 9.0 && detail == 1.0 {
        return [0.0; 3];
    }
    if surface & 0x003f_ffff == SPIRAL_ENVELOPE_SURFACE {
        return palette.map_or([0.0; 3], |palette| {
            spiral_envelope(r2, surface, detail, table, palette)
        });
    }
    let morphology = surface & 7;
    match morphology {
        CLOUD_SURFACE => {
            return palette.map_or([0.0; 3], |palette| {
                cloud_sample([x, y], surface, detail, minor, table, palette)
            });
        }
        GLOBULAR_SURFACE | ELLIPTICAL_SURFACE => {
            return [smooth_stellar_system(r2, surface, detail, minor, table); 3];
        }
        _ => {}
    }
    let r = r2.sqrt();
    let base = if detail == 1.0 {
        0.0
    } else {
        decay(table, 0.5 * r2) * (1.0 - detail)
    };
    let subtype = (surface >> 28) & 3;
    let concentration = 10.0 + ((surface >> 22) & 63) as f32 * (11.0 / 64.0);
    let authored_barred = morphology == 2 && subtype == 1 && palette.is_some();
    let core_radius = if matches!(morphology, 2 | 4) && subtype == 1 && !authored_barred {
        0.39 * x * x + 1.33 * y * y
    } else {
        r2
    };
    let bulge = decay(table, concentration * core_radius);
    let rim = 1.0 - cubic((r - 1.8) / 1.2);
    let falloff = 1.47 + ((surface >> 3) & 31) as f32 * (0.32 / 32.0);
    let disk = decay(table, falloff * r) * rim;
    let hand = if surface & 0x10000 == 0 { 1.0 } else { -1.0 };

    // At small screen sizes only the broad lanes survive the pixel footprint.
    let coarse_weight = cubic((minor - 0.75) / 1.9);
    let fine_weight = cubic((minor - 1.9) / 3.3);
    let coarse = if coarse_weight > 0.0 {
        mix(0.5, value_noise([x * 3.0, y * 3.0], surface), coarse_weight)
    } else {
        0.5
    };
    let fine = if fine_weight > 0.0 {
        value_noise([x * 7.0 - y, y * 7.0 + x], surface ^ 0x6cb3_8479)
    } else {
        0.5
    };
    let mottle = 1.0 + 0.65 * (coarse - 0.5) + fine_weight * 0.55 * (fine - 0.5);
    let skew = 1.0 + 0.36 * (hand * x).clamp(-1.0, 1.0);

    let mut stellar_bar = 0.0;
    let (nucleus, body, knots) = match morphology {
        1 => {
            let envelope = match subtype {
                0 => 0.44 * decay(table, 0.9 * r2),
                1 => 0.72,
                2 => 0.79 + 0.22 * r,
                _ => 0.66 + 0.28 * x.abs().min(y.abs()),
            };
            (0.90, envelope * disk * mottle * skew, 0.0)
        }
        2 => {
            let phase = ((surface >> 3) & 255) as f32 * (std::f32::consts::TAU / 256.0);
            let twist = 0.90 + ((surface >> 11) & 31) as f32 * (0.75 / 32.0);
            let count =
                palette.map_or_else(|| arm_count(subtype, surface >> 30), |palette| palette.arms);
            let winding = count as f32 * (1.0 - 0.13 * (count as f32 - 2.0).max(0.0));
            let winding_radius = if authored_barred {
                (r - 0.51).max(0.0)
            } else {
                r
            };
            let mut bend = winding_radius / (1.0 + 0.32 * winding_radius) * twist * winding;
            let mut directional_shift = 0.0;
            if let Some(palette) = palette {
                if palette.variable_pitch {
                    let radius2 = winding_radius * winding_radius;
                    bend += (0.36 * twist * winding) * (radius2 / (1.0 + radius2));
                }
                directional_shift = palette.asymmetry * 0.52 * (x - 0.47 * y) / (r + 0.32);
                if authored_barred {
                    directional_shift *= cubic((r - 0.52) / 0.55);
                    let (bar_sine, bar_cosine) = (phase / count as f32).sin_cos();
                    let along = x * bar_cosine + y * bar_sine;
                    let across = y * bar_cosine - x * bar_sine;
                    let reach = along.abs();
                    let waist = 0.16 - 0.047 * cubic(reach / 0.63);
                    let offset = hand
                        * (along * 5.0).clamp(-1.0, 1.0)
                        * (0.075 - 0.049 * cubic(reach / 0.64));
                    let lane = decay(table, ((across - offset) / 0.045).powi(2));
                    let obscured = 1.0 - 0.25 * lane * cubic((reach - 0.13) / 0.26);
                    stellar_bar = 0.96
                        * cubic((minor - 0.48) / 1.8)
                        * (1.0 - cubic((reach - 0.31) / 0.42))
                        * decay(table, 0.9 * reach + 0.5 * (across / waist).powi(2))
                        * obscured;
                }
            }
            let angle = phase + hand * bend + directional_shift;
            let (sine, cosine) = angle.sin_cos();
            let [real, imaginary] = spiral_harmonic([x, y], r2, count);
            // Tight ridges transition to a smoother disk as their projection
            // falls below the pixel footprint.
            let resolution = if count > 2 {
                0.55 + 0.45 * cubic((minor - count as f32 * 0.36) / 1.20)
            } else {
                1.0
            };
            let mut angular = (real * cosine + imaginary * sine) * resolution;
            let mut across_arm = (imaginary * cosine - real * sine) * resolution;
            if authored_barred && count != 2 {
                // The inner arms attach to the two ends of the bar before
                // additional arms begin farther out.
                let outer = cubic((r - 0.71) / 0.56);
                let (sine, cosine) = (angle * (2.0 / count as f32)).sin_cos();
                let [real, imaginary] = spiral_harmonic([x, y], r2, 2);
                angular = mix(real * cosine + imaginary * sine, angular, outer);
                across_arm = mix(imaginary * cosine - real * sine, across_arm, outer);
            }
            let ridge = (0.50 + 0.50 * angular).max(0.0);
            let squared = ridge * ridge;
            let ridge = palette.map_or(squared * ridge, |palette| {
                mix(squared * squared * squared, squared, palette.width)
            });
            let mut pattern = match subtype {
                0 | 1 => 1.0,
                2 => 0.33 + 1.54 * coarse * coarse + fine_weight * (fine - 0.5),
                _ => 0.43 + 0.78 * cubic(0.52 + x * 0.74 * hand),
            };
            let start = if authored_barred {
                cubic((r - 0.38) / 0.28)
            } else {
                cubic(r * 1.8)
            };
            if let Some(palette) = palette {
                let fragmentation = cubic((palette.asymmetry - 0.24) / 0.72) * coarse_weight;
                let many_arms = 0.50 + 0.50 * cubic((count as f32 - 2.0) / 4.0);
                let sector = cubic(0.52 + hand * (x + 0.64 * y) / (r + 0.38) * 0.48);
                let structure = cubic((0.66 * coarse + 0.34 * fine - 0.29) / 0.51);
                let lit_segment = 0.16 + 1.20 * (0.77 * structure + 0.23 * sector);
                pattern *= mix(
                    1.0,
                    lit_segment,
                    many_arms * fragmentation * cubic((r - 0.4) / 0.95),
                );
            }
            let arms = start * ridge * skew * pattern;
            let lane = (0.43 - (across_arm + 0.34 * hand).abs()).max(0.0);
            let opacity = 0.62 + ((surface >> 17) & 31) as f32 * (0.35 / 32.0);
            let disk_light = 1.0 - opacity * lane * cubic(angular * 1.45) * cubic(r);
            (
                0.88,
                disk * mottle * disk_light * (0.19 + 1.02 * arms),
                1.6 * arms * disk * (0.30 + 0.70 * coarse_weight),
            )
        }
        4 => {
            let warp = match subtype {
                2 => 0.22 * x * x.abs() * hand,
                3 => 0.28 * (coarse - 0.5) * hand,
                _ => 0.0,
            };
            let lane = y - 0.14 * hand - 0.26 * (coarse - 0.5) - warp;
            let density = (1.0 - (lane * 3.5).abs()).max(0.0);
            let opacity = 0.34 + ((surface >> 17) & 31) as f32 * (0.33 / 32.0);
            let dust = 1.0 - opacity * density * density * cubic(r);
            let regions = if subtype == 3 {
                coarse * disk * 0.68
            } else {
                0.0
            };
            (0.96, 0.70 * disk * mottle * dust * skew, regions)
        }
        _ => {
            let patches = coarse * coarse * (1.0 + 0.38 * fine_weight * fine);
            let companion_x = x - 0.82 * hand;
            let companion_y = y + 0.31 * hand;
            let companion = if subtype == 1 {
                0.43 * decay(
                    table,
                    7.4 * (companion_x * companion_x + companion_y * companion_y),
                )
            } else {
                0.0
            };
            let outline = match subtype {
                0 | 1 => 1.0,
                2 => 0.51 + 0.84 * cubic(0.5 + hand * x),
                _ => 0.49 + 0.72 * cubic(0.52 + hand * (x + 0.44 * y)),
            };
            (
                if subtype == 1 { 0.82 } else { 0.62 },
                disk * skew * outline * (0.29 + 0.72 * patches) + companion,
                1.35 * disk * patches * coarse_weight + 1.5 * companion,
            )
        }
    };
    if let Some(palette) = palette {
        let [old, young, gas] = palette.colors;
        return std::array::from_fn(|channel| {
            let mixed = 0.72 * old[channel] + 0.26 * young[channel] + 0.045 * gas[channel];
            let resolved = old[channel] * (nucleus * bulge + 0.30 * body + stellar_bar)
                + young[channel] * (0.70 * body)
                + gas[channel] * (0.28 * knots);
            mixed * base + resolved * detail
        });
    }
    let galaxy = [
        nucleus * bulge * 1.08 + body * 0.90 + knots * 0.16,
        nucleus * bulge + body * 0.97 + knots * 0.09,
        nucleus * bulge * 0.86 + body * 1.11 + knots * 0.24,
    ];
    galaxy.map(|channel| base + channel * detail)
}

// Integrate the unresolved populations without inventing an arm pattern.
// The projected ellipse supplies inclination. Only the recipe's volume supplies
// angular features such as spiral arms, their dust lanes, and the central bar.
fn spiral_envelope(
    r2: f32,
    surface: u32,
    detail: f32,
    table: &[f32; EXP_LIMIT + 1],
    palette: &CompactPalette,
) -> [f32; 3] {
    let [old, young, gas] = palette.colors;
    let r = r2.sqrt();
    let concentration = 10.0 + ((surface >> 22) & 63) as f32 * (11.0 / 64.0);
    let bulge = 0.88 * decay(table, concentration * r2);
    let rim = 1.0 - cubic((r - 1.65) / 0.65);
    let disk = (0.25 + 0.30 * cubic(r / 0.82)) * decay(table, 1.58 * r) * rim;
    let unresolved = decay(table, 0.5 * r2) * (1.0 - detail);
    std::array::from_fn(|channel| {
        let mix_color = 0.72 * old[channel] + 0.26 * young[channel] + 0.045 * gas[channel];
        let envelope = old[channel] * (bulge + 0.42 * disk)
            + young[channel] * (0.58 * disk)
            + gas[channel] * (0.10 * disk);
        mix_color * unresolved + envelope * detail
    })
}

fn smooth_stellar_system(
    r2: f32,
    surface: u32,
    detail: f32,
    minor: f32,
    table: &[f32; EXP_LIMIT + 1],
) -> f32 {
    let unresolved = decay(table, 0.58 * r2);
    if detail == 0.0 {
        return unresolved;
    }
    let morphology = surface & 7;
    let profile = ((surface >> 17) & 31) as f32 * (1.0 / 31.0);
    let extent = ((surface >> 22) & 63) as f32 * (1.0 / 63.0);
    let resolved = if morphology == ELLIPTICAL_SURFACE {
        let sersic = 0.75 + 7.25 * profile;
        let effective_radius = 0.07 + 0.58 * extent;
        let units = 0.49 * (1.6 * effective_radius + 0.38).clamp(0.56, 1.20) / effective_radius;
        let seeing = (0.32 / minor.max(0.34)).max(0.10) * units;
        let seeing2 = seeing * seeing;
        let index = 0.5 / sersic;
        // The unresolved central aperture softens the Sérsic cusp. Keep the
        // projected halo smooth instead of applying spiral-disk mottling.
        let exponent = 2.0 * sersic - 0.327;
        let profile = (r2 * units * units + seeing2).powf(index) - seeing2.powf(index);
        0.96 * decay(table, exponent * profile.max(0.0)) * (1.0 - cubic((r2 - 4.0) / 5.0))
    } else {
        // Projected King profile with a finite outer stellar envelope.
        let outer_radius = 0.48 + 0.46 * profile;
        let core_radius = 0.075 + 0.345 * extent;
        let ratio = outer_radius / core_radius;
        let edge = (1.0 + ratio * ratio).sqrt().recip();
        let radius2 = r2 * (0.49 * ratio).powi(2);
        let enclosed = (((1.0 + radius2).sqrt().recip() - edge) / (1.0 - edge)).max(0.0);
        0.94 * enclosed * enclosed
    };
    mix(unresolved, resolved, detail)
}

// Approximate the cloud's integrated light at compact scales. These projected
// chord lengths preserve the volume's large features while its voxel bake is
// unavailable or the body's footprint is too small to resolve individual cells.
fn cloud_sample(
    [x, y]: [f32; 2],
    surface: u32,
    detail: f32,
    minor: f32,
    table: &[f32; EXP_LIMIT + 1],
    palette: &CompactPalette,
) -> [f32; 3] {
    let [gas, filaments, dust] = palette.colors;
    let mode = (surface >> 3) & 15;
    let cavity = 0.08 + ((surface >> 7) & 31) as f32 * (0.82 / 31.0);
    let width = 0.02 + ((surface >> 12) & 31) as f32 * (0.33 / 31.0);
    let detail_strength = ((surface >> 17) & 31) as f32 * (1.0 / 31.0);
    let reflection = if mode == 8 {
        1.0 - cubic((cavity - 0.24) / 0.19)
    } else {
        0.0
    };
    // Thin projected tracks need several detector pixels before they can
    // carry structural contrast. Distant tracks contribute integrated light.
    let thin = matches!(mode, 1..=8 | 10);
    let transition = if thin {
        mix(7.1 - 8.0 * width, 3.8, reflection)
    } else {
        3.8
    };
    let detail = detail * cubic((minor - 1.0) / transition);
    let integrated = 0.31 * decay(table, 0.91 * (x * x + y * y)) * (1.0 - detail);
    let x = x * 0.49;
    let y = y * 0.49;
    let r2 = x * x + y * y;
    let rim = 1.0 - cubic((r2 - 0.61) / 0.39);
    let mut body = 0.0;
    let mut excited = 0.0;
    if detail > 0.0 && rim > 0.0 {
        let footprint = cubic((minor - 2.0) / 6.0);
        let texture = (0.46 + 0.54 * detail_strength) * footprint;
        let coarse = value_noise([3.8 * x + 1.6 * y, 4.5 * y - 0.9 * x], surface);
        let drift = value_noise([2.9 * x - 1.1 * y, 3.6 * y + x], surface ^ 0x958a_54e1);
        let filament_noise = value_noise(
            [10.8 * x - 4.1 * y, 16.9 * y + 3.3 * x],
            surface ^ 0x6cb3_8479,
        );
        let fine = if minor > 8.0 {
            let grain = value_noise(
                [25.7 * x + 17.3 * y, 24.9 * y - 18.1 * x],
                surface ^ 0xdb25_6e43,
            );
            mix(filament_noise, grain, 0.39 * cubic((minor - 8.0) / 8.0))
        } else {
            filament_noise
        };
        let displacement = (0.23 + 0.36 * width) * texture;
        let warped = [
            x + displacement * (coarse - 0.5),
            y + displacement * (drift - 0.5),
        ];
        let mut sectors = [0.0; 3];
        if matches!(mode, 1 | 2 | 5) {
            // Sample a circle in Cartesian space, so arcs cross its angular
            // seam smoothly. Separate phases stop nested shells lining up.
            let normal = r2.max(0.035).sqrt();
            let bearing = [x / normal, y / normal];
            for (index, sector) in sectors.iter_mut().enumerate() {
                let f = 2.15 + 0.61 * index as f32;
                let offset = index as f32 * 2.21;
                *sector = (2.0
                    * value_noise([bearing[0] * f + offset, bearing[1] * f - offset], surface)
                    - 1.0)
                    * (0.58 + 0.42 * texture);
            }
        }
        let [ionized, interface, obscuring] =
            cloud_columns(warped, mode, cavity, width, sectors, reflection);
        let comb = 0.54 * coarse + 0.46 * fine;
        let strands = cubic((comb - 0.36) / 0.34);
        let knots = cubic((0.63 * fine + 0.37 * drift - 0.41) / 0.35);
        let fragmented = if matches!(mode, 7 | 8 | 10) {
            mix(strands * strands, 0.41 + 0.59 * strands, reflection)
        } else {
            strands
        };
        let emission = mix(1.0, 0.07 + fragmented, texture);
        let optical_depth = dust[0] * obscuring;
        body = 0.62 * rim * ionized * emission / (1.0 + 1.8 * optical_depth);
        excited = 0.59 * rim * interface * emission * mix(1.0, 0.54 + 1.18 * knots, texture)
            / (1.0 + 0.63 * optical_depth);
    }
    std::array::from_fn(|i| {
        (0.76 * gas[i] + 0.24 * filaments[i]) * integrated
            + detail * (gas[i] * body + filaments[i] * excited)
    })
}

// Ionized gas, a separate radiating or cooling interface, and obscuring dust.
fn cloud_columns(
    [x, y]: [f32; 2],
    mode: u32,
    cavity: f32,
    width: f32,
    sectors: [f32; 3],
    reflection: f32,
) -> [f32; 3] {
    let radius = (x * x + y * y).sqrt();
    let axial = y.abs();
    let density = match mode {
        0 => {
            let keyhole = cubic((cavity - 0.66) / 0.17);
            if keyhole == 1.0 {
                return cloud_keyhole([x, y], cavity, width);
            }
            let core = 1.0 - cubic(radius / (0.36 + 0.44 * cavity));
            let diffuse = 0.54 * cloud_fill(x, y, 0.82 + width * 0.36) * (0.78 + 0.22 * core)
                + 0.31 * cloud_fill(x + 0.33, y - 0.15, 0.43 + width)
                + 0.21 * cloud_fill(x - 0.28, y + 0.24, 0.36 + width);
            if keyhole == 0.0 {
                return cloud_diffuse(diffuse);
            }
            let direct = cloud_diffuse(diffuse);
            let reflected = cloud_keyhole([x, y], cavity, width);
            return std::array::from_fn(|i| mix(direct[i], reflected[i], keyhole));
        }
        1 => return cloud_arc(radius, 0.44 + 0.40 * cavity, width, sectors[0]),
        2 => {
            let outer = 0.49 + 0.40 * cavity;
            let width = (0.61 * width).min(0.083);
            let front = cloud_arc(radius, outer, width, sectors[0]);
            let middle = cloud_arc(
                (x + 0.091).hypot(y - 0.060),
                outer * 0.67,
                width * 0.89,
                sectors[1],
            );
            let inner = cloud_arc(
                (x - 0.045).hypot(y + 0.108),
                outer * 0.39,
                width * 0.81,
                sectors[2],
            );
            return std::array::from_fn(|i| 0.74 * front[i] + 0.66 * middle[i] + 0.51 * inner[i]);
        }
        3 => return cloud_lobes(x, y, cavity, width),
        4 => {
            let primary = cloud_lobes(x, y, cavity, width);
            let secondary = cloud_lobes(0.50 * x - 0.866 * y, 0.866 * x + 0.50 * y, cavity, width);
            return std::array::from_fn(|i| 0.83 * primary[i] + 0.49 * secondary[i]);
        }
        5 => {
            let major_radius = 0.22 + 0.48 * cavity + 0.14 * sectors[0];
            cloud_fill(radius - major_radius, 0.0, width * 1.25) * cloud_arc_weight(sectors[0])
        }
        6 => {
            let wall = cloud_shell(x.abs(), 0.23 + cavity * 0.24 + 0.15 * y * y, width);
            wall * (1.0 - cubic((axial - 0.58) / 0.30))
                * (0.68 + 0.32 * cloud_fill(axial - 0.57, 0.0, 0.21))
        }
        7 => {
            let curvature = 1.06 + 0.95 * cavity;
            let front = 0.28 + 0.28 * cavity - curvature * x * x;
            let normal = (1.0 + 4.0 * curvature * curvature * x * x).sqrt();
            let fade = cubic((y + 0.88) / 0.58) * (1.0 - cubic((x * x - 0.24) / 0.51));
            return cloud_shock((y - front) / normal, width, fade);
        }
        8 => {
            if reflection == 1.0 {
                return cloud_reflection([x, y], width);
            }
            let filament_width = 0.023 + width * 0.40;
            let spread = 0.12 + 0.28 * cavity;
            let fade = 1.0 - cubic((axial - 0.53) / 0.37);
            let thread = |offset, bend, weight| {
                cloud_shock(
                    x - offset - 0.34 * y - bend * y * y,
                    filament_width,
                    fade * weight,
                )
            };
            let leading = thread(-spread, 0.38, 0.74);
            let middle = thread(0.0, -0.32, 0.92);
            let trailing = thread(spread, -0.41, 0.69);
            let shock = std::array::from_fn(|i| leading[i] + middle[i] + trailing[i]);
            if reflection == 0.0 {
                return shock;
            }
            let scattered = cloud_reflection([x, y], width);
            return std::array::from_fn(|i| mix(shock[i], scattered[i], reflection));
        }
        9 => {
            let separation = 0.21 + cavity * 0.17;
            let leading = cloud_pillar(x, y, -separation, 0.61, width);
            let middle = cloud_pillar(x, y, 0.0, 0.39, width);
            let trailing = cloud_pillar(x, y, separation, 0.22, width);
            let roots = cloud_fill(x, 2.1 * (y + 0.71), 0.72);
            let exposed = cubic((y + 0.84) / 0.24);
            let columns: [f32; 3] = std::array::from_fn(|i| {
                (leading[i] + 0.84 * middle[i] + 0.70 * trailing[i]) * exposed
            });
            return [
                columns[0] + 0.14 * roots,
                columns[1] + 0.16 * roots,
                columns[2] + 1.14 * roots,
            ];
        }
        10 => {
            let shift = x - (0.08 + 0.17 * cavity) * y * axial;
            let jet_width = 0.036 + width * 0.36 + axial * 0.052;
            let terminal = cloud_fill(axial - 0.71, 0.0, 0.071);
            let beam = (0.46 + 0.54 * cloud_fill(axial - 0.68, 0.0, 0.13))
                * (1.0 - cubic((axial - 0.77) / 0.18));
            beam * cloud_fill(shift, 0.0, jet_width)
                + 0.42 * terminal * cloud_fill(shift.abs() - jet_width * 0.74, 0.0, jet_width)
        }
        _ => {
            0.77 * cloud_fill(x, y, 0.38 + width * 0.6)
                + 0.27 * cloud_fill(x * 0.92, y, 0.62 + 0.31 * cavity)
        }
    };
    cloud_diffuse(density)
}

fn cloud_diffuse(density: f32) -> [f32; 3] {
    let luminous = density.min(1.0);
    [
        density * (0.27 + 0.73 * luminous),
        density * (0.91 - 0.53 * luminous),
        density,
    ]
}

fn cloud_keyhole([x, y]: [f32; 2], cavity: f32, width: f32) -> [f32; 3] {
    // The opening lacks both scattering dust and absorption. The adjoining
    // parts have different axes, giving the opening its irregular outline.
    // Intersect the reference sightline with the tilted mean dust sheet.
    let z = (0.07 - 0.388_322_8 * x - 0.435_97 * y) / 0.833_561_6;
    let u = 0.8192 * x - 0.5736 * z;
    let v = 0.9397 * y - 0.3420 * (0.5736 * x + 0.8192 * z);
    let radius = 0.15 + 0.36 * (cavity - 0.66);
    let upper_x = (u - 0.13 + 0.22 * (v - 0.09)) / radius;
    let upper_y = (v - 0.09) / (radius * 1.06);
    let lower_x = (u - 0.26 - 0.30 * (v + 0.12)) / (radius * 0.73);
    let lower_y = (v + 0.12) / (radius * 0.84);
    let upper = upper_x * upper_x + upper_y * upper_y;
    let lower = lower_x * lower_x + lower_y * lower_y;
    let overlap = (0.40 - (upper - lower).abs()).max(0.0);
    let distance = upper.min(lower) - 0.625 * overlap * overlap;
    let material = cubic((distance - 0.6084) / 0.646);
    let veil = cloud_fill(u + 0.07 - 0.15 * v, v * 0.79, 0.86 + 0.11 * width);
    let fold = cloud_fill(u + 0.34 + 0.25 * v, v - 0.17, 0.47 + 0.33 * width);
    let column = material * (0.77 * veil + 0.31 * fold);
    let light_x = u + 0.27;
    let light_y = v - 0.12;
    let light = 1.0 / (0.64 + 2.15 * (light_x * light_x + light_y * light_y));
    [
        0.79 * column * light,
        material * light * (0.41 * fold + 0.21 * veil),
        0.81 * column,
    ]
}

fn cloud_reflection([x, y]: [f32; 2], width: f32) -> [f32; 3] {
    // Broad, overlapping dust sheets with fine ridges aligned toward the
    // off-axis star. The projected column scatters most strongly on that side.
    let along = -0.75 * x + 0.66 * y;
    let across = 0.66 * x + 0.75 * y;
    let fold = across - 0.12 * along * along + 0.095 * along;
    let sheet = cloud_fill(fold + 0.07, 0.59 * (along + 0.08), 0.50 + width * 0.32);
    let shoulder = cloud_fill(fold - 0.19, 0.51 * (along - 0.15), 0.32 + width * 0.43);
    let ridge = cloud_fill(fold + 0.16 - 0.085 * along, 0.0, 0.045 + 0.74 * width);
    let column = 0.71 * sheet + 0.43 * shoulder;
    let dx = x + 0.69;
    let dy = y - 0.58;
    let light = 1.0 / (0.70 + 1.27 * (dx * dx + dy * dy));
    [
        light * column * (0.68 + 0.23 * ridge),
        light * (0.63 * shoulder + 0.38 * ridge * sheet),
        0.82 * column + 0.25 * ridge * sheet,
    ]
}

fn cloud_arc(offset: f32, radius: f32, width: f32, sector: f32) -> [f32; 3] {
    let warped_radius = (radius + 0.17 * sector).max(0.08);
    let width = width * (0.88 + 0.33 * sector);
    let impact = cloud_arc_weight(sector);
    // Narrow limb emission and the inward cooling sheet have different
    // sightline lengths and colors.
    let edge = cloud_shell(offset, warped_radius + 0.25 * width, width * 0.64);
    let cool = cloud_shell(
        offset,
        (warped_radius - 0.65 * width).max(0.07),
        width * 1.49,
    );
    [
        (0.92 * edge + 0.13 * cool) * impact,
        0.84 * cool * impact,
        0.63 * cool,
    ]
}

fn cloud_arc_weight(sector: f32) -> f32 {
    0.055 + 0.945 * cubic((sector + 0.16) / 0.50)
}

fn cloud_shock(normal: f32, width: f32, fade: f32) -> [f32; 3] {
    let heated = cloud_fill(normal, 0.0, width * 0.61);
    let cooling = cloud_fill(normal + width * 0.88, 0.0, width * 1.04);
    [
        (0.92 * heated + 0.12 * cooling) * fade,
        0.89 * cooling * fade,
        0.19 * cooling * fade,
    ]
}

fn cloud_lobes(x: f32, y: f32, cavity: f32, width: f32) -> [f32; 3] {
    let axial = y.abs();
    let span = 0.105 + axial * (0.71 - 0.28 * cavity) - 0.15 * axial * axial;
    let crosswind = x - y * (0.08 + 0.19 * axial);
    let wall = (crosswind.abs() - span) / (1.0 + axial * 0.43);
    let interior = cloud_fill(crosswind, 0.0, span * 1.04);
    let envelope = cubic((axial - 0.028) / 0.18) * (1.0 - cubic((axial - 0.62) / 0.30));
    let shell = cloud_fill(wall, 0.0, 0.054 + 0.56 * width);
    let off_axis = cloud_fill(
        crosswind - y * (0.54 - 0.30 * axial),
        0.0,
        0.031 + 0.50 * width,
    );
    let waist = cloud_fill(x, 2.9 * y, 0.29 + 0.50 * width);
    let opening = cubic((0.42 - crosswind * y) / 0.42);
    [
        envelope * (0.51 * shell * opening + 0.25 * interior),
        envelope * (0.70 * off_axis + 0.19 * shell + 0.12 * interior),
        2.30 * waist + 0.36 * interior * envelope,
    ]
}

fn cloud_pillar(x: f32, y: f32, center: f32, tip: f32, thickness: f32) -> [f32; 3] {
    let progress = ((y + 0.72) / (tip + 0.72)).clamp(0.0, 1.0);
    let width = (0.127 + thickness * 0.45) * (1.0 - 0.51 * progress);
    let x = x - center - (0.12 + 0.27 * center) * progress * progress;
    let top = tip - 0.51 * x * x / width;
    let head = y - top;
    let cap = cloud_fill(x, 0.0, width * 1.24) * cloud_fill(head, 0.0, 0.032 + 0.32 * thickness);
    let limb = cloud_fill(x - 0.78 * width, 0.0, width * 0.48);
    let core = cloud_fill(x, 0.0, width) * (1.0 - cubic((head + 0.10) / 0.120));
    let lit_side = limb * (0.25 + 0.75 * progress) * (1.0 - cubic((head + 0.07) / 0.126));
    let evaporating = cloud_fill(x - 0.22 * width, 0.0, width * 1.42)
        * cloud_fill(head - 0.05, 0.0, 0.066 + 0.33 * thickness);
    [
        0.59 * cap + 0.50 * lit_side + 0.09 * core,
        0.73 * evaporating + 0.23 * lit_side,
        2.6 * core,
    ]
}

fn cloud_fill(x: f32, y: f32, radius: f32) -> f32 {
    let ratio = (x * x + y * y) / (radius * radius);
    // The projected front dissolves over a density gradient.
    (1.0 - ratio).max(0.0).sqrt() * (1.0 - cubic((ratio - 0.49) / 0.51))
}

fn cloud_shell(offset: f32, radius: f32, width: f32) -> f32 {
    let outer = radius + width * 0.83;
    let inner = (radius - width * 0.79).max(0.0);
    let distance = offset * offset;
    let thickness = outer * outer - inner * inner;
    let column =
        (outer * outer - distance).max(0.0).sqrt() - (inner * inner - distance).max(0.0).sqrt();
    let taper = 1.0 - cubic((offset - radius + 0.20 * width) / width);
    column * taper / thickness.sqrt()
}

fn arm_count(subtype: u32, variant: u32) -> u32 {
    match (subtype, variant) {
        (1, _) => 2,
        (3, 0) => 1,
        (_, 1) => 3,
        (0 | 2, 2) => 4,
        _ => 2,
    }
}

/// Real and imaginary parts of the normalized disk coordinate raised to the
/// arm count. The central denominator tapers angular structure into the bulge.
fn spiral_harmonic([x, y]: [f32; 2], r2: f32, count: u32) -> [f32; 2] {
    let denominator = r2.max(0.06);
    let [real, imaginary] = [(x * x - y * y) / denominator, 2.0 * x * y / denominator];
    match count {
        1 => {
            let radius = denominator.sqrt();
            [x / radius, y / radius]
        }
        3 => {
            let radius = denominator.sqrt();
            [
                (real * x - imaginary * y) / radius,
                (imaginary * x + real * y) / radius,
            ]
        }
        4 => [real * real - imaginary * imaginary, 2.0 * real * imaginary],
        5..=8 => {
            let radius = denominator.sqrt();
            let [x, y] = [x / radius, y / radius];
            let mut harmonic = [real, imaginary];
            for _ in 3..=count {
                let [a, b] = harmonic;
                harmonic = [a * x - b * y, b * x + a * y];
            }
            harmonic
        }
        _ => [real, imaginary],
    }
}

// Interpolate the optical curves in software. The relative interpolation
// error stays below 0.004% within the table and falls below a display level
// well before the cutoff.
fn decay(table: &[f32; EXP_LIMIT + 1], exponent: f32) -> f32 {
    let scaled = exponent * EXP_STEPS;
    let index = scaled as usize;
    if index >= EXP_LIMIT {
        return 0.0;
    }
    mix(table[index], table[index + 1], scaled - index as f32)
}

fn cubic(value: f32) -> f32 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn value_noise([x, y]: [f32; 2], salt: u32) -> f32 {
    let ix = x.floor();
    let iy = y.floor();
    let u = cubic(x - ix);
    let v = cubic(y - iy);
    let ix = ix as i32;
    let iy = iy as i32;
    let top = mix(hash(ix, iy, salt), hash(ix + 1, iy, salt), u);
    let bottom = mix(hash(ix, iy + 1, salt), hash(ix + 1, iy + 1, salt), u);
    mix(top, bottom, v)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn hash(x: i32, y: i32, salt: u32) -> f32 {
    let mut bits =
        (x as u32).wrapping_mul(0x9e37_79b9) ^ (y as u32).wrapping_mul(0x85eb_ca6b) ^ salt;
    bits = (bits ^ (bits >> 16)).wrapping_mul(0x7feb_352d);
    bits = (bits ^ (bits >> 15)).wrapping_mul(0x846c_a68b);
    bits ^= bits >> 16;
    (bits >> 8) as f32 * (1.0 / 16_777_216.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_bar_emits_old_starlight_and_roots_two_arms_even_in_a_four_arm_disk() {
        let surface = (1 << 28) | 2;
        let colors = [[0.92, 0.25, 0.06], [0.02, 0.24, 0.94], [0.0; 3]];
        let shape = Shape {
            arms: 4,
            asymmetry: 0.36,
            ..pixshell_formation::Recipe::barred_spiral("rooted-bar", 1).shape
        };
        let palette = CompactPalette::decode(CompactPalette::encode(colors, &shape)).unwrap();
        let light = |point| sample(point, surface, 1.0, 10.0, decay_table(), Some(&palette));
        let along_bar = light([0.43, 0.0]);
        let across_bar = light([0.0, 0.43]);
        assert!(
            along_bar[0] > 3.0 * across_bar[0] && along_bar[0] > along_bar[2],
            "{along_bar:?} versus {across_bar:?}"
        );
        for side in [-1.0, 1.0] {
            let root = light([side * 0.65, side * 0.09]);
            let between = light([side * 0.09, side * 0.65]);
            assert!(root[2] > 1.35 * between[2], "{root:?} versus {between:?}");
        }
    }

    #[test]
    fn authored_ellipticals_have_a_smooth_concentration_and_globulars_a_finite_tidal_edge() {
        let elliptical = ELLIPTICAL_SURFACE | (12 << 17) | (26 << 22);
        let compact_cluster = GLOBULAR_SURFACE | (29 << 17) | (12 << 22);
        let old_disk = (elliptical & !7) | 1 | (2 << 28);
        let profile = |surface, radius: f32, minor| {
            sample([radius, 0.0], surface, 1.0, minor, decay_table(), None)[1]
        };
        for surface in [elliptical, compact_cluster] {
            let values =
                [0.0, 0.17, 0.35, 0.65, 1.0, 1.45, 2.0, 2.2].map(|r| profile(surface, r, 12.0));
            assert!(
                values.windows(2).all(|pair| pair[0] >= pair[1]),
                "{values:?}"
            );
            assert!(values[0] > 0.90 && values[4] < 0.14, "{values:?}");
            assert!(profile(surface, 1.0, 12.0) < profile(old_disk, 1.0, 12.0) * 0.70);
        }
        assert_eq!(profile(compact_cluster, 2.2, 12.0), 0.0);
        assert!(profile(elliptical, 2.2, 12.0) > 0.0);

        let broad = (elliptical & !(63 << 22)) | (58 << 22);
        assert!(profile(broad, 0.65, 12.0) > profile(elliptical, 0.65, 12.0));
        assert!(profile(elliptical, 0.65, 1.0) > profile(elliptical, 0.65, 12.0));
        let off_axis = sample([0.6, 0.8], elliptical, 1.0, 12.0, decay_table(), None)[1];
        assert!((off_axis - profile(elliptical, 1.0, 12.0)).abs() < 1e-6);
    }

    #[test]
    fn low_cavity_filaments_form_a_continuous_dust_sheet_lit_from_one_side() {
        let illuminated = cloud_reflection([-0.45, 0.38], 0.071);
        let far_side = cloud_reflection([0.45, -0.38], 0.071);
        assert!(illuminated[0] > 2.5 * far_side[0]);

        // Between the tracks of a high-cavity shock, the reflection profile
        // still carries light and dust across the face of the sheet.
        let point = [0.16, 0.0];
        let reflection = cloud_columns(point, 8, 0.18, 0.071, [0.0; 3], 1.0);
        let shock = cloud_columns(point, 8, 0.61, 0.071, [0.0; 3], 0.0);
        assert!(reflection[0] > 0.25 && reflection[2] > 0.45);
        assert_eq!(shock, [0.0; 3]);
    }

    #[test]
    fn high_cavity_diffuse_preserves_an_offset_clear_opening() {
        let columns = |point, cavity| cloud_columns(point, 0, cavity, 0.125, [0.0; 3], 0.0);
        let upper_hole = [0.133, 0.1125];
        let lower_hole = [0.303, -0.0705];
        let illuminated = columns([-0.237, 0.118], 0.86);
        assert_eq!(columns(upper_hole, 0.86), [0.0; 3]);
        assert_eq!(columns(lower_hole, 0.86), [0.0; 3]);
        assert!(illuminated[0] > 0.7 && illuminated[2] > 0.55);
        assert!(columns(upper_hole, 0.32)[0] > 0.15);
    }

    #[test]
    fn compact_shock_fronts_and_photoevaporating_pillars_have_separate_light_and_dust() {
        let front = cloud_shock(0.0, 0.1, 1.0);
        let downstream = cloud_shock(-0.088, 0.1, 1.0);
        assert!(front[0] > downstream[0] * 4.0 && downstream[1] > front[1] * 2.0);

        let deep_column = cloud_pillar(0.02, -0.24, 0.0, 0.55, 0.12);
        let lit_head = cloud_pillar(0.12, 0.55, 0.0, 0.55, 0.12);
        let evaporating = cloud_pillar(0.136, 0.60, 0.0, 0.55, 0.12);
        assert!(deep_column[2] > 2.0 && lit_head[2] < deep_column[2] * 0.12);
        assert!(lit_head[0] > deep_column[0] * 4.0);
        assert!(evaporating[1] > lit_head[1] && evaporating[2] < 0.01);

        let waist = cloud_lobes(0.0, 0.0, 0.58, 0.12);
        let outflow = cloud_lobes(0.313, 0.56, 0.58, 0.12);
        assert!(waist[2] > 2.0 && waist[0] == 0.0 && waist[1] == 0.0);
        assert!(outflow[1] > 0.60 && outflow[2] < 0.40);
    }

    #[test]
    fn compact_clouds_distinguish_twelve_silhouettes_and_preserve_emission() {
        let colors = [[0.88, 0.10, 0.06], [0.05, 0.20, 0.78], [0.0; 3]];
        let palette = CompactPalette::decode(CompactPalette::encode_cloud(colors, 0.30)).unwrap();
        let mut maps: Vec<Vec<f32>> = Vec::new();
        let table = decay_table();
        for &shape in CloudShape::ALL {
            let surface = cloud_surface(shape, 0.58, 0.12, 0.64, 24);
            let mut brightness = Vec::new();
            for iy in -24..=24 {
                for ix in -24..=24 {
                    let p = [ix as f32 * 0.088, iy as f32 * 0.088];
                    let color = sample(p, surface, 1.0, 15.0, table, Some(&palette));
                    brightness.push(color[0] + color[2]);
                }
            }
            assert!(brightness.iter().any(|&pixel| pixel > 0.09), "{shape:?}");
            for previous in &maps {
                let delta = brightness
                    .iter()
                    .zip(previous)
                    .map(|(a, b)| (a - b).abs())
                    .sum::<f32>();
                assert!(delta > 25.0, "{shape:?} differs by {delta}");
            }
            maps.push(brightness);
        }
        let torus = cloud_surface(CloudShape::Torus, 0.58, 0.12, 0.0, 25);
        let center = sample([0.0, 0.0], torus, 1.0, 10.0, table, Some(&palette));
        assert!(center[0] < 0.025 && center[2] < 0.025);
        let ridge = (0..72).map(|step| {
            let (sin, cos) = (step as f32 * std::f32::consts::TAU / 72.0).sin_cos();
            sample([cos, sin], torus, 1.0, 10.0, table, Some(&palette))
        });
        assert!(ridge.into_iter().any(|c| c[0] > 0.09 && c[2] > 0.055));
    }

    #[test]
    fn nested_shells_break_into_uneven_arcs_and_dissolve_at_distant_scale() {
        let palette = CompactPalette::decode(CompactPalette::encode_cloud(
            [[0.88, 0.30, 0.19], [0.20, 0.41, 0.70], [0.0; 3]],
            0.19,
        ))
        .unwrap();
        let material = cloud_surface(CloudShape::NestedShell, 0.59, 0.085, 0.91, 24);
        let table = decay_table();
        let sample_at =
            |location, minor| sample(location, material, 1.0, minor, table, Some(&palette))[0];
        let mut arcs = (0..96)
            .map(|step| {
                let (sin, cos) = (step as f32 * std::f32::consts::TAU / 96.0).sin_cos();
                (30..=44)
                    .map(|radius| {
                        let radius = radius as f32 * 0.042;
                        sample_at([radius * cos, radius * sin], 18.0)
                    })
                    .fold(0.0, f32::max)
            })
            .collect::<Vec<_>>();
        arcs.sort_by(f32::total_cmp);
        assert!(arcs[11] < arcs[84] * 0.28, "{arcs:?}");
        assert!(arcs[84] > 0.08, "{arcs:?}");
        let distant_center = sample_at([0.0, 0.0], 1.25);
        let distant_arc = sample_at([1.50, 0.0], 1.25);
        assert!(distant_center > 5.0 * distant_arc);
    }

    #[test]
    fn unresolved_spiral_envelope_keeps_population_colors_without_angular_detail() {
        let surface = SPIRAL_ENVELOPE_SURFACE | 32 << 22;
        let table = decay_table();
        let colors = [[0.88, 0.41, 0.10], [0.11, 0.60, 1.0], [0.48, 0.16, 0.33]];
        let mut shape = pixshell_formation::Recipe::spiral("spiral-envelope", 1).shape;
        let palette = CompactPalette::decode(CompactPalette::encode(colors, &shape)).unwrap();
        shape.arms = 7;
        shape.asymmetry = 0.82;
        shape.winding = Winding::VariablePitch;
        let other = CompactPalette::decode(CompactPalette::encode(colors, &shape)).unwrap();

        for detail in [0.0, 0.45, 1.0] {
            for radius in [0.19, 0.82, 1.49] {
                let expected = sample([radius, 0.0], surface, detail, 12.0, table, Some(&palette));
                let rotated = sample([0.0, -radius], surface, detail, 12.0, table, Some(&other));
                assert_eq!(expected, rotated);
                assert!(expected.into_iter().any(|channel| channel > 0.0));
            }
        }
        let center = sample([0.0, 0.0], surface, 1.0, 12.0, table, Some(&palette));
        let disk = sample([0.95, 0.0], surface, 1.0, 12.0, table, Some(&palette));
        assert!(center[0] > 3.0 * center[2]);
        assert!(disk[2] > disk[0]);
        assert_eq!(
            sample([2.31, 0.0], surface, 1.0, 12.0, table, Some(&palette)),
            [0.0; 3]
        );
    }

    #[test]
    fn authored_compact_disk_separates_population_colors_and_arm_geometry() {
        let surface = 0x20b0_c7a2;
        let table = decay_table();
        let colors = [
            [0.75, 0.21, 0.025],
            [0.025, 0.21, 0.75],
            [0.55, 0.012, 0.21],
        ];
        let shape = Shape {
            arms: 6,
            arm_width: 0.05,
            winding: Winding::Logarithmic,
            asymmetry: 0.0,
            ..pixshell_formation::Recipe::spiral("test-disk", 1).shape
        };
        let alternate_shape = Shape {
            arms: 8,
            arm_width: 0.09,
            ..shape
        };
        let irregular_shape = Shape {
            winding: Winding::VariablePitch,
            asymmetry: 0.88,
            ..shape
        };
        let palette = CompactPalette::decode(CompactPalette::encode(colors, &shape)).unwrap();
        let alternate =
            CompactPalette::decode(CompactPalette::encode(colors, &alternate_shape)).unwrap();
        let irregular =
            CompactPalette::decode(CompactPalette::encode(colors, &irregular_shape)).unwrap();
        let no_gas = CompactPalette::decode(CompactPalette::encode(
            [colors[0], colors[1], [0.0; 3]],
            &shape,
        ))
        .unwrap();
        let core = sample([0.0, 0.0], surface, 1.0, 9.0, table, Some(&palette));
        assert!(core[0] > 4.0 * core[2]);
        let ring = (0..72).map(|step| {
            let (sin, cos) = (step as f32 * std::f32::consts::TAU / 72.0).sin_cos();
            [1.2 * cos, 1.2 * sin]
        });
        let mut cool_arm = false;
        let mut colored_knot = false;
        let mut distinct_shape = false;
        let mut distinct_winding = false;
        for location in ring {
            let color = sample(location, surface, 1.0, 9.0, table, Some(&palette));
            let without_gas = sample(location, surface, 1.0, 9.0, table, Some(&no_gas));
            let another_shape = sample(location, surface, 1.0, 9.0, table, Some(&alternate));
            let irregular_color = sample(location, surface, 1.0, 9.0, table, Some(&irregular));
            cool_arm |= color[2] > color[0] * 1.25;
            colored_knot |= color[0] - without_gas[0] > 0.008;
            distinct_shape |= (color[2] - another_shape[2]).abs() > 0.008;
            distinct_winding |= (color[2] - irregular_color[2]).abs() > 0.008;
        }
        assert!(cool_arm && colored_knot && distinct_shape && distinct_winding);
    }

    #[test]
    fn a_resolved_disk_retains_a_sharp_core_and_seeded_internal_detail() {
        let surface = 0x67b0_c7a2;
        let table = decay_table();
        let core = sample([0.0, 0.0], surface, 1.0, 4.0, table, None);
        let inner = sample([0.36, 0.09], surface, 1.0, 4.0, table, None);
        let outer = sample([1.2, 0.6], surface, 1.0, 4.0, table, None);
        assert!(
            core[0] > inner[0] * 1.2 && inner[0] > outer[0] * 1.5,
            "{core:?} {inner:?} {outer:?}"
        );
        assert_ne!(
            outer,
            sample([1.2, 0.6], 0x2a60_b212, 1.0, 4.0, table, None)
        );
        assert_ne!(outer, sample([-1.2, 0.6], surface, 1.0, 4.0, table, None));
    }

    #[test]
    fn seeded_spirals_resolve_one_to_four_open_ridges() {
        let table = decay_table();
        for (subtype, variant, count) in [(3, 0, 1), (1, 1, 2), (0, 1, 3), (0, 2, 4)] {
            let surface = (variant << 30) | (subtype << 28) | 2;
            assert_eq!(arm_count(subtype, variant), count);
            for radius in [0.8, 1.65] {
                let winding = 1.0 - 0.13 * (count as f32 - 2.0).max(0.0);
                let angle = radius / (1.0 + 0.32 * radius) * 0.90 * winding;
                let brightness = |angle: f32| {
                    let (sine, cosine) = angle.sin_cos();
                    sample(
                        [radius * cosine, radius * sine],
                        surface,
                        1.0,
                        4.0,
                        table,
                        None,
                    )[1]
                };
                let spacing = std::f32::consts::TAU / count as f32;
                for arm in 0..count {
                    let location = angle + arm as f32 * spacing;
                    let ridge = brightness(location);
                    let lane = brightness(location + 0.5 * spacing);
                    assert!(
                        ridge > 1.85 * lane,
                        "{count} arms at {radius}: {ridge} {lane}"
                    );
                }
            }
        }
    }
}

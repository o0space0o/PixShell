use std::sync::LazyLock;

const EXP_STEPS: f32 = 64.0;
const EXP_LIMIT: usize = 18 * EXP_STEPS as usize;
static EXPONENTS: LazyLock<[f32; EXP_LIMIT + 1]> =
    LazyLock::new(|| std::array::from_fn(|i| (-(i as f32) / EXP_STEPS).exp()));

pub(crate) fn decay_table() -> &'static [f32; EXP_LIMIT + 1] {
    LazyLock::force(&EXPONENTS)
}

/// Evaluates the intrinsic light in a resolved galaxy at a normalized disk
/// position. The Direct3D shader evaluates the same profile at pixel centers.
pub(crate) fn sample(
    [x, y]: [f32; 2],
    surface: u32,
    detail: f32,
    minor: f32,
    table: &[f32; EXP_LIMIT + 1],
) -> [f32; 3] {
    let r2 = x * x + y * y;
    if r2 >= 9.0 && detail == 1.0 {
        return [0.0; 3];
    }
    let r = r2.sqrt();
    let base = if detail == 1.0 {
        0.0
    } else {
        decay(table, 0.5 * r2) * (1.0 - detail)
    };
    let morphology = surface & 7;
    let subtype = (surface >> 28) & 3;
    let concentration = 10.0 + ((surface >> 22) & 63) as f32 * (11.0 / 64.0);
    let core_radius = if matches!(morphology, 2 | 4) && subtype == 1 {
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
            let count = arm_count(subtype, surface >> 30);
            let winding = count as f32 * (1.0 - 0.13 * (count as f32 - 2.0).max(0.0));
            let bend = r / (1.0 + 0.32 * r) * twist * winding;
            let (sine, cosine) = (phase + hand * bend).sin_cos();
            let [real, imaginary] = spiral_harmonic([x, y], r2, count);
            // Tight ridges transition to a smoother disk as their projection
            // falls below the pixel footprint.
            let resolution = if count > 2 {
                0.55 + 0.45 * cubic((minor - count as f32 * 0.36) / 1.20)
            } else {
                1.0
            };
            let angular = (real * cosine + imaginary * sine) * resolution;
            let across_arm = (imaginary * cosine - real * sine) * resolution;
            let ridge = (0.50 + 0.50 * angular).max(0.0);
            let ridge = ridge * ridge * ridge;
            let pattern = match subtype {
                0 | 1 => 1.0,
                2 => 0.33 + 1.54 * coarse * coarse + fine_weight * (fine - 0.5),
                _ => 0.43 + 0.78 * cubic(0.52 + x * 0.74 * hand),
            };
            let arms = cubic(r * 1.8) * ridge * skew * pattern;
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
    let galaxy = [
        nucleus * bulge * 1.08 + body * 0.90 + knots * 0.16,
        nucleus * bulge + body * 0.97 + knots * 0.09,
        nucleus * bulge * 0.86 + body * 1.11 + knots * 0.24,
    ];
    galaxy.map(|channel| base + channel * detail)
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
    fn a_resolved_disk_retains_a_sharp_core_and_seeded_internal_detail() {
        let surface = 0x67b0_c7a2;
        let table = decay_table();
        let core = sample([0.0, 0.0], surface, 1.0, 4.0, table);
        let inner = sample([0.36, 0.09], surface, 1.0, 4.0, table);
        let outer = sample([1.2, 0.6], surface, 1.0, 4.0, table);
        assert!(
            core[0] > inner[0] * 1.2 && inner[0] > outer[0] * 1.5,
            "{core:?} {inner:?} {outer:?}"
        );
        assert_ne!(outer, sample([1.2, 0.6], 0x2a60_b212, 1.0, 4.0, table));
        assert_ne!(outer, sample([-1.2, 0.6], surface, 1.0, 4.0, table));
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
                    sample([radius * cosine, radius * sine], surface, 1.0, 4.0, table)[1]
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

const SUPPORT: f32 = 3.0;
const RAY_STEPS: u32 = 14;
const DUST_EXTINCTION: [f32; 3] = [0.73, 1.0, 1.29];

/// Relative minor radius of the projected ellipsoid. Inclination is the sine
/// of the angle between the disk normal and the line of sight.
pub(crate) fn projected_minor(surface: u32, inclination: f32) -> f32 {
    let vertical = thickness(surface);
    let sine_squared = inclination * inclination;
    (1.0 - sine_squared * (1.0 - vertical * vertical)).sqrt()
}

/// Trace the pixel through an inclined volume. The two image coordinates are
/// expressed in projected major and minor radii.
pub(crate) fn sample(
    [x, y]: [f32; 2],
    surface: u32,
    inclination: f32,
    minor_pixels: f32,
) -> [f32; 4] {
    let remaining = SUPPORT * SUPPORT - x * x - y * y;
    if remaining <= 0.0 {
        return [0.0; 4];
    }

    let vertical = thickness(surface);
    let sine = inclination.clamp(0.0, 1.0);
    let cosine = (1.0 - sine * sine).sqrt();
    let screen_y = y * projected_minor(surface, sine);
    let inverse_vertical = vertical.recip();
    let inverse_square = inverse_vertical * inverse_vertical;
    let quadratic = sine * sine + cosine * cosine * inverse_square;
    let linear = screen_y * sine * cosine * (1.0 - inverse_square);
    let center = -linear / quadratic;
    let half_ray = (remaining / quadratic).sqrt();
    let step = (2.0 / RAY_STEPS as f32) * half_ray;
    let first = center - half_ray + 0.5 * step;
    let morphology = surface & 7;
    let subtype = (surface >> 28) & 3;
    let phase = ((surface >> 3) & 255) as f32 * (std::f32::consts::TAU / 256.0);
    let pitch = 0.80 + ((surface >> 11) & 31) as f32 * (0.90 / 32.0);
    let hand = if surface & 0x10000 == 0 { 1.0 } else { -1.0 };
    let count = arm_count(subtype, surface >> 30);
    let spiral_axis = if morphology == 2 {
        let orientation =
            (surface.wrapping_mul(0x9e37_79b9) >> 24) as f32 * (std::f32::consts::TAU / 256.0);
        let (sine, cosine) = orientation.sin_cos();
        [cosine, sine]
    } else {
        [1.0, 0.0]
    };
    let concentration = 5.2 + ((surface >> 22) & 63) as f32 * (4.0 / 64.0);
    let dust_amount = 3.8 + ((surface >> 17) & 31) as f32 * (2.1 / 32.0);
    let luminosity_step = step * (0.67 * inverse_vertical);
    let fine_weight = ease((minor_pixels - 7.0) / 17.0);
    let mut transmission = [1.0; 3];
    let mut light = [0.0; 3];

    for index in 0..RAY_STEPS {
        let t = first + index as f32 * step;
        let disk_y = screen_y * cosine + t * sine;
        let disk_z = (-screen_y * sine + t * cosine) * inverse_vertical;
        let r2 = x * x + disk_y * disk_y;
        let r = r2.sqrt();
        let z2 = disk_z * disk_z;
        let density = noise([6.2 * x, 6.2 * disk_y, 3.8 * disk_z], surface ^ 0x98b1_483d);
        let fine = if fine_weight > 0.0 && morphology != 1 {
            noise(
                [
                    12.8 * x - 7.1 * disk_y + 2.8 * disk_z + 1.8 * density,
                    7.1 * x + 12.8 * disk_y - 3.9 * disk_z + 0.7 * density,
                    7.1 * disk_z + 0.99 * disk_y,
                ],
                surface ^ 0x4bdd_bf5d,
            )
        } else {
            0.5
        };
        let patch_coarse = ease((density - 0.43) / 0.39);
        let patch_fine = ease((0.42 * density + 0.66 * fine - 0.40) / 0.42);
        let patch = mix(patch_coarse, patch_fine, 0.84 * fine_weight);
        let rim = ease((SUPPORT - r) / 0.75);
        let disk = (-1.28 * r - 1.8 * z2 / (0.60 + 0.18 * r).powi(2)).exp()
            * rim
            * (0.76 + 0.48 * density);
        let core_radius = if (morphology == 2 || morphology == 4) && subtype == 1 {
            0.43 * x * x + 1.25 * disk_y * disk_y
        } else {
            r2
        };
        let bulge = (-concentration * core_radius - 3.7 * z2).exp();
        let (old, young, knots, lanes) = match morphology {
            1 => {
                let spheroid = (-1.9 * (r2 + 0.72 * z2).sqrt()).exp() * rim;
                (
                    0.68 * bulge + 0.58 * spheroid,
                    0.14 * disk,
                    0.08 * patch * disk,
                    0.10,
                )
            }
            2 => {
                let angle = if r2 > 1e-8 { disk_y.atan2(x) } else { 0.0 };
                let winding = count * pitch * r / (1.0 + 0.32 * r);
                let direction = [x, disk_y].map(|component| component / r.max(0.0001));
                let along = direction[0] * spiral_axis[0] + direction[1] * spiral_axis[1];
                let across = direction[1] * spiral_axis[0] - direction[0] * spiral_axis[1];
                let harmonic = 2.0 * along * across;
                let bend = (0.82 * across + 0.37 * harmonic) * r / (1.0 + 0.40 * r);
                let wave = count * angle - phase - hand * (winding + 0.43 * disk_z)
                    + bend
                    + 0.30 * fine_weight * (density - 0.5);
                let ridge_floor = 0.26 + 0.20 * along - 0.10 * harmonic;
                let ridge = ease((wave.cos() - ridge_floor) / (1.0 - ridge_floor));
                let branch = ease(((wave - hand * (0.57 + 0.10 * r)).cos() - 0.76) / 0.24);
                let arm_end = ease((2.48 + 0.74 * along + 0.30 * harmonic - r) / 0.55);
                let radial_arm = ease(r * 1.7) * arm_end;
                let arms = (ridge * ridge + 0.43 * branch * fine_weight * patch)
                    * radial_arm
                    * (0.86 + 0.34 * along + 0.13 * harmonic)
                    * (0.76 + 0.24 * hand * x.clamp(-1.0, 1.0));
                let arm_gas = ease(ridge + branch * fine_weight) * radial_arm;
                // The offset follows the inner edge of the arm. Keep the
                // dark lane strong while leaving the inter-arm disk clear.
                let lane = ease(((wave + hand * 0.59).cos() - 0.74) / 0.26);
                (
                    0.78 * bulge + disk * (0.12 + 0.51 * arms),
                    disk * (0.055 * arm_gas + 1.02 * arms),
                    disk * (0.07 * arm_gas + 1.38 * arms) * patch,
                    1.34 * lane * ease(r * 2.1) * arm_end,
                )
            }
            3 => (
                0.60 * bulge + 0.39 * disk,
                disk * (0.20 + 0.24 * patch),
                disk * (0.24 + 1.02 * patch) * patch,
                0.34 + 0.43 * density,
            ),
            _ => (
                0.74 * bulge + 0.49 * disk,
                disk * (0.25 + 0.16 * patch),
                disk * patch * 0.49,
                0.74 + 0.51 * density,
            ),
        };
        let color_phase = 7.4 * x + 5.1 * disk_y + 3.3 * disk_z + phase;
        let color_wave = color_phase.sin();
        let warm = ease((color_wave + 0.25) / 0.85);
        let reddened = 0.65 + 0.35 * density;
        let dust_height = disk_z + (0.016 + 0.036 * fine_weight) * color_wave;
        let opacity =
            dust_amount * lanes * reddened * (-1.47 * r - 35.0 * dust_height.powi(2)).exp() * step;
        let cool = knots * (1.0 - warm);
        let rose = knots * warm;
        let emission = [
            1.31 * old + 0.30 * young + 0.16 * cool + 1.52 * rose,
            0.91 * old + 0.70 * young + 1.22 * cool + 0.36 * rose,
            0.56 * old + 1.33 * young + 1.73 * cool + 0.85 * rose,
        ];
        for channel in 0..3 {
            let attenuation = (-opacity * DUST_EXTINCTION[channel]).exp();
            // The geometric mean places emitted light at the sample's
            // midpoint while accumulating absorption from the full step.
            light[channel] +=
                transmission[channel] * attenuation.sqrt() * emission[channel] * luminosity_step;
            transmission[channel] *= attenuation;
        }
    }

    let brightness = light.iter().copied().fold(0.0, f32::max);
    let [red, green, blue] = light.map(|value| value / (1.0 + 0.42 * brightness));
    let remaining_light =
        0.2126 * transmission[0] + 0.7152 * transmission[1] + 0.0722 * transmission[2];
    [red, green, blue, (1.0 - remaining_light).clamp(0.0, 1.0)]
}

fn thickness(surface: u32) -> f32 {
    let variation = ((surface >> 30) as f32 + 0.5) * 0.25;
    match surface & 7 {
        1 => 0.60 + 0.22 * variation,
        2 => 0.18 + 0.09 * variation,
        3 => 0.29 + 0.14 * variation,
        _ => 0.14 + 0.07 * variation,
    }
}

fn arm_count(subtype: u32, variant: u32) -> f32 {
    match (subtype, variant) {
        (1, _) => 2.0,
        (3, 0) => 1.0,
        (_, 1) => 3.0,
        (0 | 2, 2) => 4.0,
        _ => 2.0,
    }
}

fn ease(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn noise(position: [f32; 3], salt: u32) -> f32 {
    let origin = position.map(f32::floor);
    let weight: [f32; 3] = std::array::from_fn(|i| ease(position[i] - origin[i]));
    let [x, y, z] = origin.map(|component| component as i32);
    let plane = |z| {
        let low = mix(hash(x, y, z, salt), hash(x + 1, y, z, salt), weight[0]);
        let high = mix(
            hash(x, y + 1, z, salt),
            hash(x + 1, y + 1, z, salt),
            weight[0],
        );
        mix(low, high, weight[1])
    };
    mix(plane(z), plane(z + 1), weight[2])
}

fn hash(x: i32, y: i32, z: i32, salt: u32) -> f32 {
    let mut bits = (x as u32).wrapping_mul(0x9e37_79b9)
        ^ (y as u32).wrapping_mul(0x85eb_ca6b)
        ^ (z as u32).wrapping_mul(0xc2b2_ae35)
        ^ salt;
    bits = (bits ^ (bits >> 16)).wrapping_mul(0x7feb_352d);
    bits = (bits ^ (bits >> 15)).wrapping_mul(0x846c_a68b);
    bits ^= bits >> 16;
    (bits >> 8) as f32 * (1.0 / 16_777_216.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rays_have_a_finite_projected_boundary_at_each_inclination() {
        for morphology in 1..=4 {
            let surface = 0x7d1a_9310 | morphology;
            assert_eq!(projected_minor(surface, 0.0), 1.0);
            assert!((projected_minor(surface, 1.0) - thickness(surface)).abs() < 1e-6);
            for inclination in [0.0, 0.6, 0.95, 1.0] {
                for point in [[3.0, 0.0], [0.0, -3.0], [2.4, 2.4]] {
                    assert_eq!(sample(point, surface, inclination, 32.0), [0.0; 4]);
                }
                for point in [[0.0, 0.0], [0.8, 0.2], [1.4, -0.5]] {
                    let color = sample(point, surface, inclination, 32.0);
                    assert!(
                        color[..3]
                            .iter()
                            .all(|value| value.is_finite() && *value > 0.0)
                    );
                    assert!((0.0..=1.0).contains(&color[3]));
                }
            }
        }
    }

    #[test]
    fn spiral_resolves_distinct_warm_and_cool_features_at_flyby_scales() {
        let surface = 0x7d1a_9312;
        for major in [17.0, 31.0, 42.0] {
            for inclination in [0.0, 0.72, 0.95] {
                let minor = major * projected_minor(surface, inclination);
                let mut blue = 0;
                let mut warm = 0;
                for y in -24..=24 {
                    for x in -24..=24 {
                        let point = [x as f32 * 0.10, y as f32 * 0.10];
                        let [r, g, b, _] = sample(point, surface, inclination, minor);
                        blue += usize::from(b > 0.015 && b > 1.28 * r);
                        warm += usize::from(r > 0.025 && r > 1.25 * g && r > 1.38 * b);
                    }
                }
                assert!(
                    blue > 60 && warm > 8,
                    "{major} {inclination}: {blue} {warm}"
                );
            }
        }
    }

    #[test]
    fn fine_structure_fades_in_only_when_resolved() {
        let surface = 0x6a2a_5313;
        let mut contrast = 0.0;
        for x in -20..=20 {
            let point = [x as f32 * 0.07, 0.23];
            let compact = sample(point, surface, 0.31, 4.0);
            assert_eq!(compact, sample(point, surface, 0.31, 7.0));
            let resolved = sample(point, surface, 0.31, 31.0);
            contrast += (compact[2] - resolved[2]).abs();
        }
        assert!(contrast > 0.03, "{contrast}");
    }

    #[test]
    fn spiral_dust_and_gas_follow_the_arms_and_leave_clear_gaps() {
        for surface in [2, 0x7d1a_9312, 0xa84b_1832, 0xea11_7c42] {
            let phase = ((surface >> 3) & 255) as f32 * (std::f32::consts::TAU / 256.0);
            let pitch = 0.80 + ((surface >> 11) & 31) as f32 * (0.90 / 32.0);
            let hand = if surface & 0x10000 == 0 { 1.0 } else { -1.0 };
            let count = arm_count((surface >> 28) & 3, surface >> 30);
            for radius in [0.7, 1.1] {
                let winding = count * pitch * radius / (1.0 + 0.32 * radius);
                let angle = (phase + hand * (winding - 0.59)) / count;
                let at = |angle: f32| [radius * angle.cos(), radius * angle.sin()];
                let gap_angle = angle + std::f32::consts::PI / count;
                for minor in [7.0, 40.0] {
                    let lane = (-8..=8)
                        .map(|step| {
                            sample(at(angle + step as f32 * 0.15 / count), surface, 0.0, minor)[3]
                        })
                        .fold(0.0, f32::max);
                    let [gap_red, _, gap_blue, gap_opacity] =
                        sample(at(gap_angle), surface, 0.0, minor);
                    assert!(
                        lane > 0.015 && gap_opacity < 0.0001,
                        "{surface:#x} at {radius}, {minor}px: lane {lane}, gap {gap_opacity}"
                    );
                    // The gap keeps the old-star spectrum. Gas emission
                    // would add a different ratio of red to blue light.
                    assert!(gap_red > 0.0 && (gap_red * 0.56 - gap_blue * 1.31).abs() < 1e-5);
                }
            }
        }
    }

    #[test]
    fn a_dust_lane_occludes_light_behind_the_volume() {
        let surface = 0x7d1a_9314;
        let opaque_lane = sample([0.75, 0.0], surface, 1.0, 20.0)[3];
        let above_disk = sample([0.75, 0.48], surface, 1.0, 20.0)[3];
        let face_on = sample([0.75, 0.0], surface, 0.0, 32.0)[3];
        assert!(opaque_lane > 0.8);
        assert!(
            opaque_lane - above_disk > 0.40,
            "{opaque_lane} {above_disk}"
        );
        assert!(opaque_lane - face_on > 0.35, "{opaque_lane} {face_on}");
    }
}

use std::f64::consts::TAU;

use crate::astronomy::Random;
use crate::camera::{View, cross, dot};
use crate::formation::surface_code;
use crate::motion::Motion;
use crate::render::{ProjectedStar, volume_basis};

const PIXEL_SIGMA: f64 = 0.47;
const SURVEY_FOCAL: f64 = 935.307_436;
const BODY_SHOULDER: f64 = 4.5;
const MAX_PROJECTED_BODY: f64 = 16.0;
const MAX_EXPORTED_BODY: f64 = 6.4;
const MAX_GALAXY_RADIUS: f64 = 60_000_000.0;
const MIN_ORBIT_RADIUS_FACTOR: f64 = 1.3;
const MAX_ORBIT_RADIUS_FACTOR: f64 = 2.9;
pub(crate) const MAX_ORBIT_DISPLACEMENT: f64 = 2.0 * MAX_ORBIT_RADIUS_FACTOR * MAX_GALAXY_RADIUS;
pub(crate) const PROFILE_MARGIN: f64 = 56.0;

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(u32)]
enum Form {
    Elliptical = 1,
    Spiral,
    Irregular,
    EdgeOn,
}

/// A compact galaxy with a fixed orbit seed and finite light profile.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GalaxyProfile {
    pub(crate) radius: f64,
    axis: [f32; 3],
    light: [f32; 3],
    form: Form,
    asymmetry: f32,
    surface: u32,
}

pub(crate) struct SurfaceEmitter {
    pub(crate) position: [f64; 3],
    pub(crate) axis: [f64; 3],
    pub(crate) color: [f32; 3],
    pub(crate) sigma: [f64; 2],
    pub(crate) surface: u32,
    pub(crate) detail: f32,
}

impl GalaxyProfile {
    pub(crate) fn new(
        distance: f64,
        axis: [f64; 3],
        strength: f64,
        random: &mut Random,
        seed: u64,
        identity: u32,
    ) -> Self {
        // Most catalogue objects are only just resolved. The independent
        // bright and large tails leave room for nearby, readable structures.
        let apparent_size = 0.30 + 2.55 * random.unit().powi(3) + 6.0 * random.unit().powi(15);
        let radius = (apparent_size * distance / SURVEY_FOCAL).clamp(24_000.0, MAX_GALAXY_RADIUS);
        let form = match random.unit() {
            form if form < 0.31 => Form::Elliptical,
            form if form < 0.50 => Form::Spiral,
            form if form < 0.73 => Form::Irregular,
            _ => Form::EdgeOn,
        };
        let tone = random.unit() as f32;
        let prominence = 1.0 + 0.88 * (apparent_size - 1.10).max(0.0);
        let signal =
            prominence * (0.057 + 1.60 * random.unit().powi(2) + 5.80 * random.unit().powi(15));
        let asymmetry = (2.0 * random.unit() - 1.0) as f32;
        let surface = surface_code(seed, identity, form as u32);
        let tint = galaxy_tint(form, tone, surface);
        Self {
            radius,
            axis: axis.map(|axis| axis as f32),
            light: tint.map(|channel| channel * (strength * signal) as f32),
            form,
            asymmetry,
            surface,
        }
    }

    pub(crate) fn motion_padding(&self) -> f64 {
        2.0 * self.orbit_radius()
    }

    pub(crate) fn motion_offset(&self, motion: Motion) -> [f64; 3] {
        motion.orbit(self.surface ^ 0xc715_7bc9, self.orbit_radius())
    }

    fn orbit_radius(&self) -> f64 {
        let fraction = f64::from((self.surface.rotate_left(11) >> 24) & 255) / 255.0;
        self.radius
            * (MIN_ORBIT_RADIUS_FACTOR
                + fraction * (MAX_ORBIT_RADIUS_FACTOR - MIN_ORBIT_RADIUS_FACTOR))
    }

    pub(crate) fn project_at(
        &self,
        footprint: Footprint,
        camera: &View,
        [x, y, depth]: [f64; 3],
        light_gain: f64,
        particles: &mut Vec<ProjectedStar>,
        motion: Motion,
    ) {
        let offset = [x / depth, -y / depth];
        // Differentiate the perspective projection to preserve the body's
        // orientation near the edge of a wide field of view.
        let intrinsic_major = self.axis.map(f64::from);
        let spin = motion.spin(self.surface ^ 0x5c3a_9f17);
        let world_major = spin.apply(intrinsic_major);
        let axis_depth = dot(world_major, camera.forward);
        let major = [
            dot(world_major, camera.right) - offset[0] * axis_depth,
            -dot(world_major, camera.up) - offset[1] * axis_depth,
        ];
        let length = major[0].hypot(major[1]);
        let axis = if length > 1e-8 {
            major.map(|component| (component / length) as f32)
        } else {
            [1.0, 0.0]
        };
        let position = offset.map(|axis| axis * footprint.focal);
        let center = std::array::from_fn(|i| (position[i] + footprint.half[i]) as f32);
        let Some(mut particle) = self.footprint(footprint, light_gain, length) else {
            return;
        };
        particle.center = center;
        particle.depth = depth as f32;
        if particle.surface != 0 {
            particle.axis = axis;
        }
        let volume = particle.volume[0];
        if volume > 0.0 {
            let reference = if intrinsic_major[2].abs() < 0.86 {
                [0.0, 0.0, 1.0]
            } else {
                [0.0, 1.0, 0.0]
            };
            let tangent = cross(intrinsic_major, reference);
            let inverse_length = dot(tangent, tangent).sqrt().recip();
            let tangent = tangent.map(|value| value * inverse_length);
            let second = cross(intrinsic_major, tangent);
            let angle = TAU * f64::from((self.surface >> 3) & 255) / 256.0;
            let (sine, cosine) = angle.sin_cos();
            let normal = std::array::from_fn(|i| tangent[i] * cosine + second[i] * sine);
            let sight = std::array::from_fn(|i| {
                x * camera.right[i] + y * camera.up[i] + depth * camera.forward[i]
            });
            let (mut oriented, inclination) =
                volume_basis(world_major, spin.apply(normal), sight, camera);
            if axis[0] * oriented[0] + axis[1] * oriented[1] < 0.0 {
                oriented = oriented.map(|value| -value);
            }
            let direction = std::array::from_fn(|i| axis[i] + (oriented[i] - axis[i]) * volume);
            let inverse_width = f32::hypot(direction[0], direction[1]).recip();
            particle.axis = direction.map(|value| value * inverse_width);
            let minor = particle.radii[0]
                * crate::galaxy_volume::projected_minor(self.surface, inclination);
            particle.radii[1] += (minor - particle.radii[1]) * volume;
            particle.volume[1] = inclination;
        }
        let extent = particle.extent();
        if (0..2).all(|i| position[i].abs() <= footprint.half[i] + f64::from(extent[i])) {
            particles.push(particle);
        }
    }

    fn footprint(
        &self,
        footprint: Footprint,
        light_gain: f64,
        projected_axis: f64,
    ) -> Option<ProjectedStar> {
        let body = shoulder(footprint.body / footprint.scale) * footprint.scale;
        let detail = smoothstep((body - 0.66) / 1.28);
        let inclination = projected_axis.min(1.0);
        let intrinsic = f64::from(self.surface >> 24) / 255.0;
        let thickness = match self.form {
            Form::Elliptical => 0.53 + 0.13 * intrinsic - 0.23 * inclination,
            Form::Spiral => 0.45 + 0.17 * intrinsic - 0.25 * inclination,
            Form::Irregular => 0.49 + 0.19 * intrinsic - 0.20 * inclination,
            Form::EdgeOn => 0.36 + 0.12 * intrinsic - 0.28 * inclination,
        };
        let long = PIXEL_SIGMA.hypot(body * (0.28 + 0.52 * detail));
        let short = PIXEL_SIGMA.hypot(body * (0.28 + (thickness - 0.28) * detail));
        let intensity = (light_gain * footprint.scale.powi(2) * (1.0 + 1.2 * detail)
            / (TAU * long * short)) as f32;
        let peak = self.light.iter().copied().fold(0.0, f32::max) * intensity;
        let detect = smoothstep((f64::from(peak) - 0.00055) / 0.00145);
        if detect == 0.0 {
            return None;
        }
        // Give the disk room to resolve before allowing a galaxy nucleus to
        // reach full exposure. A tiny distant formation can stay faintly visible.
        let resolved_peak = (0.012 + 0.988 * smoothstep((body - 0.65) / 2.75)) as f32;
        let compression = resolved_peak / peak.max(resolved_peak);
        let exposure = intensity * compression * (detect * footprint.transmission) as f32;
        let color = self.light.map(|channel| (channel * exposure).min(1.0));
        let radii = [long as f32, short as f32];
        let mut particle = ProjectedStar::gaussian([0.0; 2], radii, color);
        if detail > 0.0 {
            particle.detail = detail as f32;
            particle.surface = self.surface;
            let volume = smoothstep((body / footprint.scale - 7.0) / 5.0) as f32;
            if volume > 0.0 {
                let inclination = inclination as f32;
                particle.volume = [volume, inclination, footprint.transmission as f32];
            }
        }
        Some(particle)
    }

    pub(crate) fn export_surface(
        &self,
        position: [f64; 3],
        distance: f64,
    ) -> Option<SurfaceEmitter> {
        let normal = position.map(|axis| axis / distance);
        let axis = self.axis.map(f64::from);
        let depth = dot(axis, normal);
        let major = std::array::from_fn(|i| axis[i] - depth * normal[i]);
        let length = dot(major, major).sqrt();
        let axis = if length > 1e-8 {
            major.map(|axis| axis / length)
        } else {
            let tangent = normal[0].hypot(normal[2]);
            if tangent > 1e-8 {
                [normal[2] / tangent, 0.0, -normal[0] / tangent]
            } else {
                [1.0, 0.0, 0.0]
            }
        };
        let focal = SURVEY_FOCAL * 2.0;
        let particle = self.footprint(
            Footprint {
                half: [1920.0, 1080.0],
                focal,
                scale: 2.0,
                body: self.radius * focal / distance,
                transmission: 1.0,
            },
            1.0,
            length,
        )?;
        Some(SurfaceEmitter {
            position,
            axis,
            color: particle.color,
            sigma: particle.radii.map(|radius| f64::from(radius) / focal),
            surface: self.surface,
            detail: particle.detail,
        })
    }

    pub(crate) fn export(
        &self,
        center: [f64; 3],
        distance: f64,
        mut visit: impl FnMut([f64; 3], [f32; 3], f64),
    ) {
        let normal = center.map(|axis| axis / distance);
        let axis = self.axis.map(f64::from);
        let along_normal = dot(axis, normal);
        let major = std::array::from_fn::<_, 3, _>(|i| axis[i] - along_normal * normal[i]);
        let minor = [
            major[1] * normal[2] - major[2] * normal[1],
            major[2] * normal[0] - major[0] * normal[2],
            major[0] * normal[1] - major[1] * normal[0],
        ];
        let body = (self.radius * SURVEY_FOCAL / distance).min(MAX_EXPORTED_BODY);
        let pixel_size = distance / SURVEY_FOCAL;
        self.visit(body, 1.0, |[along, across], sigma, color| {
            let position = std::array::from_fn(|i| {
                center[i] + pixel_size * (along * major[i] + across * minor[i])
            });
            visit(position, color, sigma.min(3.2) / SURVEY_FOCAL);
        });
    }

    fn visit(&self, body: f64, gain: f64, mut visit: impl FnMut([f64; 2], f64, [f32; 3])) {
        let resolved = smoothstep((body - 0.29) / 0.78);
        let bias = f64::from(self.asymmetry);
        let mut emit = |[along, across]: [f64; 2], width: f64, weight: f64, tint: [f32; 3]| {
            let sigma = (PIXEL_SIGMA * PIXEL_SIGMA + (body * width).powi(2)).sqrt();
            let intensity = (gain * weight / (TAU * sigma * sigma)) as f32;
            let color = std::array::from_fn(|i| self.light[i] * tint[i] * intensity);
            // Compress only saturated sources, with a shared scale to retain color.
            let peak = color.iter().copied().fold(0.0, f32::max);
            let detect = smoothstep((f64::from(peak) - 0.00055) / 0.00145) as f32;
            if detect == 0.0 {
                return;
            }
            visit(
                [body * along, body * across],
                sigma,
                color.map(|v| v * detect / peak.max(1.0)),
            );
        };

        let envelope = resolved
            * match self.form {
                Form::Elliptical => 0.43,
                Form::Spiral | Form::EdgeOn => 0.69,
                Form::Irregular => 0.61,
            };
        emit([0.0, 0.0], 0.31, 1.0 - envelope, [1.0, 0.98, 0.92]);
        if envelope == 0.0 {
            return;
        }

        let wing_tint = match self.form {
            Form::Elliptical => [0.91, 0.87, 0.82],
            Form::Spiral | Form::EdgeOn => [0.76, 0.90, 1.09],
            Form::Irregular => [0.98, 0.72, 1.09],
        };
        let extension = match self.form {
            Form::Elliptical => 0.34,
            Form::Spiral | Form::EdgeOn => 0.65,
            Form::Irregular => 0.57,
        };
        let kink = if self.form == Form::Irregular {
            0.22 * bias
        } else {
            0.06 * bias
        };
        for side in [-1.0, 1.0] {
            let share = envelope * (0.50 + 0.19 * bias * side);
            emit([extension * side, kink], 0.44, share * 0.68, wing_tint);
            emit(
                [(extension + 0.43) * side, (kink - 0.045) * side],
                0.28,
                share * 0.32,
                wing_tint,
            );
        }
    }

    #[cfg(test)]
    pub(crate) fn inclined_test_disk(radius: f64, axis: [f32; 3]) -> Self {
        Self {
            radius,
            axis,
            light: [0.001; 3],
            form: Form::Spiral,
            asymmetry: 0.0,
            surface: 0x7d1a_9312,
        }
    }
}

/// Keep full angular growth until the formation is resolved, then approach
/// the flyby limit with a continuous first derivative.
fn shoulder(body: f64) -> f64 {
    let excess = (body - BODY_SHOULDER).max(0.0);
    let width = MAX_PROJECTED_BODY - BODY_SHOULDER;
    body.min(BODY_SHOULDER) + width * (excess / (width + excess))
}

fn galaxy_tint(form: Form, tone: f32, surface: u32) -> [f32; 3] {
    let accent = ((surface >> 30) as f32 + 0.5) * 0.25;
    // Warm old populations, blue young stars, and occasional violet or
    // blue-green emission give distinct exposures within each morphology.
    let (from, to) = match tone {
        t if t < 0.095 => ([1.0, 0.23, 0.11], [1.0, 0.49, 0.22]),
        t if t < 0.26 || (form == Form::Elliptical && t < 0.64) => {
            ([1.0, 0.55, 0.22], [1.0, 0.89, 0.58])
        }
        t if t < 0.41 => ([0.75, 0.84, 1.0], [0.98, 0.94, 1.0]),
        t if t < 0.56 => ([0.25, 0.53, 1.0], [0.48, 0.77, 1.0]),
        t if t < 0.68 => ([0.19, 0.80, 1.0], [0.38, 1.0, 0.90]),
        t if t < 0.77 => ([0.59, 0.38, 1.0], [0.87, 0.64, 1.0]),
        t if t < 0.88 => ([1.0, 0.30, 0.54], [1.0, 0.64, 0.80]),
        _ => ([1.0, 0.80, 0.60], [1.0, 0.96, 0.85]),
    };
    let blend = (0.30 * tone + 0.70 * accent).clamp(0.0, 1.0);
    std::array::from_fn(|channel| from[channel] + blend * (to[channel] - from[channel]))
}

#[derive(Clone, Copy)]
pub(crate) struct Footprint {
    pub(crate) half: [f64; 2],
    pub(crate) focal: f64,
    pub(crate) scale: f64,
    pub(crate) body: f64,
    pub(crate) transmission: f64,
}

fn smoothstep(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_catalog_profiles_start_unchanged_and_have_distinct_bounded_orbits() {
        let mut random = Random(107);
        let first = GalaxyProfile::new(4.0e9, [1.0, 0.0, 0.0], 1.0, &mut random, 63, 180);
        let second = GalaxyProfile::new(4.0e9, [1.0, 0.0, 0.0], 1.0, &mut random, 63, 181);
        assert_eq!(first.motion_offset(Motion::new(0.0)), [0.0; 3]);
        let motion = Motion::new(11.0);
        assert_ne!(first.motion_offset(motion), second.motion_offset(motion));
        for seconds in 0..180 {
            let offset = first.motion_offset(Motion::new(f64::from(seconds)));
            assert!(dot(offset, offset).sqrt() <= first.motion_padding());
            assert!(first.motion_padding() <= MAX_ORBIT_DISPLACEMENT);
        }
    }

    #[test]
    fn gallery_colors_include_distinct_warm_and_cool_populations() {
        let brick = galaxy_tint(Form::Spiral, 0.05, 0);
        let ice = galaxy_tint(Form::Spiral, 0.50, 0);
        let aqua = galaxy_tint(Form::Irregular, 0.64, 0);
        let violet = galaxy_tint(Form::Irregular, 0.72, 0);
        let rose = galaxy_tint(Form::Spiral, 0.85, 0);
        assert!(brick[0] > brick[1] && brick[1] > brick[2]);
        assert!(ice[2] > ice[1] && ice[1] > ice[0]);
        assert!(aqua[1] > aqua[0] * 2.0 && aqua[2] > aqua[0] * 2.0);
        assert!(violet[2] > violet[0] && violet[0] > violet[1]);
        assert!(rose[0] > rose[2] && rose[2] > rose[1]);
        assert_ne!(aqua, galaxy_tint(Form::Irregular, 0.64, 3 << 30));
    }

    #[test]
    fn unresolved_sources_keep_a_single_core_and_disks_gain_open_streaks() {
        let profile = GalaxyProfile {
            radius: 40_000.0,
            axis: [1.0, 0.0, 0.0],
            light: [0.08; 3],
            form: Form::Spiral,
            asymmetry: 0.5,
            surface: 0x7d1a_9312,
        };
        let mut components = Vec::new();
        profile.visit(0.2, 1.0, |position, _, _| components.push(position));
        assert_eq!(components, [[0.0, 0.0]]);
        components.clear();
        profile.visit(2.0, 1.0, |position, _, _| components.push(position));
        assert_eq!(components.len(), 5);
        assert!(components.iter().any(|position| position[0] < -1.5));
        assert!(components.iter().any(|position| position[0] > 1.5));
        assert!(components.iter().all(|position| position[1].abs() < 0.2));
    }

    #[test]
    fn nearing_galaxies_expose_their_bodies_before_their_cores_can_flare() {
        use crate::render::SoftwareRaster;

        const SIZE: u32 = 96;
        let mut raster = SoftwareRaster::default();
        let mut pixels = vec![0; (SIZE * SIZE) as usize];
        let mut render = |particle: ProjectedStar, threshold: u32, outer_radius: u32| {
            raster.draw(SIZE, SIZE, &[particle], &mut pixels).unwrap();
            pixels
                .iter()
                .enumerate()
                .filter(|&(index, pixel)| {
                    let [x, y] = [index as u32 % SIZE, index as u32 / SIZE];
                    let radius_squared = x.abs_diff(SIZE / 2).pow(2) + y.abs_diff(SIZE / 2).pow(2);
                    radius_squared >= outer_radius.pow(2)
                        && [0, 8, 16]
                            .iter()
                            .any(|shift| (pixel >> shift) & 255 >= threshold)
                })
                .count()
        };
        let footprint = |body, transmission| Footprint {
            half: [48.0; 2],
            focal: SURVEY_FOCAL,
            scale: 1.0,
            body,
            transmission,
        };
        for form in [
            Form::Elliptical,
            Form::Spiral,
            Form::Irregular,
            Form::EdgeOn,
        ] {
            let profile = GalaxyProfile {
                radius: 400_000.0,
                axis: [1.0, 0.0, 0.0],
                light: [0.8, 0.43, 0.70],
                form,
                asymmetry: 0.5,
                surface: (0x7d1a_9310 & !7) | form as u32,
            };
            for inclination in [0.0, 0.5, 1.0] {
                let expose = |body, transmission| {
                    let mut particle = profile
                        .footprint(footprint(body, transmission), 100.0, inclination)
                        .unwrap();
                    particle.center = [48.5, 48.5];
                    if particle.volume[0] == 1.0 {
                        particle.radii[1] = particle.radii[0]
                            * crate::galaxy_volume::projected_minor(
                                particle.surface,
                                particle.volume[1],
                            );
                    }
                    particle
                };
                let unresolved = expose(0.3, 1.0);
                assert_eq!(unresolved.surface, 0);
                assert_eq!(render(unresolved, 32, 0), 0);
                let approaching = expose(4.0, 1.0);
                assert_eq!(approaching.detail, 1.0);
                assert!(render(approaching, 36, 3) > 4);
                let nearby = expose(80.0, 1.0);
                assert!(nearby.radii[0] > 10.0 && nearby.radii[0] < 13.0);
                assert!(
                    render(nearby, 36, 5) > 120,
                    "{form:?}, inclination {inclination}"
                );
                let dimmed = expose(80.0, 0.1);
                let dimmed_wings = render(dimmed, 12, 5);
                assert!(dimmed_wings > 40, "{form:?}, {inclination}: {dimmed_wings}");
            }
        }
    }

    #[test]
    fn flyby_size_grows_smoothly_into_its_cap() {
        let epsilon = 1e-4;
        let below = shoulder(BODY_SHOULDER - epsilon);
        let above = shoulder(BODY_SHOULDER + epsilon);
        assert!(((above - below) / (2.0 * epsilon) - 1.0).abs() < 1e-5);
        for body in [6.4, 20.0, 30.0, 100.0, 1e8] {
            let projected = shoulder(body);
            assert!(projected < MAX_PROJECTED_BODY);
            assert!(shoulder(body * 0.9) < projected);
        }
    }
}

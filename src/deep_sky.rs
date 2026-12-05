use std::f64::consts::{PI, TAU};
use std::ops::Range;

use crate::astronomy::{HALF_VERTICAL_FOV, Random};
use crate::camera::{Camera, dot};
use crate::encounter::Encounter;
use crate::formation::{surface_code, survey_identity};
use crate::galaxy_profile::{Footprint, GalaxyProfile, PROFILE_MARGIN, SurfaceEmitter};
use crate::motion::{Motion, Rotation};
use crate::render::{ProjectedStar, STAR_SUPPORT, volume_basis};

const FIELD_GALAXIES: usize = 620;
const GALAXY_GROUPS: usize = 23;
const NEAR_FIELD_GALAXIES: usize = 420;
const FAINT_FIELD_GALAXIES: usize = 1_900;
const FLOCCULENT_GALAXIES: usize = 12;
const BARRED_GALAXIES: usize = 24;
const INTERACTING_SYSTEMS: usize = 8;
const LENTICULAR_GALAXIES: usize = 28;
const GOLDEN_ANGLE: f64 = 2.399_963_229_728_653;
const MILLION_LIGHT_YEARS: f64 = 1_000_000.0;
const BILLION_LIGHT_YEARS: f64 = 1_000.0 * MILLION_LIGHT_YEARS;
const REFERENCE_DISTANCE: f64 = 48.0 * MILLION_LIGHT_YEARS;
const COMPACT_SIGMA: f64 = 0.45;
const SPIRAL_ARM_SAMPLES: usize = 42;
const NEAR_ORBIT_RADIUS: f64 = 0.56;
const NEAR_MOTION_ORDINAL: u32 = 1 << 26;
const OUTER_BOUNDARIES: [f64; 7] = [0.237, 0.78, 1.9, 3.8, 6.8, 10.1, 13.8];
const OUTER_VIEW_LIMIT: f64 = 19.0 * BILLION_LIGHT_YEARS;
const OUTER_FIELD_PER_VOLUME: [usize; 6] = [2_300, 3_800, 5_200, 8_100, 12_500, 18_800];
const OUTER_GROUPS_PER_VOLUME: usize = 12;
const OUTER_GROUP_MEMBERS: usize = 12;

#[derive(Debug)]
struct Galaxy {
    position: [f64; 3],
    scale: f64,
    motion_seed: u32,
    emitters: Range<usize>,
    texture: Range<usize>,
    emission: [f32; 3],
    compact_axes: [[f64; 3]; 2],
    material: u32,
    dust_lane: Option<DustLane>,
}

#[derive(Clone, Copy, Debug)]
struct Emitter {
    offset: [f64; 3],
    sigma: f64,
    emission: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
struct DustLane {
    normal: [f64; 3],
    radius: f64,
    half_height: f64,
    face_on_depth: f64,
}

impl DustLane {
    fn transmit(&self, source: [f64; 3], observer: [f64; 3], color: [f32; 3]) -> [f32; 3] {
        let ray: [f64; 3] = std::array::from_fn(|axis| observer[axis] - source[axis]);
        let scaled_ray = self.scale_to_unit_ellipsoid(ray);
        let ray_length = dot(scaled_ray, scaled_ray).sqrt();
        if ray_length == 0.0 {
            return color;
        }

        let origin = self.scale_to_unit_ellipsoid(source);
        let direction = scaled_ray.map(|component| component / ray_length);
        let closest = -dot(origin, direction);
        let perpendicular = std::array::from_fn(|axis| origin[axis] + closest * direction[axis]);
        let chord_squared = 1.0 - dot(perpendicular, perpendicular);
        if chord_squared <= 0.0 {
            return color;
        }
        let chord = chord_squared.sqrt();
        let from = (-closest).max(-chord);
        let to = (ray_length - closest).min(chord);
        if from >= to {
            return color;
        }

        // Integrate a density proportional to 1 - r² over the intercepted
        // chord. Its face-on central column is 4/3 times the half-height.
        let column = (to - from) * (chord_squared - (to * to + from * to + from * from) / 3.0);
        let world_units = dot(ray, ray).sqrt() / ray_length;
        let depth = self.face_on_depth * column.max(0.0) * world_units * 0.75 / self.half_height;
        const EXTINCTION: [f64; 3] = [0.74, 0.97, 1.18];
        std::array::from_fn(|channel| color[channel] * (-depth * EXTINCTION[channel]).exp() as f32)
    }

    fn scale_to_unit_ellipsoid(&self, offset: [f64; 3]) -> [f64; 3] {
        let height = dot(offset, self.normal);
        std::array::from_fn(|axis| {
            let vertical = self.normal[axis] * height;
            (offset[axis] - vertical) / self.radius + vertical / self.half_height
        })
    }
}

struct OuterGalaxy {
    position: [f64; 3],
    distance: f64,
    profile: GalaxyProfile,
}

impl OuterGalaxy {
    fn new(position: [f64; 3], random: &mut Random, seed: u64, ordinal: usize) -> Self {
        let distance = dot(position, position).sqrt();
        Self {
            position,
            distance,
            profile: GalaxyProfile::new(
                distance,
                direction(random),
                1.0,
                random,
                seed,
                survey_identity(ordinal as u32),
            ),
        }
    }
}

enum Population {
    Field,
    Group,
    NearField,
    FaintField,
}

#[derive(Clone, Copy)]
enum ResolvedForm {
    FlocculentSpiral,
    BarredSpiral,
    InteractingPair,
    Lenticular,
}

/// A fixed, synthetic galaxy catalog in three-dimensional light-year coordinates.
pub struct DeepSky {
    seed: u64,
    galaxies: Vec<Galaxy>,
    emitters: Vec<Emitter>,
    outer: Vec<OuterGalaxy>,
}

impl DeepSky {
    pub fn new(seed: u64) -> Self {
        let mut random = Random(0x71e0_9857_47c6_f8da ^ seed);
        let capacity = FIELD_GALAXIES
            + GALAXY_GROUPS * 32
            + NEAR_FIELD_GALAXIES
            + FAINT_FIELD_GALAXIES
            + FLOCCULENT_GALAXIES
            + BARRED_GALAXIES
            + INTERACTING_SYSTEMS
            + LENTICULAR_GALAXIES;
        let mut sky = Self {
            seed,
            galaxies: Vec::with_capacity(capacity),
            emitters: Vec::with_capacity(capacity * 44),
            outer: outer_catalog(seed),
        };

        for _ in 0..FIELD_GALAXIES {
            let distance = (12.0 + 225.0 * random.unit().powi(2)) * MILLION_LIGHT_YEARS;
            let position = direction(&mut random).map(|axis| axis * distance);
            sky.add_galaxy(position, Population::Field, &mut random);
        }

        for _ in 0..GALAXY_GROUPS {
            let distance = (17.0 + 151.0 * random.unit().powi(2)) * MILLION_LIGHT_YEARS;
            let center = direction(&mut random).map(|axis| axis * distance);
            let major_axis = direction(&mut random);
            let extent = distance * (0.025 + 0.085 * random.unit());
            let members = 16 + (random.unit() * 33.0) as usize;
            for _ in 0..members {
                let offset = direction(&mut random);
                let perpendicular = extent * (0.15 + 0.65 * random.unit().sqrt());
                let parallel = extent * (2.0 * random.unit() - 1.0);
                let position = std::array::from_fn(|axis| {
                    center[axis] + major_axis[axis] * parallel + offset[axis] * perpendicular
                });
                sky.add_galaxy(position, Population::Group, &mut random);
            }
        }
        // Nearby large galaxies are rare among the full catalog, but a
        // representative sample gives each hemisphere visible galaxy shapes.
        let mut near_random = Random(0x709a_4b63_e525_fb10 ^ seed.rotate_left(17));
        for _ in 0..NEAR_FIELD_GALAXIES {
            let distance = (17.0 + 54.0 * near_random.unit()) * MILLION_LIGHT_YEARS;
            let position = direction(&mut near_random).map(|axis| axis * distance);
            sky.add_galaxy(position, Population::NearField, &mut near_random);
        }
        // A deeper dispersed population fills empty sightlines between the
        // groups with faint, mostly unresolved galaxy cores.
        let mut faint_random = Random(0xb107_a652_935d_e740 ^ seed.rotate_left(32));
        for _ in 0..FAINT_FIELD_GALAXIES {
            let distance = (62.0 + 175.0 * faint_random.unit()) * MILLION_LIGHT_YEARS;
            let position = direction(&mut faint_random).map(|axis| axis * distance);
            sky.add_galaxy(position, Population::FaintField, &mut faint_random);
        }
        sky.add_resolved_galaxies(seed);
        sky
    }

    fn add_resolved_galaxies(&mut self, seed: u64) {
        let mut random = Random(0x8601_3d18_7d2a_c745 ^ seed.rotate_left(23));
        let populations = [
            (ResolvedForm::FlocculentSpiral, FLOCCULENT_GALAXIES),
            (ResolvedForm::BarredSpiral, BARRED_GALAXIES),
            (ResolvedForm::InteractingPair, INTERACTING_SYSTEMS),
            (ResolvedForm::Lenticular, LENTICULAR_GALAXIES),
        ];
        for (form, count) in populations {
            for _ in 0..count {
                let distance = (12.0 + 29.0 * random.unit().powi(2)) * MILLION_LIGHT_YEARS;
                let sightline = direction(&mut random);
                let position = sightline.map(|axis| axis * distance);
                let scale = 136_000.0 + 248_000.0 * random.unit().powf(1.7);
                let luminosity =
                    ((0.75 + 0.72 * random.unit()) * (scale / 119_000.0).powf(1.85)) as f32;
                let start = self.emitters.len();
                let orientation = if matches!(form, ResolvedForm::Lenticular) {
                    Orientation::inclined_disk(sightline, &mut random)
                } else {
                    Orientation::new(&mut random)
                };
                let dust_lane = matches!(form, ResolvedForm::Lenticular).then(|| DustLane {
                    normal: orientation.normal,
                    radius: (1.22 + 0.28 * random.unit()) * scale,
                    half_height: (0.023 + 0.020 * random.unit()) * scale,
                    face_on_depth: 0.34 + 0.58 * random.unit(),
                });
                let mut model = GalaxyModel {
                    scale,
                    luminosity,
                    orientation,
                    emitters: &mut self.emitters,
                };
                let flattening = match form {
                    ResolvedForm::FlocculentSpiral => model.flocculent_spiral(&mut random),
                    ResolvedForm::BarredSpiral => model.barred_spiral(&mut random),
                    ResolvedForm::InteractingPair => model.interacting_pair(&mut random),
                    ResolvedForm::Lenticular => model.lenticular(&mut random),
                };
                let compact_axes = model.compact_axes(flattening);
                let orientation = model.orientation;
                let emitters = start..self.emitters.len();
                let texture = self.add_texture(
                    emitters.clone(),
                    &orientation,
                    scale,
                    &mut Random(random.0 ^ 0x4711_d3e4_c6f2_2875),
                );
                let (family, subtype) = match form {
                    ResolvedForm::FlocculentSpiral => (2, 2),
                    ResolvedForm::BarredSpiral => (2, 1),
                    ResolvedForm::InteractingPair => (3, 1),
                    ResolvedForm::Lenticular => (4, 1),
                };
                let material = (self.near_material(family) & !(3 << 28)) | (subtype << 28);
                self.store_galaxy(
                    position,
                    scale,
                    emitters,
                    texture,
                    (compact_axes, material),
                    dust_lane,
                );
            }
        }
    }

    fn add_galaxy(&mut self, position: [f64; 3], population: Population, random: &mut Random) {
        let start = self.emitters.len();
        let radius_draw = random.unit().powi(2);
        let scale = match population {
            Population::NearField => 57_000.0 + 112_000.0 * radius_draw,
            Population::FaintField => 7_000.0 + 35_000.0 * radius_draw,
            _ => 13_000.0 + 95_000.0 * radius_draw + 56_000.0 * radius_draw.powi(3),
        };
        let luminosity =
            ((scale / 29_000.0).powf(1.3) * (0.28 + 1.64 * random.unit().powi(2))) as f32;
        let orientation = Orientation::new(random);
        let tint = stellar_tint(random.unit() as f32);
        let mut model = GalaxyModel {
            scale,
            luminosity,
            orientation,
            emitters: &mut self.emitters,
        };
        let form = random.unit();
        let (flattening, family) = match population {
            Population::FaintField if (0.28..0.62).contains(&form) => {
                (model.irregular(tint, random), 3)
            }
            Population::Group if form < 0.56 => (model.elliptical(tint, random), 1),
            _ if form < 0.33 => (model.elliptical(tint, random), 1),
            _ => (model.spiral(tint, random), 2),
        };
        let compact_axes = model.compact_axes(flattening);
        let material = self.near_material(family);
        self.store_galaxy(
            position,
            scale,
            start..self.emitters.len(),
            0..0,
            (compact_axes, material),
            None,
        );
    }

    fn store_galaxy(
        &mut self,
        position: [f64; 3],
        scale: f64,
        emitters: Range<usize>,
        texture: Range<usize>,
        (compact_axes, material): ([[f64; 3]; 2], u32),
        dust_lane: Option<DustLane>,
    ) {
        let emission = self.emitters[emitters.clone()]
            .iter()
            .fold([0.0; 3], |sum, emitter| {
                std::array::from_fn(|channel| sum[channel] + emitter.emission[channel])
            });
        let motion_seed = self.near_material(1);
        self.galaxies.push(Galaxy {
            position,
            scale,
            motion_seed,
            emitters,
            texture,
            emission,
            compact_axes,
            material,
            dust_lane,
        });
    }

    fn near_material(&self, family: u32) -> u32 {
        let identity = survey_identity(NEAR_MOTION_ORDINAL + self.galaxies.len() as u32);
        surface_code(self.seed, identity, family)
    }

    fn add_texture(
        &mut self,
        emitters: Range<usize>,
        orientation: &Orientation,
        scale: f64,
        random: &mut Random,
    ) -> Range<usize> {
        let start = self.emitters.len();
        let seed = random.0;
        let twist = TAU * random.unit();
        let mut source_light = [0.0; 3];
        let mut textured_light = [0.0; 3];
        for index in emitters {
            let emitter = self.emitters[index];
            for (sum, value) in source_light.iter_mut().zip(emitter.emission) {
                *sum += f64::from(value);
            }
            // Preserve a small luminous nucleus. The surface around it is
            // resolved into overlapping samples in the actual galaxy plane.
            if emitter.emission[0] > 0.045 && emitter.sigma < 0.067 * scale {
                for (sum, value) in textured_light.iter_mut().zip(emitter.emission) {
                    *sum += f64::from(value);
                }
                self.emitters.push(Emitter {
                    sigma: emitter.sigma * 0.51,
                    ..emitter
                });
                continue;
            }

            let origin = [
                dot(emitter.offset, orientation.right) / scale,
                dot(emitter.offset, orientation.up) / scale,
                dot(emitter.offset, orientation.normal) / scale,
            ];
            let width = emitter.sigma / scale;
            let diffuse = smooth_transition(width, 0.055, 0.13);
            let rotation = TAU * random.unit();
            for slot in 0_usize..13 {
                let layer = slot.div_ceil(6);
                let reach = (0.44 + 0.13 * diffuse) * width * layer as f64;
                let angle = rotation + TAU * slot as f64 / 6.0 + 0.47 * layer as f64;
                let (sine, cosine) = angle.sin_cos();
                let offset = [
                    reach * cosine,
                    reach * sine,
                    0.55 * reach * (angle * 2.0 + twist).sin(),
                ];
                let [x, y, z] = std::array::from_fn(|axis| origin[axis] + offset[axis]);
                let curl = surface_noise([5.0 * x - 3.2 * y, 4.7 * y + z], seed);
                let filament = surface_noise(
                    [
                        26.0 * x + 15.0 * y + 1.8 * curl,
                        17.0 * y - 10.0 * x + 4.0 * z,
                    ],
                    seed.rotate_left(21),
                );
                let fine = surface_noise(
                    [72.0 * x - 30.0 * y, 52.0 * y + 23.0 * x + 8.0 * z],
                    seed.rotate_left(47),
                );
                let opacity = smooth_transition(0.62 * filament + 0.38 * fine, -0.02, 0.78);
                let brightness = (1.0 + 0.26 * curl + 0.24 * fine) * (1.0 - 0.55 * opacity);
                let weight = [0.19, 0.082, 0.053][layer] * brightness as f32;
                let emission = std::array::from_fn(|channel| {
                    emitter.emission[channel]
                        * weight
                        * (1.0 - 0.09 * channel as f32 * opacity as f32)
                });
                for (sum, value) in textured_light.iter_mut().zip(emission) {
                    *sum += f64::from(value);
                }
                self.emitters.push(Emitter {
                    offset: orientation.transform([x * scale, y * scale, z * scale]),
                    sigma: emitter.sigma * (0.42 + 0.25 * diffuse + 0.045 * (1.0 - opacity)),
                    emission,
                });
            }
        }

        // Keep integrated light steady across the detail transition, while
        // retaining the dark texture at individual positions in the galaxy.
        let gain: [f32; 3] = std::array::from_fn(|channel| {
            (source_light[channel] / textured_light[channel].max(f64::MIN_POSITIVE)) as f32
        });
        for sample in &mut self.emitters[start..] {
            for (value, gain) in sample.emission.iter_mut().zip(gain) {
                *value *= gain;
            }
        }
        start..self.emitters.len()
    }

    #[cfg(test)]
    pub fn project(
        &self,
        camera: &Camera,
        width: u32,
        height: u32,
        particles: &mut Vec<ProjectedStar>,
    ) {
        self.project_at(camera, width, height, particles, Motion::default());
    }

    pub fn project_at(
        &self,
        camera: &Camera,
        width: u32,
        height: u32,
        particles: &mut Vec<ProjectedStar>,
        motion: Motion,
    ) {
        if width == 0 || height == 0 {
            return;
        }
        let center = [f64::from(width) * 0.5, f64::from(height) * 0.5];
        let focal = center[1] / HALF_VERTICAL_FOV.tan();
        let pixel_scale = (f64::from(height) / 1080.0).max(1.0);
        let projection = Projection {
            center,
            focal,
            radius_limit: 3.2 * pixel_scale,
        };
        let limits = center.map(|axis| (axis + PROFILE_MARGIN * pixel_scale) / focal);
        let flyby_radius_limit = 24.0 * pixel_scale;
        let resolved_limits = Projection {
            radius_limit: flyby_radius_limit,
            ..projection
        }
        .limits();
        let view = camera.view();
        let moving = !motion.is_static();

        for galaxy in &self.galaxies {
            let mut relative = view.relative_to_camera(galaxy.position);
            if moving {
                let offset = motion.orbit(galaxy.motion_seed, NEAR_ORBIT_RADIUS * galaxy.scale);
                for (coordinate, delta) in relative.iter_mut().zip(offset) {
                    *coordinate += delta;
                }
            }
            let projected = [
                dot(relative, view.right),
                dot(relative, view.up),
                dot(relative, view.forward),
            ];
            let encounter = Encounter::new(projected, galaxy.scale);
            let extent = galaxy.scale * 3.0 * encounter.scale;
            let far = encounter.center[2] + extent;
            if encounter.transmission == 0.0
                || far <= 0.0
                || encounter.center[0].abs() > far * resolved_limits[0] + extent
                || encounter.center[1].abs() > far * resolved_limits[1] + extent
            {
                continue;
            }

            let distance = encounter.distance(dot(relative, relative).sqrt());
            let angular_scale = focal * galaxy.scale / distance.max(1.0);
            let rotation = moving.then(|| motion.spin(galaxy.motion_seed));
            let volume = if galaxy.material != 0 && encounter.center[2] > 0.0 {
                smooth_transition(angular_scale / pixel_scale, 18.0, 34.0)
            } else {
                0.0
            };
            if volume > 0.0 {
                let screen = [
                    focal * encounter.center[0] / encounter.center[2],
                    -focal * encounter.center[1] / encounter.center[2],
                ];
                let [major, minor] = galaxy
                    .compact_axes
                    .map(|axis| rotation.map_or(axis, |rotation| rotation.apply(axis)));
                let normal = cross(major, minor);
                let major = major.map(|component| component * dot(major, major).sqrt().recip());
                let normal = normal.map(|component| component * dot(normal, normal).sqrt().recip());
                let (axis, inclination) = volume_basis(major, normal, relative, &view);
                let radius = 0.55 * angular_scale;
                let strongest = galaxy
                    .emission
                    .into_iter()
                    .fold(f32::MIN_POSITIVE, f32::max);
                let estimated_peak = peak(
                    flux(distance) * f64::from(strongest) * pixel_scale * pixel_scale,
                    radius,
                );
                let exposure = 0.34 + 0.95 * (estimated_peak / (estimated_peak + 0.16)).sqrt();
                let color = galaxy.emission.map(|light| {
                    light / strongest * exposure * (volume * encounter.transmission) as f32
                });
                let mut particle = ProjectedStar::volume(
                    std::array::from_fn(|axis| (center[axis] + screen[axis]) as f32),
                    radius as f32,
                    color,
                    axis,
                    galaxy.material,
                    1.0,
                    inclination,
                );
                particle.depth = encounter.center[2] as f32;
                particle.volume[2] = (volume * encounter.transmission) as f32;
                let margin = particle.extent();
                if (0..2).all(|axis| screen[axis].abs() <= center[axis] + f64::from(margin[axis])) {
                    particles.push(particle);
                }
            }
            if volume == 1.0 {
                continue;
            }
            let radius_limit = if galaxy.dust_lane.is_some() {
                12.0 * pixel_scale
            } else {
                projection.radius_limit
            };
            // Tight survey footprints can break a resolved arm into separate
            // points. Keep its emitter profiles overlapping on approach.
            let flyby = smooth_transition(angular_scale / pixel_scale, 16.0, 60.0);
            let projection = Projection {
                radius_limit: radius_limit + (flyby_radius_limit - radius_limit) * flyby,
                ..projection
            };
            self.sample_galaxy(
                galaxy,
                angular_scale,
                relative.map(|axis| -axis),
                rotation,
                |offset, smoothing, emission, weight| {
                    let offset = [
                        dot(offset, view.right),
                        dot(offset, view.up),
                        dot(offset, view.forward),
                    ];
                    let unbent = std::array::from_fn(|axis| projected[axis] + offset[axis]);
                    let position = std::array::from_fn(|axis| {
                        encounter.center[axis] + offset[axis] * encounter.scale
                    });
                    let distance = encounter.distance(dot(unbent, unbent).sqrt());
                    let sigma = particle_sigma(smoothing, distance, focal);
                    projection.emit(
                        (position, unbent[2]),
                        sigma,
                        emission,
                        flux(distance) * weight * encounter.transmission,
                        1.0 - volume as f32,
                        particles,
                    );
                },
            );
        }

        for galaxy in &self.outer {
            let mut relative = view.relative_to_camera(galaxy.position);
            if moving {
                let padding = galaxy.profile.motion_padding();
                let far = dot(relative, view.forward) + padding;
                // Cull the entire possible orbit only if it cannot reach
                // the distance limit or touch the camera's frustum.
                if far <= 0.0
                    || dot(relative, relative) >= (OUTER_VIEW_LIMIT + padding).powi(2)
                    || dot(relative, view.right).abs() > far * limits[0] + padding
                    || dot(relative, view.up).abs() > far * limits[1] + padding
                {
                    continue;
                }
                for (coordinate, delta) in relative
                    .iter_mut()
                    .zip(galaxy.profile.motion_offset(motion))
                {
                    *coordinate += delta;
                }
            }
            let physical_distance_squared = dot(relative, relative);
            if physical_distance_squared >= OUTER_VIEW_LIMIT * OUTER_VIEW_LIMIT {
                continue;
            }
            let depth = dot(relative, view.forward);
            if depth <= 0.0 {
                continue;
            }
            let x = dot(relative, view.right);
            let y = dot(relative, view.up);
            if x.abs() > depth * limits[0] || y.abs() > depth * limits[1] {
                continue;
            }
            let encounter = Encounter::new([x, y, depth], galaxy.profile.radius);
            if encounter.transmission == 0.0 {
                continue;
            }
            let physical_distance = physical_distance_squared.sqrt();
            let distance = encounter.distance(physical_distance);
            let horizon = 1.0
                - smooth_transition(
                    physical_distance,
                    OUTER_BOUNDARIES[6] * BILLION_LIGHT_YEARS,
                    OUTER_VIEW_LIMIT,
                );
            galaxy.profile.project_at(
                Footprint {
                    half: center,
                    focal,
                    scale: pixel_scale,
                    body: focal * galaxy.profile.radius / distance,
                    transmission: encounter.transmission * horizon,
                },
                &view,
                encounter.center,
                (galaxy.distance / distance).powi(2),
                particles,
                motion,
            );
        }
    }

    /// Visits the same world-space emitter catalog for procedural look development.
    pub(crate) fn visit_emitters(&self, mut visit: impl FnMut([f64; 3], [f32; 3], f64)) {
        self.visit_authored_emitters(1.0, &mut visit);
        for galaxy in &self.outer {
            galaxy
                .profile
                .export(galaxy.position, galaxy.distance, &mut visit);
        }
    }

    pub(crate) fn visit_surfaces(&self, mut visit: impl FnMut(SurfaceEmitter)) {
        for galaxy in &self.outer {
            if let Some(surface) = galaxy
                .profile
                .export_surface(galaxy.position, galaxy.distance)
            {
                visit(surface);
            }
        }
    }

    pub(crate) fn visit_authored_emitters(
        &self,
        scale: f64,
        mut visit: impl FnMut([f64; 3], [f32; 3], f64),
    ) {
        let focal = scale * 540.0 / HALF_VERTICAL_FOV.tan();
        for galaxy in &self.galaxies {
            let distance = dot(galaxy.position, galaxy.position).sqrt();
            let angular_scale = focal * galaxy.scale / distance;
            self.sample_galaxy(
                galaxy,
                angular_scale,
                galaxy.position.map(|axis| -axis),
                None,
                |offset, smoothing, emission, weight| {
                    let position = std::array::from_fn(|axis| galaxy.position[axis] + offset[axis]);
                    let distance = dot(position, position).sqrt();
                    let sigma = particle_sigma(smoothing, distance, focal);
                    let intensity = peak(flux(distance) * weight * scale.powi(2), sigma);
                    visit(
                        position,
                        emission.map(|channel| (channel * intensity).min(1.0)),
                        sigma / focal,
                    );
                },
            );
        }
    }

    #[cfg(test)]
    pub(crate) fn lenticular_target(&self) -> ([f64; 3], f64) {
        let galaxy = self
            .galaxies
            .iter()
            .find(|galaxy| galaxy.dust_lane.is_some())
            .expect("the catalog contains lenticular galaxies with a dust lane");
        (galaxy.position, galaxy.scale)
    }

    fn sample_galaxy(
        &self,
        galaxy: &Galaxy,
        angular_scale: f64,
        observer: [f64; 3],
        rotation: Option<Rotation>,
        mut sample: impl FnMut([f64; 3], f64, [f32; 3], f64),
    ) {
        let rotate = |offset| rotation.map_or(offset, |rotation| rotation.apply(offset));
        let detail = smooth_transition(angular_scale, 0.53, 1.18);
        let compact = 1.0 - detail;
        if compact > 0.0 {
            // Partially resolved objects are bright cores with four lower-flux
            // shoulders in their own planes. This exposes inclination before
            // an individual arm or knot is large enough to resolve.
            let shape = smooth_transition(angular_scale, 0.20, 0.68);
            let shoulder_weight = compact * shape * 0.1125;
            sample(
                [0.0; 3],
                galaxy.scale * (0.39 - 0.24 * shape),
                galaxy.emission,
                compact - 4.0 * shoulder_weight,
            );
            if shape > 0.0 {
                for axis in galaxy.compact_axes {
                    for offset in [axis, axis.map(|component| -component)] {
                        sample(
                            rotate(offset),
                            galaxy.scale * 0.30,
                            galaxy.emission,
                            shoulder_weight,
                        );
                    }
                }
            }
        }
        let texture = if galaxy.texture.is_empty() {
            0.0
        } else {
            // The broad profiles already describe smaller angular bodies;
            // their fine dust and filament samples need room to resolve.
            smooth_transition(angular_scale, 18.0, 44.0)
        };
        let dust_lane = galaxy.dust_lane.map(|mut lane| {
            lane.normal = rotate(lane.normal);
            lane
        });
        for (samples, weight) in [
            (galaxy.emitters.clone(), detail * (1.0 - texture)),
            (galaxy.texture.clone(), detail * texture),
        ] {
            if weight == 0.0 {
                continue;
            }
            for emitter in &self.emitters[samples] {
                let offset = rotate(emitter.offset);
                let emission = dust_lane.map_or(emitter.emission, |lane| {
                    lane.transmit(offset, observer, emitter.emission)
                });
                sample(offset, emitter.sigma, emission, weight);
            }
        }
    }
}

fn outer_catalog(seed: u64) -> Vec<OuterGalaxy> {
    let volume_count = OUTER_BOUNDARIES.len() - 1;
    let field_count: usize = OUTER_FIELD_PER_VOLUME.iter().sum();
    let grouped_count = volume_count * OUTER_GROUPS_PER_VOLUME * OUTER_GROUP_MEMBERS;
    let mut galaxies = Vec::with_capacity(field_count + grouped_count);
    let mut random = Random(0x413b_8c95_12df_38eb ^ seed.rotate_left(49));
    for (pair, field_count) in OUTER_BOUNDARIES.windows(2).zip(OUTER_FIELD_PER_VOLUME) {
        let [inner, outer] = [pair[0] * BILLION_LIGHT_YEARS, pair[1] * BILLION_LIGHT_YEARS];
        // Larger volumes need more objects to retain coverage when the
        // observer has already crossed the inner populations.
        for _ in 0..field_count {
            let distance = volume_distance(inner, outer, random.unit());
            galaxies.push(OuterGalaxy::new(
                direction(&mut random).map(|axis| axis * distance),
                &mut random,
                seed,
                galaxies.len(),
            ));
        }
        for _ in 0..OUTER_GROUPS_PER_VOLUME {
            let extent = (outer - inner) * (0.03 + 0.11 * random.unit());
            let distance = volume_distance(inner + extent, outer - extent, random.unit());
            let center = direction(&mut random).map(|axis| axis * distance);
            let major_axis = direction(&mut random);
            for _ in 0..OUTER_GROUP_MEMBERS {
                let offset = direction(&mut random);
                let width = 0.18 * extent * random.unit().cbrt();
                let length = 0.82 * extent * (2.0 * random.unit() - 1.0);
                let position = std::array::from_fn(|axis| {
                    center[axis] + major_axis[axis] * length + offset[axis] * width
                });
                galaxies.push(OuterGalaxy::new(
                    position,
                    &mut random,
                    seed,
                    galaxies.len(),
                ));
            }
        }
    }
    galaxies
}

fn volume_distance(inner: f64, outer: f64, fraction: f64) -> f64 {
    let inner_volume = (inner / outer).powi(3);
    outer * (inner_volume + (1.0 - inner_volume) * fraction).cbrt()
}

struct GalaxyModel<'a> {
    scale: f64,
    luminosity: f32,
    orientation: Orientation,
    emitters: &'a mut Vec<Emitter>,
}

impl GalaxyModel<'_> {
    fn elliptical(&mut self, tint: [f32; 3], random: &mut Random) -> f64 {
        self.add([0.0; 3], 0.10, tint, 0.33);
        let flattening = 0.63 + 0.32 * random.unit();
        for (samples, radius, sigma, weight) in [
            (6, 0.29, 0.17, 0.29),
            (10, 0.68, 0.24, 0.23),
            (12, 1.27, 0.33, 0.15),
        ] {
            let phase = TAU * random.unit();
            for index in 0..samples {
                let angle = phase + TAU * f64::from(index) / f64::from(samples);
                let (sine, cosine) = angle.sin_cos();
                let height = (2.0 * random.unit() - 1.0) * radius * 0.24;
                self.add(
                    [radius * cosine, radius * sine * flattening, height],
                    sigma,
                    tint,
                    weight / samples as f32,
                );
            }
        }
        flattening
    }

    fn spiral(&mut self, tint: [f32; 3], random: &mut Random) -> f64 {
        let nucleus = mix_color(tint, [1.0, 0.86, 0.65], 0.42);
        let disk_tint = mix_color([0.49, 0.78, 1.0], tint, 0.62);
        let arm_tint = mix_color(disk_tint, [0.38, 0.84, 1.0], 0.34);
        self.add([0.0; 3], 0.10, nucleus, 0.28);
        for (samples, radius, sigma, weight) in [(6, 0.30, 0.18, 0.14), (8, 0.72, 0.28, 0.15)] {
            let phase = TAU * random.unit();
            for index in 0..samples {
                let angle = phase + TAU * f64::from(index) / f64::from(samples);
                let (sine, cosine) = angle.sin_cos();
                self.add(
                    [radius * cosine, radius * sine, 0.0],
                    sigma,
                    disk_tint,
                    weight / samples as f32,
                );
            }
        }
        let phase = TAU * random.unit();
        let winding = (2.6 + 2.0 * random.unit()) * if random.unit() < 0.5 { -1.0 } else { 1.0 };
        const INNER: f64 = 0.31;
        const OUTER: f64 = 1.63;
        let ridge: [(f64, f64, f64); SPIRAL_ARM_SAMPLES] = std::array::from_fn(|index| {
            // Arc length on a logarithmic spiral is proportional to radius.
            // Uniform spacing in radius preserves overlap toward the arm tip.
            let fraction = (index as f64 + 0.5) / SPIRAL_ARM_SAMPLES as f64;
            let radius = INNER + (OUTER - INNER) * fraction;
            let log_radius = (radius / INNER).ln();
            let progress = log_radius / (OUTER / INNER).ln();
            (radius, log_radius, (1.2 - 0.4 * progress) / radius)
        });
        let ridge_gain = 0.20475 / ridge.iter().map(|sample| sample.2).sum::<f64>();
        for arm in [phase, phase + PI] {
            for (radius, log_radius, weight) in ridge {
                let progress = (radius - INNER) / (OUTER - INNER);
                let angle = arm + winding * log_radius;
                let (sine, cosine) = angle.sin_cos();
                self.add(
                    [radius * cosine, radius * sine, 0.0],
                    0.104 + 0.072 * progress,
                    arm_tint,
                    (ridge_gain * weight) as f32,
                );
            }
            for knot in 0..9 {
                let progress = (f64::from(knot) + 0.65 * random.unit()) / 8.65;
                let radius = 0.31 + progress * 1.32;
                let angle = arm + winding * (radius / 0.31).ln();
                let (sine, cosine) = angle.sin_cos();
                let tint = if random.unit() < 0.13 {
                    [1.0, 0.37, 0.52]
                } else {
                    arm_tint
                };
                let height = (2.0 * random.unit() - 1.0) * 0.055;
                self.add(
                    [radius * cosine, radius * sine, height],
                    0.07 + 0.09 * progress,
                    tint,
                    0.008 * (1.0 - 0.5 * progress as f32),
                );
            }
        }
        1.0
    }

    fn irregular(&mut self, tint: [f32; 3], random: &mut Random) -> f64 {
        let color = mix_color([0.43, 0.78, 1.0], tint, 0.57);
        self.add([0.0; 3], 0.23, color, 0.32);
        let flattening = 0.57 + 0.40 * random.unit();
        for index in 0..11 {
            let radius = 0.18 + 1.27 * random.unit().sqrt();
            let (sine, cosine) = (TAU * random.unit()).sin_cos();
            let height = (2.0 * random.unit() - 1.0) * 0.21;
            let tint = if index % 4 == 0 {
                [1.0, 0.44, 0.64]
            } else {
                color
            };
            self.add(
                [radius * cosine, radius * sine * flattening, height],
                0.08 + 0.16 * random.unit(),
                tint,
                0.68 / 11.0,
            );
        }
        flattening
    }

    fn flocculent_spiral(&mut self, random: &mut Random) -> f64 {
        let mut structure = Random(random.0 ^ 0x6054_a62c_0b10_9409);
        let warmth = structure.unit() as f32;
        let bulge = [1.0, 0.63 + 0.29 * warmth, 0.35 + 0.37 * warmth];
        let disk = [
            0.87 + 0.10 * warmth,
            0.82 + 0.15 * warmth,
            0.88 + 0.11 * warmth,
        ];
        let arms = mix_color([0.39, 0.84, 1.0], stellar_tint(warmth), 0.62);
        let flattening = 0.74 + 0.25 * random.unit();
        let phase = TAU * random.unit();
        self.add([0.0; 3], 0.047, bulge, 0.13);
        for index in 0..22 {
            let radius = 0.40 * structure.unit().sqrt();
            let (sine, cosine) = (phase + GOLDEN_ANGLE * f64::from(index)).sin_cos();
            let height = 0.20 * (structure.unit() - 0.5);
            self.add(
                [radius * cosine, radius * sine, height],
                0.050 + 0.14 * radius,
                bulge,
                0.014 * (1.0 - radius as f32),
            );
        }
        for index in 0..106 {
            let area = (f64::from(index) + 0.5) / 106.0;
            let radius = 1.52 * area.sqrt();
            let angle = phase + GOLDEN_ANGLE * f64::from(index);
            let (sine, cosine) = angle.sin_cos();
            let height = (structure.unit() - 0.5) * 0.08;
            let light = ((-2.7 * area).exp() * (0.87 + 0.13 * (angle - phase).cos())) as f32;
            self.add(
                [radius * cosine, radius * sine * flattening, height],
                0.10 + 0.072 * area,
                disk,
                0.0071 * light,
            );
        }
        let handedness = if structure.unit() > 0.5 { 1.0 } else { -1.0 };
        for start in [0.0, 1.95, 4.25] {
            let inner = 0.23 + 0.35 * structure.unit();
            let outer = 1.16 + 0.52 * structure.unit();
            let pitch = handedness * (1.48 + 1.50 * structure.unit());
            let ripple = TAU * structure.unit();
            let strength = (0.56 + 0.44 * structure.unit()) as f32;
            for index in 0..20 {
                let phase_jitter = random.unit();
                let radial_jitter = 0.013 * (random.unit() - 0.5);
                for sample in [0.0, 0.32, 0.64] {
                    let progress = (f64::from(index) + sample + 0.25 * phase_jitter) / 20.0;
                    let radius = inner * (outer / inner).powf(progress) + radial_jitter;
                    let crest = (progress * 24.0 + ripple).sin();
                    let angle = phase + start + pitch * (radius / inner).ln() + 0.094 * crest;
                    let (sine, cosine) = angle.sin_cos();
                    let taper = (1.0 - progress.powi(3)) as f32;
                    let tint = if crest > 0.48 {
                        [1.0, 0.58, 0.72]
                    } else {
                        arms
                    };
                    self.add(
                        [radius * cosine, radius * sine * flattening, 0.038 * crest],
                        0.045 + 0.026 * progress,
                        tint,
                        0.0040 * (0.65 + 0.35 * crest as f32) * taper * strength,
                    );
                }
            }
        }
        flattening
    }

    fn barred_spiral(&mut self, random: &mut Random) -> f64 {
        let mut structure = Random(random.0 ^ 0x7d7a_51ea_2575_d699);
        let warmth = structure.unit() as f32;
        let core = [1.0, 0.89 + 0.09 * warmth, 0.73 + 0.20 * warmth];
        let bar = [1.0, 0.56 + 0.31 * warmth, 0.32 + 0.37 * warmth];
        let arms = mix_color([0.40, 0.83, 1.0], stellar_tint(warmth), 0.56);
        let disk = [0.96, 0.87 + 0.09 * warmth, 0.77 + 0.18 * warmth];
        let flattening = 0.75 + 0.23 * random.unit();
        let bar_end = 0.56 + 0.20 * random.unit();
        self.add([0.0; 3], 0.039 + 0.018 * structure.unit(), core, 0.13);
        for index in 0..19 {
            let fraction = f64::from(index) / 9.0 - 1.0;
            let y = (2.0 * random.unit() - 1.0) * 0.036;
            self.add(
                [bar_end * fraction, y, 0.0],
                0.048 + 0.023 * (1.0 - fraction.abs()),
                bar,
                0.012 * (1.0 - 0.45 * fraction.abs() as f32),
            );
        }
        // A faint old stellar disk connects the bar and arms, with the
        // brighter structure restricted to the ridges above that disk.
        let disk_phase = TAU * structure.unit();
        for index in 0..122 {
            let area = (f64::from(index) + 0.5) / 122.0;
            let radius = 1.63 * area.sqrt();
            let angle = disk_phase + GOLDEN_ANGLE * f64::from(index);
            let (sine, cosine) = angle.sin_cos();
            let z = (structure.unit() - 0.5) * 0.09;
            let light = (-3.0 * area).exp() as f32;
            self.add(
                [radius * cosine, radius * sine * flattening, z],
                0.109 + 0.061 * area,
                disk,
                0.0040 * light,
            );
        }

        let winding = (1.34 + 0.87 * random.unit()) * if random.unit() < 0.5 { -1.0 } else { 1.0 };
        for phase in [0.0, PI] {
            let region_tints: [f64; 6] = std::array::from_fn(|_| random.unit());
            let end = 1.28 + 0.50 * structure.unit();
            let pitch = winding * (0.80 + 0.36 * structure.unit());
            let wave = TAU * structure.unit();
            let arm_strength = 0.69 + 0.34 * wave.cos().powi(2) as f32;
            let shift = 0.12 + 0.14 * structure.unit();
            for index in 0..60 {
                let progress = (f64::from(index) + 0.5) / 60.0;
                let radius = bar_end * (end / bar_end).powf(progress);
                let texture = (14.0 * progress + wave).sin();
                let ridge = (33.0 * progress + 0.8 * wave).sin();
                let turn = smooth_transition(progress, 0.0, 0.30);
                let angle = phase + turn * (pitch * (radius / bar_end).ln() + 0.062 * texture);
                let (sine, cosine) = angle.sin_cos();
                let z = 0.022 * (structure.unit() - 0.5);
                let taper = (1.0 - 0.78 * progress.powi(3)) as f32;
                let light = (0.51 + 0.30 * texture.powi(2) + 0.19 * ridge.powi(2)) as f32 * taper;
                self.add(
                    [radius * cosine, radius * sine * flattening, z],
                    (0.034 + 0.043 * progress) * (0.87 + 0.20 * ridge.abs()),
                    arms,
                    0.0048 * light * arm_strength,
                );
                let trailing = shift * turn * (progress.sqrt() + 0.22 * texture);
                let (sine, cosine) = (angle - pitch.signum() * trailing).sin_cos();
                self.add(
                    [radius * cosine, radius * sine * flattening, 1.4 * z],
                    0.045 + 0.039 * progress,
                    disk,
                    0.0020 * taper * arm_strength,
                );
            }
            for (index, hue) in region_tints.into_iter().enumerate() {
                let progress = 0.17 + (index as f64 + structure.unit()) * 0.126;
                let radius = bar_end * (end / bar_end).powf(progress);
                let turn = smooth_transition(progress, 0.0, 0.30);
                let angle = phase
                    + turn
                        * (pitch * (radius / bar_end).ln()
                            + 0.062 * (14.0 * progress + wave).sin());
                let (sine, cosine) = angle.sin_cos();
                let tint = if hue < 0.40 {
                    [1.0, 0.42, 0.65]
                } else {
                    mix_color(arms, [0.57, 0.91, 1.0], 0.46)
                };
                // Emission from star-forming regions follows each arm in
                // overlapping pairs, with varied spacing and relative flux.
                for (offset, gain) in [(-0.027, 1.0), (0.024, 0.78)] {
                    self.add(
                        [
                            radius * cosine - offset * sine,
                            (radius * sine + offset * cosine) * flattening,
                            0.016 * structure.unit(),
                        ],
                        0.024 + 0.018 * structure.unit(),
                        tint,
                        0.0027 * gain * (0.56 + 0.44 * hue as f32),
                    );
                }
            }
        }
        flattening
    }

    fn interacting_pair(&mut self, random: &mut Random) -> f64 {
        // Separate nuclei and unequal disks are linked by a thin tidal bridge.
        let mut structure = Random(random.0 ^ 0x5d5e_b9a7_6df8_59db);
        let bend = if random.unit() < 0.5 { -1.0 } else { 1.0 };
        let companion = (0.50 + 0.38 * structure.unit()) as f32;
        let warmth = structure.unit() as f32;
        for (side, weight) in [(-1.0, 1.0), (1.0, companion)] {
            let center = [side * 0.61, side * 0.15, side * 0.11];
            let core = [1.0, 0.62 + 0.30 * warmth, 0.36 + 0.44 * warmth];
            let tail_tint = mix_color([0.39, 0.78, 1.0], stellar_tint(warmth), 0.45);
            self.add(center, 0.056, core, 0.11 * weight);
            self.add(center, 0.112, core, 0.091 * weight);
            for index in 0..38 {
                let progress = f64::from(index / 2) / 18.0;
                let (extent, phase) = if index % 2 == 0 {
                    (0.44, 0.0)
                } else {
                    (0.27, 2.45)
                };
                let radius = (0.17 + extent * progress) * (0.58 + 0.42 * f64::from(weight));
                let angle = bend * (phase + 2.35 * (radius / 0.20).ln());
                let (sine, cosine) = angle.sin_cos();
                let height = 0.065 * (structure.unit() - 0.5);
                self.add(
                    [
                        center[0] + radius * cosine,
                        center[1] + radius * sine * 0.83,
                        center[2] + height,
                    ],
                    0.057 + 0.043 * progress,
                    mix_color(tail_tint, core, 0.20),
                    0.0061 * weight * (1.0 - 0.25 * progress as f32),
                );
            }
            let tail_length = 0.66 + 0.35 * structure.unit();
            let ripple = TAU * structure.unit();
            for index in 0..44 {
                let progress = f64::from(index) / 43.0;
                let radius = 0.33 + tail_length * progress;
                let region = (19.0 * progress + ripple).sin();
                let angle =
                    bend * (0.18 + (1.24 + 0.20 * side) * progress.powf(0.82)) + 0.06 * region;
                let (sine, cosine) = angle.sin_cos();
                let offset = [
                    center[0] + side * radius * cosine,
                    center[1] + side * radius * sine,
                    center[2] + side * 0.13 * progress,
                ];
                let tint = if region > 0.5 {
                    [1.0, 0.53, 0.74]
                } else {
                    tail_tint
                };
                let weight = weight * (1.0 - 0.75 * progress as f32);
                self.add(offset, 0.056 + 0.041 * progress, tint, 0.0040 * weight);
            }
        }
        for index in 0..14 {
            let progress = f64::from(index) / 13.0;
            let separation = 2.0 * progress - 1.0;
            let arc = 0.17 * bend * (1.0 - separation * separation);
            self.add(
                [
                    0.44 * separation,
                    arc + 0.13 * separation,
                    0.10 * separation,
                ],
                0.064,
                [0.62, 0.74, 1.0],
                0.007,
            );
        }
        0.72
    }

    fn lenticular(&mut self, random: &mut Random) -> f64 {
        let warmth = random.unit() as f32;
        let bulge = [1.0, 0.60 + 0.32 * warmth, 0.35 + 0.43 * warmth];
        let disk = [0.48 + 0.32 * warmth, 0.72 + 0.24 * (1.0 - warmth), 1.0];
        let thick_disk = [1.0, 0.67 + 0.25 * warmth, 0.43 + 0.40 * warmth];
        let flattening = 0.88 + 0.11 * random.unit();
        let phase = TAU * random.unit();
        self.add([0.0; 3], 0.037 + 0.012 * f64::from(warmth), bulge, 0.127);
        for (samples, radius, sigma, weight) in [
            (12, 0.115, 0.059, 0.16),
            (18, 0.263, 0.076, 0.15),
            (22, 0.471, 0.108, 0.106),
        ] {
            for index in 0..samples {
                let angle = phase + GOLDEN_ANGLE * (f64::from(index) + 0.12 * random.unit());
                let (sine, cosine) = angle.sin_cos();
                // Equal-area strata fill a spheroid rather than revealing a
                // sparse annulus when the central bulge is crossed at an angle.
                let latitude = 2.0 * (f64::from(index) + 0.25 + 0.5 * random.unit())
                    / f64::from(samples)
                    - 1.0;
                let plane = radius * (1.0 - latitude * latitude).sqrt();
                let height = radius * 0.68 * latitude;
                self.add(
                    [plane * cosine, plane * sine, height],
                    sigma,
                    bulge,
                    weight / samples as f32,
                );
            }
        }

        // Emit above and below the absorbing midplane. A thicker older
        // disk makes a faint shoulder outside the much finer thin disk.
        let warp = 0.015 + 0.040 * random.unit();
        let mut index = 0;
        for samples in [10, 16, 24, 28, 32] {
            let phase_shift = phase + TAU * random.unit();
            for _ in 0..samples {
                let area = (f64::from(index) + 0.5) / 110.0;
                let angle = phase
                    + GOLDEN_ANGLE * f64::from(index)
                    + 0.031 * phase_shift.sin()
                    + 0.13 * (random.unit() - 0.5);
                let (sine, cosine) = angle.sin_cos();
                let radius = 1.58 * area.sqrt() * (0.95 + 0.10 * random.unit());
                let height = warp * (radius / 1.51).powi(2) * (angle - phase).sin()
                    + 0.019 * (2.0 * random.unit() - 1.0);
                let sigma = 0.075 + 0.044 * area;
                let asymmetry = (0.85
                    + 0.18 * (angle - phase).cos()
                    + 0.12 * (3.0 * angle + phase).sin()) as f32;
                let light = 0.0110 * (-2.0 * area).exp() as f32 * asymmetry;
                self.add(
                    [radius * cosine, radius * sine * flattening, 2.0 * height],
                    sigma * 1.5,
                    thick_disk,
                    0.24 * light,
                );
                for (side, gain) in [(-1.0, 0.31), (1.0, 0.45)] {
                    self.add(
                        [
                            radius * cosine,
                            radius * sine * flattening,
                            height + side * (0.059 + radius * 0.018),
                        ],
                        sigma,
                        disk,
                        gain * light,
                    );
                }
                index += 1;
            }
        }
        flattening
    }

    fn compact_axes(&self, flattening: f64) -> [[f64; 3]; 2] {
        [
            self.orientation.right.map(|axis| axis * self.scale * 0.71),
            self.orientation
                .up
                .map(|axis| axis * self.scale * 0.71 * flattening),
        ]
    }

    fn add(&mut self, offset: [f64; 3], sigma: f64, tint: [f32; 3], weight: f32) {
        self.emitters.push(Emitter {
            offset: self
                .orientation
                .transform(offset)
                .map(|axis| axis * self.scale),
            sigma: sigma * self.scale,
            emission: tint.map(|channel| channel * weight * self.luminosity),
        });
    }
}

struct Orientation {
    right: [f64; 3],
    up: [f64; 3],
    normal: [f64; 3],
}

impl Orientation {
    fn new(random: &mut Random) -> Self {
        let (sine, cosine) = (TAU * random.unit()).sin_cos();
        let height = 2.0 * random.unit() - 1.0;
        let planar = (1.0 - height * height).sqrt();
        let tangent = [cosine, 0.0, -sine];
        let bitangent = [-height * sine, planar, -height * cosine];
        let normal = [planar * sine, height, planar * cosine];
        let (roll_sine, roll_cosine) = (TAU * random.unit()).sin_cos();
        let right =
            std::array::from_fn(|axis| tangent[axis] * roll_cosine + bitangent[axis] * roll_sine);
        let up =
            std::array::from_fn(|axis| bitangent[axis] * roll_cosine - tangent[axis] * roll_sine);
        Self { right, up, normal }
    }

    fn inclined_disk(sightline: [f64; 3], random: &mut Random) -> Self {
        let reference = if sightline[1].abs() < 0.9 {
            [0.0, 1.0, 0.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let tangent = cross(sightline, reference);
        let norm = dot(tangent, tangent).sqrt();
        let tangent = tangent.map(|axis| axis / norm);
        let bitangent = cross(sightline, tangent);
        let (sine, cosine) = (TAU * random.unit()).sin_cos();
        let tilt = 2.0 * random.unit() - 1.0;
        let inclination = 0.25 * tilt + 0.39 * tilt.powi(7);
        let planar = (1.0 - inclination * inclination).sqrt();
        let normal = std::array::from_fn(|axis| {
            planar * (cosine * tangent[axis] + sine * bitangent[axis])
                + inclination * sightline[axis]
        });
        let right = cross(normal, sightline).map(|axis| axis / planar);
        let up = cross(normal, right);
        Self { right, up, normal }
    }

    fn transform(&self, offset: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|axis| {
            self.right[axis] * offset[0] + self.up[axis] * offset[1] + self.normal[axis] * offset[2]
        })
    }
}

fn cross([ax, ay, az]: [f64; 3], [bx, by, bz]: [f64; 3]) -> [f64; 3] {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}

#[derive(Clone, Copy)]
struct Projection {
    center: [f64; 2],
    focal: f64,
    radius_limit: f64,
}

impl Projection {
    fn limits(&self) -> [f64; 2] {
        let margin = self.radius_limit * f64::from(STAR_SUPPORT);
        self.center
            .map(|half_extent| (half_extent + margin) / self.focal)
    }

    fn emit(
        &self,
        ([x, y, depth], view_depth): ([f64; 3], f64),
        sigma: f64,
        emission: [f32; 3],
        flux: f64,
        opacity: f32,
        particles: &mut Vec<ProjectedStar>,
    ) {
        if depth <= 0.0 {
            return;
        }
        let radius = sigma.min(self.radius_limit);
        let footprint = radius * f64::from(STAR_SUPPORT);
        let coordinate = [x * self.focal / depth, -y * self.focal / depth];
        if coordinate[0].abs() > self.center[0] + footprint
            || coordinate[1].abs() > self.center[1] + footprint
        {
            return;
        }
        let intensity = peak(flux, sigma);
        let mut particle = ProjectedStar::gaussian(
            std::array::from_fn(|axis| (self.center[axis] + coordinate[axis]) as f32),
            [radius as f32; 2],
            emission.map(|channel| (channel * intensity).min(1.0) * opacity),
        );
        particle.depth = (view_depth as f32).max(f32::MIN_POSITIVE);
        particles.push(particle);
    }
}

fn direction(random: &mut Random) -> [f64; 3] {
    let vertical = 2.0 * random.unit() - 1.0;
    let planar = (1.0 - vertical * vertical).sqrt();
    let (sine, cosine) = (TAU * random.unit()).sin_cos();
    [planar * sine, vertical, planar * cosine]
}

fn stellar_tint(tone: f32) -> [f32; 3] {
    match tone {
        t if t < 0.22 => [1.0, 0.45 + 0.90 * t, 0.19 + 0.78 * t],
        t if t < 0.46 => [1.0, 0.62 + 0.61 * t, 0.37 + 0.76 * t],
        t if t < 0.68 => [0.32 + 0.43 * t, 0.85 + 0.11 * t, 1.0],
        t if t < 0.85 => [0.54 + 0.38 * t, 0.40 + 0.23 * t, 1.0],
        t => [1.0, 0.34 + 0.22 * t, 0.57 + 0.25 * t],
    }
}

fn mix_color(first: [f32; 3], second: [f32; 3], fraction: f32) -> [f32; 3] {
    std::array::from_fn(|channel| first[channel] + (second[channel] - first[channel]) * fraction)
}

fn particle_sigma(smoothing_radius: f64, distance: f64, focal: f64) -> f64 {
    COMPACT_SIGMA.hypot(focal * smoothing_radius / distance.max(1.0))
}

fn smooth_transition(value: f64, start: f64, end: f64) -> f64 {
    let blend = ((value - start) / (end - start)).clamp(0.0, 1.0);
    blend * blend * (3.0 - 2.0 * blend)
}

fn surface_noise([x, y]: [f64; 2], seed: u64) -> f64 {
    let left = x.floor();
    let top = y.floor();
    let u = smooth_transition(x - left, 0.0, 1.0);
    let v = smooth_transition(y - top, 0.0, 1.0);
    let lattice = |dx, dy| {
        let x = (left as i64 + dx) as u64;
        let y = (top as i64 + dy) as u64;
        let key =
            seed ^ x.wrapping_mul(0x84a4_5d91_52c7_b5c7) ^ y.wrapping_mul(0xbb67_ae85_84ca_a73b);
        2.0 * Random(key).unit() - 1.0
    };
    let lower = (1.0 - u) * lattice(0, 0) + u * lattice(1, 0);
    let upper = (1.0 - u) * lattice(0, 1) + u * lattice(1, 1);
    (1.0 - v) * lower + v * upper
}

fn flux(distance: f64) -> f64 {
    (REFERENCE_DISTANCE / distance.max(1.0)).powi(2)
}

fn peak(integrated_flux: f64, sigma: f64) -> f32 {
    (integrated_flux / (TAU * sigma * sigma)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    #[test]
    fn galaxy_centers_and_emitters_are_repeatable_and_distant() {
        let first = DeepSky::new(0);
        let second = DeepSky::new(0);
        assert_eq!(first.galaxies.len(), second.galaxies.len());
        assert!(first.galaxies.len() > 3_000);
        for sample_count in [12, 29, 15 + 2 * (SPIRAL_ARM_SAMPLES + 9)] {
            assert!(
                first
                    .galaxies
                    .iter()
                    .any(|galaxy| galaxy.emitters.len() == sample_count)
            );
        }
        for (one, other) in first.galaxies.iter().zip(&second.galaxies) {
            assert_eq!(one.position, other.position);
            assert!(
                (10.0..240.0)
                    .contains(&(dot(one.position, one.position).sqrt() / MILLION_LIGHT_YEARS))
            );
            assert!(first.emitters[one.emitters.clone()].iter().all(|emitter| {
                emitter.sigma > 0.0 && dot(emitter.offset, emitter.offset).sqrt() < 2.0 * one.scale
            }));
        }
        let mut count = 0;
        first.visit_emitters(|position, color, sigma| {
            assert!(position.iter().all(|coordinate| coordinate.is_finite()));
            assert!(color.iter().all(|channel| (0.0..=1.0).contains(channel)));
            assert!(sigma > 0.0 && sigma.is_finite());
            count += 1;
        });
        assert!(count >= first.galaxies.len());
    }

    #[test]
    fn ordinary_spiral_ridges_keep_adjacent_light_footprints_overlapping() {
        for seed in 0..32 {
            let mut random = Random(seed);
            let mut emitters = Vec::new();
            let mut model = GalaxyModel {
                scale: 30_000.0,
                luminosity: 1.0,
                orientation: Orientation::new(&mut random),
                emitters: &mut emitters,
            };
            model.spiral([0.75, 0.84, 1.0], &mut random);
            for start in [15, 15 + SPIRAL_ARM_SAMPLES + 9] {
                for pair in emitters[start..start + SPIRAL_ARM_SAMPLES].windows(2) {
                    let delta =
                        std::array::from_fn(|axis| pair[0].offset[axis] - pair[1].offset[axis]);
                    let spacing = dot(delta, delta).sqrt();
                    assert!(spacing < 0.75 * (pair[0].sigma + pair[1].sigma));
                }
            }
        }
    }

    #[test]
    fn galaxies_surround_the_camera_and_project_at_ultrawide() {
        let sky = DeepSky::new(0);
        let mut particles = Vec::new();
        for (yaw, pitch) in [
            (0.0, 0.0),
            (FRAC_PI_2, 0.0),
            (PI, 0.0),
            (-FRAC_PI_2, 0.0),
            (0.0, FRAC_PI_2),
            (0.0, -FRAC_PI_2),
        ] {
            let mut camera = Camera::default();
            camera.look(yaw, pitch);
            sky.project(&camera, 3440, 1440, &mut particles);
            assert!(
                particles.len() > 70,
                "heading ({yaw}, {pitch}) had {} galaxy emitters",
                particles.len()
            );
            assert!(particles.iter().all(|p| {
                p.center.iter().all(|axis| axis.is_finite())
                    && p.radii.iter().all(|sigma| *sigma > 0.0)
            }));
            particles.clear();
        }
    }

    #[test]
    fn fixed_galaxy_position_exhibits_horizontal_parallax() {
        let sky = DeepSky {
            seed: 0,
            galaxies: vec![Galaxy {
                position: [0.0, 0.0, 48_000_000.0],
                scale: 9_000.0,
                motion_seed: 123,
                emitters: 0..0,
                texture: 0..0,
                emission: [0.2; 3],
                compact_axes: [[6_390.0, 0.0, 0.0], [0.0, 6_390.0, 0.0]],
                material: 2,
                dust_lane: None,
            }],
            emitters: Vec::new(),
            outer: Vec::new(),
        };
        let mut camera = Camera::default();
        let mut particles = Vec::new();
        sky.project(&camera, 1920, 1080, &mut particles);
        assert_eq!(particles[0].center, [960.0, 540.0]);
        let color = particles[0].color[0];
        camera.step([1.0, 0.0, 0.0], [0.0; 3], 40_000.0, 1.0);
        particles.clear();
        sky.project(&camera, 1920, 1080, &mut particles);
        assert!(particles[0].center[0] < 940.0);
        assert_eq!(particles[0].center[1], 540.0);
        assert!(particles[0].color[0] < color);
    }

    #[test]
    fn close_flythrough_bends_a_resolved_galaxy_as_a_whole() {
        let scale = 1_000_000.0;
        let sky = DeepSky {
            seed: 0,
            galaxies: vec![Galaxy {
                position: [0.2 * scale, 0.0, 20.0 * scale],
                scale,
                motion_seed: 456,
                emitters: 0..4,
                texture: 0..0,
                emission: [0.08; 3],
                compact_axes: [[0.0; 3]; 2],
                material: 0,
                dust_lane: None,
            }],
            emitters: [
                [0.0, 0.0, 0.0],
                [0.2 * scale, 0.0, 0.0],
                [-0.2 * scale, 0.0, 0.0],
                [0.0, 0.2 * scale, 0.0],
            ]
            .into_iter()
            .map(|offset| Emitter {
                offset,
                sigma: 0.1 * scale,
                emission: [0.02; 3],
            })
            .collect(),
            outer: Vec::new(),
        };
        let mut unit_travel = Camera::default();
        unit_travel.step([0.0, 0.0, 1.0], [0.0; 3], 1.0, 1.0);
        let travel_per_scale = -unit_travel.view().relative_to_camera([0.0; 3])[2];
        let project_from = |depth_in_radii: f64, yaw| {
            let mut camera = Camera::default();
            camera.step(
                [0.0, 0.0, 1.0],
                [0.0; 3],
                (20.0 - depth_in_radii) * scale / travel_per_scale,
                1.0,
            );
            camera.look(yaw, 0.0);
            let mut particles = Vec::new();
            sky.project(&camera, 1920, 1080, &mut particles);
            particles
        };

        let approach = project_from(2.0, 0.0);
        assert_eq!(approach.len(), 4);
        let [x, y] = approach[0].center;
        assert!(x > 960.0 + 54.0 / HALF_VERTICAL_FOV.tan() as f32);
        let separation = approach[1].center[0] - x;
        assert!((15.0..22.0).contains(&separation));
        assert!((x - approach[2].center[0] - separation).abs() < 1e-3);
        assert!((y - approach[3].center[1] - separation).abs() < 1e-3);
        assert!(approach.iter().all(|particle| {
            particle
                .radii
                .iter()
                .all(|radius| (8.0..12.0).contains(radius))
                && particle.color.iter().all(|channel| *channel < 0.1)
        }));
        assert!(project_from(0.1, 0.0).is_empty());
        assert!(project_from(-0.1, PI).is_empty());
        assert_eq!(project_from(-2.0, PI).len(), 4);
    }

    #[test]
    fn authored_disk_becomes_a_colored_volume_before_the_close_pass() {
        let mut sky = DeepSky::new(0);
        let index = sky.galaxies.len() - LENTICULAR_GALAXIES;
        let galaxy = sky.galaxies.swap_remove(index);
        let distance = dot(galaxy.position, galaxy.position).sqrt();
        let heading = galaxy.position.map(|axis| axis / distance);
        let scale = galaxy.scale;
        sky.galaxies.clear();
        sky.galaxies.push(galaxy);
        sky.outer.clear();

        let mut unit_travel = Camera::default();
        unit_travel.step([0.0, 0.0, 1.0], [0.0; 3], 1.0, 1.0);
        let travel_per_scale = -unit_travel.view().relative_to_camera([0.0; 3])[2];
        let mut particles = Vec::new();
        for radii in [60.0, 6.0, 0.5] {
            let mut camera = Camera::default();
            camera.step(
                heading,
                [0.0; 3],
                (distance - radii * scale) / travel_per_scale,
                1.0,
            );
            camera.look(heading[0].atan2(heading[2]), heading[1].asin());
            particles.clear();
            sky.project(&camera, 1920, 1080, &mut particles);
            if radii == 60.0 {
                assert!(!particles.is_empty());
                assert!(particles.iter().all(|particle| particle.volume[0] == 0.0));
            } else if radii == 6.0 {
                assert_eq!(particles.len(), 1);
                let particle = particles[0];
                assert_eq!(particle.volume[0], 1.0);
                assert_eq!(particle.volume[2], 1.0);
                assert!((particle.depth / scale as f32 - 6.0).abs() < 1e-4);
                assert!((0.55..1.0).contains(&particle.volume[1]));
                assert_ne!(particle.color[0], particle.color[2]);
            } else {
                assert!(particles.is_empty());
            }
        }
    }

    #[test]
    fn compact_galaxies_preserve_flux_while_their_plane_becomes_visible() {
        let sky = DeepSky {
            seed: 0,
            galaxies: Vec::new(),
            emitters: Vec::new(),
            outer: Vec::new(),
        };
        let galaxy = Galaxy {
            position: [0.0, 0.0, 90_000_000.0],
            scale: 28_000.0,
            motion_seed: 789,
            emitters: 0..0,
            texture: 0..0,
            emission: [0.2; 3],
            compact_axes: [[10_000.0, 10_000.0, 0.0], [0.0, 0.0, 8_000.0]],
            material: 2,
            dust_lane: None,
        };
        let mut points = Vec::new();
        sky.sample_galaxy(&galaxy, 0.16, [0.0; 3], None, |offset, _, _, weight| {
            points.push((offset, weight))
        });
        assert_eq!(points, [([0.0; 3], 1.0)]);
        points.clear();
        sky.sample_galaxy(&galaxy, 0.52, [0.0; 3], None, |offset, _, _, weight| {
            points.push((offset, weight))
        });
        assert_eq!(points.len(), 5);
        assert_eq!(points[1].0, galaxy.compact_axes[0]);
        assert_eq!(points[3].0, galaxy.compact_axes[1]);
        assert!((points.iter().map(|(_, weight)| weight).sum::<f64>() - 1.0).abs() < 1e-12);
    }

    #[test]
    fn resolved_populations_have_open_arms_bars_and_paired_nuclei() {
        let sky = DeepSky::new(0);
        let start = sky.galaxies.len()
            - FLOCCULENT_GALAXIES
            - BARRED_GALAXIES
            - INTERACTING_SYSTEMS
            - LENTICULAR_GALAXIES;
        let (flocculent, other) = sky.galaxies[start..].split_at(FLOCCULENT_GALAXIES);
        let (barred, other) = other.split_at(BARRED_GALAXIES);
        let (pairs, lenticular) = other.split_at(INTERACTING_SYSTEMS);

        for galaxy in flocculent {
            let emitters = &sky.emitters[galaxy.emitters.clone()];
            assert!(emitters[0].emission[0] > emitters[0].emission[2]);
            let arms = &emitters[129..];
            assert!(arms.as_chunks::<60>().0.iter().all(|arm| {
                let first = dot(arm[0].offset, arm[0].offset).sqrt();
                let last = dot(arm[59].offset, arm[59].offset).sqrt();
                last - first > 0.4 * galaxy.scale
            }));
        }

        for galaxy in barred {
            let emitters = &sky.emitters[galaxy.emitters.clone()];
            let bar_axis =
                galaxy.compact_axes[0].map(|component| component / (0.71 * galaxy.scale));
            for emitter in &emitters[1..20] {
                let along_bar = dot(emitter.offset, bar_axis);
                let across_bar = dot(emitter.offset, emitter.offset) - along_bar * along_bar;
                assert!(across_bar < (0.05 * galaxy.scale).powi(2));
            }
            assert!(
                emitters[20..]
                    .iter()
                    .any(|emitter| { dot(emitter.offset, emitter.offset).sqrt() > galaxy.scale })
            );
        }

        for galaxy in pairs {
            let emitters = &sky.emitters[galaxy.emitters.clone()];
            let nuclei: Vec<_> = emitters
                .iter()
                .filter(|emitter| {
                    emitter.sigma < 0.057 * galaxy.scale && emitter.emission[0] > 0.025
                })
                .collect();
            assert_eq!(nuclei.len(), 2);
            assert!(dot(nuclei[0].offset, nuclei[1].offset) < -0.39 * galaxy.scale.powi(2));
        }

        assert_eq!(lenticular.len(), LENTICULAR_GALAXIES);
        for galaxy in lenticular {
            let lane = galaxy.dust_lane.as_ref().unwrap();
            let emitters = &sky.emitters[galaxy.emitters.clone()];
            assert!(emitters[0].emission[0] > emitters[0].emission[2]);
            let distance = dot(galaxy.position, galaxy.position).sqrt();
            assert!(dot(galaxy.position, lane.normal).abs() <= 0.64 * distance);
            assert!(emitters.iter().any(|emitter| {
                emitter.emission[2] > emitter.emission[0]
                    && dot(emitter.offset, lane.normal).abs() < 0.10 * galaxy.scale
                    && dot(emitter.offset, emitter.offset) > galaxy.scale.powi(2)
            }));
        }
    }

    #[test]
    fn authored_modes_keep_distinct_bounded_orbits_and_rotate_the_dust_with_the_disk() {
        let mut sky = DeepSky::new(0);
        let zero = Motion::default();
        let motion = Motion::new(11.5);
        let resolved: Vec<_> = sky
            .galaxies
            .iter()
            .filter(|galaxy| !galaxy.texture.is_empty())
            .collect();
        assert!(
            resolved
                .iter()
                .filter(|galaxy| galaxy.scale > 250_000.0)
                .count()
                >= 15
        );
        let seeds: std::collections::HashSet<_> = sky
            .galaxies
            .iter()
            .map(|galaxy| galaxy.motion_seed)
            .collect();
        assert_eq!(seeds.len(), sky.galaxies.len());
        for galaxy in resolved {
            let radius = NEAR_ORBIT_RADIUS * galaxy.scale;
            assert_eq!(zero.orbit(galaxy.motion_seed, radius), [0.0; 3]);
            let offset = motion.orbit(galaxy.motion_seed, radius);
            assert!((0.0..=(2.0 * radius).powi(2)).contains(&dot(offset, offset)));
            assert_ne!(offset, [0.0; 3]);
        }

        sky.galaxies.retain(|galaxy| galaxy.dust_lane.is_some());
        sky.galaxies.truncate(1);
        sky.outer.clear();
        let galaxy = &sky.galaxies[0];
        let rotation = motion.spin(galaxy.motion_seed);
        let observer = galaxy.position.map(|axis| -axis);
        let mut previous = Vec::new();
        sky.sample_galaxy(galaxy, 60.0, observer, None, |offset, _, color, _| {
            previous.push((offset, color));
        });
        let mut samples = previous.iter();
        sky.sample_galaxy(
            galaxy,
            60.0,
            rotation.apply(observer),
            Some(rotation),
            |offset, _, color, _| {
                let (prior_offset, prior_color) = samples.next().unwrap();
                assert_eq!(offset, rotation.apply(*prior_offset));
                assert!(
                    color
                        .into_iter()
                        .zip(prior_color)
                        .all(|(a, b)| (a - b).abs() < 1e-6)
                );
            },
        );
        assert!(samples.next().is_none());

        let distance = dot(observer, observer).sqrt();
        let unit = galaxy.position.map(|axis| axis / distance);
        let mut camera = Camera::default();
        camera.look(unit[0].atan2(unit[2]), unit[1].asin());
        let mut initial = Vec::new();
        let mut animated = Vec::new();
        sky.project_at(&camera, 1920, 1080, &mut initial, zero);
        sky.project_at(&camera, 1920, 1080, &mut animated, motion);
        assert!(!initial.is_empty());
        assert!(
            initial
                .iter()
                .zip(&animated)
                .any(|(before, after)| before.center != after.center)
        );
        let mut replay = Vec::new();
        sky.project_at(&camera, 1920, 1080, &mut replay, motion);
        assert_eq!(animated.len(), replay.len());
        assert!(
            animated
                .iter()
                .zip(&replay)
                .all(|(a, b)| a.center == b.center && a.color == b.color)
        );
    }

    #[test]
    fn near_surface_texture_resolves_finer_structure_at_fixed_intrinsic_flux() {
        let sky = DeepSky::new(0);
        let textured = sky
            .galaxies
            .iter()
            .filter(|galaxy| !galaxy.texture.is_empty());
        assert_eq!(
            textured.clone().count(),
            FLOCCULENT_GALAXIES + BARRED_GALAXIES + INTERACTING_SYSTEMS + LENTICULAR_GALAXIES
        );
        for galaxy in textured {
            let mut bands = [[0.0; 3]; 3];
            let mut widths = [0.0; 2];
            for (index, angular) in [10.0, 60.0, 24.0].into_iter().enumerate() {
                let observer = galaxy.position.map(|axis| -axis);
                sky.sample_galaxy(
                    galaxy,
                    angular,
                    observer,
                    None,
                    |offset, sigma, emission, weight| {
                        let brightness = f64::from(emission[0]) * weight;
                        assert!(dot(offset, offset).sqrt() < 2.5 * galaxy.scale);
                        for (sum, component) in bands[index].iter_mut().zip(emission) {
                            *sum += f64::from(component) * weight;
                        }
                        if let Some(width) = widths.get_mut(index) {
                            *width += brightness * sigma;
                        }
                    },
                );
            }

            let attenuation_tolerance = if galaxy.dust_lane.is_some() {
                0.09
            } else {
                1e-6
            };
            for (prior, textured) in bands[0].into_iter().zip(bands[1]) {
                assert!(((prior - textured) / prior).abs() < attenuation_tolerance);
            }
            assert!(widths[1] / bands[1][0] < 0.79 * widths[0] / bands[0][0]);
            for (channel, blended) in bands[2].into_iter().enumerate() {
                let low = bands[0][channel];
                let high = bands[1][channel];
                assert!((low.min(high) - 1e-7..=low.max(high) + 1e-7).contains(&blended));
            }
        }
    }

    #[test]
    fn dark_lane_attenuates_and_reddens_the_intersected_rays() {
        let lane = DustLane {
            normal: [0.0, 1.0, 0.0],
            radius: 100.0,
            half_height: 10.0,
            face_on_depth: 0.9,
        };
        let white = [1.0; 3];
        let face = lane.transmit([0.0, -20.0, 0.0], [0.0, 30.0, 0.0], white);
        let edge = lane.transmit([0.0, 0.0, -200.0], [0.0, 0.0, 200.0], white);
        assert!((f64::from(face[0]) - (-0.74_f64 * 0.9).exp()).abs() < 1e-6);
        assert!(edge[0] < face[0] && edge[2] < edge[0]);
        assert_eq!(
            lane.transmit([0.0, 20.0, -200.0], [0.0, 20.0, 200.0], white),
            white
        );
        assert_eq!(
            lane.transmit([0.0, 0.0, -200.0], [0.0, 0.0, -150.0], white),
            white
        );
    }

    #[test]
    fn outer_catalog_spans_six_volumes_and_has_exportable_galaxy_profiles() {
        let outer = outer_catalog(0);
        let mut volume_counts = [0; 6];
        let mut farthest = 0.0_f64;
        for galaxy in &outer {
            let distance_squared = dot(galaxy.position, galaxy.position);
            let distance = distance_squared.sqrt() / BILLION_LIGHT_YEARS;
            let volume = OUTER_BOUNDARIES
                .windows(2)
                .position(|pair| (pair[0]..pair[1]).contains(&distance))
                .unwrap();
            volume_counts[volume] += 1;
            farthest = farthest.max(distance);
            assert_eq!(galaxy.distance, distance_squared.sqrt());
            assert!(galaxy.profile.radius.is_finite() && galaxy.profile.radius > 0.0);
            let mut export_count = 0;
            galaxy
                .profile
                .export(galaxy.position, galaxy.distance, |position, color, size| {
                    export_count += 1;
                    assert!(position.iter().all(|coordinate| coordinate.is_finite()));
                    assert!(color.iter().any(|channel| *channel > 0.0));
                    assert!((0.0..0.004).contains(&size));
                });
            assert!((1..=5).contains(&export_count));
        }
        let grouped = OUTER_GROUPS_PER_VOLUME * OUTER_GROUP_MEMBERS;
        assert_eq!(
            volume_counts,
            OUTER_FIELD_PER_VOLUME.map(|field| field + grouped)
        );
        assert!(farthest > 13.79);
    }

    #[test]
    fn outer_objects_surround_cameras_at_origin_and_billions_of_light_years_away() {
        let sky = DeepSky {
            seed: 0,
            galaxies: Vec::new(),
            emitters: Vec::new(),
            outer: outer_catalog(0),
        };
        let mut particles = Vec::new();
        for cruise_seconds in [0.0, 1.7, 2.8] {
            for (yaw, pitch) in [
                (0.0, 0.0),
                (FRAC_PI_2, 0.0),
                (PI, 0.0),
                (-FRAC_PI_2, 0.0),
                (0.0, FRAC_PI_2),
                (0.0, -FRAC_PI_2),
            ] {
                let mut camera = Camera::default();
                // At nonzero durations this places the observer roughly 5.3
                // and 9.3 Gly from the origin, beyond much of the inner catalog.
                camera.step([0.0, 0.0, 1.0], [0.0; 3], 100_000_000.0, cruise_seconds);
                camera.look(yaw, pitch);
                for (width, height) in [(1920, 1080), (3440, 1440)] {
                    particles.clear();
                    sky.project(&camera, width, height, &mut particles);
                    assert!(
                        particles.len() > 60,
                        "{cruise_seconds}, {yaw}, {pitch}: {}",
                        particles.len()
                    );
                    let visible = particles
                        .iter()
                        .filter(|particle| particle.color.iter().any(|channel| *channel > 0.002))
                        .count();
                    assert!(visible > 40);
                }
            }
        }
    }
}

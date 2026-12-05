use std::f64::consts::{FRAC_PI_2, TAU};

use crate::astronomy::{HALF_VERTICAL_FOV, Random};
use crate::camera::{Camera, View, dot};
use crate::encounter::Encounter;
use crate::formation::surface_code;
use crate::motion::{Motion, Rotation};
use crate::render::{ProjectedStar, STAR_SUPPORT, volume_basis};

const MILLION_LIGHT_YEARS: f64 = 1_000_000.0;
const REFERENCE_HEIGHT: f64 = 1080.0;
const OPTICAL_SIGMA: f64 = 0.41;
const MAX_PROJECTED_SIGMA: f64 = 24.0;
const CLUSTER_COUNT: usize = 12;
const GALAXY_EDGE: f64 = 2.18;
const LENS_CORE: f64 = 1.5;
const MIN_LENS_SLOPE: f64 = 1.0 - 1.0 / (LENS_CORE * LENS_CORE);
const MAX_LENS_GAIN: f64 = 1.0 / (MIN_LENS_SLOPE * MIN_LENS_SLOPE);

/// A small catalog of cluster members and associated extended background galaxies.
pub struct LensField {
    clusters: Vec<Cluster>,
}

struct Cluster {
    center: [f64; 3],
    deflection_scale: f64,
    orbit_seed: u32,
    orbit_radius: f64,
    members: Vec<Galaxy>,
    background: Vec<Galaxy>,
}

struct Galaxy {
    center: [f64; 3],
    extent: f64,
    power: f64,
    motion_seed: u32,
    material: u32,
    color: [f32; 3],
    major: [f64; 3],
    normal: [f64; 3],
    emitters: Vec<Emitter>,
    compact: [Emitter; 4],
}

impl Galaxy {
    fn visit(&self, (transmission, detail): (f64, f64), mut emit: impl FnMut(&Emitter, f64)) {
        let detailed_weight = transmission * detail;
        if detailed_weight > 0.0 {
            for emitter in &self.emitters {
                emit(emitter, detailed_weight);
            }
        }
        let compact_weight = transmission * (1.0 - detail);
        if compact_weight > 0.0 {
            for emitter in &self.compact {
                emit(emitter, compact_weight);
            }
        }
    }

    fn relative_center(&self, view: &View, motion: Motion, drift: [f64; 3]) -> [f64; 3] {
        let relative = view.relative_to_camera(self.center);
        if motion.is_static() {
            return relative;
        }
        let orbit = motion.orbit(self.motion_seed, 0.19 * self.extent);
        std::array::from_fn(|axis| relative[axis] + drift[axis] + orbit[axis])
    }

    fn visit_moving(
        &self,
        visibility: (f64, f64),
        relative_center: [f64; 3],
        view: &View,
        motion: Motion,
        mut emit: impl FnMut(&Emitter, [f64; 3], f64),
    ) {
        if visibility.0 == 0.0 {
            return;
        }
        if motion.is_static() {
            self.visit(visibility, |source, weight| {
                emit(source, view.relative_to_camera(source.position), weight);
            });
            return;
        }
        let spin = motion.spin(self.motion_seed.rotate_left(11) ^ 0x7d26_a913);
        self.visit(visibility, |source, weight| {
            let local = std::array::from_fn(|axis| source.position[axis] - self.center[axis]);
            let offset = spin.apply(local);
            let relative = std::array::from_fn(|axis| relative_center[axis] + offset[axis]);
            emit(source, relative, weight);
        });
    }

    fn volume(
        &self,
        bounds: ScreenBounds,
        projection: &BodyProjection<'_>,
        lens: Option<&Lens>,
        spin: Option<Rotation>,
        transmission: f64,
    ) -> (f64, Option<ProjectedStar>) {
        let body_width = self.extent / GALAXY_EDGE;
        let center = projection.relative;
        let distance = dot(center, center).sqrt();
        let pixel_scale = bounds.pixel_area.sqrt();
        let angular_size = bounds.focal * body_width
            / (projection.encounter.distance(distance).max(1.0) * pixel_scale);
        if angular_size * MAX_LENS_GAIN.sqrt() <= 18.0 {
            return (0.0, None);
        }
        let source = Emitter {
            position: self.center,
            width: body_width,
            power: self.power,
            color: self.color,
        };
        let mut light = None;
        let mut accept = |image| light = Some(image);
        if let Some(lens) = lens {
            lens.images(&source, center, &mut accept);
        } else {
            direct_light(&source, center, &mut accept);
        }
        let Some(light) = light else {
            return (0.0, None);
        };
        let ([x, y, depth], light) = projection.apply(light);
        let body_pixels = bounds.focal * light.angular_width;
        let weight = smoothstep((body_pixels / pixel_scale - 18.0) / 16.0);
        if depth <= 0.0 || weight == 0.0 {
            return (weight, None);
        }
        let screen = [bounds.focal * x / depth, -bounds.focal * y / depth];
        let major = spin.map_or(self.major, |spin| spin.apply(self.major));
        let normal = spin.map_or(self.normal, |spin| spin.apply(self.normal));
        let (axis, inclination) = volume_basis(major, normal, light.ray, projection.view);
        let radius = body_pixels * 0.55;
        let peak = light.flux * bounds.pixel_area / (TAU * radius * radius);
        let exposure = 0.37 + 0.97 * (peak / (peak + 0.14)).sqrt();
        let color = light.color.map(|channel| {
            channel * (exposure * transmission * weight * projection.encounter.transmission) as f32
        });
        let mut particle = ProjectedStar::volume(
            std::array::from_fn(|axis| (bounds.half[axis] + screen[axis]) as f32),
            radius as f32,
            color,
            axis,
            self.material,
            1.0,
            inclination,
        );
        particle.depth = projection.original[2] as f32;
        particle.volume[2] = (transmission * weight * projection.encounter.transmission) as f32;
        let margin = particle.extent();
        let visible =
            (0..2).all(|axis| screen[axis].abs() <= bounds.half[axis] + f64::from(margin[axis]));
        (weight, visible.then_some(particle))
    }
}

#[derive(Clone, Copy)]
struct Emitter {
    position: [f64; 3],
    width: f64,
    power: f64,
    color: [f32; 3],
}

impl Emitter {
    fn new(position: [f64; 3], width: f64, flux: f64, color: [f32; 3]) -> Self {
        Self {
            position,
            width,
            power: flux * dot(position, position),
            color,
        }
    }
}

struct ApparentLight {
    ray: [f64; 3],
    angular_width: f64,
    flux: f64,
    color: [f32; 3],
}

impl ApparentLight {
    fn profile(&self, focal: f64, pixel_scale: f64) -> (f64, [f32; 3]) {
        let sigma = OPTICAL_SIGMA.hypot(focal * self.angular_width);
        let radius = sigma.min(MAX_PROJECTED_SIGMA * pixel_scale);
        let peak = (self.flux * pixel_scale * pixel_scale / (TAU * sigma * sigma)) as f32;
        (radius, self.color.map(|channel| (channel * peak).min(1.0)))
    }
}

/// Transform a continuous galaxy image as a body during a camera encounter.
struct BodyProjection<'a> {
    relative: [f64; 3],
    view: &'a View,
    original: [f64; 3],
    encounter: Encounter,
}

impl<'a> BodyProjection<'a> {
    fn new(relative: [f64; 3], width: f64, view: &'a View) -> Self {
        let original = [view.right, view.up, view.forward].map(|axis| dot(relative, axis));
        Self {
            relative,
            view,
            original,
            encounter: Encounter::new(original, width),
        }
    }

    fn apply(&self, mut light: ApparentLight) -> ([f64; 3], ApparentLight) {
        let view = self.view;
        let ray = [view.right, view.up, view.forward].map(|axis| dot(light.ray, axis));
        if self.encounter.scale == 1.0 {
            return (ray, light);
        }

        // The foreground cluster lens has already sheared the ray map. Move
        // samples and footprints together so the disk cannot split into dots.
        let position = std::array::from_fn(|axis| {
            self.encounter.center[axis] + (ray[axis] - self.original[axis]) * self.encounter.scale
        });
        let distance = dot(ray, ray).sqrt();
        let ratio = distance.max(1.0) / self.encounter.distance(distance).max(1.0);
        light.angular_width *= ratio;
        light.flux *= ratio * ratio * self.encounter.transmission;
        (position, light)
    }
}

enum LensImage {
    Sample {
        light: ApparentLight,
        opacity: f32,
        depth: f32,
    },
    Volume(ProjectedStar),
}

impl LensField {
    pub fn new(seed: u64) -> Self {
        let mut random = Random(0x20a2_c813_b7a9_6e2d ^ seed.rotate_left(13));
        let mut clusters = Vec::with_capacity(CLUSTER_COUNT);
        let start = normalize([
            0.24 + 0.19 * random.unit(),
            0.13 - 0.32 * random.unit(),
            1.0,
        ]);
        let variant = (3.0 * random.unit()) as usize;
        let directions = cluster_directions(start, &mut random);
        for (index, direction) in directions.into_iter().enumerate() {
            let form = [
                ClusterForm::Dominant,
                ClusterForm::Paired,
                ClusterForm::Open,
            ][(index + variant) % 3];
            clusters.push(Cluster::new(direction, form, index == 0, &mut random));
        }
        Self { clusters }
    }

    #[cfg(test)]
    pub(crate) fn project(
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
        let half = [f64::from(width) * 0.5, f64::from(height) * 0.5];
        let focal = half[1] / HALF_VERTICAL_FOV.tan();
        let pixel_scale = (f64::from(height) / REFERENCE_HEIGHT).max(1.0);
        let margin = MAX_PROJECTED_SIGMA * pixel_scale * f64::from(STAR_SUPPORT);
        let view = camera.view();
        let bounded = ScreenBounds {
            half,
            horizontal_tangent: (half[0] + margin) / focal,
            vertical_tangent: (half[1] + margin) / focal,
            pixel_area: pixel_scale * pixel_scale,
            focal,
        };
        self.images(&view, Some(bounded), motion, |image, projection| {
            let (light, opacity, view_depth) = match image {
                LensImage::Sample {
                    light,
                    opacity,
                    depth,
                } => (light, opacity, depth),
                LensImage::Volume(particle) => {
                    particles.push(particle);
                    return;
                }
            };
            let ([x, y, depth], light) = projection.apply(light);
            if depth <= 0.0 {
                return;
            }
            let projected = [focal * x / depth, -focal * y / depth];
            if projected[0].abs() > half[0] + margin || projected[1].abs() > half[1] + margin {
                return;
            }
            let (radius, color) = light.profile(focal, pixel_scale);
            let padding = radius * f64::from(STAR_SUPPORT);
            if projected[0].abs() <= half[0] + padding && projected[1].abs() <= half[1] + padding {
                let mut particle = ProjectedStar::gaussian(
                    std::array::from_fn(|axis| (projected[axis] + half[axis]) as f32),
                    [radius as f32; 2],
                    color.map(|channel| channel * opacity),
                );
                particle.depth = view_depth.max(f32::MIN_POSITIVE);
                particles.push(particle);
            }
        });
    }

    /// Visits the apparent world directions from the starting camera for the Blender snapshot.
    pub(crate) fn visit_emitters(&self, mut visit: impl FnMut([f64; 3], [f32; 3], f64)) {
        let focal = REFERENCE_HEIGHT * 0.5 / HALF_VERTICAL_FOV.tan();
        self.images(
            &Camera::default().view(),
            None,
            Motion::default(),
            |image, _projection| {
                if let LensImage::Sample { light, .. } = image {
                    let (radius, color) = light.profile(focal, 1.0);
                    visit(light.ray, color, radius / focal);
                }
            },
        );
    }

    fn images(
        &self,
        view: &View,
        bounds: Option<ScreenBounds>,
        motion: Motion,
        mut emit: impl FnMut(LensImage, &BodyProjection<'_>),
    ) {
        for cluster in &self.clusters {
            let drift = motion.orbit(cluster.orbit_seed, cluster.orbit_radius);
            let relative = view.relative_to_camera(cluster.center);
            let relative = std::array::from_fn(|axis| relative[axis] + drift[axis]);
            let lens_distance = dot(relative, relative).sqrt();
            let lens = Lens {
                axis: relative.map(|coordinate| coordinate / lens_distance.max(1.0)),
                distance: lens_distance,
                // A thin foreground plane is useful outside the cluster core.
                // Phase its deflection out smoothly for a flight through the core.
                strength: cluster.deflection_scale * smoothstep((lens_distance - 0.75e6) / 3.25e6),
            };
            for (galaxies, lens, drift) in [
                (&cluster.members, None, drift),
                (&cluster.background, Some(&lens), [0.0; 3]),
            ] {
                for galaxy in galaxies {
                    let center = galaxy.relative_center(view, motion, drift);
                    let visibility = bounds.map_or((1.0, 1.0), |bounds| {
                        let (shift, gain) = lens
                            .map_or((0.0, 1.0), |lens| lens.image_bounds(center, galaxy.extent));
                        bounds.visibility(galaxy, center, view, shift, gain)
                    });
                    if visibility.0 == 0.0 {
                        continue;
                    }
                    let projection = BodyProjection::new(center, galaxy.extent / GALAXY_EDGE, view);
                    if projection.encounter.transmission == 0.0 {
                        continue;
                    }
                    let volume = bounds.map_or(0.0, |bounds| {
                        let spin = (!motion.is_static())
                            .then(|| motion.spin(galaxy.motion_seed.rotate_left(11) ^ 0x7d26_a913));
                        let (weight, particle) =
                            galaxy.volume(bounds, &projection, lens, spin, visibility.0);
                        if let Some(particle) = particle {
                            emit(LensImage::Volume(particle), &projection);
                        }
                        weight
                    });
                    if volume == 1.0 {
                        continue;
                    }
                    galaxy.visit_moving(
                        visibility,
                        center,
                        view,
                        motion,
                        |source, relative, weight| {
                            let mut output = |mut light: ApparentLight| {
                                light.flux *= weight;
                                emit(
                                    LensImage::Sample {
                                        light,
                                        opacity: 1.0 - volume as f32,
                                        depth: dot(relative, view.forward) as f32,
                                    },
                                    &projection,
                                );
                            };
                            if let Some(lens) = lens {
                                lens.images(source, relative, &mut output);
                            } else {
                                direct_light(source, relative, &mut output);
                            }
                        },
                    );
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct ScreenBounds {
    half: [f64; 2],
    horizontal_tangent: f64,
    vertical_tangent: f64,
    pixel_area: f64,
    focal: f64,
}

impl ScreenBounds {
    fn visibility(
        &self,
        galaxy: &Galaxy,
        relative: [f64; 3],
        view: &View,
        shift: f64,
        lens_gain: f64,
    ) -> (f64, f64) {
        let radius = galaxy.extent + shift;
        let far_depth = dot(relative, view.forward) + radius;
        if far_depth <= 0.0
            || dot(relative, view.right).abs() > far_depth * self.horizontal_tangent + radius
            || dot(relative, view.up).abs() > far_depth * self.vertical_tangent + radius
        {
            return (0.0, 0.0);
        }

        // Bound the light of the entire galaxy as if it occupied the narrowest
        // possible optical footprint. A resolved galaxy is fainter per pixel.
        // Fade the body as a unit so the flight never reveals texture samples.
        let nearest = (dot(relative, relative).sqrt() - galaxy.extent).max(1.0);
        let peak = galaxy.power * lens_gain * self.pixel_area
            / (nearest * nearest * TAU * OPTICAL_SIGMA * OPTICAL_SIGMA);
        let angular_size = galaxy.extent * lens_gain.sqrt() / (GALAXY_EDGE * nearest);
        // The small profile represents the same light when disk texture is
        // finer than a physical pixel. Blend through the sampling threshold.
        let detail = smoothstep((self.focal * angular_size - 1.06) / 0.88);
        (smoothstep((peak - 0.0035) / 0.008), detail)
    }
}

#[derive(Clone, Copy)]
enum ClusterForm {
    Dominant,
    Paired,
    Open,
}

#[derive(Clone, Copy)]
enum MemberForm {
    Elliptical,
    Lenticular,
    Spiral,
}

fn galaxy_color(form: MemberForm, family: f32, tint: f32) -> [f32; 3] {
    match form {
        MemberForm::Elliptical if family < 0.26 => [1.0, 0.80 + 0.14 * tint, 0.68 + 0.24 * tint],
        MemberForm::Elliptical => [1.0, 0.58 + 0.24 * tint, 0.30 + 0.25 * tint],
        MemberForm::Lenticular if family < 0.36 => [1.0, 0.67 + 0.17 * tint, 0.39 + 0.29 * tint],
        MemberForm::Lenticular if family < 0.59 => [0.91 + 0.08 * tint, 0.59 + 0.17 * tint, 1.0],
        MemberForm::Lenticular => [0.61 + 0.25 * tint, 0.81 + 0.16 * tint, 1.0],
        MemberForm::Spiral if family < 0.23 => [1.0, 0.62 + 0.19 * tint, 0.58 + 0.27 * tint],
        MemberForm::Spiral if family < 0.45 => [0.80 + 0.15 * tint, 0.58 + 0.14 * tint, 1.0],
        MemberForm::Spiral => [0.48 + 0.23 * tint, 0.73 + 0.23 * tint, 1.0],
    }
}

struct GalaxyProfile {
    position: [f64; 3],
    width: f64,
    flux: f64,
    color: [f32; 3],
    form: MemberForm,
    step: f64,
}

impl Cluster {
    fn new(axis: [f64; 3], form: ClusterForm, is_start: bool, random: &mut Random) -> Self {
        let distance = if is_start { 42.0 } else { 51.0 } + 39.0 * random.unit();
        let distance = distance * MILLION_LIGHT_YEARS;
        let source_depth = distance * (4.1 + 1.3 * random.unit());
        // The large angular scale makes the simulated cluster readable in a 60° view.
        let einstein_angle = if is_start {
            0.029 + 0.007 * random.unit()
        } else {
            0.013 + 0.014 * random.unit().powi(2)
        };
        let center = axis.map(|component| component * distance);
        let mut result = Self {
            center,
            deflection_scale: einstein_angle * einstein_angle * source_depth * distance
                / (source_depth - distance),
            orbit_seed: (random.0 ^ (random.0 >> 32)) as u32,
            orbit_radius: 0.075 * distance * einstein_angle,
            members: Vec::new(),
            background: Vec::new(),
        };

        let basis = tangent_basis(axis);
        let initial_angle = TAU * random.unit();
        let group_axis = tangent_direction(basis, initial_angle);
        let group_cross = tangent_direction(basis, initial_angle + FRAC_PI_2);
        let member_count = 13 + (6.0 * random.unit()) as usize;
        for index in 0..member_count {
            let major_member = index < 5;
            let angle = TAU * random.unit();
            let (sine, cosine) = angle.sin_cos();
            let radial =
                (0.50 + 2.45 * random.unit().powf(1.25)) * if major_member { 0.77 } else { 1.0 };
            let position = match (form, index) {
                (ClusterForm::Dominant, 0) => [0.11, -0.07],
                (ClusterForm::Paired, 0) => [-0.62, -0.11],
                (ClusterForm::Paired, 1) => [0.65, 0.16],
                (ClusterForm::Open, 0) => [-0.83, 0.17],
                (ClusterForm::Open, 1) => [0.79, -0.35],
                (ClusterForm::Open, _) => [1.24 * radial * cosine, 0.88 * radial * sine],
                _ => [radial * cosine, 0.73 * radial * sine],
            };
            let depth = distance * (0.94 + 0.12 * random.unit());
            let position = std::array::from_fn(|i| {
                (axis[i]
                    + einstein_angle * (position[0] * group_axis[i] + position[1] * group_cross[i]))
                    * depth
            });
            let profile_size = match (form, index) {
                (ClusterForm::Dominant, 0) => 0.23 + 0.043 * random.unit(),
                (ClusterForm::Paired | ClusterForm::Open, 0 | 1) => 0.17 + 0.072 * random.unit(),
                (_, 0..=4) => 0.11 + 0.063 * random.unit(),
                _ => 0.040 + 0.037 * random.unit(),
            };
            let relative_flux = match (form, index) {
                (ClusterForm::Dominant, 0) => 35.0 + 12.0 * random.unit(),
                (ClusterForm::Paired | ClusterForm::Open, 0 | 1) => 17.0 + 9.5 * random.unit(),
                (_, 0..=4) => 5.5 + 8.5 * random.unit(),
                _ => 0.43 + 1.26 * random.unit().powi(2),
            };
            let size_weight = (einstein_angle / 0.03).powf(1.45).clamp(0.24, 1.0);
            let member_form = match (form, index) {
                (_, 0) | (ClusterForm::Paired, 1) => MemberForm::Elliptical,
                (ClusterForm::Open, 1) | (_, 3) => MemberForm::Spiral,
                (_, 1..=4) => MemberForm::Lenticular,
                _ if random.unit() < 0.37 => MemberForm::Lenticular,
                _ => MemberForm::Elliptical,
            };
            let family = random.unit() as f32;
            let tint = if matches!(member_form, MemberForm::Elliptical) {
                random.unit() as f32
            } else {
                Random(random.0 ^ 0x7bf4_6358_78ca_e942).unit() as f32
            };
            let profile = GalaxyProfile {
                position,
                width: if major_member { 1.73 } else { 1.58 }
                    * profile_size
                    * distance
                    * einstein_angle,
                flux: 1.60 * size_weight * relative_flux,
                color: galaxy_color(member_form, family, tint),
                form: member_form,
                step: match (major_member, member_form) {
                    (true, MemberForm::Spiral) => 0.076,
                    (true, _) => 0.13,
                    (false, _) => 0.26,
                },
            };
            result.members.push(profile.sample(basis, axis, random));
        }

        let backgrounds = match form {
            ClusterForm::Dominant => 4,
            ClusterForm::Open | ClusterForm::Paired => 3,
        };
        let strand_heading = TAU * random.unit();
        let strand_axis = tangent_direction(basis, strand_heading);
        let strand_cross = tangent_direction(basis, strand_heading + FRAC_PI_2);
        for index in 0..backgrounds {
            // An uneven group behind one side of the lens supplies distinct
            // galaxy silhouettes at different impact parameters.
            let along = -1.60 + 0.88 * index as f64 + (random.unit() - 0.5) * 0.96;
            let across = 0.38 + 1.28 * random.unit();
            let depth = source_depth * (0.88 + 0.30 * random.unit());
            let position = std::array::from_fn(|i| {
                (axis[i] + einstein_angle * (along * strand_axis[i] + across * strand_cross[i]))
                    * depth
            });
            let source_form = [
                MemberForm::Lenticular,
                MemberForm::Spiral,
                MemberForm::Elliptical,
            ][index % 3];
            let width = (0.123 + 0.089 * random.unit()) * einstein_angle * depth;
            let flux = (5.4 + 8.5 * random.unit()) * (einstein_angle / 0.03).clamp(0.16, 1.0);
            let family = random.unit() as f32;
            let tint = random.unit() as f32;
            let profile = GalaxyProfile {
                position,
                width,
                flux,
                color: galaxy_color(source_form, family, tint),
                form: source_form,
                step: 0.17,
            };
            result.background.push(profile.sample(basis, axis, random));
        }
        result
    }
}

impl GalaxyProfile {
    fn sample(&self, basis: [[f64; 3]; 2], sightline: [f64; 3], random: &mut Random) -> Galaxy {
        let seed = random.0 ^ 0xf3da_7b55_c4a0_2189;
        random.unit();
        let mut random = Random(seed);
        let angle = TAU * random.unit();
        let major = tangent_direction(basis, angle);
        let projected_minor = tangent_direction(basis, angle + FRAC_PI_2);
        let cos_inclination = match self.form {
            MemberForm::Elliptical => 0.53 + 0.31 * random.unit(),
            MemberForm::Lenticular => 0.27 + 0.24 * random.unit(),
            MemberForm::Spiral => 0.55 + 0.36 * random.unit(),
        };
        let sin_inclination = (1.0 - cos_inclination * cos_inclination).sqrt();
        let minor: [f64; 3] = std::array::from_fn(|axis| {
            cos_inclination * projected_minor[axis] + sin_inclination * sightline[axis]
        });
        let normal = cross(major, minor);
        let material = match self.form {
            MemberForm::Elliptical => surface_code(seed, 0, 1),
            MemberForm::Lenticular => (surface_code(seed, 0, 4) & !(3 << 28)) | (1 << 28),
            MemberForm::Spiral => surface_code(seed, 0, 2),
        };
        let structure = SurfaceTexture::new(self.form, &mut random);
        let core_fraction = match self.form {
            MemberForm::Elliptical => 0.22,
            MemberForm::Lenticular => 0.17,
            MemberForm::Spiral => 0.13,
        };
        let nucleus_color = self.color.map(|channel| channel + (1.0 - channel) * 0.56);
        let mut emitters = vec![
            Emitter::new(
                self.position,
                0.076 * self.width,
                core_fraction * 0.34 * self.flux,
                nucleus_color,
            ),
            Emitter::new(
                self.position,
                0.19 * self.width,
                core_fraction * 0.66 * self.flux,
                self.color,
            ),
        ];

        // Overlapping compact kernels sample a continuous light field in the
        // galaxy plane. Staggered rows prevent aligned pixel/sprite seams.
        let cells = (GALAXY_EDGE / self.step).ceil() as i32;
        let mut total_weight = 0.0;
        for row in -cells..=cells {
            for column in -cells..=cells {
                let x = self.step
                    * (f64::from(column)
                        + 0.50 * f64::from(row.rem_euclid(2))
                        + 0.20 * (random.unit() - 0.5));
                let y = self.step * (f64::from(row) + 0.20 * (random.unit() - 0.5));
                let radius = x.hypot(y);
                if radius >= GALAXY_EDGE {
                    continue;
                }

                let (weight, blue_light, nebula_light) = structure.radiance(x, y, radius);
                let color = std::array::from_fn(|axis| {
                    let young_stars = [0.72_f32, 0.87, 1.0];
                    let ionized_gas = [1.0_f32, 0.45, 0.68];
                    let stars = self.color[axis]
                        + (young_stars[axis] - self.color[axis]) * blue_light as f32;
                    stars + (ionized_gas[axis] - stars) * nebula_light as f32
                });
                let position = std::array::from_fn(|axis| {
                    self.position[axis] + self.width * (x * major[axis] + y * minor[axis])
                });
                let kernel_width = self.step * (0.52 + 0.08 * radius / GALAXY_EDGE) * self.width;
                emitters.push(Emitter::new(position, kernel_width, weight, color));
                total_weight += weight;
            }
        }
        let disk_flux = (1.0 - core_fraction) * self.flux;
        for emitter in &mut emitters[2..] {
            emitter.power *= disk_flux / total_weight;
        }
        let compact = std::array::from_fn(|index| {
            if index == 0 {
                return Emitter::new(
                    self.position,
                    0.15 * self.width,
                    core_fraction * self.flux,
                    nucleus_color,
                );
            }
            let shift = (index as f64 - 2.0) * 0.50 * self.width;
            let position = std::array::from_fn(|axis| self.position[axis] + shift * major[axis]);
            let width = self.width * (0.24 + 0.24 * cos_inclination);
            let flux = [0.26, 0.48, 0.26][index - 1] * disk_flux;
            Emitter::new(position, width, flux, self.color)
        });
        Galaxy {
            center: self.position,
            extent: GALAXY_EDGE * self.width,
            power: emitters.iter().map(|emitter| emitter.power).sum(),
            motion_seed: (seed ^ (seed >> 32)) as u32,
            material,
            color: self.color,
            major,
            normal,
            emitters,
            compact,
        }
    }
}

struct SurfaceTexture {
    form: MemberForm,
    phase: [f64; 3],
    winding: f64,
    arm_count: f64,
    dust_density: f64,
}

impl SurfaceTexture {
    fn new(form: MemberForm, random: &mut Random) -> Self {
        let phase = std::array::from_fn(|_| TAU * random.unit());
        let winding = 1.24 + 1.42 * random.unit();
        let arm_count = if random.unit() < 0.26 { 3.0 } else { 2.0 };
        let dust_density = match form {
            MemberForm::Elliptical => 0.14 + 0.24 * random.unit(),
            MemberForm::Lenticular => 0.68 + 0.28 * random.unit(),
            MemberForm::Spiral => 0.38 + 0.46 * random.unit(),
        };
        Self {
            form,
            phase,
            winding,
            arm_count,
            dust_density,
        }
    }

    fn radiance(&self, x: f64, y: f64, radius: f64) -> (f64, f64, f64) {
        let [a, b, c] = self.phase;
        // Interfering, rotated bands produce correlated mottling. Sampling
        // the same function in 3D preserves texture orientation during flight.
        let clouds = (4.1 * x + 3.2 * y + a).sin() * (2.9 * x - 5.2 * y + b).sin();
        let filaments = (7.4 * x - 3.5 * y + c).sin() * (5.9 * x + 7.6 * y + b).sin();
        let knots = (15.8 * x + 9.2 * y + b).sin() * (10.4 * x - 16.3 * y + c).sin();
        let body = (-1.96 * radius).exp();
        let boundary = smoothstep((GALAXY_EDGE - radius) / 0.55);
        let (light, blue_light, nebula_light) = match self.form {
            MemberForm::Elliptical => {
                let envelope = (-2.46 * radius.powf(0.82)).exp();
                (
                    envelope * (1.0 + 0.10 * clouds + 0.09 * filaments + 0.03 * knots),
                    0.0,
                    0.0,
                )
            }
            MemberForm::Lenticular => {
                let profile = body * (0.76 + 0.24 * (-(y / 0.56).powi(2)).exp());
                (
                    profile * (1.0 + 0.23 * clouds + 0.16 * filaments + 0.15 * knots),
                    0.18,
                    0.0,
                )
            }
            MemberForm::Spiral => {
                let angle = y.atan2(x);
                let phase = self.arm_count * (angle - self.winding * (0.22 + radius).ln() + a)
                    + 0.47 * (radius * 4.1 + b).sin()
                    + 0.28 * (angle + radius * 2.3 + c).sin();
                let arm_start = smoothstep((radius - 0.14) / 0.39);
                let arm = light_ridge(phase, 0.81);
                let streak = light_ridge(phase + 0.22, 0.22);
                let spur = light_ridge(phase - 0.46 - 0.32 * clouds, 0.18);
                let inner_dust = light_ridge(phase - 0.20, 0.17);
                let clumps = 0.32 + 0.3 * (filaments + 1.0) + 0.85 * knots.max(0.0);
                let arm_flux = 0.32 * arm + streak * clumps + 0.54 * spur * clouds.max(0.0);
                let star_formation = arm_start * arm_flux * (1.0 - 0.78 * inner_dust);
                (
                    body * (0.08 + 0.18 * (-2.0 * radius).exp() + 5.3 * star_formation),
                    (0.14 + 0.65 * star_formation).min(1.0),
                    0.72 * smoothstep((knots + 0.45 * filaments - 0.54) / 0.55)
                        * streak
                        * arm_start,
                )
            }
        };
        // The spiral already absorbs light along its winding ridges.
        let transmission = if matches!(self.form, MemberForm::Spiral) {
            1.0
        } else {
            let warp = 0.13 + 0.14 * (1.73 * x + c).sin() + 0.062 * x;
            let lane = (-((y - warp) / 0.18).powi(2)).exp()
                * smoothstep((2.12 - x.abs()) / 0.75)
                * (0.82 + 0.16 * clouds);
            1.0 - self.dust_density * lane
        };
        (light * boundary * transmission, blue_light, nebula_light)
    }
}

fn light_ridge(phase: f64, width: f64) -> f64 {
    let distance = (2.0 - 2.0 * phase.cos()) / (width * width);
    1.0 / (1.0 + distance * distance)
}

struct Lens {
    axis: [f64; 3],
    distance: f64,
    strength: f64,
}

impl Lens {
    fn image_bounds(&self, center: [f64; 3], radius: f64) -> (f64, f64) {
        let depth = dot(center, self.axis);
        let far_depth = depth + radius;
        if far_depth <= self.distance || self.strength <= 0.0 {
            return (0.0, 1.0);
        }

        let offset: [f64; 3] = std::array::from_fn(|axis| center[axis] - depth * self.axis[axis]);
        let min_angle = (dot(offset, offset).sqrt() - radius).max(0.0) / far_depth;
        let einstein = self.einstein_angle(far_depth);
        let influence = lens_influence(min_angle / einstein);
        // The softened lens shifts a ray by at most theta / (2c). Use the
        // largest angle and smallest impact parameter the body can reach.
        let shift = influence * far_depth * einstein / (2.0 * LENS_CORE);
        (shift, 1.0 + influence * (MAX_LENS_GAIN - 1.0))
    }

    fn einstein_angle(&self, depth: f64) -> f64 {
        (self.strength * (depth - self.distance) / (self.distance * depth)).sqrt()
    }

    fn images(&self, source: &Emitter, relative: [f64; 3], emit: &mut impl FnMut(ApparentLight)) {
        let distance = dot(relative, relative).max(1.0).sqrt();
        let depth = dot(relative, self.axis);
        let flux = source.power / (distance * distance);
        let angular_width = source.width / distance;

        if depth <= self.distance || self.strength <= 0.0 {
            emit(ApparentLight {
                ray: relative,
                angular_width,
                flux,
                color: source.color,
            });
            return;
        }
        let offset = std::array::from_fn(|axis| relative[axis] / depth - self.axis[axis]);
        let beta = dot(offset, offset).sqrt();
        let einstein = self.einstein_angle(depth);
        let source_radius = beta / einstein;
        let influence = lens_influence(source_radius);
        if influence <= 0.0 {
            emit(ApparentLight {
                ray: relative,
                angular_width,
                flux,
                color: source.color,
            });
            return;
        }
        let (radial_scale, magnification) = softened_image(source_radius);
        let shift = 1.0 + influence * (radial_scale - 1.0);
        let gain = 1.0 + influence * (magnification - 1.0);
        emit(ApparentLight {
            ray: std::array::from_fn(|axis| depth * (self.axis[axis] + shift * offset[axis])),
            angular_width: angular_width * gain.sqrt(),
            flux: flux * gain,
            color: source.color,
        });
    }
}

fn lens_influence(source_radius: f64) -> f64 {
    1.0 - smoothstep((source_radius - 3.2) / 2.0)
}

/// Invert a cored thin lens in units of its point-mass deflection scale.
/// A broad core keeps both Jacobian eigenvalues positive, giving one
/// continuous image even on axis. Differential deflection shears extended
/// galaxy shapes without creating a critical curve or secondary image.
fn softened_image(source_radius: f64) -> (f64, f64) {
    let core_squared = LENS_CORE * LENS_CORE;
    let mut image_radius = source_radius;
    for _ in 0..5 {
        let radius_squared = image_radius * image_radius;
        let denominator = core_squared + radius_squared;
        let radial = 1.0 - (core_squared - radius_squared) / (denominator * denominator);
        let residual = image_radius * (1.0 - 1.0 / denominator) - source_radius;
        image_radius -= residual / radial;
    }
    let radius_squared = image_radius * image_radius;
    let denominator = core_squared + radius_squared;
    let tangential = 1.0 - 1.0 / denominator;
    let radial = 1.0 - (core_squared - radius_squared) / (denominator * denominator);
    (1.0 / tangential, 1.0 / (radial * tangential))
}

fn direct_light(source: &Emitter, ray: [f64; 3], emit: &mut impl FnMut(ApparentLight)) {
    let distance_squared = dot(ray, ray).max(1.0);
    emit(ApparentLight {
        ray,
        angular_width: source.width / distance_squared.sqrt(),
        flux: source.power / distance_squared,
        color: source.color,
    });
}

fn smoothstep(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn tangent_direction(basis: [[f64; 3]; 2], angle: f64) -> [f64; 3] {
    let (sine, cosine) = angle.sin_cos();
    std::array::from_fn(|axis| cosine * basis[0][axis] + sine * basis[1][axis])
}

fn tangent_basis(normal: [f64; 3]) -> [[f64; 3]; 2] {
    let up = if normal[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let first = normalize(cross(up, normal));
    [first, cross(normal, first)]
}

fn cluster_directions(start: [f64; 3], random: &mut Random) -> [[f64; 3]; CLUSTER_COUNT] {
    let phi = 0.5 * (1.0 + 5.0_f64.sqrt());
    let vertices = [
        [0.0, 1.0, phi],
        [0.0, 1.0, -phi],
        [0.0, -1.0, phi],
        [0.0, -1.0, -phi],
        [1.0, phi, 0.0],
        [1.0, -phi, 0.0],
        [-1.0, phi, 0.0],
        [-1.0, -phi, 0.0],
        [phi, 0.0, 1.0],
        [phi, 0.0, -1.0],
        [-phi, 0.0, 1.0],
        [-phi, 0.0, -1.0],
    ];
    let normal = normalize(vertices[0]);
    let template = tangent_basis(normal);
    let sky = tangent_basis(start);
    let roll = TAU * random.unit();
    let across = tangent_direction(sky, roll);
    let upward = tangent_direction(sky, roll + FRAC_PI_2);
    std::array::from_fn(|index| {
        if index == 0 {
            return start;
        }
        let vertex = normalize(vertices[index]);
        let [x, y, z] = [
            dot(vertex, template[0]),
            dot(vertex, template[1]),
            dot(vertex, normal),
        ];
        let direction =
            std::array::from_fn(|axis| x * across[axis] + y * upward[axis] + z * start[axis]);
        let jitter = tangent_direction(tangent_basis(direction), TAU * random.unit());
        let amplitude = 0.12 * random.unit().sqrt();
        normalize(std::array::from_fn(|axis| {
            direction[axis] + amplitude * jitter[axis]
        }))
    })
}

fn normalize(direction: [f64; 3]) -> [f64; 3] {
    let length = dot(direction, direction).sqrt();
    direction.map(|coordinate| coordinate / length)
}

fn cross(first: [f64; 3], second: [f64; 3]) -> [f64; 3] {
    [
        first[1] * second[2] - first[2] * second[1],
        first[2] * second[0] - first[0] * second[2],
        first[0] * second[1] - first[1] * second[0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_encounter_keeps_surface_samples_together_without_changing_distant_light() {
        let view = Camera::default().view();
        let distant = ApparentLight {
            ray: [80.0, 0.0, 600.0],
            angular_width: 0.015,
            flux: 4.0,
            color: [0.8, 0.6, 1.0],
        };
        let far_projection = BodyProjection::new(distant.ray, 9.0, &view);
        let (position, unbent) = far_projection.apply(distant);
        assert_eq!(position, [80.0, 0.0, 600.0]);
        assert_eq!(unbent.angular_width, 0.015);
        assert_eq!(unbent.flux, 4.0);

        let close = ApparentLight {
            ray: [0.8, 0.0, 3.0],
            angular_width: 0.29,
            ..unbent
        };
        let neighbor = ApparentLight {
            ray: [1.4, 0.0, 3.0],
            ..close
        };
        let projection = BodyProjection::new(close.ray, 0.9, &view);
        let (bent, shaped) = projection.apply(close);
        let (neighbor, _) = projection.apply(neighbor);
        assert!(bent[0] > 0.8);
        assert_eq!(bent[2], 3.0);
        assert!((neighbor[0] - bent[0] - 0.6 * projection.encounter.scale).abs() < 1e-12);
        assert!((0.0..0.29).contains(&shaped.angular_width));
        assert!((0.0..4.0).contains(&shaped.flux));
        assert_eq!(shaped.color, [0.8, 0.6, 1.0]);

        let inside = BodyProjection::new([0.1, 0.0, 0.2], 0.9, &view);
        assert_eq!(inside.encounter.transmission, 0.0);
    }

    #[test]
    fn close_cluster_spiral_keeps_its_disk_together_and_fades_before_the_crossing() {
        let mut field = LensField::new(8);
        field.clusters.truncate(1);
        let cluster = &mut field.clusters[0];
        let spiral = cluster.members.swap_remove(3);
        let target = spiral.center;
        let width = spiral.extent / GALAXY_EDGE;
        cluster.members.clear();
        cluster.background.clear();
        cluster.members.push(spiral);

        let distance = dot(target, target).sqrt();
        let heading = target.map(|axis| axis / distance);
        let mut particles = Vec::new();
        for radii in [6.0, 2.0, 0.5] {
            let mut camera = Camera::default();
            camera.step(
                heading,
                [0.0; 3],
                (distance - radii * width) / (36.0 * 9.78),
                10.0,
            );
            camera.look(heading[0].atan2(heading[2]) - 0.065, heading[1].asin());
            particles.clear();
            field.project(&camera, 1920, 1080, &mut particles);
            if radii < 0.75 {
                assert!(particles.is_empty());
                continue;
            }
            assert_eq!(particles.len(), 1);
            assert_ne!(particles[0].surface, 0);
            assert!((particles[0].depth / width as f32 - radii as f32).abs() < 0.1);
            assert!((0.0..=1.0).contains(&particles[0].volume[2]));
            assert!(particles.iter().all(|sample| {
                (sample.center[0] - 960.0).abs() < 350.0 && (sample.center[1] - 540.0).abs() < 260.0
            }));
        }
    }

    #[test]
    fn softened_lens_has_one_continuous_image_without_an_einstein_ring() {
        let mut previous_radius = -1.0;
        for source_radius in [0.0, 0.03, 0.35, 1.08, 2.0, 4.4, 8.0] {
            let (scale, gain) = softened_image(source_radius);
            let radius = scale * source_radius;
            let recovered_source = radius - radius / (radius * radius + LENS_CORE * LENS_CORE);
            assert!((recovered_source - source_radius).abs() < 1e-8);
            assert!(radius > previous_radius);
            assert!((1.0..=3.25).contains(&gain));
            previous_radius = radius;
        }
    }

    #[test]
    fn foreground_is_unchanged_and_background_is_stretched_outward() {
        let lens = Lens {
            axis: [0.0, 0.0, 1.0],
            distance: 45.0e6,
            strength: 50_000.0,
        };
        let foreground = Emitter::new([1.0e6, 0.0, 30.0e6], 1_000.0, 0.5, [1.0; 3]);
        let mut images = Vec::new();
        lens.images(&foreground, foreground.position, &mut |image| {
            images.push(image)
        });
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].ray, foreground.position);
        assert_eq!(images[0].flux, 0.5);
        images.clear();
        let background = Emitter::new([2.0e6, 0.0, 200.0e6], 20_000.0, 1.0, [1.0; 3]);
        lens.images(&background, background.position, &mut |image| {
            images.push(image)
        });
        assert_eq!(images.len(), 1);
        assert!(images[0].ray[0] > background.position[0]);
        assert!(images[0].flux > 1.0);
        assert!(
            images[0].angular_width
                > background.width / dot(background.position, background.position).sqrt()
        );
        images.clear();
        let aligned = Emitter::new([0.0, 0.0, 200.0e6], 20_000.0, 1.0, [1.0; 3]);
        lens.images(&aligned, aligned.position, &mut |image| images.push(image));
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].ray, aligned.position);
    }

    #[test]
    fn cluster_distribution_spans_the_sky_and_varies_by_seed() {
        let first = LensField::new(8);
        let second = LensField::new(23);
        assert_eq!(first.clusters.len(), CLUSTER_COUNT);
        let directions: Vec<_> = first
            .clusters
            .iter()
            .map(|cluster| normalize(cluster.center))
            .collect();
        for (index, direction) in directions.iter().enumerate() {
            assert_ne!(first.clusters[index].center, second.clusters[index].center);
            for other in &directions[index + 1..] {
                assert!(dot(*direction, *other) < 0.7);
            }
        }
        for axis in 0..3 {
            for sign in [-1.0, 1.0] {
                assert!(
                    directions
                        .iter()
                        .any(|direction| direction[axis] * sign > 0.72)
                );
            }
        }
    }

    #[test]
    fn initial_view_contains_sharp_cluster_members_and_lensed_profiles() {
        let field = LensField::new(8);
        let mut particles = Vec::new();
        field.project(&Camera::default(), 1920, 1080, &mut particles);
        assert!(particles.len() > 350);
        assert!(particles.iter().all(|particle| {
            particle.center.iter().all(|value| value.is_finite())
                && particle
                    .radii
                    .iter()
                    .all(|&radius| (0.41..=7.5).contains(&radius))
                && particle
                    .color
                    .iter()
                    .all(|&value| (0.0..=1.0).contains(&value))
        }));
        let blue = particles
            .iter()
            .filter(|particle| particle.color[2] > particle.color[0]);
        assert!(blue.count() > 200);
    }

    #[test]
    fn cluster_spirals_skip_the_cross_disk_dust_lane() {
        let x: f64 = 0.8;
        let y = 0.32;
        let radius = x.hypot(y);
        let mut texture = SurfaceTexture {
            form: MemberForm::Spiral,
            phase: [0.0; 3],
            winding: 1.5,
            arm_count: 2.0,
            dust_density: 0.0,
        };
        let clear = texture.radiance(x, y, radius);
        assert!(clear.0 > 0.0);
        texture.dust_density = 0.8;
        assert_eq!(texture.radiance(x, y, radius), clear);

        for form in [MemberForm::Elliptical, MemberForm::Lenticular] {
            texture.form = form;
            let dimmed = texture.radiance(x, y, radius).0;
            texture.dust_density = 0.0;
            assert!(dimmed < 0.65 * texture.radiance(x, y, radius).0);
            texture.dust_density = 0.8;
        }
    }

    #[test]
    fn surface_samples_conserve_flux_and_resolve_details_at_higher_resolution() {
        let position = [0.0, 0.0, 32.0e6];
        let profile = GalaxyProfile {
            position,
            width: 220_000.0,
            flux: 22.0,
            color: [0.64, 0.76, 1.0],
            form: MemberForm::Spiral,
            step: 0.235,
        };
        let galaxy = profile.sample(
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            [0.0, 0.0, 1.0],
            &mut Random(92),
        );
        let flux: f64 = galaxy
            .emitters
            .iter()
            .map(|emitter| emitter.power / dot(emitter.position, emitter.position))
            .sum();
        assert!((flux - profile.flux).abs() < 1e-10);
        for detail in [0.0, 0.41, 1.0] {
            let mut blended_flux = 0.0;
            galaxy.visit((1.0, detail), |emitter, weight| {
                blended_flux += weight * emitter.power / dot(emitter.position, emitter.position);
            });
            assert!((blended_flux - profile.flux).abs() < 1e-10);
        }
        let nucleus = &galaxy.emitters[0];
        let light = ApparentLight {
            ray: nucleus.position,
            angular_width: nucleus.width / position[2],
            flux: nucleus.power / dot(position, position),
            color: nucleus.color,
        };
        let focal = REFERENCE_HEIGHT * 0.5 / HALF_VERTICAL_FOV.tan();
        let hd = light.profile(focal, 1.0).0;
        let uhd = light.profile(2.0 * focal, 2.0).0;
        assert!(uhd > hd && uhd < 1.75 * hd);
    }

    #[test]
    fn seeded_motion_preserves_initial_positions_and_rotates_inside_the_moving_extent() {
        let field = LensField::new(8);
        let galaxy = &field.clusters[0].members[3];
        let view = Camera::default().view();
        let initial_motion = Motion::new(0.0);
        let initial_center = galaxy.relative_center(&view, initial_motion, [0.0; 3]);
        assert_eq!(initial_center, galaxy.center);
        galaxy.visit_moving(
            (1.0, 1.0),
            initial_center,
            &view,
            initial_motion,
            |emitter, position, weight| {
                assert_eq!(position, emitter.position);
                assert_eq!(weight, 1.0);
            },
        );

        let motion = Motion::new(17.25);
        let center = galaxy.relative_center(&view, motion, [0.0; 3]);
        let displacement = std::array::from_fn(|axis| center[axis] - initial_center[axis]);
        assert_ne!(center, initial_center);
        assert!(dot(displacement, displacement).sqrt() <= 0.38 * galaxy.extent);
        let mut rotated = false;
        galaxy.visit_moving((1.0, 1.0), center, &view, motion, |emitter, position, _| {
            let before = std::array::from_fn(|axis| emitter.position[axis] - galaxy.center[axis]);
            let after = std::array::from_fn(|axis| position[axis] - center[axis]);
            let radius = dot(before, before).sqrt();
            let moved_radius = dot(after, after).sqrt();
            assert!((radius - moved_radius).abs() < 1e-6);
            assert!(moved_radius <= galaxy.extent);
            rotated |= radius > 0.25 * galaxy.extent && dot(before, after) < 0.99 * radius * radius;
        });
        assert!(rotated);

        let bounds = ScreenBounds {
            half: [950.0, 522.5],
            horizontal_tangent: 1.0,
            vertical_tangent: 0.55,
            pixel_area: 1.0,
            focal: 950.0,
        };
        let edge_depth = 35.0e6;
        let outside = [edge_depth + 2.5 * galaxy.extent, 0.0, edge_depth];
        let entering = [edge_depth + 1.7 * galaxy.extent, 0.0, edge_depth];
        assert_eq!(bounds.visibility(galaxy, outside, &view, 0.0, 1.0).0, 0.0);
        assert!(bounds.visibility(galaxy, entering, &view, 0.0, 1.0).0 > 0.0);
    }

    #[test]
    fn distant_cluster_texture_fades_as_a_body_before_visiting_its_tiles() {
        fn camera_looking_home(distance: f64) -> Camera {
            let mut camera = Camera::default();
            camera.step([1.0, 0.0, 0.0], [0.0; 3], distance / 36_000.0, 1000.0);
            camera.look(-FRAC_PI_2, 0.0);
            camera
        }

        let field = LensField::new(8);
        let mut particles = Vec::new();
        field.project(&camera_looking_home(0.94e9), 1920, 1080, &mut particles);
        assert!((1_000..15_000).contains(&particles.len()));
        particles.clear();
        field.project(&camera_looking_home(35.9e9), 1920, 1080, &mut particles);
        assert!(particles.len() < 1_000);
    }
}

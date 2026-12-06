//! Projection and compositing inputs shared by native and web formation flight.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use pixshell_formation::volume::{Projection, Volume};
use pixshell_formation::{Family, Recipe};

use crate::astronomy::HALF_VERTICAL_FOV;
use crate::camera::{Camera, SECTOR_SIZE, dot};
use crate::encounter::Encounter;
use crate::render::{ProjectedStar, stabilize_compact_emitters};

pub(crate) fn render_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A resolved disk takes over only where the detector can start showing arm
/// structure. Both representations use this transition at the same camera pose.
pub(crate) fn detail_visibility(family: Family, pixel_radius: f64, _height: u32) -> f32 {
    let visibility = if matches!(family, Family::Spiral | Family::BarredSpiral) {
        ((pixel_radius - 1.5) / 4.0).clamp(0.0, 1.0) as f32
    } else {
        ((pixel_radius - 0.6) / 1.4).clamp(0.0, 1.0) as f32
    };
    visibility * visibility * (3.0 - 2.0 * visibility)
}

#[derive(Clone, Copy)]
pub(crate) struct Preview<'a> {
    pub(crate) revision: u64,
    pub(crate) volume: &'a Volume,
    pub(crate) projection: Projection,
    pub(crate) bounds: [u32; 4],
    pub(crate) intensity: f32,
    pub(crate) exposure: f32,
}

pub(crate) struct FieldLayer<'a> {
    pub(crate) preview: Preview<'a>,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

pub(crate) fn field_layers<'a>(
    mut previews: Vec<(Preview<'a>, f32)>,
    distant: &[ProjectedStar],
    stars: &mut Vec<ProjectedStar>,
) -> Vec<FieldLayer<'a>> {
    previews.sort_by(|first, second| second.1.total_cmp(&first.1));
    let mut next = 0;
    let mut layers = Vec::with_capacity(previews.len());
    for (preview, depth) in previews {
        // A disc's residual unresolved light shares its volume's depth. Add
        // it in front of that volume so extinction does not darken it twice.
        let boundary = next + distant[next..].partition_point(|object| object.depth > depth);
        stars.extend_from_slice(&distant[next..boundary]);
        let start = stars.len();
        preview.append_stars(stars);
        layers.push(FieldLayer {
            preview,
            start,
            end: stars.len(),
        });
        next = boundary;
    }
    stars.extend_from_slice(&distant[next..]);
    layers
}

pub(crate) struct FormationFrustum {
    slopes: [f64; 2],
    plane_lengths: [f64; 2],
}

impl FormationFrustum {
    pub(crate) fn new(slopes: [f64; 2]) -> Self {
        Self {
            slopes,
            plane_lengths: slopes.map(|slope| slope.hypot(1.0)),
        }
    }

    pub(crate) fn intersects(&self, center: [f64; 3], radius: f64) -> bool {
        // Test a sphere against the perspective planes in camera space.
        // Dividing by forward depth can give a sideways body an unbounded
        // projected rectangle as its center approaches the camera's horizon.
        (0..2).all(|axis| {
            center[axis].abs() <= self.slopes[axis] * center[2] + radius * self.plane_lengths[axis]
        })
    }
}

impl Preview<'_> {
    pub(crate) fn append_stars(&self, emitters: &mut Vec<ProjectedStar>) {
        let [left, top, right, bottom] = self.bounds.map(|coordinate| coordinate as f32);
        let start = emitters.len();
        emitters.extend(
            self.volume
                .project_points(self.projection)
                .filter_map(|point| {
                    let [x, y] = point.center;
                    let edge = point.sigma * 3.0 + 0.5;
                    if x + edge < left || x - edge >= right || y + edge < top || y - edge >= bottom
                    {
                        return None;
                    }
                    Some(ProjectedStar::gaussian(
                        point.center,
                        [point.sigma; 2],
                        point
                            .color
                            .map(|value| value * self.intensity * self.exposure),
                    ))
                }),
        );
        stabilize_compact_emitters(&mut emitters[start..]);
    }
}

#[derive(Clone)]
pub(crate) struct Placement {
    sector: [i64; 3],
    anchor: [f64; 3],
    offset: [f64; 3],
    axes: [[f64; 3]; 3],
    recipe: Recipe,
    volume: Arc<Volume>,
    revision: u64,
    pub(crate) seconds: f64,
}

impl Placement {
    pub(crate) fn beside_route(
        recipe: Recipe,
        volume: Arc<Volume>,
        revision: u64,
        camera: &Camera,
    ) -> Self {
        let radius = f64::from(recipe.scale_light_years);
        let view = camera.view();
        Self::from_offset(
            recipe,
            volume,
            revision,
            camera.sector_position(),
            std::array::from_fn(|axis| {
                radius * (7.5 * view.forward[axis] + 1.65 * view.right[axis])
            }),
            [
                view.right.map(|value| -value),
                view.up,
                view.forward.map(|value| -value),
            ],
        )
    }

    pub(crate) fn from_offset(
        recipe: Recipe,
        volume: Arc<Volume>,
        revision: u64,
        (sector, anchor): ([i64; 3], [f64; 3]),
        offset: [f64; 3],
        axes: [[f64; 3]; 3],
    ) -> Self {
        Self {
            sector,
            anchor,
            offset,
            axes,
            recipe,
            volume,
            revision,
            seconds: 0.0,
        }
    }

    pub(crate) fn project(
        &self,
        camera: &Camera,
        [width, height]: [u32; 2],
        seconds: f64,
    ) -> Option<(Preview<'_>, f32)> {
        let (sector, local) = camera.sector_position();
        let camera_view = camera.view();
        let pose = self.recipe.motion.pose_at(seconds);
        let radius = f64::from(self.recipe.scale_light_years);
        let world_relative: [f64; 3] = std::array::from_fn(|axis| {
            let sector_delta = i128::from(self.sector[axis]) - i128::from(sector[axis]);
            (sector_delta as f64 * SECTOR_SIZE + self.anchor[axis]) - local[axis]
                + self.offset[axis]
                + f64::from(pose.orbit_offset_light_years[0]) * self.axes[0][axis]
                + f64::from(pose.orbit_offset_light_years[1]) * self.axes[1][axis]
                + f64::from(pose.orbit_offset_light_years[2]) * self.axes[2][axis]
        });
        let camera_axes = [camera_view.right, camera_view.up, camera_view.forward];
        let encounter = Encounter::new(camera_axes.map(|axis| dot(world_relative, axis)), radius);
        let apparent_radius = radius * encounter.scale;
        let depth = encounter.center[2];
        let weight = pose.intensity * encounter.transmission as f32;
        if depth <= 0.0 || apparent_radius <= 0.0 || weight <= 0.0 {
            return None;
        }
        let focal = f64::from(height) * 0.5 / HALF_VERTICAL_FOV.tan();
        let pixel_radius = focal * apparent_radius / depth;
        let visibility = detail_visibility(self.recipe.family, pixel_radius, height);
        if visibility == 0.0 {
            return None;
        }
        let half = [f64::from(width) * 0.5, f64::from(height) * 0.5];
        let enclosing_radius = apparent_radius * 3.0_f64.sqrt();
        let frustum = FormationFrustum::new(half.map(|edge| edge / focal));
        if !frustum.intersects(encounter.center, enclosing_radius) {
            return None;
        }
        let center = [
            f64::from(width) * 0.5 + focal * encounter.center[0] / depth,
            f64::from(height) * 0.5 - focal * encounter.center[1] / depth,
        ];
        let extent = focal
            * enclosing_radius
            * (1.0 + encounter.center[0].abs().max(encounter.center[1].abs()) / depth)
            / (depth - enclosing_radius).max(apparent_radius);
        let bounds = [
            (center[0] - extent).floor().clamp(0.0, f64::from(width)) as u32,
            (center[1] - extent).floor().clamp(0.0, f64::from(height)) as u32,
            (center[0] + extent).ceil().clamp(0.0, f64::from(width)) as u32,
            (center[1] + extent).ceil().clamp(0.0, f64::from(height)) as u32,
        ];
        if bounds[0] >= bounds[2] || bounds[1] >= bounds[3] {
            return None;
        }
        let (sin, cos) = f64::from(pose.rotation_radians).sin_cos();
        let axes = [
            std::array::from_fn(|axis| cos * self.axes[0][axis] + sin * self.axes[1][axis]),
            std::array::from_fn(|axis| -sin * self.axes[0][axis] + cos * self.axes[1][axis]),
            self.axes[2],
        ];
        let local_direction = |world| axes.map(|axis| dot(axis, world));
        let apparent_relative: [f64; 3] = std::array::from_fn(|axis| {
            encounter.center[0] * camera_view.right[axis]
                + encounter.center[1] * camera_view.up[axis]
                + depth * camera_view.forward[axis]
        });
        let projection = Projection {
            eye: local_direction(apparent_relative).map(|value| (-value / apparent_radius) as f32),
            forward: local_direction(camera_view.forward).map(|value| value as f32),
            right_per_pixel: local_direction(camera_view.right).map(|value| (value / focal) as f32),
            up_per_pixel: local_direction(camera_view.up).map(|value| (-value / focal) as f32),
            center: [width as f32 * 0.5, height as f32 * 0.5],
        };
        Some((
            Preview {
                revision: self.revision,
                volume: &self.volume,
                projection,
                bounds,
                intensity: weight * visibility,
                exposure: 1.0,
            },
            depth as f32,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_does_not_extinguish_its_own_unresolved_light() {
        let camera = Camera::default();
        let recipe = Recipe::elliptical("layer-order", 71);
        let volume =
            Arc::new(Volume::build(&pixshell_formation::compile(&recipe).unwrap(), 24).unwrap());
        let placement = Placement::beside_route(recipe, volume, 0, &camera);
        let (preview, depth) = placement.project(&camera, [640, 360], 0.0).unwrap();
        let particles = [depth * 2.0, depth, depth * 0.5].map(|depth| {
            let mut projected = ProjectedStar::gaussian([320.0, 180.0], [1.0; 2], [1.0; 3]);
            projected.depth = depth;
            projected
        });
        let mut ordered = Vec::new();
        let layers = field_layers(vec![(preview, depth)], &particles, &mut ordered);
        assert_eq!(layers[0].start, 1);
        assert!(layers[0].end - layers[0].start > 1);
        assert!(
            ordered[layers[0].start]
                .color
                .iter()
                .any(|&value| value > 0.0)
        );
        assert_eq!(ordered[layers[0].end].depth, depth);
    }

    #[test]
    fn perspective_tracks_the_third_local_orbit_axis() {
        let mut recipe = Recipe::elliptical("orbital-projection", 80);
        recipe.scale_light_years = 1_000.0;
        recipe.motion.orbit_period_seconds = 20.0;
        recipe.motion.orbit_radius_light_years = 3_000.0;
        recipe.motion.orbit_axis_ratio = 0.5;
        recipe.motion.orbit_inclination_radians = std::f32::consts::FRAC_PI_2;
        let volume =
            Arc::new(Volume::build(&pixshell_formation::compile(&recipe).unwrap(), 24).unwrap());
        let mut camera = Camera::default();
        camera.look(0.7, -0.45);
        let view = camera.view();
        let object = Placement::from_offset(
            recipe,
            volume,
            0,
            camera.sector_position(),
            view.forward.map(|component| component * 100_000.0),
            [view.right, view.up, view.forward],
        );
        for (time, expected_depth) in [
            (0.0, 100_000.0),
            (5.0, 101_500.0),
            (15.0, 98_500.0),
            (20.0, 100_000.0),
        ] {
            let (_, depth) = object.project(&camera, [1920, 1080], time).unwrap();
            assert_eq!(depth, expected_depth);
        }
    }
}

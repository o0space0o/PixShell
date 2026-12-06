//! Projection and compositing inputs shared by native and web formation flight.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use pixshell_formation::Recipe;
use pixshell_formation::volume::{Projection, Volume};

use crate::astronomy::HALF_VERTICAL_FOV;
use crate::camera::{Camera, SECTOR_SIZE, dot};
use crate::encounter::Encounter;
use crate::render::{ProjectedStar, stabilize_compact_emitters};

pub(crate) fn render_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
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
            sector_delta as f64 * SECTOR_SIZE
                + (self.anchor[axis] - local[axis])
                + self.offset[axis]
                + f64::from(pose.orbit_offset_light_years[0]) * self.axes[0][axis]
                + f64::from(pose.orbit_offset_light_years[1]) * self.axes[1][axis]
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
        let visibility = ((pixel_radius - 0.6) / 1.4).clamp(0.0, 1.0) as f32;
        if visibility == 0.0 {
            return None;
        }
        let center = [
            f64::from(width) * 0.5 + focal * encounter.center[0] / depth,
            f64::from(height) * 0.5 - focal * encounter.center[1] / depth,
        ];
        let enclosing_radius = apparent_radius * 3.0_f64.sqrt();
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
                intensity: weight * visibility * visibility * (3.0 - 2.0 * visibility),
                exposure: 1.0,
            },
            depth as f32,
        ))
    }
}

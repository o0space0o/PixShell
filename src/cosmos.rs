use std::collections::HashMap;
use std::mem::size_of;
use std::sync::Mutex;
use std::thread;

use crate::astronomy::{HALF_VERTICAL_FOV, Random};
use crate::camera::{Camera, REGION_SIZE, View, dot};
use crate::encounter::Encounter;
use crate::formation::{expanded_identity, region_identity};
use crate::galaxy_profile::{Footprint, GalaxyProfile, MAX_ORBIT_DISPLACEMENT, PROFILE_MARGIN};
use crate::motion::Motion;
use crate::render::ProjectedStar;

const VIEW_RADIUS: f64 = 9.5e9;
const FADE_START: f64 = 7.3e9;
const INNER_SURVEY: f64 = 12.3e9;
const OUTER_SURVEY: f64 = 15.5e9;
const REFERENCE_DISTANCE: f64 = 4.0e9;
const NEIGHBOR_SPAN: i64 = 1 + ((VIEW_RADIUS + MAX_ORBIT_DISPLACEMENT) / REGION_SIZE) as i64;
const WORLD_HALF_CELLS: i64 = 32;
const CATALOG_WORKERS: usize = 8;
const LOCAL_UNIT: f64 = REGION_SIZE / (u32::MAX as f64 + 1.0);

type RegionKey = [i64; 3];

#[derive(Clone, Debug, PartialEq)]
struct Galaxy {
    // A region contains exactly 2^32 half-light-year position steps.
    local: [u32; 3],
    profile: GalaxyProfile,
}

struct CatalogSlab {
    offsets: Vec<u32>,
    galaxies: Vec<Galaxy>,
}

/// A preloaded survey surrounded by the same generator at signed region keys.
pub struct Cosmos {
    seed: u64,
    half_cells: i64,
    side: usize,
    slab_width: usize,
    slabs: Vec<CatalogSlab>,
    expansion: Mutex<Expansion>,
}

#[derive(Default)]
struct Expansion {
    center: Option<RegionKey>,
    regions: HashMap<RegionKey, Vec<Galaxy>>,
    spare: Vec<Vec<Galaxy>>,
}

impl Expansion {
    fn recenter(&mut self, center: RegionKey) {
        if self.center == Some(center) {
            return;
        }
        self.center = Some(center);
        self.retain_regions(|key| {
            key.iter()
                .zip(center)
                .all(|(&axis, origin)| axis.abs_diff(origin) <= NEIGHBOR_SPAN as u64)
        });
    }

    fn retain_regions(&mut self, mut retain: impl FnMut(&RegionKey) -> bool) {
        self.regions.retain(|key, galaxies| {
            let keep = retain(key);
            if !keep {
                galaxies.clear();
                self.spare.push(std::mem::take(galaxies));
            }
            keep
        });
    }

    fn region(&mut self, seed: u64, key: RegionKey) -> &[Galaxy] {
        self.regions.entry(key).or_insert_with(|| {
            let mut galaxies = self.spare.pop().unwrap_or_default();
            let plan = plan_region(seed, key);
            galaxies.reserve(usize::from(plan.count));
            generate_region(seed, key, plan, &mut galaxies);
            galaxies
        })
    }
}

impl Cosmos {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(seed: u64) -> Self {
        Self::build(seed, WORLD_HALF_CELLS)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn new(seed: u64) -> Self {
        // The browser visits the same coordinates through the bounded
        // expansion cache without reserving the native startup catalog.
        Self {
            seed,
            half_cells: 0,
            side: 0,
            slab_width: 0,
            slabs: Vec::new(),
            expansion: Mutex::default(),
        }
    }

    fn build(seed: u64, half_cells: i64) -> Self {
        let side = (2 * half_cells) as usize;
        let workers = thread::available_parallelism()
            .map_or(1, usize::from)
            .min(CATALOG_WORKERS);
        let slab_width = side.div_ceil(workers);
        let slabs = thread::scope(|scope| {
            let handles: Vec<_> = (0..side)
                .step_by(slab_width)
                .map(|start| {
                    let end = (start + slab_width).min(side);
                    scope.spawn(move || build_slab(seed, half_cells, side, start, end))
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().expect("universe generation worker failed"))
                .collect()
        });
        Self {
            seed,
            half_cells,
            side,
            slab_width,
            slabs,
            expansion: Mutex::default(),
        }
    }

    pub(crate) fn catalog_stats(&self) -> (usize, usize, usize) {
        self.slabs.iter().fold(
            (0, 0, self.slabs.capacity() * size_of::<CatalogSlab>()),
            |(regions, galaxies, bytes), slab| {
                let occupied = slab
                    .offsets
                    .windows(2)
                    .filter(|pair| pair[0] != pair[1])
                    .count();
                (
                    regions + occupied,
                    galaxies + slab.galaxies.len(),
                    bytes
                        + slab.offsets.capacity() * size_of::<u32>()
                        + slab.galaxies.capacity() * size_of::<Galaxy>(),
                )
            },
        )
    }

    fn preloaded_region(&self, key: RegionKey) -> Option<&[Galaxy]> {
        if key
            .iter()
            .any(|&axis| !(-self.half_cells..self.half_cells).contains(&axis))
        {
            return None;
        }
        let [x, y, z] = key.map(|axis| (axis + self.half_cells) as usize);
        let slab = &self.slabs[x / self.slab_width];
        let index = ((x % self.slab_width) * self.side + y) * self.side + z;
        let region = &slab.galaxies[slab.offsets[index] as usize..slab.offsets[index + 1] as usize];
        (!region.is_empty() || intersects_preload(key, self.half_cells)).then_some(region)
    }

    #[cfg(test)]
    pub fn project(
        &self,
        camera: &Camera,
        width: u32,
        height: u32,
        particles: &mut Vec<ProjectedStar>,
    ) {
        self.project_at(camera, width, height, particles, Motion::new(0.0));
    }

    pub fn project_at(
        &self,
        camera: &Camera,
        width: u32,
        height: u32,
        particles: &mut Vec<ProjectedStar>,
        motion: Motion,
    ) {
        self.project_region(
            camera.region(),
            [width, height],
            &camera.view(),
            particles,
            motion,
        );
    }

    fn project_region(
        &self,
        (key, local): (RegionKey, [f64; 3]),
        [width, height]: [u32; 2],
        view: &View,
        particles: &mut Vec<ProjectedStar>,
        motion: Motion,
    ) {
        let cell_padding = if motion.is_static() {
            0.0
        } else {
            MAX_ORBIT_DISPLACEMENT
        };
        if width == 0
            || height == 0
            || survey_distance(key, local) + VIEW_RADIUS + cell_padding <= INNER_SURVEY
        {
            return;
        }
        let first = key.map(|axis| axis.saturating_sub(NEIGHBOR_SPAN));
        let last = key.map(|axis| axis.saturating_add(NEIGHBOR_SPAN));
        let projection = CatalogProjection::new([width, height], view, motion);
        let mut expansion = self.expansion.lock().expect("universe cache lock poisoned");
        expansion.recenter(key);
        let relative_corner = |region: RegionKey| {
            std::array::from_fn(|axis| {
                (region[axis] - key[axis]) as f64 * REGION_SIZE - local[axis]
            })
        };

        // Fixed global key order preserves particle order across camera boundaries.
        for region_x in first[0]..=last[0] {
            for region_y in first[1]..=last[1] {
                for region_z in first[2]..=last[2] {
                    let region = [region_x, region_y, region_z];
                    let corner = relative_corner(region);
                    if projection.region_visible(corner) {
                        let galaxies = self
                            .preloaded_region(region)
                            .unwrap_or_else(|| expansion.region(self.seed, region));
                        projection.region(corner, galaxies, particles);
                    }
                }
            }
        }
        let pressure = motion.cache_pressure();
        if pressure > 0.0 {
            // Trim unused storage. Visible, reusable, and generated regions
            // keep their exact positions and full rendering at every level.
            let span = NEIGHBOR_SPAN as usize * 2 + 1;
            let limit = span + (((span * span - span) as f32) * (1.0 - pressure)).round() as usize;
            expansion.spare.truncate(limit);
        }
    }
}

struct CatalogProjection<'a> {
    half: [f64; 2],
    focal: f64,
    pixel_scale: f64,
    limits: [f64; 2],
    half_cell: f64,
    cell_radius: f64,
    motion_padding: f64,
    motion: Motion,
    view: &'a View,
}

impl<'a> CatalogProjection<'a> {
    fn new([width, height]: [u32; 2], view: &'a View, motion: Motion) -> Self {
        let half = [f64::from(width) * 0.5, f64::from(height) * 0.5];
        let focal = half[1] / HALF_VERTICAL_FOV.tan();
        let pixel_scale = (f64::from(height) / 1080.0).max(1.0);
        let margin = PROFILE_MARGIN * pixel_scale;
        let limits = half.map(|axis| (axis + margin) / focal);
        let half_cell = REGION_SIZE * 0.5;
        let motion_padding = if motion.is_static() {
            0.0
        } else {
            MAX_ORBIT_DISPLACEMENT
        };
        let cell_radius = half_cell * 3.0_f64.sqrt() + motion_padding;
        Self {
            half,
            focal,
            pixel_scale,
            limits,
            half_cell,
            cell_radius,
            motion_padding,
            motion,
            view,
        }
    }

    fn region_visible(&self, corner: [f64; 3]) -> bool {
        let nearest = corner.map(|axis| axis.max(-axis - REGION_SIZE).max(0.0));
        if dot(nearest, nearest) >= (VIEW_RADIUS + self.motion_padding).powi(2) {
            return false;
        }
        let center = corner.map(|axis| axis + self.half_cell);
        let far = dot(center, self.view.forward) + self.cell_radius;
        far > 0.0
            && dot(center, self.view.right).abs() <= far * self.limits[0] + self.cell_radius
            && dot(center, self.view.up).abs() <= far * self.limits[1] + self.cell_radius
    }

    fn region(&self, corner: [f64; 3], galaxies: &[Galaxy], particles: &mut Vec<ProjectedStar>) {
        const RADIUS_SQUARED: f64 = VIEW_RADIUS * VIEW_RADIUS;
        let Self {
            half,
            focal,
            pixel_scale,
            limits,
            motion,
            view,
            ..
        } = *self;
        if galaxies.is_empty() {
            return;
        }
        let basis = [view.right, view.up, view.forward];
        for galaxy in galaxies {
            let mut relative = std::array::from_fn(|axis| {
                corner[axis] + f64::from(galaxy.local[axis]) * LOCAL_UNIT
            });
            let mut position = basis.map(|axis| dot(relative, axis));
            if !motion.is_static() {
                // Membership stays with the original cell. The expanded cell
                // and object bounds retain galaxies that orbit into the view.
                let padding = galaxy.profile.motion_padding();
                let far = position[2] + padding;
                if far <= 0.0
                    || position[0].abs() > far * limits[0] + padding
                    || position[1].abs() > far * limits[1] + padding
                    || dot(relative, relative) >= (VIEW_RADIUS + padding).powi(2)
                {
                    continue;
                }
                let offset = galaxy.profile.motion_offset(motion);
                relative = std::array::from_fn(|axis| relative[axis] + offset[axis]);
                position = std::array::from_fn(|axis| position[axis] + dot(offset, basis[axis]));
            }
            let [x, y, depth] = position;
            if depth <= 0.0 {
                continue;
            }
            if x.abs() > depth * limits[0] || y.abs() > depth * limits[1] {
                continue;
            }
            let distance_squared = dot(relative, relative);
            if distance_squared >= RADIUS_SQUARED {
                continue;
            }
            let distance = distance_squared.max(1.0).sqrt();
            let encounter = Encounter::new([x, y, depth], galaxy.profile.radius);
            if encounter.transmission == 0.0 {
                continue;
            }
            let safe_distance = encounter.distance(distance);
            let fade = 1.0 - smoothstep((distance - FADE_START) / (VIEW_RADIUS - FADE_START));
            galaxy.profile.project_at(
                Footprint {
                    half,
                    focal,
                    scale: pixel_scale,
                    body: focal * galaxy.profile.radius / safe_distance,
                    transmission: encounter.transmission * fade,
                },
                view,
                encounter.center,
                (REFERENCE_DISTANCE / safe_distance).powi(2),
                particles,
                motion,
            );
        }
    }
}

#[derive(Clone, Copy, Default)]
struct RegionPlan {
    count: u16,
    two_groups: bool,
    blended: bool,
}

fn build_slab(seed: u64, half_cells: i64, side: usize, start: usize, end: usize) -> CatalogSlab {
    let rows = (end - start) * side * side;
    let mut plans = Vec::with_capacity(rows);
    for x in start..end {
        for y in 0..side {
            for z in 0..side {
                let key = [x, y, z].map(|index| index as i64 - half_cells);
                plans.push(if intersects_preload(key, half_cells) {
                    plan_region(seed, key)
                } else {
                    RegionPlan::default()
                });
            }
        }
    }

    let galaxy_capacity = plans.iter().map(|plan| usize::from(plan.count)).sum();
    let mut galaxies = Vec::with_capacity(galaxy_capacity);
    let mut offsets = Vec::with_capacity(rows + 1);
    offsets.push(0);
    for (index, plan) in plans.into_iter().enumerate() {
        if plan.count != 0 {
            let x = start + index / (side * side);
            let y = index / side % side;
            let z = index % side;
            let key = [x, y, z].map(|coordinate| coordinate as i64 - half_cells);
            generate_region(seed, key, plan, &mut galaxies);
        }
        offsets.push(u32::try_from(galaxies.len()).expect("universe slab exceeds its index size"));
    }
    CatalogSlab { offsets, galaxies }
}

fn nearest_to_origin(key: RegionKey) -> [f64; 3] {
    key.map(|axis| {
        let nearest_edge = axis.unsigned_abs() - u64::from(axis < 0);
        nearest_edge as f64
    })
}

fn intersects_preload(key: RegionKey, half_cells: i64) -> bool {
    let nearest = nearest_to_origin(key);
    dot(nearest, nearest) < (half_cells as f64).powi(2)
}

fn plan_region(seed: u64, key: RegionKey) -> RegionPlan {
    let mut blended = false;
    if key.iter().all(|axis| axis.unsigned_abs() <= 9) {
        let nearest = nearest_to_origin(key).map(|axis| axis * REGION_SIZE);
        let farthest = nearest.map(|axis| axis + REGION_SIZE);
        if dot(farthest, farthest) <= INNER_SURVEY.powi(2) {
            return RegionPlan::default();
        }
        blended = dot(nearest, nearest) < OUTER_SURVEY.powi(2);
    }

    let density = 0.65 * lattice_density(seed, key, 7) + 0.35 * lattice_density(seed, key, 3);
    RegionPlan {
        count: 58 + (268.0 * density * density).round() as u16,
        two_groups: density > 0.52,
        blended,
    }
}

fn generate_region(seed: u64, key: RegionKey, plan: RegionPlan, galaxies: &mut Vec<Galaxy>) {
    let count = usize::from(plan.count);
    if count == 0 {
        return;
    }
    let diffuse_count = 7 * count / 8;
    let mut random = Random(hash_key(seed ^ 0xf643_1b31_aed8_6afb, key));
    let corner = if plan.blended {
        key.map(|axis| axis as f64 * REGION_SIZE)
    } else {
        [0.0; 3]
    };
    let side = (2 * WORLD_HALF_CELLS) as u32;
    let cell = key
        .iter()
        .all(|&axis| (-WORLD_HALF_CELLS..WORLD_HALF_CELLS).contains(&axis))
        .then(|| {
            let [x, y, z] = key.map(|axis| (axis + WORLD_HALF_CELLS) as u32);
            (x * side + y) * side + z
        });
    let material_seed = if cell.is_some() {
        seed
    } else {
        hash_key(seed ^ 0x4ab3_b932_7683_de61, key)
    };
    let mut add = |local: [f64; 3], ordinal: usize, random: &mut Random| {
        random.unit();
        let blend = if plan.blended {
            let position = std::array::from_fn(|axis| corner[axis] + local[axis]);
            let distance = dot(position, position).sqrt();
            smoothstep((distance - INNER_SURVEY) / (OUTER_SURVEY - INNER_SURVEY))
        } else {
            1.0
        };
        if blend > 0.0 {
            let mut appearance = Random(random.0 ^ 0x5184_9706_ad23_65f8);
            galaxies.push(Galaxy {
                local: pack_local(local),
                profile: GalaxyProfile::new(
                    REFERENCE_DISTANCE,
                    unit_direction(&mut appearance),
                    2.0 * blend,
                    &mut appearance,
                    material_seed,
                    match cell {
                        Some(cell) => region_identity(cell, ordinal as u32),
                        None => expanded_identity(ordinal as u32),
                    },
                ),
            });
        }
    };

    for ordinal in 0..diffuse_count {
        let local = std::array::from_fn(|_| random.unit() * REGION_SIZE);
        add(local, ordinal, &mut random);
    }

    let groups = 1 + usize::from(plan.two_groups);
    for group in 0..groups {
        let begin = diffuse_count + group * (count - diffuse_count) / groups;
        let end = diffuse_count + (group + 1) * (count - diffuse_count) / groups;
        let center: [f64; 3] = std::array::from_fn(|_| (0.30 + 0.40 * random.unit()) * REGION_SIZE);
        let axis = unit_direction(&mut random);
        let length = (0.13 + 0.16 * random.unit()) * REGION_SIZE;
        for ordinal in begin..end {
            let offset = unit_direction(&mut random);
            let along = (2.0 * random.unit() - 1.0) * length * 0.77;
            let across = random.unit().cbrt() * length * 0.23;
            let local = std::array::from_fn(|axis_index| {
                center[axis_index] + axis[axis_index] * along + offset[axis_index] * across
            });
            add(local, ordinal, &mut random);
        }
    }
}

fn pack_local(local: [f64; 3]) -> [u32; 3] {
    local.map(|axis| (axis / LOCAL_UNIT) as u32)
}

// Absolute positions are used only for the fixed, near-origin handover. The
// renderer works entirely with the difference of integer keys and local offsets.
fn survey_distance(key: RegionKey, local: [f64; 3]) -> f64 {
    if key.iter().any(|axis| axis.unsigned_abs() >= 9) {
        return OUTER_SURVEY;
    }
    let position = std::array::from_fn(|axis| key[axis] as f64 * REGION_SIZE + local[axis]);
    dot(position, position).sqrt()
}

fn lattice_density(seed: u64, key: RegionKey, span: i64) -> f64 {
    let base = key.map(|axis| axis.div_euclid(span));
    let fraction = key.map(|axis| smoothstep((axis.rem_euclid(span) as f64 + 0.5) / span as f64));
    let mut density = 0.0;
    for corner in 0..8 {
        let side: [bool; 3] = std::array::from_fn(|axis| (corner & (1 << axis)) != 0);
        let point = std::array::from_fn(|axis| base[axis] + i64::from(side[axis]));
        let weight = fraction
            .iter()
            .zip(side)
            .map(|(&part, high)| if high { part } else { 1.0 - part })
            .product::<f64>();
        let value = Random(hash_key(
            seed ^ (span as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15),
            point,
        ))
        .unit();
        density += value * weight;
    }
    density
}

fn hash_key(seed: u64, key: RegionKey) -> u64 {
    key.into_iter().fold(seed, |state, coordinate| {
        let mut mixed = (state ^ coordinate as u64).wrapping_add(0x9e37_79b9_7f4a_7c15);
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    })
}

fn unit_direction(random: &mut Random) -> [f64; 3] {
    loop {
        let x = 2.0 * random.unit() - 1.0;
        let y = 2.0 * random.unit() - 1.0;
        let radius_squared = x * x + y * y;
        if radius_squared < 1.0 {
            let scale = 2.0 * (1.0 - radius_squared).sqrt();
            return [x * scale, y * scale, 1.0 - 2.0 * radius_squared];
        }
    }
}

fn smoothstep(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI};
    use std::sync::OnceLock;

    fn test_catalog() -> &'static Cosmos {
        static CATALOG: OnceLock<Cosmos> = OnceLock::new();
        CATALOG.get_or_init(|| Cosmos::build(71, 23))
    }

    #[test]
    fn authored_start_keeps_the_preloaded_catalog_and_has_no_outer_sources_in_range() {
        let catalog = test_catalog();
        let stats = catalog.catalog_stats();
        assert!(stats.0 > 40_000);
        assert!(stats.1 > 4_000_000);
        let mut particles = Vec::new();
        for (yaw, pitch) in [(0.0, 0.0), (1.1, 0.2), (PI, 0.0), (0.0, FRAC_PI_2)] {
            let mut camera = Camera::default();
            camera.look(yaw, pitch);
            catalog.project(&camera, 3440, 1440, &mut particles);
            assert!(particles.is_empty());
        }
        assert_eq!(catalog.catalog_stats(), stats);
    }

    #[test]
    fn a_new_seed_changes_the_universe_and_returning_preserves_the_original_region() {
        let key = [14, -9, 12];
        let catalog = test_catalog();
        let original = catalog.preloaded_region(key).unwrap();
        assert!(!original.is_empty());
        let mut second_seed_region = Vec::new();
        let other_seed = 72;
        generate_region(
            other_seed,
            key,
            plan_region(other_seed, key),
            &mut second_seed_region,
        );
        assert_ne!(original, &second_seed_region);
        let mut particles = Vec::new();
        catalog.project_region(
            ([8, 3, 5], [REGION_SIZE * 0.5; 3]),
            [1920, 1080],
            &Camera::default().view(),
            &mut particles,
            Motion::new(0.0),
        );
        let returned = catalog.preloaded_region(key).unwrap();
        assert_eq!(returned, original);
        assert_eq!(returned.as_ptr(), original.as_ptr());
    }

    #[test]
    fn signed_faces_edges_and_corners_share_the_same_boundary_frame() {
        let cosmos = test_catalog();
        let mut camera = Camera::default();
        camera.look(0.61, 0.3);
        let mut left = Vec::new();
        let mut right = Vec::new();
        for (base, crossing) in [
            ([13, 3, -7], [true, false, false]),
            ([22, 0, 0], [true, false, false]),
            ([31, 31, 0], [true, true, false]),
            ([-33, -33, -33], [true, true, true]),
            ([1 << 40, -(1 << 40), 5], [true, true, true]),
        ] {
            let transverse = [0.17, 0.21, 0.86].map(|fraction| REGION_SIZE * fraction);
            let left_local = std::array::from_fn(|axis| {
                if crossing[axis] {
                    REGION_SIZE
                } else {
                    transverse[axis]
                }
            });
            let right_key = std::array::from_fn(|axis| base[axis] + i64::from(crossing[axis]));
            let right_local = std::array::from_fn(|axis| {
                if crossing[axis] {
                    0.0
                } else {
                    transverse[axis]
                }
            });
            for seconds in [0.0, 13.7, 46.0] {
                left.clear();
                right.clear();
                cosmos.project_region(
                    (base, left_local),
                    [1920, 1080],
                    &camera.view(),
                    &mut left,
                    Motion::new(seconds),
                );
                cosmos.project_region(
                    (right_key, right_local),
                    [1920, 1080],
                    &camera.view(),
                    &mut right,
                    Motion::new(seconds),
                );
                assert!(left.len() > 200, "{base:?} at {seconds} s");
                assert_eq!(left.len(), right.len(), "{base:?} at {seconds} s");
                for (left, right) in left.iter().zip(&right) {
                    assert_eq!(
                        left.center.map(f32::to_bits),
                        right.center.map(f32::to_bits)
                    );
                    assert_eq!(left.radii.map(f32::to_bits), right.radii.map(f32::to_bits));
                    assert_eq!(left.color.map(f32::to_bits), right.color.map(f32::to_bits));
                    assert_eq!(left.axis.map(f32::to_bits), right.axis.map(f32::to_bits));
                    assert_eq!(left.detail.to_bits(), right.detail.to_bits());
                    assert_eq!(left.surface, right.surface);
                }
            }
        }
    }

    #[test]
    fn a_close_flyby_resolves_an_inclined_textured_profile() {
        let local = [REGION_SIZE * 0.5; 3];
        let distance = 100_000_000.0;
        let diagonal = std::f32::consts::FRAC_1_SQRT_2;
        let galaxies = [Galaxy {
            local: pack_local([local[0], local[1], local[2] + distance]),
            profile: GalaxyProfile::inclined_test_disk(300_000.0, [diagonal, diagonal, 0.0]),
        }];
        let mut particles = Vec::new();
        CatalogProjection::new([1920, 1080], &Camera::default().view(), Motion::new(0.0)).region(
            local.map(|axis| -axis),
            &galaxies,
            &mut particles,
        );
        assert_eq!(particles.len(), 1);
        assert_eq!(particles[0].center, [960.0, 540.0]);
        assert_eq!(particles[0].axis, [diagonal, -diagonal]);
        assert_eq!(particles[0].detail, 1.0);
        assert_ne!(particles[0].surface, 0);
        assert!(particles[0].radii[0] > particles[0].radii[1]);
    }

    #[test]
    fn preloaded_galaxies_project_their_orbits_and_rotate_their_axes() {
        let local = [REGION_SIZE * 0.5; 3];
        let distance = 520_000_000.0;
        let profile = GalaxyProfile::inclined_test_disk(1_900_000.0, [1.0, 0.0, 0.0]);
        let active = Motion::new(17.25);
        let orbit = profile.motion_offset(active);
        let galaxies = [Galaxy {
            local: pack_local([local[0], local[1], local[2] + distance]),
            profile,
        }];
        let view = Camera::default().view();
        let mut initial = Vec::new();
        let mut moving = Vec::new();
        let cell = local.map(|axis| -axis);
        CatalogProjection::new([1920, 1080], &view, Motion::new(0.0)).region(
            cell,
            &galaxies,
            &mut initial,
        );
        CatalogProjection::new([1920, 1080], &view, active).region(cell, &galaxies, &mut moving);

        assert_eq!(initial.len(), 1);
        assert_eq!(moving.len(), 1);
        assert_eq!(initial[0].center, [960.0, 540.0]);
        let relative = [orbit[0], orbit[1], distance + orbit[2]];
        let depth = dot(relative, view.forward);
        let focal = 540.0 / HALF_VERTICAL_FOV.tan();
        let expected = [
            (960.0 + dot(relative, view.right) * focal / depth) as f32,
            (540.0 - dot(relative, view.up) * focal / depth) as f32,
        ];
        assert_eq!(moving[0].center, expected);
        assert_ne!(moving[0].center, initial[0].center);
        assert_ne!(moving[0].axis, initial[0].axis);
        assert_eq!(moving[0].surface, initial[0].surface);
    }

    #[test]
    fn a_preloaded_galaxy_bends_without_lighting_its_core_crossing() {
        let local = [REGION_SIZE * 0.5; 3];
        let radius = 40_000.0;
        let galaxies = [
            Galaxy {
                local: pack_local([local[0] + 60_000.0, local[1], local[2] + 200_000.0]),
                profile: GalaxyProfile::inclined_test_disk(radius, [1.0, 0.0, 0.0]),
            },
            Galaxy {
                local: pack_local([local[0], local[1], local[2] + radius / 2.0]),
                profile: GalaxyProfile::inclined_test_disk(radius, [0.0, 1.0, 0.0]),
            },
        ];
        let mut particles = Vec::new();
        CatalogProjection::new([1920, 1080], &Camera::default().view(), Motion::new(0.0)).region(
            local.map(|axis| -axis),
            &galaxies,
            &mut particles,
        );
        assert_eq!(particles.len(), 1, "only the off-axis galaxy should remain");
        let unbent_x = 960.0 + 0.30 * 540.0 / HALF_VERTICAL_FOV.tan();
        assert!(f64::from(particles[0].center[0]) > unbent_x);
        assert_ne!(particles[0].surface, 0);
        assert!(particles[0].radii[0] > 10.0);
        assert!(particles.iter().all(|particle| {
            particle
                .extent()
                .iter()
                .all(|extent| *extent > 0.0 && f64::from(*extent) <= PROFILE_MARGIN)
                && particle
                    .color
                    .iter()
                    .all(|channel| (0.0..=1.0).contains(channel))
        }));
    }

    #[test]
    fn distant_cameras_have_discrete_sources_in_every_direction() {
        let cosmos = test_catalog();
        let mut particles = Vec::new();
        for key in [[8, 0, 0], [16, 0, 0], [132, -78, 64]] {
            let local = [REGION_SIZE * 0.72, REGION_SIZE * 0.36, REGION_SIZE * 0.21];
            let mut smallest_frame = usize::MAX;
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
                for viewport in [[1920, 1080], [3440, 1440]] {
                    particles.clear();
                    cosmos.project_region(
                        (key, local),
                        viewport,
                        &camera.view(),
                        &mut particles,
                        Motion::new(0.0),
                    );
                    let visible = particles
                        .iter()
                        .filter(|particle| particle.color.iter().any(|color| *color >= 0.001))
                        .count();
                    smallest_frame = smallest_frame.min(visible);
                    assert!(
                        visible > 1_000,
                        "{key:?} {yaw} {pitch} {viewport:?}: {visible}"
                    );
                    let margin = PROFILE_MARGIN * (f64::from(viewport[1]) / 1080.0).max(1.0);
                    assert!(particles.iter().all(|particle| {
                        particle.center.iter().all(|axis| axis.is_finite())
                            && particle.radii.iter().all(|radius| *radius >= 0.46)
                            && particle
                                .extent()
                                .iter()
                                .all(|extent| f64::from(*extent) <= margin)
                            && particle
                                .color
                                .iter()
                                .all(|channel| (0.0..=1.0).contains(channel))
                    }));
                }
            }
            println!(
                "region {key:?}, minimum {smallest_frame} visible across six headings and two widths"
            );
        }
    }

    #[test]
    fn expansion_generates_nearby_cells_and_reuses_space_on_a_long_journey() {
        const CACHE_LIMIT: usize = (2 * NEIGHBOR_SPAN + 1).pow(3) as usize;
        assert_eq!(
            2.0 * WORLD_HALF_CELLS as f64 * REGION_SIZE,
            137_438_953_472.0
        );
        let cosmos = Cosmos::build(79, 1);
        let view = Camera::default().view();
        let mut particles = Vec::new();
        for leg in 0..28 {
            let key = [47 + leg * 3, -35 - leg * 5, 28 + leg * 4];
            particles.clear();
            cosmos.project_region(
                (key, [REGION_SIZE * 0.5; 3]),
                [1920, 1080],
                &view,
                &mut particles,
                Motion::new(7.21),
            );
            assert!(particles.len() > 750);
            let expansion = cosmos.expansion.lock().unwrap();
            assert!(expansion.regions.len() + expansion.spare.len() <= CACHE_LIMIT);
        }
    }

    #[test]
    fn expanded_cells_rebuild_after_eviction_and_do_not_tile() {
        let seed = 0x614d_c5b1_0de3_a95e;
        let key = [87, -33, 161];
        let mut expansion = Expansion::default();
        expansion.recenter(key);
        let original = expansion.region(seed, key).to_vec();
        assert!(original.len() >= 58);
        for axis in 0..3 {
            let mut other = key;
            other[axis] += 64;
            expansion.recenter(other);
            assert!(!expansion.regions.contains_key(&key));
            let different = expansion.region(seed, other);
            assert_ne!(different[0].local, original[0].local);
            assert_ne!(different[0].profile, original[0].profile);
        }
        expansion.recenter(key);
        assert_eq!(expansion.region(seed, key), original);
        expansion.recenter([0; 3]);
        expansion.recenter(key);
        assert_ne!(expansion.region(seed ^ u64::MAX, key), original);
    }

    #[test]
    fn preloaded_and_expanded_cells_share_the_same_population() {
        let cosmos = test_catalog();
        let seed = cosmos.seed;
        let inside = [22, -1, 0];
        let outside = [23, -1, 0];
        let mut expansion = Expansion::default();
        expansion.recenter(inside);
        let preloaded = cosmos.preloaded_region(inside).unwrap();
        assert_eq!(expansion.region(seed, inside), preloaded);
        assert!(cosmos.preloaded_region(outside).is_none());
        assert_ne!(expansion.region(seed, outside), preloaded);

        for key in [inside, outside] {
            let count = usize::from(plan_region(seed, key).count);
            assert!(count >= 58);
            assert_eq!(expansion.region(seed, key).len(), count);
        }
    }
}

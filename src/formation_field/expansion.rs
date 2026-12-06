//! A bounded view of the same signed spatial cells on every visit.

use std::collections::BTreeMap;

use pixshell_formation::{Family, Recipe};

use crate::camera::{cross, dot};

use super::{
    Anchor, Body, CompactOptics, Source, body_relative, fraction, relative_anchor, smooth,
};

const SECTOR_EXPONENT: i32 = 10;
const NEIGHBORHOOD: i128 = 3;
const OUTER_FADE_START: f64 = 1.65;
const OUTER_FADE_END: f64 = 2.55;
const MAX_ORBIT_FRACTION: f64 = 0.06;

type Cell = [i128; 3];

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct Identity {
    grid: usize,
    cell: Cell,
    slot: usize,
}

#[derive(Clone, Copy)]
struct Edge(i32);

impl Edge {
    fn for_radius(radius: f64) -> Self {
        Self(radius.log2().ceil() as i32)
    }

    fn light_years(self) -> f64 {
        2.0_f64.powi(self.0)
    }

    fn cells(self, (sectors, offset): Anchor) -> Cell {
        std::array::from_fn(|axis| {
            let sector = i128::from(sectors[axis]);
            if self.0 <= SECTOR_EXPONENT {
                let per_sector = 1_i128 << (SECTOR_EXPONENT - self.0);
                sector * per_sector + (offset[axis] / self.light_years()).floor() as i128
            } else {
                let sectors_per_cell = 1_i128 << (self.0 - SECTOR_EXPONENT);
                // The camera offset is centered on its sector. Its sign alone
                // decides which side of a cell boundary the camera is on.
                let corrected = sector - i128::from(offset[axis] < 0.0);
                corrected.div_euclid(sectors_per_cell)
            }
        })
    }

    fn anchor(self, cell: Cell) -> Option<Anchor> {
        let mut sectors = [0; 3];
        let mut offset = [0.0; 3];
        for axis in 0..3 {
            if self.0 <= SECTOR_EXPONENT {
                let per_sector = 1_i128 << (SECTOR_EXPONENT - self.0);
                sectors[axis] = i64::try_from(cell[axis].div_euclid(per_sector)).ok()?;
                offset[axis] = cell[axis].rem_euclid(per_sector) as f64 * self.light_years();
            } else {
                let sectors_per_cell = 1_i128 << (self.0 - SECTOR_EXPONENT);
                sectors[axis] = i64::try_from(cell[axis] * sectors_per_cell).ok()?;
            }
        }
        Some((sectors, offset))
    }
}

struct Member {
    recipe: Recipe,
    body: Body,
}

struct Chunk {
    anchor: Anchor,
    members: Vec<Member>,
}

struct Grid {
    edge: Edge,
    count: usize,
    templates: Vec<usize>,
    detector_radius: f32,
    center: Option<Cell>,
    chunks: BTreeMap<Cell, Chunk>,
}

pub(super) struct Expansion {
    seed: u64,
    grids: Vec<Grid>,
}

impl Expansion {
    pub(super) fn new(seed: u64, recipes: &[Recipe]) -> Self {
        let groups = [
            (
                recipes
                    .iter()
                    .enumerate()
                    .filter(|&(_, recipe)| {
                        matches!(
                            recipe.family,
                            Family::Spiral | Family::BarredSpiral | Family::Elliptical
                        )
                    })
                    .map(|(index, _)| index)
                    .collect::<Vec<_>>(),
                84,
                54.0,
                0.0,
            ),
            (
                recipes
                    .iter()
                    .enumerate()
                    .filter_map(|(index, recipe)| {
                        (recipe.family == Family::GlobularCluster).then_some(index)
                    })
                    .collect(),
                7,
                100.0,
                0.72,
            ),
            (
                recipes
                    .iter()
                    .enumerate()
                    .filter_map(|(index, recipe)| (recipe.family == Family::Star).then_some(index))
                    .collect(),
                24,
                320.0,
                0.92,
            ),
        ];
        let galaxy_scale = median_radius(recipes, &groups[0].0).unwrap_or(0.0);
        let grids = groups
            .into_iter()
            .filter_map(|(templates, count, size_factor, detector_radius)| {
                let radius = median_radius(recipes, &templates)?;
                let edge = Edge::for_radius((radius * size_factor).max(galaxy_scale * 16.0));
                Some(Grid {
                    edge,
                    count,
                    templates,
                    detector_radius,
                    center: None,
                    chunks: BTreeMap::new(),
                })
            })
            .collect();
        Self { seed, grids }
    }

    pub(super) fn refresh(&mut self, observer: Anchor, recipes: &[Recipe]) {
        for (number, grid) in self.grids.iter_mut().enumerate() {
            let center = grid.edge.cells(observer);
            if grid.center == Some(center) {
                continue;
            }
            grid.center = Some(center);
            grid.chunks.retain(|cell, _| {
                cell.iter()
                    .zip(center)
                    .all(|(&axis, middle)| axis.abs_diff(middle) <= NEIGHBORHOOD as u128)
            });
            let region_seed = mix(self.seed ^ (number as u64 + 0x749e_141b_7460_7573));
            let edge = grid.edge;
            let templates = &grid.templates;
            let count = grid.count;
            for z in -NEIGHBORHOOD..=NEIGHBORHOOD {
                for y in -NEIGHBORHOOD..=NEIGHBORHOOD {
                    for x in -NEIGHBORHOOD..=NEIGHBORHOOD {
                        let cell = [center[0] + x, center[1] + y, center[2] + z];
                        if let Some(anchor) = edge.anchor(cell) {
                            grid.chunks.entry(cell).or_insert_with(|| {
                                generate(
                                    cell_seed(region_seed, cell),
                                    anchor,
                                    edge.light_years(),
                                    count,
                                    templates,
                                    recipes,
                                )
                            });
                        }
                    }
                }
            }
        }
    }

    pub(super) fn contains(&self, identity: Identity) -> bool {
        self.grids
            .get(identity.grid)
            .and_then(|grid| grid.chunks.get(&identity.cell))
            .is_some_and(|chunk| identity.slot < chunk.members.len())
    }

    pub(super) fn get(
        &self,
        identity: Identity,
        observer: Anchor,
        elapsed: f64,
        reveal: f32,
    ) -> Option<Source<'_>> {
        let grid = self.grids.get(identity.grid)?;
        let chunk = grid.chunks.get(&identity.cell)?;
        let member = chunk.members.get(identity.slot)?;
        self.source(
            identity,
            grid,
            chunk,
            member,
            relative_anchor(chunk.anchor, observer),
            elapsed,
            reveal,
        )
    }

    pub(super) fn sources(
        &self,
        observer: Anchor,
        elapsed: f64,
        reveal: f32,
    ) -> impl Iterator<Item = Source<'_>> {
        self.grids
            .iter()
            .enumerate()
            .flat_map(move |(number, grid)| {
                grid.chunks
                    .iter()
                    .filter_map(move |(&cell, chunk)| {
                        let origin = relative_anchor(chunk.anchor, observer);
                        let edge = grid.edge.light_years();
                        let excursion = 2.0 * MAX_ORBIT_FRACTION * edge;
                        let closest = origin
                            .map(|axis| (axis.max(0.0).max(-axis - edge) - excursion).max(0.0));
                        (reveal > 0.0 && dot(closest, closest) < (edge * OUTER_FADE_END).powi(2))
                            .then_some((cell, chunk, origin))
                    })
                    .flat_map(move |(cell, chunk, origin)| {
                        chunk
                            .members
                            .iter()
                            .enumerate()
                            .filter_map(move |(slot, member)| {
                                self.source(
                                    Identity {
                                        grid: number,
                                        cell,
                                        slot,
                                    },
                                    grid,
                                    chunk,
                                    member,
                                    origin,
                                    elapsed,
                                    reveal,
                                )
                            })
                    })
            })
    }

    fn source<'a>(
        &self,
        identity: Identity,
        grid: &Grid,
        chunk: &Chunk,
        member: &'a Member,
        origin: [f64; 3],
        elapsed: f64,
        reveal: f32,
    ) -> Option<Source<'a>> {
        let recipe = &member.recipe;
        let duration = f64::from(recipe.motion.duration_seconds);
        let phase = fraction(recipe.seed ^ 0x6cb9_ddb4_903a_708e) * duration;
        let (seconds, envelope) =
            if recipe.motion.fade_in_seconds == 0.0 && recipe.motion.fade_out_seconds == 0.0 {
                (elapsed + phase, 1.0)
            } else {
                // Stagger authored effects across the field. The short seam
                // fade permits repeated local tracks without a visible jump.
                let seconds = (elapsed + phase).rem_euclid(duration);
                let seam = 0.45_f64.min(duration * 0.2);
                let envelope = smooth((seconds.min(duration - seconds) / seam) as f32);
                (seconds, envelope)
            };
        let relative = body_relative(member.body, recipe, origin, seconds);
        let distance = dot(relative, relative).sqrt() / grid.edge.light_years();
        let visibility = 1.0
            - smooth(((distance - OUTER_FADE_START) / (OUTER_FADE_END - OUTER_FADE_START)) as f32);
        let weight = visibility * envelope * reveal;
        (weight > 0.0).then_some(Source {
            key: super::Key::Generated(identity),
            body: &member.body,
            recipe,
            anchor: chunk.anchor,
            relative,
            seconds,
            weight,
            // A detector can register integrated light when the individual
            // object's geometrical radius is finer than the sampling grid.
            detector_radius: grid.detector_radius,
        })
    }
}

fn median_radius(recipes: &[Recipe], indices: &[usize]) -> Option<f64> {
    if indices.is_empty() {
        return None;
    }
    let mut radii: Vec<f32> = indices
        .iter()
        .map(|&index| recipes[index].scale_light_years)
        .collect();
    let middle = radii.len() / 2;
    Some(f64::from(
        *radii.select_nth_unstable_by(middle, f32::total_cmp).1,
    ))
}

fn cell_seed(seed: u64, cell: Cell) -> u64 {
    cell.into_iter().fold(seed, |key, coordinate| {
        let bits = coordinate as u128;
        mix(mix(key ^ bits as u64) ^ (bits >> 64) as u64)
    })
}

fn mix(value: u64) -> u64 {
    let value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

fn generate(
    seed: u64,
    anchor: Anchor,
    edge: f64,
    count: usize,
    templates: &[usize],
    recipes: &[Recipe],
) -> Chunk {
    let density = 0.55 + 0.9 * fraction(seed ^ 0xfeb8_6659_7658_104f);
    let count = ((density * count as f64).round() as usize).max(1);
    let mut members = Vec::with_capacity(count);
    for slot in 0..count {
        let seed = mix(seed ^ (slot as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let template = &recipes[templates[(seed % templates.len() as u64) as usize]];
        let mut recipe = template.clone();
        recipe.id = format!("field-{seed:016x}");
        recipe.seed = mix(seed ^ template.seed ^ 0xdcd3_4778_964b_2f8d);
        let view = |salt| fraction(seed ^ salt);
        let pitch = 0.94 + 0.12 * view(8) as f32;
        let light = 0.85 + 0.30 * view(9) as f32;
        recipe.shape.pitch_degrees = (recipe.shape.pitch_degrees * pitch).clamp(6.0, 45.0);
        recipe.appearance.stellar_light = (recipe.appearance.stellar_light * light).min(16.0);
        recipe.motion.phase_radians = std::f32::consts::TAU * view(10) as f32;
        // Keep derivatives of large studio orbits inside the overlapping area
        // of neighboring cells. The authored home recipes retain their tracks.
        recipe.motion.orbit_radius_light_years = recipe
            .motion
            .orbit_radius_light_years
            .min((MAX_ORBIT_FRACTION * edge) as f32);

        let z = 2.0 * view(3) - 1.0;
        let radius = (1.0 - z * z).sqrt();
        let (sin, cos) = (std::f64::consts::TAU * view(4)).sin_cos();
        let normal = [radius * cos, radius * sin, z];
        let tangent = [-sin, cos, 0.0];
        let bitangent = cross(normal, tangent);
        let (sin, cos) = (std::f64::consts::TAU * view(5)).sin_cos();
        let major = std::array::from_fn(|axis| cos * tangent[axis] + sin * bitangent[axis]);
        let body = Body {
            offset: std::array::from_fn(|axis| edge * view(axis as u64)),
            axes: [major, cross(normal, major), normal],
            optics: CompactOptics::new(&recipe, seed, slot),
        };
        members.push(Member { recipe, body });
    }
    Chunk { anchor, members }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_cell_edges_retain_precision_at_large_sectors() {
        for edge in [Edge(-22), Edge(10), Edge(24)] {
            let block = 1_i64 << (edge.0 - SECTOR_EXPONENT).max(0);
            let sectors = [-4_000_000_000_000_000 / block * block; 3];
            let on = edge.cells((sectors, [0.0; 3]));
            let before = edge.cells((sectors, [-1e-10; 3]));
            let after = edge.cells((sectors, [1e-10; 3]));
            assert_eq!(before, on.map(|cell| cell - 1));
            assert_eq!(after, on);
            assert_eq!(edge.anchor(on), Some((sectors, [0.0; 3])));
        }
    }

    #[test]
    fn independently_generated_neighbors_remain_unique_and_replayable() {
        let recipes = [Recipe::spiral("galaxy", 1)];
        let edge = Edge(24);
        let left = [-1, 0, 0];
        let right = [0; 3];
        let build = |seed, cell| {
            generate(
                cell_seed(seed, cell),
                edge.anchor(cell).unwrap(),
                edge.light_years(),
                72,
                &[0],
                &recipes,
            )
        };
        let first = build(9, left);
        let again = build(9, left);
        let neighbor = build(9, right);
        let next_session = build(10, left);
        assert_eq!(first.members[0].recipe, again.members[0].recipe);
        assert_eq!(first.members[0].body, again.members[0].body);
        assert_ne!(
            first.members[0].recipe.seed,
            neighbor.members[0].recipe.seed
        );
        assert_ne!(
            first.members[0].recipe.seed,
            next_session.members[0].recipe.seed
        );
        let mut identities = std::collections::HashSet::new();
        for member in first.members.iter().chain(&neighbor.members) {
            assert!(identities.insert(member.recipe.seed));
            member.recipe.validate().unwrap();
        }
    }

    #[test]
    fn crossing_the_signed_seam_retains_overlapping_chunks_with_a_fixed_budget() {
        let recipes = [Recipe::spiral("galaxy", 1)];
        let mut expansion = Expansion::new(78, &recipes);
        let before = ([0; 3], [-0.5, 0.0, 0.0]);
        let after = ([0; 3], [0.5, 0.0, 0.0]);
        let identity = Identity {
            grid: 0,
            cell: [0; 3],
            slot: 1,
        };
        expansion.refresh(before, &recipes);
        let source = expansion.get(identity, before, 0.0, 1.0).unwrap();
        let initial_seed = source.recipe.seed;
        let initial_anchor = source.anchor;
        let initial_position = source.relative;
        expansion.refresh(after, &recipes);
        let source = expansion.get(identity, after, 0.0, 1.0).unwrap();
        assert_eq!(source.recipe.seed, initial_seed);
        assert_eq!(source.anchor, initial_anchor);
        assert!((source.relative[0] - initial_position[0] + 1.0).abs() < 1e-8);
        assert!(expansion.grids.iter().all(|grid| grid.chunks.len() <= 343));

        expansion.refresh(([i64::MAX / 2, i64::MIN / 2, 0], [1e-10; 3]), &recipes);
        assert!(!expansion.contains(identity));
        assert!(expansion.grids.iter().all(|grid| grid.chunks.len() <= 343));
        expansion.refresh(before, &recipes);
        let regenerated = expansion.get(identity, before, 0.0, 1.0).unwrap();
        assert_eq!(regenerated.recipe.seed, initial_seed);
        assert_eq!(regenerated.relative, initial_position);
    }
}

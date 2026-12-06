//! A bounded view of the same signed spatial cells on every visit.

use std::collections::{BTreeMap, btree_map::Entry};

use pixshell_formation::{Family, Recipe};

use crate::camera::{SECTOR_SIZE, cross, dot};

use super::{
    Anchor, Body, CompactOptics, EXTENDED_FIELD_SIZE, LARGE_NATIVE_LIBRARY_SIZE, Source,
    body_relative, flight_visibility, fraction, relative_anchor, smooth,
};

const SECTOR_EXPONENT: i32 = 10;
const NEIGHBORHOOD: i128 = 3;
const OUTER_FADE_START: f64 = 1.65;
const OUTER_FADE_END: f64 = 2.55;
const MAX_ORBIT_FRACTION: f64 = 0.06;
const CLOUD_CELL_SPACING_RADII: f64 = 84.0;
const CLOUD_RADIUS_BOUNDARIES: [f32; 3] = [0.45, 10.0, 200.0];
const COMPANION_SPACING_GALAXY_RADII: f64 = 4.0;
const LARGE_DISK_CELL_SPACING_RADII: f64 = 26.0;
const LARGE_DISK_FADE_RADII: [f64; 2] = [9.0, 15.0];
const LARGE_DISK_TRAVEL_SECONDS: [f64; 2] = [14.0, 22.0];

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

    fn anchor(self, cell: Cell) -> Anchor {
        let mut sectors = [0; 3];
        let mut offset = [0.0; 3];
        for axis in 0..3 {
            let (corner_sector, corner_offset) = if self.0 <= SECTOR_EXPONENT {
                let per_sector = 1_i128 << (SECTOR_EXPONENT - self.0);
                (
                    cell[axis].div_euclid(per_sector),
                    cell[axis].rem_euclid(per_sector) as f64 * self.light_years(),
                )
            } else {
                let sectors_per_cell = 1_i128 << (self.0 - SECTOR_EXPONENT);
                (cell[axis] * sectors_per_cell, 0.0)
            };
            // A cell can be in view even if its corner lies beyond the last
            // addressable camera sector. Keep the corner and cell identity
            // exact by carrying the short excess as a local anchor offset.
            let sector = corner_sector.clamp(i128::from(i64::MIN), i128::from(i64::MAX));
            sectors[axis] = sector as i64;
            offset[axis] = (corner_sector - sector) as f64 * SECTOR_SIZE + corner_offset;
        }
        (sectors, offset)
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
    local_reveal: bool,
    large_disks: bool,
    center: Option<Cell>,
    chunks: BTreeMap<Cell, Chunk>,
}

impl Grid {
    fn reveal(&self, home_distance: f64, field_reveal: f32, observation_speed: f64) -> f32 {
        let edge = self.edge.light_years();
        let visible_radius = edge * OUTER_FADE_END;
        let beyond_flight_range = if self.large_disks {
            visible_radius <= LARGE_DISK_TRAVEL_SECONDS[0] * observation_speed
        } else {
            flight_visibility(visible_radius.powi(2), observation_speed) == 0.0
        };
        if beyond_flight_range {
            return 0.0;
        }
        if self.local_reveal {
            let distance = home_distance / edge;
            smooth(((distance - 0.32) / 0.68) as f32)
        } else {
            field_reveal
        }
    }
}

pub(super) struct Expansion {
    seed: u64,
    grids: Vec<Grid>,
}

impl Expansion {
    pub(super) fn new(seed: u64, recipes: &[Recipe]) -> Self {
        let stars_per_cell = if recipes.len() >= LARGE_NATIVE_LIBRARY_SIZE {
            48
        } else {
            24
        };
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
                stars_per_cell,
                320.0,
                0.92,
            ),
        ];
        let galaxy_scale = median_radius(recipes, &groups[0].0).unwrap_or(0.0);
        let extended = recipes.len() >= EXTENDED_FIELD_SIZE;
        // The large survey needs room between its close-pass fade and outer
        // cell fade for compact luminous bodies to register at their true size.
        // Cell spacing is derived from the fixed catalog, independent of flight.
        let companion_spacing = if extended {
            galaxy_scale * COMPANION_SPACING_GALAXY_RADII
        } else {
            0.0
        };
        let mut grids: Vec<_> = groups
            .into_iter()
            .filter_map(|(templates, count, size_factor, detector_radius)| {
                let radius = median_radius(recipes, &templates)?;
                let local_companions = companion_spacing > 0.0
                    && recipes[*templates.first()?].family == Family::GlobularCluster;
                let minimum_spacing = if local_companions {
                    companion_spacing
                } else {
                    galaxy_scale * 16.0
                };
                let edge = Edge::for_radius((radius * size_factor).max(minimum_spacing));
                Some(Grid {
                    edge,
                    count,
                    templates,
                    detector_radius,
                    local_reveal: local_companions,
                    large_disks: false,
                    center: None,
                    chunks: BTreeMap::new(),
                })
            })
            .collect();
        // A small planetary envelope and a giant H II region cannot share
        // galaxy-scale spacing or one median radius. Keep the two decades of
        // radius in each band visible on their own light-year scale.
        let mut cloud_bands: [Vec<usize>; CLOUD_RADIUS_BOUNDARIES.len() + 1] =
            std::array::from_fn(|_| Vec::new());
        for (index, recipe) in recipes.iter().enumerate() {
            if recipe.family == Family::Cloud {
                let band = CLOUD_RADIUS_BOUNDARIES
                    .partition_point(|&limit| recipe.scale_light_years >= limit);
                cloud_bands[band].push(index);
            }
        }
        grids.extend(
            cloud_bands
                .into_iter()
                .enumerate()
                .filter_map(|(band, templates)| {
                    let radius = median_radius(recipes, &templates)?;
                    let spacing = radius * CLOUD_CELL_SPACING_RADII;
                    // Planetary envelopes and small nebulae keep their local structure.
                    // The broadest complexes can also form a distant population at
                    // intergalactic cruise, without changing their light-year radius.
                    let spacing = if band == CLOUD_RADIUS_BOUNDARIES.len() {
                        spacing.max(companion_spacing)
                    } else {
                        spacing
                    };
                    Some(Grid {
                        edge: Edge::for_radius(spacing),
                        count: 4,
                        templates,
                        detector_radius: 0.0,
                        local_reveal: true,
                        large_disks: false,
                        center: None,
                        chunks: BTreeMap::new(),
                    })
                }),
        );
        if extended {
            let templates = recipes
                .iter()
                .enumerate()
                .filter_map(|(index, recipe)| {
                    let radius = f64::from(recipe.scale_light_years);
                    (matches!(recipe.family, Family::Spiral | Family::BarredSpiral)
                        && (1.25 * galaxy_scale..=3.0 * galaxy_scale).contains(&radius)
                        && recipe.appearance.dust_density >= 12.0
                        && recipe.appearance.stellar_light > 0.0
                        && recipe.motion.orbit_radius_light_years == 0.0
                        && recipe.motion.fade_in_seconds == 0.0
                        && recipe.motion.fade_out_seconds == 0.0)
                        .then_some(index)
                })
                .collect::<Vec<_>>();
            if !templates.is_empty() {
                grids.push(Grid {
                    edge: Edge::for_radius(galaxy_scale * LARGE_DISK_CELL_SPACING_RADII),
                    count: 1,
                    templates,
                    detector_radius: 0.0,
                    local_reveal: false,
                    large_disks: true,
                    center: None,
                    chunks: BTreeMap::new(),
                });
            }
        }
        Self { seed, grids }
    }

    pub(super) fn refresh(
        &mut self,
        observer: Anchor,
        recipes: &[Recipe],
        home_distance: f64,
        field_reveal: f32,
        observation_speed: f64,
    ) {
        for (number, grid) in self.grids.iter_mut().enumerate() {
            if grid.reveal(home_distance, field_reveal, observation_speed) == 0.0 {
                continue;
            }
            let center = grid.edge.cells(observer);
            if grid.center == Some(center) {
                continue;
            }
            grid.center = Some(center);
            let edge = grid.edge;
            let length = edge.light_years();
            grid.chunks.retain(|cell, _| {
                cell.iter()
                    .zip(center)
                    .all(|(&axis, middle)| axis.abs_diff(middle) <= NEIGHBORHOOD as u128)
            });
            let region_seed = mix(self.seed ^ (number as u64 + 0x749e_141b_7460_7573));
            let templates = &grid.templates;
            let count = grid.count;
            for z in -NEIGHBORHOOD..=NEIGHBORHOOD {
                for y in -NEIGHBORHOOD..=NEIGHBORHOOD {
                    for x in -NEIGHBORHOOD..=NEIGHBORHOOD {
                        let cell = [center[0] + x, center[1] + y, center[2] + z];
                        if let Entry::Vacant(entry) = grid.chunks.entry(cell) {
                            entry.insert(generate(
                                cell_seed(region_seed, cell),
                                edge.anchor(cell),
                                length,
                                count,
                                templates,
                                recipes,
                            ));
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
        home_distance: f64,
        field_reveal: f32,
        observation_speed: f64,
    ) -> Option<Source<'_>> {
        let grid = self.grids.get(identity.grid)?;
        let reveal = grid.reveal(home_distance, field_reveal, observation_speed);
        if reveal == 0.0 {
            return None;
        }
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
            observation_speed,
        )
    }

    pub(super) fn sources(
        &self,
        observer: Anchor,
        elapsed: f64,
        home_distance: f64,
        field_reveal: f32,
        observation_speed: f64,
    ) -> impl Iterator<Item = Source<'_>> {
        self.grids
            .iter()
            .enumerate()
            .flat_map(move |(number, grid)| {
                let reveal = grid.reveal(home_distance, field_reveal, observation_speed);
                (reveal > 0.0)
                    .then_some(&grid.chunks)
                    .into_iter()
                    .flatten()
                    .filter_map(move |(&cell, chunk)| {
                        let origin = relative_anchor(chunk.anchor, observer);
                        let edge = grid.edge.light_years();
                        let excursion = 2.0 * MAX_ORBIT_FRACTION * edge;
                        let closest = origin
                            .map(|axis| (axis.max(0.0).max(-axis - edge) - excursion).max(0.0));
                        (dot(closest, closest) < (edge * OUTER_FADE_END).powi(2))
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
                                    observation_speed,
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
        observation_speed: f64,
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
        let distance_squared = dot(relative, relative);
        let distance = distance_squared.sqrt();
        let flight_reveal = if grid.large_disks {
            // These fixed disks can be approached from any direction. Keep their
            // large apparent size and angular speed within the viewing envelope.
            let radius = f64::from(recipe.scale_light_years);
            let [inner, outer] = std::array::from_fn(|boundary| {
                (LARGE_DISK_FADE_RADII[boundary] * radius)
                    .max(LARGE_DISK_TRAVEL_SECONDS[boundary] * observation_speed)
            });
            smooth(((distance - inner) / (outer - inner)) as f32)
        } else {
            flight_visibility(distance_squared, observation_speed)
        };
        let cell_distance = distance / grid.edge.light_years();
        let visibility = 1.0
            - smooth(
                ((cell_distance - OUTER_FADE_START) / (OUTER_FADE_END - OUTER_FADE_START)) as f32,
            );
        let weight = visibility * envelope * reveal * flight_reveal;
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
            volume_grid: if grid.large_disks {
                super::PROMINENT_DISK_GRID
            } else {
                super::GRID
            },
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
        if recipe.family == Family::Cloud {
            recipe.appearance.gas_light = (recipe.appearance.gas_light * light).min(16.0);
            recipe.appearance.arm_light = (recipe.appearance.arm_light * light).min(16.0);
        } else {
            recipe.shape.pitch_degrees = (recipe.shape.pitch_degrees * pitch).clamp(6.0, 45.0);
            recipe.appearance.stellar_light = (recipe.appearance.stellar_light * light).min(16.0);
        }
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
            optics: CompactOptics::new(&recipe, seed),
            prominent_disk: false,
        };
        members.push(Member { recipe, body });
    }
    Chunk { anchor, members }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::astronomy::HALF_VERTICAL_FOV;
    use crate::camera::View;
    use crate::formation_projection::FormationFrustum;

    #[test]
    fn a_large_survey_generates_more_stars_in_the_same_bounded_neighborhood() {
        let star = Recipe::star("star", 97);
        let ordinary = std::slice::from_ref(&star);
        let dense = vec![star.clone(); LARGE_NATIVE_LIBRARY_SIZE];
        let count = |recipes: &[Recipe]| {
            let mut expansion = Expansion::new(78, recipes);
            expansion.refresh(([0; 3], [0.0; 3]), recipes, 0.0, 1.0, 0.0);
            let grid = &expansion.grids[0];
            assert_eq!(grid.chunks.len(), 343);
            assert!(
                grid.chunks
                    .values()
                    .flat_map(|chunk| &chunk.members)
                    .all(|member| member.recipe.family == Family::Star)
            );
            grid.chunks
                .values()
                .map(|chunk| chunk.members.len())
                .sum::<usize>()
        };
        let ordinary = count(ordinary);
        let dense = count(&dense);
        assert!(dense > ordinary * 19 / 10 && dense < ordinary * 21 / 10);
    }

    #[test]
    fn crossing_a_cell_boundary_keeps_the_position_and_light_of_existing_sources() {
        let recipes = [Recipe::elliptical("boundary-spheroid", 74)];
        let mut expansion = Expansion::new(0x9815, &recipes);
        let epsilon = 0.05;
        let before = ([0; 3], [-epsilon, 0.0, 0.0]);
        let after = ([0; 3], [epsilon, 0.0, 0.0]);
        assert_ne!(
            expansion.grids[0].edge.cells(before),
            expansion.grids[0].edge.cells(after)
        );
        expansion.refresh(before, &recipes, 1_000_000.0, 1.0, 0.0);
        let existing: Vec<_> = expansion
            .sources(before, 42.0, 1_000_000.0, 1.0, 0.0)
            .filter(|source| source.weight > 0.05)
            .map(|source| (source.key, source.relative, source.weight))
            .collect();
        assert!(!existing.is_empty());
        expansion.refresh(after, &recipes, 1_000_000.0, 1.0, 0.0);
        for (key, relative, weight) in existing {
            let super::super::Key::Generated(identity) = key else {
                unreachable!("The expansion only produces procedural identities");
            };
            let source = expansion
                .get(identity, after, 42.0, 1_000_000.0, 1.0, 0.0)
                .expect("A bright source remains present when the camera crosses a cell boundary");
            assert!((source.relative[0] - relative[0] + 2.0 * epsilon).abs() < 1e-6);
            assert_eq!(source.relative[1..], relative[1..]);
            assert!((source.weight - weight).abs() < 1e-5);
        }
    }

    #[test]
    fn signed_cell_edges_retain_precision_at_large_sectors() {
        for edge in [Edge(-22), Edge(10), Edge(24)] {
            let block = 1_i64 << (edge.0 - SECTOR_EXPONENT).max(0);
            for position in [
                -4_000_000_000_000_000,
                4_000_000_000_000_000,
                i64::MIN,
                i64::MAX,
            ] {
                let sectors = [position.div_euclid(block) * block; 3];
                let on = edge.cells((sectors, [0.0; 3]));
                let before = edge.cells((sectors, [-1e-10; 3]));
                let after = edge.cells((sectors, [1e-10; 3]));
                assert_eq!(before, on.map(|cell| cell - 1));
                assert_eq!(after, on);
                assert_eq!(edge.anchor(on), (sectors, [0.0; 3]));
                let previous_corner = relative_anchor(edge.anchor(before), (sectors, [0.0; 3]));
                assert_eq!(previous_corner, [-edge.light_years(); 3]);
            }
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
                edge.anchor(cell),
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
    fn nebulae_generate_at_authored_scales_beside_galaxies() {
        use pixshell_formation::{CloudShape, Profile};
        let mut recipes = vec![Recipe::spiral("galaxy", 819)];
        for (index, radius) in [0.12, 4.0, 60.0, 2000.0].into_iter().enumerate() {
            let mut recipe = Recipe::cloud(format!("cloud-{index}"), index as u64);
            recipe.scale_light_years = radius;
            if let Some(Profile::Cloud { shape, .. }) = &mut recipe.profile {
                *shape = [
                    CloudShape::Shell,
                    CloudShape::Bipolar,
                    CloudShape::Filaments,
                    CloudShape::Pillars,
                ][index];
            }
            recipes.push(recipe);
        }
        let mut expansion = Expansion::new(78, &recipes);
        assert_eq!(expansion.grids.len(), recipes.len());
        let observer = ([0; 3], [0.0; 3]);
        expansion.refresh(observer, &recipes, 1000000.0, 0.0, 0.0);
        assert!(expansion.grids[0].chunks.is_empty());
        for (grid, recipe) in expansion.grids[1..].iter().zip(&recipes[1..]) {
            let spacing = grid.edge.light_years() / f64::from(recipe.scale_light_years);
            assert!((CLOUD_CELL_SPACING_RADII..2.0 * CLOUD_CELL_SPACING_RADII).contains(&spacing));
            let cloud = &grid.chunks.get(&[0; 3]).unwrap().members[0];
            assert_eq!(cloud.recipe.family, Family::Cloud);
            assert_eq!(cloud.recipe.profile, recipe.profile);
            assert_ne!(cloud.recipe.seed, recipe.seed);
            assert_eq!(grid.detector_radius, 0.0);
            cloud.recipe.validate().unwrap();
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
        expansion.refresh(before, &recipes, 0.0, 1.0, 0.0);
        let source = expansion.get(identity, before, 0.0, 0.0, 1.0, 0.0).unwrap();
        let initial_seed = source.recipe.seed;
        let initial_anchor = source.anchor;
        let initial_position = source.relative;
        expansion.refresh(after, &recipes, 0.0, 1.0, 0.0);
        let source = expansion.get(identity, after, 0.0, 0.0, 1.0, 0.0).unwrap();
        assert_eq!(source.recipe.seed, initial_seed);
        assert_eq!(source.anchor, initial_anchor);
        assert!((source.relative[0] - initial_position[0] + 1.0).abs() < 1e-8);
        assert!(expansion.grids.iter().all(|grid| grid.chunks.len() <= 343));

        expansion.refresh(
            ([i64::MAX / 2, i64::MIN / 2, 0], [1e-10; 3]),
            &recipes,
            0.0,
            1.0,
            0.0,
        );
        assert!(!expansion.contains(identity));
        assert!(expansion.grids.iter().all(|grid| grid.chunks.len() <= 343));
        expansion.refresh(before, &recipes, 0.0, 1.0, 0.0);
        let regenerated = expansion.get(identity, before, 0.0, 0.0, 1.0, 0.0).unwrap();
        assert_eq!(regenerated.recipe.seed, initial_seed);
        assert_eq!(regenerated.relative, initial_position);
    }

    #[test]
    fn a_full_turn_leaves_sources_in_their_original_positions() {
        let recipes = [Recipe::spiral("galaxy", 1)];
        let observer = ([13, -2, 410], [-19.0, 27.0, 1.0]);
        let mut expansion = Expansion::new(78, &recipes);
        let mut camera = crate::camera::Camera::default();
        let [width, height] = [1920, 1080];
        let vertical = HALF_VERTICAL_FOV.tan();
        let frustum =
            FormationFrustum::new([vertical * f64::from(width) / f64::from(height), vertical]);
        let visible = |expansion: &Expansion, view: &View| {
            expansion
                .sources(observer, 287.0, 0.0, 1.0, 0.0)
                .filter_map(|source| {
                    let center =
                        [view.right, view.up, view.forward].map(|axis| dot(source.relative, axis));
                    let radius = f64::from(source.recipe.scale_light_years);
                    (center[2] > 0.0 && frustum.intersects(center, 3.0_f64.sqrt() * radius))
                        .then_some((
                            source.key,
                            source.recipe.seed,
                            source.relative,
                            source.weight,
                        ))
                })
                .collect::<Vec<_>>()
        };
        expansion.refresh(observer, &recipes, 0.0, 1.0, 0.0);
        let forward = visible(&expansion, &camera.view());
        assert!(!forward.is_empty());
        camera.look(std::f64::consts::PI, 0.0);
        expansion.refresh(observer, &recipes, 0.0, 1.0, 0.0);
        let backward = visible(&expansion, &camera.view());
        assert!(!backward.is_empty());
        assert_ne!(forward, backward);
        camera.look(std::f64::consts::PI, 0.0);
        expansion.refresh(observer, &recipes, 0.0, 1.0, 0.0);
        assert_eq!(visible(&expansion, &camera.view()), forward);
        assert_eq!(expansion.grids[0].chunks.len(), 343);
    }

    #[test]
    fn camera_sector_endpoints_keep_surrounding_cells_and_replay_stable() {
        let recipes = [Recipe::spiral("galaxy", 1)];
        let mut expansion = Expansion::new(78, &recipes);
        let corner = [i64::MAX, i64::MIN, i64::MAX];
        let near = (corner, [511.75, -511.75, 4.0]);
        let across = ([i64::MIN, i64::MAX, i64::MIN], [-511.75, 511.75, -4.0]);
        let snapshot = |expansion: &mut Expansion, observer| {
            expansion.refresh(observer, &recipes, 0.0, 1.0, 0.0);
            assert_eq!(expansion.grids[0].chunks.len(), 343);
            let sources = expansion
                .sources(observer, 287.0, 0.0, 1.0, 0.0)
                .map(|source| {
                    (
                        source.key,
                        source.recipe.seed,
                        source.relative,
                        source.weight,
                    )
                })
                .collect::<Vec<_>>();
            for axis in 0..3 {
                assert!(sources.iter().any(|entry| entry.2[axis] < 0.0));
                assert!(sources.iter().any(|entry| entry.2[axis] > 0.0));
            }
            sources
        };
        let original = snapshot(&mut expansion, near);
        let other_side = snapshot(&mut expansion, across);
        assert_ne!(original[0].1, other_side[0].1);
        assert_eq!(snapshot(&mut expansion, near), original);
    }

    #[test]
    fn large_disks_remain_fixed_and_fade_before_a_fast_approach() {
        let mut recipes: Vec<_> = (0..EXTENDED_FIELD_SIZE - 1)
            .map(|index| {
                let mut recipe = Recipe::elliptical(format!("spheroid-{index}"), index as u64);
                recipe.scale_light_years = 48_000.0;
                recipe
            })
            .collect();
        let mut large = Recipe::spiral("dusty-disk", 6_000);
        large.scale_light_years = 70_000.0;
        let radius = f64::from(large.scale_light_years);
        recipes.push(large.clone());

        let observer = ([0; 3], [0.0; 3]);
        let mut expansion = Expansion::new(78, &recipes);
        let identity = Identity {
            grid: expansion.grids.len() - 1,
            cell: [0; 3],
            slot: 0,
        };
        expansion.refresh(observer, &recipes, 0.0, 1.0, 0.0);
        let grid = &expansion.grids[identity.grid];
        assert!(grid.large_disks);
        let chunk = &grid.chunks[&identity.cell];
        assert_eq!(chunk.members.len(), 1);
        let member = &chunk.members[0];
        assert_eq!(member.recipe.scale_light_years, large.scale_light_years);
        assert_eq!(
            member.recipe.appearance.dust_density,
            large.appearance.dust_density
        );
        assert_eq!(member.recipe.motion.orbit_radius_light_years, 0.0);
        member.recipe.validate().unwrap();
        let position = member.body;
        let seed = member.recipe.seed;

        let weight = |distance, speed| {
            let [x, y, z] = position.offset;
            expansion
                .source(
                    identity,
                    grid,
                    chunk,
                    member,
                    [distance - x, -y, -z],
                    0.0,
                    1.0,
                    speed,
                )
                .map_or(0.0, |source| source.weight)
        };
        assert_eq!(weight(8.0 * radius, 0.0), 0.0);
        assert!((0.2..0.8).contains(&weight(12.0 * radius, 0.0)));
        assert_eq!(weight(16.0 * radius, 0.0), 1.0);
        let speed = 2.0 * radius;
        assert_eq!(weight(13.0 * speed, speed), 0.0);
        assert!((0.2..0.8).contains(&weight(18.0 * speed, speed)));
        assert_eq!(weight(23.0 * speed, speed), 1.0);

        expansion.refresh(([60_000; 3], [0.0; 3]), &recipes, 0.0, 1.0, 0.0);
        assert!(!expansion.contains(identity));
        expansion.refresh(observer, &recipes, 0.0, 1.0, 0.0);
        let revisited = &expansion.grids[identity.grid].chunks[&identity.cell].members[0];
        assert_eq!(revisited.body, position);
        assert_eq!(revisited.recipe.seed, seed);
    }

    #[test]
    fn cruise_skips_tiny_cells_and_slowing_restores_the_seeded_region() {
        let galaxy = Recipe::spiral("galaxy", 1);
        let mut cloud = Recipe::cloud("planetary-nebula", 2);
        cloud.scale_light_years = 0.12;
        let recipes = [galaxy, cloud];
        let observer = ([0; 3], [0.0; 3]);
        let distant = ([19, -211, 939], [-19.0, 27.0, 1.0]);
        let mut expansion = Expansion::new(78, &recipes);
        let travel_speed = 100_000.0;
        let home_distance = 1_000_000.0;
        let snapshot = |expansion: &Expansion, observer, speed| {
            expansion
                .sources(observer, 287.0, home_distance, 1.0, speed)
                .filter(|source| source.recipe.family == Family::Cloud)
                .map(|source| {
                    (
                        source.key,
                        source.recipe.seed,
                        source.relative,
                        source.weight,
                    )
                })
                .collect::<Vec<_>>()
        };
        expansion.refresh(observer, &recipes, home_distance, 1.0, travel_speed);
        assert!(expansion.grids[1].chunks.is_empty());
        assert!(!expansion.grids[0].chunks.is_empty());
        assert!(snapshot(&expansion, observer, travel_speed).is_empty());

        expansion.refresh(observer, &recipes, home_distance, 1.0, 0.0);
        let before = snapshot(&expansion, observer, 0.0);
        let (super::super::Key::Generated(identity), _, relative, weight) = before[0] else {
            unreachable!();
        };
        let middle_speed = dot(relative, relative).sqrt() / 10.0;
        let transitioning = expansion
            .get(identity, observer, 287.0, home_distance, 1.0, middle_speed)
            .unwrap();
        assert!(transitioning.weight > 0.0 && transitioning.weight < weight);

        expansion.refresh(distant, &recipes, home_distance, 1.0, travel_speed);
        assert!(snapshot(&expansion, distant, travel_speed).is_empty());
        assert!(
            expansion
                .get(identity, observer, 287.0, home_distance, 1.0, travel_speed)
                .is_none()
        );
        expansion.refresh(distant, &recipes, home_distance, 1.0, 0.0);
        assert!(!snapshot(&expansion, distant, 0.0).is_empty());
        expansion.refresh(observer, &recipes, home_distance, 1.0, 0.0);
        assert_eq!(snapshot(&expansion, observer, 0.0), before);
    }

    #[test]
    fn extended_survey_resolves_luminous_companions_on_repeated_cruise_passes() {
        let galaxy_radius = 48_000.0;
        let mut recipes: Vec<_> = (0..EXTENDED_FIELD_SIZE)
            .map(|index| {
                let mut recipe = Recipe::elliptical(format!("galaxy-{index}"), index as u64);
                recipe.scale_light_years = galaxy_radius;
                recipe
            })
            .collect();
        let mut cluster = Recipe::globular_cluster("globular", 71);
        cluster.scale_light_years = 112.0;
        cluster.motion.rotation_radians_per_second = -0.003;
        cluster.motion.orbit_radius_light_years = 13.0;
        let mut cloud = Recipe::cloud("emitting-complex", 72);
        cloud.scale_light_years = 480.0;
        cloud.motion.rotation_radians_per_second = 0.018;
        cloud.motion.orbit_radius_light_years = 72.0;
        let mut envelope = Recipe::cloud("planetary-envelope", 73);
        envelope.scale_light_years = 0.12;
        recipes.extend([cluster.clone(), cloud.clone(), envelope]);

        let mut expansion = Expansion::new(78, &recipes);
        let observer = ([13_065, -42, 8_801], [381.0, -139.0, 12.0]);
        let another_region = ([-44_244, 5_333, -80_516], [-41.0, 221.0, -318.0]);
        let speed = 0.75 * f64::from(galaxy_radius);
        let home_distance = 12_000_000.0;
        let elapsed = 108.0;
        let camera = crate::camera::Camera::default();
        let view = camera.view();
        let vertical = HALF_VERTICAL_FOV.tan();
        let frustum = FormationFrustum::new([vertical * (7680.0 / 4320.0), vertical]);
        let snapshot = |expansion: &mut Expansion, observer| {
            expansion.refresh(observer, &recipes, home_distance, 1.0, speed);
            assert!(expansion.grids.iter().all(|grid| grid.chunks.len() <= 343));
            expansion
                .sources(observer, elapsed, home_distance, 1.0, speed)
                .filter_map(|source| {
                    let expected = match source.recipe.family {
                        Family::GlobularCluster => &cluster,
                        Family::Cloud => &cloud,
                        _ => return None,
                    };
                    // The sub-light-year envelope remains absent at cruise.
                    assert_eq!(source.recipe.scale_light_years, expected.scale_light_years);
                    assert_eq!(
                        source.recipe.motion.rotation_radians_per_second,
                        expected.motion.rotation_radians_per_second,
                    );
                    assert_eq!(
                        source.recipe.motion.orbit_radius_light_years,
                        expected.motion.orbit_radius_light_years,
                    );
                    assert!(dot(source.relative, source.relative).sqrt() > 7.0 * speed);
                    let position =
                        [view.right, view.up, view.forward].map(|axis| dot(source.relative, axis));
                    let radius = f64::from(source.recipe.scale_light_years);
                    let pixel_radius = (2160.0 / vertical) * radius / position[2];
                    (position[2] > 0.0
                        && frustum.intersects(position, radius * 3.0_f64.sqrt())
                        && crate::formation_projection::detail_visibility(
                            source.recipe.family,
                            pixel_radius,
                            4320,
                        ) > 0.0)
                        .then_some((source.recipe.family, source.recipe.seed, source.relative))
                })
                .collect::<Vec<_>>()
        };
        let first = snapshot(&mut expansion, observer);
        let second = snapshot(&mut expansion, another_region);
        for field in [&first, &second] {
            for family in [Family::GlobularCluster, Family::Cloud] {
                assert!(
                    field
                        .iter()
                        .filter(|(entry, _, _)| *entry == family)
                        .count()
                        >= 2
                );
            }
        }
        assert_ne!(first, second);
        assert_eq!(snapshot(&mut expansion, observer), first);
    }
}

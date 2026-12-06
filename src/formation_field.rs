//! Native flight through one imported formation library.

#[path = "formation_field/expansion.rs"]
mod expansion;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, mpsc};

use pixshell_formation::volume::Volume;
use pixshell_formation::{DeepField, Family, Profile, Recipe, SUPPORTED_FAMILIES, compile};

use crate::astronomy::HALF_VERTICAL_FOV;
use crate::camera::{Camera, SECTOR_SIZE, View, cross, dot};
use crate::encounter::Encounter;
use crate::formation_projection::{
    FormationFrustum, Placement, Preview, detail_visibility, render_revision,
};
use crate::optics::append_diffraction;
use crate::render::{ProjectedStar, stabilize_compact_emitters};
use expansion::Expansion;

const GRID: usize = 120;
const PROMINENT_DISK_GRID: usize = 160;
const STANDARD_VISIBLE_LIMIT: usize = 6;
const LARGE_NATIVE_VISIBLE_LIMIT: usize = 18;
const SURVEY_VISIBLE_LIMIT: usize = 208;
const WEB_SURVEY_VISIBLE_LIMIT: usize = 24;
const LARGE_NATIVE_LIBRARY_SIZE: usize = 16_384;
const PRELOAD_LIMIT: usize = 2;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const MAX_FIELD_LAYERS: usize = SURVEY_VISIBLE_LIMIT + PRELOAD_LIMIT + 2;
#[cfg(test)]
const STANDARD_CACHE_LIMIT: usize = STANDARD_VISIBLE_LIMIT + PRELOAD_LIMIT;
const GOLDEN_ANGLE: f64 = 2.399_963_229_728_653;
const DETAIL_TRANSITION_SECONDS: f32 = 0.78;
const RESAMPLING_SECONDS: f32 = 0.48;
const DETAIL_RANK_HYSTERESIS: f64 = 1.15;
const DENSE_SURVEY_SIZE: usize = 96;
const SURVEY_SPACING_REFERENCE: f64 = 1024.0;
const DETECTOR_SIGMA: f32 = 0.46;
const STELLAR_SURFACE_RADIUS_1080: f64 = 10.0;
const FIELD_TRAVEL_RATE: f64 = 3.0;
const MIN_OBSERVATION_SECONDS: f64 = 7.0;
const FULL_OBSERVATION_SECONDS: f64 = 13.0;
const CRUISE_RADIUS_PER_SECOND: f64 = 0.75;
const EXTENDED_FIELD_SIZE: usize = 4096;
const OPENING_PASS_CLEARANCE: f64 = 8.0;
const OPENING: [[f64; 3]; STANDARD_VISIBLE_LIMIT] = [
    [-0.40, 0.12, 12.5],
    [0.40, -0.11, 14.0],
    [-0.12, -0.33, 16.0],
    [-0.57, -0.25, 16.5],
    [0.18, 0.31, 18.0],
    [0.62, 0.25, 20.0],
];
const CINEMATIC_OPENING: [OpeningGalaxy; 2] = [
    OpeningGalaxy {
        family: Family::Spiral,
        direction: [-0.56, 0.22, 1.0],
        depth_in_radii: 10.15,
        inclination_degrees: [51.0, 60.0],
    },
    OpeningGalaxy {
        family: Family::BarredSpiral,
        direction: [0.56, -0.19, 1.0],
        depth_in_radii: 10.6,
        inclination_degrees: [62.0, 71.0],
    },
];

type Anchor = ([i64; 3], [f64; 3]);

struct OpeningGalaxy {
    family: Family,
    direction: [f64; 3],
    depth_in_radii: f64,
    inclination_degrees: [f64; 2],
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Key {
    Authored(usize),
    Generated(expansion::Identity),
}

struct Source<'a> {
    key: Key,
    body: &'a Body,
    recipe: &'a Recipe,
    anchor: Anchor,
    relative: [f64; 3],
    seconds: f64,
    weight: f32,
    detector_radius: f32,
    volume_grid: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Body {
    offset: [f64; 3],
    axes: [[f64; 3]; 3],
    optics: CompactOptics,
    prominent_disk: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CompactOptics {
    color: [f32; 3],
    brightness: f32,
}

impl CompactOptics {
    fn new(recipe: &Recipe, seed: u64) -> Self {
        let appearance = &recipe.appearance;
        let old = appearance
            .stellar_color
            .map(|value| value * appearance.stellar_light);
        let young = appearance
            .young_color
            .map(|value| value * appearance.arm_light);
        let gas = appearance
            .gas_color
            .map(|value| value * appearance.gas_light);
        let color = match recipe.profile {
            Some(Profile::Star { limb_darkening, .. }) => {
                let model = compile(recipe).expect("a Deep Field contains validated star recipes");
                let photosphere = model.photosphere().expect("a star has a photosphere");
                // The linear limb law integrates to a factor of 1 - u / 3.
                photosphere
                    .reference_color()
                    .map(|value| value * (1.0 - limb_darkening / 3.0))
            }
            Some(Profile::Elliptical { .. }) => old,
            Some(Profile::GlobularCluster { giant_fraction, .. }) => {
                std::array::from_fn(|channel| {
                    let stellar = appearance.stellar_color[channel];
                    let giants = appearance.young_color[channel];
                    (stellar + (giants - stellar) * giant_fraction) * appearance.stellar_light
                })
            }
            Some(Profile::Cloud { .. }) => std::array::from_fn(|i| 0.76 * gas[i] + 0.24 * young[i]),
            None => std::array::from_fn(|i| 0.72 * old[i] + 0.26 * young[i] + 0.045 * gas[i]),
        };
        let maximum = color.into_iter().fold(0.0, f32::max);
        let shoulder = if recipe.family == Family::Star {
            0.69
        } else {
            0.76
        };
        let exposure = shoulder / (0.38 + maximum);
        let brightness = fraction(seed ^ 0x7d1a_24ed_9eb1_f84a) as f32;
        let brightness = 0.40 + 0.70 * brightness.powf(1.4) + 1.10 * brightness.powi(12);
        Self {
            color: color.map(|value| value * exposure),
            brightness,
        }
    }

    fn project(
        &self,
        center: [f32; 2],
        apparent_radius: f32,
        gain: f32,
        depth: f32,
    ) -> ProjectedStar {
        // Unresolved light is a detector point of constant width.
        // The real volume is the only representation allowed to grow on screen.
        let radius = apparent_radius.min(1.0);
        let compression = 0.16 + 0.84 * (radius / (radius + 3.2)).sqrt();
        let color = self
            .color
            .map(|value| value * gain * self.brightness * compression);
        let mut point = ProjectedStar::gaussian(center, [DETECTOR_SIGMA; 2], color);
        point.depth = depth;
        point
    }
}

fn smooth(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

#[derive(Clone)]
struct Cached {
    key: Key,
    volume: Arc<Volume>,
    placement: Placement,
    revision: u64,
    last_seen: u64,
    detail: f32,
    previous_grid: Option<(Placement, f32)>,
}

type BakeResult = (Key, Result<Arc<Volume>, String>);
type BakeJob = (Key, Recipe, usize);

struct Baker {
    #[cfg(not(target_arch = "wasm32"))]
    jobs: mpsc::SyncSender<BakeJob>,
    #[cfg(not(target_arch = "wasm32"))]
    completed: mpsc::Receiver<BakeResult>,
    #[cfg(target_arch = "wasm32")]
    requested: Option<BakeJob>,
}

impl Baker {
    #[cfg(not(target_arch = "wasm32"))]
    fn new() -> Result<Self, String> {
        let (jobs, requested) = mpsc::sync_channel::<BakeJob>(1);
        let (finished, completed) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("Flight formation preparation".into())
            .spawn(move || {
                while let Ok((key, recipe, grid)) = requested.recv() {
                    let result = Self::bake(&recipe, grid);
                    if finished.send((key, result)).is_err() {
                        break;
                    }
                }
            })
            .map_err(|error| format!("Could not start formation preparation: {error}"))?;
        Ok(Self { jobs, completed })
    }

    #[cfg(target_arch = "wasm32")]
    fn new() -> Result<Self, String> {
        Ok(Self { requested: None })
    }

    fn bake(recipe: &Recipe, grid: usize) -> Result<Arc<Volume>, String> {
        compile(recipe)
            .map_err(|error| error.to_string())
            .and_then(|formation| {
                Volume::build(&formation, grid).map_err(|error| error.to_string())
            })
            .map(Arc::new)
            .map_err(|error| format!("Could not prepare {}: {error}", recipe.id))
    }

    fn submit(&mut self, job: BakeJob) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.jobs.try_send(job).is_ok()
        }
        #[cfg(target_arch = "wasm32")]
        {
            debug_assert!(self.requested.is_none());
            self.requested = Some(job);
            true
        }
    }

    fn completed(&mut self) -> Result<Option<BakeResult>, mpsc::TryRecvError> {
        #[cfg(not(target_arch = "wasm32"))]
        match self.completed.try_recv() {
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            result => result.map(Some),
        }
        #[cfg(target_arch = "wasm32")]
        {
            // The browser already prepares volumes on its rendering worker.
            // Bound preparation to one requested formation per update.
            Ok(self
                .requested
                .take()
                .map(|(key, recipe, grid)| (key, Self::bake(&recipe, grid))))
        }
    }
}

pub(crate) struct FormationField {
    library: Arc<DeepField>,
    seed: u64,
    anchor: Anchor,
    bodies: Vec<Body>,
    typical_radius: f64,
    stellar_detector: bool,
    observation_speed: f64,
    travel_optimization: u8,
    last_selection: Option<SelectionPose>,
    expansion: Expansion,
    reveal: f32,
    visible_limit: usize,
    cache: Vec<Cached>,
    visible: Vec<Key>,
    sampling: Vec<(Key, usize)>,
    baker: Option<Baker>,
    pending: Option<Key>,
    prepared: Option<(Key, Arc<Volume>)>,
    failed: HashSet<Key>,
    error: Option<String>,
    frame: u64,
    elapsed: f64,
    ready: bool,
}

#[derive(Clone, Copy)]
struct SelectionPose {
    anchor: Anchor,
    forward: [f64; 3],
    up: [f64; 3],
    size: [u32; 2],
    elapsed: f64,
}

impl FormationField {
    pub(crate) fn seeded(library: Arc<DeepField>, camera: &Camera, seed: u64) -> Self {
        let bodies = layout_with_seed(&library.formations, &camera.view(), seed);
        Self::with_layout(library, camera.sector_position(), seed, bodies)
    }

    fn with_layout(library: Arc<DeepField>, anchor: Anchor, seed: u64, bodies: Vec<Body>) -> Self {
        let galaxy_scale = galactic_radius(&library.formations);
        let typical_radius = galaxy_scale
            .or_else(|| median_radius(library.formations.iter()))
            .unwrap_or(1.0);
        let stellar_detector =
            library.formations.len() >= DENSE_SURVEY_SIZE && galaxy_scale.is_some();
        let count = bodies.len();
        let (baker, error) = if count == 0 {
            (
                None,
                Some("The deep field library has no formations.".into()),
            )
        } else {
            match Baker::new() {
                Ok(baker) => (Some(baker), None),
                Err(error) => (None, Some(error)),
            }
        };
        let expansion = Expansion::new(seed, &library.formations);
        let visible_limit = visible_volume_limit(library.formations.len());
        Self {
            library,
            seed,
            anchor,
            bodies,
            typical_radius,
            stellar_detector,
            observation_speed: 0.0,
            travel_optimization: 0,
            last_selection: None,
            expansion,
            reveal: 0.0,
            visible_limit,
            cache: Vec::with_capacity(visible_limit + PRELOAD_LIMIT),
            visible: Vec::with_capacity(visible_limit),
            sampling: Vec::with_capacity(visible_limit + PRELOAD_LIMIT),
            baker,
            pending: None,
            prepared: None,
            failed: HashSet::new(),
            error,
            frame: 0,
            elapsed: 0.0,
            ready: false,
        }
    }

    pub(crate) fn capture_copy(&self) -> Self {
        let mut field = Self::with_layout(
            Arc::clone(&self.library),
            self.anchor,
            self.seed,
            self.bodies.clone(),
        );
        field.elapsed = self.elapsed;
        field.frame = self.frame;
        field.observation_speed = self.observation_speed;
        field.travel_optimization = self.travel_optimization;
        field.last_selection = self.last_selection;
        field.ready = self.ready && field.baker.is_some();
        field.cache.clone_from(&self.cache);
        field.visible.clone_from(&self.visible);
        field.sampling.clone_from(&self.sampling);
        field
    }

    pub(crate) fn name(&self) -> &str {
        &self.library.name
    }

    pub(crate) fn len(&self) -> usize {
        self.bodies.len()
    }

    pub(crate) fn seed(&self) -> u64 {
        self.seed
    }

    pub(crate) fn ready(&self) -> bool {
        self.ready
    }

    pub(crate) fn set_travel_optimization(&mut self, level: u8) {
        let level = level.min(100);
        if self.travel_optimization != level {
            self.last_selection = None;
            self.travel_optimization = level;
        }
    }

    fn volume_cache_limit(&self) -> usize {
        self.visible_limit + PRELOAD_LIMIT
    }

    pub(crate) fn progress(&self) -> (usize, usize) {
        let count = self.visible.iter().filter(|&&key| self.cached(key)).count();
        (count, self.visible.len())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn frame_prepared(&self) -> bool {
        let (ready, required) = self.progress();
        self.ready && (ready == required || self.prepared.is_some())
    }

    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(crate) fn reset(&mut self, camera: &Camera) {
        self.anchor = camera.sector_position();
        self.bodies = layout_with_seed(&self.library.formations, &camera.view(), self.seed);
        self.cache
            .retain(|cached| matches!(cached.key, Key::Authored(_)));
        for cached in &mut self.cache {
            let Key::Authored(index) = cached.key else {
                continue;
            };
            let body = self.bodies[index];
            cached.placement = Placement::from_offset(
                self.library.formations[index].clone(),
                Arc::clone(&cached.volume),
                cached.revision,
                self.anchor,
                body.offset,
                body.axes,
            );
            cached.detail = 0.0;
            cached.previous_grid = None;
        }
        self.visible.clear();
        self.sampling.clear();
        self.prepared = None;
        self.reveal = 0.0;
        self.elapsed = 0.0;
        self.observation_speed = 0.0;
        self.last_selection = None;
        self.ready = false;
    }

    pub(crate) fn update(&mut self, camera: &Camera, size: [u32; 2], seconds: f64) {
        if self.ready && seconds.is_finite() && seconds > 0.0 {
            self.elapsed += seconds;
        }
        self.frame += 1;
        self.observation_speed = camera.travel_speed();
        let observer = camera.sector_position();
        let origin = relative_anchor(self.anchor, observer);
        let home_distance = dot(origin, origin).sqrt();
        self.reveal = smooth((((home_distance / self.typical_radius) - 42.0) / 118.0) as f32);
        let view = camera.view();
        let pose = SelectionPose {
            anchor: observer,
            forward: view.forward,
            up: view.up,
            size,
            elapsed: self.elapsed,
        };
        if self.should_select(pose) {
            self.select_models(camera, size, view, observer, home_distance);
            self.last_selection = Some(pose);
        }
        self.collect(observer);
        for cached in &mut self.cache {
            if self.visible.contains(&cached.key) {
                cached.last_seen = self.frame;
            }
        }
        self.update_visible_detail(seconds);
        self.queue_preparation(observer);
    }

    fn should_select(&self, pose: SelectionPose) -> bool {
        let Some(last) = self.last_selection else {
            return true;
        };
        if pose.size != last.size {
            return true;
        }
        if pose.anchor == last.anchor
            && pose.forward == last.forward
            && pose.up == last.up
            && pose.elapsed == last.elapsed
        {
            return false;
        }
        let interval = f64::from(self.travel_optimization) * 0.0008;
        if pose.elapsed - last.elapsed >= interval {
            return true;
        }
        // A fast move or turn gets a fresh selection immediately. The
        // resident models and all light are projected at every rendered pose.
        let displacement = relative_anchor(pose.anchor, last.anchor);
        dot(displacement, displacement) > (0.30 * self.typical_radius).powi(2)
            || dot(pose.forward, last.forward) < 0.999_68
            || dot(pose.up, last.up) < 0.999_68
    }

    fn select_models(
        &mut self,
        camera: &Camera,
        size: [u32; 2],
        view: View,
        observer: Anchor,
        home_distance: f64,
    ) {
        let passage_speed = self.passage_speed();
        self.expansion.refresh(
            observer,
            &self.library.formations,
            home_distance,
            self.reveal,
            passage_speed,
        );
        self.failed.retain(|&key| match key {
            Key::Authored(_) => true,
            Key::Generated(identity) => self.expansion.contains(identity),
        });
        let large_survey = self.visible_limit > LARGE_NATIVE_VISIBLE_LIMIT;
        let residents = large_survey.then(|| {
            self.cache
                .iter()
                .filter(|entry| entry.detail > 0.0 || self.visible.contains(&entry.key))
                .map(|entry| entry.key)
                .collect::<Vec<_>>()
        });
        let previous = residents.as_deref().unwrap_or(&self.visible);
        let mut candidates = rank_sources(
            self.sources(observer),
            &view,
            size,
            previous,
            self.visible_limit,
            self.library.formations.len() >= DENSE_SURVEY_SIZE,
        );
        if large_survey {
            // Residence protects selection. The projected size still decides
            // which of the selected objects need the finest sampling.
            candidates
                .visible
                .sort_by(|left, right| right.score.total_cmp(&left.score));
        }
        self.visible.clear();
        self.visible
            .extend(candidates.visible.iter().map(|rank| rank.key));
        let mut sampling = std::mem::take(&mut self.sampling);
        sampling.clear();
        sampling.extend(
            candidates
                .visible
                .into_iter()
                .chain(candidates.preload)
                .enumerate()
                .filter_map(|(slot, rank)| {
                    let source = self.source(rank.key, observer)?;
                    Some((
                        rank.key,
                        sampling_grid(
                            source.recipe.family,
                            source.volume_grid,
                            rank.pixel_radius,
                            slot,
                            large_survey,
                        ),
                    ))
                }),
        );
        self.sampling = sampling;
        if large_survey && !size.contains(&0) {
            self.release_offscreen_details(camera, size);
        }
    }

    fn release_offscreen_details(&mut self, camera: &Camera, size: [u32; 2]) {
        let observer = camera.sector_position();
        let mut cache = std::mem::take(&mut self.cache);
        for resident in &mut cache {
            if resident.detail > 0.0
                && !self.visible.contains(&resident.key)
                && self.source(resident.key, observer).is_none_or(|source| {
                    resident
                        .placement
                        .project(camera, size, source.seconds)
                        .is_none()
                })
            {
                // There are no pixels to fade after passing through the
                // viewport or the physical close-pass visibility boundary.
                resident.detail = 0.0;
                resident.previous_grid = None;
            }
        }
        self.cache = cache;
    }

    /// Poll the existing view while the export clock is held at one pose.
    pub(crate) fn poll_preparation(&mut self, camera: &Camera) {
        let observer = camera.sector_position();
        self.collect(observer);
        self.update_visible_detail(0.0);
        self.queue_preparation(observer);
    }

    fn update_visible_detail(&mut self, seconds: f64) {
        let (prepared, required) = self.progress();
        // A valid but empty viewport still permits flight. Let authored fades
        // and projections decide what emits once the camera moves.
        self.ready |= self.baker.is_some() && self.error.is_none() && prepared == required;
        let transition = if seconds.is_finite() {
            ((seconds as f32) / DETAIL_TRANSITION_SECONDS).clamp(0.0, 1.0)
        } else {
            0.0
        };
        for cached in &mut self.cache {
            let in_view = self.visible.contains(&cached.key);
            cached.detail = if in_view {
                (cached.detail + transition).min(1.0)
            } else {
                (cached.detail - transition).max(0.0)
            };
            if let Some((_, progress)) = &mut cached.previous_grid {
                *progress += transition * (DETAIL_TRANSITION_SECONDS / RESAMPLING_SECONDS);
                if *progress >= 1.0 {
                    cached.previous_grid = None;
                }
            }
        }
    }

    fn queue_preparation(&mut self, observer: Anchor) {
        if self.pending.is_some() || self.prepared.is_some() || self.baker.is_none() {
            return;
        }
        let available = || {
            self.sampling
                .iter()
                .copied()
                .filter(|(key, _)| !self.failed.contains(key))
        };
        let request = available().find(|(key, _)| !self.cached(*key)).or_else(|| {
            if self.cache.iter().any(|entry| entry.previous_grid.is_some()) {
                return None;
            }
            available().find(|&(key, grid)| {
                self.visible.contains(&key)
                    && self.cache.iter().any(|entry| {
                        let current = entry.volume.resolution();
                        entry.key == key && (current < grid || current >= 2 * grid)
                    })
            })
        });
        if let Some((index, grid)) = request
            && let Some(source) = self.source(index, observer)
        {
            let job = (index, source.recipe.clone(), grid);
            if self.baker.as_mut().expect("checked baker").submit(job) {
                self.pending = Some(index);
            } else {
                self.baker = None;
                self.error = Some("Formation preparation stopped.".into());
            }
        }
    }

    pub(crate) fn previews<'a>(
        &'a self,
        camera: &Camera,
        size: [u32; 2],
    ) -> Vec<(Preview<'a>, f32)> {
        let mut result = Vec::with_capacity(self.cache.len() + 1);
        for cached in self.cache.iter().filter(|cached| cached.detail > 0.0) {
            let Some(source) = self.source(cached.key, camera.sector_position()) else {
                continue;
            };
            let exposure = if self.library.formations.len() >= DENSE_SURVEY_SIZE
                && !matches!(source.recipe.family, Family::Star | Family::Cloud)
            {
                1.72
            } else {
                1.0
            };
            let light = smooth(cached.detail) * source.weight;
            let refined = cached
                .previous_grid
                .as_ref()
                .map_or(1.0, |(_, mix)| smooth(*mix));
            let mut add = |placement: &'a Placement, weight: f32| {
                if weight > 0.0
                    && let Some((mut preview, depth)) =
                        placement.project(camera, size, source.seconds)
                {
                    preview.intensity *= light * weight;
                    preview.exposure *= exposure;
                    result.push((preview, depth));
                }
            };
            if let Some((previous, _)) = &cached.previous_grid {
                add(previous, 1.0 - refined);
            }
            add(&cached.placement, refined);
        }
        result.sort_by(|first, second| second.1.total_cmp(&first.1));
        result
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn review_preview_families(&self, camera: &Camera, size: [u32; 2]) -> [usize; 6] {
        let mut counts = [0; 6];
        for cached in self.cache.iter().filter(|cached| cached.detail > 0.0) {
            let Some(source) = self.source(cached.key, camera.sector_position()) else {
                continue;
            };
            if cached
                .placement
                .project(camera, size, source.seconds)
                .is_some()
            {
                let family = SUPPORTED_FAMILIES
                    .iter()
                    .position(|&family| family == source.recipe.family)
                    .expect("A projected formation uses a supported family");
                counts[family] += 1;
            }
        }
        counts
    }

    /// Keep a detector-sized signal until the authored volume contributes light.
    pub(crate) fn append_distant(
        &self,
        camera: &Camera,
        size: [u32; 2],
        stars: &mut Vec<ProjectedStar>,
    ) {
        if size.contains(&0) {
            return;
        }
        let start = stars.len();
        let view = camera.view();
        let camera_axes = [view.right, view.up, view.forward];
        let half = size.map(|edge| f64::from(edge) * 0.5);
        let focal = half[1] / HALF_VERTICAL_FOV.tan();
        let relative_pixel = size[1] as f32 / 1080.0;
        let detail_by_key: HashMap<_, _> = self
            .cache
            .iter()
            .filter(|cached| cached.detail > 0.0)
            .map(|cached| (cached.key, smooth(cached.detail)))
            .collect();
        for source in self.sources(camera.sector_position()) {
            let Source {
                key,
                body,
                recipe,
                relative,
                seconds,
                weight,
                detector_radius,
                ..
            } = source;
            let radius = f64::from(recipe.scale_light_years);
            let depth = dot(relative, view.forward);
            if depth <= 0.0 || (detector_radius == 0.0 && focal * radius / depth < 0.30) {
                continue;
            }
            let encounter = Encounter::new(camera_axes.map(|axis| dot(relative, axis)), radius);
            let [x, y, depth] = encounter.center;
            let apparent_radius = focal * radius * encounter.scale / depth;
            let optical_radius = apparent_radius.max(f64::from(detector_radius * relative_pixel));
            let position = [focal * x / depth, -focal * y / depth];
            let stellar = recipe.family == Family::Star;
            let margin = if stellar {
                16.0 * relative_pixel.max(1.0)
            } else {
                2.4
            };
            if optical_radius < 0.30
                || (0..2).any(|axis| position[axis].abs() > half[axis] + f64::from(margin))
            {
                continue;
            }
            let detail = detail_by_key.get(&key).copied().unwrap_or(0.0);
            let detail = detail * detail_visibility(recipe.family, apparent_radius, size[1]);
            let detect = smooth((optical_radius as f32 - 0.30) / 0.9);
            let gain = (1.0 - detail)
                * recipe.motion.intensity_at(seconds)
                * encounter.transmission as f32
                * detect
                * weight;
            if gain == 0.0 || body.optics.color == [0.0; 3] {
                continue;
            }
            let center = std::array::from_fn(|axis| (half[axis] + position[axis]) as f32);
            let mut projected =
                body.optics
                    .project(center, optical_radius as f32, gain, depth as f32);
            if stellar {
                // A compact photosphere is convolved with the same optical
                // point spread in flight. Its footprint grows in device pixels.
                let optics = relative_pixel.clamp(0.45, 2.4);
                projected.radii = projected.radii.map(|radius| radius * optics.sqrt());
                if body.optics.brightness > 1.48 {
                    let start_glare = stars.len();
                    let intensity = projected.color.into_iter().fold(0.0, f32::max);
                    let flux = f64::from((intensity * 3.8).min(2.4));
                    append_diffraction(
                        stars,
                        center,
                        projected.color,
                        flux,
                        optics,
                        size.map(|e| e as f32),
                    );
                    if stars
                        .get(start_glare)
                        .is_some_and(|glare| glare.radii[0] == glare.radii[1])
                    {
                        stars.remove(start_glare);
                    }
                    for glare in &mut stars[start_glare..] {
                        glare.depth = projected.depth;
                    }
                }
            }
            stars.push(projected);
        }
        stabilize_compact_emitters(&mut stars[start..]);
        stars[start..].sort_unstable_by(|first, second| second.depth.total_cmp(&first.depth));
    }

    /// Scale travel to the field's characteristic distances, independent of
    /// the current viewport, selected volumes, and generated cell turnover.
    pub(crate) fn speed_scale(&self) -> f64 {
        FIELD_TRAVEL_RATE * self.typical_radius / 36.0
    }

    fn passage_speed(&self) -> f64 {
        // Keep the optical clearance of a cruise-speed pass without moving
        // the exclusion zone past the edge of every grid at higher speeds.
        self.observation_speed
            .min(CRUISE_RADIUS_PER_SECOND * self.typical_radius)
    }

    fn sources(&self, observer: Anchor) -> impl Iterator<Item = Source<'_>> {
        let origin = relative_anchor(self.anchor, observer);
        let home_distance = dot(origin, origin).sqrt();
        self.bodies
            .iter()
            .zip(&self.library.formations)
            .enumerate()
            .filter_map(move |(index, (body, recipe))| {
                self.travel_source(index, body, recipe, origin)
            })
            .chain(self.expansion.sources(
                observer,
                self.elapsed,
                home_distance,
                self.reveal,
                self.passage_speed(),
            ))
    }

    fn source(&self, key: Key, observer: Anchor) -> Option<Source<'_>> {
        match key {
            Key::Authored(index) => self.travel_source(
                index,
                self.bodies.get(index)?,
                self.library.formations.get(index)?,
                relative_anchor(self.anchor, observer),
            ),
            Key::Generated(identity) => {
                let origin = relative_anchor(self.anchor, observer);
                let home_distance = dot(origin, origin).sqrt();
                self.expansion.get(
                    identity,
                    observer,
                    self.elapsed,
                    home_distance,
                    self.reveal,
                    self.passage_speed(),
                )
            }
        }
    }

    fn travel_source<'a>(
        &self,
        index: usize,
        body: &'a Body,
        recipe: &'a Recipe,
        origin: [f64; 3],
    ) -> Option<Source<'a>> {
        let mut source = authored_source(index, body, recipe, self.anchor, origin, self.elapsed);
        source.weight =
            flight_visibility(dot(source.relative, source.relative), self.passage_speed());
        if self.stellar_detector && recipe.family == Family::Star {
            source.detector_radius =
                0.74 + 0.23 * fraction(recipe.seed ^ 0xb469_d40c_3865_d2be) as f32;
        }
        (source.weight > 0.0).then_some(source)
    }

    fn cached(&self, key: Key) -> bool {
        self.cache.iter().any(|entry| entry.key == key)
    }

    fn collect(&mut self, observer: Anchor) {
        let (key, volume) = match self.prepared.take() {
            Some(prepared) => prepared,
            None => {
                let Some(baker) = &mut self.baker else {
                    return;
                };
                let (key, result) = match baker.completed() {
                    Ok(Some(result)) => result,
                    Ok(None) => return,
                    Err(_) => {
                        self.pending = None;
                        self.baker = None;
                        self.error = Some("Formation preparation stopped.".into());
                        return;
                    }
                };
                self.pending = None;
                let volume = match result {
                    Ok(volume) => volume,
                    Err(error) => {
                        if self.source(key, observer).is_some() {
                            self.failed.insert(key);
                            self.error = Some(error);
                        }
                        return;
                    }
                };
                (key, volume)
            }
        };
        let Some(source) = self.source(key, observer) else {
            return;
        };
        let (recipe, body, anchor) = (source.recipe.clone(), *source.body, source.anchor);
        let revision = render_revision();
        let placement = Placement::from_offset(
            recipe,
            Arc::clone(&volume),
            revision,
            anchor,
            body.offset,
            body.axes,
        );
        if let Some(cached) = self.cache.iter_mut().find(|cached| cached.key == key) {
            let previous = std::mem::replace(&mut cached.placement, placement);
            cached.previous_grid = (cached.detail > 0.0).then_some((previous, 0.0));
            cached.volume = volume;
            cached.revision = revision;
            return;
        }
        if self.cache.len() == self.volume_cache_limit() {
            // Both the incoming compact body and the outgoing volume remain
            // drawable until the outgoing volume has finished its fade.
            let Some(remove) = self
                .cache
                .iter()
                .enumerate()
                .filter(|(_, cached)| cached.detail == 0.0 && !self.visible.contains(&cached.key))
                .min_by_key(|(_, cached)| cached.last_seen)
                .map(|(slot, _)| slot)
            else {
                self.prepared = Some((key, volume));
                return;
            };
            self.cache.swap_remove(remove);
        }
        self.cache.push(Cached {
            key,
            volume,
            placement,
            revision,
            last_seen: self.frame,
            detail: 0.0,
            previous_grid: None,
        });
    }
}

fn authored_source<'a>(
    index: usize,
    body: &'a Body,
    recipe: &'a Recipe,
    anchor: Anchor,
    origin: [f64; 3],
    seconds: f64,
) -> Source<'a> {
    Source {
        key: Key::Authored(index),
        body,
        recipe,
        anchor,
        relative: body_relative(*body, recipe, origin, seconds),
        seconds,
        weight: 1.0,
        detector_radius: 0.0,
        volume_grid: if body.prominent_disk {
            PROMINENT_DISK_GRID
        } else {
            GRID
        },
    }
}

/// Keep large sector differences separate from local coordinates. Stars a few
/// millionths of a light-year across retain their radius at large world origins.
fn relative_anchor(origin: Anchor, camera: Anchor) -> [f64; 3] {
    std::array::from_fn(|axis| {
        let sectors = i128::from(origin.0[axis]) - i128::from(camera.0[axis]);
        (sectors as f64 * SECTOR_SIZE + origin.1[axis]) - camera.1[axis]
    })
}

/// At high translation rates, a nearby source would move through the optical
/// field before it could be observed. Fade it continuously on the way in.
fn flight_visibility(distance_squared: f64, travel_speed: f64) -> f32 {
    let outer = FULL_OBSERVATION_SECONDS * travel_speed;
    if distance_squared >= outer * outer {
        return 1.0;
    }
    let inner = MIN_OBSERVATION_SECONDS * travel_speed;
    if distance_squared <= inner * inner {
        return 0.0;
    }
    smooth(((distance_squared.sqrt() - inner) / (outer - inner)) as f32)
}

fn galactic_radius(recipes: &[Recipe]) -> Option<f64> {
    median_radius(recipes.iter().filter(|recipe| {
        matches!(
            recipe.family,
            Family::Spiral | Family::BarredSpiral | Family::Elliptical
        )
    }))
}

fn median_radius<'a>(recipes: impl Iterator<Item = &'a Recipe>) -> Option<f64> {
    let mut radii: Vec<f32> = recipes.map(|recipe| recipe.scale_light_years).collect();
    if radii.is_empty() {
        return None;
    }
    let middle = radii.len() / 2;
    Some(f64::from(
        *radii.select_nth_unstable_by(middle, f32::total_cmp).1,
    ))
}

fn body_relative(body: Body, recipe: &Recipe, origin: [f64; 3], seconds: f64) -> [f64; 3] {
    if recipe.motion.orbit_radius_light_years == 0.0 {
        return std::array::from_fn(|axis| origin[axis] + body.offset[axis]);
    }
    let pose = recipe.motion.pose_at(seconds);
    std::array::from_fn(|axis| {
        origin[axis]
            + body.offset[axis]
            + f64::from(pose.orbit_offset_light_years[0]) * body.axes[0][axis]
            + f64::from(pose.orbit_offset_light_years[1]) * body.axes[1][axis]
            + f64::from(pose.orbit_offset_light_years[2]) * body.axes[2][axis]
    })
}

#[derive(Clone, Copy)]
struct Rank {
    key: Key,
    score: f64,
    pixel_radius: f64,
    resident: bool,
}

#[derive(Default)]
struct ViewPlan {
    visible: Vec<Rank>,
    preload: Vec<Rank>,
}

fn visible_volume_limit(recipe_count: usize) -> usize {
    if recipe_count < LARGE_NATIVE_LIBRARY_SIZE {
        STANDARD_VISIBLE_LIMIT
    } else if cfg!(target_arch = "wasm32") {
        WEB_SURVEY_VISIBLE_LIMIT
    } else {
        SURVEY_VISIBLE_LIMIT
    }
}

// Choose a grid by the physical pixel size of the emitting part of the model.
// The distance tiers all sample the same 3D emission and extinction model.
fn sampling_grid(
    family: Family,
    full_grid: usize,
    radius: f64,
    slot: usize,
    survey: bool,
) -> usize {
    if !survey || family == Family::Star {
        return full_grid;
    }
    let near_limit = if cfg!(target_arch = "wasm32") {
        4
    } else {
        LARGE_NATIVE_VISIBLE_LIMIT
    };
    if (radius >= 37.0 || full_grid > GRID) && slot < near_limit {
        return full_grid;
    }
    if radius >= 27.0 && (!cfg!(target_arch = "wasm32") || slot < 10) {
        return 64;
    }
    if radius >= 14.0 {
        return 48;
    }
    32
}

fn rank_candidate(ranked: &mut Vec<Rank>, candidate: Rank, limit: usize) -> Option<Rank> {
    let slot = ranked.partition_point(|entry| {
        (entry.resident && !candidate.resident)
            || (entry.resident == candidate.resident && entry.score >= candidate.score)
    });
    if slot >= limit {
        return Some(candidate);
    }
    let displaced = if ranked.len() == limit {
        ranked.pop()
    } else {
        None
    };
    ranked.insert(slot, candidate);
    displaced
}

#[cfg(test)]
fn view_candidates(
    bodies: &[Body],
    recipes: &[Recipe],
    origin: [f64; 3],
    view: &View,
    size: [u32; 2],
    seconds: f64,
) -> ViewPlan {
    let sources = bodies
        .iter()
        .zip(recipes)
        .enumerate()
        .map(|(index, (body, recipe))| {
            authored_source(index, body, recipe, ([0; 3], [0.0; 3]), origin, seconds)
        });
    rank_sources(
        sources,
        view,
        size,
        &[],
        STANDARD_VISIBLE_LIMIT,
        recipes.len() >= DENSE_SURVEY_SIZE,
    )
}

fn rank_sources<'a>(
    sources: impl Iterator<Item = Source<'a>>,
    view: &View,
    size: [u32; 2],
    previous: &[Key],
    visible_limit: usize,
    diversify: bool,
) -> ViewPlan {
    let mut plan = ViewPlan {
        visible: Vec::with_capacity(visible_limit),
        preload: Vec::with_capacity(PRELOAD_LIMIT),
    };
    if size.contains(&0) {
        return plan;
    }
    let prior_keys = (previous.len() > LARGE_NATIVE_VISIBLE_LIMIT)
        .then(|| previous.iter().copied().collect::<HashSet<_>>());
    let large_survey = visible_limit > LARGE_NATIVE_VISIBLE_LIMIT;
    let was_visible = |key| match &prior_keys {
        Some(keys) => keys.contains(&key),
        None => previous.contains(&key),
    };
    let mut family_leaders: [Vec<Rank>; SUPPORTED_FAMILIES.len()] =
        std::array::from_fn(|_| Vec::new());
    let half = size.map(|edge| f64::from(edge) * 0.5);
    let focal = half[1] / HALF_VERTICAL_FOV.tan();
    let slopes = half.map(|edge| edge / focal);
    let frustum = FormationFrustum::new(slopes);
    let preload_frustum = FormationFrustum::new(slopes.map(|slope| 1.65 * slope));
    let relative_pixel = f64::from(size[1]) / 1080.0;
    let axes = [view.right, view.up, view.forward];
    for Source {
        key,
        recipe,
        relative,
        seconds,
        weight,
        ..
    } in sources
    {
        let motion = &recipe.motion;
        if motion.fade_out_seconds > 0.0 && seconds >= f64::from(motion.duration_seconds) {
            continue;
        }
        let radius = f64::from(recipe.scale_light_years);
        let depth = dot(relative, view.forward);
        if depth <= 0.0 || focal * radius / depth <= 0.6 {
            continue;
        }
        let encounter = Encounter::new(axes.map(|axis| dot(relative, axis)), radius);
        if encounter.transmission == 0.0 {
            continue;
        }
        let [x, y, depth] = encounter.center;
        let apparent_radius = radius * encounter.scale;
        let pixel_radius = focal * apparent_radius / depth;
        let surface_threshold = if recipe.family == Family::Star {
            STELLAR_SURFACE_RADIUS_1080 * relative_pixel
        } else {
            0.6
        };
        if pixel_radius <= surface_threshold
            || detail_visibility(recipe.family, pixel_radius, size[1]) == 0.0
        {
            continue;
        }
        let enclosing_radius = apparent_radius * 3.0_f64.sqrt();
        if !preload_frustum.intersects(encounter.center, enclosing_radius) {
            continue;
        }
        let screen = [focal * x / depth, focal * y / depth];
        let material_priority = if recipe.family == Family::Cloud {
            let logical_radius = pixel_radius / relative_pixel;
            1.0 + 0.72 * f64::from(smooth(((logical_radius - 9.0) / 20.0) as f32))
        } else {
            1.0
        };
        let score = pixel_radius
            * material_priority
            * encounter.transmission
            * f64::from(weight)
            * (1.0 - 0.24 * (screen[0].abs() / half[0]).min(1.0))
            * (1.0 - 0.24 * (screen[1].abs() / half[1]).min(1.0));
        if frustum.intersects(encounter.center, enclosing_radius) {
            let previous = was_visible(key);
            let score = if previous && !large_survey {
                score * DETAIL_RANK_HYSTERESIS
            } else {
                score
            };
            let candidate = Rank {
                key,
                score,
                pixel_radius,
                resident: large_survey && previous,
            };
            if diversify
                && let Some(index) = SUPPORTED_FAMILIES
                    .iter()
                    .position(|&family| family == recipe.family)
            {
                let companions = large_survey
                    && matches!(recipe.family, Family::Cloud | Family::GlobularCluster);
                let limit = if companions { 4 } else { 1 };
                let _ = rank_candidate(&mut family_leaders[index], candidate, limit);
            }
            if let Some(mut waiting) = rank_candidate(&mut plan.visible, candidate, visible_limit) {
                // Bake ready-to-enter bodies in the spare slots so their
                // authored volumes can join the view as rankings change.
                waiting.resident = false;
                let _ = rank_candidate(&mut plan.preload, waiting, PRELOAD_LIMIT);
            }
        } else {
            let _ = rank_candidate(
                &mut plan.preload,
                Rank {
                    key,
                    score,
                    pixel_radius,
                    resident: false,
                },
                PRELOAD_LIMIT,
            );
        }
    }
    // Reserve the highest ranked members of the visible families. Larger
    // surveys retain several small companions where the local field has them.
    let leaders = family_leaders.iter().flatten();
    let reserved = |key| leaders.clone().any(|entry| entry.key == key);
    plan.preload.retain(|entry| !reserved(entry.key));
    for &leader in leaders.clone() {
        if plan.visible.iter().any(|entry| entry.key == leader.key) {
            continue;
        }
        if plan.visible.len() == visible_limit {
            let Some(slot) = plan
                .visible
                .iter()
                .rposition(|entry| !reserved(entry.key) && !entry.resident)
            else {
                break;
            };
            let displaced = plan.visible.remove(slot);
            let _ = rank_candidate(&mut plan.preload, displaced, PRELOAD_LIMIT);
        }
        let _ = rank_candidate(&mut plan.visible, leader, visible_limit);
    }
    plan
}

#[cfg(test)]
fn layout(recipes: &[Recipe], view: &View) -> Vec<Body> {
    layout_with_seed(recipes, view, 0)
}

fn cinematic_opening(
    recipes: &[Recipe],
    galaxy_scale: f64,
    session_seed: u64,
) -> [Option<usize>; 2] {
    CINEMATIC_OPENING.each_ref().map(|opening| {
        recipes
            .iter()
            .enumerate()
            .filter(|(_, recipe)| {
                recipe.family == opening.family
                    && f64::from(recipe.scale_light_years) >= 1.35 * galaxy_scale
                    && recipe.shape.disk_height >= 0.026
                    && recipe.shape.bulge_radius >= 0.12
                    && recipe.appearance.dust_density >= 26.0
                    && recipe.appearance.stellar_light >= 0.5
                    && recipe.appearance.arm_light >= 0.4
                    && recipe.motion.orbit_radius_light_years == 0.0
                    && recipe.motion.fade_out_seconds == 0.0
            })
            .map(|(index, recipe)| {
                (
                    index,
                    fraction(placement_seed(recipe, index) ^ session_seed),
                )
            })
            .max_by(|first, second| first.1.total_cmp(&second.1))
            .map(|(index, _)| index)
    })
}

fn survey_separation(family: Family, sample: f64) -> f64 {
    match family {
        Family::Star => 24.0 + 151.0 * sample.powi(2),
        Family::GlobularCluster => 8.0 + 15.0 * sample,
        Family::Cloud => 10.0 + 17.0 * sample,
        _ => 0.0,
    }
}

fn opening_companion(recipes: &[Recipe], family: Family, session_seed: u64) -> Option<usize> {
    if !matches!(family, Family::GlobularCluster | Family::Cloud) {
        return None;
    }
    recipes
        .iter()
        .enumerate()
        .filter(|(_, recipe)| {
            recipe.family == family
                && recipe.motion.orbit_radius_light_years == 0.0
                && recipe.motion.fade_in_seconds == 0.0
                && recipe.motion.fade_out_seconds == 0.0
                && match family {
                    Family::GlobularCluster => recipe.appearance.stellar_light > 0.0,
                    Family::Cloud => {
                        recipe.appearance.gas_light > 0.0 || recipe.appearance.arm_light > 0.0
                    }
                    _ => false,
                }
        })
        .map(|(index, recipe)| {
            let seed = placement_seed(recipe, index) ^ session_seed;
            let separation = survey_separation(family, fraction(seed ^ 10));
            (index, f64::from(recipe.scale_light_years) / separation)
        })
        .max_by(|first, second| first.1.total_cmp(&second.1))
        .map(|(index, _)| index)
}

fn layout_with_seed(recipes: &[Recipe], view: &View, session_seed: u64) -> Vec<Body> {
    let dense = recipes.len() >= DENSE_SURVEY_SIZE;
    let galaxy_scale = if dense {
        galactic_radius(recipes)
    } else {
        None
    };
    let extended_galaxy_survey = galaxy_scale.filter(|_| recipes.len() >= EXTENDED_FIELD_SIZE);
    let opening_galaxies = extended_galaxy_survey.map_or([None; 2], |scale| {
        cinematic_opening(recipes, scale, session_seed)
    });
    // Keep foreground coverage comparable as the number of authored bodies
    // grows. Distance squared controls how much of the frame a body covers.
    // Faint background sources keep their original depth distribution.
    let foreground_spacing = (recipes.len() as f64 / SURVEY_SPACING_REFERENCE)
        .sqrt()
        .clamp(1.0, 2.0);
    let middle_spacing = 1.0 + 0.38 * (foreground_spacing - 1.0);
    let mut opening = Vec::with_capacity(OPENING.len());
    for &family in SUPPORTED_FAMILIES {
        if opening.len() >= OPENING.len() {
            break;
        }
        let cinematic_index = CINEMATIC_OPENING
            .iter()
            .position(|slot| slot.family == family)
            .and_then(|slot| opening_galaxies[slot]);
        let companion =
            extended_galaxy_survey.and_then(|_| opening_companion(recipes, family, session_seed));
        if let Some(index) = cinematic_index
            .or(companion)
            .or_else(|| recipes.iter().position(|recipe| recipe.family == family))
        {
            opening.push(index);
        }
    }
    for index in 0..recipes.len() {
        if opening.len() >= OPENING.len() {
            break;
        }
        if !opening.contains(&index) {
            opening.push(index);
        }
    }
    let rest = (recipes.len() - opening.len()).max(1) as f64;
    let mut ordinal = 0;
    let map = |local: [f64; 3]| {
        std::array::from_fn(|axis| {
            local[0] * view.right[axis] + local[1] * view.up[axis] + local[2] * view.forward[axis]
        })
    };
    recipes
        .iter()
        .enumerate()
        .map(|(index, recipe)| {
            let seed = placement_seed(recipe, index) ^ session_seed;
            let number = |salt| fraction(seed ^ salt);
            let cinematic = opening_galaxies
                .iter()
                .position(|&selected| selected == Some(index))
                .map(|slot| &CINEMATIC_OPENING[slot]);
            let (direction, distance) = if let Some(galaxy) = cinematic {
                let [x, y, z] = galaxy.direction;
                let ray = [
                    x + 0.03 * (number(1) - 0.5),
                    y + 0.03 * (number(3) - 0.5),
                    z,
                ];
                (
                    unit(ray),
                    galaxy.depth_in_radii * dot(ray, ray).sqrt() * (0.97 + 0.06 * number(2)),
                )
            } else if let Some(slot) = opening.iter().position(|&i| i == index) {
                let [x, y, ratio] = OPENING[slot];
                let angle_scale = if !dense {
                    1.0
                } else if recipe.family == Family::Star {
                    5.2 + 0.8 * number(8)
                } else {
                    1.60 + 0.62 * number(8)
                };
                (
                    unit([x + 0.04 * (number(1) - 0.5), y, 1.0]),
                    ratio * angle_scale * (0.95 + 0.10 * number(2)),
                )
            } else {
                let item = f64::from(ordinal);
                ordinal += 1;
                let y = 1.0 - 2.0 * (item + 0.25 + 0.50 * number(3)) / rest;
                let radial = (1.0 - y * y).sqrt();
                let (sine, cosine) = (item * GOLDEN_ANGLE + 0.32 * number(4)).sin_cos();
                let [x, y, z] = [radial * cosine, y, radial * sine];
                if dense {
                    // This low-order directional map gives the all-sky recipe
                    // catalog broad overdensities and sparse gaps at the
                    // opening heading without tiling or cloning its entries.
                    let direction = unit([
                        x + 0.17 * y + 0.19 * (4.8 * z + 1.2 * y).sin(),
                        y + 0.15 * (4.5 * x - 1.7 * z).sin(),
                        z + 0.30 + 0.12 * (4.2 * x + 2.6 * y).cos(),
                    ]);
                    let tier = number(5);
                    let distance = if tier < 0.12 {
                        (39.0 + 48.0 * number(9)) * foreground_spacing
                    } else if tier < 0.71 {
                        (76.0 + 156.0 * number(9).powf(1.3)) * middle_spacing
                    } else {
                        225.0 + 800.0 * number(9).powf(1.6)
                    };
                    let scale = match recipe.family {
                        Family::Star => 1.8,
                        Family::Cloud => 2.45,
                        _ => 1.0,
                    };
                    (direction, scale * distance)
                } else {
                    ([x, y, z], 68.0 + 225.0 * number(5).powi(2))
                }
            };
            let transverse = direction[0].hypot(direction[1]);
            let direction = map(direction);
            let sight = direction.map(|axis| -axis);
            let side = unit(cross(view.up, sight));
            let up = cross(sight, side);
            let turn_span = if dense { std::f64::consts::TAU } else { 0.42 };
            let turn = turn_span * (number(6) - 0.5);
            let (sin, cos) = turn.sin_cos();
            let major = std::array::from_fn(|axis| cos * side[axis] + sin * up[axis]);
            let minor = cross(sight, major);
            let inclination = if let Some(galaxy) = cinematic {
                let [low, high] = galaxy.inclination_degrees;
                (low + (high - low) * number(7)).to_radians()
            } else if dense {
                (0.04 + 0.95 * number(7)).acos()
            } else {
                0.28 + 0.69 * number(7)
            };
            let (sin, cos) = inclination.sin_cos();
            let normal = std::array::from_fn(|axis| cos * sight[axis] + sin * minor[axis]);
            let radius = f64::from(recipe.scale_light_years);
            let range = distance * radius;
            let range = galaxy_scale.map_or(range, |size| {
                // Fix the passes in world space with physical clearance off the
                // initial heading, including when a galaxy has a smaller radius.
                if cinematic.is_some() {
                    return range.max(OPENING_PASS_CLEARANCE * size / transverse);
                }
                let separation = survey_separation(recipe.family, number(10));
                range.max(size * separation)
            });
            Body {
                offset: direction.map(|axis| axis * range),
                axes: [major, cross(normal, major), normal],
                optics: CompactOptics::new(recipe, seed),
                prominent_disk: cinematic.is_some(),
            }
        })
        .collect()
}

fn placement_seed(recipe: &Recipe, index: usize) -> u64 {
    recipe.id.bytes().fold(
        recipe.seed ^ (index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15),
        |value, byte| (value ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3),
    )
}

fn fraction(seed: u64) -> f64 {
    let first = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let second = (first ^ (first >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((second ^ (second >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
}

fn unit(vector: [f64; 3]) -> [f64; 3] {
    let inverse = dot(vector, vector).sqrt().recip();
    vector.map(|component| component * inverse)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pixshell_formation::Family;

    fn prepare_opening_volumes(field: &mut FormationField, camera: &Camera, size: [u32; 2]) {
        let view = camera.view();
        let plan = rank_sources(
            field.sources(camera.sector_position()),
            &view,
            size,
            &[],
            field.visible_limit,
            field.library.formations.len() >= DENSE_SURVEY_SIZE,
        );
        field.visible = plan.visible.into_iter().map(|rank| rank.key).collect();
        for key in field.visible.clone() {
            let source = field.source(key, camera.sector_position()).unwrap();
            let volume = Volume::build(&compile(source.recipe).unwrap(), 24).unwrap();
            field.prepared = Some((key, Arc::new(volume)));
            field.collect(camera.sector_position());
        }
        field.update_visible_detail(f64::from(DETAIL_TRANSITION_SECONDS));
        assert!(field.ready());
    }

    #[test]
    fn a_fast_pass_fades_the_foreground_and_keeps_distant_formations() {
        let camera_rate = 48_000.0_f64;
        let near = (0.25 * camera_rate).powi(2);
        assert_eq!(flight_visibility(near, camera_rate), 0.0);
        assert_eq!(flight_visibility(near, 0.0), 1.0);
        let coverage = [7.0_f64, 8.0, 10.0, 12.0, 13.0]
            .map(|seconds| flight_visibility((seconds * camera_rate).powi(2), camera_rate));
        assert_eq!(coverage[0], 0.0);
        assert_eq!(coverage[4], 1.0);
        assert!(coverage.windows(2).all(|pair| pair[0] < pair[1]));
        assert!((coverage[2] - 0.5).abs() < 1e-6);
        for boundary in [7.0_f64, 13.0] {
            let before = flight_visibility(((boundary - 0.001) * camera_rate).powi(2), camera_rate);
            let after = flight_visibility(((boundary + 0.001) * camera_rate).powi(2), camera_rate);
            assert!((after - before).abs() < 1e-6);
        }
    }

    #[test]
    fn full_detail_preserves_visible_expansion_at_extreme_speed() {
        let library = Arc::new(pixshell_formation::curated::library().unwrap());
        let home = Camera::default();
        let mut field = FormationField::seeded(library, &home, 71);
        let mut camera = home.clone();
        camera.step([0.0, 0.0, 1.0], [0.0; 3], 12_000_000.0, 7.0);
        let size = [1920, 1080];
        field.update(&camera, size, 1.0 / 60.0);

        assert!(field.observation_speed > 100.0 * field.passage_speed());
        assert!(!field.visible.is_empty());
        assert!(field.visible.len() <= STANDARD_VISIBLE_LIMIT);
        assert!(field.pending.is_some());
        assert!(
            field
                .sources(camera.sector_position())
                .any(|source| matches!(source.key, Key::Generated(_)) && source.volume_grid == GRID)
        );
        let mut particles = Vec::new();
        field.append_distant(&camera, size, &mut particles);
        assert!(!particles.is_empty());
    }

    #[test]
    fn maximum_optimization_reuses_selection_without_hiding_resolved_light() {
        let recipe = Recipe::spiral("travel-disk", 73);
        let volume = Arc::new(Volume::build(&compile(&recipe).unwrap(), 24).unwrap());
        let library = Arc::new(DeepField::new("Travel detail", vec![recipe.clone()]).unwrap());
        let home = Camera::default();
        let mut field = FormationField::seeded(library, &home, 73);
        let body = field.bodies[0];
        field.cache.push(Cached {
            key: Key::Authored(0),
            placement: Placement::from_offset(
                recipe,
                Arc::clone(&volume),
                1,
                field.anchor,
                body.offset,
                body.axes,
            ),
            volume,
            revision: 1,
            last_seen: 0,
            detail: 1.0,
            previous_grid: None,
        });
        field.ready = true;
        field.set_travel_optimization(100);
        let size = [1920, 1080];
        field.update(&home, size, 1.0 / 60.0);
        let initial_selection = field.last_selection.unwrap().elapsed;
        field.update(&home, size, 1.0 / 60.0);
        assert_eq!(field.last_selection.unwrap().elapsed, initial_selection);
        assert_eq!(field.cache.len(), 1);
        assert_eq!(field.cache[0].detail, 1.0);
        assert_eq!(field.previews(&home, size).len(), 1);
        field.update(&home, [1280, 720], 1.0 / 60.0);
        assert_eq!(field.last_selection.unwrap().size, [1280, 720]);
        let mut copy = field.capture_copy();
        assert_eq!(copy.travel_optimization, 100);
        copy.reset(&home);
        assert_eq!(copy.travel_optimization, 100);
        assert!(copy.last_selection.is_none());
    }

    #[test]
    fn dense_mixed_field_keeps_small_assets_away_from_the_launch_path() {
        let mut recipes = vec![Recipe::spiral("galactic-anchor", 2)];
        recipes.extend((0..DENSE_SURVEY_SIZE).map(|i| Recipe::star(format!("star-{i}"), i as u64)));
        recipes.push(Recipe::cloud("local-cloud", 7));
        let scale = galactic_radius(&recipes).unwrap();
        let library = DeepField::new("Mixed travel", recipes).unwrap();
        let camera = Camera::default();
        let field = FormationField::seeded(Arc::new(library), &camera, 95);
        assert!(field.stellar_detector);
        assert_eq!(field.speed_scale(), FIELD_TRAVEL_RATE * scale / 36.0);
        for source in field.sources(camera.sector_position()) {
            let range = dot(source.relative, source.relative).sqrt();
            match source.recipe.family {
                Family::Star => assert!(range >= 24.0 * scale && source.detector_radius > 0.7),
                Family::Cloud => assert!(range >= 10.0 * scale),
                _ => {}
            }
        }
    }

    #[test]
    fn ready_volume_waits_for_an_outgoing_volume_to_finish_fading() {
        let recipes = (0..=STANDARD_CACHE_LIMIT)
            .map(|index| Recipe::spiral(format!("fade-{index}"), index as u64))
            .collect();
        let library = Arc::new(DeepField::new("Cache fade", recipes).unwrap());
        let camera = Camera::default();
        let mut field = FormationField::seeded(Arc::clone(&library), &camera, 12);
        let observer = camera.sector_position();
        let volume =
            Arc::new(Volume::build(&compile(&library.formations[0]).unwrap(), 24).unwrap());
        field.visible = (0..STANDARD_VISIBLE_LIMIT).map(Key::Authored).collect();
        field.ready = true;
        for index in 0..STANDARD_CACHE_LIMIT {
            let body = field.bodies[index];
            let key = Key::Authored(index);
            field.cache.push(Cached {
                key,
                volume: Arc::clone(&volume),
                placement: Placement::from_offset(
                    library.formations[index].clone(),
                    Arc::clone(&volume),
                    index as u64,
                    observer,
                    body.offset,
                    body.axes,
                ),
                revision: index as u64,
                last_seen: index as u64,
                detail: 0.6,
                previous_grid: None,
            });
        }
        let incoming = Key::Authored(STANDARD_CACHE_LIMIT);
        let outgoing = Key::Authored(STANDARD_VISIBLE_LIMIT);
        field.prepared = Some((incoming, volume));
        field.collect(observer);
        assert!(field.cached(outgoing));
        assert!(!field.cached(incoming));
        field.update_visible_detail(f64::from(DETAIL_TRANSITION_SECONDS));
        field.collect(observer);
        assert!(!field.cached(outgoing));
        assert!(field.cached(incoming));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn large_native_library_admits_survey_volumes_with_two_spare_slots() {
        assert_eq!(
            visible_volume_limit(LARGE_NATIVE_LIBRARY_SIZE - 1),
            STANDARD_VISIBLE_LIMIT
        );
        let recipes = (0..LARGE_NATIVE_LIBRARY_SIZE)
            .map(|index| Recipe::spiral(format!("large-{index}"), index as u64))
            .collect();
        let library = Arc::new(DeepField::new("Large native view", recipes).unwrap());
        let camera = Camera::default();
        let mut field = FormationField::seeded(Arc::clone(&library), &camera, 71);
        let observer = camera.sector_position();
        assert_eq!(
            field.volume_cache_limit(),
            SURVEY_VISIBLE_LIMIT + PRELOAD_LIMIT
        );
        let candidates = rank_sources(
            field.sources(observer),
            &camera.view(),
            [7680, 4320],
            &[],
            field.visible_limit,
            true,
        );
        assert_eq!(candidates.visible.len(), SURVEY_VISIBLE_LIMIT);
        assert_eq!(candidates.preload.len(), 2);
        field.visible = candidates
            .visible
            .into_iter()
            .map(|rank| rank.key)
            .collect();
        let volume =
            Arc::new(Volume::build(&compile(&library.formations[0]).unwrap(), 24).unwrap());
        for key in field
            .visible
            .clone()
            .into_iter()
            .chain(candidates.preload.into_iter().map(|rank| rank.key))
        {
            field.prepared = Some((key, Arc::clone(&volume)));
            field.collect(observer);
        }
        assert_eq!(field.cache.len(), SURVEY_VISIBLE_LIMIT + PRELOAD_LIMIT);
        let replacement = (0..LARGE_NATIVE_LIBRARY_SIZE)
            .map(Key::Authored)
            .find(|&key| !field.cached(key))
            .unwrap();
        field.prepared = Some((replacement, volume));
        field.collect(observer);
        assert_eq!(field.cache.len(), SURVEY_VISIBLE_LIMIT + PRELOAD_LIMIT);
        assert!(field.cached(replacement));
        assert!(field.visible.iter().all(|&key| field.cached(key)));
    }

    #[test]
    fn a_new_spiral_adds_only_authored_shape_without_a_readiness_snap() {
        let recipe = Recipe::barred_spiral("continuous-disk", 71);
        let volume = Arc::new(Volume::build(&compile(&recipe).unwrap(), 24).unwrap());
        let library = Arc::new(DeepField::new("Continuous disk", vec![recipe]).unwrap());
        let camera = Camera::default();
        let size = [1920, 1080];
        let mut field = FormationField::seeded(library, &camera, 71);
        let key = Key::Authored(0);
        field.visible.push(key);
        let mut compact = Vec::new();
        field.append_distant(&camera, size, &mut compact);
        assert_eq!(compact.len(), 1);
        let initial = compact[0];
        assert_eq!(initial.surface, 0);
        assert_eq!(initial.radii, [DETECTOR_SIGMA; 2]);

        field.prepared = Some((key, volume));
        field.collect(camera.sector_position());
        field.update_visible_detail(0.0);
        assert!(field.ready());
        assert!(field.previews(&camera, size).is_empty());
        assert_eq!(field.capture_copy().visible, [key]);

        let mut previous = 0.0;
        for _ in 0..50 {
            field.update_visible_detail(1.0 / 60.0);
            let previews = field.previews(&camera, size);
            assert_eq!(previews.len(), 1);
            let resolved = previews[0].0.intensity;
            assert!(resolved >= previous && resolved - previous < 0.034);
            compact.clear();
            field.append_distant(&camera, size, &mut compact);
            if resolved < 1.0 {
                assert_eq!(compact.len(), 1);
                assert_eq!(compact[0].center, initial.center);
                assert_eq!(compact[0].surface, initial.surface);
                assert_eq!(compact[0].radii, initial.radii);
                let unresolved = compact[0].color[0] / initial.color[0];
                assert!((resolved + unresolved - 1.0).abs() < 1e-6);
            } else {
                assert!(compact.is_empty());
            }
            field.update_visible_detail(0.0);
            assert_eq!(field.previews(&camera, size)[0].0.intensity, resolved);
            previous = resolved;
        }
        assert_eq!(previous, 1.0);
    }

    #[test]
    fn a_spiral_resolves_at_the_same_physical_pixel_threshold_on_scaled_displays() {
        for family in [Family::Spiral, Family::BarredSpiral] {
            let values = [1.5, 2.5, 3.5, 4.5, 5.5];
            let detail = values.map(|radius| detail_visibility(family, radius, 1080));
            assert_eq!(detail[0], 0.0);
            assert_eq!(detail[4], 1.0);
            assert!(detail.windows(2).all(|pair| pair[0] < pair[1]));
            assert_eq!(
                detail,
                values.map(|radius| detail_visibility(family, radius, 2160))
            );
        }
    }

    #[test]
    fn a_survey_resamples_the_same_animated_volume_without_a_detector_interruption() {
        let mut recipe = Recipe::barred_spiral("resampling-disk", 165);
        recipe.motion.rotation_radians_per_second = 0.024;
        recipe.motion.orbit_radius_light_years = recipe.scale_light_years * 0.05;
        let model = compile(&recipe).unwrap();
        let low = Arc::new(Volume::build(&model, 32).unwrap());
        let high = Arc::new(Volume::build(&model, 48).unwrap());
        let library = Arc::new(DeepField::new("Resampling", vec![recipe]).unwrap());
        let camera = Camera::default();
        let size = [1920, 1080];
        let observer = camera.sector_position();
        let mut field = FormationField::seeded(library, &camera, 71);
        let key = Key::Authored(0);
        field.visible.push(key);
        field.prepared = Some((key, low));
        field.collect(observer);
        field.update_visible_detail(1.0);
        let before = field.previews(&camera, size);
        assert_eq!(before[0].0.volume.resolution(), 32);
        let original_intensity = before[0].0.intensity;
        field.prepared = Some((key, high));
        field.collect(observer);
        assert_eq!(field.previews(&camera, size)[0].0.volume.resolution(), 32);
        field.elapsed = 3.0;
        field.update_visible_detail(f64::from(RESAMPLING_SECONDS) * 0.5);
        let middle = field.previews(&camera, size);
        assert_eq!(middle.len(), 2);
        assert_eq!(middle[0].0.projection.eye, middle[1].0.projection.eye);
        assert_eq!(
            middle[0].0.projection.forward,
            middle[1].0.projection.forward
        );
        assert!(
            (middle
                .iter()
                .map(|(preview, _)| preview.intensity)
                .sum::<f32>()
                - original_intensity)
                .abs()
                < 1e-6
        );
        let mut detectors = Vec::new();
        field.append_distant(&camera, size, &mut detectors);
        assert!(detectors.is_empty());
        field.update_visible_detail(f64::from(RESAMPLING_SECONDS));
        let end = field.previews(&camera, size);
        assert_eq!(end.len(), 1);
        assert_eq!(end[0].0.volume.resolution(), 48);
    }

    #[test]
    fn near_equal_candidates_keep_the_visible_detail_slots_until_a_clearer_view_arrives() {
        let camera = Camera::default();
        let view = camera.view();
        let size = [1920, 1080];
        let recipes: Vec<_> = (0..=STANDARD_VISIBLE_LIMIT)
            .map(|index| Recipe::spiral(format!("detail-slot-{index}"), index as u64))
            .collect();
        let mut bodies = layout(&recipes, &view);
        for (body, recipe) in bodies.iter_mut().zip(&recipes) {
            body.offset = view
                .forward
                .map(|axis| axis * f64::from(recipe.scale_light_years) * 40.0);
        }
        let previous: Vec<_> = (0..STANDARD_VISIBLE_LIMIT).map(Key::Authored).collect();
        let challenger = Key::Authored(STANDARD_VISIBLE_LIMIT);
        for (distance_in_radii, promoted) in [(39.0, false), (30.0, true)] {
            bodies[STANDARD_VISIBLE_LIMIT].offset = view.forward.map(|axis| {
                axis * f64::from(recipes[STANDARD_VISIBLE_LIMIT].scale_light_years)
                    * distance_in_radii
            });
            let sources = bodies
                .iter()
                .zip(&recipes)
                .enumerate()
                .map(|(index, (body, recipe))| {
                    authored_source(index, body, recipe, camera.sector_position(), [0.0; 3], 0.0)
                });
            let ranked = rank_sources(
                sources,
                &view,
                size,
                &previous,
                STANDARD_VISIBLE_LIMIT,
                false,
            );
            assert_eq!(
                ranked.visible.iter().any(|entry| entry.key == challenger),
                promoted
            );
        }
    }

    #[test]
    fn a_survey_resident_does_not_turn_into_a_detector_when_another_formation_ranks_higher() {
        let camera = Camera::default();
        let view = camera.view();
        let budget = LARGE_NATIVE_VISIBLE_LIMIT + 1;
        let recipes: Vec<_> = (0..=budget)
            .map(|index| Recipe::elliptical(format!("survey-spheroid-{index}"), index as u64))
            .collect();
        let mut bodies = layout(&recipes, &view);
        for (index, (body, recipe)) in bodies.iter_mut().zip(&recipes).enumerate() {
            let (horizontal, distance) = match index {
                0 => (-0.55, 85.0),
                index if index == budget => (0.25, 30.0),
                _ => (0.39, 72.0),
            };
            body.offset = std::array::from_fn(|axis| {
                f64::from(recipe.scale_light_years)
                    * distance
                    * (view.forward[axis] + horizontal * view.right[axis])
            });
        }
        let previous: Vec<_> = (0..budget).map(Key::Authored).collect();
        let plan = |camera: &Camera| {
            let observer = camera.sector_position();
            let sources = bodies
                .iter()
                .zip(&recipes)
                .enumerate()
                .map(|(index, (body, recipe))| {
                    authored_source(index, body, recipe, observer, [0.0; 3], 0.0)
                });
            rank_sources(
                sources,
                &camera.view(),
                [1920, 1080],
                &previous,
                budget,
                true,
            )
        };
        let has = |plan: &ViewPlan, index| {
            plan.visible
                .iter()
                .any(|entry| entry.key == Key::Authored(index))
        };
        let mut turned = camera.clone();
        turned.look(0.10, 0.0);
        assert!(has(&plan(&turned), 0));
        assert!(!has(&plan(&turned), budget));
        turned.look(0.72, 0.0);
        assert!(!has(&plan(&turned), 0));
        assert!(has(&plan(&turned), budget));
    }

    #[test]
    fn dense_views_reserve_the_best_visible_formation_in_each_family() {
        let camera = Camera::default();
        let view = camera.view();
        let representative = LARGE_NATIVE_VISIBLE_LIMIT;
        let mut recipes: Vec<_> = (0..representative)
            .map(|index| Recipe::spiral(format!("prominent-spiral-{index}"), index as u64))
            .collect();
        recipes.extend([
            Recipe::barred_spiral("inclined-disk", 71),
            Recipe::elliptical("spheroid", 72),
            Recipe::globular_cluster("cluster", 73),
            Recipe::star("photosphere", 74),
            Recipe::cloud("previous-nebula", 75),
            Recipe::cloud("competing-nebula", 76),
            Recipe::cloud("sideways-nebula", 77),
        ]);
        let previous_cloud = representative + 4;
        let challenger_cloud = representative + 5;
        let sideways_cloud = representative + 6;
        let mut bodies = layout(&recipes, &view);
        for (index, (body, recipe)) in bodies.iter_mut().zip(&recipes).enumerate() {
            let radius = f64::from(recipe.scale_light_years);
            let distance = if index < representative {
                32.0 + index as f64 * 0.1
            } else {
                60.0
            };
            body.offset = view.forward.map(|axis| axis * distance * radius);
        }
        bodies[sideways_cloud].offset = view
            .right
            .map(|axis| axis * 8.0 * f64::from(recipes[sideways_cloud].scale_light_years));

        for budget in [STANDARD_VISIBLE_LIMIT, LARGE_NATIVE_VISIBLE_LIMIT] {
            let mut previously_visible = vec![Key::Authored(previous_cloud)];
            if budget == LARGE_NATIVE_VISIBLE_LIMIT {
                previously_visible.extend(
                    (recipes.len()..recipes.len() + LARGE_NATIVE_VISIBLE_LIMIT).map(Key::Authored),
                );
            }
            for (distance, expected_cloud) in [(56.0, previous_cloud), (40.0, challenger_cloud)] {
                bodies[challenger_cloud].offset = view.forward.map(|axis| {
                    axis * distance * f64::from(recipes[challenger_cloud].scale_light_years)
                });
                let sources =
                    bodies
                        .iter()
                        .zip(&recipes)
                        .enumerate()
                        .map(|(index, (body, recipe))| {
                            authored_source(
                                index,
                                body,
                                recipe,
                                camera.sector_position(),
                                [0.0; 3],
                                0.0,
                            )
                        });
                let plan = rank_sources(
                    sources,
                    &view,
                    [1920, 1080],
                    &previously_visible,
                    budget,
                    true,
                );
                let visible = |index| {
                    plan.visible
                        .iter()
                        .any(|entry| entry.key == Key::Authored(index))
                };
                assert_eq!(plan.visible.len(), budget);
                assert_eq!(plan.preload.len(), PRELOAD_LIMIT);
                assert!((representative..previous_cloud).all(visible));
                assert!((0..budget - 5).all(visible));
                assert!(visible(expected_cloud));
                assert!(!visible(sideways_cloud));
                assert!(
                    plan.preload.iter().all(|entry| {
                        !plan.visible.iter().any(|visible| visible.key == entry.key)
                    })
                );
                let cloud = plan
                    .visible
                    .iter()
                    .find(|entry| entry.key == Key::Authored(expected_cloud))
                    .unwrap();
                let cloud_radius = f64::from(recipes[expected_cloud].scale_light_years);
                let depth = dot(bodies[expected_cloud].offset, view.forward);
                let expected_radius = (540.0 / HALF_VERTICAL_FOV.tan()) * cloud_radius / depth;
                assert!((cloud.pixel_radius - expected_radius).abs() < 1e-10);
            }
        }
    }

    #[test]
    fn relative_offsets_hold_across_the_last_camera_sector() {
        let camera = ([i64::MAX - 1, i64::MIN + 1, 0], [1.0e-13, -1.0e-13, 0.0]);
        let origin = ([i64::MAX, i64::MIN, 0], [-SECTOR_SIZE, SECTOR_SIZE, 0.0]);
        assert_eq!(relative_anchor(origin, camera), [-1.0e-13, 1.0e-13, 0.0]);
    }

    #[test]
    fn unprepared_formations_keep_the_same_detector_size_on_approach() {
        let camera = Camera::default();
        let size = [1920, 1080];
        for recipe in [
            Recipe::spiral("disk", 71),
            Recipe::barred_spiral("bar", 71),
            Recipe::elliptical("elliptical", 71),
            Recipe::globular_cluster("cluster", 71),
            Recipe::cloud("cloud", 71),
            Recipe::star("star", 71),
        ] {
            let scale = f64::from(recipe.scale_light_years);
            let library = Arc::new(DeepField::new("Detector footprint", vec![recipe]).unwrap());
            let mut field = FormationField::seeded(library, &camera, 71);
            for range in [1600.0, 40.0, 12.0] {
                field.bodies[0].offset = camera.view().forward.map(|axis| axis * scale * range);
                let mut particles = Vec::new();
                field.append_distant(&camera, size, &mut particles);
                assert!(particles.iter().all(|body| body.surface == 0));
                assert!(
                    particles.iter().any(|body| {
                        body.radii == [DETECTOR_SIGMA; 2]
                            && body.color.iter().any(|&value| value > 0.0)
                    }),
                    "The detector lost an unprepared formation at range {range}"
                );
            }
        }
    }

    #[test]
    fn opening_includes_distinct_available_families_at_their_physical_sizes() {
        let recipes = vec![
            Recipe::spiral("spiral", 2),
            Recipe::star("star", 6),
            Recipe::globular_cluster("cluster", 3),
            Recipe::elliptical("elliptical", 4),
            Recipe::barred_spiral("barred", 5),
            Recipe::cloud("nebula", 7),
        ];
        let camera = Camera::default();
        let bodies = layout(&recipes, &camera.view());
        assert_eq!(bodies, layout(&recipes, &camera.view()));
        for (body, recipe) in bodies.iter().zip(&recipes) {
            let ratio = dot(body.offset, body.offset).sqrt() / f64::from(recipe.scale_light_years);
            assert!((11.0..22.0).contains(&ratio));
            assert!(body.offset[2] > 0.0);
            for axis in body.axes {
                assert!((dot(axis, axis) - 1.0).abs() < 1e-12);
            }
            assert!(dot(body.axes[0], body.axes[1]).abs() < 1e-12);
        }
        let ranks = view_candidates(
            &bodies,
            &recipes,
            [0.0; 3],
            &camera.view(),
            [1920, 1080],
            0.0,
        );
        assert_eq!(ranks.visible.len(), recipes.len());
        assert!(ranks.visible.iter().any(
            |rank| matches!(rank.key, Key::Authored(index) if recipes[index].family == Family::Star)
        ));
        assert!(ranks.visible.iter().any(
            |rank| matches!(rank.key, Key::Authored(index) if recipes[index].family == Family::Cloud)
        ));
    }

    #[test]
    fn sideways_formations_cannot_take_visible_volume_slots() {
        let camera = Camera::default();
        let view = camera.view();
        let recipes: Vec<_> = (0..=STANDARD_VISIBLE_LIMIT)
            .map(|index| Recipe::spiral(format!("frustum-{index}"), index as u64))
            .collect();
        let mut bodies = layout(&recipes, &view);
        for (index, (body, recipe)) in bodies.iter_mut().zip(&recipes).enumerate() {
            let radius = f64::from(recipe.scale_light_years);
            body.offset = if index == STANDARD_VISIBLE_LIMIT {
                view.forward.map(|axis| axis * 18.0 * radius)
            } else {
                std::array::from_fn(|axis| {
                    (60.0 * view.right[axis] + 0.1 * view.forward[axis]) * radius
                })
            };
        }
        let ranked = view_candidates(&bodies, &recipes, [0.0; 3], &view, [3840, 2160], 0.0);
        assert_eq!(ranked.visible.len(), 1);
        assert_eq!(ranked.visible[0].key, Key::Authored(STANDARD_VISIBLE_LIMIT));
        assert!(ranked.preload.is_empty());
    }

    #[test]
    fn cinematic_opening_shows_dusty_disks_on_wide_passes() {
        let camera = Camera::default();
        let view = camera.view();
        let mut recipes: Vec<_> = (0..EXTENDED_FIELD_SIZE - 3)
            .map(|index| Recipe::spiral(format!("distant-{index}"), index as u64))
            .collect();
        let mut faint = Recipe::spiral("unlit", 81);
        faint.scale_light_years = 75_000.0;
        faint.appearance.stellar_light = 0.0;
        let mut spiral = Recipe::spiral("opening-dusty", 82);
        spiral.scale_light_years = 72_000.0;
        let mut barred = Recipe::barred_spiral("opening-barred", 83);
        barred.scale_light_years = 77_000.0;
        recipes.extend([faint, spiral, barred]);
        let scale = galactic_radius(&recipes).unwrap();
        let [left, right] = [EXTENDED_FIELD_SIZE - 2, EXTENDED_FIELD_SIZE - 1];
        let seed = 0x47;
        assert_eq!(
            cinematic_opening(&recipes, scale, seed),
            [Some(left), Some(right)]
        );
        let bodies = layout_with_seed(&recipes, &view, seed);
        let ranked = view_candidates(&bodies, &recipes, [0.0; 3], &view, [3840, 2160], 0.0);
        for index in [left, right] {
            assert!(
                ranked
                    .visible
                    .iter()
                    .any(|rank| rank.key == Key::Authored(index))
            );
            assert_eq!(
                authored_source(
                    index,
                    &bodies[index],
                    &recipes[index],
                    ([0; 3], [0.0; 3]),
                    [0.0; 3],
                    0.0
                )
                .volume_grid,
                PROMINENT_DISK_GRID
            );
        }
        let cruise = 0.75 * scale;
        let horizontal_tangent = 1920.0 / 1080.0 * HALF_VERTICAL_FOV.tan();
        let vertical_tangent = HALF_VERTICAL_FOV.tan();
        for (index, opening) in [left, right].into_iter().zip(CINEMATIC_OPENING.iter()) {
            let body = bodies[index];
            let camera_relative =
                [view.right, view.up, view.forward].map(|axis| dot(body.offset, axis));
            let [x, y, z] = camera_relative;
            assert_eq!(x.signum(), opening.direction[0].signum());
            assert!(x.hypot(y) >= OPENING_PASS_CLEARANCE * scale * (1.0 - 1e-12));
            let sight = unit(body.offset);
            let degrees = dot(body.axes[2], sight).abs().acos().to_degrees();
            let [low, high] = opening.inclination_degrees;
            assert!((low..high).contains(&degrees), "{degrees}");

            let radius = f64::from(recipes[index].scale_light_years);
            for traveled in [0.0, 2.4 * scale] {
                let relative = [x, y, z - traveled];
                assert_eq!(flight_visibility(dot(relative, relative), cruise), 1.0);
                let encounter = Encounter::new(relative, radius);
                let [x, y, z] = encounter.center;
                let apparent_radius = radius * encounter.scale;
                let width_fraction = apparent_radius / (horizontal_tangent * z);
                assert!((0.07..0.12).contains(&width_fraction), "{width_fraction}");
                assert!((x.abs() + apparent_radius) / z < horizontal_tangent);
                assert!((y.abs() + apparent_radius) / z < vertical_tangent);
            }
        }
    }

    #[test]
    fn small_cloud_library_renders_its_authored_volumes_on_opening_flight() {
        use crate::render::SoftwareRaster;
        use pixshell_formation::CloudShape;
        let recipes = CloudShape::ALL
            .iter()
            .enumerate()
            .map(|(index, &mode)| {
                let mut recipe = Recipe::cloud(format!("cloud-{index}"), index as u64 + 500);
                if let Some(Profile::Cloud { shape, .. }) = &mut recipe.profile {
                    *shape = mode;
                }
                recipe
            })
            .collect();
        let camera = Camera::default();
        let mut field = FormationField::seeded(
            Arc::new(DeepField::new("Cloud opening", recipes).unwrap()),
            &camera,
            9872,
        );
        let size @ [width, height] = [640, 360];
        prepare_opening_volumes(&mut field, &camera, size);
        let mut particles = Vec::new();
        let layers = crate::formation_projection::field_layers(
            field.previews(&camera, size),
            &[],
            &mut particles,
        );
        assert!(!layers.is_empty());
        assert!(particles.is_empty());
        let mut pixels = vec![0; (width * height) as usize];
        SoftwareRaster::default()
            .draw_with_field(size, &particles, &layers, &mut pixels)
            .unwrap();
        assert!(
            pixels
                .iter()
                .filter(|&&pixel| pixel & 0x00ff_ffff != 0)
                .count()
                > 300
        );
        assert!(
            pixels
                .iter()
                .any(|pixel| ((pixel >> 16) & 255) > (pixel & 255) + 10)
        );
    }

    #[test]
    fn first_flight_catalog_renders_clouds_and_the_other_families() {
        use crate::render::SoftwareRaster;
        let contents = pixshell_formation::catalog::library(true).unwrap();
        let library = DeepField::from_bytes(&contents.to_bytes().unwrap()).unwrap();
        assert_eq!(library.formations.len(), 40);
        let camera = Camera::default();
        let mut field = FormationField::seeded(Arc::new(library), &camera, 0x6847_6150_ac02_3e23);
        let size @ [width, height] = [960, 540];
        prepare_opening_volumes(&mut field, &camera, size);
        assert!(
            field
                .visible
                .iter()
                .filter_map(|&key| field.source(key, camera.sector_position()))
                .any(|source| source.recipe.family == Family::Cloud)
        );
        assert!(
            field
                .visible
                .iter()
                .filter_map(|&key| field.source(key, camera.sector_position()))
                .any(|source| matches!(
                    source.recipe.family,
                    Family::Spiral | Family::BarredSpiral
                ))
        );
        let mut distant = Vec::new();
        let mut particles = Vec::new();
        field.append_distant(&camera, size, &mut distant);
        assert!(!distant.is_empty());
        assert!(distant.iter().all(|body| body.surface == 0));
        let layers = crate::formation_projection::field_layers(
            field.previews(&camera, size),
            &distant,
            &mut particles,
        );
        let mut pixels = vec![0; (width * height) as usize];
        SoftwareRaster::default()
            .draw_with_field(size, &particles, &layers, &mut pixels)
            .unwrap();
        assert!(
            pixels
                .iter()
                .filter(|&&pixel| pixel & 0x00ff_ffff != 0)
                .count()
                > 1500
        );
    }

    #[test]
    fn extended_opening_picks_emitting_companions_without_changing_clearance() {
        let camera = Camera::default();
        let view = camera.view();
        let seed = 0xa284_4d77;
        let mut recipes: Vec<_> = (0..EXTENDED_FIELD_SIZE)
            .map(|index| Recipe::spiral(format!("survey-spiral-{index}"), index as u64))
            .collect();
        let mut cluster = Recipe::globular_cluster("large-cluster", 71);
        cluster.scale_light_years = 600.0;
        let mut cloud = Recipe::cloud("large-nebula", 72);
        cloud.scale_light_years = 1_600.0;
        let mut dark_cloud = Recipe::cloud("dark-cloud", 73);
        dark_cloud.scale_light_years = 4_000.0;
        dark_cloud.appearance.arm_light = 0.0;
        dark_cloud.appearance.gas_light = 0.0;
        recipes.extend([
            Recipe::globular_cluster("small-cluster", 74),
            Recipe::cloud("small-nebula", 75),
            dark_cloud,
            cluster,
            cloud,
        ]);
        let galactic_radius = galactic_radius(&recipes).unwrap();
        let bodies = layout_with_seed(&recipes, &view, seed);
        for (index, family) in [
            (recipes.len() - 2, Family::GlobularCluster),
            (recipes.len() - 1, Family::Cloud),
        ] {
            assert_eq!(opening_companion(&recipes, family, seed), Some(index));
            let body = &bodies[index];
            let radius = f64::from(recipes[index].scale_light_years);
            let sample = fraction(placement_seed(&recipes[index], index) ^ seed ^ 10);
            let clearance = galactic_radius * survey_separation(family, sample);
            let range = dot(body.offset, body.offset).sqrt();
            assert!((range - clearance).abs() < 1e-8);
            let depth = dot(body.offset, view.forward);
            let apparent_radius = (2160.0 / HALF_VERTICAL_FOV.tan()) * radius / depth;
            assert!(detail_visibility(family, apparent_radius, 4320) > 0.0);
        }
    }

    #[test]
    fn large_library_has_a_bounded_view_and_coverage_behind_the_camera() {
        let recipes: Vec<_> = (0..32_768)
            .map(|seed| Recipe::spiral(format!("spiral-{seed}"), seed))
            .collect();
        let mut camera = Camera::default();
        let bodies = layout(&recipes, &camera.view());
        assert_eq!(bodies.len(), recipes.len());
        assert!(bodies.iter().any(|body| body.offset[2] < -1_000_000.0));
        camera.look(std::f64::consts::PI, 0.0);
        let ranks = view_candidates(
            &bodies,
            &recipes,
            [0.0; 3],
            &camera.view(),
            [1920, 1080],
            0.0,
        );
        assert_eq!(ranks.visible.len(), STANDARD_VISIBLE_LIMIT);
        assert!(ranks.preload.len() <= PRELOAD_LIMIT);
        assert!(
            ranks
                .visible
                .iter()
                .all(|rank| { matches!(rank.key, Key::Authored(index) if index >= OPENING.len()) })
        );
    }

    #[test]
    fn dense_field_keeps_stable_detector_light_without_extended_proxy_geometry() {
        let recipes: Vec<_> = (0..2560)
            .map(|index| {
                let id = format!("survey-{index}");
                let mut recipe = match index % 20 {
                    0 => Recipe::star(id, index),
                    1 => Recipe::globular_cluster(id, index),
                    2..=6 => Recipe::elliptical(id, index),
                    7..=10 => Recipe::barred_spiral(id, index),
                    _ => Recipe::spiral(id, index),
                };
                if recipe.family != Family::Star {
                    let [old, young, gas] = if index % 2 == 0 {
                        [[0.92, 0.49, 0.30], [0.78, 0.62, 0.75], [0.66, 0.29, 0.26]]
                    } else {
                        [[0.30, 0.58, 0.90], [0.45, 0.82, 0.96], [0.48, 0.64, 0.90]]
                    };
                    recipe.appearance.stellar_color = old;
                    recipe.appearance.young_color = young;
                    recipe.appearance.gas_color = gas;
                }
                recipe
            })
            .collect();
        let library = Arc::new(DeepField::new("Compact body survey", recipes).unwrap());
        let camera = Camera::default();
        let field = FormationField::seeded(library, &camera, 71);
        let mut particles = Vec::new();
        let dimensions = [1440, 900];
        field.append_distant(&camera, dimensions, &mut particles);
        assert!(particles.len() > 270 && particles.len() < field.len());
        assert!(
            particles
                .windows(2)
                .all(|pair| pair[0].depth >= pair[1].depth)
        );
        assert!(particles.iter().all(|body| body.surface == 0));
        assert!(
            particles
                .iter()
                .filter(|body| body.radii == [DETECTOR_SIGMA; 2])
                .count()
                > 270
        );
        assert!(
            particles
                .iter()
                .any(|body| body.color[0] > 1.1 * body.color[2])
        );
        assert!(
            particles
                .iter()
                .any(|body| body.color[2] > 1.1 * body.color[0])
        );

        let mut replay = Vec::new();
        field.append_distant(&camera, dimensions, &mut replay);
        assert!(particles.iter().zip(replay).all(|(first, second)| {
            first.center == second.center
                && first.surface == second.surface
                && first.color == second.color
        }));
    }

    #[test]
    fn local_radius_relative_translation_survives_large_shared_sectors() {
        let distant = 4_000_000_000_000_000_i64;
        let origin = ([distant, 0, 0], [1e-9, 0.0, 0.0]);
        let observer = ([distant, 0, 0], [1.01e-9, 0.0, 0.0]);
        assert!((relative_anchor(origin, observer)[0] + 1e-11).abs() < 1e-24);
    }

    #[test]
    fn clock_seed_drives_the_opening_and_the_field_beyond_the_authored_survey() {
        let library = Arc::new(pixshell_formation::curated::library().unwrap());
        let home = Camera::default();
        let mut field = FormationField::seeded(Arc::clone(&library), &home, 71);
        let same = FormationField::seeded(Arc::clone(&library), &home, 71);
        let different = FormationField::seeded(library, &home, 72);
        assert_eq!(field.bodies, same.bodies);
        assert_ne!(field.bodies, different.bodies);
        let opening = field.bodies.clone();

        let mut far = Camera::default();
        far.step([-0.8, 0.7, 1.0], [0.0; 3], 12_000_000.0, 7.0);
        far.stop_motion();
        let size = [1920, 1080];
        field.update(&far, size, 1.0 / 60.0);
        assert_eq!(field.reveal, 1.0);
        let mut distant = Vec::new();
        field.append_distant(&far, size, &mut distant);
        let [stars, extended] = field
            .sources(far.sector_position())
            .filter(|source| matches!(source.key, Key::Generated(_)))
            .fold([0, 0], |mut counts, source| {
                counts[usize::from(source.recipe.family != Family::Star)] += 1;
                counts
            });
        println!(
            "Far field generates {extended} formations, {stars} stars, and projects {} detector emitters",
            distant.len()
        );
        assert!(extended > 340 && stars > 40);
        assert!(distant.len() > 380 && distant.iter().all(|body| body.surface == 0));
        assert!(
            distant
                .windows(2)
                .all(|pair| pair[0].depth >= pair[1].depth)
        );
        assert!(
            field
                .visible
                .iter()
                .all(|key| matches!(key, Key::Generated(_)))
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !field.ready() {
            field.update(&far, size, 1.0 / 60.0);
            assert!(field.error().is_none());
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(field.previews(&far, size).len(), STANDARD_VISIBLE_LIMIT);

        field.reset(&home);
        assert_eq!(field.seed(), 71);
        assert_eq!(field.bodies, opening);
        assert_eq!(field.reveal, 0.0);
    }

    #[test]
    fn prepared_photosphere_keeps_its_visual_on_return_and_can_be_rebased() {
        let recipe = Recipe::star("star", 6);
        let library = Arc::new(DeepField::new("One photosphere", vec![recipe]).unwrap());
        let camera = Camera::default();
        let size = [1920, 1080];
        let mut field = FormationField::seeded(library, &camera, 71);
        let mut compact = Vec::new();
        field.append_distant(&camera, size, &mut compact);
        assert_eq!(compact.len(), 1);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !field.ready() {
            field.update(&camera, size, 1.0 / 60.0);
            assert!(field.error().is_none());
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(field.progress(), (1, 1));
        field.update_visible_detail(f64::from(DETAIL_TRANSITION_SECONDS));
        let previews = field.previews(&camera, size);
        assert_eq!(previews.len(), 1);
        assert!(previews[0].0.volume.surface().is_some());
        let revision = previews[0].0.revision;
        let bounds = previews[0].0.bounds;
        compact.clear();
        field.append_distant(&camera, size, &mut compact);
        assert!(compact.is_empty());
        assert!((1e-10..1e-6).contains(&field.speed_scale()));

        let mut distant = Camera::default();
        distant.step([0.0, 0.0, 1.0], [0.0; 3], 10.0, 10.0);
        field.update(&distant, size, 1.0 / 60.0);
        assert!(field.previews(&distant, size).is_empty());
        assert!(field.ready());
        distant.stop_motion();
        field.reset(&distant);
        field.update(&distant, size, 1.0 / 60.0);
        assert_eq!(field.progress(), (1, 1));
        let rebased = field.previews(&distant, size);
        assert_eq!(rebased[0].0.revision, revision);
        assert_eq!(rebased[0].0.bounds, bounds);
    }
}

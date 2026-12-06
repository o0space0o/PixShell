//! Native flight through one imported formation library.

#[path = "formation_field/expansion.rs"]
mod expansion;

use std::collections::HashSet;
use std::sync::{Arc, mpsc};

use pixshell_formation::volume::Volume;
use pixshell_formation::{DeepField, Family, Profile, Recipe, SUPPORTED_FAMILIES, compile};

use crate::astronomy::HALF_VERTICAL_FOV;
use crate::camera::{Camera, SECTOR_SIZE, View, cross, dot};
use crate::encounter::Encounter;
use crate::formation::surface_code;
use crate::formation_projection::{Placement, Preview, render_revision};
use crate::optics::append_diffraction;
use crate::render::{ProjectedStar, stabilize_compact_emitters, volume_basis};
use expansion::Expansion;

const GRID: usize = 96;
const MAX_VISIBLE: usize = 6;
const CACHE_LIMIT: usize = 8;
const PRELOAD_LIMIT: usize = CACHE_LIMIT - MAX_VISIBLE;
const GOLDEN_ANGLE: f64 = 2.399_963_229_728_653;
const DETAIL_TRANSITION_SECONDS: f32 = 0.26;
const DENSE_SURVEY_SIZE: usize = 96;
const OPENING: [[f64; 3]; MAX_VISIBLE] = [
    [-0.40, 0.12, 12.5],
    [0.40, -0.11, 14.0],
    [-0.12, -0.33, 16.0],
    [-0.57, -0.25, 16.5],
    [0.18, 0.31, 18.0],
    [0.62, 0.25, 20.0],
];

type Anchor = ([i64; 3], [f64; 3]);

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
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Body {
    offset: [f64; 3],
    axes: [[f64; 3]; 3],
    optics: CompactOptics,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CompactOptics {
    surface: u32,
    color: [f32; 3],
    flattening: f32,
    extent: f32,
    brightness: f32,
}

impl CompactOptics {
    fn new(recipe: &Recipe, seed: u64, index: usize) -> Self {
        let appearance = &recipe.appearance;
        let peak = |color: [f32; 3]| color.into_iter().fold(0.0, f32::max);
        let brightness = fraction(seed ^ 0x7d1a_24ed_9eb1_f84a) as f32;
        let brightness = 0.40 + 0.70 * brightness.powf(1.4) + 1.10 * brightness.powi(12);
        let (surface, color, flattening, extent) = match recipe.profile {
            Some(Profile::Star { limb_darkening, .. }) => {
                let model = compile(recipe).expect("a Deep Field contains validated star recipes");
                let photosphere = model.photosphere().expect("a star has a photosphere");
                // Use the model's stellar spectrum, including its authored tint.
                // The linear limb law integrates to a factor of 1 - u / 3.
                let color = photosphere.surface([0.0, 0.0, 1.0], 1.0);
                (
                    0,
                    color.map(|value| value * (1.0 - limb_darkening / 3.0)),
                    1.0,
                    1.0,
                )
            }
            Some(Profile::Elliptical {
                axis_ratio,
                thickness,
                sersic_index,
                effective_radius,
            }) => {
                let color = appearance
                    .stellar_color
                    .map(|value| value * appearance.stellar_light);
                let core = quantize(0.58 / effective_radius * 0.12 + sersic_index * 0.07, 63);
                let material = surface_code(seed, index as u32, 1);
                let surface = (material & !(63 << 22)) | (core << 22);
                (
                    surface,
                    color,
                    (axis_ratio * thickness).sqrt(),
                    (effective_radius * 1.6 + 0.38).clamp(0.56, 1.20),
                )
            }
            Some(Profile::GlobularCluster {
                core_radius,
                outer_radius,
                giant_fraction,
                ..
            }) => {
                let color = std::array::from_fn(|channel| {
                    let old = appearance.stellar_color[channel];
                    let giants = appearance.young_color[channel];
                    (old + (giants - old) * giant_fraction) * appearance.stellar_light
                });
                let core = quantize(1.0 - core_radius * 1.75, 63);
                let material = surface_code(seed, index as u32, 1);
                let surface = (material & !(63 << 22)) | (core << 22);
                (surface, color, 0.96, outer_radius)
            }
            None => {
                let shape = &recipe.shape;
                let (subtype, arm_variant) = match (recipe.family, shape.arms) {
                    (Family::BarredSpiral, _) => (1, 0),
                    (_, 1) => (3, 0),
                    (_, 2) => (2, 0),
                    (_, 3) => (2, 1),
                    (_, _) => (2, 2),
                };
                let material = surface_code(seed, index as u32, 2);
                let angle = quantize((45.0 - shape.pitch_degrees) / 39.0, 31);
                let dust = quantize(appearance.dust_density / 64.0, 31);
                let bulge = quantize(1.0 - shape.bulge_radius / 0.45, 63);
                let surface = (material & 0x0001_07ff)
                    | (angle << 11)
                    | (dust << 17)
                    | (bulge << 22)
                    | (subtype << 28)
                    | (arm_variant << 30);
                let color = std::array::from_fn(|channel| {
                    let old = appearance.stellar_color[channel] * appearance.stellar_light;
                    let young = appearance.young_color[channel] * appearance.arm_light;
                    let gas = appearance.gas_color[channel] * appearance.gas_light;
                    0.72 * old + 0.26 * young + 0.045 * gas
                });
                (
                    surface,
                    color,
                    (shape.disk_height * 1.35).clamp(0.08, 0.42),
                    1.0,
                )
            }
        };
        let maximum = peak(color);
        let color = if maximum > 0.0 {
            // Compress HDR light while preserving the mixed spectrum.
            let shoulder = if surface == 0 { 0.69 } else { 0.76 };
            color.map(|value| value * (shoulder / (0.38 + maximum)))
        } else {
            color
        };
        Self {
            surface,
            color,
            flattening,
            extent,
            brightness,
        }
    }

    fn project(
        &self,
        center: [f32; 2],
        radius: f32,
        gain: f32,
        axis: [f32; 2],
        inclination: f32,
        depth: f32,
    ) -> ProjectedStar {
        let radius = radius * self.extent;
        let resolved = smooth((radius - 0.65) / 2.4);
        let compression = 0.16 + 0.84 * (radius / (radius + 3.2)).sqrt();
        let color = self
            .color
            .map(|value| value * gain * self.brightness * compression);
        if self.surface == 0 {
            let sigma = 0.46_f32.hypot(radius * 0.42);
            let mut star = ProjectedStar::gaussian(center, [sigma; 2], color);
            star.depth = depth;
            return star;
        }
        let minor_ratio = (1.0 - inclination.powi(2) * (1.0 - self.flattening.powi(2))).sqrt();
        let body = radius * 0.49;
        let major = 0.34_f32.hypot(body);
        let minor = 0.34_f32.hypot(body * (1.0 + (minor_ratio - 1.0) * resolved));
        let mut galaxy = ProjectedStar::gaussian(center, [major, minor], color);
        galaxy.axis = axis;
        galaxy.detail = resolved;
        galaxy.surface = self.surface;
        galaxy.depth = depth;
        galaxy
    }
}

fn quantize(value: f32, maximum: u32) -> u32 {
    (value.clamp(0.0, 1.0) * maximum as f32).round() as u32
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
}

type BakeResult = (Key, Result<Arc<Volume>, String>);

struct Baker {
    #[cfg(not(target_arch = "wasm32"))]
    jobs: mpsc::SyncSender<(Key, Recipe)>,
    #[cfg(not(target_arch = "wasm32"))]
    completed: mpsc::Receiver<BakeResult>,
    #[cfg(target_arch = "wasm32")]
    requested: Option<(Key, Recipe)>,
}

impl Baker {
    #[cfg(not(target_arch = "wasm32"))]
    fn new() -> Result<Self, String> {
        let (jobs, requested) = mpsc::sync_channel::<(Key, Recipe)>(1);
        let (finished, completed) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("Flight formation preparation".into())
            .spawn(move || {
                while let Ok((key, recipe)) = requested.recv() {
                    let result = Self::bake(&recipe);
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

    fn bake(recipe: &Recipe) -> Result<Arc<Volume>, String> {
        compile(recipe)
            .map_err(|error| error.to_string())
            .and_then(|formation| {
                Volume::build(&formation, GRID).map_err(|error| error.to_string())
            })
            .map(Arc::new)
            .map_err(|error| format!("Could not prepare {}: {error}", recipe.id))
    }

    fn submit(&mut self, job: (Key, Recipe)) -> bool {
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
                .map(|(key, recipe)| (key, Self::bake(&recipe))))
        }
    }
}

pub(crate) struct FormationField {
    library: Arc<DeepField>,
    seed: u64,
    anchor: Anchor,
    bodies: Vec<Body>,
    typical_radius: f64,
    expansion: Expansion,
    reveal: f32,
    cache: Vec<Cached>,
    visible: Vec<Key>,
    baker: Option<Baker>,
    pending: Option<Key>,
    failed: HashSet<Key>,
    error: Option<String>,
    frame: u64,
    elapsed: f64,
    ready: bool,
}

impl FormationField {
    pub(crate) fn seeded(library: Arc<DeepField>, camera: &Camera, seed: u64) -> Self {
        let bodies = layout_with_seed(&library.formations, &camera.view(), seed);
        Self::with_layout(library, camera.sector_position(), seed, bodies)
    }

    fn with_layout(library: Arc<DeepField>, anchor: Anchor, seed: u64, bodies: Vec<Body>) -> Self {
        let mut radii: Vec<f32> = library
            .formations
            .iter()
            .map(|recipe| recipe.scale_light_years)
            .collect();
        let typical_radius = if radii.is_empty() {
            1.0
        } else {
            let middle = radii.len() / 2;
            f64::from(*radii.select_nth_unstable_by(middle, f32::total_cmp).1)
        };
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
        Self {
            library,
            seed,
            anchor,
            bodies,
            typical_radius,
            expansion,
            reveal: 0.0,
            cache: Vec::with_capacity(CACHE_LIMIT),
            visible: Vec::with_capacity(MAX_VISIBLE),
            baker,
            pending: None,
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
        field.ready = self.ready && field.baker.is_some();
        field.cache.clone_from(&self.cache);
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

    pub(crate) fn progress(&self) -> (usize, usize) {
        let count = self.visible.iter().filter(|&&key| self.cached(key)).count();
        (count, self.visible.len())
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
        }
        self.visible.clear();
        self.reveal = 0.0;
        self.elapsed = 0.0;
        self.ready = false;
    }

    pub(crate) fn update(&mut self, camera: &Camera, size: [u32; 2], seconds: f64) {
        if self.ready && seconds.is_finite() && seconds > 0.0 {
            self.elapsed += seconds;
        }
        self.frame += 1;
        let observer = camera.sector_position();
        let origin = relative_anchor(self.anchor, observer);
        let home_radii = dot(origin, origin).sqrt() / self.typical_radius;
        self.reveal = smooth(((home_radii - 42.0) / 118.0) as f32);
        if self.reveal > 0.0 {
            self.expansion.refresh(observer, &self.library.formations);
        }
        self.failed.retain(|&key| match key {
            Key::Authored(_) => true,
            Key::Generated(identity) => self.expansion.contains(identity),
        });
        let candidates = rank_sources(self.sources(observer), &camera.view(), size);
        self.visible.clear();
        self.visible
            .extend(candidates.visible.into_iter().map(|rank| rank.key));
        self.collect(observer);
        for cached in &mut self.cache {
            if self.visible.contains(&cached.key) {
                cached.last_seen = self.frame;
            }
        }
        self.update_visible_detail(seconds);
        self.queue_preparation(
            observer,
            candidates.preload.into_iter().map(|rank| rank.key),
        );
    }

    /// Poll the existing view while the export clock is held at one pose.
    pub(crate) fn poll_preparation(&mut self, camera: &Camera) {
        let observer = camera.sector_position();
        self.collect(observer);
        self.update_visible_detail(0.0);
        self.queue_preparation(observer, std::iter::empty());
    }

    fn update_visible_detail(&mut self, seconds: f64) {
        let (prepared, required) = self.progress();
        let was_ready = self.ready;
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
            cached.detail = if !was_ready && self.ready {
                if in_view { 1.0 } else { 0.0 }
            } else if in_view {
                (cached.detail + transition).min(1.0)
            } else {
                (cached.detail - transition).max(0.0)
            };
        }
    }

    fn queue_preparation(&mut self, observer: Anchor, preload: impl IntoIterator<Item = Key>) {
        if self.pending.is_none()
            && self.baker.is_some()
            && let Some(index) = self
                .visible
                .iter()
                .copied()
                .chain(preload)
                .find(|&key| !self.failed.contains(&key) && !self.cached(key))
            && let Some(source) = self.source(index, observer)
        {
            let recipe = source.recipe.clone();
            if self
                .baker
                .as_mut()
                .expect("checked baker")
                .submit((index, recipe))
            {
                self.pending = Some(index);
            } else {
                self.baker = None;
                self.error = Some("Formation preparation stopped.".into());
            }
        }
    }

    pub(crate) fn previews(&self, camera: &Camera, size: [u32; 2]) -> Vec<(Preview<'_>, f32)> {
        let mut result: Vec<_> = self
            .cache
            .iter()
            .filter(|cached| cached.detail > 0.0)
            .filter_map(|cached| {
                let source = self.source(cached.key, camera.sector_position())?;
                let (mut preview, depth) =
                    cached.placement.project(camera, size, source.seconds)?;
                preview.intensity *= smooth(cached.detail) * source.weight;
                if self.library.formations.len() >= DENSE_SURVEY_SIZE
                    && source.recipe.family != Family::Star
                {
                    preview.exposure *= 1.72;
                }
                Some((preview, depth))
            })
            .collect();
        result.sort_unstable_by(|first, second| second.1.total_cmp(&first.1));
        result
    }

    /// Project compact optical profiles for the same authored bodies that are
    /// represented by ray-integrated formations at larger apparent sizes.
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
            if optical_radius < 0.30
                || (0..2).any(|axis| position[axis].abs() > half[axis] + 1.35 * optical_radius)
            {
                continue;
            }
            let pose = recipe.motion.pose_at(seconds);
            let detail = self
                .cache
                .iter()
                .find(|cached| cached.key == key)
                .map_or(0.0, |cached| smooth(cached.detail));
            let detail = detail * smooth((apparent_radius as f32 - 0.6) / 1.4);
            let detect = smooth((optical_radius as f32 - 0.30) / 0.9);
            let gain =
                (1.0 - detail) * pose.intensity * encounter.transmission as f32 * detect * weight;
            if gain == 0.0 || body.optics.color == [0.0; 3] {
                continue;
            }
            let (sin, cos) = f64::from(pose.rotation_radians).sin_cos();
            let major =
                std::array::from_fn(|axis| cos * body.axes[0][axis] + sin * body.axes[1][axis]);
            let (axis, inclination) = if body.optics.surface != 0 {
                volume_basis(major, body.axes[2], relative, &view)
            } else {
                ([1.0, 0.0], 0.0)
            };
            let center = std::array::from_fn(|axis| (half[axis] + position[axis]) as f32);
            let mut projected = body.optics.project(
                center,
                optical_radius as f32,
                gain,
                axis,
                inclination,
                depth as f32,
            );
            if body.optics.surface == 0 {
                // A compact photosphere is convolved with the same optical
                // point spread in flight. Its footprint grows in device pixels.
                let optics = relative_pixel.clamp(0.45, 2.4);
                projected.radii = projected.radii.map(|radius| radius * optics.sqrt());
                if body.optics.brightness > 1.12 {
                    let start_glare = stars.len();
                    let intensity = projected.color.into_iter().fold(0.0, f32::max);
                    let flux = f64::from((intensity * 2.25).min(1.35));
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

    /// Scale local movement to the body nearest the center of the flight view.
    pub(crate) fn speed_scale(&self, camera: &Camera) -> f64 {
        let observer = camera.sector_position();
        let view = camera.view();
        let mut focus = None;
        for &key in &self.visible {
            let Some(Source {
                recipe, relative, ..
            }) = self.source(key, observer)
            else {
                continue;
            };
            let depth = dot(relative, view.forward);
            if depth <= 0.0 {
                continue;
            }
            let tangent = dot(relative, view.right).hypot(dot(relative, view.up)) / depth;
            if focus.is_none_or(|(best, _)| tangent < best) {
                let radius = f64::from(recipe.scale_light_years);
                let distance = dot(relative, relative).sqrt();
                focus = Some((tangent, (0.32 * distance).max(0.9 * radius)));
            }
        }
        let empty_view_rate = (3.0 + 29.0 * f64::from(self.reveal)) * self.typical_radius;
        let rate = focus.map_or(empty_view_rate, |(_, rate)| rate);
        rate / 36.0
    }

    fn sources(&self, observer: Anchor) -> impl Iterator<Item = Source<'_>> {
        let origin = relative_anchor(self.anchor, observer);
        self.bodies
            .iter()
            .zip(&self.library.formations)
            .enumerate()
            .map(move |(index, (body, recipe))| {
                authored_source(index, body, recipe, self.anchor, origin, self.elapsed)
            })
            .chain(self.expansion.sources(observer, self.elapsed, self.reveal))
    }

    fn source(&self, key: Key, observer: Anchor) -> Option<Source<'_>> {
        match key {
            Key::Authored(index) => Some(authored_source(
                index,
                self.bodies.get(index)?,
                self.library.formations.get(index)?,
                self.anchor,
                relative_anchor(self.anchor, observer),
                self.elapsed,
            )),
            Key::Generated(identity) => {
                self.expansion
                    .get(identity, observer, self.elapsed, self.reveal)
            }
        }
    }

    fn cached(&self, key: Key) -> bool {
        self.cache.iter().any(|entry| entry.key == key)
    }

    fn collect(&mut self, observer: Anchor) {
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
        let Some(source) = self.source(key, observer) else {
            return;
        };
        let (recipe, body, anchor) = (source.recipe.clone(), *source.body, source.anchor);
        let volume = match result {
            Ok(volume) => volume,
            Err(error) => {
                self.failed.insert(key);
                self.error = Some(error);
                return;
            }
        };
        if self.cache.len() == CACHE_LIMIT {
            let remove = self
                .cache
                .iter()
                .enumerate()
                .filter(|(_, cached)| !self.visible.contains(&cached.key))
                .min_by_key(|(_, cached)| cached.last_seen)
                .map(|(slot, _)| slot)
                .expect("the cache has more slots than the view uses");
            self.cache.swap_remove(remove);
        }
        let revision = render_revision();
        let placement = Placement::from_offset(
            recipe,
            Arc::clone(&volume),
            revision,
            anchor,
            body.offset,
            body.axes,
        );
        self.cache.push(Cached {
            key,
            volume,
            placement,
            revision,
            last_seen: self.frame,
            detail: 0.0,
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
    }
}

/// Keep large sector differences separate from local coordinates. Stars a few
/// millionths of a light-year across retain their radius at large world origins.
fn relative_anchor(origin: Anchor, camera: Anchor) -> [f64; 3] {
    std::array::from_fn(|axis| {
        let sectors = i128::from(origin.0[axis]) - i128::from(camera.0[axis]);
        sectors as f64 * SECTOR_SIZE + (origin.1[axis] - camera.1[axis])
    })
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
    })
}

struct Rank {
    key: Key,
    score: f64,
}

#[derive(Default)]
struct ViewPlan {
    visible: Vec<Rank>,
    preload: Vec<Rank>,
}

fn rank_candidate(ranked: &mut Vec<Rank>, candidate: Rank, limit: usize) {
    let slot = ranked.partition_point(|entry| entry.score >= candidate.score);
    if slot < limit {
        if ranked.len() == limit {
            ranked.pop();
        }
        ranked.insert(slot, candidate);
    }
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
    rank_sources(sources, view, size)
}

fn rank_sources<'a>(
    sources: impl Iterator<Item = Source<'a>>,
    view: &View,
    size: [u32; 2],
) -> ViewPlan {
    let mut plan = ViewPlan {
        visible: Vec::with_capacity(MAX_VISIBLE),
        preload: Vec::with_capacity(PRELOAD_LIMIT),
    };
    if size.contains(&0) {
        return plan;
    }
    let half = size.map(|edge| f64::from(edge) * 0.5);
    let focal = half[1] / HALF_VERTICAL_FOV.tan();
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
        if pixel_radius <= 0.6 {
            continue;
        }
        let enclosing_radius = apparent_radius * 3.0_f64.sqrt();
        let extent = focal * enclosing_radius * (1.0 + x.abs().max(y.abs()) / depth)
            / (depth - enclosing_radius).max(apparent_radius);
        let screen = [focal * x / depth, focal * y / depth];
        if (0..2).any(|axis| screen[axis].abs() >= 1.65 * half[axis] + extent) {
            continue;
        }
        let score = pixel_radius
            * encounter.transmission
            * f64::from(weight)
            * (1.0 - 0.24 * (screen[0].abs() / half[0]).min(1.0))
            * (1.0 - 0.24 * (screen[1].abs() / half[1]).min(1.0));
        let candidate = Rank { key, score };
        if (0..2).all(|axis| screen[axis].abs() < half[axis] + extent) {
            rank_candidate(&mut plan.visible, candidate, MAX_VISIBLE);
        } else {
            rank_candidate(&mut plan.preload, candidate, PRELOAD_LIMIT);
        }
    }
    plan
}

#[cfg(test)]
fn layout(recipes: &[Recipe], view: &View) -> Vec<Body> {
    layout_with_seed(recipes, view, 0)
}

fn layout_with_seed(recipes: &[Recipe], view: &View, session_seed: u64) -> Vec<Body> {
    let dense = recipes.len() >= DENSE_SURVEY_SIZE;
    let mut opening = Vec::with_capacity(MAX_VISIBLE);
    for &family in SUPPORTED_FAMILIES {
        if let Some(index) = recipes.iter().position(|recipe| recipe.family == family) {
            opening.push(index);
        }
    }
    for index in 0..recipes.len() {
        if opening.len() == MAX_VISIBLE {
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
            let (direction, distance) = if let Some(slot) = opening.iter().position(|&i| i == index)
            {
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
                        39.0 + 48.0 * number(9)
                    } else if tier < 0.71 {
                        76.0 + 156.0 * number(9).powf(1.3)
                    } else {
                        225.0 + 800.0 * number(9).powf(1.6)
                    };
                    let scale = if recipe.family == Family::Star {
                        1.8
                    } else {
                        1.0
                    };
                    (direction, scale * distance)
                } else {
                    ([x, y, z], 68.0 + 225.0 * number(5).powi(2))
                }
            };
            let direction = map(direction);
            let sight = direction.map(|axis| -axis);
            let side = unit(cross(view.up, sight));
            let up = cross(sight, side);
            let turn_span = if dense { std::f64::consts::TAU } else { 0.42 };
            let turn = turn_span * (number(6) - 0.5);
            let (sin, cos) = turn.sin_cos();
            let major = std::array::from_fn(|axis| cos * side[axis] + sin * up[axis]);
            let minor = cross(sight, major);
            let inclination = if dense {
                (0.04 + 0.95 * number(7)).acos()
            } else {
                0.28 + 0.69 * number(7)
            };
            let (sin, cos) = inclination.sin_cos();
            let normal = std::array::from_fn(|axis| cos * sight[axis] + sin * minor[axis]);
            let radius = f64::from(recipe.scale_light_years);
            Body {
                offset: direction.map(|axis| axis * distance * radius),
                axes: [major, cross(normal, major), normal],
                optics: CompactOptics::new(recipe, seed, index),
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

    #[test]
    fn opening_includes_distinct_available_families_at_their_physical_sizes() {
        let recipes = vec![
            Recipe::spiral("spiral", 2),
            Recipe::star("star", 6),
            Recipe::globular_cluster("cluster", 3),
            Recipe::elliptical("elliptical", 4),
            Recipe::barred_spiral("barred", 5),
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
        assert_eq!(ranks.visible.len(), MAX_VISIBLE);
        assert!(ranks.preload.len() <= PRELOAD_LIMIT);
        assert!(
            ranks
                .visible
                .iter()
                .all(|rank| { matches!(rank.key, Key::Authored(index) if index >= OPENING.len()) })
        );
    }

    #[test]
    fn dense_field_has_real_compact_bodies_with_varied_optical_profiles() {
        let recipes: Vec<_> = (0..2560)
            .map(|index| {
                let id = format!("survey-{index}");
                match index % 20 {
                    0 => Recipe::star(id, index),
                    1 => Recipe::globular_cluster(id, index),
                    2..=6 => Recipe::elliptical(id, index),
                    7..=10 => Recipe::barred_spiral(id, index),
                    _ => Recipe::spiral(id, index),
                }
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
        assert!(particles.iter().filter(|body| body.surface == 0).count() < particles.len() / 9);
        assert!(
            particles
                .iter()
                .filter(|body| body.surface != 0 && body.radii[1] < body.radii[0] * 0.65)
                .count()
                > 20
        );
        assert!(particles.iter().any(|body| body.radii[0] < 0.6));
        assert!(particles.iter().any(|body| body.radii[0] > 4.0));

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
        let size = [1920, 1080];
        field.update(&far, size, 1.0 / 60.0);
        assert_eq!(field.reveal, 1.0);
        let mut distant = Vec::new();
        field.append_distant(&far, size, &mut distant);
        let galaxies = distant.iter().filter(|body| body.surface != 0).count();
        let stars = distant.len() - galaxies;
        println!("Far field uses {galaxies} galaxy profiles and {stars} detector emitters");
        assert!(galaxies > 340 && stars > 40);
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
        assert_eq!(field.previews(&far, size).len(), MAX_VISIBLE);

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
        let previews = field.previews(&camera, size);
        assert_eq!(previews.len(), 1);
        assert!(previews[0].0.volume.surface().is_some());
        let revision = previews[0].0.revision;
        let bounds = previews[0].0.bounds;
        compact.clear();
        field.append_distant(&camera, size, &mut compact);
        assert!(compact.is_empty());
        assert!((1e-10..1e-6).contains(&field.speed_scale(&camera)));

        let mut distant = Camera::default();
        distant.step([0.0, 0.0, 1.0], [0.0; 3], 10.0, 10.0);
        field.update(&distant, size, 1.0 / 60.0);
        assert!(field.previews(&distant, size).is_empty());
        assert!(field.ready());
        field.reset(&distant);
        field.update(&distant, size, 1.0 / 60.0);
        assert_eq!(field.progress(), (1, 1));
        let rebased = field.previews(&distant, size);
        assert_eq!(rebased[0].0.revision, revision);
        assert_eq!(rebased[0].0.bounds, bounds);
    }
}

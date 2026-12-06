//! In-process authoring for PixShell's particle interface.

mod project;

use std::sync::{Arc, mpsc};

use pixshell_formation::volume::{Channels, View, Volume};
use pixshell_formation::{
    DeepField, Family, Formation, Recipe,
    catalog::{self, CatalogEntry},
    compile,
};
use windows::Win32::Foundation::HWND;

use crate::camera::Camera;
use crate::deep_field::{
    Library, Preview, choose_baseline, choose_file, choose_plan, choose_studio_input,
    render_revision,
};
use crate::formation_commands::{self, Inspection, formation_guides};
use crate::interface::UiRect;
use crate::render::ProjectedStar;
use project::{BatchField, Field, Panel, Project, scalar};

pub(crate) const ROWS_PER_PAGE: usize = 4;
const GRID: usize = 112;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Library,
    Catalog,
    Shape,
    Light,
    Motion,
    Variants,
    View,
    Universe,
}

impl Tab {
    pub(crate) const ALL: [Self; 8] = [
        Self::Library,
        Self::Catalog,
        Self::Shape,
        Self::Light,
        Self::Motion,
        Self::Variants,
        Self::View,
        Self::Universe,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Library => "Library",
            Self::Catalog => "Catalog",
            Self::Shape => "Shape",
            Self::Light => "Light",
            Self::Motion => "Motion",
            Self::Variants => "Variants",
            Self::View => "View",
            Self::Universe => "Universe",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Tab(Tab),
    Edit(usize),
    PageBack,
    PageNext,
    Previous,
    Next,
    New,
    Duplicate,
    Remove,
    Import,
    LoadOffline,
    Export,
    UseField,
    GenerateVariants,
    OpenPlan,
    CatalogBack,
    CatalogNext,
    AddCatalogType,
    LoadFirstFlight,
    SeedBack,
    SeedNext,
    Angle,
    Layer,
    Bounds,
    Play,
    TimeBack,
    TimeNext,
    Place,
    ClearPlacement,
    CancelEdit,
    ApplyEdit,
    SaveBaseline,
    GenerateUniverse,
}

pub(crate) struct Row {
    pub(crate) label: &'static str,
    pub(crate) value: String,
}

#[derive(Clone)]
pub(crate) struct EditStatus {
    pub(crate) label: &'static str,
    pub(crate) text: String,
    pub(crate) hint: String,
}

#[derive(Default)]
pub(crate) struct Status {
    pub(crate) tab: Tab,
    pub(crate) rows: Vec<Row>,
    pub(crate) page: usize,
    pub(crate) name: String,
    pub(crate) selection: String,
    pub(crate) notice: String,
    pub(crate) busy: bool,
    pub(crate) dirty: bool,
    pub(crate) placed: bool,
    pub(crate) can_place: bool,
    pub(crate) can_undo_removal: bool,
    pub(crate) angle: &'static str,
    pub(crate) layer: &'static str,
    pub(crate) bounds: bool,
    pub(crate) playing: bool,
    pub(crate) time: String,
    pub(crate) editing: Option<EditStatus>,
}

#[derive(Clone, Copy)]
enum FieldTarget {
    Recipe(Field),
    Batch(BatchField),
    FormationNumber,
    Exposure,
    CameraDistance,
    Timeline,
    UniverseSeed,
    CameraAzimuth,
    CameraElevation,
    FollowOrbit,
    GeneratorRevision,
    CatalogCategory,
    CatalogGroup,
    CatalogQuery,
    CatalogType,
}

#[derive(Default)]
struct CatalogSelection {
    category: Option<&'static str>,
    group: Option<&'static str>,
    query: String,
    index: usize,
}

impl CatalogSelection {
    fn matches(&self) -> impl Iterator<Item = &'static CatalogEntry> + '_ {
        let query = self.query.to_lowercase();
        catalog::entries().iter().filter(move |entry| {
            self.category
                .is_none_or(|category| entry.category == category)
                && self.group.is_none_or(|group| entry.subcategory == group)
                && (query.is_empty()
                    || entry.id.contains(&query)
                    || entry.name.to_lowercase().contains(&query))
        })
    }

    fn category(&mut self, change_group: bool) {
        let mut choices = vec![None];
        for entry in catalog::entries() {
            let choice = if change_group {
                if self
                    .category
                    .is_some_and(|category| category != entry.category)
                {
                    continue;
                }
                Some(entry.subcategory)
            } else {
                Some(entry.category)
            };
            if !choices.contains(&choice) {
                choices.push(choice);
            }
        }
        let selected = if change_group {
            &mut self.group
        } else {
            &mut self.category
        };
        let index = choices
            .iter()
            .position(|choice| choice == selected)
            .unwrap_or(0);
        *selected = choices[(index + 1) % choices.len()];
        if !change_group {
            self.group = None;
        }
        self.index = 0;
    }

    fn step(&mut self, offset: isize) {
        let count = self.matches().count();
        if count > 0 {
            self.index = (self.index as isize + offset).rem_euclid(count as isize) as usize;
        }
    }
}

struct Edit {
    target: FieldTarget,
    info: EditStatus,
    replace_on_input: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Layer {
    #[default]
    Rendered,
    Skeleton,
    Stars,
    Gas,
    Dust,
}

impl Layer {
    fn label(self) -> &'static str {
        match self {
            Self::Rendered => "Rendered",
            Self::Skeleton => "Skeleton",
            Self::Stars => "Stars",
            Self::Gas => "Gas",
            Self::Dust => "Dust",
        }
    }

    fn channels(self) -> Channels {
        match self {
            Self::Rendered | Self::Skeleton => Channels::Composite,
            Self::Stars => Channels::Stars,
            Self::Gas => Channels::Gas,
            Self::Dust => Channels::Dust,
        }
    }

    fn next(self, family: Family) -> Self {
        if family == Family::Cloud {
            return match self {
                Self::Rendered => Self::Gas,
                Self::Gas => Self::Dust,
                _ => Self::Rendered,
            };
        }
        let nebular = matches!(family, Family::Spiral | Family::BarredSpiral);
        match self {
            Self::Rendered => Self::Skeleton,
            Self::Skeleton => Self::Stars,
            Self::Stars if nebular => Self::Gas,
            Self::Gas => Self::Dust,
            _ => Self::Rendered,
        }
    }
}

const ANGLES: [(&str, f32, f32); 3] = [
    ("Face-on", 0.0, std::f32::consts::FRAC_PI_2),
    ("Oblique", 0.32, 0.91),
    ("Edge-on", 0.0, 0.0),
];

#[derive(Clone)]
struct Prepared {
    model: Arc<Formation>,
    composite: Arc<Volume>,
    isolated: Option<Arc<Volume>>,
    revision: u64,
    diagnostic_revision: u64,
    request: u64,
}

pub(crate) struct Recording {
    preparation: Option<Prepared>,
    view: View,
    fixed_camera: bool,
    skeleton: bool,
    bounds: bool,
    playing: bool,
    time: f64,
    duration: f64,
}

impl Recording {
    fn time_at(&self, elapsed: f64) -> f64 {
        (self.time + if self.playing { elapsed } else { 0.0 }).min(self.duration)
    }

    pub(crate) fn preview(&self, rect: UiRect, elapsed: f64) -> Option<Preview<'_>> {
        self.preparation.as_ref()?.preview(
            rect,
            self.view,
            self.fixed_camera,
            self.time_at(elapsed),
        )
    }

    pub(crate) fn draw_guides(&self, rect: UiRect, elapsed: f64, stars: &mut Vec<ProjectedStar>) {
        if let Some(prepared) = &self.preparation {
            let (view, _) = prepared.view(self.view, self.fixed_camera, self.time_at(elapsed));
            prepared.draw_guides(rect, view, self.skeleton, self.bounds, stars);
        }
    }
}

type BakeResult = Result<Prepared, String>;

enum OperationResult {
    BaselineSaved,
    PlanGenerated(Project),
}

#[derive(Default)]
pub(crate) struct Studio {
    project: Option<Project>,
    catalog: CatalogSelection,
    tab: Tab,
    page: usize,
    edit: Option<Edit>,
    prepared: Option<Prepared>,
    baking: Option<mpsc::Receiver<BakeResult>>,
    operation: Option<mpsc::Receiver<Result<OperationResult, String>>>,
    request: u64,
    scheduled: u64,
    notice: String,
    replace_confirmation: Option<Action>,
    angle: usize,
    layer: Layer,
    bounds: bool,
    playing: bool,
    time: f64,
    view: View,
    custom_angle: bool,
    fixed_camera: bool,
    universe_seed: u64,
    universe_request: Option<u64>,
    field_request: Option<Arc<DeepField>>,
}

impl Studio {
    pub(crate) fn for_universe(seed: u64) -> Self {
        Self {
            universe_seed: seed,
            ..Self::default()
        }
    }

    pub(crate) fn take_universe_request(&mut self) -> Option<u64> {
        self.universe_request.take()
    }

    pub(crate) fn take_field_request(&mut self) -> Option<Arc<DeepField>> {
        self.field_request.take()
    }

    pub(crate) fn show_notice(&mut self, notice: impl Into<String>) {
        self.notice = notice.into();
    }

    pub(crate) fn open_library(
        &mut self,
        path: std::path::PathBuf,
    ) -> Result<Arc<DeepField>, String> {
        let project = Project::open(path).map_err(|error| error.to_string())?;
        let library = Arc::new(project.pack.clone());
        self.install(project);
        Ok(library)
    }

    pub(crate) fn open_path(&mut self, path: std::path::PathBuf) -> Result<(), String> {
        if !path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|text| text.eq_ignore_ascii_case("json"))
        {
            self.install(Project::open(path).map_err(|error| error.to_string())?);
            return Ok(());
        }
        let (recipe, inspection) =
            formation_commands::load_inspection(&path).map_err(|error| error.to_string())?;
        self.install(Project::from_snapshot(recipe).map_err(|error| error.to_string())?);
        self.view = inspection.view;
        self.time = inspection.seconds;
        self.bounds = inspection.bounds;
        self.custom_angle = true;
        self.fixed_camera = !inspection.follow;
        self.layer = if inspection.skeleton {
            Layer::Skeleton
        } else {
            match inspection.view.channels {
                Channels::Composite => Layer::Rendered,
                Channels::Stars => Layer::Stars,
                Channels::Gas => Layer::Gas,
                Channels::Dust => Layer::Dust,
            }
        };
        Ok(())
    }

    pub(crate) fn update(&mut self, active: bool, seconds: f64, placed: bool) -> Status {
        if active && self.project.is_none() {
            match Project::new() {
                Ok(project) => self.install(project),
                Err(error) => self.notice = error.to_string(),
            }
        }
        if let Some(result) = ready(&mut self.baking) {
            match result {
                Ok(prepared) if prepared.request == self.request => self.prepared = Some(prepared),
                Ok(_) => {}
                Err(error) => self.notice = error,
            }
        }
        if let Some(result) = ready(&mut self.operation) {
            match result {
                Ok(OperationResult::BaselineSaved) => self.notice = "Visual baseline saved.".into(),
                Ok(OperationResult::PlanGenerated(project)) => {
                    let count = project.pack.formations.len();
                    self.install(project);
                    self.tab = Tab::Library;
                    self.notice = format!("Generated {count} formations from the plan.");
                }
                Err(error) => self.notice = error,
            }
        }
        if active
            && self.baking.is_none()
            && self.scheduled != self.request
            && let Some(project) = &self.project
        {
            let recipe = project.active().clone();
            let layer = self.layer;
            let request = self.request;
            let (send, receive) = mpsc::sync_channel(1);
            self.scheduled = request;
            match std::thread::Builder::new()
                .name("PixShell formation preview".into())
                .spawn(move || {
                    let result = bake(recipe, layer, request).map_err(|error| error.to_string());
                    let _ = send.send(result);
                }) {
                Ok(_) => self.baking = Some(receive),
                Err(error) => self.notice = error.to_string(),
            }
        }
        if !active {
            self.edit = None;
            return Status::default();
        }
        if active && self.playing {
            self.step_time(seconds);
        }
        self.status(placed)
    }

    pub(crate) fn perform(
        &mut self,
        action: Action,
        hwnd: HWND,
        flight: &mut Library,
        camera: &Camera,
    ) -> bool {
        match self.handle(action, hwnd, flight, camera) {
            Ok(()) => action == Action::Place && flight.has_placement(),
            Err(error) => {
                self.notice = error;
                false
            }
        }
    }

    fn handle(
        &mut self,
        action: Action,
        hwnd: HWND,
        flight: &mut Library,
        camera: &Camera,
    ) -> Result<(), String> {
        if self.project.is_none() {
            return Ok(());
        }
        let previous_confirmation = self.replace_confirmation.take();
        self.notice.clear();
        match action {
            Action::Tab(tab) => {
                self.tab = tab;
                self.page = 0;
                self.edit = None;
            }
            Action::PageBack => self.page = self.page.saturating_sub(1),
            Action::PageNext => self.page += 1,
            Action::Edit(index) => self.begin_edit(index)?,
            Action::CancelEdit => self.edit = None,
            Action::ApplyEdit => self.commit_edit()?,
            Action::Previous | Action::Next => {
                self.project()
                    .next(if action == Action::Previous { -1 } else { 1 });
                self.reset_formation_view();
            }
            Action::New | Action::Duplicate => {
                self.project().add(action == Action::Duplicate)?;
                self.reset_formation_view();
            }
            Action::Remove => {
                self.project().remove_or_undo()?;
                self.reset_formation_view();
            }
            Action::LoadOffline | Action::Import | Action::OpenPlan | Action::LoadFirstFlight => {
                if self.project().dirty && previous_confirmation != Some(action) {
                    self.replace_confirmation = Some(action);
                    return Err("Export changes, or select again to replace them.".into());
                }
                if action == Action::LoadOffline {
                    self.install(Project::new().map_err(|error| error.to_string())?);
                } else if action == Action::LoadFirstFlight {
                    let field = catalog::library(true).map_err(|error| error.to_string())?;
                    self.install(Project::from_generated(field));
                    self.tab = Tab::Library;
                    self.notice = "Loaded the first 40 formation types.".into();
                } else if action == Action::OpenPlan {
                    if self.operation.is_none()
                        && let Some(path) = choose_plan(hwnd)?
                    {
                        let (send, receive) = mpsc::sync_channel(1);
                        std::thread::Builder::new()
                            .name("PixShell formation plan".into())
                            .spawn(move || {
                                let result = Project::from_plan(&path)
                                    .map(OperationResult::PlanGenerated)
                                    .map_err(|error| error.to_string());
                                let _ = send.send(result);
                            })
                            .map_err(|error| error.to_string())?;
                        self.operation = Some(receive);
                        self.notice = "Generating formations from the plan…".into();
                    }
                } else if let Some(path) = choose_studio_input(hwnd)? {
                    self.open_path(path)?;
                }
            }
            Action::Export => {
                if let Some(path) = choose_file(hwnd, true)? {
                    self.project()
                        .save(&path)
                        .map_err(|error| error.to_string())?;
                    self.notice = "Deep field saved.".into();
                }
            }
            Action::UseField => {
                let pack = Arc::new(self.project().pack.clone());
                self.field_request = Some(pack);
            }
            Action::GenerateVariants => {
                let count = self.project().generate_batch()?;
                self.reset_formation_view();
                self.notice = format!("Added {count} seeded variants.");
            }
            Action::CatalogBack | Action::CatalogNext => {
                self.catalog
                    .step(if action == Action::CatalogBack { -1 } else { 1 });
            }
            Action::AddCatalogType => {
                let entry = self
                    .catalog
                    .matches()
                    .nth(self.catalog.index)
                    .ok_or("Choose a formation type to add.")?;
                self.project().add_catalog_type(entry)?;
                self.tab = Tab::Shape;
                self.reset_formation_view();
                self.notice = format!("Added {}.", entry.name);
            }
            Action::SeedBack | Action::SeedNext => {
                self.project()
                    .scrub(if action == Action::SeedBack { -1 } else { 1 });
                let number = self.project().seed_index + 1;
                self.notice = format!("Seed study {number} of {}.", project::SEED_STUDIES);
                self.refresh();
            }
            Action::Angle => {
                self.angle = (self.angle + 1) % ANGLES.len();
                self.view.azimuth_radians = ANGLES[self.angle].1;
                self.view.elevation_radians = ANGLES[self.angle].2;
                self.custom_angle = false;
            }
            Action::Layer => {
                self.layer = self.layer.next(self.project().active().family);
                self.refresh();
            }
            Action::Bounds => self.bounds = !self.bounds,
            Action::Play => {
                if self.time >= self.duration() {
                    self.time = 0.0;
                }
                self.playing = !self.playing;
            }
            Action::TimeBack | Action::TimeNext => self.step_time(if action == Action::TimeBack {
                -1.0
            } else {
                1.0
            }),
            Action::Place => {
                let Some(prepared) = self
                    .prepared
                    .as_ref()
                    .filter(|item| item.request == self.request)
                else {
                    return Err("Wait for the formation to finish preparing.".into());
                };
                flight.place(
                    prepared.model.recipe().clone(),
                    Arc::clone(&prepared.composite),
                    prepared.revision,
                    camera,
                );
                self.notice = "Formation placed beside your route.".into();
            }
            Action::ClearPlacement => flight.discard_placement(),
            Action::GenerateUniverse => {
                self.universe_request = Some(self.universe_seed);
                self.notice = "Generating the universe from this seed…".into();
            }
            Action::SaveBaseline => {
                if self.operation.is_none()
                    && let Some(path) = choose_baseline(hwnd)?
                {
                    let inspection = Inspection {
                        view: View {
                            channels: self.layer.channels(),
                            ..self.view
                        },
                        seconds: self.time,
                        bounds: self.bounds,
                        skeleton: self.layer == Layer::Skeleton,
                        follow: !self.fixed_camera,
                        ..Inspection::default()
                    };
                    let recipe = self.project().active().clone();
                    let (send, receive) = mpsc::sync_channel(1);
                    std::thread::Builder::new()
                        .name("PixShell visual baseline".into())
                        .spawn(move || {
                            let result = formation_commands::baseline(
                                &path,
                                &recipe,
                                inspection,
                                [1920, 1080],
                            );
                            let _ = send.send(
                                result
                                    .map(|()| OperationResult::BaselineSaved)
                                    .map_err(|error| error.to_string()),
                            );
                        })
                        .map_err(|error| error.to_string())?;
                    self.operation = Some(receive);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn text_input(&mut self, character: char) {
        if character == '\r' {
            if let Err(error) = self.commit_edit() {
                self.notice = error;
            }
        } else if character == '\u{1b}' {
            self.edit = None;
        } else if let Some(edit) = &mut self.edit {
            if character == '\u{8}' {
                if edit.replace_on_input {
                    edit.info.text.clear();
                } else {
                    edit.info.text.pop();
                }
                edit.replace_on_input = false;
            } else if !character.is_control() && edit.info.text.len() < 160 {
                if edit.replace_on_input {
                    edit.info.text.clear();
                }
                edit.replace_on_input = false;
                edit.info.text.push(character);
            }
        }
    }

    fn step_time(&mut self, seconds: f64) {
        let duration = self.duration();
        self.time = (self.time + seconds).clamp(0.0, duration);
        if self.time >= duration {
            self.playing = false;
        }
    }

    fn duration(&self) -> f64 {
        self.project.as_ref().map_or(0.0, |project| {
            f64::from(project.active().motion.duration_seconds)
        })
    }

    fn install(&mut self, project: Project) {
        self.project = Some(project);
        self.reset_formation_view();
    }

    fn reset_formation_view(&mut self) {
        self.time = 0.0;
        self.playing = false;
        self.page = 0;
        self.edit = None;
        self.layer = Layer::Rendered;
        self.refresh();
    }

    fn refresh(&mut self) {
        self.request = self.request.wrapping_add(1);
    }

    fn project(&mut self) -> &mut Project {
        self.project
            .as_mut()
            .expect("Studio project was initialized")
    }

    fn begin_edit(&mut self, index: usize) -> Result<(), String> {
        let Some((target, row)) = self.fields().into_iter().nth(index) else {
            return Ok(());
        };
        match target {
            FieldTarget::CatalogCategory | FieldTarget::CatalogGroup => {
                self.catalog
                    .category(matches!(target, FieldTarget::CatalogGroup));
                return Ok(());
            }
            FieldTarget::CatalogType => {
                self.catalog.step(1);
                return Ok(());
            }
            _ => {}
        }
        if let FieldTarget::Recipe(field) = target {
            let mut recipe = self.project().active().clone();
            if field.toggle(&mut recipe) {
                self.project().replace(recipe)?;
                self.reset_formation_view();
                return Ok(());
            }
        }
        if matches!(target, FieldTarget::FollowOrbit) {
            self.fixed_camera = !self.fixed_camera;
            return Ok(());
        }
        if matches!(target, FieldTarget::GeneratorRevision) {
            if self.project().active().generator_revision < pixshell_formation::GENERATOR_REVISION {
                self.project().add(true)?;
                let mut recipe = self.project().active().clone();
                recipe.generator_revision = pixshell_formation::GENERATOR_REVISION;
                self.project().replace(recipe)?;
                self.reset_formation_view();
                self.notice =
                    "Added an upgraded copy. The original formation is still in the library."
                        .into();
            }
            return Ok(());
        }
        let hint = match target {
            FieldTarget::Recipe(field) => field.keyboard_hint(),
            FieldTarget::Batch(field) => field.hint(),
            FieldTarget::FormationNumber => "Enter a formation number within the library.",
            FieldTarget::Exposure => "Enter positive linear exposure from 0.05 to 8.",
            FieldTarget::CameraDistance => "Enter a distance from 1.5 to 13 formation radii.",
            FieldTarget::Timeline => "Enter a time in seconds within the timeline.",
            FieldTarget::UniverseSeed => "Enter up to 16 hexadecimal digits for the universe seed.",
            FieldTarget::CameraAzimuth => "Enter azimuth in degrees from −360 to 360.",
            FieldTarget::CameraElevation => "Enter elevation in degrees from −90 to 90.",
            FieldTarget::FollowOrbit => {
                unreachable!("The orbit framing is toggled by its particle control")
            }
            FieldTarget::GeneratorRevision => {
                unreachable!("A generator upgrade copies the original recipe")
            }
            FieldTarget::CatalogQuery => {
                "Enter part of a name or identifier. Clear it to show every type in the selected group."
            }
            FieldTarget::CatalogCategory | FieldTarget::CatalogGroup | FieldTarget::CatalogType => {
                unreachable!("Catalog choices use their particle controls")
            }
        };
        self.edit = Some(Edit {
            target,
            info: EditStatus {
                label: row.label,
                text: row.value,
                hint: hint.into(),
            },
            replace_on_input: true,
        });
        Ok(())
    }

    fn commit_edit(&mut self) -> Result<(), String> {
        let Some(edit) = self.edit.as_ref() else {
            return Ok(());
        };
        let value = edit.info.text.trim().to_owned();
        match edit.target {
            FieldTarget::Recipe(field) => {
                let mut recipe = self.project().active().clone();
                field.set(&mut recipe, &value)?;
                self.project().replace(recipe)?;
                self.time = self.time.min(self.duration());
                self.refresh();
            }
            FieldTarget::Batch(field) => field.set(&mut self.project().batch, &value)?,
            FieldTarget::FormationNumber => {
                let number = value
                    .parse()
                    .map_err(|_| "Enter a whole formation number.")?;
                self.project().select(number)?;
                self.reset_formation_view();
            }
            FieldTarget::Exposure => self.view.exposure = bounded(&value, 0.05, 8.0)?,
            FieldTarget::CameraDistance => self.view.distance = bounded(&value, 1.5, 13.0)?,
            FieldTarget::Timeline => {
                self.time = f64::from(bounded(&value, 0.0, self.duration() as f32)?);
                self.playing = false;
            }
            FieldTarget::UniverseSeed => {
                self.universe_seed =
                    formation_commands::seed(&value.into()).map_err(|error| error.to_string())?;
            }
            FieldTarget::CameraAzimuth => {
                self.view.azimuth_radians = bounded(&value, -360.0, 360.0)?.to_radians();
                self.custom_angle = true;
            }
            FieldTarget::CameraElevation => {
                self.view.elevation_radians = bounded(&value, -90.0, 90.0)?.to_radians();
                self.custom_angle = true;
            }
            FieldTarget::FollowOrbit => {
                unreachable!("The orbit framing is toggled by its particle control")
            }
            FieldTarget::GeneratorRevision => {
                unreachable!("A generator upgrade copies the original recipe")
            }
            FieldTarget::CatalogQuery => {
                self.catalog.query = value;
                self.catalog.index = 0;
            }
            FieldTarget::CatalogCategory | FieldTarget::CatalogGroup | FieldTarget::CatalogType => {
                unreachable!("Catalog choices use their particle controls")
            }
        }
        self.edit = None;
        self.notice.clear();
        Ok(())
    }

    fn fields(&self) -> Vec<(FieldTarget, Row)> {
        let Some(project) = &self.project else {
            return Vec::new();
        };
        let recipe = project.active();
        let recipe_row = |field: Field| {
            let mut value = field.display(recipe);
            if field.is_choice() {
                value.push_str(" ›");
            }
            (
                FieldTarget::Recipe(field),
                Row {
                    label: field.label(),
                    value,
                },
            )
        };
        let mut rows: Vec<_> = match self.tab {
            Tab::Catalog => {
                let entries: Vec<_> = self.catalog.matches().collect();
                let title = entries.get(self.catalog.index).map_or_else(
                    || "No matching types".into(),
                    |entry| {
                        format!(
                            "{} · {} / {}",
                            entry.name,
                            self.catalog.index + 1,
                            entries.len()
                        )
                    },
                );
                [
                    (
                        FieldTarget::CatalogCategory,
                        "Category",
                        format!("{} ›", self.catalog.category.unwrap_or("All categories")),
                    ),
                    (
                        FieldTarget::CatalogGroup,
                        "Group",
                        format!("{} ›", self.catalog.group.unwrap_or("All groups")),
                    ),
                    (
                        FieldTarget::CatalogQuery,
                        "Find type",
                        self.catalog.query.clone(),
                    ),
                    (FieldTarget::CatalogType, "Formation type", title),
                ]
                .into_iter()
                .map(|(target, label, value)| (target, Row { label, value }))
                .collect()
            }
            Tab::Library => vec![
                (
                    FieldTarget::FormationNumber,
                    Row {
                        label: "Formation number",
                        value: (project.selected + 1).to_string(),
                    },
                ),
                recipe_row(Field::Id),
                recipe_row(Field::Seed),
            ],
            Tab::View => vec![
                (
                    FieldTarget::CameraDistance,
                    Row {
                        label: "Camera distance (radii)",
                        value: self.view.distance.to_string(),
                    },
                ),
                (
                    FieldTarget::CameraAzimuth,
                    Row {
                        label: "Camera azimuth (degrees)",
                        value: format!("{:.1}", self.view.azimuth_radians.to_degrees()),
                    },
                ),
                (
                    FieldTarget::CameraElevation,
                    Row {
                        label: "Camera elevation (degrees)",
                        value: format!("{:.1}", self.view.elevation_radians.to_degrees()),
                    },
                ),
                (
                    FieldTarget::FollowOrbit,
                    Row {
                        label: "Orbit framing",
                        value: if self.fixed_camera {
                            "Fixed camera"
                        } else {
                            "Follow center"
                        }
                        .into(),
                    },
                ),
            ],
            Tab::Universe => vec![(
                FieldTarget::UniverseSeed,
                Row {
                    label: "Universe seed",
                    value: format!("{:016x}", self.universe_seed),
                },
            )],
            Tab::Shape => Panel::Shape
                .fields(recipe.family)
                .iter()
                .copied()
                .map(recipe_row)
                .collect(),
            Tab::Light => Panel::Light
                .fields(recipe.family)
                .iter()
                .copied()
                .filter(|&field| {
                    field != Field::Dust
                        || recipe.family != Family::Elliptical
                        || recipe.generator_revision
                            >= pixshell_formation::ELLIPTICAL_STRUCTURE_REVISION
                })
                .map(recipe_row)
                .collect(),
            Tab::Motion => Panel::Motion
                .fields(recipe.family)
                .iter()
                .copied()
                .map(recipe_row)
                .collect(),
            Tab::Variants => BatchField::ALL
                .into_iter()
                .map(|field| {
                    (
                        FieldTarget::Batch(field),
                        Row {
                            label: field.label(),
                            value: field.display(project.batch),
                        },
                    )
                })
                .collect(),
        };
        if self.tab == Tab::Light {
            rows.push((
                FieldTarget::Exposure,
                Row {
                    label: "Preview exposure",
                    value: self.view.exposure.to_string(),
                },
            ));
        }
        if self.tab == Tab::Motion {
            rows.push((
                FieldTarget::Timeline,
                Row {
                    label: "Timeline time (seconds)",
                    value: format!("{:.2}", self.time),
                },
            ));
        }
        if self.tab == Tab::Library
            && recipe.generator_revision < pixshell_formation::GENERATOR_REVISION
        {
            rows.push((
                FieldTarget::GeneratorRevision,
                Row {
                    label: "Upgrade a copy",
                    value: format!(
                        "Revision {} → {}",
                        recipe.generator_revision,
                        pixshell_formation::GENERATOR_REVISION
                    ),
                },
            ));
        }
        rows
    }

    fn status(&mut self, placed: bool) -> Status {
        let Some(project) = &self.project else {
            return Status {
                notice: self.notice.clone(),
                ..Status::default()
            };
        };
        let rows: Vec<_> = self.fields().into_iter().map(|(_, row)| row).collect();
        self.page = self.page.min(rows.len().saturating_sub(1) / ROWS_PER_PAGE);
        let baking = self.baking.is_some() || self.scheduled != self.request;
        let notice = if !self.notice.is_empty() {
            self.notice.clone()
        } else if self.operation.is_some() {
            "Rendering baseline…".into()
        } else if baking {
            "Preparing formation…".into()
        } else if self.tab == Tab::Catalog {
            self.catalog
                .matches()
                .nth(self.catalog.index)
                .map_or_else(String::new, |entry| entry.description.into())
        } else {
            String::new()
        };
        Status {
            tab: self.tab,
            rows,
            page: self.page,
            name: project.pack.name.clone(),
            selection: format!(
                "{} · {} of {}",
                project.active().display_name(),
                project.selected + 1,
                project.pack.formations.len()
            ),
            notice,
            busy: self.operation.is_some(),
            dirty: project.dirty,
            placed,
            can_place: self
                .prepared
                .as_ref()
                .is_some_and(|item| item.request == self.request),
            can_undo_removal: project.has_removal(),
            angle: if self.custom_angle {
                "Custom angle"
            } else {
                ANGLES[self.angle].0
            },
            layer: self.layer.label(),
            bounds: self.bounds,
            playing: self.playing,
            time: format!("{:.1} / {:.1} s", self.time, self.duration()),
            editing: self.edit.as_ref().map(|edit| edit.info.clone()),
        }
    }

    fn channel_view(&self) -> View {
        let mut view = self.view;
        view.channels = self.layer.channels();
        view
    }

    fn current_preparation(&self) -> Option<&Prepared> {
        self.prepared
            .as_ref()
            .filter(|item| item.request == self.request)
    }

    pub(crate) fn recording(&self) -> Recording {
        Recording {
            preparation: self.current_preparation().cloned(),
            view: self.channel_view(),
            fixed_camera: self.fixed_camera,
            skeleton: self.layer == Layer::Skeleton,
            bounds: self.bounds,
            playing: self.playing,
            time: self.time,
            duration: self.duration(),
        }
    }

    pub(crate) fn preview(&self, rect: UiRect) -> Option<Preview<'_>> {
        self.current_preparation()?
            .preview(rect, self.channel_view(), self.fixed_camera, self.time)
    }

    pub(crate) fn draw_guides(&self, rect: UiRect, stars: &mut Vec<ProjectedStar>) {
        if let Some(prepared) = self.current_preparation() {
            let (view, _) = prepared.view(self.channel_view(), self.fixed_camera, self.time);
            prepared.draw_guides(
                rect,
                view,
                self.layer == Layer::Skeleton,
                self.bounds,
                stars,
            );
        }
    }
}

impl Prepared {
    fn view(&self, mut view: View, fixed_camera: bool, time: f64) -> (View, f32) {
        let recipe = self.model.recipe();
        let pose = recipe.motion.pose_at(time);
        view.azimuth_radians -= pose.rotation_radians;
        if fixed_camera {
            view.center_offset = pose
                .orbit_offset_light_years
                .map(|offset| offset / recipe.scale_light_years);
        }
        (view, pose.intensity)
    }

    fn preview(
        &self,
        rect: UiRect,
        view: View,
        fixed_camera: bool,
        time: f64,
    ) -> Option<Preview<'_>> {
        let [w, h] = [
            (rect.right - rect.left).max(0.0),
            (rect.bottom - rect.top).max(0.0),
        ];
        let (view, intensity) = self.view(view, fixed_camera, time);
        let (volume, revision) = self
            .isolated
            .as_deref()
            .map_or((self.composite.as_ref(), self.revision), |isolated| {
                (isolated, self.diagnostic_revision)
            });
        Some(Preview {
            revision,
            volume,
            projection: view.projection([rect.left + w * 0.5, rect.top + h * 0.5], h.min(w))?,
            bounds: [
                rect.left.max(0.0) as u32,
                rect.top.max(0.0) as u32,
                rect.right.round().max(0.0) as u32,
                rect.bottom.round().max(0.0) as u32,
            ],
            intensity,
            exposure: view.exposure,
        })
    }

    fn draw_guides(
        &self,
        rect: UiRect,
        view: View,
        skeleton: bool,
        bounds: bool,
        stars: &mut Vec<ProjectedStar>,
    ) {
        if !skeleton && !bounds {
            return;
        }
        let size = [
            (rect.right - rect.left).max(0.0) as u32,
            (rect.bottom - rect.top).max(0.0) as u32,
        ];
        let side = size[0].min(size[1]);
        let offset = [
            rect.left + (size[0] - side) as f32 * 0.5,
            rect.top + (size[1] - side) as f32 * 0.5,
        ];
        let mut point = |p, color| {
            if let Some(screen) = view.project(p, [side, side]) {
                let [x, y] = [offset[0] + screen[0], offset[1] + screen[1]];
                if x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom {
                    stars.push(ProjectedStar::gaussian([x, y], [0.68; 2], color));
                }
            }
        };
        formation_guides(&self.model, skeleton, bounds, &mut point);
    }
}

fn ready<T>(pending: &mut Option<mpsc::Receiver<Result<T, String>>>) -> Option<Result<T, String>> {
    let result = match pending.as_ref()?.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Disconnected) => {
            Err("Formation work stopped before completing.".into())
        }
        Err(mpsc::TryRecvError::Empty) => return None,
    };
    *pending = None;
    Some(result)
}

fn bounded(text: &str, low: f32, high: f32) -> Result<f32, String> {
    let value = scalar(text)?;
    if (low..=high).contains(&value) {
        Ok(value)
    } else {
        Err(format!("Enter a value between {low} and {high}."))
    }
}

fn bake(
    recipe: Recipe,
    layer: Layer,
    request: u64,
) -> Result<Prepared, Box<dyn std::error::Error>> {
    let model = Arc::new(compile(&recipe)?);
    let composite = Arc::new(Volume::build(&model, GRID)?);
    let isolated = (layer.channels() != Channels::Composite)
        .then(|| Volume::build_channel(&model, GRID, layer.channels()).map(Arc::new))
        .transpose()?;
    Ok(Prepared {
        model,
        composite,
        isolated,
        revision: render_revision(),
        diagnostic_revision: render_revision(),
        request,
    })
}

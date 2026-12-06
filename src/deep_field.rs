use std::ffi::OsString;
use std::io::Read;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use pixshell_formation::volume::{View, Volume};
use pixshell_formation::{DeepField, Recipe, compile};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::core::{PWSTR, w};

use crate::camera::Camera;
pub(crate) use crate::formation_projection::{FieldLayer, Placement, Preview, render_revision};
use crate::sky::universe_seed;

const PREVIEW_GRID: usize = 96;

pub(crate) fn opening_library() -> Result<Arc<DeepField>, String> {
    let asset = include_bytes!("../Assets/PixShell photographic deep field.deepfield.gz");
    let mut contents = Vec::new();
    flate2::read::GzDecoder::new(asset.as_slice())
        .take(pixshell_formation::format::MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut contents)
        .map_err(|error| format!("Could not decompress the opening Deep Field. {error}"))?;
    DeepField::from_bytes(&contents)
        .map(Arc::new)
        .map_err(|error| format!("Could not load the opening Deep Field. {error}"))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Import,
    Generate,
    Previous,
    Next,
    Export,
    Place,
    Remove,
}

#[derive(Default)]
pub(crate) struct Status {
    pub(crate) name: String,
    pub(crate) selected: String,
    pub(crate) index: usize,
    pub(crate) count: usize,
    pub(crate) notice: String,
    pub(crate) busy: bool,
    pub(crate) progress: &'static str,
    pub(crate) placed: bool,
}

#[derive(Clone)]
struct Selection {
    library: Arc<DeepField>,
    index: usize,
    volume: Option<Arc<Volume>>,
    path: Option<PathBuf>,
}

pub(crate) struct Recording {
    selected: Selection,
    revision: u64,
    elapsed: f64,
}

impl Recording {
    pub(crate) fn preview(
        &self,
        size: [u32; 2],
        panel_right: f32,
        elapsed: f64,
    ) -> Option<Preview<'_>> {
        self.selected
            .preview(size, panel_right, self.revision, self.elapsed + elapsed)
    }
}

impl Selection {
    fn new(library: Arc<DeepField>, index: usize, path: Option<PathBuf>) -> Result<Self, String> {
        let volume = library
            .formations
            .get(index)
            .map(|recipe| {
                let formation = compile(recipe).map_err(|error| error.to_string())?;
                Volume::build(&formation, PREVIEW_GRID)
                    .map(Arc::new)
                    .map_err(|error| error.to_string())
            })
            .transpose()?;
        Ok(Self {
            library,
            index,
            volume,
            path,
        })
    }
}

enum Completed {
    Selected(Selection),
    Imported(Selection),
    Exported(PathBuf),
}

struct Pending {
    receiver: mpsc::Receiver<Result<Completed, String>>,
    progress: &'static str,
}

#[derive(Default)]
pub(crate) struct Library {
    selected: Option<Selection>,
    pending: Option<Pending>,
    revision: u64,
    elapsed: f64,
    notice: String,
    placement: Option<Placement>,
    field_request: Option<Arc<DeepField>>,
}

impl Library {
    pub(crate) fn perform(&mut self, action: Action, hwnd: HWND, camera: &Camera) {
        if self.pending.is_some() {
            return;
        }
        self.notice.clear();
        let operation = match action {
            Action::Import | Action::Export => match choose_file(hwnd, action == Action::Export) {
                Ok(Some(path)) => Some(path),
                Ok(None) => return,
                Err(error) => {
                    self.notice = error;
                    return;
                }
            },
            _ => None,
        };
        match action {
            Action::Import => {
                let path = operation.expect("a chosen Deep Field file");
                self.start("Loading and validating the deep field…", move || {
                    let library = DeepField::load(&path).map_err(|error| error.to_string())?;
                    if library.formations.is_empty() {
                        return Err("This deep field has no formations to load.".into());
                    }
                    Selection::new(Arc::new(library), 0, Some(path)).map(Completed::Imported)
                });
            }
            Action::Generate => {
                let library = self
                    .selected
                    .as_ref()
                    .map(|value| Arc::clone(&value.library));
                self.start("Generating a spiral volume…", move || {
                    let (name, mut recipes) = library.map_or_else(
                        || ("My deep field".into(), Vec::new()),
                        |library| (library.name.clone(), library.formations.clone()),
                    );
                    let seed = universe_seed();
                    recipes.push(Recipe::spiral(format!("spiral-{seed:016x}"), seed));
                    let index = recipes.len() - 1;
                    let library =
                        DeepField::new(name, recipes).map_err(|error| error.to_string())?;
                    Selection::new(Arc::new(library), index, None).map(Completed::Selected)
                });
            }
            Action::Previous | Action::Next => {
                let Some(selection) = &self.selected else {
                    return;
                };
                let index = if action == Action::Previous {
                    selection.index.saturating_sub(1)
                } else {
                    selection.index + 1
                };
                if index == selection.index || index >= selection.library.formations.len() {
                    return;
                }
                let library = Arc::clone(&selection.library);
                let path = selection.path.clone();
                self.start("Preparing the formation volume…", move || {
                    Selection::new(library, index, path).map(Completed::Selected)
                });
            }
            Action::Export => {
                let Some(selection) = &self.selected else {
                    return;
                };
                let path = operation.expect("a chosen export location");
                let library = Arc::clone(&selection.library);
                self.start("Saving the deep field…", move || {
                    library.save(&path).map_err(|error| error.to_string())?;
                    Ok(Completed::Exported(path))
                });
            }
            Action::Place => {
                let Some(selection) = &self.selected else {
                    return;
                };
                let Some(volume) = &selection.volume else {
                    return;
                };
                let recipe = selection.library.formations[selection.index].clone();
                self.notice = format!("{} placed beside your route.", recipe.display_name());
                self.place(recipe, Arc::clone(volume), self.revision, camera);
            }
            Action::Remove => {
                self.placement = None;
                self.notice = "Returned to the default space catalog.".into();
            }
        }
    }

    pub(crate) fn place(
        &mut self,
        recipe: Recipe,
        volume: Arc<Volume>,
        revision: u64,
        camera: &Camera,
    ) {
        self.placement = Some(Placement::beside_route(recipe, volume, revision, camera));
    }

    pub(crate) fn discard_placement(&mut self) {
        self.placement = None;
    }

    pub(crate) fn has_placement(&self) -> bool {
        self.placement.is_some()
    }

    pub(crate) fn capture_placement(&self) -> Option<(Placement, f64)> {
        self.placement
            .as_ref()
            .map(|placement| (placement.clone(), placement.seconds))
    }

    pub(crate) fn take_field_request(&mut self) -> Option<Arc<DeepField>> {
        self.field_request.take()
    }

    fn start(
        &mut self,
        progress: &'static str,
        work: impl FnOnce() -> Result<Completed, String> + Send + 'static,
    ) {
        let (sender, receiver) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("Deep Field import and generation".into())
            .spawn(move || {
                let _ = sender.send(work());
            }) {
            Ok(_) => self.pending = Some(Pending { receiver, progress }),
            Err(error) => self.notice = error.to_string(),
        }
    }

    pub(crate) fn update(&mut self, seconds: f64, inspecting: bool) -> Status {
        if inspecting {
            self.elapsed += seconds;
        }
        if let Some(placement) = &mut self.placement {
            placement.seconds += seconds;
        }
        if let Some(pending) = &self.pending {
            let result = match pending.receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Formation preparation stopped.".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.pending = None;
                match result {
                    Ok(Completed::Imported(selection)) => {
                        self.field_request = Some(Arc::clone(&selection.library));
                        self.selected = Some(selection);
                        self.revision = render_revision();
                        self.elapsed = 0.0;
                    }
                    Ok(Completed::Selected(selection)) => {
                        self.selected = Some(selection);
                        self.revision = render_revision();
                        self.elapsed = 0.0;
                    }
                    Ok(Completed::Exported(path)) => {
                        if let Some(selection) = &mut self.selected {
                            selection.path = Some(path);
                        }
                        self.notice = "Deep field saved.".into();
                    }
                    Err(error) => self.notice = error,
                }
            }
        }
        let mut status = Status {
            busy: self.pending.is_some(),
            progress: self.pending.as_ref().map_or("", |pending| pending.progress),
            notice: self.notice.clone(),
            placed: self.placement.is_some(),
            ..Status::default()
        };
        if let Some(selection) = &self.selected {
            status.name.clone_from(&selection.library.name);
            status.index = selection.index;
            status.count = selection.library.formations.len();
            if let Some(recipe) = selection.library.formations.get(selection.index) {
                status.selected = recipe.display_name();
            }
        }
        status
    }

    pub(crate) fn preview(&self, size: [u32; 2], panel_right: f32) -> Option<Preview<'_>> {
        self.selected
            .as_ref()?
            .preview(size, panel_right, self.revision, self.elapsed)
    }

    pub(crate) fn recording(&self) -> Option<Recording> {
        let selected = self.selected.as_ref()?;
        selected.volume.as_ref()?;
        Some(Recording {
            selected: selected.clone(),
            revision: self.revision,
            elapsed: self.elapsed,
        })
    }

    pub(crate) fn placed_preview(
        &self,
        camera: &Camera,
        size: [u32; 2],
    ) -> Option<(Preview<'_>, f32)> {
        let placed = self.placement.as_ref()?;
        placed.project(camera, size, placed.seconds)
    }
}

impl Selection {
    fn preview(
        &self,
        [width, height]: [u32; 2],
        panel_right: f32,
        revision: u64,
        elapsed: f64,
    ) -> Option<Preview<'_>> {
        let volume = self.volume.as_ref()?;
        let recipe = &self.library.formations[self.index];
        let pose = recipe.motion.pose_at(elapsed);
        if width == 0 || height == 0 || pose.intensity <= 0.0 {
            return None;
        }
        let horizontal_space = (width as f32 - panel_right - 12.0).max(0.0);
        let edge = (height as f32 * 0.80).min(horizontal_space);
        let (center, extent) = if edge >= 160.0 {
            (
                [panel_right + horizontal_space * 0.5, height as f32 * 0.53],
                edge,
            )
        } else {
            (
                [width as f32 * 0.72, height as f32 * 0.53],
                height as f32 * 0.76,
            )
        };
        let view = View {
            azimuth_radians: -pose.rotation_radians,
            elevation_radians: 1.17,
            distance: 3.8,
            center_offset: pose
                .orbit_offset_light_years
                .map(|value| value / recipe.scale_light_years),
            exposure: 1.0,
            ..View::default()
        };
        let offset = extent * 0.62;
        let bounds = [
            (center[0] - offset).floor().max(0.0) as u32,
            (center[1] - offset).floor().max(0.0) as u32,
            (center[0] + offset).ceil().min(width as f32) as u32,
            (center[1] + offset).ceil().min(height as f32) as u32,
        ];
        Some(Preview {
            revision,
            volume,
            projection: view.projection(center, extent)?,
            bounds,
            intensity: pose.intensity,
            exposure: 1.0,
        })
    }
}

pub(crate) fn choose_file(hwnd: HWND, save: bool) -> Result<Option<PathBuf>, String> {
    choose_path(hwnd, save, FileKind::DeepField)
}

pub(crate) fn choose_baseline(hwnd: HWND) -> Result<Option<PathBuf>, String> {
    choose_path(hwnd, true, FileKind::Baseline)
}

pub(crate) fn choose_studio_input(hwnd: HWND) -> Result<Option<PathBuf>, String> {
    choose_path(hwnd, false, FileKind::Studio)
}

pub(crate) fn choose_plan(hwnd: HWND) -> Result<Option<PathBuf>, String> {
    choose_path(hwnd, false, FileKind::Plan)
}

#[derive(Clone, Copy)]
enum FileKind {
    DeepField,
    Baseline,
    Studio,
    Plan,
}

fn choose_path(hwnd: HWND, save: bool, kind: FileKind) -> Result<Option<PathBuf>, String> {
    let mut path = vec![0_u16; 32_768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: match kind {
            FileKind::Baseline => w!("Baseline folder name\0*\0"),
            FileKind::Studio => w!(
                "Formation files (*.deepfield, *.json)\0*.deepfield;*.json\0Deep field files\0*.deepfield\0Saved inspection\0*.json\0"
            ),
            FileKind::Plan => w!("Formation plans (*.json)\0*.json\0"),
            FileKind::DeepField => w!("Deep field files (*.deepfield)\0*.deepfield\0"),
        },
        nFilterIndex: 1,
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        lpstrDefExt: match kind {
            FileKind::Baseline => Default::default(),
            FileKind::Plan => w!("json"),
            FileKind::Studio | FileKind::DeepField => w!("deepfield"),
        },
        lpstrTitle: match kind {
            FileKind::Baseline => w!("Choose a new baseline folder name"),
            FileKind::Plan => w!("Open a formation plan"),
            FileKind::Studio | FileKind::DeepField => Default::default(),
        },
        Flags: OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST,
        ..Default::default()
    };
    let accepted = unsafe {
        if save {
            dialog.Flags |= OFN_OVERWRITEPROMPT;
            GetSaveFileNameW(&mut dialog)
        } else {
            dialog.Flags |= OFN_FILEMUSTEXIST;
            GetOpenFileNameW(&mut dialog)
        }
    };
    if accepted.as_bool() {
        let length = path
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(path.len());
        return Ok(Some(PathBuf::from(OsString::from_wide(&path[..length]))));
    }
    let extended = unsafe { CommDlgExtendedError() };
    if extended.0 == 0 {
        Ok(None)
    } else {
        Err(format!(
            "The formation file dialog failed (0x{:04x}).",
            extended.0
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_packaged_opening_field_loads_the_complete_photographic_library() {
        let field = opening_library().unwrap();
        assert_eq!(field.name, "PixShell resolved photographic deep field");
        assert_eq!(field.formations.len(), 32_768);
        assert!(
            field
                .formations
                .iter()
                .all(|recipe| recipe.generator_revision == 4)
        );
    }

    #[test]
    fn a_placed_formation_stays_in_world_space_and_can_be_removed() {
        let recipe = Recipe::spiral("flight-review", 71);
        let library = Arc::new(DeepField::new("Review", vec![recipe.clone()]).unwrap());
        let volume = Volume::build(&compile(&recipe).unwrap(), 24).unwrap();
        let mut deep_field = Library {
            selected: Some(Selection {
                library,
                index: 0,
                volume: Some(Arc::new(volume)),
                path: None,
            }),
            revision: 1,
            ..Library::default()
        };
        let mut camera = Camera::default();
        assert!(deep_field.placed_preview(&camera, [640, 480]).is_none());

        deep_field.perform(Action::Place, HWND::default(), &camera);
        let (preview, depth) = deep_field.placed_preview(&camera, [640, 480]).unwrap();
        assert!(depth > 300_000.0);
        assert!(preview.bounds[0] + preview.bounds[2] > 640);

        camera.look(std::f64::consts::PI, 0.0);
        assert!(deep_field.placed_preview(&camera, [640, 480]).is_none());
        deep_field.perform(Action::Remove, HWND::default(), &camera);
        assert!(!deep_field.update(0.0, false).placed);
    }

    #[test]
    fn stellar_placement_preserves_subsector_precision_far_from_the_origin() {
        let recipe = Recipe::star("distant-stellar-encounter", 8);
        let volume = Arc::new(Volume::build(&compile(&recipe).unwrap(), 24).unwrap());
        let mut library = Library::default();
        let mut camera = Camera::default();
        library.place(recipe.clone(), Arc::clone(&volume), 1, &camera);
        let (origin, origin_depth) = library.placed_preview(&camera, [1440, 900]).unwrap();
        let origin_bounds = origin.bounds;

        camera.step([1.0, 0.0, -0.8], [0.0; 3], 4.0e11, 1.0);
        camera.stop_motion();
        assert!(camera.region().0.iter().any(|region| region.abs() > 1000));
        library.place(recipe, volume, 2, &camera);
        let (distant, distant_depth) = library.placed_preview(&camera, [1440, 900]).unwrap();
        assert_eq!(distant.bounds, origin_bounds);
        assert_eq!(distant_depth, origin_depth);

        camera.step([0.0, 0.0, -1.0], [0.0; 3], 1.0, 0.1);
        assert!(library.placed_preview(&camera, [1440, 900]).is_none());
    }
}

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use pixshell_formation::volume::{Projection, View, Volume};
use pixshell_formation::{DeepField, Recipe, compile};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::core::{PWSTR, w};

use crate::astronomy::HALF_VERTICAL_FOV;
use crate::camera::{Camera, SECTOR_SIZE, dot};
use crate::encounter::Encounter;
use crate::render::{ProjectedStar, stabilize_compact_emitters};
use crate::sky::universe_seed;

const PREVIEW_GRID: usize = 96;

pub(crate) fn render_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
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

#[derive(Clone)]
pub(crate) struct Placement {
    sector: [i64; 3],
    anchor: [f64; 3],
    offset: [f64; 3],
    axes: [[f64; 3]; 3],
    recipe: Recipe,
    volume: Arc<Volume>,
    revision: u64,
    seconds: f64,
}

impl Placement {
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
        let radius = f64::from(recipe.scale_light_years);
        let view = camera.view();
        self.placement = Some(Placement::from_offset(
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
        ));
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
    choose_path(hwnd, save, false, false)
}

pub(crate) fn choose_baseline(hwnd: HWND) -> Result<Option<PathBuf>, String> {
    choose_path(hwnd, true, true, false)
}

pub(crate) fn choose_studio_input(hwnd: HWND) -> Result<Option<PathBuf>, String> {
    choose_path(hwnd, false, false, true)
}

fn choose_path(
    hwnd: HWND,
    save: bool,
    baseline: bool,
    inspection: bool,
) -> Result<Option<PathBuf>, String> {
    let mut path = vec![0_u16; 32_768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: hwnd,
        lpstrFilter: if baseline {
            w!("Baseline folder name\0*\0")
        } else if inspection {
            w!(
                "Formation files (*.deepfield, *.json)\0*.deepfield;*.json\0Deep field files\0*.deepfield\0Saved inspection\0*.json\0"
            )
        } else {
            w!("Deep field files (*.deepfield)\0*.deepfield\0")
        },
        nFilterIndex: 1,
        lpstrFile: PWSTR(path.as_mut_ptr()),
        nMaxFile: path.len() as u32,
        lpstrDefExt: if baseline {
            Default::default()
        } else {
            w!("deepfield")
        },
        lpstrTitle: if baseline {
            w!("Choose a new baseline folder name")
        } else {
            Default::default()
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
            "The deep field file dialog failed (0x{:04x}).",
            extended.0
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

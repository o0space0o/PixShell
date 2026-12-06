use std::f32::consts::{PI, TAU};

use windows::core::Result;

use crate::official::ReleaseStatus;
use crate::registry::ExecutionMode;
use crate::render::ProjectedStar;

#[path = "interface_capture.rs"]
mod interface_capture;
#[path = "interface_documents.rs"]
mod interface_documents;
#[path = "interface_font.rs"]
mod interface_font;
#[path = "interface_motion.rs"]
mod interface_motion;
#[path = "interface_navigation.rs"]
mod interface_navigation;
#[path = "interface_settings.rs"]
mod interface_settings;
#[path = "interface_studio.rs"]
mod interface_studio;

use interface_documents::document;

use interface_font::ParticleFont;
pub(crate) use interface_settings::{
    InterfaceScale, load_travel_optimization, save_travel_optimization,
};

const TEXT: [f32; 3] = [0.99, 0.97, 0.92];
const SECONDARY: [f32; 3] = [0.74, 0.76, 0.75];
const ACCENT: [f32; 3] = [0.98, 0.81, 0.59];
const BORDER: [f32; 3] = [0.28, 0.29, 0.28];
const GUIDE_STEP_TIME: f64 = 10.0;
const TRANSITION_TIME: f64 = 0.52;
const MENU_TRAVEL_TIME: f32 = 0.48;
const CAPTION: f32 = 51.0;
const LIVE_CAPTION: f32 = 62.0;
const LIVE_MIN_BODY: f32 = 100.0;
const CAPTION_BUTTON: f32 = 48.0;
const LIVE_RETURN_X: f32 = 148.0;
pub(crate) const MIN_WINDOW_DIP: [i32; 2] = [640, 480];
const MIN_LAYOUT_WIDTH: f32 = 480.0;
const MIN_LAYOUT_HEIGHT: f32 = 540.0;
pub(super) const PANEL_LEFT: f32 = 247.0;
const MENU_RADIUS: f32 = 86.0;
const MENU_PAGES: [(UiAction, &str); 7] = [
    (UiAction::Guide, "Guide"),
    (UiAction::Flight, "Travel"),
    (UiAction::OpenUniverse, "Universe"),
    (UiAction::OpenCapture, "Capture"),
    (UiAction::Controls, "Controls"),
    (UiAction::Display, "Display"),
    (UiAction::About, "About"),
];
const MENU_STEP: f32 = TAU / MENU_PAGES.len() as f32;
const SECTION_CENTER: [f32; 2] = [120.0, 398.0];
const SECTION_RADIUS: f32 = 57.0;
const SECTION_TRAVEL_TIME: f32 = 0.26;
const MOUSE_HELP: &str = "Hold the right mouse button over the space view and move the mouse to look around. Release it to stop steering. Steering takes over from the automated journey.";
const UNIVERSE_HELP: &str =
    "Explore a library in Deep field or build and refine formations in Formation studio.";
const CONTROLS_HELP: &str =
    "Open Keyboard to change shortcuts, or Mouse for steering instructions.";

fn dpi_scale(dpi: u32, preference: InterfaceScale) -> f32 {
    (dpi.max(1) as f32 / 96.0) * (f32::from(preference.percent()) / 100.0)
}

fn interface_scale(width: u32, height: u32, dpi: u32, preference: InterfaceScale) -> f32 {
    let scale = dpi_scale(dpi, preference);
    scale
        .min(width.max(1) as f32 / MIN_LAYOUT_WIDTH)
        .min(height.max(1) as f32 / MIN_LAYOUT_HEIGHT)
}

struct CaptionGeometry {
    width: f32,
    height: f32,
    scale: f32,
}

impl CaptionGeometry {
    fn new(width: u32, height: u32, dpi: u32, preference: InterfaceScale, live: bool) -> Self {
        let scale = if live {
            dpi_scale(dpi, preference)
                .min(width.max(1) as f32 / MIN_LAYOUT_WIDTH)
                .min(height.max(1) as f32 / (LIVE_CAPTION + LIVE_MIN_BODY))
        } else {
            interface_scale(width, height, dpi, preference)
        };
        Self {
            width: width as f32 / scale,
            height: if live { LIVE_CAPTION } else { CAPTION },
            scale,
        }
    }

    fn button(&self, from_right: u16) -> UiRect {
        UiRect::new(
            self.width - f32::from(from_right) * CAPTION_BUTTON,
            1.0,
            CAPTION_BUTTON,
            self.height - 2.0,
        )
    }

    fn live_return(&self) -> UiRect {
        let width = (self.width - 4.0 * CAPTION_BUTTON - LIVE_RETURN_X - 12.0).clamp(128.0, 176.0);
        UiRect::new(LIVE_RETURN_X, (self.height - 42.0) * 0.5, width, 42.0)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CaptionHit {
    Client,
    Drag,
    Maximize,
}

pub(crate) fn caption_hit_after_resize(
    width: u32,
    height: u32,
    dpi: u32,
    preference: InterfaceScale,
    live: bool,
    point: [f32; 2],
) -> CaptionHit {
    let caption = CaptionGeometry::new(width, height, dpi, preference, live);
    let point = point.map(|axis| axis / caption.scale);
    if caption.button(2).contains(point) {
        CaptionHit::Maximize
    } else if UiRect::new(
        0.0,
        0.0,
        caption.width - 4.0 * CAPTION_BUTTON,
        caption.height,
    )
    .contains(point)
        && !(live && caption.live_return().contains(point))
    {
        CaptionHit::Drag
    } else {
        CaptionHit::Client
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum UiLink {
    Documentation,
    Website,
    Community,
    Github,
    Store,
    Privacy,
    Terms,
    License,
}

impl UiLink {
    const PROJECT: [Self; 5] = [
        Self::Documentation,
        Self::Website,
        Self::Community,
        Self::Github,
        Self::Store,
    ];
    const POLICIES: [Self; 3] = [Self::Privacy, Self::Terms, Self::License];

    fn label(self) -> &'static str {
        match self {
            Self::Documentation => "Documentation",
            Self::Website => "Live PixShell",
            Self::Community => "Community",
            Self::Github => "Project on GitHub",
            Self::Store => "Microsoft Store",
            Self::Privacy => "Privacy",
            Self::Terms => "Terms",
            Self::License => "License",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum UiAction {
    Minimize,
    ToggleMaximize,
    Close,
    ToggleControls,
    ToggleMenu,
    Flight,
    OpenNavigation,
    OpenCapture,
    OpenUniverse,
    OpenDeepField,
    OpenStudio,
    BackToFlight,
    BackToUniverse,
    ToggleSection,
    DeepField(crate::deep_field::Action),
    Capture(crate::capture::Action),
    FormationStudio(crate::formation_studio::Action),
    Guide,
    Controls,
    Keyboard,
    Mouse,
    Display,
    About,
    ToggleJourney,
    Slower,
    Faster,
    CycleRoute,
    CycleCameraAngle,
    SetTravelOptimization(u8),
    Reset,
    ReplayGuide,
    PauseGuide,
    PreviousGuide,
    NextGuide,
    SkipGuide,
    PreviousBindings,
    NextBindings,
    CycleInterfaceScale,
    Rebind(usize),
    ResetBindings,
    Open(UiLink),
    Back,
    BackToControls,
    PreviousDocument,
    NextDocument,
    ReturnNative,
    OpenWebPolicies,
    OpenWebsiteInBrowser,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum UiCommand {
    Minimize,
    ToggleMaximize,
    Close,
    ToggleControls,
    ToggleJourney,
    DeepField(crate::deep_field::Action),
    Capture(crate::capture::Action),
    FormationStudio(crate::formation_studio::Action),
    Slower,
    Faster,
    CycleRoute,
    CycleCameraAngle,
    SetTravelOptimization(u8),
    Reset,
    Rebind(usize),
    ResetBindings,
    CycleInterfaceScale,
    OpenLive,
    OpenCommunity,
    OpenGithub,
    OpenStore,
    ReturnNative,
    OpenWebPolicies,
    OpenWebsiteInBrowser,
}

#[derive(Clone, Default)]
pub(crate) struct UiDocument {
    pub(crate) title: String,
    pub(crate) lines: Vec<String>,
    pub(crate) web_policies: bool,
}

#[derive(Default)]
pub(crate) struct UiStatus {
    pub(crate) journey_active: bool,
    pub(crate) speed_label: String,
    pub(crate) travel_optimization: u8,
    pub(crate) travel_optimization_preview: Option<u8>,
    pub(crate) travel_coordinate_limit: bool,
    pub(crate) travel_settings_notice: Option<&'static str>,
    pub(crate) route_label: String,
    pub(crate) camera_angle_label: String,
    pub(crate) field_seed: Option<String>,
    pub(crate) maximized: bool,
    pub(crate) bindings: Vec<(String, String)>,
    pub(crate) rebind: Option<usize>,
    pub(crate) notice: Option<String>,
    pub(crate) deep_field: crate::deep_field::Status,
    pub(crate) deep_field_action: Option<crate::deep_field::Action>,
    pub(crate) capture: crate::capture::Status,
    pub(crate) capture_action: Option<crate::capture::Action>,
    pub(crate) studio: crate::formation_studio::Status,
    pub(crate) studio_action: Option<crate::formation_studio::Action>,
    pub(crate) field_label: Option<String>,
    pub(crate) live: bool,
    pub(crate) live_failed: bool,
    pub(crate) live_controls_ready: bool,
    pub(crate) live_owns_caption: bool,
    pub(crate) interface_scale: InterfaceScale,
    pub(crate) renderer: Option<ExecutionMode>,
    pub(crate) release: ReleaseStatus,
}

fn deep_field_summary(status: &crate::deep_field::Status) -> String {
    match status.count {
        0 if status.name.is_empty() => "Open a deep field or generate a spiral.".into(),
        0 => format!("{} · Empty library", status.name),
        count => format!("{} · {} of {count}", status.name, status.index + 1),
    }
}

fn deep_field_notice(status: &crate::deep_field::Status) -> String {
    if status.busy {
        status.progress.into()
    } else if status.notice.is_empty() {
        status.selected.clone()
    } else {
        status.notice.clone()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct UiRect {
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) right: f32,
    pub(crate) bottom: f32,
}

impl UiRect {
    fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        }
    }

    fn scaled(self, scale: f32) -> Self {
        Self::new(
            self.left * scale,
            self.top * scale,
            self.width() * scale,
            self.height() * scale,
        )
    }

    pub(crate) fn contains(self, [x, y]: [f32; 2]) -> bool {
        self.left <= x && x < self.right && self.top <= y && y < self.bottom
    }

    fn width(self) -> f32 {
        self.right - self.left
    }
    fn height(self) -> f32 {
        self.bottom - self.top
    }
    fn center(self) -> [f32; 2] {
        [
            self.left + self.width() * 0.5,
            self.top + self.height() * 0.5,
        ]
    }
}

#[derive(Clone, Debug)]
pub(crate) struct UiControl {
    pub(crate) action: UiAction,
    pub(crate) label: String,
    pub(crate) rect: UiRect,
    design: ControlDesign,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ControlDesign {
    Caption,
    CaptionRail,
    Radial,
    SecondaryRadial,
    SecondaryAnchor,
    Rail,
    OptimizationStep,
    Button,
    Primary,
    Binding,
    Link,
}

pub(crate) struct UiLayout {
    pub(crate) controls: Vec<UiControl>,
    moving_controls: Vec<UiControl>,
    view: View,
    pub(crate) description: String,
    pub(crate) live_bounds: Option<UiRect>,
    pub(crate) live: bool,
    pub(crate) web_caption: bool,
    pub(crate) interface_scale: InterfaceScale,
    physical_size: [u32; 2],
    dpi: u32,
    scale: f32,
    caption_scale: f32,
    extent: [f32; 2],
    caption: UiRect,
    panel: Option<UiRect>,
    panel_interactive: bool,
    dial: [f32; 2],
    dial_visible: bool,
    section_visible: bool,
    section_expanded: bool,
    studio: Option<interface_studio::Layout>,
    visible_rows: usize,
    document_lines: Vec<String>,
    guide_text: Option<GuideText>,
    display: Option<DisplayInfo>,
}

impl UiLayout {
    pub(crate) fn deep_field_panel(&self) -> Option<UiRect> {
        (self.view.page == Page::DeepField)
            .then_some(self.panel)
            .flatten()
    }

    pub(crate) fn formation_studio_viewport(&self) -> Option<UiRect> {
        if self.live {
            return None;
        }
        self.studio
            .as_ref()
            .map(|studio| studio.viewport.scaled(self.scale))
    }

    pub(crate) fn is_formation_studio(&self) -> bool {
        self.studio.is_some()
    }
}

struct DisplayInfo {
    frame: String,
    window_minimum: String,
    windows_scale: String,
    renderer: &'static str,
    limited_by_window: bool,
}

struct AboutGroup {
    heading: &'static str,
    links: &'static [UiLink],
    left: f32,
    top: f32,
    width: f32,
}

fn about_groups(inner: f32) -> [AboutGroup; 2] {
    let wide = inner >= 306.0;
    let width = if wide { (inner - 7.0) * 0.5 } else { inner };
    [
        AboutGroup {
            heading: "Project",
            links: &UiLink::PROJECT,
            left: 0.0,
            top: 101.0,
            width,
        },
        AboutGroup {
            heading: "Policies",
            links: &UiLink::POLICIES,
            left: if wide { width + 7.0 } else { 0.0 },
            top: if wide { 101.0 } else { 296.0 },
            width,
        },
    ]
}

impl UiLayout {
    pub(crate) fn action_at(&self, point: [f32; 2]) -> Option<UiAction> {
        self.controls
            .iter()
            .rev()
            .find(|control| control.rect.contains(point))
            .map(|control| control.action)
    }

    pub(crate) fn travel_optimization_at(&self, x: f32) -> Option<UiAction> {
        self.controls
            .iter()
            .filter(|control| control.design == ControlDesign::OptimizationStep)
            .min_by(|first, second| {
                (first.rect.center()[0] - x)
                    .abs()
                    .total_cmp(&(second.rect.center()[0] - x).abs())
            })
            .map(|control| control.action)
    }

    pub(crate) fn matches_geometry(&self, size: [u32; 2], dpi: u32) -> bool {
        self.physical_size == size && self.dpi == dpi
    }

    pub(crate) fn caption_hit(&self, point: [f32; 2]) -> CaptionHit {
        if self.caption.contains(point) {
            match self.action_at(point) {
                Some(UiAction::ToggleMaximize) => CaptionHit::Maximize,
                None => CaptionHit::Drag,
                _ => CaptionHit::Client,
            }
        } else {
            CaptionHit::Client
        }
    }

    pub(crate) fn contains_panel(&self, point: [f32; 2]) -> bool {
        self.caption.contains(point)
            || (self.panel_interactive && self.panel.is_some_and(|panel| panel.contains(point)))
            || self.action_at(point).is_some()
    }

    fn change(
        &mut self,
        action: UiAction,
        label: impl Into<String>,
        rect: UiRect,
        design: ControlDesign,
    ) {
        let scale = self.control_scale(design);
        self.controls.push(UiControl {
            action,
            label: label.into(),
            rect: rect.scaled(scale),
            design,
        });
    }

    fn control_scale(&self, design: ControlDesign) -> f32 {
        if matches!(design, ControlDesign::Caption | ControlDesign::CaptionRail) {
            self.caption_scale
        } else {
            self.scale
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Flight,
    Navigation,
    Capture,
    Universe,
    DeepField,
    FormationStudio,
    Guide,
    Controls,
    Keyboard,
    Mouse,
    Display,
    About,
    Document(UiLink),
}

impl Page {
    const fn action(self) -> UiAction {
        match self {
            Self::Flight | Self::Navigation => UiAction::Flight,
            Self::Capture => UiAction::OpenCapture,
            Self::Universe | Self::DeepField | Self::FormationStudio => UiAction::OpenUniverse,
            Self::Guide => UiAction::Guide,
            Self::Controls | Self::Keyboard | Self::Mouse => UiAction::Controls,
            Self::Display => UiAction::Display,
            Self::About | Self::Document(_) => UiAction::About,
        }
    }

    const fn section(self) -> Option<SecondarySection> {
        match self {
            Self::Universe | Self::DeepField | Self::FormationStudio => {
                Some(SecondarySection::Universe)
            }
            Self::Controls | Self::Keyboard | Self::Mouse => Some(SecondarySection::Controls),
            _ => None,
        }
    }

    const fn section_child(self) -> Option<UiAction> {
        match self {
            Self::DeepField => Some(UiAction::OpenDeepField),
            Self::FormationStudio => Some(UiAction::OpenStudio),
            Self::Keyboard => Some(UiAction::Keyboard),
            Self::Mouse => Some(UiAction::Mouse),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SecondarySection {
    Universe,
    Controls,
}

impl SecondarySection {
    const fn name(self) -> &'static str {
        match self {
            Self::Universe => "Universe",
            Self::Controls => "Controls",
        }
    }

    const fn entries(self) -> [(UiAction, &'static str); 2] {
        match self {
            Self::Universe => [
                (UiAction::OpenDeepField, "Deep field"),
                (UiAction::OpenStudio, "Formation studio"),
            ],
            Self::Controls => [(UiAction::Keyboard, "Keyboard"), (UiAction::Mouse, "Mouse")],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct View {
    page: Page,
    index: usize,
}

impl View {
    const fn new(page: Page, index: usize) -> Self {
        Self { page, index }
    }
}

struct GuideStep {
    title: &'static str,
    body: &'static str,
    highlight: Option<UiAction>,
}

struct GuideText {
    title: Vec<String>,
    body: Vec<String>,
}

impl GuideText {
    fn body_top(&self) -> f32 {
        56.0 + self.title.len() as f32 * 31.0
    }

    fn height(&self) -> f32 {
        (self.body_top() + self.body.len() as f32 * 22.0 + 78.0).max(312.0)
    }
}

const GUIDE: &[GuideStep] = &[
    GuideStep {
        title: "Travel through deep space",
        body: "The journey curves through newly generated regions. The guide loops while it is open. Pause it or step through the tour at your own pace.",
        highlight: None,
    },
    GuideStep {
        title: "Take the controls",
        body: "Use W and S to move forward or back, and A and D to move sideways. Steering or moving takes over from the automated journey.",
        highlight: Some(UiAction::Flight),
    },
    GuideStep {
        title: "Explore at your pace",
        body: "Open Travel to start or stop the journey. Open Navigation to adjust speed, route style, and camera angle. Return home resets your view.",
        highlight: Some(UiAction::Flight),
    },
    GuideStep {
        title: "Look in any direction",
        body: "Use the arrows or hold the right mouse button and move the mouse to look around. Q and E change height. Z and C roll the view.",
        highlight: Some(UiAction::Flight),
    },
    GuideStep {
        title: "Travel between galaxies",
        body: "Hold Shift while moving to boost. Hold Ctrl for long-range cruise. Combine them for the fastest manual travel. J toggles the journey.",
        highlight: Some(UiAction::Flight),
    },
    GuideStep {
        title: "Read the deep field",
        body: "New regions form as you travel. From Universe, open Deep field to import a library of formations or generate a new field.",
        highlight: Some(UiAction::OpenUniverse),
    },
    GuideStep {
        title: "Inspect a formation",
        body: "Open Universe, then Formation studio. Choose Catalog to browse formation types or load the first 40. Travel pauses while you work.",
        highlight: Some(UiAction::OpenUniverse),
    },
    GuideStep {
        title: "Save a screenshot",
        body: "Open Capture and choose whether to include controls. Select Screenshot, or press Ctrl+F8 to open the screenshot dialog.",
        highlight: Some(UiAction::OpenCapture),
    },
    GuideStep {
        title: "Export a journey video",
        body: "Set duration and quality in Capture. Select Export MP4, or press Ctrl+F9 from the view you want to capture. Return to Capture to check progress or cancel.",
        highlight: Some(UiAction::OpenCapture),
    },
    GuideStep {
        title: "Make the controls yours",
        body: "Open Controls, then Keyboard, to change shortcuts. Select a command and press its new key. The Mouse page explains how to steer.",
        highlight: Some(UiAction::Controls),
    },
    GuideStep {
        title: "Arrange your view",
        body: "Open Display for the physical frame, minimum window size, and interface scale. Drag the title bar to move the window, or drag an edge to resize it.",
        highlight: Some(UiAction::Display),
    },
    GuideStep {
        title: "Watch without controls",
        body: "Use the particle button beside Minimize to hide the menus and guide, or show them again. The journey keeps going while you watch.",
        highlight: Some(UiAction::ToggleControls),
    },
    GuideStep {
        title: "Read the documentation",
        body: "About opens documentation for the camera, render modes, shortcuts, and accessibility. You can also read Privacy, Terms, and License there.",
        highlight: Some(UiAction::About),
    },
    GuideStep {
        title: "Choose a renderer",
        body: "Display shows the active renderer. PixShell starts in Direct3D 11 mode by default. Launch with --mode cpu to select software rendering.",
        highlight: Some(UiAction::Display),
    },
    GuideStep {
        title: "Continue the journey",
        body: "About shows the web edition's release status. Live PixShell opens in this window. Select Return to PixShell to resume travel here.",
        highlight: Some(UiAction::About),
    },
];

#[derive(Clone, Copy)]
struct Transition {
    target: View,
    openness: f32,
    collapsing: bool,
    after: AfterCollapse,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AfterCollapse {
    ShowView,
    RestartGuide,
    Command(UiCommand),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LiveMenu {
    Native,
    Collapsing,
    Covered,
}

pub(crate) struct Interface {
    font: ParticleFont,
    view: View,
    document: Option<UiDocument>,
    transition: Option<Transition>,
    expanded: bool,
    opening: f32,
    section_expanded: [bool; 2],
    visible_section: Option<SecondarySection>,
    section_opening: f32,
    motion_enabled: bool,
    live_menu: LiveMenu,
    ready_command: Option<UiCommand>,
    pointer: Option<[f32; 2]>,
    focused: Option<UiAction>,
    guide_step: usize,
    guide_clock_step: usize,
    guide_seconds: f64,
    guide_playing: bool,
    binding_start: usize,
    binding_rows: usize,
    binding_last_start: usize,
    document_last_page: usize,
    studio_edit_return: Option<usize>,
    capture_return_focus: Option<crate::capture::Action>,
}

impl Interface {
    pub(crate) fn inspecting_deep_field(&self) -> bool {
        self.expanded && self.view.page == Page::DeepField
    }

    pub(crate) fn inspecting_formation_studio(&self) -> bool {
        self.expanded
            && self.live_menu == LiveMenu::Native
            && self.view.page == Page::FormationStudio
    }

    pub(crate) fn new() -> Self {
        Self {
            font: ParticleFont::default(),
            view: View::new(Page::Guide, 0),
            document: None,
            transition: None,
            expanded: true,
            opening: 1.0,
            section_expanded: [true; 2],
            visible_section: None,
            section_opening: 0.0,
            motion_enabled: true,
            live_menu: LiveMenu::Native,
            ready_command: None,
            pointer: None,
            focused: None,
            guide_step: 0,
            guide_clock_step: 0,
            guide_seconds: 0.0,
            guide_playing: true,
            binding_start: 0,
            binding_rows: 6,
            binding_last_start: 0,
            document_last_page: 0,
            studio_edit_return: None,
            capture_return_focus: None,
        }
    }

    pub(crate) fn tick(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.2);
        let visible = self.expanded && self.live_menu == LiveMenu::Native;
        if self.motion_enabled {
            let direction = if visible { 1.0 } else { -1.0 };
            self.opening =
                (self.opening + direction * dt as f32 / MENU_TRAVEL_TIME).clamp(0.0, 1.0);
        } else {
            self.opening = if visible { 1.0 } else { 0.0 };
        }
        if let Some(mut transition) = self.transition.take() {
            let progress = (dt / (TRANSITION_TIME * 0.5)) as f32;
            if transition.collapsing && progress >= transition.openness {
                self.present(transition.target, transition.after);
                transition.openness = (progress - transition.openness).min(1.0);
                transition.collapsing = false;
            } else if transition.collapsing {
                transition.openness -= progress;
            } else {
                transition.openness = (transition.openness + progress).min(1.0);
            }
            self.transition =
                (transition.collapsing || transition.openness < 1.0).then_some(transition);
        }
        if self.live_menu == LiveMenu::Collapsing && self.opening == 0.0 {
            self.live_menu = LiveMenu::Covered;
            self.ready_command = Some(UiCommand::OpenLive);
            self.transition = None;
        }
        self.update_section(dt as f32);
        if self.view.page == Page::Guide
            && visible
            && self.guide_playing
            && self.transition.is_none()
        {
            self.guide_seconds += dt;
            if self.guide_seconds >= GUIDE_STEP_TIME {
                let next = (self.guide_step + 1) % GUIDE.len();
                self.set_guide_step(next);
            }
        }
    }

    pub(crate) fn set_motion_enabled(&mut self, enabled: bool) {
        self.motion_enabled = enabled;
        if !enabled {
            if let Some(transition) = self.transition.take()
                && transition.collapsing
            {
                self.present(transition.target, transition.after);
            }
            if self.live_menu == LiveMenu::Collapsing {
                self.live_menu = LiveMenu::Covered;
                self.ready_command = Some(UiCommand::OpenLive);
            }
            self.opening = if self.expanded && self.live_menu == LiveMenu::Native {
                1.0
            } else {
                0.0
            };
            self.update_section(0.0);
        }
    }

    fn update_section(&mut self, dt: f32) {
        let target = self.view.page.section().filter(|section| {
            self.expanded
                && self.live_menu == LiveMenu::Native
                && self.section_expanded[*section as usize]
        });
        if !self.motion_enabled {
            self.visible_section = target;
            self.section_opening = if target.is_some() { 1.0 } else { 0.0 };
            return;
        }

        let delta = dt / SECTION_TRAVEL_TIME;
        if self.visible_section != target && self.section_opening > 0.0 {
            self.section_opening = (self.section_opening - delta).max(0.0);
            return;
        }
        self.visible_section = target;
        if target.is_some() {
            self.section_opening = (self.section_opening + delta).min(1.0);
        }
    }

    fn section_items_available(&self) -> bool {
        self.view.page.section().is_some_and(|section| {
            self.visible_section == Some(section)
                && self.section_expanded[section as usize]
                && self.section_opening == 1.0
        })
    }

    pub(crate) fn take_command(&mut self) -> Option<UiCommand> {
        self.ready_command.take()
    }

    pub(crate) fn return_from_live(&mut self) {
        self.live_menu = LiveMenu::Native;
        self.opening = if self.motion_enabled || !self.expanded {
            0.0
        } else {
            1.0
        };
        self.focused = Some(UiAction::ToggleControls);
    }

    pub(crate) fn set_pointer(&mut self, pointer: Option<[f32; 2]>) {
        self.pointer = pointer;
    }

    pub(crate) fn focus_next(&mut self, layout: &UiLayout, reverse: bool) {
        let count = layout.controls.len();
        if count == 0 {
            return;
        }
        let current = layout
            .controls
            .iter()
            .position(|control| Some(control.action) == self.focused);
        let current = current.unwrap_or(if reverse { 0 } else { count - 1 });
        self.focused = (1..=count)
            .map(|offset| {
                let index = if reverse {
                    (current + count - offset) % count
                } else {
                    (current + offset) % count
                };
                &layout.controls[index]
            })
            .find(|control| self.control_is_available(layout, control))
            .map(|control| control.action);
    }

    pub(crate) fn focused_action(&self, layout: &UiLayout) -> Option<UiAction> {
        self.focused
            .filter(|&action| self.action_is_available(layout, action))
    }

    pub(crate) fn set_focus(&mut self, action: Option<UiAction>) {
        self.focused = action;
    }

    pub(crate) fn focus_control(&mut self, layout: &UiLayout, action: Option<UiAction>) {
        self.set_focus(action.filter(|&action| self.action_is_available(layout, action)));
    }

    pub(crate) fn action_is_available(&self, layout: &UiLayout, action: UiAction) -> bool {
        layout
            .controls
            .iter()
            .any(|control| control.action == action && self.control_is_available(layout, control))
    }

    fn control_is_available(&self, layout: &UiLayout, control: &UiControl) -> bool {
        let menu_visible =
            self.expanded && self.opening == 1.0 && self.live_menu == LiveMenu::Native;
        match control.design {
            ControlDesign::Caption | ControlDesign::CaptionRail | ControlDesign::Rail => true,
            ControlDesign::Radial
            | ControlDesign::SecondaryRadial
            | ControlDesign::SecondaryAnchor => menu_visible,
            _ => menu_visible && self.transition.is_none() && layout.view == self.view,
        }
    }

    pub(crate) fn activate(&mut self, action: UiAction) -> Option<UiCommand> {
        match action {
            UiAction::Minimize => return Some(UiCommand::Minimize),
            UiAction::ToggleMaximize => return Some(UiCommand::ToggleMaximize),
            UiAction::Close => return Some(UiCommand::Close),
            UiAction::ToggleControls => return Some(UiCommand::ToggleControls),
            UiAction::ToggleMenu => {
                self.live_menu = LiveMenu::Native;
                self.expanded = !self.expanded;
                if self.ready_command == Some(UiCommand::OpenLive) {
                    self.ready_command = None;
                }
                if let Some(transition) = &mut self.transition
                    && matches!(transition.after, AfterCollapse::Command(_))
                {
                    transition.after = AfterCollapse::ShowView;
                }
            }
            UiAction::Flight | UiAction::BackToFlight => self.navigate(Page::Flight),
            UiAction::OpenNavigation => self.navigate(Page::Navigation),
            UiAction::OpenCapture => self.navigate(Page::Capture),
            UiAction::OpenUniverse | UiAction::BackToUniverse => self.navigate(Page::Universe),
            UiAction::OpenDeepField => self.navigate(Page::DeepField),
            UiAction::OpenStudio => self.navigate(Page::FormationStudio),
            UiAction::ToggleSection => {
                if let Some(section) = self.view.page.section() {
                    self.section_expanded[section as usize] =
                        !self.section_expanded[section as usize];
                    self.update_section(0.0);
                }
            }
            UiAction::DeepField(crate::deep_field::Action::Place) => {
                self.stage(
                    View::new(Page::Flight, 0),
                    AfterCollapse::Command(UiCommand::DeepField(crate::deep_field::Action::Place)),
                );
            }
            UiAction::DeepField(action) => return Some(UiCommand::DeepField(action)),
            UiAction::Capture(action) => return Some(UiCommand::Capture(action)),
            UiAction::FormationStudio(
                action @ (crate::formation_studio::Action::Place
                | crate::formation_studio::Action::UseField),
            ) => {
                self.stage(
                    View::new(Page::Flight, 0),
                    AfterCollapse::Command(UiCommand::FormationStudio(action)),
                );
            }
            UiAction::FormationStudio(crate::formation_studio::Action::Edit(index)) => {
                self.studio_edit_return = Some(index);
                return Some(UiCommand::FormationStudio(
                    crate::formation_studio::Action::Edit(index),
                ));
            }
            UiAction::FormationStudio(
                action @ (crate::formation_studio::Action::Tab(_)
                | crate::formation_studio::Action::PageBack
                | crate::formation_studio::Action::PageNext),
            ) => {
                self.stage(
                    self.view,
                    AfterCollapse::Command(UiCommand::FormationStudio(action)),
                );
            }
            UiAction::FormationStudio(action) => return Some(UiCommand::FormationStudio(action)),
            UiAction::Guide => self.navigate(Page::Guide),
            UiAction::Controls | UiAction::BackToControls => self.navigate(Page::Controls),
            UiAction::Keyboard => self.navigate(Page::Keyboard),
            UiAction::Mouse => self.navigate(Page::Mouse),
            UiAction::Display => self.navigate(Page::Display),
            UiAction::About | UiAction::Back => self.navigate(Page::About),
            UiAction::ToggleJourney => return Some(UiCommand::ToggleJourney),
            UiAction::Slower => return Some(UiCommand::Slower),
            UiAction::Faster => return Some(UiCommand::Faster),
            UiAction::SetTravelOptimization(level) => {
                return Some(UiCommand::SetTravelOptimization(level));
            }
            UiAction::CycleRoute => return Some(UiCommand::CycleRoute),
            UiAction::CycleCameraAngle => return Some(UiCommand::CycleCameraAngle),
            UiAction::Reset => return Some(UiCommand::Reset),
            UiAction::ReplayGuide => {
                self.guide_step = 0;
                self.guide_playing = true;
                self.stage(View::new(Page::Guide, 0), AfterCollapse::RestartGuide);
            }
            UiAction::PauseGuide => {
                self.guide_playing = !self.guide_playing;
                if self.guide_playing && self.guide_seconds >= GUIDE_STEP_TIME {
                    self.guide_seconds = 0.0;
                }
            }
            UiAction::PreviousGuide => {
                self.set_guide_step((self.guide_step + GUIDE.len() - 1) % GUIDE.len())
            }
            UiAction::NextGuide => self.set_guide_step((self.guide_step + 1) % GUIDE.len()),
            UiAction::SkipGuide => {
                self.guide_playing = false;
                self.navigate(Page::Flight);
            }
            UiAction::PreviousBindings => {
                self.binding_start = self.binding_start.saturating_sub(self.binding_rows);
                self.navigate(Page::Keyboard);
            }
            UiAction::NextBindings => {
                self.binding_start = self
                    .binding_start
                    .saturating_add(self.binding_rows)
                    .min(self.binding_last_start);
                self.navigate(Page::Keyboard);
            }
            UiAction::Rebind(index) => return Some(UiCommand::Rebind(index)),
            UiAction::ResetBindings => return Some(UiCommand::ResetBindings),
            UiAction::CycleInterfaceScale => return Some(UiCommand::CycleInterfaceScale),
            UiAction::Open(UiLink::Website) => {
                self.live_menu = LiveMenu::Collapsing;
                self.ready_command = None;
                if let Some(transition) = &mut self.transition {
                    transition.after = AfterCollapse::ShowView;
                }
            }
            UiAction::Open(UiLink::Community) => self.open_external(UiCommand::OpenCommunity),
            UiAction::Open(UiLink::Github) => self.open_external(UiCommand::OpenGithub),
            UiAction::Open(UiLink::Store) => self.open_external(UiCommand::OpenStore),
            UiAction::Open(link) => {
                self.stage(View::new(Page::Document(link), 0), AfterCollapse::ShowView);
            }
            UiAction::PreviousDocument => self.step_document(false),
            UiAction::NextDocument => self.step_document(true),
            UiAction::ReturnNative => return Some(UiCommand::ReturnNative),
            UiAction::OpenWebPolicies => self.open_external(UiCommand::OpenWebPolicies),
            UiAction::OpenWebsiteInBrowser => return Some(UiCommand::OpenWebsiteInBrowser),
        }
        None
    }

    fn navigate(&mut self, target: Page) {
        let index = match target {
            Page::Guide => self.guide_step,
            Page::Keyboard => self.binding_start,
            _ => 0,
        };
        self.stage(View::new(target, index), AfterCollapse::ShowView);
    }

    fn set_guide_step(&mut self, index: usize) {
        self.guide_step = index;
        self.navigate(Page::Guide);
    }

    fn step_document(&mut self, forward: bool) {
        let view = self
            .transition
            .map_or(self.view, |transition| transition.target);
        if matches!(view.page, Page::Document(_)) {
            let index = if forward {
                view.index.saturating_add(1).min(self.document_last_page)
            } else {
                view.index.saturating_sub(1)
            };
            self.stage(View::new(view.page, index), AfterCollapse::ShowView);
        }
    }

    fn open_external(&mut self, command: UiCommand) {
        self.stage(self.view, AfterCollapse::Command(command));
    }

    fn stage(&mut self, target: View, after: AfterCollapse) {
        self.live_menu = LiveMenu::Native;
        self.ready_command = None;
        self.expanded = true;
        if !self.motion_enabled || self.opening == 0.0 {
            self.transition = None;
            self.present(target, after);
            return;
        }
        let change = target != self.view || after != AfterCollapse::ShowView;
        if let Some(transition) = &mut self.transition {
            if transition.target != target
                || transition.collapsing != change
                || (change && transition.after != after)
            {
                transition.target = target;
                transition.collapsing = change;
                transition.after = after;
            }
        } else if change {
            self.transition = Some(Transition {
                target,
                openness: 1.0,
                collapsing: true,
                after,
            });
        }
    }

    fn present(&mut self, target: View, after: AfterCollapse) {
        if self.view.page != target.page {
            self.focused = match (self.view.page, target.page, self.focused) {
                (Page::Flight, Page::Navigation, Some(UiAction::OpenNavigation)) => {
                    Some(UiAction::BackToFlight)
                }
                (Page::Navigation, Page::Flight, Some(UiAction::BackToFlight)) => {
                    Some(UiAction::OpenNavigation)
                }
                (Page::Flight, Page::Capture, Some(UiAction::OpenCapture)) => {
                    Some(UiAction::BackToFlight)
                }
                (Page::Capture, Page::Flight, Some(UiAction::BackToFlight)) => {
                    Some(UiAction::OpenCapture)
                }
                (
                    Page::Universe | Page::FormationStudio,
                    Page::DeepField,
                    Some(UiAction::OpenDeepField),
                )
                | (
                    Page::Universe | Page::DeepField,
                    Page::FormationStudio,
                    Some(UiAction::OpenStudio),
                ) => Some(UiAction::BackToUniverse),
                (
                    Page::DeepField | Page::FormationStudio,
                    Page::Universe,
                    Some(UiAction::BackToUniverse),
                ) => self.view.page.section_child(),
                (
                    Page::FormationStudio,
                    Page::Flight,
                    Some(UiAction::FormationStudio(
                        crate::formation_studio::Action::Place
                        | crate::formation_studio::Action::UseField,
                    )),
                )
                | (
                    Page::DeepField,
                    Page::Flight,
                    Some(UiAction::DeepField(crate::deep_field::Action::Place)),
                ) => Some(UiAction::Flight),
                (Page::Controls | Page::Mouse, Page::Keyboard, Some(UiAction::Keyboard))
                | (Page::Controls | Page::Keyboard, Page::Mouse, Some(UiAction::Mouse)) => {
                    Some(UiAction::BackToControls)
                }
                (Page::Keyboard, Page::Controls, Some(UiAction::BackToControls)) => {
                    Some(UiAction::Keyboard)
                }
                (Page::Mouse, Page::Controls, Some(UiAction::BackToControls)) => {
                    Some(UiAction::Mouse)
                }
                (_, _, focused) => focused,
            };
            self.document = match target.page {
                Page::Document(link) => Some(document(link)),
                _ => None,
            };
            if target.page != Page::FormationStudio {
                self.studio_edit_return = None;
            }
        }
        if target.page == Page::Guide
            && (self.guide_clock_step != target.index || after == AfterCollapse::RestartGuide)
        {
            self.guide_clock_step = target.index;
            self.guide_seconds = 0.0;
        }
        self.view = target;
        self.update_section(0.0);
        if let AfterCollapse::Command(command) = after {
            self.ready_command = Some(command);
        }
    }

    pub(crate) fn layout(
        &mut self,
        width: u32,
        height: u32,
        dpi: u32,
        status: &UiStatus,
    ) -> UiLayout {
        let preference = status.interface_scale;
        let scale = interface_scale(width, height, dpi, preference);
        let caption = CaptionGeometry::new(width, height, dpi, preference, status.live);
        let caption_height = caption.height * caption.scale;
        let [w, h] = [width as f32 / scale, height as f32 / scale];
        let web_caption = status.live
            && status.live_controls_ready
            && status.live_owns_caption
            && !status.live_failed;
        let live_top = if web_caption {
            0.0
        } else {
            caption_height.ceil() + 1.0
        };
        let display = (!status.live && self.view.page == Page::Display).then(|| DisplayInfo {
            frame: format!("{width} × {height} px"),
            window_minimum: format!("{} × {} logical px", MIN_WINDOW_DIP[0], MIN_WINDOW_DIP[1]),
            windows_scale: format!("{}%", (f64::from(dpi) * 100.0 / 96.0).round() as u32),
            renderer: match status.renderer {
                Some(ExecutionMode::Gpu) => "Direct3D 11",
                Some(ExecutionMode::Cpu) => "Software (CPU)",
                None => "Unavailable",
            },
            limited_by_window: scale < dpi_scale(dpi, preference),
        });
        let description = self.description(status, display.as_ref());
        let mut layout = UiLayout {
            controls: Vec::new(),
            moving_controls: Vec::new(),
            view: self.view,
            scale,
            caption_scale: caption.scale,
            extent: [w, h],
            description,
            live_bounds: (status.live
                && (status.release.verified() || web_caption)
                && !status.live_failed
                && live_top < height as f32)
                .then_some(UiRect::new(
                    0.0,
                    live_top,
                    width as f32,
                    height as f32 - live_top,
                )),
            live: status.live,
            web_caption,
            interface_scale: preference,
            physical_size: [width, height],
            dpi,
            caption: if web_caption {
                UiRect::default()
            } else {
                UiRect::new(0.0, 0.0, width as f32, caption_height)
            },
            panel: None,
            panel_interactive: false,
            dial: [120.0, 177.0],
            dial_visible: self.view.page != Page::FormationStudio
                || interface_studio::keeps_dial(w),
            section_visible: w >= 1000.0,
            section_expanded: self
                .view
                .page
                .section()
                .is_some_and(|section| self.section_expanded[section as usize]),
            studio: None,
            visible_rows: 0,
            document_lines: Vec::new(),
            guide_text: None,
            display,
        };

        if web_caption {
            return layout;
        }
        if status.live {
            layout.change(
                UiAction::ReturnNative,
                "Return to PixShell",
                caption.live_return(),
                ControlDesign::CaptionRail,
            );
            if status.live_failed && status.release.verified() {
                layout.change(
                    UiAction::OpenWebsiteInBrowser,
                    "Open website in browser",
                    UiRect::new(
                        w * 0.5 - 97.0,
                        (h + caption_height / scale) * 0.5 + 65.0,
                        194.0,
                        38.0,
                    ),
                    ControlDesign::Rail,
                );
            }
        } else if self.opening > 0.0 || (self.expanded && self.live_menu == LiveMenu::Native) {
            if layout.dial_visible {
                layout.change(
                    UiAction::ToggleMenu,
                    "Hide navigation",
                    UiRect::new(layout.dial[0] - 25.0, layout.dial[1] - 25.0, 50.0, 50.0),
                    ControlDesign::Radial,
                );
                for (index, (action, label)) in MENU_PAGES.into_iter().enumerate() {
                    let angle = -PI * 0.5 + index as f32 * MENU_STEP;
                    let (sine, cosine) = angle.sin_cos();
                    layout.change(
                        action,
                        label,
                        UiRect::new(
                            layout.dial[0] + MENU_RADIUS * cosine - 33.0,
                            layout.dial[1] + MENU_RADIUS * sine - 24.0,
                            66.0,
                            48.0,
                        ),
                        ControlDesign::Radial,
                    );
                }
            }
            if layout.section_visible {
                self.layout_section(&mut layout);
            }
            let panel_start = layout.controls.len();
            self.panel_layout(&mut layout, w, h, status);
            if self.opening < 1.0 || !self.expanded || self.live_menu != LiveMenu::Native {
                layout.moving_controls.append(&mut layout.controls);
            } else if self.transition.is_some() {
                layout
                    .moving_controls
                    .extend(layout.controls.drain(panel_start..));
            } else {
                layout.panel_interactive = true;
            }
        }

        if !status.live || status.live_controls_ready {
            layout.change(
                UiAction::ToggleControls,
                if status.live {
                    "Toggle web controls"
                } else if self.expanded {
                    "Hide controls"
                } else {
                    "Show controls"
                },
                caption.button(4),
                ControlDesign::Caption,
            );
        }
        for (i, action, label) in [
            (3, UiAction::Minimize, "Minimize"),
            (
                2,
                UiAction::ToggleMaximize,
                if status.maximized {
                    "Restore window"
                } else {
                    "Maximize"
                },
            ),
            (1, UiAction::Close, "Close"),
        ] {
            layout.change(action, label, caption.button(i), ControlDesign::Caption);
        }
        if self.view.page == Page::FormationStudio && self.transition.is_none() {
            self.restore_studio_focus(&layout, &status.studio);
        }
        if self.view.page == Page::Capture && self.transition.is_none() {
            self.restore_capture_focus(&layout, &status.capture);
        }
        layout.view = self.view;
        layout
    }

    fn restore_studio_focus(
        &mut self,
        layout: &UiLayout,
        status: &crate::formation_studio::Status,
    ) {
        use crate::formation_studio::Action;
        let current = self.focused;
        let replacement = match (current, status.editing.is_some()) {
            (Some(UiAction::FormationStudio(Action::Edit(_))), true) => Some(Action::ApplyEdit),
            (Some(UiAction::FormationStudio(Action::ApplyEdit | Action::CancelEdit)), false) => {
                self.studio_edit_return.take().map(Action::Edit)
            }
            (Some(UiAction::FormationStudio(Action::PageBack)), false)
                if !self
                    .action_is_available(layout, UiAction::FormationStudio(Action::PageBack)) =>
            {
                Some(Action::PageNext)
            }
            (Some(UiAction::FormationStudio(Action::PageNext)), false)
                if !self
                    .action_is_available(layout, UiAction::FormationStudio(Action::PageNext)) =>
            {
                Some(Action::PageBack)
            }
            _ => None,
        };
        if let Some(action) = replacement.map(UiAction::FormationStudio)
            && self.action_is_available(layout, action)
        {
            self.focused = Some(action);
        }
    }

    fn layout_section(&self, layout: &mut UiLayout) {
        let [x, y] = SECTION_CENTER;
        if let Some(section) = self.view.page.section() {
            let verb = if self.section_expanded[section as usize] {
                "Collapse"
            } else {
                "Expand"
            };
            layout.change(
                UiAction::ToggleSection,
                format!("{verb} {} navigation", section.name()),
                UiRect::new(x - 25.0, y - 25.0, 50.0, 50.0),
                ControlDesign::SecondaryAnchor,
            );
        }
        if let Some(section) = self.visible_section
            && self.section_opening > 0.0
        {
            let start = layout.controls.len();
            for ((action, label), position) in section.entries().into_iter().zip([-1.0, 1.0]) {
                layout.change(
                    action,
                    label,
                    UiRect::new(x - 74.0, y + position * SECTION_RADIUS - 24.0, 148.0, 48.0),
                    ControlDesign::SecondaryRadial,
                );
            }
            if !self.section_items_available() {
                layout
                    .moving_controls
                    .extend(layout.controls.drain(start..));
            }
        }
    }

    fn restore_capture_focus(&mut self, layout: &UiLayout, status: &crate::capture::Status) {
        use crate::capture::Action;
        let replacement = match (self.focused, status.busy) {
            (Some(UiAction::Capture(action @ (Action::Screenshot | Action::Video))), true) => {
                self.capture_return_focus = Some(action);
                Some(Action::Cancel)
            }
            (Some(UiAction::Capture(Action::Cancel)), false) => {
                Some(self.capture_return_focus.take().unwrap_or(Action::Video))
            }
            _ => None,
        };
        if let Some(action) = replacement.map(UiAction::Capture)
            && self.action_is_available(layout, action)
        {
            self.focused = Some(action);
        }
    }

    fn description(&self, status: &UiStatus, display: Option<&DisplayInfo>) -> String {
        if status.live && !status.release.verified() {
            return format!(
                "{}. Select Return to PixShell to rejoin the journey.",
                status.release.label()
            );
        }
        if status.live && status.live_failed {
            return "The embedded website is unavailable. Open it in your browser or select Return to PixShell.".to_string();
        }
        if status.live {
            return "Live PixShell. Select Return to PixShell to rejoin the journey.".to_string();
        }
        if !self.expanded {
            return "PixShell space view. Select Show controls to restore the menus.".to_string();
        }
        let mut description = match self.view.page {
            Page::Guide => format!(
                "Travel guide step {} of {}. {}. {}",
                self.view.index + 1,
                GUIDE.len(),
                GUIDE[self.view.index].title,
                GUIDE[self.view.index].body
            ),
            Page::Flight => format!(
                "Travel. {}. {}. {}",
                if status.journey_active {
                    "Journey active"
                } else {
                    "Manual travel"
                },
                status.speed_label,
                interface_navigation::flight_detail(status)
            ),
            Page::Navigation => interface_navigation::description(status),
            Page::Capture => interface_capture::description(&status.capture),
            Page::Universe => format!("Universe. {UNIVERSE_HELP}"),
            Page::DeepField => format!(
                "Deep field. {} {}",
                deep_field_summary(&status.deep_field),
                deep_field_notice(&status.deep_field)
            ),
            Page::FormationStudio => interface_studio::description(&status.studio),
            Page::Controls => format!("Controls. {CONTROLS_HELP}"),
            Page::Keyboard => "Keyboard shortcuts. Select a command to change its key.".to_string(),
            Page::Mouse => format!("Mouse. {MOUSE_HELP}"),
            Page::Display => {
                let display = display.expect("the native Display page has frame metrics");
                let limit = if display.limited_by_window {
                    " This window limits the selected interface scale."
                } else {
                    ""
                };
                format!(
                    "Display. Physical frame {}. Normal window minimum {}. Windows scale {}. Renderer {}. Interface scale {}%.{}",
                    display.frame,
                    display.window_minimum,
                    display.windows_scale,
                    display.renderer,
                    status.interface_scale.percent(),
                    limit
                )
            }
            Page::About => format!(
                "About PixShell. Project links include documentation, the website, community, source, and support. Policies include privacy, terms, and license. {}.",
                status.release.label(),
            ),
            Page::Document(_) => self.document.as_ref().map_or_else(
                || "Information".to_string(),
                |document| format!("{}. {}", document.title, document.lines.join(" ")),
            ),
        };
        if matches!(self.view.page, Page::About | Page::Display | Page::Keyboard)
            && let Some(notice) = &status.notice
        {
            description.push(' ');
            description.push_str(notice);
        }
        description
    }

    fn panel_layout(&mut self, layout: &mut UiLayout, w: f32, h: f32, status: &UiStatus) {
        if self.view.page == Page::FormationStudio {
            interface_studio::layout(layout, w, h, &status.studio);
            return;
        }
        let x = PANEL_LEFT;
        let y = 81.0;
        let width = (w - x - 16.0).clamp(224.0, 480.0);
        let inner = width - 40.0;
        let left = x + 20.0;
        let section_in_rail = layout.section_visible && self.section_items_available();
        let height = match self.view.page {
            Page::Guide => {
                let step = &GUIDE[self.view.index];
                let text = GuideText {
                    title: wrap(step.title, inner, 27.0),
                    body: wrap(step.body, inner, 18.0),
                };
                let height = text.height();
                layout.guide_text = Some(text);
                height
            }
            Page::Flight => 283.0,
            Page::Navigation => interface_navigation::height(status),
            Page::Capture => interface_capture::height(&status.capture),
            Page::Universe if section_in_rail => 141.0,
            Page::Universe => 240.0,
            Page::DeepField => 323.0,
            Page::FormationStudio => unreachable!(),
            Page::Controls if section_in_rail => 141.0,
            Page::Controls => 240.0,
            Page::Mouse => 264.0,
            Page::Display => 390.0,
            Page::About if inner >= 306.0 => 350.0,
            Page::About => 459.0,
            Page::Keyboard | Page::Document(_) => (h - y - 22.0).clamp(260.0, 472.0),
        };
        layout.panel = Some(UiRect::new(x, y, width, height).scaled(layout.scale));
        let button = |layout: &mut UiLayout, x, y, width, action, label, design| {
            layout.change(action, label, UiRect::new(x, y, width, 34.0), design);
        };
        let gap = 7.0;
        if matches!(self.view.page, Page::Keyboard | Page::Mouse) {
            button(
                layout,
                left + inner - 84.0,
                y + 11.0,
                84.0,
                UiAction::BackToControls,
                "‹ Controls",
                ControlDesign::Button,
            );
        }
        match self.view.page {
            Page::Guide => {
                let btn = (inner - 3.0 * gap) / 4.0;
                button(
                    layout,
                    x + width - 80.0,
                    y + 11.0,
                    60.0,
                    UiAction::ReplayGuide,
                    "Replay",
                    ControlDesign::Button,
                );
                for (i, action, label) in [
                    (0, UiAction::PreviousGuide, "Back"),
                    (
                        1,
                        UiAction::PauseGuide,
                        if self.guide_playing {
                            "Pause"
                        } else if width >= 300.0 {
                            "Resume"
                        } else {
                            "Play"
                        },
                    ),
                    (2, UiAction::NextGuide, "Next"),
                    (3, UiAction::SkipGuide, "Skip"),
                ] {
                    button(
                        layout,
                        left + i as f32 * (btn + gap),
                        y + height - 53.0,
                        btn,
                        action,
                        label,
                        if i == 2 {
                            ControlDesign::Primary
                        } else {
                            ControlDesign::Button
                        },
                    );
                }
            }
            Page::Flight => {
                let btn = (inner - gap) / 2.0;
                for (x, y, action, label) in [
                    (left, y + 145.0, UiAction::Slower, "Slower"),
                    (left + btn + gap, y + 145.0, UiAction::Faster, "Faster"),
                    (
                        left,
                        y + 187.0,
                        UiAction::ToggleJourney,
                        if status.journey_active {
                            "Stop journey"
                        } else {
                            "Start journey"
                        },
                    ),
                    (left + btn + gap, y + 187.0, UiAction::Reset, "Return home"),
                ] {
                    button(
                        layout,
                        x,
                        y,
                        btn,
                        action,
                        label,
                        if action == UiAction::ToggleJourney {
                            ControlDesign::Primary
                        } else {
                            ControlDesign::Button
                        },
                    );
                }
                button(
                    layout,
                    left,
                    y + 229.0,
                    inner,
                    UiAction::OpenNavigation,
                    "Navigation",
                    ControlDesign::Button,
                );
            }
            Page::Navigation => interface_navigation::layout(layout, left, y, inner, status),
            Page::Capture => interface_capture::layout(layout, left, y, inner, &status.capture),
            Page::Universe | Page::Controls => {
                if !section_in_rail {
                    let section = self.view.page.section().expect("group page has a section");
                    for (index, (action, label)) in section.entries().into_iter().enumerate() {
                        button(
                            layout,
                            left,
                            y + 132.0 + index as f32 * 44.0,
                            inner.min(196.0),
                            action,
                            label,
                            ControlDesign::Button,
                        );
                    }
                }
            }
            Page::DeepField => {
                use crate::deep_field::Action;

                button(
                    layout,
                    left + inner - 86.0,
                    y + 11.0,
                    86.0,
                    UiAction::BackToUniverse,
                    "‹ Universe",
                    ControlDesign::Button,
                );
                if !status.deep_field.busy {
                    let btn = (inner - gap) / 2.0;
                    for (row, column, action, label, enabled) in [
                        (0, 0, Action::Import, "Import", true),
                        (0, 1, Action::Generate, "Generate", true),
                        (
                            1,
                            0,
                            Action::Previous,
                            "Previous",
                            status.deep_field.index > 0,
                        ),
                        (
                            1,
                            1,
                            Action::Next,
                            "Next",
                            status.deep_field.index + 1 < status.deep_field.count,
                        ),
                        (
                            2,
                            0,
                            Action::Export,
                            "Export",
                            !status.deep_field.name.is_empty(),
                        ),
                        (3, 0, Action::Place, "Place", status.deep_field.count > 0),
                        (3, 1, Action::Remove, "Remove", status.deep_field.placed),
                    ] {
                        if enabled {
                            button(
                                layout,
                                left + column as f32 * (btn + gap),
                                y + 135.0 + row as f32 * 44.0,
                                btn,
                                UiAction::DeepField(action),
                                label,
                                ControlDesign::Button,
                            );
                        }
                    }
                }
            }
            Page::FormationStudio => unreachable!(),
            Page::Keyboard => {
                let previous_rows = self.binding_rows;
                self.binding_rows = ((height - 192.0) / 40.0).floor().clamp(1.0, 7.0) as usize;
                self.binding_last_start =
                    status.bindings.len().saturating_sub(1) / self.binding_rows * self.binding_rows;
                let previous_start = self.view.index;
                let anchor = match self.focused {
                    Some(UiAction::Rebind(index))
                        if previous_rows != self.binding_rows
                            && (previous_start..previous_start + previous_rows)
                                .contains(&index) =>
                    {
                        index
                    }
                    _ => previous_start,
                };
                let start =
                    (anchor / self.binding_rows * self.binding_rows).min(self.binding_last_start);
                self.view.index = start;
                self.binding_start = if self.transition.is_none() {
                    start
                } else {
                    self.binding_start.min(self.binding_last_start)
                };
                let rows = status
                    .bindings
                    .iter()
                    .enumerate()
                    .skip(start)
                    .take(self.binding_rows);
                layout.visible_rows = rows.len();
                for (row, (i, (name, key))) in rows.enumerate() {
                    layout.change(
                        UiAction::Rebind(i),
                        format!("{name}, {key}"),
                        UiRect::new(left, y + 107.0 + row as f32 * 40.0, inner, 35.0),
                        ControlDesign::Binding,
                    );
                }
                let btn = (inner - 2.0 * gap) / 3.0;
                for (i, action, label, enabled) in [
                    (0, UiAction::PreviousBindings, "Back", start > 0),
                    (
                        1,
                        UiAction::NextBindings,
                        "Next",
                        start + self.binding_rows < status.bindings.len(),
                    ),
                    (
                        2,
                        UiAction::ResetBindings,
                        "Reset",
                        !status.bindings.is_empty(),
                    ),
                ] {
                    if enabled {
                        button(
                            layout,
                            left + i as f32 * (btn + gap),
                            y + height - 49.0,
                            btn,
                            action,
                            label,
                            ControlDesign::Button,
                        );
                    }
                }
            }
            Page::Mouse => {}
            Page::Display => {
                layout.change(
                    UiAction::CycleInterfaceScale,
                    format!("Interface scale {}%", status.interface_scale.percent()),
                    UiRect::new(left, y + 276.0, inner.min(196.0), 34.0),
                    ControlDesign::Button,
                );
            }
            Page::About => {
                for group in about_groups(inner) {
                    for (row, &link) in group.links.iter().enumerate() {
                        button(
                            layout,
                            left + group.left,
                            y + group.top + 19.0 + row as f32 * 34.0,
                            group.width,
                            UiAction::Open(link),
                            link.label(),
                            ControlDesign::Link,
                        );
                    }
                }
            }
            Page::Document(_) => {
                let has_web_policies = self
                    .document
                    .as_ref()
                    .is_some_and(|document| document.web_policies);
                let rows_height = if has_web_policies {
                    height - 198.0
                } else {
                    height - 159.0
                };
                let rows = (rows_height / 22.0).floor().clamp(2.0, 14.0) as usize;
                let paragraphs = self
                    .document
                    .as_ref()
                    .map_or(&[][..], |doc| doc.lines.as_slice());
                let mut pages = document_pages(paragraphs, inner, rows);
                let last = pages.len() - 1;
                self.document_last_page = last;
                let index = self.view.index.min(last);
                self.view.index = index;
                layout.document_lines = pages.swap_remove(index);
                let btn = (inner - 2.0 * gap) / 3.0;
                if has_web_policies {
                    button(
                        layout,
                        left,
                        y + height - 91.0,
                        inner,
                        UiAction::OpenWebPolicies,
                        "Read privacy notice online",
                        ControlDesign::Link,
                    );
                }
                for (i, action, label, enabled) in [
                    (0, UiAction::Back, "About", true),
                    (1, UiAction::PreviousDocument, "Back", index > 0),
                    (2, UiAction::NextDocument, "Next", index < last),
                ] {
                    if enabled {
                        button(
                            layout,
                            left + i as f32 * (btn + gap),
                            y + height - 49.0,
                            btn,
                            action,
                            label,
                            ControlDesign::Button,
                        );
                    }
                }
            }
        }
    }

    pub(crate) fn draw(
        &mut self,
        layout: &UiLayout,
        status: &UiStatus,
        particles: &mut Vec<ProjectedStar>,
    ) -> Result<()> {
        if layout.web_caption {
            return Ok(());
        }
        let mut paint = Paint {
            particles,
            font: &mut self.font,
            scale: layout.caption_scale,
            alpha: 1.0,
        };
        let caption_width = layout.caption.width() / layout.caption_scale;
        let caption_height = layout.caption.height() / layout.caption_scale;
        let title_offset = (caption_height - CAPTION) * 0.5;
        paint.line(
            [16.0, caption_height],
            [caption_width - 16.0, caption_height],
            shade(BORDER, 0.62),
            0.85,
        );
        paint.logo([29.0, 24.0 + title_offset], 11.0, TEXT);
        paint.text(
            [51.0, 8.0 + title_offset],
            "PixShell",
            22.0,
            TEXT,
            true,
            false,
        )?;
        paint.scale = layout.scale;
        let dial = layout.dial;
        let open = if status.live { 0.0 } else { self.opening };
        let open_start = paint.particles.len();
        let controls = layout.controls.iter().chain(&layout.moving_controls);
        if open > 0.0 && layout.dial_visible {
            for index in 0..MENU_PAGES.len() {
                let angle = -PI * 0.5 + index as f32 * MENU_STEP + 0.29;
                paint.arc(dial, MENU_RADIUS, angle, MENU_STEP - 0.58, 0.78, BORDER);
            }
            for control in controls
                .clone()
                .filter(|control| control.design == ControlDesign::Radial)
            {
                let center = control.rect.center().map(|value| value / layout.scale);
                let active = control.action == self.view.page.action();
                let guided = self.view.page == Page::Guide
                    && GUIDE[self.view.index].highlight == Some(control.action);
                let hot = self
                    .pointer
                    .is_some_and(|point| control.rect.contains(point))
                    || self.focused == Some(control.action);
                let ink = if active || guided || hot {
                    ACCENT
                } else {
                    TEXT
                };
                if control.action == UiAction::ToggleMenu {
                    paint.logo(center, 12.0, ink);
                    if hot {
                        paint.arc(center, 18.0, PI * 0.15, PI * 1.7, 0.75, BORDER);
                    }
                    continue;
                }
                paint.nav_icon([center[0], center[1] - 8.0], control.action, ink);
                let label_height = paint.label_height(
                    &control.label,
                    16.0,
                    control.rect.width() / layout.scale - 4.0,
                    true,
                )?;
                paint.text(
                    [center[0], center[1] + 4.0],
                    &control.label,
                    label_height,
                    ink,
                    true,
                    true,
                )?;
                if active || hot || control.action == UiAction::OpenCapture && status.capture.busy {
                    paint.point([center[0], center[1] - 22.0], 1.25, ink);
                }
            }
            interface_motion::collapse(paint.particles, open_start, dial, paint.scale, open);
        }
        if open > 0.0 && layout.section_visible {
            Self::draw_section(
                &mut paint,
                layout,
                open,
                self.section_opening,
                self.pointer,
                self.focused,
            )?;
        }
        for control in &layout.controls {
            let hovered = self
                .pointer
                .is_some_and(|point| control.rect.contains(point));
            let focused = self.focused == Some(control.action);
            let guided = self.view.page == Page::Guide
                && self.expanded
                && !status.live
                && GUIDE[self.view.index].highlight == Some(control.action);
            paint.scale = layout.control_scale(control.design);
            let center = control.rect.center().map(|value| value / paint.scale);
            match control.design {
                ControlDesign::Caption => {
                    paint.caption_icon(
                        center,
                        control.action,
                        hovered,
                        focused || guided,
                        if control.action == UiAction::ToggleControls {
                            status.live || self.expanded
                        } else {
                            status.maximized
                        },
                    );
                }
                ControlDesign::CaptionRail | ControlDesign::Rail => {
                    let rect = control.rect.scaled(1.0 / paint.scale);
                    paint.corners(rect, 9.0, BORDER);
                    let color = if hovered || focused { TEXT } else { ACCENT };
                    let label_size = if control.design == ControlDesign::CaptionRail {
                        16.0
                    } else {
                        14.0
                    };
                    let label_size = paint.label_height(
                        &control.label,
                        label_size,
                        rect.width() - 14.0,
                        true,
                    )?;
                    paint.text(
                        [center[0], center[1] - label_size * 0.6 - 1.0],
                        &control.label,
                        label_size,
                        color,
                        true,
                        true,
                    )?;
                    if focused {
                        paint.line(
                            [rect.left + 9.0, rect.bottom - 5.0],
                            [rect.right - 9.0, rect.bottom - 5.0],
                            ACCENT,
                            1.0,
                        );
                    }
                }
                _ => {}
            }
        }
        paint.scale = layout.scale;

        if status.live {
            if !status.release.verified() || status.live_failed || status.notice.is_some() {
                let [width, height] = layout.extent;
                let center = [
                    width * 0.5,
                    (height + layout.caption.bottom / layout.scale) * 0.5,
                ];
                let title = if !status.release.verified() {
                    status.release.label()
                } else if status.live_failed {
                    "The PixShell website could not load".into()
                } else {
                    "Opening Live PixShell".into()
                };
                let body = if status.live_failed && status.release.verified() {
                    "Try opening it in your browser or return to PixShell."
                } else {
                    "Continue your journey in the desktop app."
                };
                paint.logo([center[0], center[1] - 68.0], 24.0, ACCENT);
                for (i, line) in wrap(&title, width - 48.0, 29.0).into_iter().enumerate() {
                    paint.text(
                        [center[0], center[1] - 29.0 + i as f32 * 33.0],
                        &line,
                        29.0,
                        TEXT,
                        true,
                        true,
                    )?;
                }
                paint.text(
                    [center[0], center[1] + 34.0],
                    body,
                    17.0,
                    SECONDARY,
                    false,
                    true,
                )?;
            }
            return Ok(());
        }

        let Some(panel) = layout.panel else {
            return Ok(());
        };
        let panel = panel.scaled(1.0 / layout.scale);
        let page_start = paint.particles.len();
        let page_open = self
            .transition
            .map_or(open, |transition| open * transition.openness);
        paint.line(
            [panel.left + 20.0, panel.top],
            [panel.right - 20.0, panel.top],
            BORDER,
            0.77,
        );

        let left = panel.left + 20.0;
        let top = panel.top;
        let width = panel.width() - 40.0;
        match self.view.page {
            Page::Guide => {
                let place = format!("Guide  ·  {} / {}", self.view.index + 1, GUIDE.len());
                paint.text([left, top + 18.0], &place, 15.0, ACCENT, true, false)?;
                let text = layout
                    .guide_text
                    .as_ref()
                    .expect("The guide layout includes its copy");
                for (line, content) in text.title.iter().enumerate() {
                    let size = paint.label_height(content, 27.0, width, true)?;
                    paint.text(
                        [left, top + 49.0 + line as f32 * 31.0],
                        content,
                        size,
                        TEXT,
                        true,
                        false,
                    )?;
                }
                let body_top = top + text.body_top();
                for (line, content) in text.body.iter().enumerate() {
                    let size = paint.label_height(content, 18.0, width, true)?;
                    paint.text(
                        [left, body_top + line as f32 * 22.0],
                        content,
                        size,
                        SECONDARY,
                        true,
                        false,
                    )?;
                }
                let progress_y = panel.bottom - 72.0;
                let d = width / GUIDE.len() as f32;
                let gap = (d * 0.26).clamp(2.0, 5.0);
                for i in 0..GUIDE.len() {
                    let a = left + i as f32 * d;
                    paint.line([a, progress_y], [a + d - gap, progress_y], BORDER, 1.4);
                    let progress = if i < self.view.index {
                        1.0
                    } else if i == self.view.index {
                        (self.guide_seconds / GUIDE_STEP_TIME).clamp(0.0, 1.0) as f32
                    } else {
                        0.0
                    };
                    if progress > 0.0 {
                        paint.line(
                            [a, progress_y],
                            [a + (d - gap) * progress, progress_y],
                            ACCENT,
                            1.6,
                        );
                    }
                }
            }
            Page::Flight => {
                paint.text([left, top + 22.0], "Travel", 29.0, TEXT, true, false)?;
                paint.point([left + 3.0, top + 89.0], 2.4, ACCENT);
                let mode = if status.journey_active {
                    "Journey active"
                } else {
                    "Manual travel"
                };
                let travel = if status.speed_label.is_empty() {
                    mode.to_owned()
                } else {
                    format!("{mode} · {}", status.speed_label)
                };
                let travel_size = paint.label_height(&travel, 17.0, width - 16.0, true)?;
                paint.text(
                    [left + 16.0, top + 76.0],
                    &travel,
                    travel_size,
                    ACCENT,
                    true,
                    false,
                )?;
                let detail = interface_navigation::flight_detail(status);
                for (line, label) in wrap(detail, width, 17.0).into_iter().take(2).enumerate() {
                    paint.text(
                        [left, top + 103.0 + line as f32 * 20.0],
                        &label,
                        17.0,
                        TEXT,
                        false,
                        false,
                    )?;
                }
            }
            Page::Navigation => interface_navigation::draw(&mut paint, left, top, width, status)?,
            Page::Capture => {
                interface_capture::draw(&mut paint, left, top, width, &status.capture)?
            }
            Page::Universe | Page::Controls => {
                let (title, help) = if self.view.page == Page::Universe {
                    ("Universe", UNIVERSE_HELP)
                } else {
                    ("Controls", CONTROLS_HELP)
                };
                paint.text([left, top + 22.0], title, 28.0, TEXT, true, false)?;
                for (line, row) in wrap(help, width, 16.0).into_iter().enumerate() {
                    paint.text(
                        [left, top + 61.0 + line as f32 * 19.0],
                        &row,
                        16.0,
                        SECONDARY,
                        false,
                        false,
                    )?;
                }
            }
            Page::DeepField => {
                let title_height = paint.label_height("Deep field", 24.0, width - 94.0, true)?;
                paint.text(
                    [left, top + 22.0],
                    "Deep field",
                    title_height,
                    TEXT,
                    true,
                    false,
                )?;
                for (line, row) in wrap(&deep_field_summary(&status.deep_field), width, 16.0)
                    .into_iter()
                    .take(2)
                    .enumerate()
                {
                    paint.text(
                        [left, top + 60.0 + line as f32 * 17.0],
                        &row,
                        16.0,
                        TEXT,
                        true,
                        false,
                    )?;
                }
                for (line, row) in wrap(&deep_field_notice(&status.deep_field), width, 14.0)
                    .into_iter()
                    .take(2)
                    .enumerate()
                {
                    paint.text(
                        [left, top + 95.0 + line as f32 * 16.0],
                        &row,
                        14.0,
                        SECONDARY,
                        false,
                        false,
                    )?;
                }
            }
            Page::FormationStudio => interface_studio::draw(&mut paint, layout, &status.studio)?,
            Page::Keyboard => {
                paint.text(
                    [left, top + 22.0],
                    if width < 330.0 {
                        "Keyboard"
                    } else {
                        "Keyboard shortcuts"
                    },
                    26.0,
                    TEXT,
                    true,
                    false,
                )?;
                let status_text = if let Some(notice) = status.notice.as_deref() {
                    notice
                } else if status.rebind.is_some() {
                    "Press a new key. Esc cancels."
                } else {
                    "Select a command to change its key."
                };
                for (line, row) in wrap(status_text, width, 14.0)
                    .into_iter()
                    .take(2)
                    .enumerate()
                {
                    paint.text(
                        [left, top + 62.0 + line as f32 * 17.0],
                        &row,
                        14.0,
                        ACCENT,
                        false,
                        false,
                    )?;
                }
                if layout.visible_rows > 0 {
                    let page = format!(
                        "{}–{} of {}",
                        self.view.index + 1,
                        self.view.index + layout.visible_rows,
                        status.bindings.len()
                    );
                    paint.text(
                        [left, panel.bottom - 84.0],
                        &page,
                        13.0,
                        SECONDARY,
                        false,
                        false,
                    )?;
                }
            }
            Page::Mouse => {
                paint.text([left, top + 22.0], "Mouse", 28.0, TEXT, true, false)?;
                for (line, row) in wrap(MOUSE_HELP, width, 17.0).into_iter().enumerate() {
                    paint.text(
                        [left, top + 63.0 + line as f32 * 22.0],
                        &row,
                        17.0,
                        TEXT,
                        false,
                        false,
                    )?;
                }
            }
            Page::Display => {
                paint.text([left, top + 22.0], "Display", 28.0, TEXT, true, false)?;
                let display = layout
                    .display
                    .as_ref()
                    .expect("the Display panel has metrics");
                for (index, (heading, value)) in [
                    ("Physical frame", display.frame.as_str()),
                    ("Normal window minimum", display.window_minimum.as_str()),
                    ("Windows scale", display.windows_scale.as_str()),
                    ("Renderer", display.renderer),
                ]
                .into_iter()
                .enumerate()
                {
                    let y = top + 62.0 + index as f32 * 50.0;
                    paint.text([left, y], heading, 14.0, SECONDARY, false, false)?;
                    paint.text([left, y + 18.0], value, 19.0, TEXT, true, false)?;
                }
                if let Some(notice) = status.notice.as_deref().or(display
                    .limited_by_window
                    .then_some("This window limits the selected interface scale."))
                {
                    for (line, row) in wrap(notice, width, 14.0).into_iter().take(2).enumerate() {
                        paint.text(
                            [left, top + 326.0 + line as f32 * 17.0],
                            &row,
                            14.0,
                            ACCENT,
                            false,
                            false,
                        )?;
                    }
                }
            }
            Page::About => {
                paint.text(
                    [left, top + 22.0],
                    "About PixShell",
                    28.0,
                    TEXT,
                    true,
                    false,
                )?;
                for (line, label) in wrap(&status.release.label(), width, 15.0)
                    .into_iter()
                    .take(2)
                    .enumerate()
                {
                    paint.text(
                        [left, top + 66.0 + line as f32 * 17.0],
                        &label,
                        15.0,
                        SECONDARY,
                        false,
                        false,
                    )?;
                }
                for group in about_groups(width) {
                    paint.text(
                        [left + group.left, top + group.top],
                        group.heading,
                        14.0,
                        SECONDARY,
                        true,
                        false,
                    )?;
                }
                if let Some(notice) = status.notice.as_deref() {
                    for (line, row) in wrap(notice, width, 14.0).into_iter().take(2).enumerate() {
                        paint.text(
                            [left, panel.bottom - 37.0 + line as f32 * 17.0],
                            &row,
                            14.0,
                            ACCENT,
                            false,
                            false,
                        )?;
                    }
                }
            }
            Page::Document(_) => {
                let title = self
                    .document
                    .as_ref()
                    .map_or("Information", |document| document.title.as_str());
                for (line, row) in wrap(title, width, 26.0).into_iter().take(2).enumerate() {
                    paint.text(
                        [left, top + 22.0 + line as f32 * 27.0],
                        &row,
                        26.0,
                        TEXT,
                        true,
                        false,
                    )?;
                }
                for (index, line) in layout.document_lines.iter().enumerate() {
                    paint.text(
                        [left, top + 95.0 + index as f32 * 22.0],
                        line,
                        17.0,
                        SECONDARY,
                        false,
                        false,
                    )?;
                }
            }
        }
        for control in controls {
            if matches!(
                control.design,
                ControlDesign::Radial
                    | ControlDesign::SecondaryRadial
                    | ControlDesign::SecondaryAnchor
                    | ControlDesign::Caption
                    | ControlDesign::CaptionRail
                    | ControlDesign::Rail
            ) {
                continue;
            }
            let rect = control.rect.scaled(1.0 / layout.scale);
            let hot = self
                .pointer
                .is_some_and(|point| control.rect.contains(point))
                || self.focused == Some(control.action);
            let button_ink = if hot || control.design == ControlDesign::Primary {
                ACCENT
            } else {
                TEXT
            };
            let rail = if hot { ACCENT } else { shade(BORDER, 0.72) };
            if let UiAction::SetTravelOptimization(level) = control.action {
                interface_navigation::draw_optimization_step(&mut paint, rect, status, level, hot);
                continue;
            }
            paint.line(
                [rect.left + 6.0, rect.bottom - 3.0],
                [rect.right - 6.0, rect.bottom - 3.0],
                rail,
                0.89,
            );
            match control.action {
                UiAction::Rebind(index) => {
                    if let Some((name, key)) = status.bindings.get(index) {
                        let selecting = status.rebind == Some(index);
                        let label = if selecting { "…" } else { key };
                        let name_size =
                            paint.label_height(name, 15.0, rect.width() - 92.0, false)?;
                        let key_size = paint.label_height(label, 14.0, 72.0, true)?;
                        paint.text(
                            [rect.left + 11.0, rect.top + 6.0],
                            name,
                            name_size,
                            button_ink,
                            false,
                            false,
                        )?;
                        paint.text(
                            [rect.right - 48.0, rect.top + 7.0],
                            label,
                            key_size,
                            if selecting { ACCENT } else { SECONDARY },
                            true,
                            true,
                        )?;
                    }
                }
                UiAction::Open(link) => {
                    let external =
                        matches!(link, UiLink::Community | UiLink::Github | UiLink::Store);
                    let label_size =
                        paint.label_height(&control.label, 15.0, rect.width() - 35.0, true)?;
                    paint.text(
                        [rect.left + 12.0, rect.top + 6.0],
                        &control.label,
                        label_size,
                        button_ink,
                        true,
                        false,
                    )?;
                    let p = [rect.right - 14.0, rect.top + 15.0];
                    if external {
                        paint.line(
                            [p[0] - 4.0, p[1] + 3.0],
                            [p[0] + 4.0, p[1] - 4.0],
                            ACCENT,
                            0.9,
                        );
                        paint.line(
                            [p[0] - 1.0, p[1] - 4.0],
                            [p[0] + 4.0, p[1] - 4.0],
                            ACCENT,
                            0.9,
                        );
                        paint.line(
                            [p[0] + 4.0, p[1] - 4.0],
                            [p[0] + 4.0, p[1] + 1.0],
                            ACCENT,
                            0.9,
                        );
                    } else {
                        paint.line([p[0] - 3.0, p[1] - 4.0], p, SECONDARY, 0.8);
                        paint.line(p, [p[0] - 3.0, p[1] + 4.0], SECONDARY, 0.8);
                    }
                }
                UiAction::FormationStudio(crate::formation_studio::Action::Edit(index)) => {
                    interface_studio::draw_field(
                        &mut paint,
                        &status.studio,
                        index,
                        rect,
                        button_ink,
                    )?;
                }
                UiAction::CycleRoute | UiAction::CycleCameraAngle => {
                    interface_navigation::draw_choice(
                        &mut paint,
                        rect,
                        status,
                        control.action,
                        button_ink,
                    )?;
                }
                UiAction::Capture(action) => {
                    if !interface_capture::draw_setting(
                        &mut paint,
                        rect,
                        &status.capture,
                        action,
                        button_ink,
                    )? {
                        let size =
                            paint.label_height(&control.label, 16.0, rect.width() - 12.0, true)?;
                        paint.text(
                            [rect.center()[0], rect.top + 7.0],
                            &control.label,
                            size,
                            button_ink,
                            true,
                            true,
                        )?;
                    }
                }
                _ if matches!(self.view.page, Page::Flight | Page::Navigation) => {
                    let size =
                        paint.label_height(&control.label, 16.0, rect.width() - 9.0, true)?;
                    paint.text(
                        [rect.center()[0], rect.top + 6.0],
                        &control.label,
                        size,
                        button_ink,
                        true,
                        true,
                    )?;
                }
                UiAction::FormationStudio(_) | UiAction::OpenStudio | UiAction::BackToUniverse
                    if self.view.page == Page::FormationStudio =>
                {
                    let size =
                        paint.label_height(&control.label, 14.0, rect.width() - 9.0, true)?;
                    paint.text(
                        [rect.center()[0], rect.top + 6.0],
                        &control.label,
                        size,
                        button_ink,
                        true,
                        true,
                    )?;
                }
                _ => {
                    let preferred = if rect.width() < 68.0 { 14.0 } else { 16.0 };
                    let size =
                        paint.label_height(&control.label, preferred, rect.width() - 9.0, true)?;
                    paint.text(
                        [rect.center()[0], rect.top + 6.0],
                        &control.label,
                        size,
                        button_ink,
                        true,
                        true,
                    )?;
                }
            }
        }
        interface_motion::collapse(paint.particles, page_start, dial, paint.scale, page_open);
        Ok(())
    }

    fn draw_section(
        paint: &mut Paint<'_>,
        layout: &UiLayout,
        open: f32,
        section_open: f32,
        pointer: Option<[f32; 2]>,
        focused: Option<UiAction>,
    ) -> Result<()> {
        let start = paint.particles.len();
        let controls = layout.controls.iter().chain(&layout.moving_controls);
        let hot = |control: &UiControl| {
            pointer.is_some_and(|point| control.rect.contains(point))
                || focused == Some(control.action)
        };
        if section_open > 0.0 {
            let children_start = paint.particles.len();
            for angle in [-0.86, PI - 0.86] {
                paint.arc(SECTION_CENTER, SECTION_RADIUS, angle, 1.49, 0.78, BORDER);
            }
            for control in controls
                .clone()
                .filter(|control| control.design == ControlDesign::SecondaryRadial)
            {
                let [x, y] = control.rect.center().map(|value| value / layout.scale);
                let active = layout.view.page.section_child() == Some(control.action);
                let ink = if active || hot(control) { ACCENT } else { TEXT };
                paint.nav_icon([x, y - 9.0], control.action, ink);
                paint.text([x, y + 3.0], &control.label, 16.0, ink, true, true)?;
                if active || hot(control) {
                    paint.point([x, y - 22.0], 1.25, ink);
                }
            }
            interface_motion::collapse(
                paint.particles,
                children_start,
                SECTION_CENTER,
                paint.scale,
                section_open,
            );
        }
        if let Some(anchor) = controls
            .into_iter()
            .find(|control| control.design == ControlDesign::SecondaryAnchor)
        {
            let [x, y] = SECTION_CENTER;
            let ink = if hot(anchor) { ACCENT } else { TEXT };
            let direction = if layout.section_expanded { -1.0 } else { 1.0 };
            paint.arc(SECTION_CENTER, 16.0, 0.0, TAU, 0.82, shade(ink, 0.58));
            paint.line(
                [x - 5.0, y - 2.0 * direction],
                [x, y + 3.0 * direction],
                ink,
                0.95,
            );
            paint.line(
                [x, y + 3.0 * direction],
                [x + 5.0, y - 2.0 * direction],
                ink,
                0.95,
            );
        }
        interface_motion::collapse(paint.particles, start, layout.dial, paint.scale, open);
        Ok(())
    }
}

fn document_pages(paragraphs: &[String], width: f32, rows: usize) -> Vec<Vec<String>> {
    let mut pages = vec![Vec::new()];
    for paragraph in paragraphs {
        let lines = wrap(paragraph, width, 17.0);
        for chunk in lines.chunks(rows) {
            let page = pages.last_mut().expect("There is always a document page");
            if page.is_empty() {
                page.extend_from_slice(chunk);
            } else if page.len() + 1 + chunk.len() <= rows {
                page.push(String::new());
                page.extend_from_slice(chunk);
            } else {
                pages.push(chunk.to_vec());
            }
        }
    }
    pages
}

fn wrap(text: &str, width: f32, em: f32) -> Vec<String> {
    let target = (width / (em * 0.51)).max(12.0) as usize;
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let row = lines.last_mut().expect("Paragraph has a line");
        if row.is_empty() || row.chars().count() + word.chars().count() < target {
            if !row.is_empty() {
                row.push(' ');
            }
            row.push_str(word);
        } else {
            lines.push(word.to_string());
        }
    }
    lines
}

fn shade(color: [f32; 3], brightness: f32) -> [f32; 3] {
    color.map(|channel| channel * brightness)
}

struct Paint<'a> {
    particles: &'a mut Vec<ProjectedStar>,
    font: &'a mut ParticleFont,
    scale: f32,
    alpha: f32,
}

impl Paint<'_> {
    fn label_height(&mut self, text: &str, height: f32, width: f32, strong: bool) -> Result<f32> {
        let em = (height * self.scale).round().max(1.0) as u16;
        let (_, actual_width) = self.font.samples(text, em, strong)?;
        let available = width * self.scale;
        Ok(if actual_width > available {
            (f32::from(em) * available / actual_width).floor().max(1.0) / self.scale
        } else {
            height
        })
    }

    fn corners(&mut self, rect: UiRect, length: f32, color: [f32; 3]) {
        for (x, sx) in [(rect.left, 1.0), (rect.right, -1.0)] {
            for (y, sy) in [(rect.top, 1.0), (rect.bottom, -1.0)] {
                self.line([x + sx * 2.0, y], [x + sx * length, y], color, 1.0);
                self.line([x, y + sy * 2.0], [x, y + sy * length], color, 1.0);
            }
        }
    }

    fn point(&mut self, center: [f32; 2], radius: f32, color: [f32; 3]) {
        let size = radius * self.scale;
        let reference = size * 0.65;
        // Keep subpixel marks readable in a compact window and tighten the
        // individual particles as the same geometry gains physical pixels.
        let sigma = (size * 0.48).max(reference.min(0.39));
        let gain = (reference / sigma).min(1.20);
        self.particles.push(ProjectedStar::gaussian(
            center.map(|value| value * self.scale),
            [sigma; 2],
            shade(color, self.alpha * gain),
        ));
    }

    fn line(&mut self, start: [f32; 2], end: [f32; 2], color: [f32; 3], radius: f32) {
        let delta = [end[0] - start[0], end[1] - start[1]];
        let steps = ((delta[0].hypot(delta[1]) / (radius * 2.5)).ceil() as usize).max(1);
        for sample in 0..=steps {
            let t = sample as f32 / steps as f32;
            self.point(
                [start[0] + delta[0] * t, start[1] + delta[1] * t],
                radius,
                color,
            );
        }
    }

    fn arc(
        &mut self,
        center: [f32; 2],
        radius: f32,
        start: f32,
        sweep: f32,
        size: f32,
        color: [f32; 3],
    ) {
        let steps = ((radius * sweep.abs() / (size * 2.4)).ceil() as usize).max(1);
        for index in 0..steps {
            let angle = start + sweep * index as f32 / steps as f32;
            self.point(
                [
                    center[0] + radius * angle.cos(),
                    center[1] + radius * angle.sin(),
                ],
                size,
                color,
            );
        }
    }

    fn text(
        &mut self,
        position: [f32; 2],
        text: &str,
        height: f32,
        color: [f32; 3],
        strong: bool,
        centered: bool,
    ) -> Result<()> {
        if text.is_empty() || self.alpha <= 0.01 {
            return Ok(());
        }
        let em = (height * self.scale).round().max(1.0) as u16;
        let (samples, width) = self.font.samples(text, em, strong)?;
        let x = (position[0] * self.scale - if centered { width * 0.5 } else { 0.0 }).round();
        let y = (position[1] * self.scale).round();
        // A modest peak gain keeps the subpixel glyph particles readable.
        let (radius, gain) = if em < 17 {
            (0.385, 1.22)
        } else {
            let detail = (f32::from(em - 17) / 22.0).min(1.0);
            let radius = 0.40 - 0.045 * detail;
            (radius, 0.46 / radius)
        };
        let ink = shade(color, self.alpha * gain);
        self.particles
            .extend(samples.iter().map(|&(dx, dy, coverage)| {
                ProjectedStar::gaussian([x + dx, y + dy], [radius; 2], shade(ink, coverage))
            }));
        Ok(())
    }

    fn logo(&mut self, center: [f32; 2], radius: f32, color: [f32; 3]) {
        self.arc(center, radius * 0.61, 0.0, TAU, 0.82, shade(color, 0.55));
        for i in 0..18 {
            let angle = TAU * i as f32 / 18.0;
            let sx = radius * angle.cos();
            let sy = radius * 0.39 * angle.sin();
            self.point(
                [
                    center[0] + 0.8 * sx + 0.6 * sy,
                    center[1] - 0.6 * sx + 0.8 * sy,
                ],
                if i == 2 { 2.1 } else { 1.04 },
                color,
            );
        }
        self.point(center, 2.0, TEXT);
    }

    fn caption_icon(
        &mut self,
        center: [f32; 2],
        action: UiAction,
        hovered: bool,
        focused: bool,
        toggled: bool,
    ) {
        let [x, y] = center;
        let ink = if action == UiAction::Close && hovered {
            [1.0, 0.21, 0.23]
        } else if hovered || focused {
            ACCENT
        } else {
            TEXT
        };
        if hovered || focused {
            self.corners(UiRect::new(x - 15.0, y - 14.0, 30.0, 28.0), 6.0, ink);
        }
        if focused {
            self.arc(center, 15.0, 0.0, TAU, 0.85, ACCENT);
        }
        match action {
            UiAction::ToggleControls => {
                for dy in [-6.0, 0.0, 6.0] {
                    self.line([x - 7.0, y + dy], [x + 7.0, y + dy], ink, 0.92);
                }
                if !toggled {
                    self.line([x - 7.0, y + 8.0], [x + 7.0, y - 8.0], ACCENT, 0.92);
                }
            }
            UiAction::Minimize => self.line([x - 6.0, y + 3.0], [x + 6.0, y + 3.0], ink, 1.0),
            UiAction::ToggleMaximize => {
                self.square([x - 6.0, y - 6.0], [x + 6.0, y + 6.0], ink);
                if toggled {
                    self.line([x - 2.0, y - 9.0], [x + 9.0, y - 9.0], ink, 0.9);
                    self.line([x + 9.0, y - 9.0], [x + 9.0, y + 2.0], ink, 0.9);
                }
            }
            UiAction::Close => {
                self.line([x - 5.0, y - 5.0], [x + 5.0, y + 5.0], ink, 1.0);
                self.line([x + 5.0, y - 5.0], [x - 5.0, y + 5.0], ink, 1.0);
            }
            _ => {}
        }
    }

    fn square(&mut self, start: [f32; 2], end: [f32; 2], color: [f32; 3]) {
        let points = [start, [end[0], start[1]], end, [start[0], end[1]], start];
        for side in points.windows(2) {
            self.line(side[0], side[1], color, 0.91);
        }
    }

    fn nav_icon(&mut self, center: [f32; 2], action: UiAction, color: [f32; 3]) {
        let [x, y] = center;
        match action {
            UiAction::Guide => {
                self.arc(center, 7.1, 0.0, TAU, 0.92, color);
                self.line([x - 4.0, y + 4.0], [x + 4.0, y - 4.0], color, 1.1);
                self.point([x + 3.0, y - 3.0], 1.7, TEXT);
            }
            UiAction::Flight => {
                let path = [
                    [x - 6.0, y + 5.0],
                    [x + 7.0, y - 6.0],
                    [x + 3.0, y + 8.0],
                    [x, y + 2.0],
                    [x - 6.0, y + 5.0],
                ];
                for edge in path.windows(2) {
                    self.line(edge[0], edge[1], color, 0.9);
                }
            }
            UiAction::OpenUniverse => {
                self.arc(center, 5.5, 0.0, TAU, 0.92, color);
                self.line([x - 9.0, y + 4.0], [x + 9.0, y - 4.0], color, 0.90);
                self.point([x + 8.0, y - 6.0], 1.15, color);
            }
            UiAction::OpenCapture => {
                self.square([x - 8.0, y - 5.0], [x + 8.0, y + 6.0], color);
                self.arc([x + 1.0, y + 0.5], 3.1, 0.0, TAU, 0.82, color);
                self.line([x - 5.0, y - 7.0], [x - 1.0, y - 7.0], color, 0.9);
            }
            UiAction::OpenDeepField => {
                self.logo(center, 8.0, color);
            }
            UiAction::OpenStudio => {
                self.line([x - 6.0, y + 6.0], [x + 5.0, y - 5.0], color, 0.95);
                for position in [[x + 6.0, y - 6.0], [x - 4.0, y - 4.0], [x + 4.0, y + 4.0]] {
                    self.line(
                        [position[0] - 2.0, position[1]],
                        [position[0] + 2.0, position[1]],
                        color,
                        0.78,
                    );
                    self.line(
                        [position[0], position[1] - 2.0],
                        [position[0], position[1] + 2.0],
                        color,
                        0.78,
                    );
                }
            }
            UiAction::Controls => {
                for (offset, line) in [(-5.0, -2.0), (0.0, 3.0), (5.0, -2.0)] {
                    self.line([x + offset, y - 7.0], [x + offset, y + 7.0], color, 0.9);
                    self.line(
                        [x + offset - 2.0, y + line],
                        [x + offset + 2.0, y + line],
                        color,
                        0.98,
                    );
                }
            }
            UiAction::Keyboard => {
                self.square([x - 8.0, y - 5.0], [x + 8.0, y + 5.0], color);
                for i in -1..=1 {
                    self.point([x + i as f32 * 4.0, y - 1.7], 1.0, color);
                }
                self.line([x - 3.0, y + 2.0], [x + 3.0, y + 2.0], color, 0.9);
            }
            UiAction::Mouse => {
                self.arc([x, y - 2.0], 4.6, PI, PI, 0.87, color);
                self.arc([x, y + 3.0], 4.6, 0.0, PI, 0.87, color);
                for side in [-4.6, 4.6] {
                    self.line([x + side, y - 2.0], [x + side, y + 3.0], color, 0.87);
                }
                self.line([x, y - 5.2], [x, y - 1.5], color, 1.02);
            }
            UiAction::Display => {
                self.square([x - 8.0, y - 6.0], [x + 8.0, y + 4.0], color);
                self.line([x, y + 4.0], [x, y + 8.0], color, 0.9);
                self.line([x - 4.0, y + 8.0], [x + 4.0, y + 8.0], color, 0.9);
            }
            UiAction::About => {
                self.arc(center, 7.2, 0.0, TAU, 0.93, color);
                self.point([x, y - 3.0], 1.28, color);
                self.line([x, y], [x, y + 4.0], color, 0.95);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn particle_controls_are_focusable_and_caption_buttons_exclude_drag() {
        let mut interface = Interface::new();
        let layout = interface.layout(1040, 690, 96, &UiStatus::default());
        assert_eq!(layout.caption_hit([220.0, 22.0]), CaptionHit::Drag);
        assert_eq!(layout.action_at([1020.0, 22.0]), Some(UiAction::Close));
        assert_eq!(layout.caption_hit([1020.0, 22.0]), CaptionHit::Client);
        interface.focus_next(&layout, false);
        assert_eq!(
            interface.focused_action(&layout),
            Some(UiAction::ToggleMenu)
        );
        interface.focus_next(&layout, true);
        assert_eq!(interface.focused_action(&layout), Some(UiAction::Close));
    }

    #[test]
    fn travel_and_space_labels_agree_with_accessibility_descriptions() {
        let mut interface = Interface::new();
        interface.set_motion_enabled(false);
        let status = UiStatus::default();
        let guide = interface.layout(640, 480, 96, &status);
        assert!(guide.description.starts_with("Travel guide step"));
        assert!(
            guide
                .controls
                .iter()
                .any(|control| { control.action == UiAction::Flight && control.label == "Travel" })
        );
        interface.activate(UiAction::Flight);
        let travel = interface.layout(640, 480, 96, &status);
        assert!(travel.description.starts_with("Travel. Manual travel."));
        interface.activate(UiAction::OpenNavigation);
        let navigation = interface.layout(640, 480, 96, &status);
        assert!(
            navigation
                .description
                .starts_with("Navigation. Travel speed")
        );
        assert!(navigation.controls.iter().any(|control| {
            control.action == UiAction::BackToFlight && control.label == "‹ Travel"
        }));
        interface.activate(UiAction::Mouse);
        let mouse = interface.layout(640, 480, 96, &status);
        assert!(mouse.description.contains("over the space view"));
        interface.activate(UiAction::OpenStudio);
        let studio = interface.layout(640, 480, 96, &status);
        assert!(
            studio
                .description
                .starts_with("Formation studio. Travel paused.")
        );
        interface.activate(UiAction::ToggleMenu);
        let hidden = interface.layout(640, 480, 96, &status);
        assert!(hidden.description.starts_with("PixShell space view."));
    }

    #[test]
    fn guide_starts_pauses_and_replays_independently_of_flight() {
        let mut ui = Interface::new();
        assert!(ui.guide_playing);
        for _ in 0..111 {
            ui.tick(0.1);
        }
        assert_eq!(ui.guide_step, 1);
        ui.activate(UiAction::PauseGuide);
        let clock = ui.guide_seconds;
        for _ in 0..20 {
            ui.tick(0.1);
        }
        assert_eq!(ui.guide_seconds, clock);
        ui.activate(UiAction::SkipGuide);
        assert!(ui.expanded);
        assert_eq!(ui.transition.unwrap().target.page, Page::Flight);
        ui.activate(UiAction::ReplayGuide);
        assert!(ui.expanded && ui.guide_playing);
        assert_eq!(ui.guide_step, 0);
    }

    #[test]
    fn the_guide_wraps_automatically_and_on_manual_steps() {
        let mut ui = Interface::new();
        ui.activate(UiAction::PreviousGuide);
        assert_eq!(ui.guide_step, GUIDE.len() - 1);
        ui.activate(UiAction::NextGuide);
        assert_eq!(ui.guide_step, 0);
        ui.activate(UiAction::PreviousGuide);
        for _ in 0..4 {
            ui.tick(0.2);
        }
        ui.guide_seconds = GUIDE_STEP_TIME - 0.1;
        ui.tick(0.125);
        assert_eq!(ui.guide_step, 0);
        assert_eq!(ui.view.index, GUIDE.len() - 1);
        assert!(ui.guide_playing);
        for _ in 0..2 {
            ui.tick(0.2);
        }
        assert_eq!(ui.view.index, 0);
        assert_eq!(ui.guide_seconds, 0.0);
    }

    fn finish_transition(ui: &mut Interface) {
        for _ in 0..4 {
            ui.tick(0.2);
        }
    }

    #[test]
    fn guide_document_and_shortcut_pages_keep_the_outgoing_view_until_the_center() {
        let mut ui = Interface::new();
        let mut status = UiStatus::default();
        ui.activate(UiAction::NextGuide);
        ui.tick(0.19);
        assert_eq!(ui.view, View::new(Page::Guide, 0));
        ui.tick(0.2);
        assert_eq!(ui.view, View::new(Page::Guide, 1));
        finish_transition(&mut ui);
        ui.activate(UiAction::ReplayGuide);
        assert_eq!(ui.view.index, 1);
        finish_transition(&mut ui);
        assert_eq!(ui.view, View::new(Page::Guide, 0));

        ui.activate(UiAction::About);
        finish_transition(&mut ui);
        ui.activate(UiAction::Open(UiLink::Documentation));
        assert_eq!(ui.view.page, Page::About);
        finish_transition(&mut ui);
        let layout = ui.layout(840, 620, 96, &status);
        let first = layout.document_lines;
        assert!(
            layout
                .controls
                .iter()
                .any(|control| control.action == UiAction::NextDocument)
        );
        ui.activate(UiAction::NextDocument);
        ui.tick(0.19);
        assert_eq!(ui.layout(840, 620, 96, &status).document_lines, first);
        ui.tick(0.2);
        assert_ne!(ui.layout(840, 620, 96, &status).document_lines, first);
        finish_transition(&mut ui);
        ui.activate(UiAction::PreviousDocument);
        finish_transition(&mut ui);
        assert_eq!(ui.view.index, 0);
        ui.activate(UiAction::Back);
        assert_eq!(ui.view.page, Page::Document(UiLink::Documentation));
        finish_transition(&mut ui);
        assert_eq!(ui.view.page, Page::About);

        status.bindings = (0..21)
            .map(|row| (format!("Action {row}"), "K".into()))
            .collect();
        ui.activate(UiAction::Keyboard);
        finish_transition(&mut ui);
        assert!(
            ui.layout(840, 620, 96, &status)
                .controls
                .iter()
                .any(|control| control.action == UiAction::Rebind(0))
        );
        ui.activate(UiAction::NextBindings);
        ui.tick(0.19);
        assert!(
            ui.layout(840, 620, 96, &status)
                .moving_controls
                .iter()
                .any(|control| control.action == UiAction::Rebind(0))
        );
        finish_transition(&mut ui);
        assert_eq!(ui.view.index, ui.binding_rows);
        ui.activate(UiAction::PreviousBindings);
        finish_transition(&mut ui);
        assert_eq!(ui.view.index, 0);
    }

    #[test]
    fn rapid_retargeting_and_reversal_keep_the_rendered_radius() {
        let mut ui = Interface::new();
        ui.activate(UiAction::Flight);
        ui.tick(0.12);
        let openness = ui.transition.unwrap().openness;
        ui.activate(UiAction::About);
        assert_eq!(ui.transition.unwrap().openness, openness);
        assert_eq!(ui.view.page, Page::Guide);
        ui.activate(UiAction::Guide);
        assert_eq!(ui.transition.unwrap().openness, openness);
        assert!(!ui.transition.unwrap().collapsing);
        finish_transition(&mut ui);
        assert_eq!(ui.view.page, Page::Guide);

        ui.activate(UiAction::Flight);
        for _ in 0..2 {
            ui.tick(0.2);
        }
        assert_eq!(ui.view.page, Page::Flight);
        let openness = ui.transition.unwrap().openness;
        ui.activate(UiAction::Keyboard);
        assert_eq!(ui.transition.unwrap().openness, openness);
        assert!(ui.transition.unwrap().collapsing);
        finish_transition(&mut ui);
        assert_eq!(ui.view.page, Page::Keyboard);
    }

    #[test]
    fn queued_input_from_an_old_layout_can_still_retarget_but_cannot_invoke_its_panel() {
        let mut ui = Interface::new();
        let status = UiStatus::default();
        let guide = ui.layout(840, 620, 96, &status);
        ui.focus_control(&guide, Some(UiAction::NextGuide));
        ui.activate(UiAction::About);
        assert_eq!(ui.focused_action(&guide), None);
        assert!(!ui.action_is_available(&guide, UiAction::NextGuide));
        assert!(!ui.action_is_available(&guide, UiAction::ReplayGuide));
        assert!(ui.action_is_available(&guide, UiAction::Flight));
        assert!(ui.action_is_available(&guide, UiAction::ToggleControls));
        ui.focus_next(&guide, false);
        assert!(ui.focused_action(&guide).is_some());

        ui.set_motion_enabled(false);
        assert_eq!(ui.view.page, Page::About);
        assert!(!ui.action_is_available(&guide, UiAction::NextGuide));
        ui.activate(UiAction::ToggleMenu);
        assert!(!ui.action_is_available(&guide, UiAction::Flight));
        assert!(ui.action_is_available(&guide, UiAction::ToggleControls));
    }

    #[test]
    fn external_destinations_restore_their_own_panel_and_fire_once() {
        let mut ui = Interface::new();
        ui.activate(UiAction::About);
        finish_transition(&mut ui);
        for (link, command) in [
            (UiLink::Community, UiCommand::OpenCommunity),
            (UiLink::Github, UiCommand::OpenGithub),
            (UiLink::Store, UiCommand::OpenStore),
        ] {
            ui.activate(UiAction::Open(link));
            ui.tick(0.2);
            assert_eq!(ui.take_command(), None);
            ui.tick(0.2);
            assert_eq!(ui.take_command(), Some(command));
            finish_transition(&mut ui);
            assert_eq!(ui.take_command(), None);
            assert_eq!(ui.view.page, Page::About);
        }
        ui.activate(UiAction::Open(UiLink::Privacy));
        finish_transition(&mut ui);
        ui.activate(UiAction::OpenWebPolicies);
        assert_eq!(ui.take_command(), None);
        finish_transition(&mut ui);
        assert_eq!(ui.take_command(), Some(UiCommand::OpenWebPolicies));
        assert_eq!(ui.view.page, Page::Document(UiLink::Privacy));
    }

    #[test]
    fn about_keeps_community_and_existing_links_accessible_in_a_narrow_window() {
        let mut ui = Interface::new();
        let status = UiStatus::default();
        ui.activate(UiAction::About);
        finish_transition(&mut ui);

        let layout = ui.layout(480, 540, 96, &status);
        let links: Vec<_> = layout
            .controls
            .iter()
            .filter(|control| matches!(control.action, UiAction::Open(_)))
            .collect();
        assert_eq!(
            links
                .iter()
                .map(|control| control.action)
                .collect::<Vec<_>>(),
            UiLink::PROJECT
                .into_iter()
                .chain(UiLink::POLICIES)
                .map(UiAction::Open)
                .collect::<Vec<_>>()
        );
        assert!(links.iter().all(|control| {
            control.rect.bottom < 540.0
                && ui.action_is_available(&layout, control.action)
                && layout.action_at(control.rect.center()) == Some(control.action)
        }));
        let community = links
            .iter()
            .find(|control| control.action == UiAction::Open(UiLink::Community))
            .unwrap();
        assert_eq!(community.label, "Community");
        assert!(layout.description.contains("community"));
        assert!(layout.description.contains("Policies"));
        assert!(links[4].rect.bottom < links[5].rect.top);
        assert!(
            !layout
                .controls
                .iter()
                .any(|control| { control.action == UiAction::CycleInterfaceScale })
        );

        let wide = ui.layout(1200, 780, 96, &status);
        let links: Vec<_> = wide
            .controls
            .iter()
            .filter(|control| matches!(control.action, UiAction::Open(_)))
            .collect();
        assert!(links[0].rect.right < links[5].rect.left);
        assert_eq!(links[0].rect.top, links[5].rect.top);
    }

    #[test]
    fn controls_children_keep_their_parent_highlight_and_return_focus() {
        let mut ui = Interface::new();
        let status = UiStatus {
            interface_scale: InterfaceScale::Largest,
            bindings: vec![("Fly forward".into(), "W".into())],
            ..UiStatus::default()
        };
        ui.activate(UiAction::Controls);
        finish_transition(&mut ui);
        for (action, page) in [
            (UiAction::Keyboard, Page::Keyboard),
            (UiAction::Mouse, Page::Mouse),
        ] {
            let layout = ui.layout(480, 360, 96, &status);
            assert_eq!(layout.view.page, Page::Controls);
            ui.focus_control(&layout, Some(action));
            assert_eq!(ui.focused_action(&layout), Some(action));
            ui.activate(action);
            assert!(!ui.action_is_available(&layout, action));
            finish_transition(&mut ui);
            let child = ui.layout(480, 360, 96, &status);
            assert_eq!(child.view.page, page);
            assert_eq!(child.view.page.action(), UiAction::Controls);
            assert_eq!(ui.focused_action(&child), Some(UiAction::BackToControls));
            if action == UiAction::Mouse {
                assert!(child.description.contains(MOUSE_HELP));
            } else {
                assert!(ui.action_is_available(&child, UiAction::Rebind(0)));
            }
            ui.activate(UiAction::BackToControls);
            finish_transition(&mut ui);
            let returned = ui.layout(480, 360, 96, &status);
            assert_eq!(ui.focused_action(&returned), Some(action));
        }
    }

    #[test]
    fn universe_children_switch_between_the_section_wheel_and_compact_panel() {
        let mut ui = Interface::new();
        ui.set_motion_enabled(false);
        let status = UiStatus::default();
        ui.activate(UiAction::OpenUniverse);
        for (size, design) in [
            ([1280, 720], ControlDesign::SecondaryRadial),
            ([640, 480], ControlDesign::Button),
        ] {
            let [width, height] = size;
            let layout = ui.layout(width, height, 96, &status);
            assert_eq!(layout.view.page, Page::Universe);
            let wheel = design == ControlDesign::SecondaryRadial;
            assert_eq!(
                ui.action_is_available(&layout, UiAction::ToggleSection),
                wheel
            );
            for action in [UiAction::OpenDeepField, UiAction::OpenStudio] {
                let mut matches = layout
                    .controls
                    .iter()
                    .filter(|control| control.action == action);
                let control = matches.next().unwrap();
                assert_eq!(control.design, design);
                assert_eq!(layout.action_at(control.rect.center()), Some(action));
                assert!(matches.next().is_none());
            }
            ui.focus_control(&layout, Some(UiAction::OpenDeepField));
            ui.activate(UiAction::OpenDeepField);
            let field = ui.layout(width, height, 96, &status);
            assert_eq!(field.view.page.action(), UiAction::OpenUniverse);
            assert_eq!(ui.focused_action(&field), Some(UiAction::BackToUniverse));
            ui.activate(UiAction::BackToUniverse);
            let returned = ui.layout(width, height, 96, &status);
            assert_eq!(ui.focused_action(&returned), Some(UiAction::OpenDeepField));
        }
    }

    #[test]
    fn collapsing_the_section_moves_its_own_controls_and_restores_the_same_paths() {
        let mut ui = Interface::new();
        let status = UiStatus::default();
        ui.set_motion_enabled(false);
        ui.activate(UiAction::OpenUniverse);
        ui.set_motion_enabled(true);
        let opened = ui.layout(1280, 720, 96, &status);
        ui.focus_control(&opened, Some(UiAction::ToggleSection));
        ui.activate(UiAction::ToggleSection);
        ui.tick(0.10);
        let closing = ui.layout(1280, 720, 96, &status);
        assert!(closing.moving_controls.iter().any(|control| {
            control.action == UiAction::OpenStudio
                && control.design == ControlDesign::SecondaryRadial
        }));
        assert!(closing.controls.iter().any(|control| {
            control.action == UiAction::OpenStudio && control.design == ControlDesign::Button
        }));
        assert!(closing.contains_panel(closing.panel.unwrap().center()));
        assert_eq!(ui.focused_action(&closing), Some(UiAction::ToggleSection));
        finish_transition(&mut ui);
        let collapsed = ui.layout(1280, 720, 96, &status);
        assert!(collapsed.moving_controls.is_empty());
        assert!(collapsed.controls.iter().any(|control| {
            control.action == UiAction::ToggleSection
                && control.label == "Expand Universe navigation"
        }));
        ui.activate(UiAction::Controls);
        finish_transition(&mut ui);
        let controls = ui.layout(1280, 720, 96, &status);
        assert!(controls.controls.iter().any(|control| {
            control.action == UiAction::Keyboard && control.design == ControlDesign::SecondaryRadial
        }));
        ui.activate(UiAction::OpenUniverse);
        finish_transition(&mut ui);
        ui.activate(UiAction::ToggleSection);
        ui.set_motion_enabled(false);
        let reopened = ui.layout(1280, 720, 96, &status);
        assert!(reopened.controls.iter().any(|control| {
            control.action == UiAction::OpenStudio
                && control.design == ControlDesign::SecondaryRadial
        }));
        assert!(reopened.moving_controls.is_empty());
    }

    #[test]
    fn short_and_high_dpi_windows_keep_every_panel_control_inside_the_render_area() {
        let mut ui = Interface::new();
        ui.set_motion_enabled(false);
        let mut status = UiStatus {
            bindings: (0..21)
                .map(|row| (format!("Action {row}"), "K".into()))
                .collect(),
            ..UiStatus::default()
        };
        let viewports = [
            (320, 240, 96),
            (480, 360, 96),
            (480, 540, 96),
            (640, 360, 144),
            (640, 480, 96),
            (960, 600, 192),
            (480, 900, 192),
            (1280, 960, 192),
            (3440, 1440, 120),
            (3840, 2160, 192),
        ];
        let cases = viewports.into_iter().flat_map(|viewport| {
            [
                InterfaceScale::Small,
                InterfaceScale::Standard,
                InterfaceScale::Large,
                InterfaceScale::Largest,
            ]
            .map(|scale| (viewport, scale))
        });
        for ((width, height, dpi), scale) in cases {
            status.interface_scale = scale;
            for action in [
                UiAction::Guide,
                UiAction::Flight,
                UiAction::OpenNavigation,
                UiAction::OpenCapture,
                UiAction::OpenUniverse,
                UiAction::OpenDeepField,
                UiAction::Controls,
                UiAction::Keyboard,
                UiAction::Mouse,
                UiAction::Display,
                UiAction::About,
                UiAction::Open(UiLink::Documentation),
            ] {
                ui.activate(action);
                let layout = ui.layout(width, height, dpi, &status);
                let panel = layout.panel.unwrap();
                assert!(
                    panel.right <= width as f32 + 0.01 && panel.bottom <= height as f32 + 0.01,
                    "{action:?} at {width}×{height}, {dpi} DPI, {scale:?}"
                );
                assert!(
                    layout.controls.iter().all(|control| {
                        let rect = control.rect;
                        rect.left >= 0.0
                            && rect.top >= 0.0
                            && rect.right <= width as f32 + 0.01
                            && rect.bottom <= height as f32 + 0.01
                    }),
                    "{action:?} controls at {width}×{height}, {dpi} DPI, {scale:?}"
                );
                let dial: Vec<_> = layout
                    .controls
                    .iter()
                    .filter(|control| {
                        matches!(
                            control.design,
                            ControlDesign::Radial
                                | ControlDesign::SecondaryRadial
                                | ControlDesign::SecondaryAnchor,
                        )
                    })
                    .collect();
                let section_count =
                    if layout.section_visible && layout.view.page.section().is_some() {
                        3
                    } else {
                        0
                    };
                assert_eq!(dial.len(), MENU_PAGES.len() + 1 + section_count);
                for (i, control) in dial.iter().enumerate() {
                    let rect = control.rect;
                    assert_eq!(layout.action_at(rect.center()), Some(control.action));
                    assert!(rect.right < panel.left && rect.top > layout.caption.bottom);
                    assert!(dial[..i].iter().all(|other| {
                        rect.right <= other.rect.left
                            || other.rect.right <= rect.left
                            || rect.bottom <= other.rect.top
                            || other.rect.bottom <= rect.top
                    }));
                }
            }
            status.live = true;
            status.live_controls_ready = true;
            status.release = ReleaseStatus::Current;
            let layout = ui.layout(width, height, dpi, &status);
            let returned = layout
                .controls
                .iter()
                .find(|control| control.action == UiAction::ReturnNative)
                .unwrap();
            let right_controls = layout
                .controls
                .iter()
                .find(|control| control.action == UiAction::ToggleControls)
                .unwrap();
            assert!(
                returned.rect.right < right_controls.rect.left,
                "Live controls at {width}×{height}, {dpi} DPI, {scale:?}"
            );
            let live = layout.live_bounds.unwrap();
            assert!(live.top >= layout.caption.bottom);
            assert_eq!(live.right, width as f32);
            assert_eq!(live.bottom, height as f32);
            status.live = false;
        }
    }

    #[test]
    fn guide_reflows_every_step_without_overlapping_controls() {
        let mut ui = Interface::new();
        ui.set_motion_enabled(false);
        let status = UiStatus::default();
        for step in GUIDE {
            let layout = ui.layout(480, 360, 144, &status);
            let text = layout.guide_text.unwrap();
            assert_eq!(text.body.join(" "), step.body);
            let panel = layout.panel.unwrap();
            assert!(panel.bottom <= 360.01);
            let progress = panel.height() / layout.scale - 72.0;
            assert!(text.body_top() + text.body.len() as f32 * 22.0 < progress);
            ui.activate(UiAction::NextGuide);
        }
    }

    #[test]
    fn resizing_the_shortcut_page_preserves_the_focused_key_and_separates_its_footer() {
        let mut ui = Interface::new();
        ui.set_motion_enabled(false);
        let status = UiStatus {
            bindings: (0..21)
                .map(|row| (format!("Action {row}"), "K".into()))
                .collect(),
            ..UiStatus::default()
        };
        ui.activate(UiAction::Keyboard);
        ui.layout(840, 900, 96, &status);
        ui.activate(UiAction::NextBindings);
        let tall = ui.layout(840, 900, 96, &status);
        ui.focus_control(&tall, Some(UiAction::Rebind(13)));
        assert_eq!(ui.focused_action(&tall), Some(UiAction::Rebind(13)));
        let short = ui.layout(840, 540, 96, &status);
        assert_eq!(ui.focused_action(&short), Some(UiAction::Rebind(13)));
        assert_eq!(ui.view.index, 12);
        let footer = short.panel.unwrap().bottom - 84.0 * short.scale;
        assert!(
            short
                .controls
                .iter()
                .filter(|control| matches!(control.action, UiAction::Rebind(_)))
                .all(|control| control.rect.bottom < footer)
        );
    }

    #[test]
    fn live_opens_after_the_native_menu_collapses_and_returns_to_the_same_page() {
        let mut ui = Interface::new();
        let status = UiStatus::default();
        ui.activate(UiAction::About);
        finish_transition(&mut ui);
        ui.activate(UiAction::Open(UiLink::Website));
        ui.tick(0.2);
        assert_eq!(ui.take_command(), None);
        assert!(!ui.layout(840, 620, 96, &status).moving_controls.is_empty());
        finish_transition(&mut ui);
        assert_eq!(ui.take_command(), Some(UiCommand::OpenLive));
        assert_eq!(ui.opening, 0.0);
        ui.return_from_live();
        ui.tick(0.2);
        assert!(ui.opening > 0.0 && ui.opening < 1.0);
        finish_transition(&mut ui);
        assert_eq!(ui.view.page, Page::About);
        assert_eq!(ui.opening, 1.0);
        assert!(
            ui.layout(840, 620, 96, &status)
                .controls
                .iter()
                .any(|control| control.action == UiAction::Open(UiLink::Website))
        );
    }

    #[test]
    fn reduced_motion_commits_navigation_and_dispatches_pending_links_once() {
        let mut ui = Interface::new();
        ui.activate(UiAction::About);
        ui.tick(0.12);
        ui.set_motion_enabled(false);
        assert_eq!(ui.view.page, Page::About);
        assert!(ui.transition.is_none());
        ui.activate(UiAction::Open(UiLink::Github));
        assert_eq!(ui.take_command(), Some(UiCommand::OpenGithub));
        assert_eq!(ui.take_command(), None);
        ui.activate(UiAction::Open(UiLink::Website));
        ui.tick(0.0);
        assert_eq!(ui.opening, 0.0);
        assert_eq!(ui.take_command(), Some(UiCommand::OpenLive));
        ui.return_from_live();
        assert_eq!(ui.opening, 1.0);
    }

    #[test]
    fn caption_controls_hide_and_restore_the_surface_and_keep_guide_state() {
        let status = UiStatus::default();
        let mut ui = Interface::new();
        ui.activate(UiAction::NextGuide);
        ui.activate(UiAction::PauseGuide);
        let layout = ui.layout(1040, 690, 96, &status);
        assert_eq!(
            layout.action_at([870.0, 23.0]),
            Some(UiAction::ToggleControls)
        );
        assert_eq!(
            ui.activate(UiAction::ToggleControls),
            Some(UiCommand::ToggleControls)
        );
        ui.activate(UiAction::ToggleMenu);
        for _ in 0..3 {
            ui.tick(0.2);
        }
        let layout = ui.layout(1040, 690, 96, &status);
        assert!(layout.panel.is_none());
        assert_eq!(layout.controls.len(), 4);
        assert_eq!(layout.controls[0].label, "Show controls");
        ui.activate(UiAction::ToggleMenu);
        for _ in 0..3 {
            ui.tick(0.2);
        }
        let layout = ui.layout(1040, 690, 96, &status);
        assert!(layout.panel.is_some());
        assert_eq!(ui.guide_step, 1);
        assert!(!ui.guide_playing);
    }

    #[test]
    fn native_caption_remains_available_before_the_web_caption_takes_ownership() {
        let mut interface = Interface::new();
        let status = UiStatus {
            live: true,
            release: ReleaseStatus::Current,
            ..UiStatus::default()
        };
        let layout = interface.layout(1040, 690, 96, &status);
        let bounds = layout
            .live_bounds
            .expect("Published web content has bounds");
        assert_eq!(
            [bounds.left, bounds.top, bounds.right, bounds.bottom],
            [0.0, LIVE_CAPTION + 1.0, 1040.0, 690.0]
        );
        assert_eq!(
            layout.action_at([200.0, 20.0]),
            Some(UiAction::ReturnNative)
        );
        assert_eq!(layout.controls.len(), 4);
        assert!(!layout.contains_panel([246.0, 185.0]));
    }

    #[test]
    fn ready_web_caption_owns_the_entire_client_area_at_each_scale() {
        let mut interface = Interface::new();
        let mut status = UiStatus {
            live: true,
            live_controls_ready: true,
            live_owns_caption: true,
            release: ReleaseStatus::Current,
            ..UiStatus::default()
        };
        for (width, height, dpi) in [(320, 240, 96), (640, 480, 144), (3440, 1440, 192)] {
            let layout = interface.layout(width, height, dpi, &status);
            let bounds = layout.live_bounds.unwrap();
            assert!(layout.web_caption);
            assert_eq!(
                [bounds.left, bounds.top, bounds.right, bounds.bottom],
                [0.0, 0.0, width as f32, height as f32]
            );
            assert!(layout.controls.is_empty());
            assert_eq!(layout.caption_hit([192.0, 25.0]), CaptionHit::Client);
        }
        status.live_failed = true;
        let failed = interface.layout(640, 480, 96, &status);
        assert!(!failed.web_caption);
        assert!(failed.live_bounds.is_none());
        assert_eq!(
            failed.action_at([200.0, 20.0]),
            Some(UiAction::ReturnNative)
        );
    }

    #[test]
    fn unpublished_live_view_keeps_return_without_a_browser_target() {
        let mut interface = Interface::new();
        let status = UiStatus {
            live: true,
            live_failed: true,
            ..UiStatus::default()
        };
        let layout = interface.layout(1040, 690, 96, &status);
        assert!(layout.live_bounds.is_none());
        assert!(layout.description.contains("not published yet"));
        assert!(
            layout
                .controls
                .iter()
                .all(|control| control.action != UiAction::OpenWebsiteInBrowser)
        );
        assert_eq!(
            interface.activate(UiAction::ReturnNative),
            Some(UiCommand::ReturnNative)
        );
    }

    #[test]
    fn compact_live_caption_keeps_a_full_height_return_and_native_maximize_target() {
        let mut interface = Interface::new();
        let status = UiStatus {
            live: true,
            live_controls_ready: true,
            release: ReleaseStatus::Current,
            ..UiStatus::default()
        };
        for (width, height, return_width) in [(480, 360, 128.0), (1920, 1032, 176.0)] {
            let layout = interface.layout(width, height, 96, &status);
            assert_eq!(layout.caption.bottom, 62.0);
            assert_eq!(layout.live_bounds.unwrap().top, 63.0);
            let button = layout
                .controls
                .iter()
                .find(|control| control.action == UiAction::ReturnNative)
                .unwrap();
            assert_eq!(button.rect.width(), return_width);
            assert_eq!(button.rect.height(), 42.0);
            assert_eq!(
                layout.action_at(button.rect.center()),
                Some(UiAction::ReturnNative)
            );
            let max = layout
                .controls
                .iter()
                .find(|control| control.action == UiAction::ToggleMaximize)
                .unwrap();
            let point = max.rect.center();
            assert_eq!(layout.caption_hit(point), CaptionHit::Maximize);
            assert_eq!(
                caption_hit_after_resize(width, height, 96, status.interface_scale, true, point),
                CaptionHit::Maximize
            );
        }
    }

    #[test]
    fn interface_scale_changes_the_menu_and_live_caption_with_the_same_client_size() {
        let mut interface = Interface::new();
        interface.set_motion_enabled(false);
        interface.activate(UiAction::Display);
        let mut status = UiStatus {
            renderer: Some(ExecutionMode::Cpu),
            ..UiStatus::default()
        };
        let standard = interface.layout(1920, 1032, 96, &status);
        status.interface_scale = InterfaceScale::Largest;
        let larger = interface.layout(1920, 1032, 96, &status);
        assert_eq!(standard.physical_size, larger.physical_size);
        assert_eq!(larger.scale, 1.5);
        let control = larger
            .controls
            .iter()
            .find(|control| control.action == UiAction::CycleInterfaceScale)
            .unwrap();
        assert_eq!(control.label, "Interface scale 150%");
        assert!(interface.action_is_available(&larger, control.action));
        assert_eq!(
            interface.activate(control.action),
            Some(UiCommand::CycleInterfaceScale)
        );
        let compact = interface.layout(480, 360, 144, &status);
        let display = compact.display.as_ref().unwrap();
        assert_eq!(display.frame, "480 × 360 px");
        assert_eq!(display.window_minimum, "640 × 480 logical px");
        assert_eq!(display.windows_scale, "150%");
        assert_eq!(display.renderer, "Software (CPU)");
        assert!(display.limited_by_window);
        assert!(compact.description.contains("Physical frame 480 × 360 px"));
        assert!(
            compact
                .description
                .contains("Normal window minimum 640 × 480 logical px")
        );
        assert!(compact.description.contains("Windows scale 150%"));
        assert!(compact.description.contains("Interface scale 150%"));
        status.live = true;
        status.release = ReleaseStatus::Current;
        let live = interface.layout(1920, 1032, 96, &status);
        assert_eq!(live.caption.bottom, 93.0);
        assert_eq!(live.live_bounds.unwrap().top, 94.0);
        let compact = interface.layout(480, 360, 96, &status);
        assert_eq!(compact.caption.bottom, 62.0);
        assert_eq!(compact.live_bounds.unwrap().bottom, 360.0);
    }

    #[test]
    fn normal_window_minimum_leaves_room_for_the_live_web_viewport() {
        let mut interface = Interface::new();
        for dpi in [96, 120, 144, 192] {
            let [width, height] = MIN_WINDOW_DIP.map(|dip| (dip as u32 * dpi + 48) / 96);
            for interface_scale in [
                InterfaceScale::Small,
                InterfaceScale::Standard,
                InterfaceScale::Large,
                InterfaceScale::Largest,
            ] {
                let status = UiStatus {
                    live: true,
                    release: ReleaseStatus::Current,
                    interface_scale,
                    ..UiStatus::default()
                };
                let layout = interface.layout(width, height, dpi, &status);
                let bounds = layout.live_bounds.unwrap();
                let css_scale = 96.0 / dpi as f32;
                assert!(bounds.top > layout.caption.bottom);
                assert!(bounds.width() * css_scale >= 384.0);
                assert!(bounds.height() * css_scale >= 360.0);
            }
        }
    }

    #[test]
    fn singularity_moves_the_existing_page_particles_toward_the_dial() {
        let status = UiStatus::default();
        let mut interface = Interface::new();
        let layout = interface.layout(1040, 690, 96, &status);
        let mut original = Vec::new();
        interface.draw(&layout, &status, &mut original).unwrap();

        interface.activate(UiAction::About);
        interface.tick(TRANSITION_TIME * 0.25);
        let moving_layout = interface.layout(1040, 690, 96, &status);
        assert!(moving_layout.action_at([568.0, 347.0]).is_none());
        let mut moving = Vec::new();
        interface
            .draw(&moving_layout, &status, &mut moving)
            .unwrap();
        assert_eq!(original.len(), moving.len());

        let distance = |star: &ProjectedStar| {
            (star.center[0] - layout.dial[0]).hypot(star.center[1] - layout.dial[1])
        };
        let original_last = original.last().unwrap();
        let moving_last = moving.last().unwrap();
        assert_eq!(original_last.radii, moving_last.radii);
        assert!((0.46..0.54).contains(&(distance(moving_last) / distance(original_last))));
    }

    #[test]
    fn document_pages_keep_paragraphs_together_when_they_fit() {
        let pages = document_pages(
            &[
                "First paragraph ends.".into(),
                "Second paragraph stays together.".into(),
            ],
            105.0,
            4,
        );
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].join(" "), "First paragraph ends.");
        assert_eq!(pages[1].join(" "), "Second paragraph stays together.");
    }
}

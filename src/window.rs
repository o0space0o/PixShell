use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::io::Write;
use std::mem::size_of;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    E_FAIL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_FAILED, WPARAM,
};
use windows::Win32::Graphics::Direct3D11::D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION;
use windows::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, MonitorFromRect, MonitorFromWindow, PAINTSTRUCT, ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TME_NONCLIENT,
    TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RID_INPUT, RIDEV_REMOVE, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Error, PCWSTR, Result, w};

use crate::accessibility;
use crate::camera::Camera;
use crate::interface::{
    CaptionHit, Interface, InterfaceScale, MIN_WINDOW_DIP, UiAction, UiCommand, UiLayout, UiRect,
    UiStatus, caption_hit_after_resize,
};
use crate::journey::Journey;
use crate::motion::Motion;
use crate::official::{self, Destination, LiveStatus, LiveView, ReleaseCheck};
use crate::registry::ExecutionMode;
use crate::render::ProjectedStar;
use crate::shortcuts::{Action, Bindings};
use crate::sky::{Sky, universe_seed};
use crate::{cpu, gpu};

const CLASS_NAME: PCWSTR = w!("PixShell astronomic viewport");
const FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_667);
const MOUSE_RADIANS_PER_COUNT: f64 = 0.002;
const INTERGALACTIC_SPEED_SCALE: f64 = 100_000.0;
const LONG_RANGE_SPEED_SCALE: f64 = 10_000_000.0;
const WM_MOUSELEAVE: u32 = 0x02a3;
const WM_NCMOUSELEAVE: u32 = 0x02a2;
const REFERENCE_DPI: u32 = 96;

fn client_area_animations_enabled() -> bool {
    let mut enabled = BOOL(1);
    // The animation flag writes one Win32 BOOL to the provided address.
    let result = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    result.is_ok() && enabled.as_bool()
}

pub fn run(mode: ExecutionMode, start_journey: bool) -> Result<()> {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? };
    let _apartment = official::Apartment::new()?;
    let window = Window::create()?;
    let mut renderer = Renderer::new(mode, window.handle)?;
    let loading_started = Instant::now();
    let seed = universe_seed();
    let catalog = Sky::seeded(seed);
    let (regions, galaxies, catalog_bytes) = catalog.catalog_stats();
    let _ = writeln!(
        std::io::stdout().lock(),
        "Loaded the starting galaxy catalog in {:.2} s ({galaxies} galaxies, {regions} regions, {:.2} GiB).",
        loading_started.elapsed().as_secs_f64(),
        catalog_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
    );
    let mut camera = Camera::default();
    let mut journey = Journey::new(seed);
    if start_journey {
        journey.toggle(&camera);
    }
    let mut interface = Interface::new();
    interface.set_motion_enabled(client_area_animations_enabled());
    let mut release = ReleaseCheck::start();
    let mut status = UiStatus {
        release: release.status(),
        renderer: Some(mode),
        ..UiStatus::default()
    };
    match InterfaceScale::load() {
        Ok(scale) => status.interface_scale = scale,
        Err(_) => status.notice = Some("Using the default interface scale.".into()),
    }
    match Bindings::load() {
        Ok(bindings) => {
            window.state.bindings.replace(bindings);
        }
        Err(error) => {
            status.notice = Some(format!("Shortcuts use defaults. {error}"));
        }
    }
    status.bindings = shortcut_rows(&window.state.bindings.borrow());
    let mut live = LiveView::new(window.handle);
    let mut stars = Vec::new();
    let mut live_stars = Vec::new();
    let mut live_sky_size = None;
    let mut native_seconds = 0.0;
    let mut last_frame = Instant::now();
    let mut has_frame = false;

    unsafe {
        let _ = ShowWindow(window.handle, SW_SHOW);
    }
    loop {
        if !window.pump_messages() {
            break;
        }
        if window.state.minimized.get() {
            has_frame = false;
            wait_for_input(u32::MAX)?;
            continue;
        }
        let now = Instant::now();
        let elapsed = now.duration_since(last_frame);
        if has_frame
            && elapsed < FRAME_INTERVAL
            && !window.state.reset.get()
            && !window.state.redraw.get()
        {
            let remaining = FRAME_INTERVAL - elapsed;
            wait_for_input(remaining.as_micros().div_ceil(1000) as u32)?;
            continue;
        }
        let seconds = if has_frame {
            elapsed.as_secs_f64().min(0.05)
        } else {
            FRAME_INTERVAL.as_secs_f64()
        };
        if window.state.animation_preference_changed.replace(false) {
            interface.set_motion_enabled(client_area_animations_enabled());
        }
        status.release = release.status();
        window.update_interface(&mut interface, &mut status, &mut live, &mut release);
        if !status.live {
            if has_frame {
                native_seconds += seconds;
            }
            window.state.step_flight(&mut camera, &mut journey, seconds);
            interface.tick(seconds);
            if let Some(command) = interface.take_command() {
                window.perform_command(
                    command,
                    &mut interface,
                    &mut status,
                    &mut live,
                    &mut release,
                );
            }
        }
        let (width, height) = window.dimensions()?;
        if width != 0 && height != 0 {
            status.journey_active = journey.is_active();
            status.speed_label = journey.speed_label();
            status.maximized = unsafe { IsZoomed(window.handle) }.as_bool();
            if status.live && status.release.verified() {
                status.live_failed = false;
                let live_status = live.status();
                status.live_controls_ready = live_status == LiveStatus::Ready;
                status.notice = match live_status {
                    LiveStatus::Loading => Some("Opening Live PixShell".into()),
                    LiveStatus::Failed(reason) => {
                        status.live_failed = true;
                        Some(reason)
                    }
                    LiveStatus::Ready => None,
                    LiveStatus::Idle => Some("Opening Live PixShell".into()),
                };
            }
            let dpi = window_dpi(window.handle);
            let layout = interface.layout(width, height, dpi, &status);
            if let Some(bounds) = layout.live_bounds {
                window.align_live(&mut live, &mut status, bounds);
            } else {
                window.state.live_bounds.set(None);
            }
            let native_motion = Motion::new(native_seconds);
            if status.live {
                if live_sky_size != Some([width, height]) {
                    catalog.project_at(&camera, width, height, &mut live_stars, native_motion);
                    live_sky_size = Some([width, height]);
                }
                // WebView2 owns the area below the native caption once it is ready.
                // While it opens, keep the paused sky behind the loading or error notice.
                let caption_bottom = (status.live_controls_ready && !status.live_failed)
                    .then_some(layout.live_bounds)
                    .flatten()
                    .map(|bounds| bounds.top.round());
                stars.clear();
                stars.extend(live_stars.iter().copied().filter(|star| {
                    caption_bottom.is_none_or(|bottom| intersects_caption(star, bottom))
                }));
            } else {
                live_sky_size = None;
                catalog.project_at(&camera, width, height, &mut stars, native_motion);
            }
            interface.draw(&layout, &status, &mut stars)?;
            let focus = interface.focused_action(&layout);
            let focus = layout
                .controls
                .iter()
                .position(|item| Some(item.action) == focus);
            let controls = layout
                .controls
                .iter()
                .map(|item| accessibility::Control {
                    name: item.label.clone(),
                    bounds: ui_bounds(item.rect),
                })
                .collect();
            let description = layout.description.clone();
            renderer.draw(width, height, &stars)?;
            window.state.layout.replace(Some(layout));
            window.state.layout_current.set(true);
            window.state.access.update(
                window.handle,
                [0, 0, width as i32, height as i32],
                controls,
                description,
                focus,
            );
        }
        window.state.redraw.set(false);
        last_frame = now;
        has_frame = true;
    }
    Ok(())
}

fn intersects_caption(star: &ProjectedStar, bottom: f32) -> bool {
    let extent = if star.surface == 0 {
        star.point_extent(star.radii[1])
    } else {
        star.extent()[1]
    };
    star.center[1] - extent < bottom
}

fn wait_for_input(milliseconds: u32) -> Result<()> {
    let status = unsafe {
        MsgWaitForMultipleObjectsEx(None, milliseconds, QS_ALLINPUT, MWMO_INPUTAVAILABLE)
    };
    if status == WAIT_FAILED {
        return Err(Error::from_thread());
    }
    Ok(())
}

enum Renderer {
    Cpu(Box<cpu::Renderer>),
    Gpu(gpu::Renderer),
}

impl Renderer {
    fn new(mode: ExecutionMode, hwnd: HWND) -> Result<Self> {
        match mode {
            ExecutionMode::Cpu => Ok(Self::Cpu(Box::new(cpu::Renderer::new(hwnd)?))),
            ExecutionMode::Gpu => {
                let renderer = gpu::Renderer::new(hwnd)?;
                let _ = writeln!(
                    std::io::stdout().lock(),
                    "Direct3D 11 hardware adapter: {}",
                    renderer.adapter_name()
                );
                Ok(Self::Gpu(renderer))
            }
        }
    }

    fn draw(&mut self, width: u32, height: u32, stars: &[ProjectedStar]) -> Result<()> {
        match self {
            Self::Cpu(renderer) => renderer.draw(width, height, stars),
            Self::Gpu(renderer) => renderer.draw(width, height, stars),
        }
    }
}

struct Window {
    handle: HWND,
    state: Box<WindowState>,
    raw_mouse: Option<RawMouse>,
    _class: WindowClass,
}

impl Window {
    fn create() -> Result<Self> {
        let instance = HINSTANCE(unsafe { GetModuleHandleW(None)? }.0);
        let class = WindowClass::register(instance)?;
        let state = Box::new(WindowState::default());
        state.redraw.set(true);
        let mut cursor = POINT::default();
        unsafe { GetCursorPos(&mut cursor)? };
        let work =
            monitor_work_area(unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST) })?;
        let bounds = initial_window_bounds(work, REFERENCE_DPI);
        let [width, height] = rect_size(bounds);
        let handle = unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW,
                CLASS_NAME,
                w!("PixShell"),
                WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX,
                bounds.left,
                bounds.top,
                width,
                height,
                None,
                None,
                Some(instance),
                Some((&*state as *const WindowState).cast::<c_void>()),
            )?
        };
        let mut window = Self {
            handle,
            state,
            raw_mouse: None,
            _class: class,
        };
        // DWM rounds the top-level window, including the Live PixShell child view.
        let preference = DWMWCP_ROUND;
        if let Err(error) = unsafe {
            DwmSetWindowAttribute(
                window.handle,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const preference).cast(),
                size_of_val(&preference) as u32,
            )
        } {
            let _ = writeln!(
                std::io::stderr().lock(),
                "PixShell: Windows could not set rounded corners. {error}"
            );
        }
        let bounds = initial_window_bounds(work, window_dpi(window.handle));
        let [width, height] = rect_size(bounds);
        unsafe {
            SetWindowPos(
                window.handle,
                None,
                bounds.left,
                bounds.top,
                width,
                height,
                SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
        }
        window.raw_mouse = Some(RawMouse::register(handle)?);
        Ok(window)
    }

    fn pump_messages(&self) -> bool {
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT || self.state.closing.get() {
                    return false;
                }
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        !self.state.closing.get()
    }

    fn dimensions(&self) -> Result<(u32, u32)> {
        let mut rect = RECT::default();
        unsafe { GetClientRect(self.handle, &mut rect)? };
        let [width, height] = rect_size(rect).map(|size| size as u32);
        Ok((width, height))
    }

    fn update_interface(
        &self,
        interface: &mut Interface,
        status: &mut UiStatus,
        live: &mut LiveView,
        release: &mut ReleaseCheck,
    ) {
        interface.set_pointer(self.state.pointer.get());
        let inputs = std::mem::take(&mut *self.state.ui_inputs.borrow_mut());
        for input in inputs {
            if !self.state.layout_current.get() {
                match input {
                    UiInput::Tab(_) | UiInput::Enter | UiInput::LiveFocusExit(_) => {
                        self.state.ui_inputs.borrow_mut().push(input);
                        continue;
                    }
                    UiInput::Activate(_) | UiInput::Focus(_) => continue,
                    _ => {}
                }
            }
            let action = match input {
                UiInput::Rebind(key) => {
                    if let Some(index) = self.state.rebind.get()
                        && let Some(&action) = Action::ALL.get(index)
                    {
                        if key == VK_ESCAPE.0 && action != Action::Exit {
                            self.state.rebind.set(None);
                            status.notice = None;
                        } else {
                            let mut bindings = self.state.bindings.borrow_mut();
                            match bindings.rebind(action, key) {
                                Ok(()) => {
                                    status.bindings = shortcut_rows(&bindings);
                                    status.notice = Some(format!("{} saved", action.name()));
                                    self.state.rebind.set(None);
                                }
                                Err(error) => status.notice = Some(error.to_string()),
                            }
                        }
                    }
                    continue;
                }
                UiInput::Tab(reverse) => {
                    if let Some(layout) = self.state.layout.borrow().as_ref() {
                        let boundary = if reverse {
                            layout.controls.first()
                        } else {
                            layout.controls.last()
                        };
                        if status.live_controls_ready
                            && boundary.is_some_and(|control| {
                                Some(control.action) == interface.focused_action(layout)
                            })
                            && live.focus_content(reverse)
                        {
                            interface.focus_control(layout, None);
                        } else {
                            interface.focus_next(layout, reverse);
                        }
                    }
                    continue;
                }
                UiInput::LiveFocusExit(reverse) => {
                    if status.live_controls_ready
                        && let Some(layout) = self.state.layout.borrow().as_ref()
                    {
                        interface.focus_control(layout, None);
                        interface.focus_next(layout, reverse);
                    }
                    continue;
                }
                UiInput::Focus(action) => {
                    if let Some(layout) = self.state.layout.borrow().as_ref() {
                        interface.focus_control(layout, Some(action));
                    }
                    continue;
                }
                UiInput::Enter => self
                    .state
                    .layout
                    .borrow()
                    .as_ref()
                    .and_then(|layout| interface.focused_action(layout)),
                UiInput::Activate(action) => {
                    if let Some(layout) = self.state.layout.borrow().as_ref()
                        && interface.action_is_available(layout, action)
                    {
                        interface.focus_control(layout, Some(action));
                        Some(action)
                    } else {
                        None
                    }
                }
                UiInput::Shortcut(action) => Some(action),
            };
            let Some(action) = action else { continue };
            if !status.live
                && matches!(
                    action,
                    UiAction::ReturnNative | UiAction::OpenWebsiteInBrowser
                )
            {
                continue;
            }
            if self.state.rebind.take().is_some() {
                status.notice = None;
            }
            if status.live {
                if action == UiAction::ToggleMenu {
                    self.perform_command(
                        UiCommand::ToggleControls,
                        interface,
                        status,
                        live,
                        release,
                    );
                    continue;
                }
                if matches!(
                    action,
                    UiAction::Flight
                        | UiAction::Guide
                        | UiAction::Controls
                        | UiAction::Keyboard
                        | UiAction::Mouse
                        | UiAction::Display
                        | UiAction::About
                        | UiAction::ReplayGuide
                ) {
                    self.return_native(interface, status, live);
                }
            }
            if matches!(action, UiAction::About | UiAction::Back) {
                release.retry();
                status.release = release.status();
            }
            if let Some(command) = interface.activate(action) {
                self.perform_command(command, interface, status, live, release);
            }
        }
        status.rebind = self.state.rebind.get();
    }

    fn perform_command(
        &self,
        command: UiCommand,
        interface: &mut Interface,
        status: &mut UiStatus,
        live: &mut LiveView,
        release: &mut ReleaseCheck,
    ) {
        match command {
            UiCommand::Minimize => unsafe {
                let _ = ShowWindow(self.handle, SW_MINIMIZE);
            },
            UiCommand::ToggleMaximize => unsafe {
                let action = if IsZoomed(self.handle).as_bool() {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                };
                let _ = ShowWindow(self.handle, action);
            },
            UiCommand::Close => self.state.closing.set(true),
            UiCommand::ToggleControls => {
                if status.live {
                    if status.live_controls_ready {
                        let _ = live.toggle_controls();
                    }
                } else {
                    interface.activate(UiAction::ToggleMenu);
                }
            }
            UiCommand::ToggleJourney => self.state.toggle_journey(),
            UiCommand::Slower => self
                .state
                .journey_gears
                .borrow_mut()
                .push(JourneyGear::Slower),
            UiCommand::Faster => self
                .state
                .journey_gears
                .borrow_mut()
                .push(JourneyGear::Faster),
            UiCommand::Reset => self.state.reset.set(true),
            UiCommand::Rebind(index) => {
                self.state.clear_flight_input();
                self.state.rebind.set(Some(index));
                status.notice = None;
            }
            UiCommand::ResetBindings => {
                let mut bindings = self.state.bindings.borrow_mut();
                match bindings.reset() {
                    Ok(()) => {
                        status.bindings = shortcut_rows(&bindings);
                        status.notice = Some("Default shortcuts restored".into());
                        self.state.clear_flight_input();
                    }
                    Err(error) => status.notice = Some(error.to_string()),
                }
            }
            UiCommand::CycleInterfaceScale => {
                status.interface_scale = status.interface_scale.next();
                status.notice = status
                    .interface_scale
                    .save()
                    .err()
                    .map(|error| format!("Interface scale changed for this session. {error}"));
                self.state.geometry_changed();
            }
            UiCommand::OpenLive => {
                release.retry();
                status.release = release.status();
                status.live = true;
                status.live_failed = false;
                status.live_controls_ready = false;
                status.notice = None;
                self.state.clear_flight_input();
            }
            UiCommand::OpenCommunity | UiCommand::OpenGithub | UiCommand::OpenStore => {
                let target = match command {
                    UiCommand::OpenCommunity => Destination::Community,
                    UiCommand::OpenGithub => Destination::Github,
                    _ => Destination::Store,
                };
                status.notice = official::open_external(target)
                    .err()
                    .map(|error| error.message().to_string());
            }
            UiCommand::OpenWebPolicies | UiCommand::OpenWebsiteInBrowser => {
                let destination = if command == UiCommand::OpenWebPolicies {
                    Destination::WebPolicies
                } else if status.release.verified() {
                    Destination::Website
                } else {
                    return;
                };
                status.notice = official::open_external(destination)
                    .err()
                    .map(|error| error.message().to_string());
            }
            UiCommand::ReturnNative => self.return_native(interface, status, live),
        }
    }

    fn align_live(&self, live: &mut LiveView, status: &mut UiStatus, rect: UiRect) {
        let bounds = [
            rect.left.round() as i32,
            rect.top.round() as i32,
            rect.right.round() as i32,
            rect.bottom.round() as i32,
        ];
        let aligned = if self.state.live_bounds.get().is_none() {
            live.show(bounds)
        } else {
            live.resize(bounds)
        };
        let result = aligned.and_then(|()| {
            if self.state.live_parent_moved.replace(false) {
                live.parent_moved()?;
            }
            Ok(())
        });
        if let Err(error) = result {
            self.state.live_bounds.set(None);
            status.live_failed = true;
            status.notice = Some(error.message().to_string());
        } else {
            self.state.live_bounds.set(Some(bounds));
        }
    }

    fn return_native(&self, interface: &mut Interface, status: &mut UiStatus, live: &mut LiveView) {
        live.hide();
        interface.return_from_live();
        status.live = false;
        status.live_failed = false;
        status.live_controls_ready = false;
        status.notice = None;
        self.state.live_bounds.set(None);
        self.state.clear_flight_input();
        unsafe {
            let _ = SetFocus(Some(self.handle));
        }
    }
}

fn ui_bounds(rect: UiRect) -> [i32; 4] {
    let left = rect.left.round() as i32;
    let top = rect.top.round() as i32;
    [
        left,
        top,
        rect.right.round() as i32 - left,
        rect.bottom.round() as i32 - top,
    ]
}

fn shortcut_rows(bindings: &Bindings) -> Vec<(String, String)> {
    Action::ALL
        .into_iter()
        .map(|action| (action.name().into(), bindings.key_label(action)))
        .collect()
}

impl Drop for Window {
    fn drop(&mut self) {
        drop(self.raw_mouse.take());
        unsafe {
            let _ = DestroyWindow(self.handle);
        }
    }
}

struct WindowClass(HINSTANCE);

impl WindowClass {
    fn register(instance: HINSTANCE) -> Result<Self> {
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS_NAME,
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW)? },
            ..Default::default()
        };
        if unsafe { RegisterClassW(&class) } == 0 {
            return Err(Error::from_thread());
        }
        Ok(Self(instance))
    }
}

impl Drop for WindowClass {
    fn drop(&mut self) {
        unsafe {
            let _ = UnregisterClassW(CLASS_NAME, Some(self.0));
        }
    }
}

fn monitor_work_area(monitor: HMONITOR) -> Result<RECT> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return Err(Error::new(E_FAIL, "Unable to read display dimensions."));
    }
    Ok(info.rcWork)
}

fn rect_size(bounds: RECT) -> [i32; 2] {
    [
        bounds.right.saturating_sub(bounds.left).max(0),
        bounds.bottom.saturating_sub(bounds.top).max(0),
    ]
}

fn window_dpi(hwnd: HWND) -> u32 {
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => REFERENCE_DPI,
        dpi => dpi,
    }
}

fn dpi_pixels(dip: i32, dpi: u32) -> i32 {
    let reference = i64::from(REFERENCE_DPI);
    ((i64::from(dip) * i64::from(dpi) + reference / 2) / reference) as i32
}

fn initial_window_bounds(work: RECT, dpi: u32) -> RECT {
    let [available_width, available_height] = rect_size(work);
    let width = (available_width * 4 / 5)
        .min(dpi_pixels(1440, dpi))
        .max(available_width.min(dpi_pixels(720, dpi)));
    let height = (available_height * 4 / 5)
        .min(dpi_pixels(900, dpi))
        .max(available_height.min(dpi_pixels(540, dpi)));
    let left = work.left + (available_width - width) / 2;
    let top = work.top + (available_height - height) / 2;
    RECT {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

fn set_window_limits(limits: &mut MINMAXINFO, work: Option<RECT>, dpi: u32) {
    let texture_limit = D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION as i32;
    let [mut min_width, mut min_height] =
        MIN_WINDOW_DIP.map(|dip| dpi_pixels(dip, dpi).min(texture_limit));
    if let Some(work) = work {
        let [width, height] = rect_size(work);
        min_width = min_width.min(width);
        min_height = min_height.min(height);
    }
    limits.ptMinTrackSize = POINT {
        x: min_width,
        y: min_height,
    };
    // Let Windows translate max position/size between monitors. The actual
    // maximized client rectangle follows the target monitor in WM_NCCALCSIZE.
    limits.ptMaxTrackSize.x = limits.ptMaxTrackSize.x.clamp(min_width, texture_limit);
    limits.ptMaxTrackSize.y = limits.ptMaxTrackSize.y.clamp(min_height, texture_limit);
}

struct RawMouse;

impl RawMouse {
    const DEVICE: RAWINPUTDEVICE = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: windows::Win32::UI::Input::RAWINPUTDEVICE_FLAGS(0),
        hwndTarget: HWND(std::ptr::null_mut()),
    };

    fn register(hwnd: HWND) -> Result<Self> {
        let device = RAWINPUTDEVICE {
            hwndTarget: hwnd,
            ..Self::DEVICE
        };
        unsafe { RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32)? };
        Ok(Self)
    }

    fn read(handle: isize) -> Option<(i32, i32)> {
        let mut input = RAWINPUT::default();
        let mut length = size_of::<RAWINPUT>() as u32;
        let read = unsafe {
            GetRawInputData(
                HRAWINPUT(handle as *mut c_void),
                RID_INPUT,
                Some((&mut input as *mut RAWINPUT).cast()),
                &mut length,
                size_of::<RAWINPUTHEADER>() as u32,
            )
        };
        if read != size_of::<RAWINPUT>() as u32 || input.header.dwType != RIM_TYPEMOUSE.0 {
            return None;
        }
        let mouse = unsafe { input.data.mouse };
        (mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0).then_some((mouse.lLastX, mouse.lLastY))
    }
}

impl Drop for RawMouse {
    fn drop(&mut self) {
        let device = RAWINPUTDEVICE {
            dwFlags: RIDEV_REMOVE,
            ..Self::DEVICE
        };
        unsafe {
            let _ = RegisterRawInputDevices(&[device], size_of::<RAWINPUTDEVICE>() as u32);
        }
    }
}

#[derive(Default)]
struct WindowState {
    closing: Cell<bool>,
    redraw: Cell<bool>,
    animation_preference_changed: Cell<bool>,
    layout_current: Cell<bool>,
    live_parent_moved: Cell<bool>,
    minimized: Cell<bool>,
    keys: Cell<u32>,
    pressed: Cell<u32>,
    reset: Cell<bool>,
    journey_toggle: Cell<bool>,
    journey_gears: RefCell<Vec<JourneyGear>>,
    dragging: Cell<bool>,
    look: Cell<[f64; 2]>,
    pointer: Cell<Option<[f32; 2]>>,
    mouse_tracking: Cell<Option<PointerSpace>>,
    click: Cell<Option<UiAction>>,
    ui_inputs: RefCell<Vec<UiInput>>,
    layout: RefCell<Option<UiLayout>>,
    bindings: RefCell<Bindings>,
    rebind: Cell<Option<usize>>,
    live_bounds: Cell<Option<[i32; 4]>>,
    access: accessibility::Tree,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PointerSpace {
    Client,
    Caption,
}

enum UiInput {
    Activate(UiAction),
    Shortcut(UiAction),
    Focus(UiAction),
    Tab(bool),
    LiveFocusExit(bool),
    Enter,
    Rebind(u16),
}

enum JourneyGear {
    Slower,
    Faster,
}

impl WindowState {
    fn caption_hit(&self, point: POINT, bounds: RECT, dpi: u32) -> CaptionHit {
        let [width, height] = rect_size(bounds).map(|size| size as u32);
        let point = [point.x as f32, point.y as f32];
        let layout = self.layout.borrow();
        if let Some(layout) = layout.as_ref()
            && self.layout_current.get()
            && layout.matches_geometry([width, height], dpi)
        {
            return layout.caption_hit(point);
        }
        let live = layout.as_ref().is_some_and(|layout| layout.live);
        let preference = layout
            .as_ref()
            .map_or_else(InterfaceScale::default, |layout| layout.interface_scale);
        caption_hit_after_resize(width, height, dpi, preference, live, point)
    }

    fn geometry_changed(&self) {
        self.layout_current.set(false);
        self.click.set(None);
        self.redraw.set(true);
    }

    fn action_at(&self, position: [f32; 2]) -> Option<UiAction> {
        if !self.layout_current.get() {
            return None;
        }
        self.layout
            .borrow()
            .as_ref()
            .and_then(|layout| layout.action_at(position))
    }

    fn update_pointer(&self, hwnd: HWND, point: POINT, space: PointerSpace) {
        self.pointer.set(Some([point.x as f32, point.y as f32]));
        if self.mouse_tracking.get() != Some(space) {
            let mut tracking = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: if space == PointerSpace::Caption {
                    TME_LEAVE | TME_NONCLIENT
                } else {
                    TME_LEAVE
                },
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            if unsafe { TrackMouseEvent(&mut tracking) }.is_ok() {
                self.mouse_tracking.set(Some(space));
            }
        }
    }

    fn pointer_left(&self, space: PointerSpace) {
        if self.mouse_tracking.get() == Some(space) {
            self.pointer.set(None);
            self.mouse_tracking.set(None);
            if self.click.get() != Some(UiAction::ToggleMaximize) {
                self.click.set(None);
            }
        }
    }

    fn queue(&self, input: UiInput) {
        self.ui_inputs.borrow_mut().push(input);
        self.redraw.set(true);
    }

    fn key_down(&self, key: u16, repeated: bool) {
        if self.rebind.get().is_some() {
            if !repeated {
                self.queue(UiInput::Rebind(key));
            }
            return;
        }
        if key == VK_TAB.0 {
            self.queue(UiInput::Tab(unsafe { GetKeyState(VK_SHIFT.0.into()) } < 0));
            return;
        }
        let action = self.bindings.borrow().action(key);
        if key == VK_RETURN.0 || (key == VK_SPACE.0 && action.is_none()) {
            if !repeated {
                self.queue(UiInput::Enter);
            }
            return;
        }
        let Some(action) = action else {
            return;
        };
        if action.is_flight() {
            let bit = action.bit();
            let previous = self.keys.replace(self.keys.get() | bit);
            if !matches!(action, Action::Boost | Action::Cruise) {
                self.pressed.set(self.pressed.get() | (bit & !previous));
            }
        } else if !repeated {
            match action {
                Action::Reset => self.reset.set(true),
                Action::Journey => self.toggle_journey(),
                Action::Slower => self.journey_gears.borrow_mut().push(JourneyGear::Slower),
                Action::Faster => self.journey_gears.borrow_mut().push(JourneyGear::Faster),
                Action::Menu => self.queue(UiInput::Shortcut(UiAction::ToggleMenu)),
                Action::Guide => self.queue(UiInput::Shortcut(UiAction::ReplayGuide)),
                Action::Exit => self.closing.set(true),
                _ => {}
            }
        }
    }

    fn toggle_journey(&self) {
        self.journey_toggle.set(!self.journey_toggle.get());
    }

    fn clear_flight_input(&self) {
        self.keys.set(0);
        self.pressed.set(0);
        self.look.set([0.0; 2]);
    }

    fn step_flight(&self, camera: &mut Camera, journey: &mut Journey, seconds: f64) {
        let reset = self.reset.replace(false);
        let keys = self.keys.get() | self.pressed.replace(0);
        let (translation, rotation, speed) = flight_input(keys);
        let [yaw, pitch] = self.look.replace([0.0; 2]);
        let toggle = self.journey_toggle.replace(false);
        let manual = translation != [0.0; 3] || rotation != [0.0; 3] || yaw != 0.0 || pitch != 0.0;
        if reset {
            *camera = Camera::default();
        }
        if reset || manual {
            journey.stop();
        } else if toggle {
            journey.toggle(camera);
        }
        if yaw != 0.0 || pitch != 0.0 {
            camera.queue_look(yaw, pitch);
        }
        for gear in self.journey_gears.borrow_mut().drain(..) {
            if journey.is_active() {
                match gear {
                    JourneyGear::Slower => journey.slower(),
                    JourneyGear::Faster => journey.faster(),
                }
            }
        }
        if journey.is_active() {
            let (rotation, speed) = journey.advance(camera, seconds);
            camera.step([0.0, 0.0, 1.0], rotation, speed, seconds);
        } else if manual || camera.is_moving() {
            camera.step(translation, rotation, speed, seconds);
        }
    }
}

fn mouse_point(value: LPARAM) -> POINT {
    POINT {
        x: i32::from(value.0 as i16),
        y: i32::from((value.0 >> 16) as i16),
    }
}

fn resize_hit(point: POINT, bounds: RECT, thickness: i32) -> u32 {
    let horizontal = if point.x < thickness {
        -1
    } else {
        i32::from(point.x >= bounds.right - thickness)
    };
    let vertical = if point.y < thickness {
        -1
    } else {
        i32::from(point.y >= bounds.bottom - thickness)
    };
    match (horizontal, vertical) {
        (-1, -1) => HTTOPLEFT,
        (1, -1) => HTTOPRIGHT,
        (-1, 1) => HTBOTTOMLEFT,
        (1, 1) => HTBOTTOMRIGHT,
        (-1, _) => HTLEFT,
        (1, _) => HTRIGHT,
        (_, -1) => HTTOP,
        (_, 1) => HTBOTTOM,
        _ => HTCLIENT,
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // The Window owns this allocation until DestroyWindow returns. Cells allow synchronous re-entry.
    if message == WM_NCCREATE {
        let create = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        }
    }
    let state = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState).as_ref() };
    if let Some(state) = state {
        match message {
            WM_CLOSE => {
                state.closing.set(true);
                return LRESULT(0);
            }
            WM_GETOBJECT if lparam.0 as i32 == OBJID_CLIENT.0 => {
                return state.access.object(hwnd, wparam);
            }
            official::LIVE_FOCUS_EXIT => {
                state.queue(UiInput::LiveFocusExit(wparam.0 != 0));
                return LRESULT(0);
            }
            accessibility::INVOKE | accessibility::FOCUS => {
                if state.layout_current.get()
                    && state.access.accepts(lparam.0 as u32, wparam.0)
                    && let Some(control) = state
                        .layout
                        .borrow()
                        .as_ref()
                        .and_then(|layout| layout.controls.get(wparam.0))
                {
                    if message == accessibility::FOCUS {
                        state.queue(UiInput::Focus(control.action));
                    } else {
                        state.queue(UiInput::Activate(control.action));
                    }
                }
                return LRESULT(0);
            }
            WM_NCDESTROY => unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            },
            WM_SIZE => {
                state.minimized.set(wparam.0 == SIZE_MINIMIZED as usize);
                state.geometry_changed();
                return LRESULT(0);
            }
            WM_MOVE | WM_MOVING => {
                state.live_parent_moved.set(true);
                state.redraw.set(true);
            }
            WM_DISPLAYCHANGE => state.geometry_changed(),
            WM_SETTINGCHANGE => {
                state.animation_preference_changed.set(true);
                state.redraw.set(true);
            }
            WM_DPICHANGED => {
                let rect = unsafe { *(lparam.0 as *const RECT) };
                let [width, height] = rect_size(rect);
                state.geometry_changed();
                state.live_parent_moved.set(true);
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rect.left,
                        rect.top,
                        width,
                        height,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                return LRESULT(0);
            }
            WM_NCCALCSIZE => {
                let proposed = if wparam.0 != 0 {
                    unsafe { &mut (*(lparam.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0] }
                } else {
                    unsafe { &mut *(lparam.0 as *mut RECT) }
                };
                if unsafe { IsZoomed(hwnd) }.as_bool() {
                    let monitor = unsafe { MonitorFromRect(proposed, MONITOR_DEFAULTTONEAREST) };
                    if let Ok(work) = monitor_work_area(monitor) {
                        *proposed = work;
                    }
                }
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
                let limits = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                set_window_limits(limits, monitor_work_area(monitor).ok(), window_dpi(hwnd));
                return LRESULT(0);
            }
            WM_NCHITTEST => {
                let mut point = mouse_point(lparam);
                if unsafe { ScreenToClient(hwnd, &mut point) }.as_bool() {
                    let mut bounds = RECT::default();
                    if unsafe { GetClientRect(hwnd, &mut bounds) }.is_ok() {
                        let dpi = window_dpi(hwnd);
                        if !unsafe { IsZoomed(hwnd) }.as_bool() {
                            let edge = dpi_pixels(7, dpi).max(1);
                            let result = resize_hit(point, bounds, edge);
                            if result != HTCLIENT {
                                return LRESULT(result as isize);
                            }
                        }
                        match state.caption_hit(point, bounds, dpi) {
                            CaptionHit::Drag => return LRESULT(HTCAPTION as isize),
                            CaptionHit::Maximize => return LRESULT(HTMAXBUTTON as isize),
                            CaptionHit::Client => {}
                        }
                    }
                }
                return LRESULT(HTCLIENT as isize);
            }
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                unsafe {
                    BeginPaint(hwnd, &mut paint);
                    let _ = EndPaint(hwnd, &paint);
                }
                state.redraw.set(true);
                return LRESULT(0);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_KEYDOWN => {
                state.key_down(wparam.0 as u16, lparam.0 & (1 << 30) != 0);
                return LRESULT(0);
            }
            WM_KEYUP | WM_SYSKEYUP => {
                if let Some(action) = state.bindings.borrow().action(wparam.0 as u16) {
                    state.keys.set(state.keys.get() & !action.bit());
                }
                if message == WM_KEYUP {
                    return LRESULT(0);
                }
            }
            WM_MOUSEMOVE => {
                state.update_pointer(hwnd, mouse_point(lparam), PointerSpace::Client);
            }
            WM_NCMOUSEMOVE => {
                let mut point = mouse_point(lparam);
                if unsafe { ScreenToClient(hwnd, &mut point) }.as_bool() {
                    state.update_pointer(hwnd, point, PointerSpace::Caption);
                }
            }
            WM_MOUSELEAVE => state.pointer_left(PointerSpace::Client),
            WM_NCMOUSELEAVE => state.pointer_left(PointerSpace::Caption),
            WM_NCLBUTTONDOWN if wparam.0 == HTMAXBUTTON as usize => {
                unsafe { SetCapture(hwnd) };
                if unsafe { GetCapture() } == hwnd {
                    state.click.set(Some(UiAction::ToggleMaximize));
                    return LRESULT(0);
                }
            }
            WM_LBUTTONDOWN => {
                let point = mouse_point(lparam);
                state
                    .click
                    .set(state.action_at([point.x as f32, point.y as f32]));
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let point = mouse_point(lparam);
                let action = state.action_at([point.x as f32, point.y as f32]);
                let pressed = state.click.replace(None);
                if pressed == Some(UiAction::ToggleMaximize) && unsafe { GetCapture() } == hwnd {
                    let _ = unsafe { ReleaseCapture() };
                }
                if let Some(action) = action.filter(|&action| Some(action) == pressed) {
                    state.queue(UiInput::Activate(action));
                }
                return LRESULT(0);
            }
            WM_RBUTTONDOWN => {
                let point = mouse_point(lparam);
                if !state.layout_current.get()
                    || state.layout.borrow().as_ref().is_some_and(|layout| {
                        layout.contains_panel([point.x as f32, point.y as f32])
                    })
                {
                    return LRESULT(0);
                }
                unsafe {
                    SetCapture(hwnd);
                }
                state.dragging.set(unsafe { GetCapture() } == hwnd);
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                if state.dragging.replace(false) {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                state.dragging.set(false);
                state.click.set(None);
            }
            WM_KILLFOCUS => {
                state.clear_flight_input();
                state.journey_toggle.set(false);
                state.journey_gears.borrow_mut().clear();
                state.look.set([0.0; 2]);
                if state.dragging.replace(false) {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
            }
            WM_INPUT if state.dragging.get() => {
                if let Some((x, y)) = RawMouse::read(lparam.0) {
                    let [yaw, pitch] = state.look.get();
                    state.look.set([
                        yaw + f64::from(x) * MOUSE_RADIANS_PER_COUNT,
                        pitch - f64::from(y) * MOUSE_RADIANS_PER_COUNT,
                    ]);
                }
            }
            _ => {}
        }
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

fn flight_input(keys: u32) -> ([f64; 3], [f64; 3], f64) {
    let down = |action: Action| u8::from(keys & action.bit() != 0) as f64;
    let speed = match (down(Action::Cruise) != 0.0, down(Action::Boost) != 0.0) {
        (true, true) => LONG_RANGE_SPEED_SCALE,
        (true, false) => INTERGALACTIC_SPEED_SCALE,
        (false, true) => 8.0,
        (false, false) => 1.0,
    };
    (
        [
            down(Action::Right) - down(Action::Left),
            down(Action::Up) - down(Action::Down),
            down(Action::Forward) - down(Action::Backward),
        ],
        [
            down(Action::PitchUp) - down(Action::PitchDown),
            down(Action::YawRight) - down(Action::YawLeft),
            down(Action::RollClockwise) - down(Action::RollCounterclockwise),
        ],
        speed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_caption_keeps_starlight_that_crosses_the_embedded_boundary() {
        let mut star = ProjectedStar::gaussian([100.0, 62.9], [0.25, 0.25], [1.0; 3]);
        star.detail = 1.0;
        assert!(intersects_caption(&star, 62.0));
        star.center[1] = 64.0;
        assert!(!intersects_caption(&star, 62.0));
        star.radii = [6.0, 1.0];
        star.axis = [0.0, 1.0];
        star.surface = 1;
        star.center[1] = 76.0;
        assert!(intersects_caption(&star, 62.0));
    }

    #[test]
    fn initial_window_scales_and_centers_on_a_secondary_work_area() {
        let work = RECT {
            left: -3840,
            top: -40,
            right: 0,
            bottom: 2120,
        };
        let standard = initial_window_bounds(work, 96);
        assert_eq!(rect_size(standard), [1440, 900]);
        let high_dpi = initial_window_bounds(work, 192);
        assert_eq!(rect_size(high_dpi), [2880, 1728]);
        assert_eq!((high_dpi.left, high_dpi.top), (-3360, 176));
    }

    #[test]
    fn native_track_limits_respect_available_work_and_leave_maximize_translation_to_windows() {
        let mut limits = MINMAXINFO {
            ptMaxSize: POINT { x: 1932, y: 1052 },
            ptMaxPosition: POINT { x: -6, y: -6 },
            ptMaxTrackSize: POINT { x: 32_000, y: 8000 },
            ..Default::default()
        };
        for (dpi, minimum) in [(96, (640, 480)), (192, (1280, 960))] {
            set_window_limits(&mut limits, None, dpi);
            assert_eq!((limits.ptMinTrackSize.x, limits.ptMinTrackSize.y), minimum);
        }
        let work = RECT {
            left: -700,
            top: -60,
            right: -80,
            bottom: 410,
        };
        for dpi in [96, 192] {
            set_window_limits(&mut limits, Some(work), dpi);
            assert_eq!(
                (limits.ptMinTrackSize.x, limits.ptMinTrackSize.y),
                (620, 470)
            );
        }
        assert_eq!((limits.ptMaxSize.x, limits.ptMaxSize.y), (1932, 1052));
        assert_eq!((limits.ptMaxPosition.x, limits.ptMaxPosition.y), (-6, -6));
        assert_eq!(
            limits.ptMaxTrackSize.x,
            D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION as i32
        );
    }

    #[test]
    fn resize_rejects_stale_client_hits_and_keeps_the_native_snap_target() {
        let state = WindowState::default();
        let mut ui = Interface::new();
        let status = UiStatus::default();
        state
            .layout
            .replace(Some(ui.layout(1040, 690, 96, &status)));
        state.layout_current.set(true);
        assert_eq!(state.action_at([1020.0, 22.0]), Some(UiAction::Close));
        state.geometry_changed();
        assert_eq!(state.action_at([1020.0, 22.0]), None);
        let bounds = RECT {
            left: 0,
            top: 0,
            right: 640,
            bottom: 360,
        };
        let point = POINT { x: 590, y: 12 };
        assert_eq!(state.caption_hit(point, bounds, 144), CaptionHit::Maximize);
        state
            .layout
            .replace(Some(ui.layout(640, 360, 144, &status)));
        state.layout_current.set(true);
        assert_eq!(state.caption_hit(point, bounds, 144), CaptionHit::Maximize);
    }
    use crate::camera::dot;
    use crate::deep_sky::DeepSky;
    use crate::render::SoftwareRaster;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_A, VK_J};

    #[test]
    fn flight_keys_preserve_signed_axes_and_cancel_opposites() {
        let keys = Action::Left.bit()
            | Action::Up.bit()
            | Action::Forward.bit()
            | Action::Backward.bit()
            | Action::PitchDown.bit()
            | Action::YawRight.bit()
            | Action::RollClockwise.bit()
            | Action::Boost.bit();
        assert_eq!(
            flight_input(keys),
            ([-1.0, 1.0, 0.0], [-1.0, 1.0, 1.0], 8.0)
        );
        assert_eq!(flight_input(0), ([0.0; 3], [0.0; 3], 1.0));
        assert_eq!(
            flight_input(Action::Cruise.bit()).2,
            INTERGALACTIC_SPEED_SCALE
        );
        assert_eq!(
            flight_input(keys | Action::Cruise.bit()).2,
            LONG_RANGE_SPEED_SCALE
        );
    }

    #[test]
    #[ignore = "requires an interactive Windows session with a Direct3D 11 hardware adapter"]
    fn hardware_renderers_agree_on_the_production_catalog() -> Result<()> {
        use windows::Win32::Graphics::Dwm::{DWM_WINDOW_CORNER_PREFERENCE, DwmGetWindowAttribute};

        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)? };
        let window = Window::create()?;
        let mut preference = DWM_WINDOW_CORNER_PREFERENCE::default();
        unsafe {
            DwmGetWindowAttribute(
                window.handle,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw mut preference).cast(),
                size_of_val(&preference) as u32,
            )?;
        }
        assert_eq!(preference, DWMWCP_ROUND);
        let catalog = Sky::seeded(0);
        let (regions, galaxies, _) = catalog.catalog_stats();
        assert!(regions > 140_000 && galaxies > 10_000_000);
        let mut camera = Camera::default();
        let mut reference = SoftwareRaster::default();
        let mut stars = Vec::new();
        let mut gpu = gpu::Renderer::new(window.handle)?;
        let mut origin_frame = Vec::new();
        println!("Hardware adapter: {}", gpu.adapter_name());

        let (target, radius) = DeepSky::new(0).lenticular_target();
        let distance = dot(target, target).sqrt();
        let heading = target.map(|axis| axis / distance);
        let mut unit_travel = Camera::default();
        unit_travel.step([0.0, 0.0, 1.0], [0.0; 3], 1.0, 1.0);
        let travel_per_scale = -unit_travel.view().relative_to_camera([0.0; 3])[2];
        let flyby = |radii: f64| {
            let mut camera = Camera::default();
            let speed = (distance - radii * radius) / travel_per_scale;
            camera.step(heading, [0.0; 3], speed, 1.0);
            let look = heading.map(|axis| axis * radii.signum());
            camera.look(look[0].atan2(look[2]) - 0.065, look[1].asin());
            camera
        };
        let journey_view = |seconds: u32| {
            let mut camera = Camera::default();
            let mut journey = Journey::new(0);
            unsafe {
                SendMessageW(
                    window.handle,
                    WM_KEYDOWN,
                    Some(WPARAM(VK_J.0.into())),
                    Some(LPARAM(0)),
                );
            }
            for _ in 0..seconds * 60 {
                window
                    .state
                    .step_flight(&mut camera, &mut journey, 1.0 / 60.0);
            }
            assert!(journey.is_active());
            assert!(camera.region().0[2] >= 32);
            unsafe {
                SendMessageW(
                    window.handle,
                    WM_KEYDOWN,
                    Some(WPARAM(VK_A.0.into())),
                    Some(LPARAM(0)),
                );
                SendMessageW(
                    window.handle,
                    WM_KEYUP,
                    Some(WPARAM(VK_A.0.into())),
                    Some(LPARAM(0)),
                );
            }
            window
                .state
                .step_flight(&mut camera, &mut journey, 1.0 / 60.0);
            assert!(!journey.is_active());
            camera
        };

        for (view, (label, width, height)) in [
            ("origin", 1920, 1080),
            ("ultrawide", 3440, 1440),
            ("turned", 1920, 1080),
            ("intergalactic", 1920, 1080),
            ("long range", 5120, 1440),
            ("streamed", 1920, 1080),
            ("flyby approach", 1920, 1080),
            ("flyby crossing", 1920, 1080),
            ("flyby looking back", 1920, 1080),
            ("4K survey", 3840, 2160),
            ("stationary camera after 12 s", 1920, 1080),
            ("journey after 48 s", 3840, 2160),
            ("journey after 5 min", 1920, 1080),
            ("renewed sky at the original heading", 1920, 1080),
            ("volume inclinations and mixed profiles", 1920, 1080),
            ("particle controls and guide over the sky", 1920, 1080),
        ]
        .into_iter()
        .enumerate()
        {
            if view == 3 {
                camera = Camera::default();
                camera.step([1.0, 0.0, 0.5], [0.0; 3], INTERGALACTIC_SPEED_SCALE, 4.0);
            } else if view == 4 {
                camera = Camera::default();
                camera.step([1.0, 0.0, 0.5], [0.0; 3], LONG_RANGE_SPEED_SCALE, 14.4);
            } else if view == 5 {
                camera = Camera::default();
                camera.step([1.0, 0.0, 0.5], [0.0; 3], LONG_RANGE_SPEED_SCALE, 100.0);
            } else if (6..9).contains(&view) {
                camera = flyby([2.0, 0.5, -2.0][view - 6]);
            } else if (9..=10).contains(&view) || view == 15 {
                camera = Camera::default();
            } else if view == 11 {
                camera = journey_view(48);
            } else if view == 12 {
                camera = journey_view(300);
            } else if view == 13 {
                camera = Camera::default();
                camera.step([0.0, 0.0, 1.0], [0.0; 3], 100.0e9 / travel_per_scale, 1.0);
            }
            let motion = Motion::new(match view {
                10 => 12.0,
                11 => 48.0,
                12 => 300.0,
                _ => 0.0,
            });
            let mut reference_frame = vec![0; width as usize * height as usize];
            if view == 14 {
                stars.clear();
                for (i, mix) in [0.35, 0.70, 1.0].into_iter().enumerate() {
                    for (form, inclination) in [0.19, 0.68, 0.97, 0.99].into_iter().enumerate() {
                        stars.push(ProjectedStar::volume(
                            [260.0 + 460.0 * form as f32, 190.0 + 350.0 * i as f32],
                            68.0,
                            [0.88, 0.82, 0.92],
                            [0.894_427_2, 0.447_213_6],
                            0xa542_17a1 + form as u32,
                            mix,
                            inclination,
                        ));
                    }
                }
            } else {
                catalog.project_at(&camera, width, height, &mut stars, motion);
                if view == 15 {
                    let mut interface = Interface::new();
                    let status = UiStatus {
                        journey_active: true,
                        speed_label: Journey::new(0).speed_label(),
                        bindings: shortcut_rows(&Bindings::default()),
                        ..UiStatus::default()
                    };
                    let layout = interface.layout(width, height, 96, &status);
                    assert!(
                        layout
                            .controls
                            .iter()
                            .any(|control| control.action == UiAction::SkipGuide)
                    );
                    interface.draw(&layout, &status, &mut stars)?;
                }
            }
            reference
                .draw(width, height, &stars, &mut reference_frame)
                .unwrap();
            let hardware = gpu.capture(width, height, &stars)?;
            assert_eq!(hardware.len(), reference_frame.len());
            let mut max_delta = 0;
            let mut differing_channels = 0;
            let mut lit = 0;
            for (&actual, &expected) in hardware.iter().zip(&reference_frame) {
                assert_eq!(actual >> 24, 255);
                lit += usize::from(actual & 0x00ff_ffff != 0);
                for shift in [0, 8, 16] {
                    let delta = ((actual >> shift) & 255).abs_diff((expected >> shift) & 255);
                    max_delta = max_delta.max(delta);
                    differing_channels += usize::from(delta != 0);
                }
            }
            println!(
                "{label}, {width}×{height}, {} particles, {lit} lit pixels, {differing_channels} differing channels, maximum RGB delta {max_delta}",
                stars.len()
            );
            assert!(lit > if view >= 3 { 200 } else { 10_000 });
            assert!(max_delta <= 2);
            if view == 0 {
                origin_frame = reference_frame;
            } else if view == 10 || view == 13 {
                assert_ne!(reference_frame, origin_frame);
            }
            gpu.draw(width, height, &stars)?;
            camera.look(0.61, -0.29);
        }

        drop(gpu);
        let mut cpu = cpu::Renderer::new(window.handle)?;
        let (width, height) = window.dimensions()?;
        catalog.project_at(&camera, width, height, &mut stars, Motion::new(12.0));
        cpu.draw(width, height, &stars)?;
        Ok(())
    }
}

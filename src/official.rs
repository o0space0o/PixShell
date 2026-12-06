use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr::{NonNull, null, null_mut};
use std::rc::{Rc, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT, COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS,
    COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC, COREWEBVIEW2_PERMISSION_STATE_DENY,
    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED, CreateCoreWebView2EnvironmentWithOptions,
    ICoreWebView2Controller, ICoreWebView2Environment, ICoreWebView2ExecuteScriptCompletedHandler,
    ICoreWebView2Settings9,
};
use webview2_com::{
    CoTaskMemPWSTR, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, MoveFocusRequestedEventHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler, ProcessFailedEventHandler,
    WebMessageReceivedEventHandler, take_pwstr,
};
use windows::Win32::Foundation::{E_FAIL, E_POINTER, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES,
    WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_REFRESH, WINHTTP_FLAG_SECURE,
    WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE,
    WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_APP};
use windows::core::{BOOL, Error, Interface, PCWSTR, PWSTR, Result, w};

#[cfg(test)]
#[path = "official/live_test.rs"]
pub(crate) mod live_test;

const LIVE_ORIGIN: &str = "https://o0space0o.app";
const CAPTION_ENTRY: &str = "/?embedded=1&caption=1";
const LIVE_URL: Option<&str> = option_env!("PIXSHELL_LIVE_URL");
const MANIFEST_LIMIT: usize = 4096;
const RELEASE_CHECK_INTERVAL: Duration = Duration::from_secs(20);
const LIVE_OPEN_TIMEOUT: Duration = Duration::from_secs(30);
const CAPTION_READY_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const LIVE_FOCUS_EXIT: u32 = WM_APP + 3;
pub(crate) const LIVE_CAPTION_WAKE: u32 = WM_APP + 4;
pub(crate) const STORE_URL: &str = "https://apps.microsoft.com/detail/9MZ6WTZ6CT1P";
pub(crate) const WEB_POLICY_URL: &str = "https://o0space0o.app/pixshell-privacy";
const COMMUNITY_URL: &str = "https://o0space0o.app/community";
const GITHUB_URL: &str = "https://github.com/o0space0o/PixShell";

#[derive(Clone, Copy)]
pub(crate) enum Destination {
    Website,
    Community,
    Github,
    Store,
    WebPolicies,
}

impl Destination {
    fn url(self) -> Option<&'static str> {
        match self {
            Self::Website => permitted_live_url(LIVE_URL),
            Self::Community => Some(COMMUNITY_URL),
            Self::Github => Some(GITHUB_URL),
            Self::Store => Some(STORE_URL),
            Self::WebPolicies => Some(WEB_POLICY_URL),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ReleaseStatus {
    #[default]
    Unpublished,
    Checking,
    Current,
    Newer([u32; 3]),
    Unavailable,
}

impl ReleaseStatus {
    pub(crate) fn verified(self) -> bool {
        matches!(self, Self::Current | Self::Newer(_))
    }

    pub(crate) fn label(self) -> std::borrow::Cow<'static, str> {
        match self {
            Self::Unpublished => "PixShell online is not published yet".into(),
            Self::Checking => "Checking the official PixShell release".into(),
            Self::Current => "Live PixShell is available".into(),
            Self::Newer([major, minor, patch]) => {
                format!("PixShell Web {major}.{minor}.{patch} is available").into()
            }
            Self::Unavailable => "The official PixShell release could not be verified".into(),
        }
    }
}

pub(crate) struct ReleaseCheck {
    worker: Option<JoinHandle<Result<ReleaseStatus>>>,
    status: ReleaseStatus,
    last_attempt: Option<Instant>,
}

impl ReleaseCheck {
    #[cfg(test)]
    pub(crate) fn review_stub() -> Self {
        Self {
            worker: None,
            status: ReleaseStatus::Unpublished,
            last_attempt: None,
        }
    }

    pub(crate) fn start() -> Self {
        let mut check = Self {
            worker: None,
            status: ReleaseStatus::Unpublished,
            last_attempt: None,
        };
        check.retry();
        check
    }

    pub(crate) fn retry(&mut self) {
        let now = Instant::now();
        if self.worker.is_some()
            || Destination::Website.url().is_none()
            || !release_refresh_due(self.last_attempt, now)
        {
            return;
        }
        self.last_attempt = Some(now);
        match thread::Builder::new()
            .name("PixShell release check".into())
            .spawn(check_release)
        {
            Ok(worker) => {
                self.worker = Some(worker);
                self.status = ReleaseStatus::Checking;
            }
            Err(_) => self.status = ReleaseStatus::Unavailable,
        }
    }

    pub(crate) fn status(&mut self) -> ReleaseStatus {
        if self.worker.as_ref().is_some_and(JoinHandle::is_finished)
            && let Some(worker) = self.worker.take()
        {
            self.status = worker
                .join()
                .ok()
                .and_then(Result::ok)
                .unwrap_or(ReleaseStatus::Unavailable);
        }
        self.status
    }
}

fn release_refresh_due(previous: Option<Instant>, now: Instant) -> bool {
    previous.is_none_or(|started| now.saturating_duration_since(started) >= RELEASE_CHECK_INTERVAL)
}

pub(crate) fn open_external(destination: Destination) -> Result<()> {
    let url = destination.url().ok_or_else(unpublished)?;
    let wide: Vec<u16> = url.encode_utf16().chain([0]).collect();
    // ShellExecuteW consumes the null-terminated string before returning.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(Error::new(E_FAIL, "Windows could not open this link."))
    }
}

fn unpublished() -> Error {
    Error::new(
        E_FAIL,
        "The PixShell live version has not been published yet.",
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum LiveStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptionAction {
    Return,
    Minimize,
    ToggleMaximize,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CaptionMessage {
    Ready,
    Action(CaptionAction),
}

#[derive(Default)]
struct CaptionSession {
    navigation: Option<u64>,
    loaded: bool,
    ready: bool,
    visible: bool,
    maximized: Option<bool>,
    action: Option<CaptionAction>,
}

#[derive(Default)]
struct LiveState {
    generation: u64,
    bounds: RECT,
    controller: Option<ICoreWebView2Controller>,
    status: LiveStatus,
    open_deadline: Option<Instant>,
    caption: CaptionSession,
}

impl LiveState {
    fn fail(&mut self, generation: u64, message: String) {
        if self.generation == generation {
            self.generation = self.generation.wrapping_add(1);
            self.status = LiveStatus::Failed(message);
            self.open_deadline = None;
            self.caption = CaptionSession::default();
        }
    }

    fn check_open_deadline(&mut self, now: Instant) {
        if self.open_deadline.is_some_and(|deadline| now >= deadline) {
            let notice = if self.caption.loaded {
                "The official website did not provide the compatible Live PixShell caption. Return to PixShell or open the website in your browser."
            } else {
                "Live PixShell did not open within 30 seconds. Return to PixShell to retry, or open the website in your browser."
            };
            self.fail(self.generation, notice.into());
        }
    }

    fn begin_navigation(&mut self, id: u64, now: Instant) -> bool {
        if self.caption.navigation == Some(id) {
            return false;
        }
        let was_visible = self.caption.visible;
        self.caption = CaptionSession {
            navigation: Some(id),
            ..CaptionSession::default()
        };
        self.status = LiveStatus::Loading;
        self.open_deadline.get_or_insert(now + LIVE_OPEN_TIMEOUT);
        was_visible
    }

    fn document_loaded(&mut self, id: u64, now: Instant) -> bool {
        if self.caption.navigation != Some(id) || self.caption.loaded {
            return false;
        }
        self.caption.loaded = true;
        let deadline = now + CAPTION_READY_TIMEOUT;
        self.open_deadline = Some(
            self.open_deadline
                .map_or(deadline, |previous| previous.min(deadline)),
        );
        self.finish_open()
    }

    fn finish_open(&mut self) -> bool {
        if self.status == LiveStatus::Loading && self.caption.loaded && self.caption.ready {
            self.status = LiveStatus::Ready;
            self.open_deadline = None;
            true
        } else {
            false
        }
    }

    fn accept_caption_message(&mut self, message: CaptionMessage) -> bool {
        if self.caption.navigation.is_none() {
            return false;
        }
        match message {
            CaptionMessage::Ready if self.status == LiveStatus::Loading => {
                self.caption.ready = true;
                self.finish_open()
            }
            CaptionMessage::Action(action)
                if self.status == LiveStatus::Ready
                    && self.caption.visible
                    && self.caption.action.is_none() =>
            {
                self.caption.action = Some(action);
                true
            }
            _ => false,
        }
    }
}

pub(crate) struct Apartment;

impl Apartment {
    pub(crate) fn new() -> Result<Self> {
        // The native accessibility provider and WebView2 share the window's message pump.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// A separate browser surface that supplies the full Live PixShell view after
/// the official document confirms its caption controls.
pub(crate) struct LiveView {
    parent: HWND,
    state: Rc<RefCell<LiveState>>,
}

impl LiveView {
    pub(crate) fn new(parent: HWND) -> Self {
        Self {
            parent,
            state: Rc::default(),
        }
    }

    pub(crate) fn show(&mut self, bounds: [i32; 4]) -> Result<()> {
        let url = Destination::Website.url().ok_or_else(unpublished)?;
        self.resize(bounds)?;
        if matches!(self.status(), LiveStatus::Loading | LiveStatus::Ready) {
            return Ok(());
        }
        close_controller(&self.state);
        let generation = {
            let mut state = self.state.borrow_mut();
            state.generation = state.generation.wrapping_add(1);
            state.status = LiveStatus::Loading;
            state.open_deadline = Some(Instant::now() + LIVE_OPEN_TIMEOUT);
            state.caption = CaptionSession::default();
            state.generation
        };
        if let Err(error) = self.start(generation, url) {
            failed(&self.state, generation, error.message().to_string());
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn hide(&mut self) {
        let restore_focus = !matches!(self.status(), LiveStatus::Idle);
        {
            let mut state = self.state.borrow_mut();
            state.generation = state.generation.wrapping_add(1);
            state.status = LiveStatus::Idle;
            state.open_deadline = None;
            state.caption = CaptionSession::default();
        }
        close_controller(&self.state);
        if restore_focus {
            let _ = unsafe { SetFocus(Some(self.parent)) };
        }
    }

    pub(crate) fn resize(&self, [left, top, right, bottom]: [i32; 4]) -> Result<()> {
        let bounds = RECT {
            left,
            top,
            right: right.max(left),
            bottom: bottom.max(top),
        };
        let visible = bounds.right > bounds.left && bounds.bottom > bounds.top;
        let (controller, ready, generation, navigation, first_exposure) = {
            let state = self.state.borrow();
            let ready = state.status == LiveStatus::Ready;
            let first_exposure = ready && visible && !state.caption.visible;
            if state.bounds == bounds && !first_exposure {
                return Ok(());
            }
            (
                state.controller.clone(),
                ready,
                state.generation,
                state.caption.navigation,
                first_exposure,
            )
        };
        if let Some(controller) = &controller
            && let Err(error) = update_bounds(controller, bounds, ready)
        {
            failed(&self.state, generation, error.message().to_string());
            return Err(error);
        }
        {
            let mut state = self.state.borrow_mut();
            if state.generation != generation || state.caption.navigation != navigation {
                return Ok(());
            }
            state.bounds = bounds;
            state.caption.visible = controller.is_some() && ready && visible;
        }
        if first_exposure && let Some(controller) = controller {
            let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
        }
        Ok(())
    }

    pub(crate) fn parent_moved(&self) -> Result<()> {
        let (controller, generation) = {
            let state = self.state.borrow();
            (state.controller.clone(), state.generation)
        };
        if let Some(controller) = controller
            && let Err(error) = unsafe { controller.NotifyParentWindowPositionChanged() }
        {
            failed(&self.state, generation, error.message().to_string());
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn status(&self) -> LiveStatus {
        let status = {
            let mut state = self.state.borrow_mut();
            state.check_open_deadline(Instant::now());
            state.status.clone()
        };
        // Close outside WebView2 callbacks. A closed generation cannot change
        // the next view's state even if asynchronous setup finishes late.
        if matches!(&status, LiveStatus::Failed(_)) {
            close_controller(&self.state);
        }
        status
    }

    pub(crate) fn owns_caption(&self) -> bool {
        let state = self.state.borrow();
        state.status == LiveStatus::Ready && state.caption.ready && state.caption.loaded
    }

    pub(crate) fn take_caption_action(&self) -> Option<CaptionAction> {
        let mut state = self.state.borrow_mut();
        state.caption.action.take()
    }

    pub(crate) fn update_caption_maximized(&self, maximized: bool) -> Result<()> {
        let (controller, generation, navigation) = {
            let state = self.state.borrow();
            if state.status != LiveStatus::Ready || state.caption.maximized == Some(maximized) {
                return Ok(());
            }
            (
                state.controller.clone(),
                state.generation,
                state.caption.navigation,
            )
        };
        let update = || -> Result<()> {
            let controller = controller.ok_or_else(|| Error::from_hresult(E_POINTER))?;
            unsafe {
                let web = controller.CoreWebView2()?;
                let mut uri = PWSTR::null();
                web.Source(&mut uri)?;
                if !caption_document(&take_pwstr(uri)) {
                    return Err(Error::new(
                        E_FAIL,
                        "The official Live PixShell caption is unavailable.",
                    ));
                }
                web.PostWebMessageAsString(if maximized {
                    w!("pixshell:maximized")
                } else {
                    w!("pixshell:restored")
                })
            }
        };
        if let Err(error) = update() {
            let current = {
                let state = self.state.borrow();
                state.generation == generation && state.caption.navigation == navigation
            };
            if !current {
                return Ok(());
            }
            failed(
                &self.state,
                generation,
                format!(
                    "Live PixShell could not update the web caption. {}",
                    error.message()
                ),
            );
            close_controller(&self.state);
            return Err(error);
        }
        let mut state = self.state.borrow_mut();
        if state.generation == generation
            && state.caption.navigation == navigation
            && state.status == LiveStatus::Ready
        {
            state.caption.maximized = Some(maximized);
        }
        Ok(())
    }

    pub(crate) fn toggle_controls(&self) -> Result<()> {
        let controller = {
            let state = self.state.borrow();
            if state.status != LiveStatus::Ready {
                return Err(Error::new(E_FAIL, "Live PixShell is still opening."));
            }
            state.controller.clone()
        }
        .ok_or_else(|| Error::new(E_FAIL, "Live PixShell is unavailable."))?;
        // Check the active document before dispatching the constant DOM event.
        unsafe {
            let web = controller.CoreWebView2()?;
            let mut uri = PWSTR::null();
            web.Source(&mut uri)?;
            if !caption_document(&take_pwstr(uri)) {
                return Err(Error::new(E_FAIL, "Live PixShell is unavailable."));
            }
            web.ExecuteScript(
                w!("window.dispatchEvent(new Event('pixshell-toggle-controls'));"),
                None::<&ICoreWebView2ExecuteScriptCompletedHandler>,
            )
        }
    }

    pub(crate) fn focus_content(&self, reverse: bool) -> bool {
        let controller = {
            let state = self.state.borrow();
            if state.status != LiveStatus::Ready || !state.caption.visible {
                return false;
            }
            state.controller.clone()
        };
        controller.is_some_and(|controller| {
            let reason = if reverse {
                COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS
            } else {
                COREWEBVIEW2_MOVE_FOCUS_REASON_NEXT
            };
            unsafe { controller.MoveFocus(reason).is_ok() }
        })
    }

    fn start(&self, generation: u64, url: &'static str) -> Result<()> {
        let local_data = std::env::var_os("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| Error::new(E_FAIL, "Local application storage is unavailable."))?;
        let directory = PathBuf::from(local_data).join("PixShell").join("WebView");
        #[cfg(test)]
        let directory = live_test::profile_directory().unwrap_or(directory);
        let wide: Vec<u16> = directory.as_os_str().encode_wide().chain([0]).collect();
        let parent = self.parent;
        let weak = Rc::downgrade(&self.state);
        let handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |result, environment| {
                if let Some(state) = current(&weak, generation)
                    && let Err(error) = result.and_then(|()| {
                        let environment =
                            environment.ok_or_else(|| Error::from_hresult(E_POINTER))?;
                        create_controller(&state, generation, parent, &environment, url)
                    })
                {
                    failed(&state, generation, error.message().to_string());
                }
                Ok(())
            },
        ));
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                PCWSTR(wide.as_ptr()),
                None,
                &handler,
            )
        }
    }
}

impl Drop for LiveView {
    fn drop(&mut self) {
        self.hide();
    }
}

fn current(weak: &Weak<RefCell<LiveState>>, generation: u64) -> Option<Rc<RefCell<LiveState>>> {
    weak.upgrade()
        .filter(|state| state.borrow().generation == generation)
}

fn close_controller(state: &Rc<RefCell<LiveState>>) {
    let controller = state.borrow_mut().controller.take();
    if let Some(controller) = controller {
        let _ = unsafe { controller.Close() };
    }
}

fn failed(state: &Rc<RefCell<LiveState>>, generation: u64, message: String) {
    state.borrow_mut().fail(generation, message);
}

fn update_bounds(controller: &ICoreWebView2Controller, bounds: RECT, ready: bool) -> Result<()> {
    unsafe {
        controller.SetBounds(bounds)?;
        controller.SetIsVisible(ready && bounds.right > bounds.left && bounds.bottom > bounds.top)
    }
}

fn create_controller(
    state: &Rc<RefCell<LiveState>>,
    generation: u64,
    parent: HWND,
    environment: &ICoreWebView2Environment,
    url: &'static str,
) -> Result<()> {
    let weak = Rc::downgrade(state);
    let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
        move |result, controller| {
            if let Some(state) = current(&weak, generation) {
                if let Err(error) = result.and_then(|()| {
                    let controller = controller.ok_or_else(|| Error::from_hresult(E_POINTER))?;
                    install_controller(&state, generation, controller, parent, url)
                }) {
                    failed(&state, generation, error.message().to_string());
                }
            } else if let Some(controller) = controller {
                let _ = unsafe { controller.Close() };
            }
            Ok(())
        },
    ));
    unsafe { environment.CreateCoreWebView2Controller(parent, &handler) }
}

fn install_controller(
    state: &Rc<RefCell<LiveState>>,
    generation: u64,
    controller: ICoreWebView2Controller,
    parent: HWND,
    url: &'static str,
) -> Result<()> {
    let bounds = state.borrow().bounds;
    state.borrow_mut().controller = Some(controller.clone());
    update_bounds(&controller, bounds, false)?;
    let web = unsafe { controller.CoreWebView2()? };
    #[cfg(test)]
    live_test::map_origin(&web)?;
    let settings = unsafe { web.Settings()? };
    let nonclient = settings.cast::<ICoreWebView2Settings9>().map_err(|_| {
        Error::new(
            E_FAIL,
            "Update Microsoft Edge WebView2 Runtime to use the Live PixShell caption.",
        )
    })?;
    let weak = Rc::downgrade(state);
    let navigation = NavigationStartingEventHandler::create(Box::new(move |_, args| {
        let (Some(state), Some(args)) = (current(&weak, generation), args) else {
            return Ok(());
        };
        let mut uri = PWSTR::null();
        let mut id = 0;
        unsafe {
            args.Uri(&mut uri)?;
            if !caption_document(&take_pwstr(uri)) {
                return args.SetCancel(true);
            }
            args.NavigationId(&mut id)?;
        }
        let controller = {
            let mut state = state.borrow_mut();
            state
                .begin_navigation(id, Instant::now())
                .then(|| state.controller.clone())
                .flatten()
        };
        if let Some(controller) = controller {
            if let Err(error) = unsafe { controller.SetIsVisible(false) } {
                failed(&state, generation, error.message().to_string());
            }
            wake_caption(parent)?;
        }
        Ok(())
    }));
    let frames = NavigationStartingEventHandler::create(Box::new(|_, args| {
        if let Some(args) = args {
            let mut uri = PWSTR::null();
            unsafe {
                args.Uri(&mut uri)?;
                if !official_navigation(&take_pwstr(uri)) {
                    args.SetCancel(true)?;
                }
            }
        }
        Ok(())
    }));
    let popups = NewWindowRequestedEventHandler::create(Box::new(|_, args| {
        if let Some(args) = args {
            unsafe { args.SetHandled(true)? };
        }
        Ok(())
    }));
    let permissions = PermissionRequestedEventHandler::create(Box::new(|_, args| {
        if let Some(args) = args {
            unsafe { args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)? };
        }
        Ok(())
    }));
    let weak = Rc::downgrade(state);
    let leave_focus = MoveFocusRequestedEventHandler::create(Box::new(move |_, args| {
        let (Some(_), Some(args)) = (current(&weak, generation), args) else {
            return Ok(());
        };
        let mut reason = Default::default();
        unsafe {
            args.Reason(&mut reason)?;
            args.SetHandled(true)?;
            let _ = SetFocus(Some(parent));
            PostMessageW(
                Some(parent),
                LIVE_FOCUS_EXIT,
                WPARAM(usize::from(
                    reason == COREWEBVIEW2_MOVE_FOCUS_REASON_PREVIOUS,
                )),
                LPARAM(0),
            )
        }
    }));
    let weak = Rc::downgrade(state);
    let completed = NavigationCompletedEventHandler::create(Box::new(move |_, args| {
        let (Some(state), Some(args)) = (current(&weak, generation), args) else {
            return Ok(());
        };
        let mut success = BOOL::default();
        let mut id = 0;
        unsafe {
            args.NavigationId(&mut id)?;
            args.IsSuccess(&mut success)?;
        }
        if state.borrow().caption.navigation != Some(id) {
            return Ok(());
        }
        if success.as_bool() {
            if state.borrow_mut().document_loaded(id, Instant::now()) {
                wake_caption(parent)?;
            }
        } else {
            let mut reason = Default::default();
            unsafe { args.WebErrorStatus(&mut reason)? };
            if reason != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
                failed(
                    &state,
                    generation,
                    "The official website could not load.".into(),
                );
            }
        }
        Ok(())
    }));
    let weak = Rc::downgrade(state);
    let caption_messages = WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
        let (Some(state), Some(sender), Some(args)) = (current(&weak, generation), sender, args)
        else {
            return Ok(());
        };
        let mut uri = PWSTR::null();
        unsafe { args.Source(&mut uri)? };
        let source = take_pwstr(uri);
        if !caption_document(&source) {
            return Ok(());
        }
        let mut uri = PWSTR::null();
        unsafe { sender.Source(&mut uri)? };
        if take_pwstr(uri) != source {
            return Ok(());
        }
        let mut raw = PWSTR::null();
        unsafe { args.WebMessageAsJson(&mut raw)? };
        if let Some(message) = read_caption_message(raw)
            && state.borrow_mut().accept_caption_message(message)
        {
            wake_caption(parent)?;
        }
        Ok(())
    }));
    let weak = Rc::downgrade(state);
    let processes = ProcessFailedEventHandler::create(Box::new(move |_, args| {
        let (Some(state), Some(args)) = (current(&weak, generation), args) else {
            return Ok(());
        };
        let mut kind = Default::default();
        unsafe { args.ProcessFailedKind(&mut kind)? };
        let message = match kind {
            COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => {
                "The Live PixShell browser process stopped. Return to PixShell to reopen it."
            }
            COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => {
                "The Live PixShell renderer stopped. Return to PixShell to reopen it."
            }
            _ => return Ok(()),
        };
        failed(&state, generation, message.into());
        Ok(())
    }));
    let mut tokens = [0; 8];
    let url: Vec<u16> = format!("{}{CAPTION_ENTRY}", url.trim_end_matches('/'))
        .encode_utf16()
        .chain([0])
        .collect();
    // The WebView owns its handlers until Close. They hold weak references to
    // the UI state to prevent a cycle across the COM boundary.
    unsafe {
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsWebMessageEnabled(true)?;
        // Settings9 applies this setting on the next navigation. The page
        // defines the CSS drag regions and Windows continues to handle them.
        nonclient.SetIsNonClientRegionSupportEnabled(true).map_err(|error| {
            Error::new(error.code(), "Microsoft Edge WebView2 could not enable native dragging for the Live PixShell caption.")
        })?;
        web.add_NavigationStarting(&navigation, &mut tokens[0])?;
        web.add_FrameNavigationStarting(&frames, &mut tokens[1])?;
        web.add_NewWindowRequested(&popups, &mut tokens[2])?;
        web.add_PermissionRequested(&permissions, &mut tokens[3])?;
        web.add_NavigationCompleted(&completed, &mut tokens[4])?;
        controller.add_MoveFocusRequested(&leave_focus, &mut tokens[5])?;
        web.add_ProcessFailed(&processes, &mut tokens[6])?;
        web.add_WebMessageReceived(&caption_messages, &mut tokens[7])?;
        web.Navigate(PCWSTR(url.as_ptr()))
    }
}

fn wake_caption(parent: HWND) -> Result<()> {
    unsafe { PostMessageW(Some(parent), LIVE_CAPTION_WAKE, WPARAM(0), LPARAM(0)) }
}

fn caption_document(uri: &str) -> bool {
    uri.strip_prefix(LIVE_ORIGIN).is_some_and(|path| {
        path == CAPTION_ENTRY || path.strip_suffix("&canvas=standard") == Some(CAPTION_ENTRY)
    })
}

fn read_caption_message(raw: PWSTR) -> Option<CaptionMessage> {
    // WebView2 serializes every posted value as JSON. Match the exact wire
    // strings so objects, escaped control characters, and other data are ignored.
    let text = CoTaskMemPWSTR::from(raw);
    let guard = text.as_ref();
    let source = guard.as_pcwstr().as_ptr();
    if source.is_null() {
        return None;
    }
    let mut bytes = [0; 32];
    for index in 0..bytes.len() {
        // The returned allocation is null-terminated and remains owned by `text`.
        let unit = unsafe { *source.add(index) };
        if unit == 0 {
            return parse_caption_message(&bytes[..index]);
        }
        bytes[index] = u8::try_from(unit).ok()?;
    }
    None
}

fn parse_caption_message(message: &[u8]) -> Option<CaptionMessage> {
    use CaptionAction::*;
    Some(match message {
        br#""pixshell:caption-ready""# => CaptionMessage::Ready,
        br#""pixshell:return""# => CaptionMessage::Action(Return),
        br#""pixshell:minimize""# => CaptionMessage::Action(Minimize),
        br#""pixshell:toggle-maximize""# => CaptionMessage::Action(ToggleMaximize),
        br#""pixshell:close""# => CaptionMessage::Action(Close),
        _ => return None,
    })
}

fn permitted_live_url(url: Option<&str>) -> Option<&str> {
    url.filter(|url| *url == LIVE_ORIGIN || url.strip_suffix('/') == Some(LIVE_ORIGIN))
}

fn official_navigation(uri: &str) -> bool {
    let Some(rest) = uri.strip_prefix(LIVE_ORIGIN) else {
        return false;
    };
    // WebView2 supplies a canonical URI, but assert the authority delimiter
    // explicitly so neither a lookalike host nor a user-info origin can pass.
    (rest.is_empty() || rest.starts_with(['/', '?', '#']))
        && !uri.chars().any(|character| {
            character.is_control() || character.is_whitespace() || character == '\\'
        })
}

struct HttpHandle(NonNull<c_void>);

impl HttpHandle {
    fn new(raw: *mut c_void) -> Result<Self> {
        NonNull::new(raw).map(Self).ok_or_else(Error::from_thread)
    }

    fn raw(&self) -> *mut c_void {
        self.0.as_ptr()
    }
}

impl Drop for HttpHandle {
    fn drop(&mut self) {
        // Each handle returned by WinHTTP is closed once, in child-first order.
        let _ = unsafe { WinHttpCloseHandle(self.raw()) };
    }
}

fn check_release() -> Result<ReleaseStatus> {
    const TIMEOUT_MS: i32 = 3000;
    let host = LIVE_ORIGIN
        .strip_prefix("https://")
        .expect("official live origin uses HTTPS");
    let host: Vec<u16> = host.encode_utf16().chain([0]).collect();
    // This synchronous transport runs on the background worker. Handles and
    // buffers are local to the worker, and WinHTTP validates server certificates.
    unsafe {
        let session = HttpHandle::new(WinHttpOpen(
            w!("PixShell"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(
            session.raw(),
            TIMEOUT_MS,
            TIMEOUT_MS,
            TIMEOUT_MS,
            TIMEOUT_MS,
        )?;
        let secure_protocols =
            WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        if WinHttpSetOption(
            Some(session.raw()),
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            Some(&secure_protocols.to_ne_bytes()),
        )
        .is_err()
        {
            WinHttpSetOption(
                Some(session.raw()),
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                Some(&WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2.to_ne_bytes()),
            )?;
        }
        WinHttpSetOption(
            Some(session.raw()),
            WINHTTP_OPTION_MAX_RESPONSE_HEADER_SIZE,
            Some(&16_384u32.to_ne_bytes()),
        )?;
        let connection =
            HttpHandle::new(WinHttpConnect(session.raw(), PCWSTR(host.as_ptr()), 443, 0))?;
        let request = HttpHandle::new(WinHttpOpenRequest(
            connection.raw(),
            w!("GET"),
            w!("/release.json"),
            PCWSTR::null(),
            PCWSTR::null(),
            null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
        ))?;
        WinHttpSetOption(
            Some(request.raw()),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(
                &(WINHTTP_DISABLE_REDIRECTS
                    | WINHTTP_DISABLE_COOKIES
                    | WINHTTP_DISABLE_AUTHENTICATION)
                    .to_ne_bytes(),
            ),
        )?;
        WinHttpSendRequest(request.raw(), None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.raw(), null_mut())?;

        let mut status = 0u32;
        let mut status_size = size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.raw(),
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut status_size,
            null_mut(),
        )?;
        match status {
            200 => {}
            404 | 410 => return Ok(ReleaseStatus::Unpublished),
            _ => return Ok(ReleaseStatus::Unavailable),
        }

        // The extra byte lets us detect an oversized response without trusting
        // Content-Length or allocating from an untrusted header.
        let mut buffer = [0u8; MANIFEST_LIMIT + 1];
        let mut used = 0;
        let deadline = Instant::now() + Duration::from_secs(5);
        while used < buffer.len() && Instant::now() < deadline {
            let mut read = 0;
            WinHttpReadData(
                request.raw(),
                buffer[used..].as_mut_ptr().cast(),
                (buffer.len() - used) as u32,
                &mut read,
            )?;
            if read == 0 {
                return Ok(classify_release(&buffer[..used], env!("CARGO_PKG_VERSION"))
                    .unwrap_or(ReleaseStatus::Unavailable));
            }
            used += read as usize;
        }
    }
    Ok(ReleaseStatus::Unavailable)
}

#[derive(serde::Deserialize)]
struct ReleaseManifest {
    product: String,
    version: String,
}

fn classify_release(bytes: &[u8], installed: &str) -> Option<ReleaseStatus> {
    if bytes.len() > MANIFEST_LIMIT
        || bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{')
    {
        return None;
    }
    let manifest: ReleaseManifest = serde_json::from_slice(bytes).ok()?;
    if manifest.product != "PixShell Web" {
        return None;
    }
    let online = numeric_version(&manifest.version)?;
    let installed = numeric_version(installed)?;
    Some(if online > installed {
        ReleaseStatus::Newer(online)
    } else {
        ReleaseStatus::Current
    })
}

fn numeric_version(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.');
    let mut numeric = [0; 3];
    for number in &mut numeric {
        let part = parts.next()?;
        if part.is_empty()
            || (part.len() > 1 && part.starts_with('0'))
            || !part.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        *number = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numeric)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_opens_the_official_community_and_public_project() {
        assert_eq!(
            Destination::Community.url(),
            Some("https://o0space0o.app/community")
        );
        assert_eq!(
            Destination::Github.url(),
            Some("https://github.com/o0space0o/PixShell")
        );
    }

    #[test]
    fn the_live_surface_accepts_only_the_official_https_origin() {
        for uri in [
            LIVE_ORIGIN,
            "https://o0space0o.app/",
            "https://o0space0o.app/?entry=pixshell",
            "https://o0space0o.app/#guide",
            WEB_POLICY_URL,
        ] {
            assert!(official_navigation(uri), "{uri}");
        }
        for uri in [
            "https://pixshell.o0space0o.app/",
            "http://o0space0o.app/",
            "https://o0space0o.app.example/",
            "https://o0space0o.app@external.example/",
            "https://o0space0o.app:8443/",
            "https://o0space0o.app\\/external.example",
            "https://o0space0o.app/\r",
            "https://o0space0o.app/\0",
            "file:///C:/",
            STORE_URL,
        ] {
            assert!(!official_navigation(uri), "{uri}");
        }
    }

    #[test]
    fn a_build_requires_an_explicit_official_live_url() {
        assert_eq!(permitted_live_url(None), None);
        assert_eq!(permitted_live_url(Some("")), None);
        assert_eq!(permitted_live_url(Some("http://o0space0o.app/")), None);
        assert_eq!(
            permitted_live_url(Some("https://o0space0o.app.example/pixshell/")),
            None
        );
        assert_eq!(
            permitted_live_url(Some("https://o0space0o.app/pixshell/")),
            None
        );
        assert_eq!(
            permitted_live_url(Some("https://o0space0o.app/")),
            Some("https://o0space0o.app/")
        );
        assert_eq!(permitted_live_url(Some(LIVE_ORIGIN)), Some(LIVE_ORIGIN));
        assert_eq!(
            permitted_live_url(Some("https://pixshell.o0space0o.app/")),
            None
        );
        assert_eq!(
            permitted_live_url(Some("https://o0space0o.app/preview/")),
            None
        );
    }

    #[test]
    fn caption_commands_are_allowed_only_at_the_opted_in_official_homepage() {
        assert!(caption_document(
            "https://o0space0o.app/?embedded=1&caption=1"
        ));
        assert!(caption_document(
            "https://o0space0o.app/?embedded=1&caption=1&canvas=standard"
        ));
        for uri in [
            "https://o0space0o.app/",
            "https://o0space0o.app/?embedded=1",
            "https://o0space0o.app/?caption=1",
            "https://o0space0o.app/?embedded=1&caption=0",
            "https://o0space0o.app/?embedded=1&caption=1#about",
            "https://o0space0o.app/?embedded=1&caption=1&caption=0",
            "https://o0space0o.app/?embedded=1&caption=1&canvas=standard&url=x",
            "https://o0space0o.app/?embedded=1%26caption=1",
            "https://o0space0o.app/community?embedded=1&caption=1",
            "https://o0space0o.app/pixshell-privacy?embedded=1&caption=1",
            "https://o0space0o.app.example/?embedded=1&caption=1",
            "https://o0space0o.app@example.com/?embedded=1&caption=1",
            "https://o0space0o.app:8443/?embedded=1&caption=1",
            "http://o0space0o.app/?embedded=1&caption=1",
        ] {
            assert!(!caption_document(uri), "{uri}");
        }
    }

    #[test]
    fn the_caption_accepts_only_the_five_plain_json_strings() {
        for (wire, expected) in [
            (r#""pixshell:caption-ready""#, CaptionMessage::Ready),
            (
                r#""pixshell:return""#,
                CaptionMessage::Action(CaptionAction::Return),
            ),
            (
                r#""pixshell:minimize""#,
                CaptionMessage::Action(CaptionAction::Minimize),
            ),
            (
                r#""pixshell:toggle-maximize""#,
                CaptionMessage::Action(CaptionAction::ToggleMaximize),
            ),
            (
                r#""pixshell:close""#,
                CaptionMessage::Action(CaptionAction::Close),
            ),
        ] {
            assert_eq!(parse_caption_message(wire.as_bytes()), Some(expected));
        }
        for wire in [
            "pixshell:close",
            r#""pixshell:open""#,
            r#""pixshell:close ""#,
            r#""pixshell:close\u0000""#,
            r#""pixshell:close"null"#,
            r#"{"action":"pixshell:close"}"#,
            r#"["pixshell:close"]"#,
        ] {
            assert_eq!(parse_caption_message(wire.as_bytes()), None, "{wire}");
        }
    }

    #[test]
    fn the_live_caption_requires_both_events_in_either_order() {
        let now = Instant::now();
        for page_first in [true, false] {
            let mut state = LiveState::default();
            assert!(!state.accept_caption_message(CaptionMessage::Ready));
            assert!(!state.begin_navigation(10, now));
            assert!(!state.document_loaded(9, now));
            if page_first {
                assert!(!state.accept_caption_message(CaptionMessage::Ready));
                assert_eq!(state.status, LiveStatus::Loading);
                assert!(state.document_loaded(10, now));
            } else {
                assert!(!state.document_loaded(10, now));
                assert_eq!(state.status, LiveStatus::Loading);
                assert!(state.accept_caption_message(CaptionMessage::Ready));
            }
            assert_eq!(state.status, LiveStatus::Ready);
            assert!(state.open_deadline.is_none());
            let request = CaptionMessage::Action(CaptionAction::ToggleMaximize);
            assert!(!state.accept_caption_message(request));
            state.caption.visible = true;
            assert!(state.accept_caption_message(request));
            assert!(!state.accept_caption_message(CaptionMessage::Action(CaptionAction::Close)));
            assert_eq!(state.caption.action, Some(CaptionAction::ToggleMaximize));
            assert!(state.begin_navigation(11, now));
            assert_eq!(state.status, LiveStatus::Loading);
            assert!(state.caption.action.is_none());
            assert!(!state.accept_caption_message(request));
        }
    }

    #[test]
    fn a_page_without_the_caption_times_out_explicitly() {
        let now = Instant::now();
        let mut state = LiveState::default();
        state.begin_navigation(4, now);
        state.document_loaded(4, now);
        state.check_open_deadline(now + CAPTION_READY_TIMEOUT);
        assert!(
            matches!(state.status, LiveStatus::Failed(message) if message.contains("compatible Live PixShell caption"))
        );
        assert!(state.caption.action.is_none());
        assert!(!state.caption.visible);
    }

    #[test]
    fn an_unpublished_build_leaves_the_web_surface_uninitialized() {
        if Destination::Website.url().is_some() {
            return;
        }
        let mut check = ReleaseCheck::start();
        assert_eq!(check.status(), ReleaseStatus::Unpublished);
        assert!(check.worker.is_none());
        assert!(check.last_attempt.is_none());
        let mut live = LiveView::new(HWND::default());
        assert!(live.show([0, 0, 640, 480]).is_err());
        assert!(live.toggle_controls().is_err());
        assert!(!live.focus_content(false));
        assert_eq!(live.status(), LiveStatus::Idle);
        assert!(live.state.borrow().controller.is_none());
        assert!(open_external(Destination::Website).is_err());
    }

    #[test]
    fn a_checked_release_can_be_refreshed_after_the_interval() {
        let now = Instant::now();
        assert!(release_refresh_due(None, now));
        assert!(!release_refresh_due(
            Some(now),
            now + Duration::from_secs(19)
        ));
        assert!(release_refresh_due(
            Some(now),
            now + Duration::from_secs(20)
        ));
    }

    #[test]
    fn a_live_open_timeout_retires_late_controller_callbacks() {
        let start = Instant::now();
        let deadline = start + LIVE_OPEN_TIMEOUT;
        let state = Rc::new(RefCell::new(LiveState {
            generation: 7,
            status: LiveStatus::Loading,
            open_deadline: Some(deadline),
            ..LiveState::default()
        }));
        let weak = Rc::downgrade(&state);
        state.borrow_mut().check_open_deadline(start);
        assert_eq!(state.borrow().status, LiveStatus::Loading);
        assert!(current(&weak, 7).is_some());

        state.borrow_mut().check_open_deadline(deadline);
        assert!(current(&weak, 7).is_none());
        assert!(
            matches!(&state.borrow().status, LiveStatus::Failed(message) if message.contains("30 seconds"))
        );
        assert!(state.borrow().open_deadline.is_none());
        failed(&state, 7, "Stale callback".into());
        assert!(
            matches!(&state.borrow().status, LiveStatus::Failed(message) if message.contains("30 seconds"))
        );
    }

    #[test]
    fn release_numbers_are_compared_numerically() {
        let mark = br#"{ "version": "0.12.0", "product": "PixShell Web", "renderer": "software-webassembly" }"#;
        assert_eq!(
            classify_release(mark, "0.9.9").unwrap(),
            ReleaseStatus::Newer([0, 12, 0])
        );
        assert_eq!(
            classify_release(mark, "0.12.0").unwrap(),
            ReleaseStatus::Current
        );
        assert_eq!(
            classify_release(mark, "1.0.0").unwrap(),
            ReleaseStatus::Current
        );
    }

    #[test]
    fn a_release_requires_well_formed_product_and_version() {
        for mark in [
            r#"{"product":"PUvniverse","version":"99.0.0"}"#,
            r#"{"product":"PixShell Web","version":"0.13"}"#,
            r#"{"product":"PixShell Web","version":"0.13.00"}"#,
            r#"{"product":"PixShell Web","version":"0.13.+1"}"#,
            r#"{"product":"PixShell Web","version":"0.13.0-preview"}"#,
            r#"{"product":"PixShell Web","version":"0.13.0.0"}"#,
            r#"{"product":"PixShell Web","version":0}"#,
            r#"{"product":"PixShell Web","version":"0.13.0","version":"1.0.0"}"#,
            r#"{"product":"PixShell Web"}"#,
            r#"["PixShell Web","0.13.0"]"#,
            r#"<title>PixShell Web</title>"#,
        ] {
            assert!(
                classify_release(mark.as_bytes(), "0.11.0").is_none(),
                "{mark}"
            );
        }
        assert!(classify_release(&[b' '; MANIFEST_LIMIT + 1], "0.11.0").is_none());
    }
}

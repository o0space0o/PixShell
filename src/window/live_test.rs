//! Integration check for the official Live PixShell caption on a real WebView2.

use super::*;
use crate::official::live_test::{geometry, script, stage};
use serde_json::Value;
use std::path::PathBuf;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowTextW, IsIconic, SW_HIDE, SW_SHOWNOACTIVATE,
};

struct LiveReview {
    live: LiveView,
    window: Window,
    interface: Interface,
    status: UiStatus,
}

struct CaptionLayout {
    web: bool,
    native_controls: usize,
}

impl LiveReview {
    fn new() -> Self {
        let window = Window::create().expect("Create the native review window");
        let live = LiveView::new(window.handle);
        Self {
            live,
            window,
            interface: Interface::new(),
            status: UiStatus {
                live: true,
                release: official::ReleaseStatus::Current,
                ..UiStatus::default()
            },
        }
    }

    fn check(&mut self, timeout: Duration, mut condition: impl FnMut(&mut Self) -> bool) {
        let deadline = Instant::now() + timeout;
        loop {
            assert!(
                self.window.pump_messages(),
                "The review window closed early"
            );
            assert!(!self.status.live_failed, "{:?}", self.status.notice);
            let live_status = self.live.status();
            assert!(
                !matches!(live_status, LiveStatus::Failed(_)),
                "{live_status:?}"
            );
            if condition(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "Live review timed out in {live_status:?}"
            );
            wait_for_input(15).unwrap();
        }
    }

    fn document(&mut self, source: &str) -> Value {
        let result = script(&self.live, source).expect("Execute script inside the review WebView");
        let mut output = None;
        self.check(Duration::from_secs(8), |_| {
            output = result.borrow_mut().take();
            output.is_some()
        });
        serde_json::from_str(&output.unwrap().expect("The document script ran")).unwrap()
    }

    fn layout(&mut self) -> CaptionLayout {
        let (width, height) = self.window.dimensions().unwrap();
        let dpi = window_dpi(self.window.handle);
        self.status.live_controls_ready = self.live.status() == LiveStatus::Ready;
        self.status.live_owns_caption = self.live.owns_caption();
        self.status.maximized = unsafe { IsZoomed(self.window.handle).as_bool() };
        let layout = self.interface.layout(width, height, dpi, &self.status);
        if let Some(bounds) = layout.live_bounds {
            self.window
                .align_live(&mut self.live, &mut self.status, bounds);
        }
        if layout.web_caption {
            self.live
                .update_caption_maximized(self.status.maximized)
                .unwrap();
        }
        self.window.update_live_title(layout.web_caption);
        let summary = CaptionLayout {
            web: layout.web_caption,
            native_controls: layout.controls.len(),
        };
        self.window
            .publish_layout([width, height], layout, &self.interface);
        summary
    }

    fn title(&self) -> String {
        let mut title = [0; 128];
        let length = unsafe { GetWindowTextW(self.window.handle, &mut title) };
        String::from_utf16_lossy(&title[..length as usize])
    }

    fn action(&mut self, element: &str, action: CaptionAction) {
        self.document(&format!("document.getElementById('{element}').click()"));
        let mut received = None;
        self.check(Duration::from_secs(5), |review| {
            received = review.live.take_caption_action();
            received.is_some()
        });
        assert_eq!(received, Some(action));
    }

    fn run_command(&mut self, command: UiCommand) {
        // The review invokes only commands that do not access the release service.
        let mut release = ReleaseCheck::review_stub();
        self.window.perform_command(
            command,
            &mut self.interface,
            &mut self.status,
            &mut self.live,
            &mut release,
        );
    }
}

#[test]
#[ignore = "requires a Windows WebView2 runtime and a staged website in PIXSHELL_LIVE_TEST_ASSETS"]
fn official_webview2_caption_takes_and_returns_the_full_native_window() {
    let assets = PathBuf::from(
        std::env::var_os("PIXSHELL_LIVE_TEST_ASSETS")
            .expect("Set PIXSHELL_LIVE_TEST_ASSETS to the built candidate website"),
    );
    let profile = stage(&assets);
    eprintln!("Isolated WebView2 profile {}", profile.display());
    let _apartment = official::Apartment::new().unwrap();
    let mut review = LiveReview::new();
    unsafe {
        let _ = ShowWindow(review.window.handle, SW_SHOWNOACTIVATE);
    }
    assert_eq!(review.title(), "PixShell");
    let startup = review.layout();
    assert!(!startup.web);
    assert!(startup.native_controls > 0);
    let (width, height) = review.window.dimensions().unwrap();
    review.check(Duration::from_secs(35), |review| review.live.owns_caption());
    let active = review.layout();
    assert!(active.web);
    assert_eq!(
        active.native_controls, 0,
        "Native controls overlap the web caption"
    );
    assert_eq!(review.title(), "PixShell · o0space0o.app");
    let (bounds, visible) = geometry(&review.live).unwrap();
    assert!(visible);
    assert_eq!(
        bounds,
        RECT {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32
        }
    );

    const GEOMETRY: &str = r#"(() => {
      const rect = id => {
        const {left, top, right, bottom} = document.querySelector(id).getBoundingClientRect();
        return [left, top, right, bottom];
      };
      return {
        path: location.pathname, query: location.search, origin: location.origin,
        caption: document.documentElement.dataset.nativeCaption,
        mastheads: document.querySelectorAll('.masthead').length,
        visible: ['#native-return', '#native-minimize', '#native-maximize', '#native-close']
          .every(selector => document.querySelector(selector).getBoundingClientRect().width > 0),
        title: document.title, head: rect('.masthead'), space: rect('#universe'),
        returnButton: rect('#native-return'), closeButton: rect('#native-close'),
        width: innerWidth, height: innerHeight
      };
    })()"#;
    let document = review.document(GEOMETRY);
    assert_eq!(document["origin"], "https://o0space0o.app");
    assert_eq!(document["path"], "/");
    assert_eq!(document["query"], "?embedded=1&caption=1");
    assert_eq!(document["caption"], "true");
    assert_eq!(document["title"], "PixShell · o0space0o.app");
    assert_eq!(document["mastheads"], 1);
    assert_eq!(document["visible"], true);
    assert_eq!(document["head"][1], 0);
    assert_eq!(document["space"][1], 0);
    assert_eq!(document["space"][2], document["width"]);
    assert_eq!(document["space"][3], document["height"]);
    eprintln!("Initial caption geometry {document}");
    review.check(Duration::from_secs(15), |review| {
        review.document("document.getElementById('pixshell').dataset.rendererState === 'ready'")
            == true
    });

    let dpi = window_dpi(review.window.handle);
    let compact = [dpi_pixels(640, dpi), dpi_pixels(480, dpi)];
    unsafe {
        SetWindowPos(
            review.window.handle,
            None,
            0,
            0,
            compact[0],
            compact[1],
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    }
    .unwrap();
    assert!(review.layout().web);
    let (compact_width, compact_height) = review.window.dimensions().unwrap();
    assert_eq!(
        geometry(&review.live).unwrap().0,
        RECT {
            left: 0,
            top: 0,
            right: compact_width as i32,
            bottom: compact_height as i32
        }
    );
    review.check(Duration::from_secs(5), |review| {
        let document = review.document(GEOMETRY);
        document["width"].as_u64().unwrap() < 700
            && document["closeButton"][2].as_f64().unwrap() <= document["width"].as_f64().unwrap()
            && document["returnButton"][0].as_f64().unwrap() >= 0.0
    });

    review.action("native-maximize", CaptionAction::ToggleMaximize);
    review.run_command(UiCommand::ToggleMaximize);
    assert!(unsafe { IsZoomed(review.window.handle) }.as_bool());
    assert!(review.layout().web);
    review.check(Duration::from_secs(5), |review| {
        review.document("document.getElementById('native-maximize').getAttribute('aria-label')")
            == "Restore window"
    });
    review.action("native-maximize", CaptionAction::ToggleMaximize);
    review.run_command(UiCommand::ToggleMaximize);
    assert!(!unsafe { IsZoomed(review.window.handle) }.as_bool());
    review.layout();
    review.check(Duration::from_secs(5), |review| {
        review.document("document.getElementById('native-maximize').getAttribute('aria-label')")
            == "Maximize"
    });
    review.action("native-minimize", CaptionAction::Minimize);
    review.run_command(UiCommand::Minimize);
    assert!(unsafe { IsIconic(review.window.handle) }.as_bool());
    unsafe {
        let _ = ShowWindow(review.window.handle, SW_RESTORE);
    }
    review.action("native-return", CaptionAction::Return);
    review.run_command(UiCommand::ReturnNative);
    assert_eq!(review.live.status(), LiveStatus::Idle);
    assert!(!review.status.live);
    let restored = review.layout();
    assert!(!restored.web);
    assert!(restored.native_controls > 0);
    assert_eq!(review.title(), "PixShell");

    unsafe {
        let _ = ShowWindow(review.window.handle, SW_HIDE);
    }
    review.status.live = true;
    review.layout();
    review.check(Duration::from_secs(35), |review| review.live.owns_caption());
    review.layout();
    review.action("native-close", CaptionAction::Close);
    review.run_command(UiCommand::Close);
    assert!(review.window.state.closing.get());
}

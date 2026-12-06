//! Stage the real website inside one disposable WebView2 test profile.

use super::*;
use std::cell::OnceCell;
use std::path::Path;

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
    ICoreWebView2, ICoreWebView2_2, ICoreWebView2_22,
};
use webview2_com::{ExecuteScriptCompletedHandler, WebResourceRequestedEventHandler};
use windows::Win32::UI::Shell::SHCreateMemStream;

struct TestOrigin {
    assets: PathBuf,
    profile: PathBuf,
}

thread_local! {
    static TEST_ORIGIN: OnceCell<TestOrigin> = const { OnceCell::new() };
}

pub(crate) fn stage(assets: &Path) -> PathBuf {
    let assets = assets
        .canonicalize()
        .expect("The built website candidate exists");
    assert!(
        assets.join("index.html").is_file(),
        "The built website has index.html"
    );
    let stamp = Instant::now();
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("A valid system clock")
        .as_nanos();
    let profile = std::env::temp_dir().join(format!(
        "PixShell WebView2 review-{}-{suffix}-{}",
        std::process::id(),
        stamp.elapsed().subsec_nanos()
    ));
    TEST_ORIGIN.with(|fixture| {
        assert!(
            fixture
                .set(TestOrigin {
                    assets,
                    profile: profile.clone(),
                })
                .is_ok()
        );
    });
    profile
}

pub(super) fn profile_directory() -> Option<PathBuf> {
    TEST_ORIGIN.with(|fixture| fixture.get().map(|fixture| fixture.profile.clone()))
}

pub(super) fn map_origin(web: &ICoreWebView2) -> Result<()> {
    TEST_ORIGIN.with(|fixture| {
        let Some(fixture) = fixture.get() else {
            return Ok(());
        };
        let filters = web.cast::<ICoreWebView2_22>()?;
        let environment = unsafe { web.cast::<ICoreWebView2_2>()?.Environment()? };
        let assets = fixture.assets.clone();
        // Serve the production website files, including its dedicated worker's
        // WASM request. The controller still sees the canonical HTTPS origin.
        let document = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else {
                return Ok(());
            };
            unsafe {
                let mut uri = PWSTR::null();
                args.Request()?.Uri(&mut uri)?;
                let uri = take_pwstr(uri);
                let file = uri.strip_prefix("https://o0space0o.app/").and_then(|path| {
                    let path = path.split(['?', '#']).next()?.replace("%20", " ");
                    if path.is_empty() {
                        return Some(assets.join("index.html"));
                    }
                    path.split('/')
                        .all(|segment| {
                            !matches!(segment, "" | "." | "..")
                                && segment.bytes().all(|byte| {
                                    byte.is_ascii_alphanumeric() || b"-_. ".contains(&byte)
                                })
                        })
                        .then(|| assets.join(path))
                });
                let Some((file, bytes)) =
                    file.and_then(|file| std::fs::read(&file).ok().map(|bytes| (file, bytes)))
                else {
                    eprintln!("Missing review asset {uri}");
                    let stream =
                        SHCreateMemStream(None).ok_or_else(|| Error::from_hresult(E_POINTER))?;
                    let response = environment.CreateWebResourceResponse(
                        &stream,
                        404,
                        w!("Not Found"),
                        PCWSTR::null(),
                    )?;
                    return args.SetResponse(&response);
                };
                let headers = match file.extension().and_then(|extension| extension.to_str()) {
                    Some("html") => {
                        w!("Content-Type: text/html; charset=utf-8\r\nCache-Control: no-store")
                    }
                    Some("css") => w!("Content-Type: text/css; charset=utf-8"),
                    Some("js") => w!("Content-Type: text/javascript; charset=utf-8"),
                    Some("wasm") => w!("Content-Type: application/wasm"),
                    Some("json") => w!("Content-Type: application/json"),
                    _ => w!("Content-Type: application/octet-stream"),
                };
                let stream = SHCreateMemStream(Some(&bytes))
                    .ok_or_else(|| Error::from_hresult(E_POINTER))?;
                let response =
                    environment.CreateWebResourceResponse(&stream, 200, w!("OK"), headers)?;
                args.SetResponse(&response)
            }
        }));
        let mut token = 0;
        unsafe {
            filters.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("https://o0space0o.app/*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
            web.add_WebResourceRequested(&document, &mut token)
        }
    })
}

pub(crate) fn script(live: &LiveView, source: &str) -> Result<Rc<RefCell<Option<Result<String>>>>> {
    let controller = live
        .state
        .borrow()
        .controller
        .clone()
        .ok_or_else(|| Error::new(E_FAIL, "The review controller was not initialized."))?;
    let source: Vec<u16> = source.encode_utf16().chain([0]).collect();
    let slot = Rc::new(RefCell::new(None));
    let output = slot.clone();
    let done = ExecuteScriptCompletedHandler::create(Box::new(move |result, text| {
        output.replace(Some(result.map(|()| text)));
        Ok(())
    }));
    unsafe {
        controller
            .CoreWebView2()?
            .ExecuteScript(PCWSTR(source.as_ptr()), &done)?
    };
    Ok(slot)
}

pub(crate) fn geometry(live: &LiveView) -> Result<(RECT, bool)> {
    let controller = live
        .state
        .borrow()
        .controller
        .clone()
        .ok_or_else(|| Error::new(E_FAIL, "The review controller was not initialized."))?;
    let mut bounds = RECT::default();
    let mut visible = BOOL::default();
    unsafe {
        controller.Bounds(&mut bounds)?;
        controller.IsVisible(&mut visible)?;
    }
    Ok((bounds, visible.as_bool()))
}

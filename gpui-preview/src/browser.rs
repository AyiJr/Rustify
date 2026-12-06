//! UI-thread-owned WebView2 child. No cookie/token extraction; explicit visible-link snapshot only.
use gpui::Window;
use wry::raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle};
use std::{error::Error, path::{Path, PathBuf}, sync::{Arc, Mutex}};
use url::Url;
use webview2_com::{Microsoft::Web::WebView2::Win32::{ICoreWebView2Profile7, ICoreWebView2_13}, ProfileAddBrowserExtensionCompletedHandler};
use windows::core::{HSTRING, Interface};
use wry::{NewWindowResponse, PageLoadEvent, PermissionResponse, Rect, Theme, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

pub const SIDEBAR: f32 = 210.0;
pub const PLAYER: f32 = 88.0;
pub const TOOLBAR: f32 = 54.0;
const START: &str = "https://open.spotify.com/";
const INSET: f64 = 2.0;

pub struct Browser {
    // Drop the child before its context.
    view: WebView,
    _context: WebContext,
    visible: bool,
    extension_status: Arc<Mutex<String>>,
}

fn allowed(target: &str) -> bool {
    Url::parse(target).ok().is_some_and(|u| u.scheme() == "https" && matches!(u.host_str(), Some("open.spotify.com" | "accounts.spotify.com" | "www.spotify.com" | "spotify.com" | "challenges.cloudflare.com")))
}
// Only log origins/hostnames, never URLs containing login parameters.
fn host_label(target: &str) -> String {
    Url::parse(target).ok().and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| "(no host)".into())
}
fn profile() -> Result<PathBuf, Box<dyn Error>> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?).join("Rustify-GPUI").join("WebView2");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
fn extension_path() -> Result<Option<PathBuf>, Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--ublock-ext" {
            let path = PathBuf::from(args.next().ok_or("Missing path after --ublock-ext")?).canonicalize()?;
            if !path.join("manifest.json").is_file() { return Err("Extension manifest.json not found".into()); }
            return Ok(Some(path));
        }
    }
    Ok(None)
}
fn rect(window: &Window) -> Option<Rect> {
    let size = window.viewport_size();
    let width = f64::from(size.width) - f64::from(SIDEBAR) - 2.0 * INSET;
    let height = f64::from(size.height) - f64::from(PLAYER) - f64::from(TOOLBAR) - 2.0 * INSET;
    if width < 80.0 || height < 80.0 { return None; }
    Some(Rect {
        position: wry::dpi::LogicalPosition::new(f64::from(SIDEBAR) + INSET, f64::from(TOOLBAR) + INSET).into(),
        size: wry::dpi::LogicalSize::new(width, height).into(),
    })
}
// Snapshot the parent handle and bounds while GPUI is borrowed, then release
// that borrow before Wry pumps native messages. UI thread only; the caller
// prevents user-initiated window closure while creation is in progress.
pub struct Parent { raw: RawWindowHandle, bounds: Rect }
impl Parent {
    pub fn capture(window: &Window) -> Result<Self, Box<dyn Error>> {
        let bounds = rect(window).ok_or("Enlarge the window before opening Spotify")?;
        let raw = HasWindowHandle::window_handle(window)?.as_raw();
        Ok(Self { raw, bounds })
    }
}
impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: this snapshot is used immediately on the owning UI thread
        // while the GPUI parent is alive and its close guard is active.
        Ok(unsafe { WindowHandle::borrow_raw(self.raw) })
    }
}
impl Browser {
    pub fn create(parent: &Parent) -> Result<Self, Box<dyn Error>> {
        let bounds = parent.bounds.clone();
        let mut context = WebContext::new(Some(profile()?));
        let extension = extension_path()?;
        let mut builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(START)
            .with_theme(Theme::Dark)
            .with_background_color((16, 17, 19, 255))
            .with_bounds(bounds)
            .with_visible(false)
            .with_navigation_handler(|target| {
                let permitted = allowed(&target);
                eprintln!("[webview] navigation host={} allowed={permitted}", host_label(&target));
                permitted
            })
            .with_on_page_load_handler(|event, target| {
                let stage = match event { PageLoadEvent::Started => "started", PageLoadEvent::Finished => "finished" };
                eprintln!("[webview] page {stage} host={}", host_label(&target));
            })
            .with_permission_handler(|_| PermissionResponse::Deny)
            .with_new_window_req_handler(|target, _| {
                eprintln!("[webview] popup denied host={}", host_label(&target));
                NewWindowResponse::Deny
            })
            .with_download_started_handler(|_, _| false);
        if extension.is_some() { builder = builder.with_browser_extensions_enabled(true); }
        // The parent snapshot does not hold a GPUI App or Window borrow.
        eprintln!("[webview] creating child");
        let view = builder.build_as_child(parent)?;
        eprintln!("[webview] child created");
        let status = Arc::new(Mutex::new(String::from("No extension requested for this run.")));
        if let Some(path) = extension {
            if let Ok(mut s) = status.lock() { *s = "Extension installation requested…".into(); }
            if let Err(e) = install_extension(&view, &path, status.clone()) {
                if let Ok(mut s) = status.lock() { *s = format!("Extension setup failed: {e}"); }
            }
        }
        Ok(Self { view, _context: context, visible: false, extension_status: status })
    }
    pub fn sync(&mut self, window: &Window, requested: bool) -> Result<(), Box<dyn Error>> {
        let bounds = if requested { rect(window) } else { None };
        if let Some(bounds) = bounds {
            self.view.set_bounds(bounds)?;
            if !self.visible { self.view.set_visible(true)?; self.visible = true; }
        } else if self.visible {
            let _ = self.view.focus_parent();
            self.view.set_visible(false)?;
            self.visible = false;
        }
        Ok(())
    }
    pub fn open_start(&self) -> wry::Result<()> {
        eprintln!("[webview] return to Spotify home");
        self.view.load_url(START)
    }
    pub fn capture_visible(&self, callback: impl Fn(String) + Send + 'static) -> Result<(), Box<dyn Error>> {
        if !self.visible { return Err("Open the Spotify tab before capturing visible links.".into()); }
        let current = Url::parse(&self.view.url()?)?;
        if current.scheme() != "https" || current.host_str() != Some("open.spotify.com") || current.port().is_some() {
            return Err("Only the Spotify music page can be captured.".into());
        }
        self.view.evaluate_script_with_callback(crate::library::CAPTURE, callback)?;
        Ok(())
    }
    pub fn open_music_url(&self, target: &str) -> wry::Result<()> {
        self.view.load_url(target)
    }
    pub fn request_page_play(&self, path: &str, callback: impl Fn(String) + Send + 'static) -> Result<(), Box<dyn Error>> {
        let current = Url::parse(&self.view.url()?)?;
        if current.scheme() != "https" || current.host_str() != Some("open.spotify.com") || current.port().is_some() {
            return Err("Spotify is not on its music page.".into());
        }
        let script = crate::library::play_script(path).ok_or("Unsupported play target")?;
        self.view.evaluate_script_with_callback(&script, callback)?;
        Ok(())
    }
    pub fn is_visible(&self) -> bool { self.visible }
    pub fn extension_status(&self) -> String {
        self.extension_status.lock().map(|s| s.clone()).unwrap_or_else(|_| "Extension status unavailable".into())
    }
}
// Same optional unpacked-extension mechanism as the Phase 1 host.
fn install_extension(view: &WebView, path: &Path, status: Arc<Mutex<String>>) -> Result<(), Box<dyn Error>> {
    let profile = unsafe { view.webview().cast::<ICoreWebView2_13>()?.Profile()?.cast::<ICoreWebView2Profile7>()? };
    let path = HSTRING::from(path);
    let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |result, _| {
        if let Ok(mut s) = status.lock() {
            *s = match result { Ok(()) => "Extension installation reported success (filtering not verified).".into(), Err(e) => format!("Extension installation failed: {e}") };
        }
        Ok(())
    }));
    unsafe { profile.AddBrowserExtension(&path, &handler)?; }
    Ok(())
}

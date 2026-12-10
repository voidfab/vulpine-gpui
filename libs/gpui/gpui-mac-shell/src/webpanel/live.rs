//! The WebKit half (feature `webpanel`): wry 0.55.1 (the WebKit host Tauri 2.11.5 links) builds the WKWebView as a
//! child of the GPUI window, gpui-fast 0.1.9's window composition hosts it on a native surface between GPUI's base
//! content and its overlay surface (so GPUI's deferred draws land above the page), an element keeps it on its layout
//! bounds, and [`ax`] joins the page's tree under the panel's node. When the page's WebContent process stops, the panel
//! names the reason and loads its page again ([`super::termination`]).
//!
//! ```ignore
//! let web = WebPanel::open(PanelOptions::new("forecast", Source::html(page)), window)?;
//! // in render: the panel's node (a named Group, the page's AXWebArea under it) sized by its parent
//! div().w(px(480.)).h(px(300.)).child(webpanel::live::panel("forecast", "Five-day forecast", &web))
//! ```

#[path = "ax.rs"]
pub mod ax;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, ParentElement,
    Pixels, Role, StatefulInteractiveElement, Style, Window, WindowCompositionSurface,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{msg_send, sel, Encode, Encoding};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{Request, Response};
use wry::{
    NewWindowResponse, PageLoadEvent, WebViewBuilder, WebViewBuilderExtDarwin, WebViewExtMacOS,
};

use super::termination::{Ledger, Reason, Recovery, ReloadPolicy, Termination};
use super::{ax_identifier, decide, page_url, Decision, External, Source, SCHEME};
use vulpine_gpui_components::a11y::{labeled, Name, Node};
use vulpine_gpui_surface::placement::{Placement, Rect4, Tracker};

/// How to open a panel.
#[derive(Clone, Debug)]
pub struct PanelOptions {
    /// The panel's key: its node's accessibility identifier is `webpanel.<key>` ([`ax_identifier`]). Unique among
    /// the panels open in the process.
    pub key: String,
    /// Where its pages come from.
    pub source: Source,
    /// The first page (`index.html` when empty).
    pub path: String,
    /// What a navigation away from the panel's pages does.
    pub external: External,
    /// Whether the page joins the window's accessibility tree (on; off only for the gate's canary).
    pub join_ax: bool,
    /// Whether the panel loads its page again after its WebContent process stops (on: the labeled switch that turns
    /// [`super::termination`]'s reload off; the terminate test's canary).
    pub recover: bool,
}

impl PanelOptions {
    pub fn new(key: impl Into<String>, source: Source) -> Self {
        PanelOptions {
            key: key.into(),
            source,
            path: String::new(),
            external: External::Refuse,
            join_ax: true,
            recover: true,
        }
    }
}

/// What a panel has done, for a window's footer, a test and the receipts.
#[derive(Debug, Default)]
pub struct PanelCounts {
    /// The page finished loading (wry's page-load `Finished`).
    pub loaded: AtomicBool,
    /// Navigations the allowlist refused (handed to the browser or not).
    pub refused: AtomicU64,
    /// Navigations handed to the default browser.
    pub handed: AtomicU64,
    /// Frames in which GPUI laid the panel's element out (its prepaints): none while the window is at rest.
    pub frames: AtomicU64,
    /// Page loads that finished (the first, and one per reload after a termination).
    pub loads: AtomicU64,
    /// Times the page's WebContent process stopped.
    pub terminated: AtomicU64,
    /// Reloads the panel made after a termination.
    pub reloaded: AtomicU64,
    /// The last termination's reason as WebKit's private callback gave it (`_WKProcessTerminationReason`), or -1
    /// when only the public event came (or none yet; [`PanelCounts::terminated`] says which).
    pub last_reason: AtomicI64,
}

struct Inner {
    web: wry::WebView,
    ledger: Rc<RefCell<Ledger>>,
    why_no_reason: Option<String>,
    surface: Option<WindowCompositionSurface>,
    why_direct: Option<String>,
    why_no_join: Option<String>,
    tracker: RefCell<Tracker>,
    visible: Cell<bool>,
    identifier: String,
    counts: Arc<PanelCounts>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        ax::forget(&self.identifier);
    }
}

/// A web page in a GPUI window: the WKWebView, where it is hosted and what follows its element.
#[derive(Clone)]
pub struct WebPanel(Rc<Inner>);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct CgPoint {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct CgSize {
    w: f64,
    h: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct CgRect {
    origin: CgPoint,
    size: CgSize,
}
// SAFETY: the layouts are CoreGraphics' (two f64, two f64, origin then size).
unsafe impl Encode for CgPoint {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl Encode for CgSize {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}
unsafe impl Encode for CgRect {
    const ENCODING: Encoding = Encoding::Struct("CGRect", &[CgPoint::ENCODING, CgSize::ENCODING]);
}

thread_local! {
    /// The reasons WebKit's private callback delivered, by WKWebView address, until the public event takes them
    /// (both run on the main thread, the reason first).
    static REASONS: RefCell<HashMap<usize, i64>> = RefCell::new(HashMap::new());
}

/// `_webView:webContentProcessDidTerminateWithReason:` (WKNavigationDelegatePrivate), added to wry's navigation
/// delegate class: notes the reason, then calls the public `webViewWebContentProcessDidTerminate:` that WebKit no
/// longer calls once a delegate answers the private one, so wry's handler (the event) runs as before, for every wry
/// web view in the process.
unsafe extern "C-unwind" fn terminated_with_reason(
    this: *mut AnyObject,
    _cmd: Sel,
    webview: *mut AnyObject,
    reason: isize,
) {
    REASONS.with(|r| r.borrow_mut().insert(webview as usize, reason as i64));
    if this.is_null() {
        return;
    }
    // SAFETY: `this` is the live delegate WebKit is calling, on the main thread; the selector is checked first.
    unsafe {
        let this: &AnyObject = &*this;
        let public = sel!(webViewWebContentProcessDidTerminate:);
        let answers: bool = msg_send![this, respondsToSelector: public];
        if answers {
            let _: () = msg_send![this, webViewWebContentProcessDidTerminate: webview];
        }
    }
}

/// Teaches the web view's navigation delegate the private reason callback, then sets the delegate again so WebKit
/// reads its methods afresh (it caches which ones a delegate answers when the delegate is set).
fn hear_reasons(wk: &AnyObject) -> Result<(), String> {
    // SAFETY: WKWebView's navigationDelegate getter and setter and the runtime's class calls, on the main thread; the
    // delegate is wry's, which wry keeps alive for the web view's life.
    unsafe {
        let delegate: *mut AnyObject = msg_send![wk, navigationDelegate];
        if delegate.is_null() {
            return Err("the web view has no navigation delegate".into());
        }
        let class = objc2::ffi::object_getClass(delegate) as *mut AnyClass;
        if class.is_null() {
            return Err("the delegate has no class".into());
        }
        let selector = sel!(_webView:webContentProcessDidTerminateWithReason:);
        let imp: Imp = std::mem::transmute::<
            unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, isize),
            Imp,
        >(terminated_with_reason);
        // NO when the class already has it (a second panel): the first one's method serves both.
        let _ = objc2::ffi::class_addMethod(class, selector, imp, c"v@:@q".as_ptr());
        let delegate: &AnyObject = &*delegate;
        let answers: bool = msg_send![delegate, respondsToSelector: selector];
        if !answers {
            return Err("the delegate did not take the reason callback".into());
        }
        let _: () = msg_send![wk, setNavigationDelegate: delegate];
    }
    Ok(())
}

/// After the public event: the reason (if the private callback gave one), the ledger's decision, the reload.
fn on_terminated(
    key: &str,
    view: &RefCell<Option<Retained<AnyObject>>>,
    ledger: &RefCell<Ledger>,
    counts: &PanelCounts,
) {
    let view = view.borrow().clone();
    let raw = view
        .as_ref()
        .and_then(|v| REASONS.with(|r| r.borrow_mut().remove(&(Retained::as_ptr(v) as usize))));
    let event = ledger
        .borrow_mut()
        .record(Reason::from_raw(raw), Instant::now());
    counts.terminated.fetch_add(1, Relaxed);
    counts.last_reason.store(raw.unwrap_or(-1), Relaxed);
    if event.recovery == Recovery::Reload
        && let Some(v) = &view
    {
        // SAFETY: WKWebView's reload, on the main thread (wry calls its handlers there).
        let _: *mut AnyObject = unsafe { msg_send![&**v, reload] };
        counts.reloaded.fetch_add(1, Relaxed);
    }
    eprintln!("webpanel {key}: {}", event.line());
}

/// `NSViewMinYMargin | NSViewMaxXMargin`: a view that keeps its distance from its parent's TOP and LEFT when the window
/// resizes. gpui-fast 0.1.9 places its native surface from the bottom of GPUI's unflipped view and leaves its mask at
/// none, so a resize carried the page with the bottom edge until the next frame placed it again (60 to 120 pt off for a
/// whole 250 ms resize step). Set here, in the kit, not in a gpui-fast patch.
const TOP_ANCHOR: usize = 8 | 4;
/// `NSViewWidthSizable | NSViewHeightSizable`: the web view fills its surface.
const FILL: usize = 2 | 16;

fn serve(source: &Source, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    match source.read(request.uri().path()) {
        Some((bytes, kind)) => Response::builder()
            .header("Content-Type", kind)
            .header("Content-Security-Policy", super::CSP)
            .header("X-Content-Type-Options", "nosniff")
            .body(Cow::Owned(bytes))
            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&b""[..]))),
        None => Response::builder()
            .status(404)
            .body(Cow::Borrowed(&b"not found"[..]))
            .unwrap_or_else(|_| Response::new(Cow::Borrowed(&b""[..]))),
    }
}

/// Opens `url` (http or https, the allowlist has checked) in the default browser, without activating this app's
/// windows. Never called for a refused address.
fn open_in_browser(url: &str) {
    let (Some(nsurl), Some(workspace)) = (AnyClass::get(c"NSURL"), AnyClass::get(c"NSWorkspace"))
    else {
        return;
    };
    let text = objc2_foundation::NSString::from_str(url);
    // SAFETY: NSURL's and NSWorkspace's class methods, on the main thread (wry calls its handlers there).
    unsafe {
        let parsed: *mut AnyObject = msg_send![nsurl, URLWithString: &*text];
        if parsed.is_null() {
            return;
        }
        let shared: *mut AnyObject = msg_send![workspace, sharedWorkspace];
        let _: bool = msg_send![shared, openURL: parsed];
    }
}

/// The decision a navigation gets, counted.
fn navigate(
    url: &str,
    folder: Option<&std::path::Path>,
    external: External,
    c: &PanelCounts,
) -> bool {
    match decide(url, folder, external) {
        Decision::Allow => true,
        Decision::Refuse => {
            c.refused.fetch_add(1, Relaxed);
            false
        }
        Decision::Browser(address) => {
            c.refused.fetch_add(1, Relaxed);
            c.handed.fetch_add(1, Relaxed);
            open_in_browser(&address);
            false
        }
    }
}

impl WebPanel {
    /// Builds the web view as a child of `window`, moves it onto a composition surface anchored to the window's
    /// top, and joins its page under the panel's node. Without composition the web view stays a direct child of
    /// GPUI's view (above GPUI's drawing; [`WebPanel::note`] says why); without AccessKit on the window the page
    /// does not join (the note says that too).
    pub fn open(options: PanelOptions, window: &mut Window) -> Result<WebPanel, String> {
        let counts = Arc::new(PanelCounts::default());
        let folder: Option<PathBuf> = options.source.folder().map(|p| p.to_path_buf());
        let source = options.source.clone();
        let external = options.external;
        let (nav_counts, new_counts, load_counts, term_counts) = (
            counts.clone(),
            counts.clone(),
            counts.clone(),
            counts.clone(),
        );
        let ledger = Rc::new(RefCell::new(Ledger::new(ReloadPolicy {
            reload: options.recover,
            ..ReloadPolicy::default()
        })));
        let view_slot: Rc<RefCell<Option<Retained<AnyObject>>>> = Rc::new(RefCell::new(None));
        let (term_ledger, term_view, term_key) =
            (ledger.clone(), view_slot.clone(), options.key.clone());
        let (nav_folder, new_folder) = (folder.clone(), folder);
        let web = WebViewBuilder::new()
            .with_custom_protocol(SCHEME.into(), move |_id, request| serve(&source, &request))
            .with_navigation_handler(move |url| {
                navigate(&url, nav_folder.as_deref(), external, &nav_counts)
            })
            .with_new_window_req_handler(move |url, _features| {
                // A panel never opens a window: its own page loads in place through the navigation handler, and an
                // outside address is refused or handed to the browser.
                let _ = navigate(&url, new_folder.as_deref(), external, &new_counts);
                NewWindowResponse::Deny
            })
            .with_on_page_load_handler(move |event, _url| {
                if matches!(event, PageLoadEvent::Finished) {
                    load_counts.loaded.store(true, Relaxed);
                    load_counts.loads.fetch_add(1, Relaxed);
                }
            })
            .with_on_web_content_process_terminate_handler(move || {
                on_terminated(&term_key, &term_view, &term_ledger, &term_counts)
            })
            .with_url(page_url(&options.path))
            .with_devtools(false)
            .with_focused(false)
            .with_accept_first_mouse(true)
            .build_as_child(&*window)
            .map_err(|e| format!("wry build_as_child: {e}"))?;
        // SAFETY: a WKWebView is an NSObject; the slot holds it for the handler's reload.
        let wk: Retained<AnyObject> = unsafe { Retained::cast_unchecked(web.webview()) };
        let why_no_reason = hear_reasons(&wk).err();
        *view_slot.borrow_mut() = Some(wk);
        let (surface, why_direct) = match attach(&web, window) {
            Ok(surface) => (Some(surface), None),
            Err(why) => (None, Some(why)),
        };
        let identifier = ax_identifier(&options.key);
        let why_no_join = if options.join_ax {
            join(&web, &identifier, window).err()
        } else {
            Some("the AX join is off".to_string())
        };
        // Hidden until its element places it (no frame of a page at the window's origin).
        let _ = web.set_visible(false);
        if let Some(surface) = &surface {
            let _ = surface
                .platform_surface()
                .and_then(|s| s.set_visible(false));
        }
        counts.last_reason.store(-1, Relaxed);
        Ok(WebPanel(Rc::new(Inner {
            web,
            ledger,
            why_no_reason,
            surface,
            why_direct,
            why_no_join,
            tracker: RefCell::new(Tracker::default()),
            visible: Cell::new(false),
            identifier,
            counts,
        })))
    }

    /// The element that keeps the web view on its layout bounds; it fills its parent.
    pub fn element(&self) -> WebPanelElement {
        WebPanelElement {
            panel: self.clone(),
        }
    }

    /// The panel node's accessibility identifier (`webpanel.<key>`).
    pub fn ax_identifier(&self) -> &str {
        &self.0.identifier
    }

    /// Whether the page sits on a composition surface (GPUI's overlay above it).
    pub fn composed(&self) -> bool {
        self.0.surface.is_some()
    }

    /// Whether the page joined the window's accessibility tree.
    pub fn joined(&self) -> bool {
        self.0.why_no_join.is_none()
    }

    /// What is not as designed (no composition, no AX join), in words; `None` when both are in place.
    pub fn note(&self) -> Option<String> {
        match (&self.0.why_direct, &self.0.why_no_join) {
            (None, None) => None,
            (Some(a), None) => Some(format!("a direct child ({a})")),
            (None, Some(b)) => Some(format!("not in the window's tree ({b})")),
            (Some(a), Some(b)) => Some(format!("a direct child ({a}); not in the tree ({b})")),
        }
    }

    /// The page's last WebContent termination: why, and what the panel did ([`super::termination`]).
    pub fn termination(&self) -> Option<Termination> {
        self.0.ledger.borrow().last()
    }

    /// Why the panel cannot hear the termination's reason (WebKit's private callback), if it cannot: then a
    /// termination reads "for a reason WebKit did not give", and the reload still runs.
    pub fn reason_note(&self) -> Option<&str> {
        self.0.why_no_reason.as_deref()
    }

    /// The pid of the page's WebContent process (WebKit's private `_webProcessIdentifier`), once it runs.
    pub fn content_pid(&self) -> Option<i32> {
        let wk = self.0.web.webview();
        let wk: &AnyObject = &wk;
        let selector = sel!(_webProcessIdentifier);
        // SAFETY: a getter on a live WKWebView on the main thread, called only when the view answers it.
        unsafe {
            let answers: bool = msg_send![wk, respondsToSelector: selector];
            if !answers {
                return None;
            }
            let pid: i32 = msg_send![wk, _webProcessIdentifier];
            (pid > 0).then_some(pid)
        }
    }

    /// The panel's counts (loaded, refused, handed to the browser).
    pub fn counts(&self) -> Arc<PanelCounts> {
        self.0.counts.clone()
    }

    /// How many times the element placed the web view.
    pub fn placements(&self) -> u64 {
        self.0.tracker.borrow().placements
    }

    /// Hides the page until its element places it again: for a panel whose element GPUI stopped laying out without a
    /// last frame that clipped it, such as a row a virtual list jumped away from. A native view is not drawn by GPUI,
    /// so it stays where it was last placed until something hides it. The next prepaint of its element places it
    /// afresh.
    pub fn hide(&self) {
        let mut tracker = self.0.tracker.borrow_mut();
        tracker.last = None;
        tracker.last_height = None;
        drop(tracker);
        self.apply(Placement::Hidden);
    }

    /// Whether the page is shown (placed on its element, not hidden).
    pub fn shown(&self) -> bool {
        self.0.visible.get()
    }

    /// Runs a script in the page (a chart's new data without a reload).
    pub fn evaluate(&self, js: &str) -> Result<(), String> {
        self.0.web.evaluate_script(js).map_err(|e| e.to_string())
    }

    /// Runs a script in the page and hands its result, as JSON text, to `done` (the showcase reads its page's frame
    /// count this way). WebKit calls `done` once, on the main thread, after the script ran.
    pub fn evaluate_with(
        &self,
        js: &str,
        done: impl Fn(String) + Send + 'static,
    ) -> Result<(), String> {
        self.0
            .web
            .evaluate_script_with_callback(js, done)
            .map_err(|e| e.to_string())
    }

    /// The web view's frame in the window, in points from the content view's top-left, read from AppKit.
    pub fn native_rect(&self) -> Option<Rect4> {
        let wk = self.0.web.webview();
        let wk: &AnyObject = &wk;
        // SAFETY: AppKit getters on live views, on the main thread.
        unsafe {
            let bounds: CgRect = msg_send![wk, bounds];
            let nil: *mut AnyObject = std::ptr::null_mut();
            let in_window: CgRect = msg_send![wk, convertRect: bounds, toView: nil];
            let ns_window: *mut AnyObject = msg_send![wk, window];
            if ns_window.is_null() {
                return None;
            }
            let content: *mut AnyObject = msg_send![ns_window, contentView];
            if content.is_null() {
                return None;
            }
            let frame: CgRect = msg_send![content, frame];
            let [x, y, w, h] = [
                in_window.origin.x as f32,
                in_window.origin.y as f32,
                in_window.size.w as f32,
                in_window.size.h as f32,
            ];
            Some([x, frame.size.h as f32 - (y + h), w, h])
        }
    }

    fn apply(&self, placement: Placement) {
        let rect = |v: Rect4| wry::Rect {
            position: wry::dpi::Position::Logical(LogicalPosition::new(v[0] as f64, v[1] as f64)),
            size: wry::dpi::Size::Logical(LogicalSize::new(v[2] as f64, v[3] as f64)),
        };
        let inner = &self.0;
        let surface = inner
            .surface
            .as_ref()
            .and_then(|s| s.platform_surface().ok());
        match placement {
            Placement::Composed { surface_px, view } => {
                if let Some(surface) = surface {
                    let device = gpui::Bounds {
                        origin: gpui::point(
                            gpui::DevicePixels(surface_px[0]),
                            gpui::DevicePixels(surface_px[1]),
                        ),
                        size: gpui::size(
                            gpui::DevicePixels(surface_px[2]),
                            gpui::DevicePixels(surface_px[3]),
                        ),
                    };
                    let _ = surface.set_bounds(device);
                    if !inner.visible.get() {
                        let _ = surface.set_visible(true);
                    }
                }
                let _ = inner.web.set_bounds(rect(view));
                self.show(true);
            }
            Placement::Direct { view } => {
                let _ = inner.web.set_bounds(rect(view));
                self.show(true);
            }
            Placement::Hidden => {
                if let Some(surface) = surface {
                    let _ = surface.set_visible(false);
                }
                self.show(false);
            }
        }
    }

    fn show(&self, visible: bool) {
        if self.0.visible.get() != visible {
            let _ = self.0.web.set_visible(visible);
            self.0.visible.set(visible);
        }
    }
}

/// Moves the web view into a composition surface anchored to the window's top.
fn attach(web: &wry::WebView, window: &Window) -> Result<WindowCompositionSurface, String> {
    let wk = web.webview();
    let wk: &AnyObject = &wk;
    let surface = window
        .enable_window_composition()
        .and_then(|composition| composition.create_native_surface())
        .map_err(|e| format!("window composition: {e:#}"));
    let surface = match surface {
        Ok(surface) => surface,
        Err(why) => {
            // The fallback, a direct child of GPUI's view: anchored to the top all the same.
            // SAFETY: a live NSView on the main thread.
            unsafe {
                let _: () = msg_send![wk, setAutoresizingMask: TOP_ANCHOR];
            }
            return Err(why);
        }
    };
    let handle = surface
        .platform_surface()
        .and_then(|platform| platform.platform_handle())
        .map_err(|e| format!("no platform handle: {e:#}"))?;
    let container = *handle
        .downcast::<usize>()
        .map_err(|_| "the surface gave no AppKit view".to_string())?
        as *mut AnyObject;
    if container.is_null() {
        return Err("the surface's AppKit view is null".into());
    }
    // SAFETY: both are live NSViews on the main thread; wry keeps the window's own view for focus.
    unsafe {
        let _: () = msg_send![wk, removeFromSuperview];
        let _: () = msg_send![container, addSubview: wk];
        let _: () = msg_send![wk, setAutoresizingMask: FILL];
        let _: () = msg_send![container, setAutoresizingMask: TOP_ANCHOR];
    }
    Ok(surface)
}

/// Joins the page under the panel's node: the web view is registered under `identifier` and the window's content
/// view gets the hooks ([`ax`]).
fn join(web: &wry::WebView, identifier: &str, window: &Window) -> Result<(), String> {
    let ns = crate::appkit::ns_window(window).ok_or("no NSWindow behind the GPUI window")?;
    let content = ns.contentView().ok_or("the window has no content view")?;
    let content: &AnyObject = &content;
    ax::install(content)?;
    // SAFETY: a WKWebView is an NSObject; the registry holds it strongly until the panel is dropped.
    let wk: Retained<AnyObject> = unsafe { Retained::cast_unchecked(web.webview()) };
    ax::register(identifier.to_string(), wk);
    Ok(())
}

/// The panel's node: a `Group` with a stable name and the panel's identifier, the page's `AXWebArea` under it (the
/// join), holding the element that keeps the page on its bounds. Size it from its parent or with `.w()`/`.h()`.
pub fn panel(id: impl Into<ElementId>, name: impl Into<Name>, web: &WebPanel) -> Node {
    labeled(id, Role::Group, name)
        .description("web page")
        .accessibility_id(web.ax_identifier().to_string())
        .child(web.element())
}

/// The element that keeps the web view on its layout bounds: it fills its parent and paints nothing (the page is a
/// native view). Each prepaint hands its bounds, the visible region and the window's height to the tracker, which
/// places the page only when one of them changed; it never asks for a frame.
pub struct WebPanelElement {
    panel: WebPanel,
}

// gpui-fast 0.1.17 (zed#64864): an `Element` is its own `IntoElement` through gpui's blanket impl.

fn rect4(b: Bounds<Pixels>) -> Rect4 {
    [
        f32::from(b.origin.x),
        f32::from(b.origin.y),
        f32::from(b.size.width),
        f32::from(b.size.height),
    ]
}

impl Element for WebPanelElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = gpui::relative(1.0).into();
        style.size.height = gpui::relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let height = f32::from(window.viewport_size().height);
        let mask = rect4(window.content_mask().bounds);
        let composed = self.panel.composed();
        self.panel.0.counts.frames.fetch_add(1, Relaxed);
        let placed = self.panel.0.tracker.borrow_mut().place(
            rect4(bounds),
            mask,
            height,
            window.scale_factor(),
            composed,
        );
        if let Some(placement) = placed {
            self.panel.apply(placement);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

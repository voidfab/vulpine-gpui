//! The AppKit half of [`super`]: one native view per [`NativeView`], on a native surface of gpui-fast's window
//! composition (between GPUI's base content and its overlay surface, so GPUI's deferred draws land above it), or a
//! direct child of GPUI's view where the window has no composition. AppKit classes are reached by name, with their
//! frameworks linked here, so no binding crate joins a lock.
//!
//! - **Frame sync.** [`NativeViewElement`] takes the frame at prepaint from its bounds and the content mask
//!   ([`crate::placement`], the rule the web panel and the 3D surface keep), and moves the view only when one of them
//!   changed: a window at rest places nothing and asks for no frame. A partly clipped view is cut by its surface.
//! - **Visibility.** Hidden while the host suppresses it ([`NativeView::set_suppressed`]: an overlay that is not a
//!   deferred draw, a pane drag) or when [`NativeView::hide`] is called for an element GPUI stopped laying out (a row a
//!   list scrolled away); its state is kept. A clip that is hidden pauses and does not resume by itself.
//! - **Focus.** A mouse-down GPUI hears (one outside every native view) hands the keyboard back to GPUI's view when a
//!   native view held it.
//! - **Lifetime.** The view goes with its last handle (or [`NativeView::remove`], which also takes its surface out
//!   of the window): its document closed, its player stopped and emptied.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    App, Bounds, DevicePixels, DispatchPhase, Element, ElementId, GlobalElementId,
    InspectorElementId, LayoutId, MouseDownEvent, Pixels, Style, Window, WindowCompositionSurface,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{msg_send, Encode, Encoding, MainThreadMarker};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::guard::{LinkGuard, Shield};
use super::{check, Action, Args, Kind, Playback, Refusal, Spec, State};
use crate::placement::{Placement, Rect4, Tracker};

#[link(name = "PDFKit", kind = "framework")]
unsafe extern "C" {}
#[link(name = "AVKit", kind = "framework")]
unsafe extern "C" {}
#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}
#[link(name = "QuickLookUI", kind = "framework")]
unsafe extern "C" {}

/// NSViewMaxXMargin | NSViewMinYMargin: the container keeps its distance from the window's top.
const TOP_LEFT: usize = 4 | 8;
/// NSViewWidthSizable | NSViewHeightSizable: a part fills its wrapper.
const FILL: usize = 2 | 16;
/// PDFKit's `kPDFDisplaySinglePageContinuous`.
const PDF_CONTINUOUS: isize = 1;
/// Quick Look's `QLPreviewViewStyleNormal`.
const QL_NORMAL: isize = 0;

/// CoreMedia's `CMTime` (value / timescale seconds), as AVFoundation passes it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct CMTime {
    value: i64,
    timescale: i32,
    flags: u32,
    epoch: i64,
}

// SAFETY: the C layout above, with the anonymous struct's encoding (`{?=qiIq}`).
unsafe impl Encode for CMTime {
    const ENCODING: Encoding = Encoding::Struct(
        "?",
        &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING],
    );
}

impl CMTime {
    /// `kCMTimeFlags_Valid`.
    const VALID: u32 = 1;

    fn seconds(self) -> Option<f64> {
        (self.flags & CMTime::VALID != 0 && self.timescale > 0)
            .then(|| self.value as f64 / f64::from(self.timescale))
    }

    fn at(seconds: f64) -> CMTime {
        CMTime {
            value: (seconds.max(0.0) * 600.0).round() as i64,
            timescale: 600,
            flags: CMTime::VALID,
            epoch: 0,
        }
    }
}

/// The view class a kind is drawn by.
fn class_name(kind: Kind) -> &'static std::ffi::CStr {
    match kind {
        Kind::Pdf => c"PDFView",
        Kind::Media => c"AVPlayerView",
        Kind::QuickLook => c"QLPreviewView",
    }
}

/// Whether this process can make a `kind` view (its class is loaded).
pub fn available(kind: Kind) -> bool {
    AnyClass::get(class_name(kind)).is_some()
}

fn class(name: &std::ffi::CStr) -> Result<&'static AnyClass, Refusal> {
    AnyClass::get(name)
        .ok_or_else(|| Refusal::Unavailable(format!("{} is not loaded", name.to_string_lossy())))
}

/// What a view of each kind holds besides itself.
enum Content {
    /// The PDF view's delegate, which refuses its links (PDFKit holds it weakly).
    Pdf {
        links: Retained<LinkGuard>,
    },
    Media {
        player: Retained<AnyObject>,
    },
    /// The preview, and the shield over it that takes its clicks (the view placed is their wrapper).
    QuickLook {
        preview: Retained<AnyObject>,
        shield: Retained<Shield>,
    },
}

struct Inner {
    kind: Kind,
    spec: Spec,
    view: Retained<AnyObject>,
    content: Content,
    /// GPUI's own view (the keyboard goes back to it).
    gpui_view: Retained<AnyObject>,
    surface: Option<WindowCompositionSurface>,
    /// The surface's AppKit view, or GPUI's view for a direct child.
    container: Retained<AnyObject>,
    tracker: RefCell<Tracker>,
    shown: Cell<bool>,
    suppressed: Cell<bool>,
    wanted_hidden: Cell<bool>,
    disposed: Cell<bool>,
    laid_out: Cell<u64>,
    /// Not yet shown: a PDF opens on its first page once it has its size (PDFKit, laid out at 1 x 1 first, would
    /// otherwise rest on the last).
    fresh: Cell<bool>,
}

/// One native view in a GPUI window. Cheap to clone (a handle); main thread only.
#[derive(Clone)]
pub struct NativeView(Rc<Inner>);

impl NativeView {
    /// Makes the view for `spec` in `window` (main thread, inside GPUI's update). It shows nothing until its
    /// element is laid out.
    pub fn new(spec: Spec, window: &mut Window) -> Result<NativeView, Refusal> {
        let gpui_view = crate::appkit::ns_view(window)
            .ok_or_else(|| Refusal::Unavailable("no AppKit view behind the window".into()))?;
        let mtm = MainThreadMarker::new()
            .ok_or_else(|| Refusal::Unavailable("native views live on the main thread".into()))?;
        let (view, content) = make(mtm, &spec)?;
        let (surface, container) = match compose(window) {
            Ok((surface, container)) => (Some(surface), container),
            Err(_) => (None, gpui_view.clone()),
        };
        // SAFETY: live NSViews on the main thread; the container retains its subview.
        unsafe {
            let _: () = msg_send![&*view, setHidden: Bool::YES];
            let _: () = msg_send![&*container, addSubview: &*view];
        }
        if let Some(surface) = &surface
            && let Ok(platform) = surface.platform_surface()
        {
            let _ = platform.set_visible(false);
        }
        Ok(NativeView(Rc::new(Inner {
            kind: spec.kind,
            spec,
            view,
            content,
            gpui_view,
            surface,
            container,
            tracker: RefCell::new(Tracker::default()),
            shown: Cell::new(false),
            suppressed: Cell::new(false),
            wanted_hidden: Cell::new(false),
            disposed: Cell::new(false),
            laid_out: Cell::new(0),
            fresh: Cell::new(true),
        })))
    }

    /// Whether `window` can host a native view (it has an AppKit view; a headless or test window has none).
    pub fn hostable(window: &Window) -> bool {
        crate::appkit::ns_view(window).is_some()
    }

    pub fn kind(&self) -> Kind {
        self.0.kind
    }

    pub fn spec(&self) -> &Spec {
        &self.0.spec
    }

    /// Whether the view sits on a composition surface (GPUI's deferred draws above it).
    pub fn composed(&self) -> bool {
        self.0.surface.is_some()
    }

    /// The element that keeps the view on its layout bounds: it fills its parent and paints nothing.
    pub fn element(&self) -> NativeViewElement {
        NativeViewElement { view: self.clone() }
    }

    /// Runs one action of the view's kind; any other word is refused ([`super::check`]) before AppKit hears it.
    pub fn call(&self, action: &str, args: Args) -> Result<State, Refusal> {
        let action = check(self.0.kind, action)?;
        if self.0.disposed.get() {
            return Err(Refusal::Gone);
        }
        self.run(action, args)
    }

    /// Whether the view is placed and not hidden.
    pub fn shown(&self) -> bool {
        self.0.shown.get()
    }

    /// How many times its element was laid out (a host that moves a list compares this before and after the move).
    pub fn laid_out(&self) -> u64 {
        self.0.laid_out.get()
    }

    /// How many times the view was moved.
    pub fn placements(&self) -> u64 {
        self.0.tracker.borrow().placements
    }

    /// Steps the view aside while `on` (an overlay that is not a deferred draw, a pane drag), its state kept.
    pub fn set_suppressed(&self, on: bool) {
        if self.0.suppressed.replace(on) != on {
            self.hide();
        }
    }

    /// Hides the view until its element places it again (an element GPUI stopped laying out stays where it was last
    /// placed until something hides it).
    pub fn hide(&self) {
        let mut tracker = self.0.tracker.borrow_mut();
        tracker.last = None;
        tracker.last_height = None;
        drop(tracker);
        self.apply(Placement::Hidden);
    }

    /// The view goes now and its surface leaves the window.
    pub fn remove(self, window: &mut Window) {
        self.0.dispose();
        if let Some(surface) = &self.0.surface {
            let id = surface.id();
            if let Ok(c) = window.enable_window_composition() {
                let _ = c.remove_surface(id);
            }
        }
    }

    fn run(&self, action: Action, args: Args) -> Result<State, Refusal> {
        let inner = &self.0;
        let view = &*inner.view;
        // SAFETY: AppKit, PDFKit and AVFoundation messages to live objects on the main thread, each to the class
        // the kind made (the allowlist above keeps a PDF action off a player view).
        unsafe {
            match action {
                Action::Dispose => {
                    inner.dispose();
                    return Ok(State::default());
                }
                Action::SetVisible => {
                    let Args::Flag(on) = args else {
                        return Err(Refusal::Args("Args::Flag(visible)"));
                    };
                    inner.wanted_hidden.set(!on);
                    self.hide();
                }
                Action::Focus => {
                    let window: Option<Retained<AnyObject>> = msg_send![view, window];
                    if let Some(window) = window {
                        let _: Bool = msg_send![&*window, makeFirstResponder: view];
                    }
                }
                Action::Blur => inner.give_back_keyboard(),
                Action::State => {}
                Action::PdfNext => {
                    let _: () = msg_send![view, goToNextPage: std::ptr::null::<AnyObject>()];
                }
                Action::PdfPrevious => {
                    let _: () = msg_send![view, goToPreviousPage: std::ptr::null::<AnyObject>()];
                }
                Action::PdfZoomIn => {
                    let _: () = msg_send![view, zoomIn: std::ptr::null::<AnyObject>()];
                }
                Action::PdfZoomOut => {
                    let _: () = msg_send![view, zoomOut: std::ptr::null::<AnyObject>()];
                }
                Action::PdfFitWidth => {
                    let _: () = msg_send![view, setAutoScales: Bool::YES];
                }
                Action::PdfGoToPage => {
                    let Args::Page(page) = args else {
                        return Err(Refusal::Args("Args::Page(n), 1-based"));
                    };
                    let doc: Option<Retained<AnyObject>> = msg_send![view, document];
                    let doc = doc.ok_or(Refusal::Args("a document"))?;
                    let count: usize = msg_send![&*doc, pageCount];
                    if page == 0 || page as usize > count {
                        return Err(Refusal::Args("a page inside the document"));
                    }
                    let target: Option<Retained<AnyObject>> =
                        msg_send![&*doc, pageAtIndex: page as usize - 1];
                    if let Some(target) = target {
                        let _: () = msg_send![view, goToPage: &*target];
                    }
                }
                Action::MediaPlay
                | Action::MediaPause
                | Action::MediaSeek
                | Action::MediaSetMuted
                | Action::MediaSetVolume => {
                    let Content::Media { player } = &inner.content else {
                        return Err(Refusal::Gone);
                    };
                    let player = &**player;
                    match (action, args) {
                        (Action::MediaPlay, _) => {
                            let _: () = msg_send![player, play];
                        }
                        (Action::MediaPause, _) => {
                            let _: () = msg_send![player, pause];
                        }
                        (Action::MediaSeek, Args::Seconds(s)) => {
                            let _: () = msg_send![player, seekToTime: CMTime::at(s)];
                        }
                        (Action::MediaSetMuted, Args::Flag(m)) => {
                            let _: () = msg_send![player, setMuted: Bool::new(m)];
                        }
                        (Action::MediaSetVolume, Args::Level(v)) => {
                            let _: () = msg_send![player, setVolume: v.clamp(0.0, 1.0)];
                        }
                        (Action::MediaSeek, _) => return Err(Refusal::Args("Args::Seconds(s)")),
                        (Action::MediaSetMuted, _) => {
                            return Err(Refusal::Args("Args::Flag(muted)"));
                        }
                        _ => return Err(Refusal::Args("Args::Level(0 to 1)")),
                    }
                }
            }
        }
        Ok(self.state())
    }

    /// The view's state now.
    pub fn state(&self) -> State {
        let inner = &self.0;
        let view = &*inner.view;
        // SAFETY: getters on live objects on the main thread, per the kind's class.
        unsafe {
            let page = match inner.content {
                Content::Pdf { .. } => {
                    let doc: Option<Retained<AnyObject>> = msg_send![view, document];
                    let current: Option<Retained<AnyObject>> = msg_send![view, currentPage];
                    doc.map(|doc| {
                        let count: usize = msg_send![&*doc, pageCount];
                        let at = current.map_or(0, |p| {
                            let i: usize = msg_send![&*doc, indexForPage: &*p];
                            i + 1
                        });
                        (
                            at.min(u32::MAX as usize) as u32,
                            count.min(u32::MAX as usize) as u32,
                        )
                    })
                }
                _ => None,
            };
            let media = match &inner.content {
                Content::Media { player } => {
                    let rate: f32 = msg_send![&**player, rate];
                    let now: CMTime = msg_send![&**player, currentTime];
                    let muted: Bool = msg_send![&**player, isMuted];
                    let item: Option<Retained<AnyObject>> = msg_send![&**player, currentItem];
                    let duration = item.and_then(|item| {
                        let d: CMTime = msg_send![&*item, duration];
                        d.seconds()
                    });
                    Some(Playback {
                        playing: rate > 0.0,
                        seconds: now.seconds().unwrap_or(0.0),
                        duration,
                        muted: muted.as_bool(),
                    })
                }
                _ => None,
            };
            let refused = match &inner.content {
                Content::Pdf { links } => links.refused(),
                Content::QuickLook { shield, .. } => shield.swallowed(),
                Content::Media { .. } => 0,
            };
            State {
                refused,
                shown: inner.shown.get(),
                page,
                media,
            }
        }
    }

    fn place(&self, bounds: Rect4, mask: Rect4, height: f32, scale: f32) {
        let inner = &self.0;
        inner.laid_out.set(inner.laid_out.get() + 1);
        if inner.disposed.get() {
            return;
        }
        if inner.suppressed.get() || inner.wanted_hidden.get() {
            if inner.shown.get() {
                self.hide();
            }
            return;
        }
        let placed =
            inner
                .tracker
                .borrow_mut()
                .place(bounds, mask, height, scale, inner.surface.is_some());
        if let Some(placement) = placed {
            self.apply(placement);
        }
    }

    fn apply(&self, placement: Placement) {
        let inner = &self.0;
        let surface = inner
            .surface
            .as_ref()
            .and_then(|s| s.platform_surface().ok());
        let view_frame = match placement {
            Placement::Composed { surface_px, view } => {
                if let Some(surface) = &surface {
                    let device = Bounds {
                        origin: gpui::point(
                            DevicePixels(surface_px[0]),
                            DevicePixels(surface_px[1]),
                        ),
                        size: gpui::size(DevicePixels(surface_px[2]), DevicePixels(surface_px[3])),
                    };
                    let _ = surface.set_bounds(device);
                    let _ = surface.set_visible(true);
                }
                Some(view)
            }
            Placement::Direct { view } => Some(view),
            Placement::Hidden => {
                if let Some(surface) = &surface {
                    let _ = surface.set_visible(false);
                }
                None
            }
        };
        // SAFETY: AppKit setters and getters on live views on the main thread.
        unsafe {
            match view_frame {
                Some([x, y, w, h]) => {
                    let flipped: Bool = msg_send![&*inner.container, isFlipped];
                    let bounds: NSRect = msg_send![&*inner.container, bounds];
                    let (x, y, w, h) = (f64::from(x), f64::from(y), f64::from(w), f64::from(h));
                    let y = if flipped.as_bool() {
                        y
                    } else {
                        bounds.size.height - y - h
                    };
                    let frame = NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
                    // A PDF keeps its page across a move or resize (PDFKit would keep the scroll's bottom), and opens
                    // on its first page.
                    let anchor: Option<Retained<AnyObject>> = match inner.content {
                        Content::Pdf { .. } if inner.fresh.replace(false) => {
                            let doc: Option<Retained<AnyObject>> =
                                msg_send![&*inner.view, document];
                            doc.and_then(|doc| msg_send![&*doc, pageAtIndex: 0usize])
                        }
                        Content::Pdf { .. } => msg_send![&*inner.view, currentPage],
                        _ => None,
                    };
                    let _: () = msg_send![&*inner.view, setFrame: frame];
                    let _: () = msg_send![&*inner.view, setHidden: Bool::NO];
                    inner.shown.set(true);
                    if let Some(page) = anchor {
                        let _: () = msg_send![&*inner.view, layoutDocumentView];
                        let _: () = msg_send![&*inner.view, goToPage: &*page];
                    }
                }
                None => {
                    let _: () = msg_send![&*inner.view, setHidden: Bool::YES];
                    if inner.shown.replace(false)
                        && let Content::Media { player } = &inner.content
                    {
                        // hidden pauses; coming back does not resume
                        let _: () = msg_send![&**player, pause];
                    }
                }
            }
        }
    }
}

impl Inner {
    /// Whether the keyboard is inside this view.
    fn holds_keyboard(&self) -> Option<Retained<AnyObject>> {
        // SAFETY: AppKit getters on live objects on the main thread.
        unsafe {
            let window: Option<Retained<AnyObject>> = msg_send![&*self.view, window];
            let window = window?;
            let first: Option<Retained<AnyObject>> = msg_send![&*window, firstResponder];
            let first = first?;
            let is_view: Bool = msg_send![&*first, isKindOfClass: objc2::class!(NSView)];
            if !is_view.as_bool() {
                return None;
            }
            let inside: Bool = msg_send![&*first, isDescendantOf: &*self.view];
            inside.as_bool().then_some(window)
        }
    }

    fn give_back_keyboard(&self) {
        if let Some(window) = self.holds_keyboard() {
            // SAFETY: GPUI's view is alive while its window is; main thread.
            unsafe {
                let _: Bool = msg_send![&*window, makeFirstResponder: &*self.gpui_view];
            }
        }
    }

    fn dispose(&self) {
        if self.disposed.replace(true) {
            return;
        }
        self.give_back_keyboard();
        // SAFETY: AppKit, PDFKit and AVFoundation messages to live objects on the main thread.
        unsafe {
            match &self.content {
                Content::Pdf { .. } => {
                    let _: () = msg_send![&*self.view, setDelegate: std::ptr::null::<AnyObject>()];
                    let _: () = msg_send![&*self.view, setDocument: std::ptr::null::<AnyObject>()];
                }
                Content::Media { player } => {
                    let _: () = msg_send![&**player, pause];
                    let _: () = msg_send![&**player, replaceCurrentItemWithPlayerItem: std::ptr::null::<AnyObject>()];
                    let _: () = msg_send![&*self.view, setPlayer: std::ptr::null::<AnyObject>()];
                }
                Content::QuickLook { preview, .. } => {
                    let _: () = msg_send![&**preview, close];
                }
            }
            let _: () = msg_send![&*self.view, removeFromSuperview];
        }
        if let Some(surface) = &self.surface
            && let Ok(platform) = surface.platform_surface()
        {
            let _ = platform.set_visible(false);
        }
        self.shown.set(false);
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.dispose();
    }
}

/// An NSString.
fn ns_string(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

/// A file URL for `spec`'s file (NSURL percent-encodes spaces, `#`, quotes and the rest).
fn file_url(spec: &Spec) -> Result<Retained<AnyObject>, Refusal> {
    let path = ns_string(&spec.file.to_string_lossy());
    // SAFETY: a class method returning an autoreleased NSURL, retained here.
    let url: Option<Retained<AnyObject>> =
        unsafe { msg_send![class(c"NSURL")?, fileURLWithPath: &*path] };
    url.ok_or_else(|| Refusal::Path("no file URL for the path".into()))
}

/// Makes the kind's view over its file.
fn make(mtm: MainThreadMarker, spec: &Spec) -> Result<(Retained<AnyObject>, Content), Refusal> {
    let url = file_url(spec)?;
    // a page-sized first frame: PDFKit lays a document out at the size it is made with
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(600.0, 800.0));
    // SAFETY: alloc/init pairs and setters of AppKit, PDFKit, AVKit and Quick Look classes on the main thread; each
    // init's result is checked before use.
    unsafe {
        match spec.kind {
            Kind::Pdf => {
                let doc: Option<Retained<AnyObject>> =
                    msg_send![msg_send![class(c"PDFDocument")?, alloc], initWithURL: &*url];
                let doc = doc.ok_or_else(|| Refusal::Unavailable("not a readable PDF".into()))?;
                let view: Option<Retained<AnyObject>> =
                    msg_send![msg_send![class(c"PDFView")?, alloc], initWithFrame: frame];
                let view =
                    view.ok_or_else(|| Refusal::Unavailable("PDFView init failed".into()))?;
                let _: () = msg_send![&*view, setAutoScales: Bool::YES];
                let _: () = msg_send![&*view, setDisplayMode: PDF_CONTINUOUS];
                let _: () = msg_send![&*view, setDocument: &*doc];
                // links are refused, never opened (guard.rs)
                let links = LinkGuard::new();
                let _: () = msg_send![&*view, setDelegate: &*links];
                Ok((view, Content::Pdf { links }))
            }
            Kind::Media => {
                let player: Option<Retained<AnyObject>> =
                    msg_send![class(c"AVPlayer")?, playerWithURL: &*url];
                let player = player
                    .ok_or_else(|| Refusal::Unavailable("AVPlayer refused the file".into()))?;
                // never autoplay: the person presses play
                let _: () = msg_send![&*player, pause];
                let view: Option<Retained<AnyObject>> =
                    msg_send![msg_send![class(c"AVPlayerView")?, alloc], initWithFrame: frame];
                let view =
                    view.ok_or_else(|| Refusal::Unavailable("AVPlayerView init failed".into()))?;
                let _: () = msg_send![&*view, setPlayer: &*player];
                Ok((view, Content::Media { player }))
            }
            Kind::QuickLook => {
                let view: Option<Retained<AnyObject>> = msg_send![
                    msg_send![class(c"QLPreviewView")?, alloc],
                    initWithFrame: frame,
                    style: QL_NORMAL
                ];
                let view = view.ok_or_else(|| {
                    Refusal::Unavailable("Quick Look's view is unavailable".into())
                })?;
                let _: () = msg_send![&*view, setShouldCloseWithWindow: Bool::NO];
                let _: () = msg_send![&*view, setPreviewItem: &*url];
                // the preview and the shield over it (its links and menu take no click), in one wrapper
                let wrapper: Option<Retained<AnyObject>> =
                    msg_send![msg_send![class(c"NSView")?, alloc], initWithFrame: frame];
                let wrapper =
                    wrapper.ok_or_else(|| Refusal::Unavailable("NSView init failed".into()))?;
                let shield = Shield::new(mtm, frame, &view);
                for part in [&*view, &**shield as &AnyObject] {
                    let _: () = msg_send![part, setAutoresizingMask: FILL];
                    let _: () = msg_send![&*wrapper, addSubview: part];
                }
                Ok((
                    wrapper,
                    Content::QuickLook {
                        preview: view,
                        shield,
                    },
                ))
            }
        }
    }
}

/// A native surface of the window's composition and its AppKit view.
fn compose(window: &mut Window) -> Result<(WindowCompositionSurface, Retained<AnyObject>), String> {
    let surface = window
        .enable_window_composition()
        .and_then(|c| c.create_native_surface())
        .map_err(|e| format!("window composition: {e:#}"))?;
    let handle = surface
        .platform_surface()
        .and_then(|p| p.platform_handle())
        .map_err(|e| format!("no platform handle: {e:#}"))?;
    let container = *handle
        .downcast::<usize>()
        .map_err(|_| "the surface gave no AppKit view".to_string())?;
    if container == 0 {
        return Err("the surface's AppKit view is null".into());
    }
    // SAFETY: the surface keeps its live NSView; retained here for the view's lifetime, main thread.
    let container = unsafe { Retained::retain(container as *mut AnyObject) }
        .ok_or_else(|| "the surface's AppKit view is null".to_string())?;
    // SAFETY: AppKit setters on a live view on the main thread.
    unsafe {
        let _: () = msg_send![&*container, setAutoresizingMask: TOP_LEFT];
        let _: () = msg_send![&*container, setWantsLayer: Bool::YES];
    }
    Ok((surface, container))
}

fn rect4(b: Bounds<Pixels>) -> Rect4 {
    [
        f32::from(b.origin.x),
        f32::from(b.origin.y),
        f32::from(b.size.width),
        f32::from(b.size.height),
    ]
}

/// The element that keeps a [`NativeView`] on its layout bounds: it fills its parent and paints nothing (the view
/// draws itself). Each prepaint hands its bounds and the visible region to the view, which moves only when they
/// changed; it never asks for a frame.
pub struct NativeViewElement {
    view: NativeView,
}

// gpui-fast 0.1.17: an `Element` is its own `IntoElement` through gpui's blanket impl.

impl Element for NativeViewElement {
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
        self.view
            .place(rect4(bounds), mask, height, window.scale_factor());
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        // A mouse-down GPUI hears landed outside every native view: the keyboard comes back to GPUI.
        let inner = Rc::downgrade(&self.view.0);
        window.on_mouse_event(move |_: &MouseDownEvent, phase, _, _| {
            if phase == DispatchPhase::Capture
                && let Some(inner) = inner.upgrade()
            {
                inner.give_back_keyboard();
            }
        });
    }
}

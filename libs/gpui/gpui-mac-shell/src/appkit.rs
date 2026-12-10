//! The AppKit calls GPUI does not make, for unattended runs (carried): with `no_focus` the app is an Accessory app that
//! never activates and the window floats on every Space with the mouse passing through, so a measurement or a
//! screenshot never takes the Mac's focus; and the window number `screencapture -l` names.

use objc2::rc::Retained;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSScreen, NSView, NSWindow,
    NSWindowCollectionBehavior,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// NSFloatingWindowLevel.
const FLOATING_LEVEL: isize = 3;

/// The menu-bar display's usable rectangle in logical points, with top-left
/// origin for GPUI window placement. Read-only; excludes menu bar and Dock.
pub fn primary_work_area() -> Option<(f64, f64, f64, f64)> {
    let mtm = MainThreadMarker::new()?;
    let screen = NSScreen::screens(mtm).firstObject()?;
    let full = screen.frame();
    let visible = screen.visibleFrame();
    Some((
        visible.origin.x,
        full.size.height - visible.origin.y - visible.size.height,
        visible.size.width,
        visible.size.height,
    ))
}

/// The GPUI application with the Accessory policy set BEFORE its run loop. GPUI's macOS platform applies the policy it
/// holds in `applicationDidFinishLaunching:` and only then calls `run`'s callback, so [`accessory`] called from the
/// callback leaves the app Regular for a moment ("an accessory app must not register in the Dock during launch, so its
/// policy has to precede the run loop", gpui-fast-macos `platform.rs`). On macOS `WindowingRequest::Headless` only sets
/// the Accessory policy: windows still open and draw (gpui-fast `App::request_windowing`'s documentation).
pub fn accessory_application() -> gpui::Application {
    gpui_platform::application().with_windowing(gpui::WindowingRequest::Headless)
}

/// No Dock icon, no menu bar of its own, never activated (`open -g` already launches it in the background).
pub fn accessory() {
    if let Some(mtm) = MainThreadMarker::new() {
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    }
}

/// The NSWindow behind a GPUI window. Read it inside GPUI's update, then make AppKit calls on it OUTSIDE that update
/// (from a spawned task): a call that makes AppKit resize or re-key the window re-enters GPUI's callbacks, and the
/// app is already borrowed inside an update (whisper's `after_update`, Plume's deferred native calls).
pub fn ns_window(window: &gpui::Window) -> Option<Retained<NSWindow>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    // SAFETY: GPUI hands out its live content view; it outlives this call, which runs on the main thread.
    let view: &NSView = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
    view.window()
}

/// The window's number; with `no_focus`, float it on every Space, let the mouse through and order it front without
/// activating the app.
pub fn window_number(window: &gpui::Window, no_focus: bool) -> Option<isize> {
    let ns = ns_window(window)?;
    if no_focus {
        ns.setLevel(FLOATING_LEVEL);
        ns.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        ns.setIgnoresMouseEvents(true);
        ns.orderFrontRegardless();
    }
    Some(ns.windowNumber())
}

/// Whether a closed window's NSWindow and its content view are still alive: weak references taken while the window is
/// open. Dropping AccessKit's subclassing adapter when GPUI drops the window is what lets both go (oxideterm's
/// `gpui_macos/src/window.rs:1425-1433`: adapter -> content view -> GPUIView -> window state is a cycle otherwise); a
/// reference that still loads after the close is the leak, one window per close.
pub struct Liveness {
    window: objc2::rc::Weak<NSWindow>,
    view: objc2::rc::Weak<NSView>,
    held: Option<Retained<NSWindow>>,
}

impl Liveness {
    /// Weak references to the window's NSWindow and content view (None without an AppKit window).
    pub fn of(window: &gpui::Window) -> Option<Liveness> {
        let ns = ns_window(window)?;
        let view = ns.contentView()?;
        Some(Liveness {
            window: objc2::rc::Weak::from_retained(&ns),
            view: objc2::rc::Weak::from_retained(&view),
            held: None,
        })
    }

    /// Keeps a strong reference to the window, a leak on purpose: the gate's canary, which the count must catch.
    pub fn hold(&mut self) {
        self.held = self.window.load();
    }

    /// (the NSWindow is alive, the content view is alive).
    pub fn alive(&self) -> (bool, bool) {
        (self.window.load().is_some(), self.view.load().is_some())
    }
}

/// Moves the window by `by` points (y down, as GPUI's). Call it outside GPUI's update (from a task): AppKit's move
/// calls back into GPUI.
pub fn move_window_by(ns: &NSWindow, by: (f32, f32)) {
    let f = ns.frame();
    ns.setFrameOrigin(objc2_foundation::NSPoint::new(
        f.origin.x + f64::from(by.0),
        f.origin.y - f64::from(by.1),
    ));
}

/// Sets the window's size to `width` x `height` points, its right and bottom edges where they are (a panel that changes
/// size in place). Outside GPUI's update, as [`move_window_by`].
pub fn resize_keeping_bottom_right(ns: &NSWindow, width: f32, height: f32) {
    let f = ns.frame();
    let (w, h) = (f64::from(width), f64::from(height));
    ns.setFrame_display(
        objc2_foundation::NSRect::new(
            objc2_foundation::NSPoint::new(f.origin.x + f.size.width - w, f.origin.y),
            objc2_foundation::NSSize::new(w, h),
        ),
        true,
    );
}

/// Makes the window key without activating the app (the frontmost app keeps the keyboard; AppKit puts a key window's
/// views in the responder chain it observes, the path of tusk's close abort). Returns (the window is key, the app is
/// active) afterwards; the second must stay false.
pub fn make_key_without_activating(window: &gpui::Window) -> Option<(bool, bool)> {
    let ns = ns_window(window)?;
    ns.makeKeyWindow();
    Some((ns.isKeyWindow(), app_is_active()))
}

/// Whether this app took the focus (an Accessory app driven by the gate must never): this process is the frontmost
/// application ([`crate::focus::is_frontmost`]). Not `NSApp.isActive`, which a terminal's child reads from its
/// terminal.
pub fn app_is_active() -> bool {
    crate::focus::is_frontmost()
}

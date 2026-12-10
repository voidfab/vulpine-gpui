//! What keeps a native view from leaving the window: a PDF link is refused, never opened, and a Quick Look document
//! takes no click. PDFKit opens a link's URL through the workspace (any app, any scheme) unless its view's delegate
//! answers `PDFViewWillClickOnLink:withURL:`, and a remote go-to (another PDF) unless it answers
//! `PDFViewOpenPDF:forRemoteGoToAction:`: [`LinkGuard`] answers both and does nothing, so only the document's own jumps
//! (which PDFKit follows inside the view) still work. Quick Look has no such hook, and an Office preview's links are
//! live: [`Shield`] lies over the preview, swallows every click and its menu, and hands the scroll wheel to the view
//! under the pointer, so the pages still scroll.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSResponder, NSView};
use objc2_foundation::{NSPoint, NSRect};

/// What [`LinkGuard`] counts.
#[derive(Debug, Default)]
pub struct LinkIvars {
    refused: AtomicU64,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the guard implements no Drop, and its one ivar is atomic.
    #[unsafe(super(NSObject))]
    #[name = "VulpineNativeViewLinkGuard"]
    #[ivars = LinkIvars]
    pub struct LinkGuard;

    unsafe impl NSObjectProtocol for LinkGuard {}

    impl LinkGuard {
        /// PDFViewDelegate: a link to a URL was clicked. Refused: nothing is opened.
        #[unsafe(method(PDFViewWillClickOnLink:withURL:))]
        fn will_click_on_link(&self, _view: *mut AnyObject, _url: *mut AnyObject) {
            self.ivars().refused.fetch_add(1, Relaxed);
        }

        /// PDFViewDelegate: a go-to into another PDF file. Refused: no other file is read.
        #[unsafe(method(PDFViewOpenPDF:forRemoteGoToAction:))]
        fn open_remote(&self, _view: *mut AnyObject, _action: *mut AnyObject) {
            self.ivars().refused.fetch_add(1, Relaxed);
        }
    }
);

impl LinkGuard {
    pub fn new() -> Retained<LinkGuard> {
        let this = LinkGuard::alloc().set_ivars(LinkIvars::default());
        // SAFETY: NSObject's designated initializer on a freshly allocated guard.
        unsafe { msg_send![super(this), init] }
    }

    /// Links and remote go-tos refused so far.
    pub fn refused(&self) -> u64 {
        self.ivars().refused.load(Relaxed)
    }
}

/// What [`Shield`] forwards to and counts.
#[derive(Debug, Default)]
pub struct ShieldIvars {
    /// The view the scroll wheel goes to (the preview; retained by its wrapper while the shield lives).
    target: Cell<usize>,
    swallowed: Cell<u64>,
}

define_class!(
    // SAFETY: NSView subclassed on the main thread only; no Drop; the ivars are plain cells read on the main thread.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VulpineNativeViewShield"]
    #[ivars = ShieldIvars]
    pub struct Shield;

    impl Shield {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: *mut AnyObject) {
            self.swallow();
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, _event: *mut AnyObject) {
            self.swallow();
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, _event: *mut AnyObject) {
            self.swallow();
        }

        /// No context menu (Quick Look's offers "Open with").
        #[unsafe(method(menuForEvent:))]
        fn menu_for_event(&self, _event: *mut AnyObject) -> *mut AnyObject {
            std::ptr::null_mut()
        }

        /// The wheel goes to the view under the pointer inside the preview, so its pages scroll.
        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: *mut AnyObject) {
            let target = self.ivars().target.get() as *mut AnyObject;
            if target.is_null() || event.is_null() {
                return;
            }
            // SAFETY: the target is alive while its wrapper holds both; AppKit calls on the main thread.
            unsafe {
                let at: NSPoint = msg_send![event, locationInWindow];
                let parent: *mut AnyObject = msg_send![target, superview];
                let hit: *mut AnyObject = if parent.is_null() {
                    std::ptr::null_mut()
                } else {
                    let local: NSPoint =
                        msg_send![parent, convertPoint: at, fromView: std::ptr::null::<AnyObject>()];
                    msg_send![target, hitTest: local]
                };
                let to = if hit.is_null() { target } else { hit };
                let _: () = msg_send![to, scrollWheel: event];
            }
        }
    }
);

impl Shield {
    /// A shield of `frame` that forwards the wheel to `target`.
    pub fn new(mtm: MainThreadMarker, frame: NSRect, target: &AnyObject) -> Retained<Shield> {
        let ivars = ShieldIvars::default();
        ivars.target.set(target as *const AnyObject as usize);
        let this = Shield::alloc(mtm).set_ivars(ivars);
        // SAFETY: NSView's designated initializer on a freshly allocated shield, main thread.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    /// Clicks and menus swallowed so far.
    pub fn swallowed(&self) -> u64 {
        self.ivars().swallowed.get()
    }

    fn swallow(&self) {
        let ivars = self.ivars();
        ivars.swallowed.set(ivars.swallowed.get() + 1);
    }
}

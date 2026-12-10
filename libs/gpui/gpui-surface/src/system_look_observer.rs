//! The macOS half of [`super`]: reading the look and following it. Main thread only.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::future::poll_fn;
use std::rc::Rc;
use std::task::{Poll, Waker};

use gpui::{App, Subscription};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{class, define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::NSString;

use super::{hsla_of_srgb, IconAppearanceToken, SystemLook, WATCHED_KEYS};

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification: &'static NSString;
}

/// The look now: the icon style's token (absent: "Default"), the accent when the style is tinted, Reduce Transparency.
/// Never call it inside a defaults KVO callback (the preferences lock is held there); [`observe`] defers its reads.
pub fn current() -> SystemLook {
    // SAFETY: class methods and getters of NSUserDefaults, NSWorkspace, NSColor and NSColorSpace that take the
    // arguments given and return the types declared; every object is checked for nil before use.
    unsafe {
        let defaults: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
        let key = NSString::from_str(super::ICON_APPEARANCE_KEY);
        let token = if defaults.is_null() {
            None
        } else {
            let value: Option<Retained<NSString>> = msg_send![defaults, stringForKey: &*key];
            value.and_then(|v| IconAppearanceToken::parse(&v.to_string()))
        };
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let reduce = !workspace.is_null()
            && msg_send![workspace, accessibilityDisplayShouldReduceTransparency];
        let accent = if token.is_some_and(IconAppearanceToken::is_tinted) {
            accent()
        } else {
            None
        };
        SystemLook::from_token(token, accent, reduce)
    }
}

/// The system accent (`NSColor.controlAccentColor`) in sRGB.
unsafe fn accent() -> Option<gpui::Hsla> {
    // SAFETY: the caller's main-thread contract; NSColor getters on a non-nil colour.
    unsafe {
        let color: *mut AnyObject = msg_send![class!(NSColor), controlAccentColor];
        let space: *mut AnyObject = msg_send![class!(NSColorSpace), sRGBColorSpace];
        if color.is_null() || space.is_null() {
            return None;
        }
        let srgb: *mut AnyObject = msg_send![color, colorUsingColorSpace: space];
        if srgb.is_null() {
            return None;
        }
        let r: f64 = msg_send![srgb, redComponent];
        let g: f64 = msg_send![srgb, greenComponent];
        let b: f64 = msg_send![srgb, blueComponent];
        Some(hsla_of_srgb(r as f32, g as f32, b as f32))
    }
}

/// The newest look not yet handed to the app, and the task waiting for it.
#[derive(Default)]
struct Slot {
    latest: Cell<Option<SystemLook>>,
    waker: RefCell<Option<Waker>>,
    alive: Cell<bool>,
}

impl Slot {
    fn put(&self, look: SystemLook) {
        self.latest.set(Some(look));
        if let Some(waker) = self.waker.borrow_mut().take() {
            waker.wake();
        }
    }
}

struct WatcherIvars {
    slot: Rc<Slot>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; the watcher lives on the main thread only and has no Drop of
    // its own (its registrations are removed by `Registration`'s).
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = WatcherIvars]
    struct Watcher;

    unsafe impl NSObjectProtocol for Watcher {}

    impl Watcher {
        /// KVO on the global domain. Only enqueues: the preferences lock is held here, and a read would re-enter it.
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn observe_value(
            &self,
            _key_path: *mut AnyObject,
            _object: *mut AnyObject,
            _change: *mut AnyObject,
            _context: *mut c_void,
        ) {
            self.defer_read();
        }

        /// NSWorkspace's accessibility display options changed (Reduce Transparency among them).
        #[unsafe(method(accessibilityChanged:))]
        fn accessibility_changed(&self, _note: *mut AnyObject) {
            self.defer_read();
        }

        /// The deferred read, on the main run loop once the callback that asked for it has returned.
        #[unsafe(method(readLook))]
        fn read_look(&self) {
            let slot = &self.ivars().slot;
            if slot.alive.get() {
                slot.put(current());
            }
        }
    }
);

impl Watcher {
    fn defer_read(&self) {
        // SAFETY: `readLook` is this class's method taking no argument; waitUntilDone NO only enqueues it, even on the
        // main thread, so it never runs inside the callback.
        unsafe {
            let _: () = msg_send![
                self,
                performSelectorOnMainThread: sel!(readLook),
                withObject: std::ptr::null::<AnyObject>(),
                waitUntilDone: false,
            ];
        }
    }
}

/// The watcher registered with the defaults and the workspace's centre; dropped, it unregisters.
struct Registration {
    watcher: Retained<Watcher>,
}

impl Registration {
    fn new(mtm: MainThreadMarker, slot: Rc<Slot>) -> Registration {
        let watcher: Retained<Watcher> = {
            let this = Watcher::alloc(mtm).set_ivars(WatcherIvars { slot });
            // SAFETY: NSObject's designated initializer on a freshly allocated watcher.
            unsafe { msg_send![super(this), init] }
        };
        // SAFETY: addObserver calls on the shared defaults and the shared workspace's centre with a live observer, key
        // paths and a selector the watcher implements; `Registration`'s Drop removes each.
        unsafe {
            let defaults: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
            if !defaults.is_null() {
                for key in WATCHED_KEYS {
                    let key = NSString::from_str(key);
                    let _: () = msg_send![
                        defaults,
                        addObserver: &*watcher,
                        forKeyPath: &*key,
                        options: 0usize,
                        context: std::ptr::null_mut::<c_void>(),
                    ];
                }
            }
            let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            if !workspace.is_null() {
                let center: *mut AnyObject = msg_send![workspace, notificationCenter];
                if !center.is_null() {
                    let _: () = msg_send![
                        center,
                        addObserver: &*watcher,
                        selector: sel!(accessibilityChanged:),
                        name: NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                        object: std::ptr::null::<AnyObject>(),
                    ];
                }
            }
        }
        Registration { watcher }
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.watcher.ivars().slot.alive.set(false);
        // SAFETY: removes exactly what `new` added, on the main thread (a Subscription is dropped there).
        unsafe {
            let defaults: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
            if !defaults.is_null() {
                for key in WATCHED_KEYS {
                    let key = NSString::from_str(key);
                    let _: () =
                        msg_send![defaults, removeObserver: &*self.watcher, forKeyPath: &*key];
                }
            }
            let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            if !workspace.is_null() {
                let center: *mut AnyObject = msg_send![workspace, notificationCenter];
                if !center.is_null() {
                    let _: () = msg_send![center, removeObserver: &*self.watcher];
                }
            }
        }
    }
}

/// Calls `f` with the new look each time the person changes the icon style, the accent, light or dark, or Reduce
/// Transparency, until the subscription is dropped. It does not call `f` at once: read [`current`] for the look now.
/// Several changes before the app runs again arrive as one call with the newest look. Main thread only; off it (a
/// test runner) nothing is watched and `f` is never called.
pub fn observe(cx: &mut App, mut f: impl FnMut(SystemLook, &mut App) + 'static) -> Subscription {
    let Some(mtm) = MainThreadMarker::new() else {
        return Subscription::new(|| {});
    };
    let slot = Rc::new(Slot {
        alive: Cell::new(true),
        ..Slot::default()
    });
    let registration = Registration::new(mtm, slot.clone());
    let waiting = slot.clone();
    let task = cx.spawn(async move |cx| loop {
        let look = poll_fn(|task| match waiting.latest.take() {
            Some(look) => Poll::Ready(look),
            None => {
                *waiting.waker.borrow_mut() = Some(task.waker().clone());
                Poll::Pending
            }
        })
        .await;
        if !waiting.alive.get() {
            break;
        }
        cx.update(|cx| f(look, cx));
    });
    Subscription::new(move || {
        drop(registration);
        drop(task);
    })
}

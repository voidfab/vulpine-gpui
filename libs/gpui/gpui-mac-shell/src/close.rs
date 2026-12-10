//! A closed window is freed at once. Otherwise a closed GPUI window can stay alive until the app's
//! next AppKit activity, the next window's open in the gate's cycle ("The last close lingers"): gpui-fast-macos closes
//! the NSWindow in a task on the main queue and then autoreleases it (`MacWindow::drop`,
//! `window.close(); window.autorelease();`). The autorelease pool that object lands in is the one around AppKit's
//! current event, drained only when an event is taken from the queue. An Accessory app that is not frontmost gets no
//! events, so its last closed window, the window's content view and its CAMetalLayer (the drawable's IOSurfaces with
//! it) wait for whatever comes next.
//!
//! The fix is a deliberate wake: after a window closes, once GPUI's close task has run, post one application-defined
//! event to the app's own queue. AppKit takes it, handles it as nothing, and drains the pool. [`install`] (which
//! every window app calls beside `vulpine_gpui_components::init`) does it for every close in the app, the titlebar's close
//! button included.
//! [`set_enabled`] turns it off for a control run (the test's) and back on.
//!
//! One wake is not always enough. A window AppKit animates out keeps itself alive for the animation: a titled window at
//! the normal level (`animationBehavior` Default: the Admin pop-outs) and GPUI's PopUp panel (`UtilityWindow`: the
//! conversation window) both outlive the first wake, while the kit's floating no-focus window, which AppKit does not
//! animate, is gone at it. The animation lets go of the window from outside any event, into the pool of the run loop
//! pass that waits for the next one, so the window, its view and its CAMetalLayer wait again. `tests/close_release.rs`
//! shows it (a second wake half a second later frees them; the same windows with `animationBehavior` None are freed at
//! the first). So the kit watches the windows that close (`NSWindowWillCloseNotification`, weak references only) and
//! wakes the app again every [`RECHECK`] while one of them is still alive, for at most [`GIVE_UP`]. [`stats`] counts
//! the closes, the wakes and the windows given up on (a window something else still holds, which no wake frees).
//!
//! [`Released`] is the count: weak references to a window's NSWindow, content view and layer, taken while it is open,
//! that say what is still alive after its close.

use std::cell::RefCell;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use block2::RcBlock;
use gpui::{App, Global, Subscription};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{msg_send, MainThreadMarker, Message};
use objc2_app_kit::{
    NSApplication, NSEvent, NSEventModifierFlags, NSEventType, NSView, NSWindow,
    NSWindowWillCloseNotification,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSPoint};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// The wake event's subtype (an application-defined event carries one): "vu" in ASCII, so a trace names it.
pub const WAKE_SUBTYPE: i16 = 0x7675;

/// How long after a close the wake is posted: GPUI's close task is queued on the main queue as the window drops,
/// this only has to come after it (one turn would do; a few ms make the order certain).
pub const AFTER_CLOSE: Duration = Duration::from_millis(20);

/// How often a closed window that is still alive is looked at again, with one more wake each time.
pub const RECHECK: Duration = Duration::from_millis(50);

/// How long the kit keeps waking for a closed window before it gives up on it: longer than AppKit's close animations.
pub const GIVE_UP: Duration = Duration::from_secs(2);

/// What the wakes did in this app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Stats {
    /// GPUI windows closed while the wake was on.
    pub closes: usize,
    /// Wake events posted.
    pub wakes: usize,
    /// Closes after which a closed window was still alive [`GIVE_UP`] later.
    pub given_up: usize,
}

struct CloseWake {
    enabled: bool,
    stats: Stats,
    _subscription: Subscription,
    _observer: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
}

thread_local! {
    /// The NSWindows that closed and may still be alive (weak references; main thread only).
    static CLOSING: RefCell<Vec<Weak<NSWindow>>> = const { RefCell::new(Vec::new()) };
}

/// Whether a window that closed is still alive; forgets those that are gone.
fn closing_alive() -> bool {
    CLOSING.with(|closing| {
        let mut closing = closing.borrow_mut();
        closing.retain(|w| w.load().is_some());
        !closing.is_empty()
    })
}

/// Watches every NSWindow of this app that closes (weak references in [`CLOSING`]).
fn observe_closes() -> Option<Retained<ProtocolObject<dyn NSObjectProtocol>>> {
    MainThreadMarker::new()?;
    let block = RcBlock::new(|note: NonNull<NSNotification>| {
        // SAFETY: AppKit hands the block a live notification for the duration of the call.
        let note = unsafe { note.as_ref() };
        let Some(window) = note.object().and_then(|o| o.downcast::<NSWindow>().ok()) else {
            return;
        };
        CLOSING.with(|closing| closing.borrow_mut().push(Weak::from_retained(&window)));
    });
    // SAFETY: the name is AppKit's own constant; queue None runs the block on the posting thread, the main one
    // (AppKit closes windows there); object None: every window.
    Some(unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowWillCloseNotification),
            None,
            None,
            &block,
        )
    })
}

impl Global for CloseWake {}

/// Posts one application-defined event to this app's queue, so AppKit's run loop takes an event and drains its
/// autorelease pool. False off the main thread or when the app's run loop is not running (a headless test app).
pub fn wake() -> bool {
    if !run_loop_running() {
        return false;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let app = NSApplication::sharedApplication(mtm);
    let Some(event) =
        NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
            NSEventType::ApplicationDefined,
            NSPoint::new(0.0, 0.0),
            NSEventModifierFlags(0),
            0.0,
            0,
            None,
            WAKE_SUBTYPE,
            0,
            0,
        )
    else {
        return false;
    };
    app.postEvent_atStart(&event, false);
    true
}

/// Whether this is the main thread of an app whose AppKit run loop is running (`NSApp.isRunning`).
fn run_loop_running() -> bool {
    MainThreadMarker::new().is_some_and(|mtm| NSApplication::sharedApplication(mtm).isRunning())
}

/// Posts a wake and counts it.
fn wake_counted(cx: &mut App) {
    if wake() {
        cx.global_mut::<CloseWake>().stats.wakes += 1;
    }
}

/// Wakes the run loop after every window close in this app ([`AFTER_CLOSE`] after it), then again every [`RECHECK`]
/// while a window that closed is still alive, up to [`GIVE_UP`]. Idempotent.
pub fn install(cx: &mut App) {
    if cx.has_global::<CloseWake>() {
        return;
    }
    let subscription = cx.on_window_closed(|cx, _| {
        // Nothing to wake in a headless or test app (no AppKit run loop): no task, no timer.
        if !cx.try_global::<CloseWake>().is_some_and(|w| w.enabled) || !run_loop_running() {
            return;
        }
        cx.global_mut::<CloseWake>().stats.closes += 1;
        cx.spawn(async move |cx| {
            cx.background_executor().timer(AFTER_CLOSE).await;
            let started = Instant::now();
            loop {
                cx.update(wake_counted);
                cx.background_executor().timer(RECHECK).await;
                if !closing_alive() {
                    break;
                }
                if started.elapsed() >= GIVE_UP {
                    cx.update(|cx| cx.global_mut::<CloseWake>().stats.given_up += 1);
                    break;
                }
            }
        })
        .detach();
    });
    cx.set_global(CloseWake {
        enabled: true,
        stats: Stats::default(),
        _subscription: subscription,
        _observer: observe_closes(),
    });
}

/// Turns the wake off (a control run that must show the linger) or back on; installs it first if needed.
pub fn set_enabled(cx: &mut App, enabled: bool) {
    install(cx);
    cx.global_mut::<CloseWake>().enabled = enabled;
}

/// What the wakes did in this app so far (all zero before [`install`]).
pub fn stats(cx: &App) -> Stats {
    cx.try_global::<CloseWake>()
        .map(|w| w.stats)
        .unwrap_or_default()
}

/// Weak references to a window's NSWindow, GPUI's view in it (the window handle's `ns_view`, a subview of the
/// content view) and that view's layer (the CAMetalLayer GPUI draws in: its `makeBackingLayer` is the renderer's),
/// taken while it is open.
pub struct Released {
    window: Weak<NSWindow>,
    view: Weak<NSView>,
    layer: Option<Weak<NSObject>>,
}

/// What of a closed window is still alive.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Remains {
    pub window: bool,
    pub view: bool,
    pub layer: bool,
}

impl Remains {
    pub fn any(&self) -> bool {
        self.window || self.view || self.layer
    }
}

impl Released {
    /// The references for `window` (None without an AppKit window).
    pub fn of(window: &gpui::Window) -> Option<Released> {
        let ns: Retained<NSWindow> = crate::appkit::ns_window(window)?;
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return None;
        };
        // SAFETY: GPUI hands out its live view, on the main thread (GPUI's update); retained before the borrow ends.
        let view: Retained<NSView> = unsafe { appkit.ns_view.cast::<NSView>().as_ref() }.retain();
        // SAFETY: `layer` is an NSView getter with no arguments, called on the main thread.
        let layer: Option<Retained<NSObject>> = unsafe { msg_send![&*view, layer] };
        Some(Released {
            window: Weak::from_retained(&ns),
            view: Weak::from_retained(&view),
            layer: layer.as_ref().map(Weak::from_retained),
        })
    }

    /// Whether the window had a layer when it was watched (GPUI's view is layer-backed: it should).
    pub fn has_layer(&self) -> bool {
        self.layer.is_some()
    }

    pub fn alive(&self) -> Remains {
        Remains {
            window: self.window.load().is_some(),
            view: self.view.load().is_some(),
            layer: self.layer.as_ref().is_some_and(|l| l.load().is_some()),
        }
    }
}

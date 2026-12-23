//! The overlay window policy: the Glyph's NSPanel rules for a GPUI window that floats over work.
//!
//! - a non-activating panel: style `Borderless | NonactivatingPanel`, `floatingPanel`, `becomesKeyOnlyIfNeeded`,
//!   `hidesOnDeactivate` off, no shadow, not opaque; ordered front without activating the app;
//! - key only while the window is interactive (the Glyph's Operations panel open), never main: hooks on GPUI's own
//!   panel class that answer for overlay windows and call GPUI's originals for every other window (no isa change:
//!   see [`OverlayWindow::attach`]); a borderless window's frame is not clamped into the visible frame, so it may sit flush
//!   with the top edge;
//! - the frame it is given, exactly: the Glyph overlay's `constrainFrameRect:toScreen:` override as a hook on the same
//!   class, answering the proposed frame for a window under the policy or put under [`hold_frame`]. AppKit constrains a
//!   frame when a window is ordered in, and with Stage Manager on that moved the orb window 156 pt off the face's
//!   stage; a window that is placed on something (a face, a card) sits there;
//! - the window-server flags: level 1000 (`NSScreenSaverWindowLevel`, over a full-screen app),
//!   `CanJoinAllSpaces | Stationary | IgnoresCycle | FullScreenAuxiliary`, `sharingType` none (no screen capture
//!   shows it), assigned unconditionally and REASSERTED on `NSApplicationDidChangeScreenParametersNotification`
//!   when a display is present (a lid open or a reconnect can drop them while NSWindow still reports them);
//! - hit regions: the window passes clicks through except over its hit rectangles, judged at the pointer on every
//!   mouse move (a global and a local NSEvent monitor; the Glyph polls every 16 ms, this wakes only when the mouse
//!   moves). Mouse monitors need no TCC grant.
//!
//! Open the window with [`overlay_options`] (GPUI's `PopUp` kind, the one GPUI makes as an NSPanel), take its
//! NSWindow with [`crate::appkit::ns_window`] inside GPUI's update, and call [`OverlayWindow::attach`] OUTSIDE it.
//!
//! [`WindowPolicy`] names what differs between the windows that take it: the Glyph's overlay
//! ([`WindowPolicy::OVERLAY`], level 1000, hidden from capture, click-through) and a panel a user reads
//! ([`WindowPolicy::PANEL`], the conversation window: level 101 below the overlay, capturable, takes every click, may
//! become key). Both are non-activating, never main and on every Space; [`OverlayWindow::attach_with`] applies one.
//!
//! A window its owner dresses by hand (the Glyph's face) keeps the window-server flags alone through [`ServerFlags`]:
//! the same assignment and the same reassertion on a display change, without the panel, key or hit-region rules.
//!
//! [`WindowPolicy::hiding_on_key_loss`] (an earlier conversation window did it): a panel that was key hides when it
//! stops being key (the user clicked another app or another window). The window's owner may take the hide itself
//! ([`OverlayWindow::on_key_loss`]: the conversation window slides out); without one the panel is ordered out.
//!
//! A window under the policy is ordered in and out through [`crate::window_order`]: AppKit never animates it (its
//! utility-window fade drew a near-black slab at every order-out), it leaves clear and comes back whole
//! ([`OverlayWindow::hide`], [`OverlayWindow::show`]).

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{sel, ClassType, MainThreadMarker};
use objc2_app_kit::{
    NSApplicationDidChangeScreenParametersNotification, NSEvent, NSEventMask, NSPanel, NSScreen,
    NSWindow, NSWindowCollectionBehavior, NSWindowDidResignKeyNotification, NSWindowSharingType,
    NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSPoint, NSRect};

/// `NSScreenSaverWindowLevel`: stacks over a full-screen app (the Glyph's `OVERLAY_WINDOW_LEVEL`).
pub const OVERLAY_LEVEL: isize = 1000;

/// NSPopUpMenuWindowLevel, GPUI's own for a `PopUp`: over normal and floating windows, under the overlay.
pub const PANEL_LEVEL: isize = 101;

/// What differs between the windows under the policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowPolicy {
    /// The window level, assigned and reasserted.
    pub level: isize,
    /// `sharingType` none: no screen capture or screen share shows the window.
    pub hidden_from_capture: bool,
    /// Clicks pass through except over the hit rectangles (judged on every mouse move); without it the window takes
    /// every click and installs no mouse monitor.
    pub click_through: bool,
    /// Hide when the window stops being key (it was key: the user clicked it, then clicked away).
    pub hide_on_key_loss: bool,
}

impl WindowPolicy {
    /// The Glyph's overlay.
    pub const OVERLAY: WindowPolicy = WindowPolicy {
        level: OVERLAY_LEVEL,
        hidden_from_capture: true,
        click_through: true,
        hide_on_key_loss: false,
    };

    /// A panel a user reads beside their work (the conversation window): under the overlay, in a capture like any
    /// window, every click its own.
    pub const PANEL: WindowPolicy = WindowPolicy {
        level: PANEL_LEVEL,
        hidden_from_capture: false,
        click_through: false,
        hide_on_key_loss: false,
    };

    /// This policy, hiding the window when it stops being key (freya's conversation window).
    pub const fn hiding_on_key_loss(self) -> WindowPolicy {
        WindowPolicy {
            hide_on_key_loss: true,
            ..self
        }
    }
}

/// Borderless and non-activating: a click on the panel never makes this app the active one.
pub fn style_mask() -> NSWindowStyleMask {
    NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel
}

/// On every Space, still under Mission Control, out of the window cycle, beside a full-screen app.
pub fn collection_behavior() -> NSWindowCollectionBehavior {
    NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::Stationary
        | NSWindowCollectionBehavior::IgnoresCycle
        | NSWindowCollectionBehavior::FullScreenAuxiliary
}

/// GPUI options for an overlay: a `PopUp` (GPUI's NSPanel), no titlebar, no focus at open, shown, transparent.
pub fn overlay_options(bounds: gpui::Bounds<gpui::Pixels>) -> gpui::WindowOptions {
    gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: true,
        kind: gpui::WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        window_background: gpui::WindowBackgroundAppearance::Transparent,
        // The overlay is never key, so GPUI's cap for inactive windows (about 30 fps for a frame that has next-frame
        // callbacks or an animation) would hold every one of its animations to half the display's rate; panoply's
        // shell-test measured that cap at 40 ms typing-to-frame (prototypes/shell-test/gpui/README.md).
        inactive_frame_interval: None,
        ..Default::default()
    }
}

/// A rectangle that takes clicks, in window points from the top left (GPUI's coordinates).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl HitRect {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

/// What decides click-through: the hit rectangles, and whether the window is interactive (then it takes every
/// click, like the Glyph with Operations open).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HitRegions {
    pub interactive: bool,
    pub rects: Vec<HitRect>,
}

impl HitRegions {
    /// Whether the window lets the mouse through at `local` (window points from the top left). Without a pointer
    /// reading, it passes clicks through only when nothing could take them (the Glyph's fallback).
    pub fn ignores_at(&self, local: Option<(f64, f64)>) -> bool {
        if self.interactive {
            return false;
        }
        match local {
            Some((x, y)) => !self.rects.iter().any(|rect| rect.contains(x, y)),
            None => self.rects.is_empty(),
        }
    }
}

/// A screen point (AppKit's, from the bottom left) in window points from the top left of `frame`.
pub fn window_point(frame: NSRect, screen: NSPoint) -> (f64, f64) {
    (
        screen.x - frame.origin.x,
        frame.origin.y + frame.size.height - screen.y,
    )
}

/// Why the policy could not be applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    /// AppKit calls belong on the main thread.
    NotMainThread,
    /// A non-activating style needs an NSPanel: open the window with [`overlay_options`] (GPUI's `PopUp`).
    NotAPanel(String),
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PolicyError::NotMainThread => write!(f, "the overlay policy runs on the main thread"),
            PolicyError::NotAPanel(class) => write!(
                f,
                "{class} is not an NSPanel; open the window with window_policy::overlay_options"
            ),
        }
    }
}

impl std::error::Error for PolicyError {}

/// Every flag the policy sets, read back from the NSWindow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowFlags {
    pub class: String,
    pub is_panel: bool,
    pub style_mask: usize,
    pub level: isize,
    pub collection_behavior: usize,
    pub sharing_type: usize,
    pub floating_panel: bool,
    pub becomes_key_only_if_needed: bool,
    pub hides_on_deactivate: bool,
    pub has_shadow: bool,
    pub opaque: bool,
    pub visible: bool,
    pub key: bool,
    pub can_become_key: bool,
    pub can_become_main: bool,
    pub ignores_mouse_events: bool,
    /// AppKit orders the window in and out unanimated ([`crate::window_order::at_once`]).
    pub ordered_at_once: bool,
}

thread_local! {
    /// The windows (by pointer) under the policy. Main thread only, like every caller.
    static OVERLAYS: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
    /// The overlay windows that may become key now.
    static KEY_ALLOWED: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
    /// The windows whose frame AppKit must not constrain ([`hold_frame`], every overlay).
    static EXACT: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
    /// Per hooked class: the implementations it had, for every window of it that is not an overlay.
    static ORIGINALS: RefCell<HashMap<usize, Originals>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Copy)]
struct Originals {
    can_become_key: Imp,
    can_become_main: Imp,
    constrain_frame: Imp,
}

type BoolImp = unsafe extern "C-unwind" fn(&AnyObject, Sel) -> Bool;
/// `- (NSRect)constrainFrameRect:(NSRect)frameRect toScreen:(NSScreen *)screen`.
type ConstrainImp = unsafe extern "C-unwind" fn(&AnyObject, Sel, NSRect, *mut AnyObject) -> NSRect;

fn is_overlay(this: &AnyObject) -> bool {
    let key = this as *const AnyObject as usize;
    OVERLAYS.with(|overlays| overlays.borrow().contains(&key))
}

/// The originals of the nearest hooked class of `this` (a KVO subclass of a hooked class inherits the hook).
fn originals_of(this: &AnyObject) -> Option<Originals> {
    let mut class = Some(AnyObject::class(this));
    while let Some(current) = class {
        let key = current as *const AnyClass as usize;
        if let Some(found) = ORIGINALS.with(|map| map.borrow().get(&key).copied()) {
            return Some(found);
        }
        class = current.superclass();
    }
    None
}

fn call_original(this: &AnyObject, sel: Sel, pick: fn(&Originals) -> Imp) -> Bool {
    match originals_of(this) {
        // SAFETY: the original is the class's own `- (BOOL)selector` implementation.
        Some(originals) => unsafe {
            let imp: BoolImp = std::mem::transmute(pick(&originals));
            imp(this, sel)
        },
        None => Bool::YES,
    }
}

extern "C-unwind" fn can_become_key(this: &AnyObject, sel: Sel) -> Bool {
    if is_overlay(this) {
        let key = this as *const AnyObject as usize;
        return Bool::new(KEY_ALLOWED.with(|allowed| allowed.borrow().contains(&key)));
    }
    call_original(this, sel, |o| o.can_become_key)
}

extern "C-unwind" fn can_become_main(this: &AnyObject, sel: Sel) -> Bool {
    if is_overlay(this) {
        return Bool::NO;
    }
    call_original(this, sel, |o| o.can_become_main)
}

/// The proposed frame, as is, for a window held to it; AppKit's own constraint for every other window.
extern "C-unwind" fn constrain_frame(
    this: &AnyObject,
    sel: Sel,
    proposed: NSRect,
    screen: *mut AnyObject,
) -> NSRect {
    let key = this as *const AnyObject as usize;
    if EXACT.with(|exact| exact.borrow().contains(&key)) {
        return proposed;
    }
    match originals_of(this) {
        // SAFETY: the original is the class's own `constrainFrameRect:toScreen:` implementation.
        Some(originals) => unsafe {
            let imp: ConstrainImp = std::mem::transmute(originals.constrain_frame);
            imp(this, sel, proposed, screen)
        },
        None => proposed,
    }
}

/// Point `sel` of `class` at `imp` (replacing the class's own method or adding an override of the inherited one)
/// and return the implementation it had.
///
/// # Safety
/// `imp` must have the signature of the method `sel` names.
unsafe fn hook(class: &AnyClass, sel: Sel, imp: Imp) -> Imp {
    let method = class
        .instance_method(sel)
        .expect("NSWindow implements the selector");
    let original = method.implementation();
    unsafe {
        let types = objc2::ffi::method_getTypeEncoding(method);
        objc2::ffi::class_replaceMethod(class as *const AnyClass as *mut AnyClass, sel, imp, types);
    }
    original
}

/// State the key and main rules on the window's own class (GPUI's `GPUIPanel`), once per class. Each hook asks
/// whether the window is an overlay and otherwise calls the class's original, so GPUI's other panels keep theirs.
///
/// Neither a subclass by `object_setClass` (what the Glyph does to tao's window) nor any isa change: GPUI's titled
/// panel carries an NSTitlebarView that key-value observes the window, and changing the window's class under it throws
/// `NSRangeException` when the style change removes the titlebar (measured).
fn hook_class(class: &'static AnyClass) {
    let key = class as *const AnyClass as usize;
    if ORIGINALS.with(|map| map.borrow().contains_key(&key)) {
        return;
    }
    // SAFETY: the first two hooks are `- (BOOL)selector` like NSWindow's canBecomeKeyWindow and canBecomeMainWindow;
    // the third has NSWindow's constrainFrameRect:toScreen: signature (ConstrainImp).
    let originals = unsafe {
        Originals {
            can_become_key: hook(
                class,
                sel!(canBecomeKeyWindow),
                std::mem::transmute::<BoolImp, Imp>(can_become_key as BoolImp),
            ),
            can_become_main: hook(
                class,
                sel!(canBecomeMainWindow),
                std::mem::transmute::<BoolImp, Imp>(can_become_main as BoolImp),
            ),
            constrain_frame: hook(
                class,
                sel!(constrainFrameRect:toScreen:),
                std::mem::transmute::<ConstrainImp, Imp>(constrain_frame as ConstrainImp),
            ),
        }
    };
    ORIGINALS.with(|map| map.borrow_mut().insert(key, originals));
}

/// The class to hook for `window`: a key-value observed window's class is KVO's dynamic subclass, so the class it
/// stands for.
fn own_class(window: &NSWindow) -> &'static AnyClass {
    let current = AnyObject::class(window);
    match current.superclass() {
        Some(parent) if current.name().to_bytes().starts_with(b"NSKVONotifying_") => parent,
        _ => current,
    }
}

/// AppKit no longer constrains `window`'s frame (main thread): every `setFrame` and order-in keeps the frame it was
/// given, as the Glyph's overlay panel does. For a window placed on something on screen, such as the orb window on the
/// face's stage, where Stage Manager's constraint on order-in moved it off its rect. Every [`OverlayWindow`] gets it;
/// [`release_frame`] gives the window AppKit's constraint back. Hooks the window's own class (GPUI's), once, like the
/// key and main rules: other windows of the class keep AppKit's answer.
pub fn hold_frame(window: &NSWindow) -> Result<(), PolicyError> {
    MainThreadMarker::new().ok_or(PolicyError::NotMainThread)?;
    hook_class(own_class(window));
    let key = window as *const NSWindow as usize;
    EXACT.with(|exact| exact.borrow_mut().insert(key));
    Ok(())
}

/// `window`'s frame is constrained by AppKit again (a window [`hold_frame`] held, before it goes).
pub fn release_frame(window: &NSWindow) {
    let key = window as *const NSWindow as usize;
    EXACT.with(|exact| exact.borrow_mut().remove(&key));
}

/// Whether AppKit's constraint is off for `window` ([`hold_frame`]).
pub fn holds_frame(window: &NSWindow) -> bool {
    let key = window as *const NSWindow as usize;
    EXACT.with(|exact| exact.borrow().contains(&key))
}

/// The window-server-facing part, assigned unconditionally: an equality check would skip the one case that needs
/// repairing (the Window Server re-registered the panel while NSWindow still reports the old flags).
fn assert_server_flags(window: &NSWindow, policy: WindowPolicy) {
    window.setLevel(policy.level);
    window.setCollectionBehavior(collection_behavior());
    window.setSharingType(if policy.hidden_from_capture {
        NSWindowSharingType::None
    } else {
        NSWindowSharingType::ReadOnly
    });
}

/// Reassert `policy`'s window-server flags on `window` at every `NSApplicationDidChangeScreenParametersNotification`
/// with a display present, counting each in `count`; the token is the caller's to remove.
fn observe_displays(
    window: &Retained<NSWindow>,
    policy: WindowPolicy,
    mtm: MainThreadMarker,
    count: &Rc<Cell<usize>>,
) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let weak = Weak::from_retained(window);
    let count = count.clone();
    let on_display = RcBlock::new(move |_: NonNull<NSNotification>| {
        // No display reported = mid-reconfiguration: touch nothing (the Glyph's display guard).
        if NSScreen::screens(mtm).count() == 0 {
            return;
        }
        if let Some(window) = weak.load() {
            assert_server_flags(&window, policy);
            count.set(count.get() + 1);
        }
    });
    // SAFETY: the name is AppKit's own constant; queue None runs the block on the posting (main) thread.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSApplicationDidChangeScreenParametersNotification),
            None,
            None,
            &on_display,
        )
    }
}

/// Removes an observer token `addObserverForName` returned.
fn remove_observer(observer: &Retained<ProtocolObject<dyn NSObjectProtocol>>) {
    // SAFETY: the token addObserverForName returned.
    unsafe {
        let token: &AnyObject = &*(Retained::as_ptr(observer) as *const AnyObject);
        NSNotificationCenter::defaultCenter().removeObserver(token);
    }
}

/// The window-server flags alone, for a window its owner dresses by hand rather than putting under [`OverlayWindow`]
/// (the Glyph's face: always click-through, ordered by its own placement): `policy`'s level and capture rule and the
/// overlay's collection behavior, assigned now and REASSERTED on every display change while this lives, as an
/// [`OverlayWindow`]'s are (a lid open or a reconnect can drop them while NSWindow still reports them).
/// Only `level` and `hidden_from_capture` are read from `policy`. Dropping it stops the reassertion (the window keeps
/// the flags it has).
pub struct ServerFlags {
    observer: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    reasserts: Rc<Cell<usize>>,
}

impl ServerFlags {
    /// Assign `policy`'s flags to `window` and keep them (main thread; any NSWindow, panel or not).
    pub fn keep(
        window: &Retained<NSWindow>,
        policy: WindowPolicy,
    ) -> Result<ServerFlags, PolicyError> {
        let mtm = MainThreadMarker::new().ok_or(PolicyError::NotMainThread)?;
        assert_server_flags(window, policy);
        let reasserts = Rc::new(Cell::new(0));
        let observer = observe_displays(window, policy, mtm, &reasserts);
        Ok(ServerFlags {
            observer: Some(observer),
            reasserts,
        })
    }

    /// How many display changes reasserted the flags.
    pub fn reasserts(&self) -> usize {
        self.reasserts.get()
    }
}

impl Drop for ServerFlags {
    fn drop(&mut self) {
        if let Some(observer) = self.observer.take() {
            remove_observer(&observer);
        }
    }
}

/// Judge the pointer at `screen` and set `ignoresMouseEvents` when it differs; returns whether it now ignores.
fn apply_cursor(
    window: &NSWindow,
    hit: &HitRegions,
    policy: WindowPolicy,
    screen: NSPoint,
) -> bool {
    let ignore = policy.click_through && hit.ignores_at(Some(window_point(window.frame(), screen)));
    if window.ignoresMouseEvents() != ignore {
        window.setIgnoresMouseEvents(ignore);
    }
    ignore
}

/// A GPUI window under the overlay policy. Dropping it removes its observer and monitors (the window keeps the
/// flags it has).
pub struct OverlayWindow {
    window: Retained<NSWindow>,
    policy: WindowPolicy,
    hit: Rc<RefCell<HitRegions>>,
    reasserts: Rc<Cell<usize>>,
    observer: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    monitors: Vec<Retained<AnyObject>>,
    /// The resign-key observer (with `hide_on_key_loss`), the owner's hide and how many key losses hid it.
    key_loss: Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>,
    on_key_loss: OwnerHide,
    key_losses: Rc<Cell<usize>>,
}

/// The owner's own hide for a key loss, shared with the resign-key observer (none: the panel is ordered out).
type OwnerHide = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

/// Watch `window` stop being key and hide it (through the owner's hide when one is set).
fn watch_key_loss(
    window: &Retained<NSWindow>,
    on_key_loss: &OwnerHide,
    key_losses: &Rc<Cell<usize>>,
) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let weak = Weak::from_retained(window);
    let (hide, count) = (on_key_loss.clone(), key_losses.clone());
    let on_resign = RcBlock::new(move |_: NonNull<NSNotification>| {
        let Some(window) = weak.load() else {
            return;
        };
        // Ordered out already (a hide that took the key with it): nothing to hide.
        if !window.isVisible() {
            return;
        }
        count.set(count.get() + 1);
        let owner = hide.borrow().clone();
        match owner {
            Some(hide) => hide(),
            None => crate::window_order::order_out(&window),
        }
    });
    let object: &AnyObject = window;
    // SAFETY: the name is AppKit's own constant; the object filter is this window; queue None runs the block on the
    // posting (main) thread.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowDidResignKeyNotification),
            Some(object),
            None,
            &on_resign,
        )
    }
}

impl OverlayWindow {
    /// Apply the whole policy to `window` (GPUI's panel), order it front without activating the app, and start the
    /// display-change reassertion and the hit-region tracking. Call it outside GPUI's update.
    pub fn attach(window: Retained<NSWindow>) -> Result<OverlayWindow, PolicyError> {
        OverlayWindow::attach_with(window, WindowPolicy::OVERLAY)
    }

    /// [`OverlayWindow::attach`] with `policy`'s level, capture and click rules (the rest is the same for every window).
    pub fn attach_with(
        window: Retained<NSWindow>,
        policy: WindowPolicy,
    ) -> Result<OverlayWindow, PolicyError> {
        let mtm = MainThreadMarker::new().ok_or(PolicyError::NotMainThread)?;
        if !window.isKindOfClass(NSPanel::class()) {
            return Err(PolicyError::NotAPanel(
                AnyObject::class(&window)
                    .name()
                    .to_string_lossy()
                    .into_owned(),
            ));
        }
        // A key-value observed window's class is KVO's dynamic subclass: hook the class it stands for.
        hook_class(own_class(&window));
        let key = Retained::as_ptr(&window) as usize;
        OVERLAYS.with(|overlays| overlays.borrow_mut().insert(key));
        // Placed where its owner puts it, never constrained on order-in.
        EXACT.with(|exact| exact.borrow_mut().insert(key));
        // SAFETY: checked above: the object is an NSPanel.
        let panel: &NSPanel = unsafe { &*(Retained::as_ptr(&window) as *const NSPanel) };
        panel.setFloatingPanel(true);
        panel.setBecomesKeyOnlyIfNeeded(true);
        window.setHidesOnDeactivate(false);
        window.setHasShadow(false);
        window.setOpaque(false);
        window.setStyleMask(style_mask());
        assert_server_flags(&window, policy);
        // Click-through with no hit rectangle yet: everything passes through.
        window.setIgnoresMouseEvents(policy.click_through);
        // No AppKit fade from here on, before the first order-out (a hidden start orders the panel front, then out).
        crate::window_order::at_once(&window);
        window.orderFrontRegardless();

        let hit = Rc::new(RefCell::new(HitRegions::default()));
        let reasserts = Rc::new(Cell::new(0));

        let observer = observe_displays(&window, policy, mtm, &reasserts);

        let on_key_loss: OwnerHide = Rc::new(RefCell::new(None));
        let key_losses = Rc::new(Cell::new(0));
        let key_loss = policy
            .hide_on_key_loss
            .then(|| watch_key_loss(&window, &on_key_loss, &key_losses));

        let mask = NSEventMask::MouseMoved | NSEventMask::LeftMouseDragged;
        let mut monitors = Vec::new();
        if !policy.click_through {
            return Ok(OverlayWindow {
                window,
                policy,
                hit,
                reasserts,
                observer: Some(observer),
                monitors,
                key_loss,
                on_key_loss,
                key_losses,
            });
        }
        let (weak, regions) = (Weak::from_retained(&window), hit.clone());
        let global = RcBlock::new(move |_: NonNull<NSEvent>| {
            if let Some(window) = weak.load() {
                apply_cursor(&window, &regions.borrow(), policy, NSEvent::mouseLocation());
            }
        });
        // The pointer over another app (this window passing clicks through): a global monitor.
        if let Some(monitor) = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global)
        {
            monitors.push(monitor);
        }
        let (weak, regions) = (Weak::from_retained(&window), hit.clone());
        let local = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            if let Some(window) = weak.load() {
                apply_cursor(&window, &regions.borrow(), policy, NSEvent::mouseLocation());
            }
            event.as_ptr()
        });
        // The pointer over this app's windows: a local monitor (the event goes on unchanged).
        // SAFETY: the block returns the event it was given.
        if let Some(monitor) =
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) }
        {
            monitors.push(monitor);
        }

        Ok(OverlayWindow {
            window,
            policy,
            hit,
            reasserts,
            observer: Some(observer),
            monitors,
            key_loss,
            on_key_loss,
            key_losses,
        })
    }

    /// The policy the window is under.
    pub fn policy(&self) -> WindowPolicy {
        self.policy
    }

    /// The NSWindow under the policy.
    pub fn ns_window(&self) -> &NSWindow {
        &self.window
    }

    /// Reassert the window-server flags now (the display-change observer does it on its own).
    pub fn reassert(&self) {
        assert_server_flags(&self.window, self.policy);
    }

    /// How many display changes reasserted the flags.
    pub fn reasserts(&self) -> usize {
        self.reasserts.get()
    }

    /// The rectangles that take clicks (window points from the top left); judged at once at the pointer.
    pub fn set_hit_regions(&self, rects: Vec<HitRect>) {
        self.hit.borrow_mut().rects = rects;
        self.track_cursor(NSEvent::mouseLocation());
    }

    /// Interactive: the panel may become key and takes every click (the Glyph with Operations open). Otherwise it
    /// never becomes key and only its hit rectangles take clicks. Never main either way.
    pub fn set_interactive(&self, interactive: bool) {
        let key = Retained::as_ptr(&self.window) as usize;
        KEY_ALLOWED.with(|allowed| {
            let mut allowed = allowed.borrow_mut();
            if interactive {
                allowed.insert(key);
            } else {
                allowed.remove(&key);
            }
        });
        self.hit.borrow_mut().interactive = interactive;
        self.track_cursor(NSEvent::mouseLocation());
    }

    /// The panel may become key (a keyboard reaches it: Tab, Space, Escape) while only its hit rectangles take clicks,
    /// so the window's empty corners still let the mouse through. Never main.
    pub fn set_keyable(&self, keyable: bool) {
        let key = Retained::as_ptr(&self.window) as usize;
        KEY_ALLOWED.with(|allowed| {
            let mut allowed = allowed.borrow_mut();
            if keyable {
                allowed.insert(key);
            } else {
                allowed.remove(&key);
            }
        });
    }

    /// Judge the pointer at `screen` (AppKit screen points); returns whether the window now passes clicks through.
    /// The monitors call this on every mouse move; a test calls it with synthesized points.
    pub fn track_cursor(&self, screen: NSPoint) -> bool {
        apply_cursor(&self.window, &self.hit.borrow(), self.policy, screen)
    }

    /// Order the panel front without activating the app, whole (a hide left it clear).
    pub fn show(&self) {
        crate::window_order::order_in(&self.window);
    }

    /// Take the panel off screen, clear first (nothing of it shows as it goes, and it comes back only whole).
    pub fn hide(&self) {
        crate::window_order::order_out(&self.window);
    }

    /// With [`WindowPolicy::hide_on_key_loss`], call `hide` (instead of ordering the panel out) when the panel stops
    /// being key while it shows: the owner's own hide, such as a slide out. Called on the main thread from AppKit's
    /// notification, outside any GPUI update.
    pub fn on_key_loss(&self, hide: impl Fn() + 'static) {
        *self.on_key_loss.borrow_mut() = Some(Rc::new(hide));
    }

    /// How many times the panel stopped being key while it showed and was hidden for it.
    pub fn key_losses(&self) -> usize {
        self.key_losses.get()
    }

    /// Every flag the policy sets, read back from the NSWindow.
    pub fn read_back(&self) -> WindowFlags {
        let window = &self.window;
        let is_panel = window.isKindOfClass(NSPanel::class());
        let (floating_panel, becomes_key_only_if_needed) = if is_panel {
            // SAFETY: checked: the object is an NSPanel.
            let panel: &NSPanel = unsafe { &*(Retained::as_ptr(window) as *const NSPanel) };
            (panel.isFloatingPanel(), panel.becomesKeyOnlyIfNeeded())
        } else {
            (false, false)
        };
        WindowFlags {
            class: AnyObject::class(window)
                .name()
                .to_string_lossy()
                .into_owned(),
            is_panel,
            style_mask: window.styleMask().0,
            level: window.level(),
            collection_behavior: window.collectionBehavior().0,
            sharing_type: window.sharingType().0,
            floating_panel,
            becomes_key_only_if_needed,
            hides_on_deactivate: window.hidesOnDeactivate(),
            has_shadow: window.hasShadow(),
            opaque: window.isOpaque(),
            visible: window.isVisible(),
            key: window.isKeyWindow(),
            can_become_key: window.canBecomeKeyWindow(),
            can_become_main: window.canBecomeMainWindow(),
            ignores_mouse_events: window.ignoresMouseEvents(),
            ordered_at_once: crate::window_order::is_at_once(window),
        }
    }
}

impl Drop for OverlayWindow {
    fn drop(&mut self) {
        for observer in [self.observer.take(), self.key_loss.take()]
            .into_iter()
            .flatten()
        {
            remove_observer(&observer);
        }
        for monitor in self.monitors.drain(..) {
            // SAFETY: a monitor NSEvent returned.
            unsafe { NSEvent::removeMonitor(&monitor) };
        }
        // The window goes back to GPUI's own key and main answers.
        let key = Retained::as_ptr(&self.window) as usize;
        KEY_ALLOWED.with(|allowed| allowed.borrow_mut().remove(&key));
        OVERLAYS.with(|overlays| overlays.borrow_mut().remove(&key));
        EXACT.with(|exact| exact.borrow_mut().remove(&key));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orb() -> HitRect {
        HitRect {
            x: 12.0,
            y: 12.0,
            width: 72.0,
            height: 72.0,
        }
    }

    #[test]
    fn click_through_except_over_a_hit_rect() {
        let hit = HitRegions {
            interactive: false,
            rects: vec![orb()],
        };
        assert!(!hit.ignores_at(Some((40.0, 40.0))));
        assert!(hit.ignores_at(Some((200.0, 40.0))));
        assert!(
            hit.ignores_at(Some((84.0, 40.0))),
            "the right edge is outside"
        );
        assert!(
            !hit.ignores_at(None),
            "no pointer reading: something could take the click"
        );
        assert!(HitRegions::default().ignores_at(None));
    }

    #[test]
    fn interactive_takes_every_click() {
        let hit = HitRegions {
            interactive: true,
            rects: vec![],
        };
        assert!(!hit.ignores_at(Some((500.0, 500.0))));
        assert!(!hit.ignores_at(None));
    }

    #[test]
    fn screen_points_turn_into_top_left_window_points() {
        let frame = NSRect::new(
            NSPoint::new(100.0, 200.0),
            objc2_foundation::NSSize::new(320.0, 96.0),
        );
        assert_eq!(
            window_point(frame, NSPoint::new(140.0, 256.0)),
            (40.0, 40.0)
        );
        assert_eq!(window_point(frame, NSPoint::new(100.0, 296.0)), (0.0, 0.0));
    }

    #[test]
    fn a_panel_sits_under_the_overlay_and_stays_in_a_capture() {
        // Checked when the test compiles: the policies are constants.
        const {
            assert!(WindowPolicy::PANEL.level < WindowPolicy::OVERLAY.level);
            assert!(!WindowPolicy::PANEL.hidden_from_capture && !WindowPolicy::PANEL.click_through);
            assert!(
                WindowPolicy::OVERLAY.hidden_from_capture && WindowPolicy::OVERLAY.click_through
            );
        }
        assert_eq!(WindowPolicy::PANEL.level, PANEL_LEVEL);
        assert_eq!(WindowPolicy::OVERLAY.level, OVERLAY_LEVEL);
    }

    #[test]
    fn hiding_on_key_loss_changes_nothing_else() {
        let (panel, overlay) = (WindowPolicy::PANEL, WindowPolicy::OVERLAY);
        assert!(!panel.hide_on_key_loss && !overlay.hide_on_key_loss);
        let hiding = WindowPolicy::PANEL.hiding_on_key_loss();
        assert!(hiding.hide_on_key_loss);
        assert_eq!(
            WindowPolicy {
                hide_on_key_loss: false,
                ..hiding
            },
            WindowPolicy::PANEL
        );
    }

    #[test]
    fn the_flags_are_the_glyphs() {
        assert_eq!(OVERLAY_LEVEL, 1000);
        assert!(style_mask().contains(NSWindowStyleMask::NonactivatingPanel));
        assert!(!style_mask().contains(NSWindowStyleMask::Titled));
        assert!(!style_mask().contains(NSWindowStyleMask::Resizable));
        let behavior = collection_behavior();
        for flag in [
            NSWindowCollectionBehavior::CanJoinAllSpaces,
            NSWindowCollectionBehavior::Stationary,
            NSWindowCollectionBehavior::IgnoresCycle,
            NSWindowCollectionBehavior::FullScreenAuxiliary,
        ] {
            assert!(behavior.contains(flag));
        }
        assert!(!behavior.contains(NSWindowCollectionBehavior::MoveToActiveSpace));
    }
}

//! A Quartz event tap on the main run loop: key downs and key ups as the window server delivers them, before any
//! application gets them, so a FILTER tap can swallow one (the chord's own key) and the frontmost app never sees it. An
//! NSEvent global monitor cannot (AppKit hands it a copy).
//!
//! - [`TapMode::Filter`] is an active tap at the session's head (`kCGSessionEventTap`, `kCGHeadInsertEventTap`): the
//!   handler's `true` drops the event. [`TapMode::Listen`] is a listen-only tap at the same place: it reads every key
//!   before any filter, and its answer is ignored (the chord's second tier, Input Monitoring alone).
//!   [`TapMode::FilterLast`] is an active tap at the tail of the annotated session (`kCGAnnotatedSessionEventTap`):
//!   a test's witness, which sees what got past every other filter (what the frontmost app would get) and drops its
//!   own synthetic keys, so none of them reaches an application.
//! - TCC: macOS opens an active keyboard tap to a process trusted for Accessibility and a listen-only one to a process
//!   that holds Input Monitoring; without the grant `CGEventTapCreate` returns null and [`KeyTap::install`] says so
//!   (the chord then falls back to the NSEvent monitors). Spawned by the Glyph (a sidecar), the responsible process is
//!   the Glyph, which holds both; [`grants`] reads them without prompting.
//! - A tap the system disabled (a handler too slow, or the user's input) is enabled again at once and counted.
//! - Main thread only: the tap's run-loop source is on the main run loop (AppKit's, so GPUI's), and the handler runs
//!   there, from the window server's dispatch, outside any GPUI update. Dropping the [`KeyTap`] disables it, takes its
//!   source off the run loop and frees it: nothing stays registered.

use std::ffi::c_void;
use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};

use objc2::MainThreadMarker;

type CFTypeRef = *const c_void;
type CFMachPortRef = *mut c_void;
type CFRunLoopRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFStringRef = *const c_void;
type CGEventRef = *mut c_void;
type CGEventTapProxy = *mut c_void;
type CGEventTapCallBack =
    unsafe extern "C" fn(CGEventTapProxy, u32, CGEventRef, *mut c_void) -> CGEventRef;

// CGEventTapLocation, CGEventTapPlacement, CGEventTapOptions, CGEventType and CGEventField (CGEventTypes.h).
const SESSION_TAP: u32 = 1;
const ANNOTATED_SESSION_TAP: u32 = 2;
const HEAD_INSERT: u32 = 0;
const TAIL_APPEND: u32 = 1;
const OPTION_DEFAULT: u32 = 0;
const OPTION_LISTEN_ONLY: u32 = 1;
const KEY_DOWN: u32 = 10;
const KEY_UP: u32 = 11;
const DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;
const FIELD_AUTOREPEAT: u32 = 8;
const FIELD_KEYCODE: u32 = 9;
/// `kCGEventSourceUserData`: a value a poster stamps on its own events (a test tells its events from the user's).
pub const FIELD_USER_DATA: u32 = 42;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventTapIsEnabled(tap: CFMachPortRef) -> bool;
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    fn CGEventGetFlags(event: CGEventRef) -> u64;
    fn CGPreflightListenEventAccess() -> bool;
    fn CGPreflightPostEventAccess() -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopCommonModes: CFStringRef;
    fn CFMachPortCreateRunLoopSource(
        allocator: CFTypeRef,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    fn CFMachPortInvalidate(port: CFMachPortRef);
    fn CFRunLoopGetMain() -> CFRunLoopRef;
    fn CFRunLoopAddSource(run_loop: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFRunLoopRemoveSource(run_loop: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    fn CFRelease(cf: CFTypeRef);
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

/// Whether some process holds secure event input (a password field, a terminal's Secure Keyboard Entry, or loginwindow
/// while the screen is locked): no tap sees a key then, filter or listen-only (the live tests are BLOCKED, not FAILED,
/// while it is on).
pub fn secure_input() -> bool {
    // SAFETY: an argument-free read.
    unsafe { IsSecureEventInputEnabled() != 0 }
}

/// Where the tap sits and whether it may drop an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapMode {
    /// Active, at the head of the session's taps: the handler's `true` drops the event.
    Filter,
    /// Listen-only, at the head of the session's taps; the handler's answer is ignored.
    Listen,
    /// Active, at the tail of the annotated session: after every other filter, just before the applications.
    FilterLast,
}

/// A key event as a tap reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapEvent {
    /// Key down (`true`) or key up.
    pub down: bool,
    pub keycode: u16,
    /// `CGEventFlags`; the four modifier bits are NSEvent's (shift 1<<17, control 1<<18, option 1<<19, command 1<<20).
    pub flags: u64,
    pub repeat: bool,
    /// `kCGEventSourceUserData` ([`FIELD_USER_DATA`]): 0 unless the poster stamped one.
    pub user_data: i64,
}

/// What a filter tap needs, read without prompting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TapGrants {
    /// `AXIsProcessTrusted()`: an active (filter) tap's grant.
    pub accessibility: bool,
    /// `CGPreflightListenEventAccess()`: a listen-only tap's grant (Input Monitoring).
    pub input_monitoring: bool,
    /// `CGPreflightPostEventAccess()`: posting synthetic events (a test's).
    pub post_events: bool,
}

/// Read the grants (none of the calls prompts).
pub fn grants() -> TapGrants {
    // SAFETY: argument-free reads.
    unsafe {
        TapGrants {
            accessibility: AXIsProcessTrusted() != 0,
            input_monitoring: CGPreflightListenEventAccess(),
            post_events: CGPreflightPostEventAccess(),
        }
    }
}

/// Why no tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapError {
    /// The tap's handler runs on the main run loop: install it from the main thread.
    NotMainThread,
    /// `CGEventTapCreate` returned null: the grant is missing (see [`TapGrants`]).
    Refused(TapGrants),
}

impl fmt::Display for TapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TapError::NotMainThread => write!(f, "an event tap is installed from the main thread"),
            TapError::Refused(g) => write!(
                f,
                "the window server refused the event tap (Accessibility {}, Input Monitoring {})",
                g.accessibility, g.input_monitoring
            ),
        }
    }
}

impl std::error::Error for TapError {}

type Handler = Box<dyn FnMut(&TapEvent) -> bool>;

struct State {
    handler: Handler,
    port: CFMachPortRef,
    reenabled: u32,
}

/// The tap's C callback: read the event, ask the handler, drop it when a filter's handler says so.
unsafe extern "C" fn callback(
    _proxy: CGEventTapProxy,
    kind: u32,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef {
    // SAFETY: `user_info` is the State the KeyTap owns; the callback runs on the main run loop, never after the
    // KeyTap's drop took the source off it.
    let state = unsafe { &mut *(user_info as *mut State) };
    if kind == DISABLED_BY_TIMEOUT || kind == DISABLED_BY_USER_INPUT {
        // SAFETY: the port this tap created.
        unsafe { CGEventTapEnable(state.port, true) };
        state.reenabled += 1;
        return event;
    }
    if kind != KEY_DOWN && kind != KEY_UP {
        return event;
    }
    // SAFETY: a live keyboard event the window server handed the tap.
    let read = unsafe {
        TapEvent {
            down: kind == KEY_DOWN,
            keycode: CGEventGetIntegerValueField(event, FIELD_KEYCODE) as u16,
            flags: CGEventGetFlags(event),
            repeat: CGEventGetIntegerValueField(event, FIELD_AUTOREPEAT) != 0,
            user_data: CGEventGetIntegerValueField(event, FIELD_USER_DATA),
        }
    };
    // A panic must not cross the C frame: the event passes on.
    let drop = catch_unwind(AssertUnwindSafe(|| (state.handler)(&read))).unwrap_or(false);
    if drop {
        std::ptr::null_mut()
    } else {
        event
    }
}

/// A key-down and key-up tap on the main run loop, live while this value lives.
pub struct KeyTap {
    mode: TapMode,
    port: CFMachPortRef,
    source: CFRunLoopSourceRef,
    state: *mut State,
}

impl KeyTap {
    /// Tap key downs and key ups. A [`TapMode::Filter`] or [`TapMode::FilterLast`] tap drops each event `handler`
    /// answers `true` for; a [`TapMode::Listen`] tap only reads. `handler` runs on the main thread and must return
    /// quickly (a tap the system timed out is enabled again, see [`KeyTap::reenabled`]).
    pub fn install(
        mode: TapMode,
        handler: impl FnMut(&TapEvent) -> bool + 'static,
    ) -> Result<KeyTap, TapError> {
        MainThreadMarker::new().ok_or(TapError::NotMainThread)?;
        let (location, place, option) = match mode {
            TapMode::Filter => (SESSION_TAP, HEAD_INSERT, OPTION_DEFAULT),
            TapMode::Listen => (SESSION_TAP, HEAD_INSERT, OPTION_LISTEN_ONLY),
            TapMode::FilterLast => (ANNOTATED_SESSION_TAP, TAIL_APPEND, OPTION_DEFAULT),
        };
        let state = Box::into_raw(Box::new(State {
            handler: Box::new(handler),
            port: std::ptr::null_mut(),
            reenabled: 0,
        }));
        let mask = (1u64 << KEY_DOWN) | (1u64 << KEY_UP);
        // SAFETY: the callback has the CGEventTapCallBack signature; `state` lives until the drop below or KeyTap's.
        let port = unsafe {
            CGEventTapCreate(
                location,
                place,
                option,
                mask,
                callback,
                state as *mut c_void,
            )
        };
        if port.is_null() {
            // SAFETY: never handed to a live tap.
            drop(unsafe { Box::from_raw(state) });
            return Err(TapError::Refused(grants()));
        }
        // SAFETY: the port was created above; the main run loop outlives the tap (KeyTap's drop removes the source).
        unsafe {
            (*state).port = port;
            let source = CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0);
            CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
            CGEventTapEnable(port, true);
            Ok(KeyTap {
                mode,
                port,
                source,
                state,
            })
        }
    }

    pub fn mode(&self) -> TapMode {
        self.mode
    }

    /// Whether the window server has the tap enabled now.
    pub fn enabled(&self) -> bool {
        // SAFETY: the live port.
        unsafe { CGEventTapIsEnabled(self.port) }
    }

    /// How often the system disabled the tap and it was enabled again.
    pub fn reenabled(&self) -> u32 {
        // SAFETY: the State lives as long as the KeyTap; main thread only.
        unsafe { (*self.state).reenabled }
    }
}

impl Drop for KeyTap {
    fn drop(&mut self) {
        // SAFETY: the port and source this KeyTap created, released once; the source leaves the run loop before the
        // State it points the callback at is freed.
        unsafe {
            CGEventTapEnable(self.port, false);
            CFRunLoopRemoveSource(CFRunLoopGetMain(), self.source, kCFRunLoopCommonModes);
            CFMachPortInvalidate(self.port);
            CFRelease(self.source as CFTypeRef);
            CFRelease(self.port as CFTypeRef);
            drop(Box::from_raw(self.state));
        }
    }
}

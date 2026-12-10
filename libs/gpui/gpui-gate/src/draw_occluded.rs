//! The test-only switch that lets a GPUI window draw while macOS reports it occluded.
//!
//! gpui-fast-macos runs a window's display link only while `NSWindow.occlusionState()` holds the visible bit, and the
//! lock screen clears that bit on every window, on every display, private virtual displays included. So a GPUI window
//! draws nothing while the session is locked, and the on-screen proofs (the reel, the idle rows) cannot run then. The
//! gpui-fast fork's `draw-occluded` commit (2835853 on `vulpine-0.1.12-7`) adds a switch that treats every window as
//! visible. It is compiled only under the platform's `test-draw-occluded` feature, which the kit's feature of the same
//! name turns on, and it acts only when the process's environment holds [`ENV`]`=1`. No shipped window turns the
//! feature on, so a release bundle ignores the variable.
//!
//! While the switch is on, a hidden window (ordered out, minimized, behind the lock screen) keeps its display link
//! and draws: that is the point for a test, and why it never ships.
//!
//! The rest of the module is what a live test needs to run there: the private virtual display it was given
//! ([`virtual_display`], the `VDISPLAY_*`), whether the session is locked ([`session_locked`]) and the rule that says a
//! run would measure nothing ([`blocked`]).

/// The environment variable that turns the switch on in a build that has it (`1`; anything else is off).
pub const ENV: &str = "VULPINE_TEST_DRAW_OCCLUDED";

/// Whether this build carries the switch (the kit's `test-draw-occluded` feature).
pub const BUILT: bool = cfg!(feature = "test-draw-occluded");

/// Whether the environment asks for the switch (`ENV=1`), whatever the build.
pub fn requested() -> bool {
    std::env::var_os(ENV).is_some_and(|value| value == "1")
}

/// Whether windows in this process draw while occluded: the build has the switch and the environment asks for it.
/// The platform reads the variable once, at its first occlusion check, so set it before the app starts.
pub fn active() -> bool {
    BUILT && requested()
}

/// A private virtual display a run was given (the helper, sets `VDISPLAY_ID`, `VDISPLAY_ORIGIN` "X,Y" and
/// `VDISPLAY_SIZE` "WxH", in top-left points of the main display, the frame of reference of a GPUI window's origin): a
/// live test opens its windows there, on a screen no person uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VirtualDisplay {
    pub id: u32,
    pub origin: (f64, f64),
    pub size: (f64, f64),
}

/// The three variables read into a [`VirtualDisplay`]; `None` when any is missing or malformed.
pub fn parse_virtual(
    id: Option<&str>,
    origin: Option<&str>,
    size: Option<&str>,
) -> Option<VirtualDisplay> {
    let pair = |v: &str, sep: char| -> Option<(f64, f64)> {
        let (a, b) = v.split_once(sep)?;
        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    };
    Some(VirtualDisplay {
        id: id?.trim().parse().ok()?,
        origin: pair(origin?, ',')?,
        size: pair(size?, 'x')?,
    })
}

/// The run's virtual display, from the environment (see [`VirtualDisplay`]).
pub fn virtual_display() -> Option<VirtualDisplay> {
    let var = |name: &str| std::env::var(name).ok();
    parse_virtual(
        var("VDISPLAY_ID").as_deref(),
        var("VDISPLAY_ORIGIN").as_deref(),
        var("VDISPLAY_SIZE").as_deref(),
    )
}

/// Why a live on-screen run would measure nothing, if so: the display its windows go on is asleep (nothing
/// composites), or the session is locked while GPUI's occlusion gate is on (the lock screen occludes every window, so
/// GPUI draws nothing and "0 frames at rest" would prove nothing). `draws_occluded` is [`active`]: with the switch,
/// a locked session on a private virtual display is a run like any other.
pub fn blocked(asleep: bool, locked: bool, draws_occluded: bool) -> Option<&'static str> {
    if asleep {
        Some("the display is asleep: nothing composites")
    } else if locked && !draws_occluded {
        Some(
            "the session is locked and GPUI's occlusion gate is on (build with test-draw-occluded, set \
             VULPINE_TEST_DRAW_OCCLUDED=1 and run on a private virtual display: --virtual)",
        )
    } else {
        None
    }
}

/// Whether the login session's screen is locked: `CGSSessionScreenIsLocked` in the session's dictionary (absent
/// while it is not).
#[cfg(target_os = "macos")]
pub fn session_locked() -> bool {
    use std::ffi::{c_char, c_void};
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGSessionCopyCurrentDictionary() -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            text: *const c_char,
            encoding: u32,
        ) -> *const c_void;
        fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
        fn CFBooleanGetValue(boolean: *const c_void) -> u8;
        fn CFRelease(object: *const c_void);
    }
    const UTF8: u32 = 0x0800_0100;
    // SAFETY: CoreFoundation's create rule: the dictionary and the key are ours to release; the value is borrowed from
    // the dictionary and read before it is released.
    unsafe {
        let dict = CGSessionCopyCurrentDictionary();
        if dict.is_null() {
            return false;
        }
        let key =
            CFStringCreateWithCString(std::ptr::null(), c"CGSSessionScreenIsLocked".as_ptr(), UTF8);
        let value = if key.is_null() {
            std::ptr::null()
        } else {
            CFDictionaryGetValue(dict, key)
        };
        let locked = !value.is_null() && CFBooleanGetValue(value) != 0;
        if !key.is_null() {
            CFRelease(key);
        }
        CFRelease(dict);
        locked
    }
}

#[cfg(not(target_os = "macos"))]
pub fn session_locked() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_needs_the_build_and_the_variable() {
        // the variable is read, never set, here: other tests in this binary share the environment
        assert_eq!(active(), BUILT && requested());
        assert_eq!(BUILT, cfg!(feature = "test-draw-occluded"));
    }

    #[test]
    fn a_virtual_display_needs_all_three_variables_and_blocked_needs_nothing_drawn() {
        assert_eq!(
            parse_virtual(Some("27"), Some("-1920,0"), Some("1920x1200")),
            Some(VirtualDisplay {
                id: 27,
                origin: (-1920.0, 0.0),
                size: (1920.0, 1200.0),
            })
        );
        assert_eq!(parse_virtual(Some("27"), None, Some("1920x1200")), None);
        assert_eq!(parse_virtual(Some("x"), Some("0,0"), Some("1x1")), None);
        assert_eq!(parse_virtual(Some("27"), Some("0;0"), Some("1x1")), None);
        assert!(blocked(true, false, true).is_some());
        assert!(blocked(false, true, false).is_some());
        assert_eq!(blocked(false, true, true), None);
        assert_eq!(blocked(false, false, false), None);
    }
}

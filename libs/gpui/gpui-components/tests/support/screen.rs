//! What a live test reads when a window drew nothing: is anyone able to see the screen? A live test of a host app
//! failed with "thinking drew no frames" on a MacBook Pro, launched over ssh while its screen was locked (the display
//! on, never asleep): the orb's window opens and draws one or two frames, then the surface's producer never gets
//! another drawable (its thread sits in the surface-fault pause and its retry wait, `sample`), and GPUI's own renders
//! stop at three; a cold first launch was still connecting to the window server after 8 s. That run could not observe:
//! BLOCKED, not FAIL.
//!
//! One file for every live test that asks, kept in the kit's tests (a library reaches nothing outside its folder, apps
//! reach into it): a host app's live tests, the kit's draw_occluded and occluded_verdict, and the windowed tests that
//! are their own main (close_release, gallery_focus), which skip without a session. Each uses a part of it.
#![allow(dead_code)]

/// The session and the main display as this process sees them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScreenState {
    /// A window-server session exists (CGSessionCopyCurrentDictionary is not NULL).
    pub session: bool,
    /// The session's screen is locked (`CGSSessionScreenIsLocked`).
    pub locked: bool,
    /// The main display is asleep (`CGDisplayIsAsleep`).
    pub asleep: bool,
}

/// Who cannot see the screen and why (no session, the lock, the display asleep), or None when someone can.
pub fn unseen(state: ScreenState) -> Option<&'static str> {
    if !state.session {
        Some("no window-server session (an ssh login or a headless run)")
    } else if state.locked {
        Some("the screen is locked (CGSSessionScreenIsLocked)")
    } else if state.asleep {
        Some("the display is asleep (CGDisplayIsAsleep)")
    } else {
        None
    }
}

/// Why a window that drew nothing could not have drawn, or None when the screen was there to draw on (a real FAIL).
pub fn no_frames_blocked(state: ScreenState) -> Option<&'static str> {
    if !state.session {
        Some(
            "no window-server session (an ssh login or a headless run): no window reaches a screen",
        )
    } else if state.locked {
        Some("the screen is locked (CGSSessionScreenIsLocked): a window under it gets no drawable after its first frames")
    } else if state.asleep {
        Some("the display is asleep (CGDisplayIsAsleep): nothing is composited")
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
mod cg {
    use std::ffi::{c_char, c_void};

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        pub fn CGSessionCopyCurrentDictionary() -> *const c_void;
        pub fn CGMainDisplayID() -> u32;
        pub fn CGDisplayIsAsleep(display: u32) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        pub fn CFStringCreateWithCString(
            alloc: *const c_void,
            s: *const c_char,
            encoding: u32,
        ) -> *const c_void;
        pub fn CFDictionaryGetValue(dict: *const c_void, key: *const c_void) -> *const c_void;
        pub fn CFGetTypeID(value: *const c_void) -> usize;
        pub fn CFBooleanGetTypeID() -> usize;
        pub fn CFBooleanGetValue(value: *const c_void) -> u8;
        pub fn CFRelease(value: *const c_void);
    }

    pub const UTF8: u32 = 0x0800_0100;
}

/// The screen as this process sees it now (reads only).
#[cfg(target_os = "macos")]
pub fn screen_state() -> ScreenState {
    // SAFETY: CoreGraphics and CoreFoundation reads with no preconditions; every object this creates or copies is
    // released here, and the dictionary's value is only borrowed while the dictionary is alive.
    unsafe {
        let asleep = cg::CGDisplayIsAsleep(cg::CGMainDisplayID()) != 0;
        let session = cg::CGSessionCopyCurrentDictionary();
        if session.is_null() {
            return ScreenState {
                session: false,
                locked: false,
                asleep,
            };
        }
        let key = cg::CFStringCreateWithCString(
            std::ptr::null(),
            c"CGSSessionScreenIsLocked".as_ptr(),
            cg::UTF8,
        );
        let value = if key.is_null() {
            std::ptr::null()
        } else {
            cg::CFDictionaryGetValue(session, key)
        };
        let locked = !value.is_null()
            && cg::CFGetTypeID(value) == cg::CFBooleanGetTypeID()
            && cg::CFBooleanGetValue(value) != 0;
        if !key.is_null() {
            cg::CFRelease(key);
        }
        cg::CFRelease(session);
        ScreenState {
            session: true,
            locked,
            asleep,
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn screen_state() -> ScreenState {
    ScreenState::default()
}

/// For a windowed test that is its own main: with no window-server session (an ssh login, a headless run) it prints
/// SKIPPED and exits 0, so a workspace `cargo test` passes over it. A locked screen or a sleeping display is left to
/// the test, which says BLOCKED for itself.
pub fn skip_without_session(test: &str) {
    if !screen_state().session {
        println!("SKIPPED {test}: no window-server session (an ssh login or a headless run); run it in a desktop session");
        std::process::exit(0);
    }
}

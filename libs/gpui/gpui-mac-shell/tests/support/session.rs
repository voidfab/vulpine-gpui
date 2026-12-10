//! Whether this process has a window-server session (CGSessionCopyCurrentDictionary is not NULL). With none (an ssh
//! login, a headless run) no window reaches a screen, so a windowed test that is its own main prints SKIPPED and exits
//! 0, and a workspace `cargo test` passes over it. The same read as the components crate's screen check.

#[cfg(target_os = "macos")]
mod cg {
    use std::ffi::c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        pub fn CGSessionCopyCurrentDictionary() -> *const c_void;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        pub fn CFRelease(value: *const c_void);
    }
}

/// Whether a window-server session exists for this process.
#[cfg(target_os = "macos")]
pub fn window_server_session() -> bool {
    // SAFETY: a CoreGraphics read with no preconditions; the dictionary it copies is released here.
    unsafe {
        let session = cg::CGSessionCopyCurrentDictionary();
        if session.is_null() {
            return false;
        }
        cg::CFRelease(session);
        true
    }
}

/// With no window-server session: prints SKIPPED for `test` and exits 0.
#[cfg(target_os = "macos")]
pub fn skip_without_session(test: &str) {
    if !window_server_session() {
        println!("SKIPPED {test}: no window-server session (an ssh login or a headless run); run it in a desktop session");
        std::process::exit(0);
    }
}

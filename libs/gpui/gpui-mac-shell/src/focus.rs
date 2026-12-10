//! Whether a window took the focus, read the way a background window must read it. `NSApp.isActive` is the wrong
//! question for a binary run from a terminal: an unbundled process launched there reads its terminal's activation (we
//! measured `isActive` true while `lsappinfo front` named the terminal and not this pid). The frontmost application's
//! pid is the answer: this process took the focus only when it is that pid. The kit's tests already judged it so
//! (`tests/window_policy.rs`, `tray_hotkey.rs`, `panel_chord.rs`); this is the same read for the kit's windows (the
//! gallery's window file, the ax-cycle run, [`crate::appkit::app_is_active`]).
//!
//! [`application`] is the gallery's app: with `no_focus` it is [`crate::appkit::accessory_application`], the
//! Accessory policy set BEFORE GPUI's run loop, so the app never registers in the Dock or takes the menu bar, not
//! even for the moment between launch and the run callback (where `appkit::accessory()` used to set it).

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSWorkspace};
use serde::Serialize;

/// The frontmost application's pid (None when AppKit names none, as at the login window).
pub fn frontmost_pid() -> Option<i32> {
    NSWorkspace::sharedWorkspace()
        .frontmostApplication()
        .map(|app| app.processIdentifier())
}

/// This process's pid as AppKit reports pids.
pub fn this_pid() -> i32 {
    std::process::id() as i32
}

/// Whether `pid` holds the focus when the frontmost application is `frontmost`.
pub fn holds_focus(pid: i32, frontmost: Option<i32>) -> bool {
    frontmost == Some(pid)
}

/// Whether this process is the frontmost application: the focus check.
pub fn is_frontmost() -> bool {
    holds_focus(this_pid(), frontmost_pid())
}

/// One reading of the focus: the answer and the evidence beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct FocusReading {
    pub pid: i32,
    pub frontmost_pid: Option<i32>,
    /// The focus check: this pid is the frontmost application's.
    pub focused: bool,
    /// `NSApp.isActive`, for the record only (a terminal's child reads its terminal's activation here).
    pub ns_app_active: bool,
    /// The activation policy is Accessory (no Dock icon, no menu bar of its own).
    pub accessory: bool,
}

/// Reads the focus now (on the main thread; elsewhere AppKit's answers read as false).
pub fn read() -> FocusReading {
    let frontmost = frontmost_pid();
    let (active, accessory) = MainThreadMarker::new()
        .map(|mtm| {
            let app = NSApplication::sharedApplication(mtm);
            (
                app.isActive(),
                app.activationPolicy() == NSApplicationActivationPolicy::Accessory,
            )
        })
        .unwrap_or((false, false));
    FocusReading {
        pid: this_pid(),
        frontmost_pid: frontmost,
        focused: holds_focus(this_pid(), frontmost),
        ns_app_active: active,
        accessory,
    }
}

/// The application a kit window runs in: with `no_focus`, an Accessory app from its first moment
/// ([`crate::appkit::accessory_application`]); otherwise GPUI's ordinary application.
pub fn application(no_focus: bool) -> gpui::Application {
    if no_focus {
        crate::appkit::accessory_application()
    } else {
        gpui_platform::application()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_focus_is_the_frontmost_pid_and_nothing_else() {
        assert!(holds_focus(4242, Some(4242)));
        // The terminal that launched us is frontmost: not ours, whatever NSApp.isActive says.
        assert!(!holds_focus(4242, Some(501)));
        assert!(!holds_focus(4242, None));
    }
}

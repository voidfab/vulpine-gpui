//! The user's reduce-motion setting on macOS: `NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion`,
//! read through the Objective-C runtime so the crate links no Objective-C crate (libobjc and AppKit ship with the
//! system). The stepper never reads it itself: the caller passes the value, so tests and other platforms decide.
//! To follow a change while running, read it again on `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification`
//! (the toolkit owns that observer) and call [`crate::Stepper::set_reduce_motion`].

use std::ffi::{c_char, c_void};

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
}

/// `Some(true)` when the user asked macOS to reduce motion (System Settings > Accessibility > Display), `Some(false)`
/// when not, `None` when the runtime has no NSWorkspace (a process without AppKit loaded cannot answer).
pub fn system_prefers_reduced_motion() -> Option<bool> {
    // SAFETY: objc_msgSend is called through the exact signature of the two messages sent: `sharedWorkspace`
    // (id self, SEL) -> id, and `accessibilityDisplayShouldReduceMotion` (id self, SEL) -> BOOL. BOOL is a signed
    // char on x86_64 and a bool on arm64; both are one byte that is 0 or 1, read here as i8. Both selectors exist
    // on every macOS this crate builds for (10.10+), and the class and the instance are checked for null.
    unsafe {
        let class = objc_getClass(c"NSWorkspace".as_ptr());
        if class.is_null() {
            return None;
        }
        let send_id: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
            std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let send_bool: unsafe extern "C" fn(*mut c_void, *mut c_void) -> i8 =
            std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        let workspace = send_id(class, sel_registerName(c"sharedWorkspace".as_ptr()));
        if workspace.is_null() {
            return None;
        }
        let reduce = send_bool(
            workspace,
            sel_registerName(c"accessibilityDisplayShouldReduceMotion".as_ptr()),
        );
        Some(reduce != 0)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_setting_reads_without_a_window() {
        // The value is the user's; the test only proves the read answers and does not crash.
        assert!(super::system_prefers_reduced_motion().is_some());
    }
}

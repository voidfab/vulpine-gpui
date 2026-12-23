//! A temporary surface between the desktop picture and Finder's icons.
//! No preference writes, screen capture, input hooks or background service.

/// One below `kCGDesktopIconWindowLevel`. Check the running OS before pinning.
pub const PIN_LEVEL: isize = -2_147_483_604;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DesktopExposure {
    pub covered: bool,
    pub locked: bool,
    pub fullscreen: bool,
    pub battery: bool,
    pub idle: bool,
    pub reduce_motion: bool,
}

impl DesktopExposure {
    /// Keep the last drawable. The policy never starts a timer of its own.
    pub fn suspend(self) -> bool {
        self.covered
            || self.locked
            || self.fullscreen
            || self.battery
            || self.idle
            || self.reduce_motion
    }
}

#[cfg(all(target_os = "macos", feature = "desktop"))]
pub use mac::{on_battery, pin};

#[cfg(all(target_os = "macos", feature = "desktop"))]
mod mac {
    use objc2_app_kit::{NSWindowCollectionBehavior as Spaces, NSWindowStyleMask};
    use std::ffi::{c_char, c_void};

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGWindowLevelForKey(key: i32) -> i32;
    }
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> *const c_void;
        fn IOPSGetProvidingPowerSourceType(snapshot: *const c_void) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringGetCString(
            string: *const c_void,
            buffer: *mut c_char,
            size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(object: *const c_void);
    }

    /// Conserve power on a UPS or unknown source too. Sample on exposure changes,
    /// not in the frame loop.
    pub fn on_battery() -> bool {
        let mut bytes = [0_u8; 32];
        // SAFETY: Copy returns an owned snapshot; the providing CFString is
        // borrowed from it and read into a bounded UTF-8 buffer before release.
        unsafe {
            let snapshot = IOPSCopyPowerSourcesInfo();
            if snapshot.is_null() {
                return true;
            }
            let source = IOPSGetProvidingPowerSourceType(snapshot);
            let ac = !source.is_null()
                && CFStringGetCString(
                    source,
                    bytes.as_mut_ptr().cast(),
                    bytes.len() as isize,
                    0x08000100,
                ) != 0
                && bytes.starts_with(b"AC Power\0");
            CFRelease(snapshot);
            !ac
        }
    }

    /// Call outside the GPUI update on a dedicated, initially hidden,
    /// unfocused window retained by `appkit::ns_window`. Resizing re-enters GPUI.
    /// The window's lifetime is the entire installation. Dropping it undoes it.
    pub fn pin(ns: &objc2_app_kit::NSWindow) -> Result<(), &'static str> {
        let screen = ns.screen().ok_or("no screen for desktop surface")?;
        // SAFETY: kCGDesktopWindowLevelKey (2) and kCGDesktopIconWindowLevelKey
        // (18) are public enum values. This query takes no object references.
        let (picture, icons) = unsafe { (CGWindowLevelForKey(2), CGWindowLevelForKey(18)) };
        if picture as isize >= super::PIN_LEVEL || icons as isize != super::PIN_LEVEL + 1 {
            return Err("unexpected desktop stacking order");
        }
        ns.setIgnoresMouseEvents(true);
        ns.setStyleMask(NSWindowStyleMask::Borderless);
        ns.setHasShadow(false);
        ns.setOpaque(true);
        ns.setLevel(super::PIN_LEVEL);
        ns.setCollectionBehavior(
            Spaces::CanJoinAllSpaces
                | Spaces::Stationary
                | Spaces::FullScreenAuxiliary
                | Spaces::IgnoresCycle,
        );
        ns.setFrame_display(screen.frame(), false);
        ns.orderBack(None);
        Ok(())
    }
}

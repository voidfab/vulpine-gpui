//! The user's reduced-motion setting on macOS, read through vulpine-gpui-motion.
//!
//! This module held the page transition (`PageTransition`, the `FadeRise` fade and 6 px rise, the `Compose` seam and
//! the `Heading`): its one host, the Gateway app, dropped the fade (it read as no transition) and draws a page change
//! at once or under a look-handover cover ([`crate::look_handover`]), so the types went and only the setting's read
//! stays.

/// The user's reduced-motion setting on macOS (`false` where it cannot be read).
pub fn system_reduce_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        vulpine_gpui_motion::system_prefers_reduced_motion().unwrap_or(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

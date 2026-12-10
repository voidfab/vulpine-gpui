//! Wide color for every window on the kit.
//!
//! The kit's gpui-fast-apple (a commit on the voidfab/gpui-fast fork) draws a window into an `RGBA16Float` drawable
//! tagged extended sRGB when its switch is on, so a color past sRGB ([`vulpine_gpui_looks::color::oklch`]) reaches a P3
//! display as it is instead of clipped per channel. [`install`] (from [`crate::init`]) turns it on for every window the
//! process opens: ON by default when a screen can show P3, off on an sRGB-only setup (an 8-bit drawable is half the
//! memory and shows the same picture there), and off whatever the screens when `VULPINE_WIDE_GAMUT=0`. [`set_enabled`]
//! flips it at runtime; each window switches on its next frame, and the call asks every window for one. Headless
//! renderers (the native gate) keep their own switch, off, so the gate's baselines stay 8-bit.

use gpui::App;

/// The operator's switch: `0` (or `false`, `no`, `off`) keeps every window 8-bit sRGB; unset or anything else lets
/// the display decide.
pub const ENV: &str = "VULPINE_WIDE_GAMUT";

/// Whether a window should open in wide color, from the switch's value and whether any screen can show P3.
pub fn decide(env: Option<&str>, p3_screen: bool) -> bool {
    let off = env.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        )
    });
    !off && p3_screen
}

/// Whether any attached screen can represent Display P3 (AppKit's `canRepresentDisplayGamut:`). Off the main
/// thread, or with no screen, false.
pub fn p3_screen() -> bool {
    use objc2_app_kit::{NSDisplayGamut, NSScreen};
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        return false;
    };
    NSScreen::screens(mtm)
        .iter()
        .any(|screen| screen.canRepresentDisplayGamut(NSDisplayGamut::P3))
}

/// Sets the process's windows to the decided mode ([`decide`] on `VULPINE_WIDE_GAMUT` and the screens); returns it.
pub fn install() -> bool {
    let on = decide(std::env::var(ENV).ok().as_deref(), p3_screen());
    gpui_apple::metal_renderer::set_wide_gamut(on);
    on
}

/// Whether the process's windows draw in wide color now (or will on their next frame).
pub fn enabled() -> bool {
    gpui_apple::metal_renderer::wide_gamut()
}

/// Turns wide color on or off for every window of the process (the showcase's "Wide color" toggle) and asks each for
/// a frame, on which it switches.
pub fn set_enabled(on: bool, cx: &mut App) {
    gpui_apple::metal_renderer::set_wide_gamut(on);
    cx.refresh_windows();
}

/// What a window costs in drawable memory, in bytes, at a size in device pixels: three drawables (the layer's
/// maximum) of 8 bytes a pixel in wide color, 4 otherwise. The path texture and the layer tiles double the same way.
pub fn drawable_bytes(width: u32, height: u32, wide: bool) -> u64 {
    let per_pixel = if wide { 8 } else { 4 };
    3 * width as u64 * height as u64 * per_pixel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_with_a_p3_screen_unless_the_switch_says_off() {
        assert!(decide(None, true));
        assert!(!decide(None, false));
        for off in ["0", "false", "OFF", " no "] {
            assert!(!decide(Some(off), true), "{off}");
        }
        assert!(decide(Some("1"), true));
        // The switch cannot force wide color onto an sRGB-only setup: there it is memory for nothing.
        assert!(!decide(Some("1"), false));
    }

    #[test]
    fn a_wide_drawable_is_twice_the_bytes() {
        let narrow = drawable_bytes(880, 1920, false);
        assert_eq!(narrow, 3 * 880 * 1920 * 4);
        assert_eq!(drawable_bytes(880, 1920, true), 2 * narrow);
    }
}

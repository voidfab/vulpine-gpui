//! Brighter than UI white: the EDR math lives in the looks crate (`vulpine_gpui_looks::edr`), where callers name it.
//! The screen's live headroom is read here, through the kit's AppKit helper
//! ([`vulpine_gpui_surface::appkit::ns_window`]).

#[cfg(target_os = "macos")]
use vulpine_gpui_looks::edr::Headroom;

/// The screen a GPUI window is on, its EDR headroom (main thread). Off screen or off the main thread, [`Headroom::SDR`].
#[cfg(target_os = "macos")]
pub fn screen_headroom(window: &gpui::Window) -> Headroom {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    if objc2::MainThreadMarker::new().is_none() {
        return Headroom::SDR;
    }
    let Some(ns) = vulpine_gpui_surface::appkit::ns_window(window) else {
        return Headroom::SDR;
    };
    // SAFETY: AppKit getters on the main thread (checked above); the screen is retained by its window for the call.
    unsafe {
        let screen: *mut AnyObject = msg_send![&*ns, screen];
        if screen.is_null() {
            return Headroom::SDR;
        }
        let current: f64 = msg_send![screen, maximumExtendedDynamicRangeColorComponentValue];
        let potential: f64 = msg_send![
            screen,
            maximumPotentialExtendedDynamicRangeColorComponentValue
        ];
        let reference: f64 = msg_send![
            screen,
            maximumReferenceExtendedDynamicRangeColorComponentValue
        ];
        let finite = |v: f64| (v.is_finite() && v > 0.0).then_some(v as f32);
        Headroom {
            current: finite(current).unwrap_or(1.0),
            potential: finite(potential).unwrap_or(1.0),
            reference: finite(reference),
        }
    }
}

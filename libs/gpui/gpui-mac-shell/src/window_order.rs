//! Ordering a window out and in with nothing of it left on the screen (in the conversation window, made the kit's).
//!
//! GPUI's `PopUp` is an NSPanel that AppKit animates as a utility window (`animationBehavior` UtilityWindow): its
//! `orderOut:` fades a picture of the window over about 120 ms, and for a transparent Metal window that picture is a
//! near-black square-cornered slab the size of the window, not its clear content. The live row caught it at the end of
//! every hide of the conversation window (20 of 20), and on 9 of 10 `--hidden-start` launches (a window ordered front,
//! then out). With the fade gone it still caught one frame of the slab at full alpha in 1 or 2 hides of 60 whose window
//! was whole as it went; a window cleared (alpha 0) before its order-out shows nothing, whatever its surface holds.
//!
//! So a window the kit orders out:
//!
//! - is ordered at once ([`at_once`]: `animationBehavior` None, before its first order-out): a window's exits are its
//!   own (a wave, a fade, a slide), AppKit adds none;
//! - is cleared as it goes ([`order_out`]: alpha 0, then `orderOut:`), and may be cleared earlier ([`clear`]: a
//!   closing that has drawn its last visible frame);
//! - is made whole as it comes back ([`order_in`], [`order_in_key`]: alpha 1, then ordered front).
//!
//! [`crate::window_policy::OverlayWindow`] and [`crate::tray_app`] do all three; a window the kit does not order (a titled
//! window that closes, a pop-out) takes [`at_once`] at its open ([`at_once_window`]).
//!
//! AppKit calls: the main thread, outside GPUI's update where a call orders a window (ordering re-enters GPUI).
//! No vulpine type here: an NSWindow in, AppKit's own calls out.

use objc2_app_kit::{NSWindow, NSWindowAnimationBehavior};

/// No AppKit fade (or zoom) when the window is ordered in or out: call it once, before the window is first ordered
/// out (a hidden start orders a panel front, then out).
pub fn at_once(ns: &NSWindow) {
    ns.setAnimationBehavior(NSWindowAnimationBehavior::None);
}

/// Whether AppKit leaves the window's ordering unanimated ([`at_once`]).
pub fn is_at_once(ns: &NSWindow) -> bool {
    ns.animationBehavior() == NSWindowAnimationBehavior::None
}

/// [`at_once`] for a GPUI window (through its content view); call it from the window's build closure or an update of
/// its handle. False without an AppKit window.
pub fn at_once_window(window: &gpui::Window) -> bool {
    match crate::appkit::ns_window(window) {
        Some(ns) => {
            at_once(&ns);
            true
        }
        None => false,
    }
}

/// The window clear (alpha 0): whatever its surface holds from here on shows nothing, until [`order_in`].
pub fn clear(ns: &NSWindow) {
    ns.setAlphaValue(0.0);
}

/// Whether the window is clear ([`clear`], [`order_out`]).
pub fn is_clear(ns: &NSWindow) -> bool {
    ns.alphaValue() == 0.0
}

/// The window off the screen, cleared first: it comes back only through [`order_in`] or [`order_in_key`], whole.
pub fn order_out(ns: &NSWindow) {
    clear(ns);
    ns.orderOut(None);
}

/// The window whole (alpha 1) and ordered front without activating the app (a panel's show).
pub fn order_in(ns: &NSWindow) {
    ns.setAlphaValue(1.0);
    ns.orderFrontRegardless();
}

/// The window whole (alpha 1), ordered front and made key (a titled window's show; activating the app is the
/// caller's).
pub fn order_in_key(ns: &NSWindow) {
    ns.setAlphaValue(1.0);
    ns.makeKeyAndOrderFront(None);
}

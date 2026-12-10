//! Frosted glass over what lies BEHIND a window: the compositor's blur of the desktop and the windows under this one,
//! fitted to one rounded rectangle of a transparent GPUI window.
//!
//! [`crate::glass`] blurs what GPUI itself drew beneath an element in the same frame; a panel in a transparent window
//! (a sheet or a popover floating over the desktop) has nothing beneath it in GPUI's frame, so its blur would frost
//! nothing. The desktop is the window server's to blur: this module puts one AppKit `NSVisualEffectView` (behind-window
//! blending) under GPUI's view, sized and rounded to the panel, and GPUI paints the glass's tint, grain and edge over
//! it. The window server draws the blur in its own composition: no drawable, scratch texture or GPU pass in this
//! process, and nothing at all while the window does not move.
//!
//! No app type lives here: a rectangle in window points, a corner radius and an opacity in, one native view out.

use std::cell::Cell;

use gpui::{Bounds, Pixels, Window};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{msg_send, MainThreadMarker};
use objc2_app_kit::{
    NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindowOrderingMode,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::CALayer;

/// Where the frost lies, as last placed: (x, y, w, h, radius, alpha) in window points, top-left origin.
type Placed = [f32; 6];

/// The compositor's frost under one rounded rectangle of a window. Dropped, it leaves the window.
pub struct WindowFrost {
    view: Retained<NSVisualEffectView>,
    host: Retained<NSView>,
    placed: Cell<Option<Placed>>,
}

impl WindowFrost {
    /// The frost for `window`, hidden until [`WindowFrost::place`]d. `None` off the main thread or without an AppKit
    /// window behind GPUI's (a headless renderer, a test window).
    pub fn attach(window: &Window) -> Option<WindowFrost> {
        let mtm = MainThreadMarker::new()?;
        let ns = crate::appkit::ns_window(window)?;
        let host = ns.contentView()?;
        let view = NSVisualEffectView::initWithFrame(mtm.alloc(), NSRect::ZERO);
        // The material gpui-fast's own blurred window uses: on macOS 27 it is backed by a backdrop layer (some
        // materials are not, and blur nothing).
        view.setMaterial(NSVisualEffectMaterial::UnderWindowBackground);
        view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        view.setState(NSVisualEffectState::Active);
        view.setWantsLayer(true);
        view.setHidden(true);
        // Under GPUI's view (the content view's other subview), so GPUI's frame is composed over the frost.
        host.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);
        Some(WindowFrost {
            view,
            host,
            placed: Cell::new(None),
        })
    }

    /// Lays the frost under `rect` (window points, top-left origin, as GPUI's) with corners of `radius` points, at
    /// `alpha` (0 hides it). A placement equal to the last one costs nothing.
    pub fn place(&self, rect: Bounds<Pixels>, radius: Pixels, alpha: f32) {
        let placed = placement(rect, radius, alpha);
        if self.placed.get() == Some(placed) {
            return;
        }
        self.placed.set(Some(placed));
        let [x, y, w, h, r, a] = placed;
        if a <= 0.0 || w <= 0.0 || h <= 0.0 {
            self.view.setHidden(true);
            return;
        }
        let height = self.host.bounds().size.height as f32;
        let frame = appkit_frame([x, y, w, h], height, self.host.isFlipped());
        self.view.setFrame(frame);
        if let Some(layer) = self.view.layer() {
            layer.setCornerRadius(f64::from(r));
            layer.setMasksToBounds(true);
            // AppKit builds (and rebuilds) the material's layers when it lays the view out: strip them each placement.
            clear_tint(&layer);
        }
        self.view.setAlphaValue(f64::from(a));
        self.view.setHidden(false);
    }

    /// [`WindowFrost::place`] under the system's look: hidden under Reduce Transparency, where the panel's own tint is
    /// drawn opaque instead ([`crate::system_look::SystemLook::panel_tint`]).
    #[cfg(feature = "system-look")]
    pub fn place_following(
        &self,
        look: &crate::system_look::SystemLook,
        rect: Bounds<Pixels>,
        radius: Pixels,
        alpha: f32,
    ) {
        self.place(rect, radius, look.frost_alpha(alpha));
    }

    /// Hides the frost (it stays attached for the next [`WindowFrost::place`]).
    pub fn hide(&self) {
        self.placed.set(None);
        self.view.setHidden(true);
    }
}

impl Drop for WindowFrost {
    fn drop(&mut self) {
        self.view.removeFromSuperview();
    }
}

/// Leaves only the blur: the material's own fill and its desktop tinting (a `CAChameleonLayer`) come off every layer
/// under `layer`, so the frost shows what lies behind the window, not the material's flat gray; the panel's own tint is
/// GPUI's. gpui-fast's blurred window background does the same (`remove_layer_background`, Apache-2.0); this keeps the
/// material's saturation.
fn clear_tint(layer: &CALayer) {
    // SAFETY: plain property reads and writes on live CALayers, on the main thread (place's caller).
    unsafe {
        let none: *const AnyObject = std::ptr::null();
        let _: () = msg_send![layer, setBackgroundColor: none];
        let class: Retained<NSString> = msg_send![layer, className];
        if class.to_string() == "CAChameleonLayer" {
            layer.setHidden(true);
            return;
        }
        let sublayers: Option<Retained<NSArray<CALayer>>> = msg_send![layer, sublayers];
        for sublayer in sublayers.iter().flat_map(|list| list.iter()) {
            clear_tint(&sublayer);
        }
    }
}

/// A placement in plain numbers: the rect, the radius clamped to half the shorter side, the alpha clamped to 0..1.
pub fn placement(rect: Bounds<Pixels>, radius: Pixels, alpha: f32) -> Placed {
    let (x, y) = (f32::from(rect.origin.x), f32::from(rect.origin.y));
    let (w, h) = (f32::from(rect.size.width), f32::from(rect.size.height));
    let r = f32::from(radius).clamp(0.0, w.min(h).max(0.0) / 2.0);
    [x, y, w, h, r, alpha.clamp(0.0, 1.0)]
}

/// A top-left-origin rectangle as an AppKit frame in a host view `height` points tall: AppKit's origin is the
/// bottom-left unless the host is flipped.
pub fn appkit_frame([x, y, w, h]: [f32; 4], height: f32, flipped: bool) -> NSRect {
    let y = if flipped { y } else { height - y - h };
    NSRect::new(
        NSPoint::new(f64::from(x), f64::from(y)),
        NSSize::new(f64::from(w), f64::from(h)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

    #[test]
    fn a_top_left_rect_lands_bottom_left_in_an_unflipped_host() {
        let frame = appkit_frame([10.0, 20.0, 300.0, 400.0], 1000.0, false);
        assert_eq!(
            (
                frame.origin.x,
                frame.origin.y,
                frame.size.width,
                frame.size.height
            ),
            (10.0, 580.0, 300.0, 400.0)
        );
        let flipped = appkit_frame([10.0, 20.0, 300.0, 400.0], 1000.0, true);
        assert_eq!((flipped.origin.x, flipped.origin.y), (10.0, 20.0));
    }

    #[test]
    fn the_radius_and_alpha_stay_in_range() {
        let rect = Bounds::new(point(px(0.), px(0.)), size(px(40.), px(20.)));
        assert_eq!(placement(rect, px(30.), 1.4), [0., 0., 40., 20., 10., 1.]);
        assert_eq!(placement(rect, px(-3.), -1.)[4..], [0., 0.]);
    }
}

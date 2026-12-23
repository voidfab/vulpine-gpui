//! The layer host (main thread): gpui-fast 0.1.9's window composition gives a native surface between GPUI's base
//! surface and its overlay surface (a layer-backed NSView that clips what is put in it); a layer-hosting NSView in it
//! holds the CAMetalLayer wgpu presents into. Core Animation composites the layer, and GPUI's deferred draws land on
//! the overlay surface above it (the route 2).
//!
//! **The top anchor.** gpui-fast places a native surface from the bottom of GPUI's unflipped content view and leaves
//! the container's autoresizing mask unset, so a window resize carries the surface with the window's bottom edge while
//! its element stays put. We measured the page in its web view child 60 to 120 pt off its element for a whole 250 ms
//! step at 41 of 43 frame starts, until the container kept its distance from the window's top
//! (`NSViewMinYMargin | NSViewMaxXMargin`). [`Anchor::Top`] is that, done here in the kit rather than as a gpui-fast
//! patch, plus a re-placement whenever the content's height changes. [`Anchor::Platform`] is gpui-fast's own behavior,
//! kept as the alignment gate's mutant.
//!
//! **Clipped** ([`Host::place_clipped`]): a view in a scrolled region (a card in the conversation window's log) keeps
//! its element's size, and the container takes only the part of it the window's content mask shows there: the
//! container's layer masks to its bounds, so a card half scrolled out shows half its picture, and one scrolled away
//! hides. Shared placement geometry is in [`crate::placement`].

use std::cell::{Cell, RefCell};

use gpui::{self, Bounds, DevicePixels, Pixels, Window, WindowCompositionSurface};
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSRect, NSSize};
use objc2_quartz_core::CAMetalLayer;

use super::{OutputColor, Surface3dError};

/// NSViewWidthSizable | NSViewHeightSizable: the host view fills its container.
const FILL: usize = 2 | 16;
/// NSViewMaxXMargin | NSViewMinYMargin: in the unflipped content view, the container keeps its left and its distance
/// from the window's TOP when the window resizes.
const TOP_LEFT: usize = 4 | 8;
/// What a frame may be off by and still count as on its element (points).
pub const TOLERANCE_PT: f32 = 0.5;

/// Which edge a surface keeps its distance from when the window resizes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    /// The window's top, where GPUI lays out from (the kit's default): the container's autoresizing mask keeps its
    /// distance from the top, and the surface is placed again whenever the content's height changes.
    #[default]
    Top,
    /// gpui-fast's own placement: no mask (the container keeps its distance from the window's bottom) and a new
    /// placement only when the element moves. Kept as the alignment gate's mutant, which must fail.
    Platform,
}

/// CoreGraphics' colour space type, for `-[CAMetalLayer setColorspace:]`'s encoding.
#[repr(C)]
pub struct CGColorSpace {
    _private: [u8; 0],
}

// SAFETY: CGColorSpaceRef is `struct CGColorSpace *`; the encoding names that struct.
unsafe impl objc2::encode::RefEncode for CGColorSpace {
    const ENCODING_REF: objc2::encode::Encoding =
        objc2::encode::Encoding::Pointer(&objc2::encode::Encoding::Struct("CGColorSpace", &[]));
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: *const std::ffi::c_void;
    static kCGColorSpaceExtendedSRGB: *const std::ffi::c_void;
    static kCGColorSpaceExtendedLinearSRGB: *const std::ffi::c_void;
    fn CGColorSpaceCreateWithName(name: *const std::ffi::c_void) -> *mut CGColorSpace;
    fn CGColorSpaceRelease(space: *mut CGColorSpace);
}

/// Applies the output's tag after *every* configure (wgpu resets it), including resize, suboptimal, surface and device
/// recovery. The SDR modes contain encoded sRGB-primary colors, never raw Display P3 or linear-light values, and float
/// there extends gamut only: EDR is explicitly disabled, rather than silently opting into HDR luminance.
/// The EDR modes turn it on: [`OutputColor::EdrLinear`] is linear extended sRGB, [`OutputColor::EdrEncoded`] the
/// encoded extended sRGB the SDR wide mode is tagged with. wgpu turns EDR on for any extended space when it
/// configures; this tag is what keeps it off for [`OutputColor::ExtendedSrgb`].
///
/// # Safety
/// `layer` must be a live CAMetalLayer.
pub(crate) unsafe fn tag_color(layer: *mut AnyObject, color: OutputColor) -> bool {
    // SAFETY: the caller's contract; a CGColorSpace created and released here, retained by the layer.
    unsafe {
        let name = match color {
            OutputColor::Srgb => kCGColorSpaceSRGB,
            OutputColor::ExtendedSrgb | OutputColor::EdrEncoded => kCGColorSpaceExtendedSRGB,
            OutputColor::EdrLinear => kCGColorSpaceExtendedLinearSRGB,
        };
        let space = CGColorSpaceCreateWithName(name);
        if space.is_null() {
            return false;
        }
        let _: () = msg_send![layer, setColorspace: space];
        let _: () = msg_send![layer, setWantsExtendedDynamicRangeContent: color.wants_edr()];
        CGColorSpaceRelease(space);
        true
    }
}

/// The element's bounds (window points) as the surface's device-pixel bounds.
pub fn device_bounds(bounds: [f32; 4], scale: f32) -> [i32; 4] {
    bounds.map(|v| (v * scale).round() as i32)
}

/// What AppKit and Core Animation say about a surface3d view, against its element: read back after a placement, it is
/// the alignment gate's row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alignment {
    /// The element's bounds, window points: x and y from the content's top left, then width and height.
    pub element: [f32; 4],
    /// The host view's frame in the same coordinates, read from AppKit.
    pub view: [f32; 4],
    /// The CAMetalLayer's frame inside the host view (points; `[0, 0, w, h]` when it fills it).
    pub layer: [f32; 4],
    /// The layer's `drawableSize` (pixels).
    pub drawable: [f32; 2],
    /// The layer's `contentsScale` and the window's scale factor.
    pub contents_scale: f32,
    pub scale: f32,
}

impl Alignment {
    /// The largest distance, in points, between where the picture is and where its element is: the host view's frame
    /// against the element, the layer's frame against the host view, and the drawable against the element's size.
    pub fn misalignment(&self) -> f32 {
        let [x, y, w, h] = self.element;
        let view = [
            self.view[0] - x,
            self.view[1] - y,
            self.view[2] - w,
            self.view[3] - h,
        ];
        let layer = [
            self.layer[0],
            self.layer[1],
            self.layer[2] - self.view[2],
            self.layer[3] - self.view[3],
        ];
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let drawable = [self.drawable[0] / scale - w, self.drawable[1] / scale - h];
        view.iter()
            .chain(layer.iter())
            .chain(drawable.iter())
            .fold(0.0f32, |m, d| m.max(d.abs()))
    }

    /// On its element within [`TOLERANCE_PT`], at the window's scale.
    pub fn aligned(&self) -> bool {
        // a drawable is whole pixels: allow one pixel of rounding on top of the tolerance
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        self.misalignment() <= TOLERANCE_PT + 1.0 / scale
            && (self.contents_scale - self.scale).abs() < 0.01
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Placed {
    device: [i32; 4],
    content_height: f32,
}

/// The composed surface, the host view and the layer in it.
pub(crate) struct Host {
    pub surface: WindowCompositionSurface,
    pub layer: Retained<CAMetalLayer>,
    /// gpui-fast's container NSView (it owns it; alive while `surface` is registered).
    container: usize,
    /// The layer-hosting NSView in the container (the container retains it).
    host_view: usize,
    anchor: Anchor,
    placed: Cell<Option<Placed>>,
    element: Cell<[f32; 4]>,
    scale: Cell<f32>,
    pub placements: Cell<u64>,
    /// Frame starts where the element had not moved since its last placement but the picture had.
    pub drifted: Cell<u64>,
    /// The clipped placement's tracker (bounds, mask, content height), the surface shown, and how many times the
    /// clipped element was laid out (a window that moves a list checks it after the move).
    clip: RefCell<crate::placement::Tracker>,
    shown: Cell<bool>,
    pub laid_out: Cell<u64>,
}

/// Builds the surface, the host view and the layer (main thread, inside GPUI's update).
pub(crate) fn compose(
    window: &mut Window,
    anchor: Anchor,
    opaque: bool,
) -> Result<Host, Surface3dError> {
    let surface = window
        .enable_window_composition()
        .and_then(|c| c.create_native_surface())
        .map_err(|e| Surface3dError::Composition(format!("{e:#}")))?;
    let handle = surface
        .platform_surface()
        .and_then(|p| p.platform_handle())
        .map_err(|e| Surface3dError::Composition(format!("no platform handle: {e:#}")))?;
    let container = *handle
        .downcast::<usize>()
        .map_err(|_| Surface3dError::Composition("the surface gave no AppKit view".into()))?;
    if container == 0 {
        return Err(Surface3dError::Composition(
            "the surface's AppKit view is null".into(),
        ));
    }
    let container_ptr = container as *mut AnyObject;
    let layer = CAMetalLayer::new();
    let scale = window.scale_factor();
    // SAFETY: live NSViews on the main thread; the hosting view takes the layer before it wants one (a layer-hosting
    // view), fills its container and is retained by it.
    let host_view = unsafe {
        let host: *mut AnyObject = msg_send![objc2::class!(NSView), alloc];
        let frame: NSRect = msg_send![container_ptr, bounds];
        let host: *mut AnyObject = msg_send![host, initWithFrame: frame];
        if host.is_null() {
            return Err(Surface3dError::Composition("NSView init failed".into()));
        }
        let _: () = msg_send![host, setLayer: &*layer];
        let _: () = msg_send![host, setWantsLayer: true];
        let _: () = msg_send![host, setAutoresizingMask: FILL];
        let _: () = msg_send![container_ptr, addSubview: host];
        let _: () = msg_send![host, release];
        if anchor == Anchor::Top {
            let _: () = msg_send![container_ptr, setAutoresizingMask: TOP_LEFT];
        }
        let _: () = msg_send![&*layer, setOpaque: opaque];
        let _: () = msg_send![&*layer, setContentsScale: f64::from(scale)];
        host as usize
    };
    Ok(Host {
        surface,
        layer,
        container,
        host_view,
        anchor,
        placed: Cell::new(None),
        element: Cell::new([0.0; 4]),
        scale: Cell::new(scale),
        placements: Cell::new(0),
        drifted: Cell::new(0),
        clip: RefCell::new(crate::placement::Tracker::default()),
        shown: Cell::new(true),
        laid_out: Cell::new(0),
    })
}

/// Where the host view goes inside an unflipped container `container_h` points tall, for a view rect measured from
/// the container's top-left (the web panel's `Placement::Composed` view): AppKit's frame, origin at the bottom left.
pub fn host_frame(view: [f32; 4], container_h: f32) -> [f32; 4] {
    [view[0], container_h - (view[1] + view[3]), view[2], view[3]]
}

fn points(bounds: Bounds<Pixels>) -> [f32; 4] {
    [
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    ]
}

fn off(a: [f32; 4], b: [f32; 4]) -> f32 {
    a.iter()
        .zip(b.iter())
        .fold(0.0f32, |m, (x, y)| m.max((x - y).abs()))
}

impl Host {
    /// Puts the surface on its element's bounds. Returns the picture's size in pixels and the scale when this frame
    /// placed it (the producer reconfigures when they changed), `None` when nothing had to move.
    pub fn place(&self, bounds: Bounds<Pixels>, window: &Window) -> Option<(u32, u32, f32)> {
        let scale = window.scale_factor();
        let pts = points(bounds);
        let device = device_bounds(pts, scale);
        let content_height = f32::from(window.viewport_size().height);
        let last = self.placed.get();
        if let Some(last) = last
            && last.device == device
            && let Some(view) = self.view_rect()
            && off(view, pts) > TOLERANCE_PT
        {
            self.drifted.set(self.drifted.get() + 1);
        }
        let now = Placed {
            device,
            content_height,
        };
        let needed = match self.anchor {
            Anchor::Top => last != Some(now),
            Anchor::Platform => last.map(|l| l.device) != Some(device),
        };
        if !needed {
            return None;
        }
        let rect = Bounds {
            origin: gpui::point(DevicePixels(device[0]), DevicePixels(device[1])),
            size: gpui::size(DevicePixels(device[2]), DevicePixels(device[3])),
        };
        if let Err(e) = self
            .surface
            .platform_surface()
            .and_then(|s| s.set_bounds(rect))
        {
            eprintln!("surface3d: surface bounds: {e:#}");
            return None;
        }
        if (self.scale.get() - scale).abs() > f32::EPSILON {
            // SAFETY: a live CAMetalLayer on the main thread.
            unsafe {
                let _: () = msg_send![&*self.layer, setContentsScale: f64::from(scale)];
            }
            self.scale.set(scale);
        }
        self.placed.set(Some(now));
        self.element.set(pts);
        self.placements.set(self.placements.get() + 1);
        Some((device[2].max(0) as u32, device[3].max(0) as u32, scale))
    }

    /// The host view's frame in window points from the content's top left, read from AppKit (main thread).
    pub fn view_rect(&self) -> Option<[f32; 4]> {
        // SAFETY: the container and the host view are alive while the surface is registered; AppKit getters on the
        // main thread.
        unsafe {
            let container = self.container as *mut AnyObject;
            let host = self.host_view as *mut AnyObject;
            let content: *mut AnyObject = msg_send![container, superview];
            if content.is_null() {
                return None;
            }
            let bounds: NSRect = msg_send![host, bounds];
            let rect: NSRect = msg_send![host, convertRect: bounds, toView: content];
            let content_bounds: NSRect = msg_send![content, bounds];
            let flipped: bool = msg_send![content, isFlipped];
            let top = if flipped {
                rect.origin.y
            } else {
                content_bounds.size.height - rect.origin.y - rect.size.height
            };
            Some([
                rect.origin.x as f32,
                top as f32,
                rect.size.width as f32,
                rect.size.height as f32,
            ])
        }
    }

    /// The alignment readback (main thread), once the surface has been placed.
    pub fn alignment(&self) -> Option<Alignment> {
        self.placed.get()?;
        let view = self.view_rect()?;
        // SAFETY: a live CAMetalLayer, read on the main thread.
        let (frame, drawable, contents_scale) = unsafe {
            let frame: NSRect = msg_send![&*self.layer, frame];
            let drawable: NSSize = msg_send![&*self.layer, drawableSize];
            let contents_scale: f64 = msg_send![&*self.layer, contentsScale];
            (frame, drawable, contents_scale)
        };
        Some(Alignment {
            element: self.element.get(),
            view,
            layer: [
                frame.origin.x as f32,
                frame.origin.y as f32,
                frame.size.width as f32,
                frame.size.height as f32,
            ],
            drawable: [drawable.width as f32, drawable.height as f32],
            contents_scale: contents_scale as f32,
            scale: self.scale.get(),
        })
    }

    /// Hides the surface (a view dropped while its window lives).
    pub fn hide(&self) {
        if let Ok(s) = self.surface.platform_surface() {
            let _ = s.set_visible(false);
        }
        self.shown.set(false);
    }

    fn show(&self) {
        if !self.shown.get() {
            if let Ok(s) = self.surface.platform_surface() {
                let _ = s.set_visible(true);
            }
            self.shown.set(true);
        }
    }

    /// Whether the surface is shown.
    pub fn shown(&self) -> bool {
        self.shown.get()
    }

    /// Hides the surface until its clipped element places it again (a row a virtual list jumped away from: a native
    /// view is not drawn by GPUI, so it stays where it was last placed until something hides it).
    pub fn hide_clipped(&self) {
        *self.clip.borrow_mut() = crate::placement::Tracker::default();
        self.hide();
    }

    /// Puts the surface on its element clipped to the window's content mask there (a view in a scrolled region). The
    /// picture keeps the element's size; the container takes the part that shows, and nothing of it hides it. Returns
    /// the picture's size in pixels and the scale when this frame placed it, `None` when nothing had to move or it is
    /// hidden.
    pub fn place_clipped(
        &self,
        bounds: Bounds<Pixels>,
        window: &Window,
    ) -> Option<(u32, u32, f32)> {
        self.laid_out.set(self.laid_out.get() + 1);
        let scale = window.scale_factor();
        let pts = points(bounds);
        let mask = points(window.content_mask().bounds);
        let content_height = f32::from(window.viewport_size().height);
        let placement = self
            .clip
            .borrow_mut()
            .place(pts, mask, content_height, scale, true)?;
        let crate::placement::Placement::Composed { surface_px, view } = placement else {
            self.hide();
            return None;
        };
        let rect = Bounds {
            origin: gpui::point(DevicePixels(surface_px[0]), DevicePixels(surface_px[1])),
            size: gpui::size(DevicePixels(surface_px[2]), DevicePixels(surface_px[3])),
        };
        if let Err(e) = self
            .surface
            .platform_surface()
            .and_then(|s| s.set_bounds(rect))
        {
            eprintln!("surface3d: clipped surface bounds: {e:#}");
            return None;
        }
        let [x, y, w, h] = host_frame(view, surface_px[3] as f32 / scale);
        // SAFETY: the host view and the layer are alive while the surface is registered; AppKit and Core Animation
        // setters on the main thread. The host view no longer fills its container: it keeps the element's size.
        unsafe {
            let host = self.host_view as *mut AnyObject;
            let _: () = msg_send![host, setAutoresizingMask: 0usize];
            let frame = NSRect::new(
                objc2_foundation::NSPoint::new(f64::from(x), f64::from(y)),
                NSSize::new(f64::from(w), f64::from(h)),
            );
            let _: () = msg_send![host, setFrame: frame];
            if (self.scale.get() - scale).abs() > f32::EPSILON {
                let _: () = msg_send![&*self.layer, setContentsScale: f64::from(scale)];
                self.scale.set(scale);
            }
        }
        self.show();
        self.element.set(pts);
        self.placed.set(Some(Placed {
            device: device_bounds(pts, scale),
            content_height,
        }));
        self.placements.set(self.placements.get() + 1);
        Some((
            (view[2] * scale).round().max(0.0) as u32,
            (view[3] * scale).round().max(0.0) as u32,
            scale,
        ))
    }

    /// The element's bounds as last placed (window points, zero before the first placement) and the window's scale, for
    /// the input route's surface-local pixels.
    pub fn element_points(&self) -> ([f32; 4], f32) {
        (self.element.get(), self.scale.get())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clipped_picture_keeps_its_size_in_an_unflipped_container() {
        // A card whose top 40 pt is scrolled above the log: the container is the part that shows (60 pt), the picture
        // keeps its 100 pt and sits 40 pt above the container's top, so AppKit's origin (from the bottom) is 0.
        let element = [10.0, 60.0, 200.0, 100.0];
        let log = [0.0, 100.0, 400.0, 500.0];
        let crate::placement::Placement::Composed { surface_px, view } =
            crate::placement::placement(element, log, 2.0, true)
        else {
            panic!("a card half in view is composed");
        };
        assert_eq!(surface_px, [20, 200, 400, 120]);
        assert_eq!(view, [0.0, -40.0, 200.0, 100.0]);
        assert_eq!(host_frame(view, 60.0), [0.0, 0.0, 200.0, 100.0]);
        // wholly in view: the picture fills its container
        assert_eq!(
            host_frame([0.0, 0.0, 200.0, 100.0], 100.0),
            [0.0, 0.0, 200.0, 100.0]
        );
        // its bottom cut instead: the picture hangs below the container's bottom
        assert_eq!(
            host_frame([0.0, 0.0, 200.0, 100.0], 30.0),
            [0.0, -70.0, 200.0, 100.0]
        );
    }

    #[test]
    fn points_become_device_pixels() {
        assert_eq!(
            device_bounds([0.0, 40.0, 1280.0, 720.0], 2.0),
            [0, 80, 2560, 1440]
        );
        assert_eq!(device_bounds([0.5, 0.25, 10.0, 10.0], 2.0), [1, 1, 20, 20]);
    }

    fn row() -> Alignment {
        Alignment {
            element: [24.0, 64.0, 400.0, 300.0],
            view: [24.0, 64.0, 400.0, 300.0],
            layer: [0.0, 0.0, 400.0, 300.0],
            drawable: [800.0, 600.0],
            contents_scale: 2.0,
            scale: 2.0,
        }
    }

    #[test]
    fn a_view_on_its_element_is_aligned() {
        assert_eq!(row().misalignment(), 0.0);
        assert!(row().aligned());
    }

    #[test]
    fn each_way_off_is_caught() {
        // the surface carried down with the window's bottom (the 60 pt)
        let mut down = row();
        down.view[1] += 60.0;
        assert!(!down.aligned());
        // the layer not filling its host
        let mut short = row();
        short.layer[3] = 280.0;
        assert!(!short.aligned());
        // a drawable left at the old size after a resize
        let mut stale = row();
        stale.drawable = [700.0, 600.0];
        assert!(!stale.aligned());
        // a layer drawn at 1x on a 2x display
        let mut blurry = row();
        blurry.contents_scale = 1.0;
        assert!(!blurry.aligned());
    }
}

//! Compositor glass. An `NSVisualEffectView` blending within its window (public AppKit API) on GPUI's window
//! composition, shaped to a card's rounded rect: the system blurs whatever is composed under it in the window, native
//! surfaces included (a `Surface3d`, such as the fox window's field, that GPUI's own backdrop blur cannot read because
//! it is not drawn in GPUI's frame). The card's tint and words stay GPUI's, drawn on the overlay surface above it (a
//! deferred draw); this view is only the frosted backdrop.
//!
//! **Stacking.** A native surface is created directly under GPUI's overlay surface, above every surface made before it,
//! so open the glass after the surface it frosts, and place it ([`NativeGlass::element`]) while the root view
//! prepaints: placed inside a deferred draw, gpui-fast hosts it above the overlay, over the card's own words.
//!
//! **Cost.** The blur is the window server's: this process draws nothing for it and asks for no frame at rest; the
//! system re-blurs when what is under it changes. No vulpine type lives here; the caller picks the material.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    canvas, App, Bounds, DevicePixels, IntoElement, Pixels, Styled, Window,
    WindowCompositionSurface,
};
use objc2::msg_send;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSRect, NSString};

/// AppKit's `NSVisualEffectMaterial` (its raw values): the ones a card over a picture can wear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(isize)]
pub enum Material {
    Menu = 5,
    Popover = 6,
    Sidebar = 7,
    HeaderView = 10,
    Sheet = 11,
    HudWindow = 13,
    FullScreenUi = 15,
    ToolTip = 17,
    UnderWindowBackground = 21,
}

impl Material {
    pub const ALL: [Material; 9] = [
        Material::Menu,
        Material::Popover,
        Material::Sidebar,
        Material::HeaderView,
        Material::Sheet,
        Material::HudWindow,
        Material::FullScreenUi,
        Material::ToolTip,
        Material::UnderWindowBackground,
    ];

    /// The material's word (a flag's value).
    pub fn word(self) -> &'static str {
        match self {
            Material::Menu => "menu",
            Material::Popover => "popover",
            Material::Sidebar => "sidebar",
            Material::HeaderView => "header",
            Material::Sheet => "sheet",
            Material::HudWindow => "hud",
            Material::FullScreenUi => "fullscreen",
            Material::ToolTip => "tooltip",
            Material::UnderWindowBackground => "under-window",
        }
    }

    pub fn parse(word: &str) -> Option<Material> {
        Material::ALL.into_iter().find(|m| m.word() == word)
    }
}

/// How the system glass looks: its material, the card's corner radius (points) and whether it wears the dark
/// appearance whatever the system's is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeFrost {
    pub material: Material,
    pub corner_radius: f32,
    pub dark: bool,
}

impl NativeFrost {
    /// This frost under the system's look: dark when the look asks for dark, or for the system's own appearance
    /// (`system_dark`) when it follows it. Under Reduce Transparency open no glass at all
    /// ([`crate::system_look::SystemLook::glass_allowed`]) and paint the card's tint opaque
    /// ([`crate::system_look::SystemLook::panel_tint`]).
    #[cfg(feature = "system-look")]
    pub fn following(
        self,
        look: &crate::system_look::SystemLook,
        system_dark: bool,
    ) -> NativeFrost {
        NativeFrost {
            dark: look.is_dark(system_dark),
            ..self
        }
    }

    /// A dark heads-up card: the HUD material, 12 pt corners.
    pub const HUD: NativeFrost = NativeFrost {
        material: Material::HudWindow,
        corner_radius: 12.0,
        dark: true,
    };
}

/// `NSVisualEffectBlendingModeWithinWindow`: blur what the window composes under the view.
const BLEND_WITHIN_WINDOW: isize = 1;
/// `NSVisualEffectStateActive`: frosted whether or not the window is key (the fox window never is).
const STATE_ACTIVE: isize = 1;
/// NSViewWidthSizable | NSViewHeightSizable: the effect view fills its container.
const FILL: usize = 2 | 16;
/// NSViewMaxXMargin | NSViewMinYMargin: the container keeps its distance from the window's top (surface3d's
/// [`crate::surface3d::Anchor::Top`]).
const TOP_LEFT: usize = 4 | 8;

struct Inner {
    surface: WindowCompositionSurface,
    container: usize,
    /// The device rect last placed and the content height it was placed in.
    placed: Cell<Option<([i32; 4], f32)>>,
    placements: Cell<u64>,
}

/// The system's frosted glass on a card's bounds, under GPUI's overlay surface.
pub struct NativeGlass {
    inner: Rc<Inner>,
}

/// Rounds a view's layer to `radius` points and clips its content to it.
///
/// # Safety
/// `view` must be a live, layer-backed NSView, on the main thread.
unsafe fn round(view: *mut AnyObject, radius: f32) {
    // SAFETY: the caller's contract; CALayer setters.
    unsafe {
        let layer: *mut AnyObject = msg_send![view, layer];
        if !layer.is_null() {
            let _: () = msg_send![layer, setCornerRadius: f64::from(radius)];
            let _: () = msg_send![layer, setMasksToBounds: true];
        }
    }
}

impl NativeGlass {
    /// Opens the glass in `window` (main thread, inside GPUI's update), above every native surface opened before it.
    /// It shows nothing until its element is laid out.
    pub fn open(window: &mut Window, frost: NativeFrost) -> Result<NativeGlass, String> {
        let surface = window
            .enable_window_composition()
            .and_then(|c| c.create_native_surface())
            .map_err(|e| format!("window composition: {e:#}"))?;
        let handle = surface
            .platform_surface()
            .and_then(|p| p.platform_handle())
            .map_err(|e| format!("no platform handle: {e:#}"))?;
        let container = *handle
            .downcast::<usize>()
            .map_err(|_| "the surface gave no AppKit view".to_string())?;
        if container == 0 {
            return Err("the surface's AppKit view is null".into());
        }
        let container_ptr = container as *mut AnyObject;
        // SAFETY: live NSViews on the main thread; the container retains the effect view it is given.
        unsafe {
            let effect: *mut AnyObject = msg_send![objc2::class!(NSVisualEffectView), alloc];
            let frame: NSRect = msg_send![container_ptr, bounds];
            let effect: *mut AnyObject = msg_send![effect, initWithFrame: frame];
            if effect.is_null() {
                return Err("NSVisualEffectView init failed".into());
            }
            let _: () = msg_send![effect, setMaterial: frost.material as isize];
            let _: () = msg_send![effect, setBlendingMode: BLEND_WITHIN_WINDOW];
            let _: () = msg_send![effect, setState: STATE_ACTIVE];
            let _: () = msg_send![effect, setAutoresizingMask: FILL];
            let _: () = msg_send![effect, setWantsLayer: true];
            if frost.dark {
                let name = NSString::from_str("NSAppearanceNameDarkAqua");
                let dark: *mut AnyObject =
                    msg_send![objc2::class!(NSAppearance), appearanceNamed: &*name];
                if !dark.is_null() {
                    let _: () = msg_send![effect, setAppearance: dark];
                }
            }
            let _: () = msg_send![container_ptr, addSubview: effect];
            let _: () = msg_send![effect, release];
            let _: () = msg_send![container_ptr, setAutoresizingMask: TOP_LEFT];
            let _: () = msg_send![container_ptr, setWantsLayer: true];
            round(container_ptr, frost.corner_radius);
            round(effect, frost.corner_radius);
        }
        Ok(NativeGlass {
            inner: Rc::new(Inner {
                surface,
                container,
                placed: Cell::new(None),
                placements: Cell::new(0),
            }),
        })
    }

    /// The element that puts the glass on its bounds: give it the card's bounds (absolutely placed, or as the card's
    /// first child), in the root view's tree.
    pub fn element(&self) -> impl IntoElement {
        let inner = self.inner.clone();
        canvas(
            move |bounds: Bounds<Pixels>, window: &mut Window, _: &mut App| {
                inner.place(bounds, window)
            },
            |_, _, _, _| {},
        )
        .size_full()
    }

    /// Placements made so far (a resize or a move adds one; a frame where nothing moved adds none).
    pub fn placements(&self) -> u64 {
        self.inner.placements.get()
    }

    /// The container's frame in window points from the content's top left, read from AppKit (main thread).
    pub fn view_rect(&self) -> Option<[f32; 4]> {
        // SAFETY: the container is alive while the surface is registered; AppKit getters on the main thread.
        unsafe {
            let container = self.inner.container as *mut AnyObject;
            let content: *mut AnyObject = msg_send![container, superview];
            if content.is_null() {
                return None;
            }
            let frame: NSRect = msg_send![container, frame];
            let content_bounds: NSRect = msg_send![content, bounds];
            let flipped: bool = msg_send![content, isFlipped];
            let top = if flipped {
                frame.origin.y
            } else {
                content_bounds.size.height - frame.origin.y - frame.size.height
            };
            Some([
                frame.origin.x as f32,
                top as f32,
                frame.size.width as f32,
                frame.size.height as f32,
            ])
        }
    }

    /// Takes the glass out of the window.
    pub fn remove(self, window: &mut Window) {
        if let Ok(s) = self.inner.surface.platform_surface() {
            let _ = s.set_visible(false);
        }
        let id = self.inner.surface.id();
        if let Ok(c) = window.enable_window_composition() {
            let _ = c.remove_surface(id);
        }
    }
}

impl Inner {
    fn place(&self, bounds: Bounds<Pixels>, window: &Window) {
        let scale = window.scale_factor();
        let device = crate::surface3d::device_bounds(
            [
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            ],
            scale,
        );
        let content_height = f32::from(window.viewport_size().height);
        if self.placed.get() == Some((device, content_height)) {
            return;
        }
        let rect = Bounds {
            origin: gpui::point(DevicePixels(device[0]), DevicePixels(device[1])),
            size: gpui::size(DevicePixels(device[2]), DevicePixels(device[3])),
        };
        match self
            .surface
            .platform_surface()
            .and_then(|s| s.set_bounds(rect))
        {
            Ok(()) => {
                self.placed.set(Some((device, content_height)));
                self.placements.set(self.placements.get() + 1);
            }
            Err(e) => eprintln!("glass: native surface bounds: {e:#}"),
        }
    }
}

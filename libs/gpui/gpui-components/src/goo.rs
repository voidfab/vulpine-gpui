//! goo: pieces that merge like liquid under crisp content. A group's pieces (rounded boxes and discs, [`GooItem`]) are
//! drawn as ONE silhouette: their signed distance fields joined by a polynomial smooth minimum, so two pieces closer
//! than [`GooLook::k`] bridge with a neck and part again as they move apart. The fill, an inner rim and a drop shadow
//! all come from the same merged field, in one GPU pass over the group's bounds, in GPUI's own frame (the in-frame
//! painter every kit window links, as [`crate::light`] draws). Text, icons and focus rings are painted by GPUI after
//! it, so they stay crisp and real: the goo is only their surface.
//!
//! - **Exact, not blurred.** liquid-gooey's SVG chain (blur, then an alpha contrast whose intercept tracks the slope)
//!   approximates a threshold of summed blurs; an SDF smooth union is that threshold's closed form, cheaper and
//!   sharp at every scale (SVG filters do not exist in GPUI).
//! - **A CPU twin.** [`Goo::field`] and [`Goo::color`] are the shader's arithmetic, step for step; the frame tests hold
//!   the GPU's pixels to them.
//! - **A tint hook.** [`Tint`] runs the fill to a second colour across the group (a metal's sheen, an opal's play
//!   later); the rim and the shadow follow the merged edge whatever the fill is.
//! - **0 frames at rest.** The painter never asks for a frame; a host's motion does ([`vulpine_gpui_motion::goo`]), and draws
//!   nothing once it settles.
//!
//! ```ignore
//! canvas(|_, _, _| (), move |bounds, (), window, _| goo::paint(window, bounds, &Goo::new(items, look)))
//! ```
//!
//! After liquid-gooey (packages/liquid-gooey/src/filter.tsx: the silhouette under the content, one shadow rebuilt on
//! the merged shape, inset layers inside the merged edge; MIT, Copyright (c) 2026 Jakub Antalik; the notice is
//! `libs/gpui/gpui-components/LICENSE-liquid-gooey`), re-derived as a distance field. No vulpine type.

use gpui::Rgba;
use vulpine_gpui_motion::easing::smoothstep;

/// The pieces one group merges at most (the uniforms travel in a 4 KB `setFragmentBytes`).
pub const MAX_ITEMS: usize = 16;

/// One piece, px from the group's box: a rounded box (a disc is one whose corners are half its side).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GooItem {
    /// x, y (top left), width, height.
    pub rect: [f32; 4],
    /// The corners' radii: top left, top right, bottom right, bottom left (each kept within the box's half side).
    pub radii: [f32; 4],
}

impl GooItem {
    /// A box with one radius on every corner.
    pub fn rect(x: f32, y: f32, w: f32, h: f32, radius: f32) -> GooItem {
        GooItem {
            rect: [x, y, w.max(0.0), h.max(0.0)],
            radii: [radius.max(0.0); 4],
        }
    }

    /// A disc round (`cx`, `cy`).
    pub fn disc(cx: f32, cy: f32, r: f32) -> GooItem {
        let r = r.max(0.0);
        GooItem::rect(cx - r, cy - r, 2.0 * r, 2.0 * r, r)
    }

    /// The same box with its own corners (top left, top right, bottom right, bottom left).
    pub fn corners(mut self, radii: [f32; 4]) -> GooItem {
        self.radii = radii.map(|r| r.max(0.0));
        self
    }

    /// The same piece moved by (`dx`, `dy`).
    pub fn offset(mut self, dx: f32, dy: f32) -> GooItem {
        self.rect[0] += dx;
        self.rect[1] += dy;
        self
    }

    /// Its signed distance at (`x`, `y`), px: negative inside (the shader's `goo_box`).
    pub fn distance(&self, x: f32, y: f32) -> f32 {
        let [rx, ry, w, h] = self.rect;
        let (hw, hh) = (w / 2.0, h / 2.0);
        let (px, py) = (x - (rx + hw), y - (ry + hh));
        let [tl, tr, br, bl] = self.radii;
        let r = if px > 0.0 {
            if py > 0.0 {
                br
            } else {
                tr
            }
        } else if py > 0.0 {
            bl
        } else {
            tl
        };
        let r = r.min(hw.min(hh)).max(0.0);
        let (qx, qy) = (px.abs() - hw + r, py.abs() - hh + r);
        qx.max(qy).min(0.0) + qx.max(0.0).hypot(qy.max(0.0)) - r
    }

    fn packed(&self) -> [f32; 8] {
        let [x, y, w, h] = self.rect;
        let half = (w / 2.0).min(h / 2.0).max(0.0);
        let r = self.radii.map(|r| r.min(half).max(0.0));
        [
            x + w / 2.0,
            y + h / 2.0,
            w / 2.0,
            h / 2.0,
            r[0],
            r[1],
            r[2],
            r[3],
        ]
    }
}

impl From<vulpine_gpui_motion::goo::Blob> for GooItem {
    fn from(b: vulpine_gpui_motion::goo::Blob) -> GooItem {
        let [x, y] = b.origin();
        GooItem::rect(x, y, b.size[0], b.size[1], b.radius)
    }
}

impl From<vulpine_gpui_motion::goo::Drop> for GooItem {
    fn from(d: vulpine_gpui_motion::goo::Drop) -> GooItem {
        GooItem::disc(d.center[0], d.center[1], d.radius)
    }
}

/// A shadow cast by the merged silhouette (one shadow through every merge and split).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub offset: [f32; 2],
    /// How far it fades out past the edge, px.
    pub blur: f32,
    pub color: Rgba,
}

/// A rim of light just inside the merged edge (liquid-gooey's inset layers).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rim {
    pub width: f32,
    pub color: Rgba,
}

/// The fill run to a second colour across the group: the hook a metal or an opal look takes later.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    /// The colour at the far end (the fill is the near end).
    pub to: Rgba,
    /// The run's direction, radians (0: left to right, a quarter turn: top to bottom).
    pub angle: f32,
}

/// How a group's goo looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GooLook {
    pub fill: Rgba,
    /// The merge's reach, px: pieces whose edges are nearer than this bridge, nearer than twice it they lean toward each
    /// other (liquid-gooey's blur; 0: a plain union).
    pub k: f32,
    pub shadow: Option<Shadow>,
    pub rim: Option<Rim>,
    pub tint: Option<Tint>,
}

impl GooLook {
    /// A plain fill that bridges within `k` px.
    pub fn new(fill: Rgba, k: f32) -> GooLook {
        GooLook {
            fill,
            k: k.max(0.0),
            shadow: None,
            rim: None,
            tint: None,
        }
    }

    pub fn shadow(mut self, shadow: Shadow) -> GooLook {
        self.shadow = Some(shadow);
        self
    }

    pub fn rim(mut self, rim: Rim) -> GooLook {
        self.rim = Some(rim);
        self
    }

    pub fn tint(mut self, tint: Tint) -> GooLook {
        self.tint = Some(tint);
        self
    }
}

/// The polynomial smooth minimum (C1, the classic quadratic): `min(a, b)` less a bridge where the two are within
/// `2k` of each other (the shader's `goo_smin`). With it two edges nearer than `k` join with a neck, two between `k`
/// and `2k` apart lean toward each other without touching, and two farther apart than `2k` are untouched.
pub fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 {
        return a.min(b);
    }
    let reach = 2.0 * k;
    let h = (reach - (a - b).abs()).max(0.0) / reach;
    a.min(b) - h * h * reach * 0.25
}

/// A group's pieces and its look: what one paint draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Goo {
    pub items: Vec<GooItem>,
    pub look: GooLook,
}

impl Goo {
    /// The first [`MAX_ITEMS`] of `items` under `look`.
    pub fn new(items: impl IntoIterator<Item = GooItem>, look: GooLook) -> Goo {
        Goo {
            items: items.into_iter().take(MAX_ITEMS).collect(),
            look,
        }
    }

    /// Nothing to draw: no piece with any size.
    pub fn is_empty(&self) -> bool {
        self.items
            .iter()
            .all(|i| i.rect[2] <= 0.0 || i.rect[3] <= 0.0)
    }

    /// The merged field at (`x`, `y`), px: negative inside the silhouette (the shader's `goo_field`).
    pub fn field(&self, x: f32, y: f32) -> f32 {
        let mut d = f32::MAX;
        for item in &self.items {
            if item.rect[2] <= 0.0 || item.rect[3] <= 0.0 {
                continue;
            }
            let e = item.distance(x, y);
            d = if d == f32::MAX {
                e
            } else {
                smin(d, e, self.look.k)
            };
        }
        d
    }

    /// The colour drawn at (`x`, `y`) px in a box `size` px drawn at `scale` device px a px: premultiplied RGBA, the
    /// shadow under the fill, the rim over it (the shader's `goo_fill`).
    pub fn color(&self, x: f32, y: f32, size: [f32; 2], scale: f32) -> [f32; 4] {
        let look = &self.look;
        let d = self.field(x, y);
        let cover = (0.5 - d * scale).clamp(0.0, 1.0);
        let mut fill = look.fill;
        if let Some(tint) = look.tint {
            let (ax, ay) = (tint.angle.cos(), tint.angle.sin());
            let u = x / size[0].max(1.0) - 0.5;
            let v = y / size[1].max(1.0) - 0.5;
            let t = (u * ax + v * ay + 0.5).clamp(0.0, 1.0);
            fill = Rgba {
                r: fill.r + (tint.to.r - fill.r) * t,
                g: fill.g + (tint.to.g - fill.g) * t,
                b: fill.b + (tint.to.b - fill.b) * t,
                a: fill.a + (tint.to.a - fill.a) * t,
            };
        }
        let mut out = [
            fill.r * fill.a * cover,
            fill.g * fill.a * cover,
            fill.b * fill.a * cover,
            fill.a * cover,
        ];
        if let Some(rim) = look.rim.filter(|r| r.width > 0.0 && r.color.a > 0.0) {
            let inner = (0.5 - (d + rim.width) * scale).clamp(0.0, 1.0);
            let band = (cover - inner).max(0.0) * rim.color.a;
            let c = rim.color;
            out = [
                c.r * band + out[0] * (1.0 - band),
                c.g * band + out[1] * (1.0 - band),
                c.b * band + out[2] * (1.0 - band),
                band + out[3] * (1.0 - band),
            ];
        }
        if let Some(sh) = look.shadow.filter(|s| s.color.a > 0.0) {
            let ds = self.field(x - sh.offset[0], y - sh.offset[1]);
            let blur = sh.blur.max(0.5);
            let s = (1.0 - smoothstep(-0.5 * blur, blur, ds)) * sh.color.a;
            let under = 1.0 - out[3];
            out = [
                out[0] + sh.color.r * s * under,
                out[1] + sh.color.g * s * under,
                out[2] + sh.color.b * s * under,
                out[3] + s * under,
            ];
        }
        out
    }

    /// The shader's uniforms for this group drawn at `origin` (device px) over a box `size` px at `scale`.
    pub fn params(
        &self,
        origin: [f32; 2],
        size: [f32; 2],
        scale: f32,
        opacity: f32,
        clips: u32,
    ) -> Params {
        let look = &self.look;
        let rgba = |c: Rgba| [c.r, c.g, c.b, c.a];
        let none = [0.0; 4];
        let (tint_to, tint_axis) = look.tint.map_or((none, none), |t| {
            (rgba(t.to), [t.angle.cos(), t.angle.sin(), 1.0, 0.0])
        });
        let (shadow, shadow_at) = look.shadow.map_or((none, none), |s| {
            (
                rgba(s.color),
                [s.offset[0], s.offset[1], s.blur.max(0.5), 0.0],
            )
        });
        let rim = look.rim.map_or(none, |r| rgba(r.color));
        Params {
            origin,
            size,
            scale: if scale.is_finite() && scale > 0.0 {
                scale
            } else {
                1.0
            },
            opacity: if opacity.is_finite() {
                opacity.clamp(0.0, 1.0)
            } else {
                1.0
            },
            count: self.items.len().min(MAX_ITEMS) as u32,
            clips,
            look: [look.k, look.rim.map_or(0.0, |r| r.width.max(0.0)), 0.0, 0.0],
            fill: rgba(look.fill),
            tint_to,
            tint_axis,
            rim,
            shadow,
            shadow_at,
        }
    }

    /// The pieces as the shader reads them (centre, half size, then the four radii).
    pub fn packed(&self) -> Vec<[f32; 8]> {
        self.items
            .iter()
            .take(MAX_ITEMS)
            .map(|i| {
                if i.rect[2] <= 0.0 || i.rect[3] <= 0.0 {
                    // An empty piece far away: the shader skips nothing, the field never reaches it.
                    [-1.0e6, -1.0e6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
                } else {
                    i.packed()
                }
            })
            .collect()
    }
}

/// The shader's uniforms (MSL `GooParams`), in the order and alignment the shader declares.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Params {
    /// The group's box, device px in the target.
    pub origin: [f32; 2],
    /// The box's size, px.
    pub size: [f32; 2],
    pub scale: f32,
    pub opacity: f32,
    pub count: u32,
    pub clips: u32,
    /// k, the rim's width, 0, 0.
    pub look: [f32; 4],
    pub fill: [f32; 4],
    pub tint_to: [f32; 4],
    /// The tint's direction (x, y), 1 when a tint is bound, 0.
    pub tint_axis: [f32; 4],
    pub rim: [f32; 4],
    pub shadow: [f32; 4],
    /// The shadow's offset (x, y), its blur, 0.
    pub shadow_at: [f32; 4],
}

/// The shader (Metal, compiled from source on GPUI's own device).
pub const MSL: &str = include_str!("goo.metal");

// ------------------------------------------------------------------------------------------------ the clock

use std::cell::Cell;

thread_local! {
    /// The clock [`hold_clock`] pinned on this thread, if it did. Per thread: a host reads its clock on the thread its
    /// window draws on, and a gate or a capture pins it on the thread that drives its headless app (each test its own
    /// app on its own thread), so one test's pin or release never reaches the test beside it. A process-wide pin let a
    /// sibling's `hold_clock(None)` land a dragged strip at once mid-test.
    static HELD: Cell<Option<f64>> = const { Cell::new(None) };
}

/// The goo hosts' clock, seconds (a process-wide epoch), unless [`hold_clock`] pinned it on this thread.
pub fn clock_secs() -> f64 {
    if let Some(held) = HELD.with(Cell::get) {
        return held;
    }
    static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    EPOCH
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
}

/// Whether a host's clock is pinned on this thread ([`hold_clock`]): a gate or a capture steps it, so motion plays frame
/// by frame instead of landing at once.
pub fn clock_held() -> bool {
    HELD.with(Cell::get).is_some()
}

/// Pins the goo hosts' clock at `secs` on this thread, the one that draws (`None`: the real clock again): a gate or a
/// capture steps it frame by frame.
pub fn hold_clock(secs: Option<f64>) {
    HELD.with(|held| held.set(secs));
}

// ------------------------------------------------------------------------------------------------ the painter

#[cfg(target_os = "macos")]
#[path = "goo_painter.rs"]
mod painter;
#[cfg(target_os = "macos")]
pub use painter::{paint, snapshot, this_thread, Snapshot};

/// A goo layer filling its parent (put it first, absolutely placed, so the content is painted over it).
#[cfg(target_os = "macos")]
pub fn goo(
    id: impl Into<gpui::ElementId>,
    items: &[GooItem],
    look: GooLook,
) -> impl gpui::IntoElement {
    use gpui::{canvas, div, InteractiveElement, ParentElement, Styled};
    let goo = Goo::new(items.iter().copied(), look);
    div().id(id).absolute().top_0().left_0().size_full().child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| paint(window, bounds, &goo),
        )
        .size_full(),
    )
}

#[cfg(test)]
#[path = "goo_tests.rs"]
mod tests;

// The goo drawn in a headless window against its CPU twin.
#[cfg(all(test, target_os = "macos"))]
#[path = "goo_frame_tests.rs"]
mod frame_tests;

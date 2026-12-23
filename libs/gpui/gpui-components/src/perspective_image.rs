//! A picture tipped into perspective, sharp or soft: any card, page or photograph laid on a plane, seen through a
//! homography, at an opacity and a softness level, as one element.
//!
//! ```ignore
//! // the picture's corners land where `map` sends the unit square, px from the element's top-left
//! PerspectiveImage::onto(picture, map).soft(Softness::at_scale(2.0, [2.0, 5.0])).level(1.4).opacity(0.9)
//! ```
//!
//! - **One quad.** On the in-frame GPU painter (macOS) every fragment finds its texel through the map from the screen
//!   back to the picture, so the perspective is exact at the picture's own resolution. The sides are antialiased, and
//!   rounded clip groups around the element keep their corners.
//! - **Softness is a level**, from 0 (the picture itself, texel for texel) through 1 to 2, as
//!   [`vulpine_gpui_motion::layer_tilt::blur_mix`] counts them. The soft levels are made on the GPU, once, in the first
//!   frame that asks for one, and are kept with the picture: a tent blur of the picture's light at half its size
//!   ([`Softness`]). A level between two mixes them, so a focus pull glides. No copy is made on the CPU.
//! - **The strips** are the fallback where there is no painter: the picture as [`STRIPS`] straight strips through GPUI's
//!   own image draw. Soft there means copies the host has made ([`Softness::copies`]); without them it stays sharp.
//! - **Memory.** A picture of `w` x `h` holds `4 w h` bytes on the GPU, and half as much again once it has been soft at
//!   half size. A picture's textures go when its last [`RenderImage`] does, or when the window holds over [`BUDGET`].
//!
//! The element fills its parent, and its px are the parent's. It asks for no frame.

use std::sync::Arc;

use gpui::{
    canvas, div, point, prelude::*, px, size, App, Bounds, Corners, Pixels, Point, RenderImage,
    Window,
};
use vulpine_gpui_motion::layer_tilt::{blur_mix, blur_rgba, half_size, Homography};

#[cfg(target_os = "macos")]
#[path = "perspective_image_gpu.rs"]
mod gpu;
#[cfg(target_os = "macos")]
pub use gpu::{counts, ImageCounts, BUDGET};

/// Strips the fallback draws a picture in: at 900 px high about 7 px each (fewer show a stair on a row of type).
pub const STRIPS: usize = 128;

/// Whether this build has the GPU painter; without it the strips draw, and soft pictures need [`Softness::copies`].
pub const HAS_PAINTER: bool = cfg!(target_os = "macos");

/// How a picture goes soft: the radius of the box each soft level runs twice each way
/// ([`vulpine_gpui_motion::layer_tilt::blur_rgba`]), in the soft level's own pixels, and whether the soft levels are
/// made at half the picture's size. The default has no soft levels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Softness {
    pub radii: [u32; 2],
    pub halved: bool,
}

impl Softness {
    /// Soft levels for a picture of `scale` pixels to a unit, `radii` in units. From one and a half pixels to the unit
    /// up they are made at half size: they are soft anyway.
    pub fn at_scale(scale: f32, radii: [f32; 2]) -> Softness {
        let halved = scale >= 1.5;
        let s = if halved { scale * 0.5 } else { scale };
        Softness {
            radii: radii.map(|r| (r * s).round().max(0.0) as u32),
            halved,
        }
    }

    /// There are no soft levels.
    pub fn is_none(&self) -> bool {
        self.radii == [0, 0]
    }

    /// The soft levels made on the CPU, for the strips: each a straight-alpha picture and its size. `px` is `w` x `h`,
    /// four bytes a pixel, alpha last (the order of the three colors does not matter). The GPU's are held to these.
    pub fn copies(&self, px: &[u8], w: u32, h: u32) -> [(Vec<u8>, u32, u32); 2] {
        let half = self.halved.then(|| half_size(px, w, h));
        let (src, w, h) = match &half {
            Some((p, w, h)) => (p.as_slice(), *w, *h),
            None => (px, w, h),
        };
        self.radii.map(|r| (blur_rgba(src, w, h, r), w, h))
    }
}

/// The element: see the module.
#[derive(Clone, IntoElement)]
pub struct PerspectiveImage {
    image: Arc<RenderImage>,
    /// A point of the element (px from its top-left) to the picture's own 0 to 1.
    to_picture: Homography,
    opacity: f32,
    level: f32,
    softness: Softness,
    copies: Option<[Arc<RenderImage>; 2]>,
    strips: bool,
}

impl PerspectiveImage {
    /// `image` where `map` puts it: the picture's 0 to 1 each way to px from the element's top-left. None when `map`
    /// is edge-on.
    pub fn onto(image: Arc<RenderImage>, map: Homography) -> Option<PerspectiveImage> {
        Some(Self::through(image, map.inverse()?))
    }

    /// `image` through the map back: px from the element's top-left to the picture's 0 to 1.
    pub fn through(image: Arc<RenderImage>, to_picture: Homography) -> PerspectiveImage {
        PerspectiveImage {
            image,
            to_picture,
            opacity: 1.0,
            level: 0.0,
            softness: Softness::default(),
            copies: None,
            strips: false,
        }
    }

    /// Its opacity, 0 to 1.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    /// How it goes soft.
    pub fn soft(mut self, softness: Softness) -> Self {
        self.softness = softness;
        self
    }

    /// How soft it is now, 0 (the picture itself) to 2. Nothing without [`PerspectiveImage::soft`].
    pub fn level(mut self, level: f32) -> Self {
        self.level = level.clamp(0.0, 2.0);
        self
    }

    /// The soft levels as pictures ([`Softness::copies`]), for the strips.
    pub fn copies(mut self, copies: Option<[Arc<RenderImage>; 2]>) -> Self {
        self.copies = copies;
        self
    }

    /// Draw the strips even where the painter is there.
    pub fn strips(mut self, on: bool) -> Self {
        self.strips = on;
        self
    }

    fn soft_level(&self) -> f32 {
        if self.softness.is_none() {
            0.0
        } else {
            self.level
        }
    }
}

impl RenderOnce for PerspectiveImage {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let root = div().size_full().opacity(self.opacity);
        #[cfg(target_os = "macos")]
        if !self.strips
            && let Some(handle) = gpu::handle(window)
        {
            return root.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| gpu::paint(window, &handle, bounds, &self),
                )
                .size_full(),
            );
        }
        let _ = window;
        let (lo, hi, t) = blur_mix(self.soft_level());
        let picture = |level: usize| match &self.copies {
            Some(copies) if level > 0 => copies[level.min(2) - 1].clone(),
            _ => self.image.clone(),
        };
        let mut draws = vec![(picture(lo), 1.0)];
        if hi != lo && self.copies.is_some() {
            draws.push((picture(hi), t));
        }
        let to_element = self.to_picture.inverse();
        root.relative()
            .children(draws.into_iter().map(move |(image, o)| {
                div().absolute().inset_0().opacity(o).child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| {
                            if let Some(map) = &to_element {
                                paint_strips(window, bounds.origin, map, &image);
                            }
                        },
                    )
                    .size_full(),
                )
            }))
    }
}

/// One straight strip of a picture: the share `from..to` of its height (its width, `across`) drawn into a rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Strip {
    from: f32,
    to: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    across: bool,
}

/// `map` (the picture's 0 to 1 to px) as `n` strips. A picture tipped about a level line keeps its rows level, and one
/// tipped about an upright line keeps its columns upright: its strips are rows, or columns (`across`), and each is
/// the plane's to under a pixel. Any other map is drawn in rows that miss its slant. Strips that face away are left out.
fn strips(map: &Homography, n: usize) -> Vec<Strip> {
    let m = &map.0;
    let size = m.iter().fold(0.0f32, |a, v| a.max(v.abs())) * 1e-6;
    let rows = m[3].abs() <= size && m[6].abs() <= size;
    let across = !rows && m[1].abs() <= size && m[7].abs() <= size;
    let at = |along: f32, side: f32| {
        map.apply(if across { (along, side) } else { (side, along) })
            .map(|p| if across { (p.1, p.0) } else { p })
    };
    // each edge: its two ends along the strip, and where it lies
    let edge = |v: f32| -> Option<(f32, f32, f32)> {
        let (a, b) = (at(v, 0.0)?, at(v, 1.0)?);
        Some((a.0, b.0, (a.1 + b.1) * 0.5))
    };
    let n = n.max(1);
    (0..n)
        .filter_map(|i| {
            let (from, to) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
            let (l0, r0, p0) = edge(from)?;
            let (l1, r1, p1) = edge(to)?;
            let (start, long, thick) = ((l0 + l1) * 0.5, ((r0 - l0) + (r1 - l1)) * 0.5, p1 - p0);
            let (x, y, w, h) = if across {
                (p0, start, thick, long)
            } else {
                (start, p0, long, thick)
            };
            (w > 0.0 && h > 0.0).then_some(Strip {
                from,
                to,
                x,
                y,
                w,
                h,
                across,
            })
        })
        .collect()
}

/// How far a strip runs under the next, px, so no seam shows between two.
const LAP: f32 = 0.75;

/// Draws `image` in strips from `origin`.
fn paint_strips(
    window: &mut Window,
    origin: Point<Pixels>,
    map: &Homography,
    image: &Arc<RenderImage>,
) {
    for s in strips(map, STRIPS) {
        let share = (s.to - s.from).max(1e-6);
        let (lap_w, lap_h) = if s.across { (LAP, 0.0) } else { (0.0, LAP) };
        let target = Bounds {
            origin: point(origin.x + px(s.x), origin.y + px(s.y)),
            size: size(px(s.w + lap_w), px(s.h + lap_h)),
        };
        // the whole picture's box, placed so that this strip of it falls on the target
        let whole = if s.across {
            let w = s.w / share;
            Bounds {
                origin: point(origin.x + px(s.x - s.from * w), origin.y + px(s.y)),
                size: size(px(w), px(s.h)),
            }
        } else {
            let h = s.h / share;
            Bounds {
                origin: point(origin.x + px(s.x), origin.y + px(s.y - s.from * h)),
                size: size(px(s.w), px(h)),
            }
        };
        let _ = window.paint_image(target, whole, Corners::default(), image.clone(), 0, false);
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "perspective_image_tests.rs"]
mod tests;

//! Frosted glass for GPUI surfaces: a panel or sheet that blurs what is painted behind it, tints it and lays a fine
//! grain over it so the blurred gradient does not band.
//!
//! The blur is the renderer's: gpui-fast's backdrop blur (`Styled::backdrop_blur`, the voidfab/gpui-fast
//! `backdrop-blur` commit, ported from Skathi's renderer; the fork's NOTICE credits it), drawn by the Metal renderer
//! with one pass break per glass surface. This module is its face: [`Frost`] says how much blur, which tint and how much grain; [`frosted`] is a `div`
//! wearing it. No vulpine type, token or color lives here: looks pass their `Hsla` in.
//!
//! Without the `backdrop-blur` feature (the published gpui-fast, or a renderer that skips the primitive), the element
//! paints its tint and grain only; [`backdrop_supported`] says which, and [`frosted_for`] picks a denser tint then, so text
//! on the panel stays legible over a busy backdrop.
//!
//! The blur reads only what GPUI itself drew beneath the element in the same frame. A native surface composed under
//! GPUI's content (a `Surface3d` such as the fox window's field, a web view) is a separate layer the blur cannot see; a
//! card over one frosts nothing but its tint until that picture is drawn inside GPUI's frame.

use std::sync::{Arc, OnceLock};

pub mod adapt;
pub mod bevel;
pub use bevel::{spiral_taps, TAPS};
mod optics;
pub use optics::{GlassLens, ReflectedLight};

#[cfg(test)]
mod material_tests;

use gpui::{
    canvas, div, point, px, size, Bounds, Corners, Div, Hsla, IntoElement, ParentElement, Pixels,
    RenderImage, Styled, Window,
};

/// How a glass surface looks: the blur behind it, the tint over the blur, the grain over the tint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frost {
    /// The blur radius in logical pixels. The renderer quantises it to 5 device pixels a step and saturates at 25 device
    /// pixels (12.5 logical at 2x), so 6 to 12 is the useful range on a Retina display.
    pub radius: Pixels,
    /// Painted over the blurred backdrop (straight alpha): the glass's color and how milky it is.
    pub tint: Hsla,
    /// Strength of the grain over the tint, 0 (none) to 1; 0.02 to 0.06 hides banding without reading as noise.
    pub grain: f32,
}

impl Frost {
    /// A light panel (a conversation card, a popover): a medium blur, a faint white milk, light grain.
    pub const PANEL: Frost = Frost {
        radius: px(10.),
        tint: Hsla {
            h: 0.,
            s: 0.,
            l: 1.,
            a: 0.18,
        },
        grain: 0.04,
    };

    /// A dark sheet over a bright, moving picture (a sheet over the orb): the strongest blur, a smoky tint.
    pub const SHEET: Frost = Frost {
        radius: px(12.5),
        tint: Hsla {
            h: 0.,
            s: 0.,
            l: 0.06,
            a: 0.42,
        },
        grain: 0.03,
    };

    /// The tint alpha a panel takes where no blur is drawn: dense enough to read text over any backdrop.
    pub const FALLBACK_ALPHA: f32 = 0.88;

    /// This frost without grain.
    pub fn without_grain(self) -> Self {
        Frost { grain: 0., ..self }
    }

    /// The tint to paint when the backdrop is (`supported`) or is not blurred.
    pub fn tint_for(&self, supported: bool) -> Hsla {
        if supported {
            self.tint
        } else {
            Hsla {
                a: self.tint.a.max(Self::FALLBACK_ALPHA),
                ..self.tint
            }
        }
    }
}

/// Whether this window's renderer blurs a glass surface's backdrop: false without the `backdrop-blur` feature, or on a
/// renderer that skips the primitive (wgpu, DirectX), where [`frosted`] paints its tint only.
pub fn backdrop_supported(window: &Window) -> bool {
    #[cfg(feature = "backdrop-blur")]
    {
        window.supports_backdrop_blur()
    }
    #[cfg(not(feature = "backdrop-blur"))]
    {
        let _ = window;
        false
    }
}

/// A `div` wearing `frost`: its backdrop blurred, its tint as its background, its grain as its first child. Give it its
/// size, corner radius and children as any `div`; the blur follows the corner radius exactly, and the grain is clipped to
/// it (the element is `overflow_hidden`). Paints the tint as given: over an unblurred backdrop use [`frosted_for`].
pub fn frosted(frost: Frost) -> Div {
    let glass = div().relative().overflow_hidden().bg(frost.tint);
    #[cfg(feature = "backdrop-blur")]
    let glass = glass.backdrop_blur(frost.radius);
    if frost.grain > 0. {
        glass.child(grain(frost.grain))
    } else {
        glass
    }
}

/// [`frosted`] with the tint [`Frost::tint_for`] picks for this window: the given one where the backdrop is blurred, a
/// denser one where it is not.
pub fn frosted_for(window: &Window, frost: Frost) -> Div {
    let supported = backdrop_supported(window);
    frosted(Frost {
        tint: frost.tint_for(supported),
        ..frost
    })
}

/// The grain's tile: TILE_TEXELS square, painted TILE_POINTS square (one texel per device pixel at 2x).
const TILE_TEXELS: u32 = 256;
const TILE_POINTS: f32 = 128.;
/// Grain strengths are quantised to this many steps, one cached tile each.
const GRAIN_STEPS: usize = 32;

/// A deterministic hash of a texel: the same grain on every run, every machine.
fn hash(x: u32, y: u32) -> u32 {
    let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ 0x2545_f491;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297a_2d39);
    h ^ (h >> 15)
}

/// The grain's texels: each one white or black at an alpha up to `strength` (straight alpha, BGRA).
pub(crate) fn grain_texels(strength: f32) -> Vec<u8> {
    let strength = strength.clamp(0., 1.);
    let mut texels = Vec::with_capacity((TILE_TEXELS * TILE_TEXELS * 4) as usize);
    for y in 0..TILE_TEXELS {
        for x in 0..TILE_TEXELS {
            let v = hash(x, y) as f32 / u32::MAX as f32;
            let light = v >= 0.5;
            let alpha = ((v - 0.5).abs() * 2. * strength * 255.).round() as u8;
            let c = if light { 255 } else { 0 };
            texels.extend_from_slice(&[c, c, c, alpha]);
        }
    }
    texels
}

fn grain_tile(strength: f32) -> Option<Arc<RenderImage>> {
    static TILES: OnceLock<std::sync::Mutex<Vec<Option<Arc<RenderImage>>>>> = OnceLock::new();
    let step = ((strength.clamp(0., 1.) * GRAIN_STEPS as f32).round() as usize).min(GRAIN_STEPS);
    if step == 0 {
        return None;
    }
    let tiles = TILES.get_or_init(|| std::sync::Mutex::new(vec![None; GRAIN_STEPS + 1]));
    let mut tiles = tiles
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(tile) = &tiles[step] {
        return Some(tile.clone());
    }
    let buffer = image::RgbaImage::from_raw(
        TILE_TEXELS,
        TILE_TEXELS,
        grain_texels(step as f32 / GRAIN_STEPS as f32),
    )?;
    let tile = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
    tiles[step] = Some(tile.clone());
    Some(tile)
}

/// The grain: the tile repeated over the element (absolutely placed, under its other children).
fn grain(strength: f32) -> impl IntoElement {
    let tile = grain_tile(strength);
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, _, window, _| {
            let Some(tile) = tile.clone() else {
                return;
            };
            let step = px(TILE_POINTS);
            let mut y = bounds.origin.y;
            while y < bounds.bottom() {
                let mut x = bounds.origin.x;
                while x < bounds.right() {
                    let image_bounds = Bounds::new(point(x, y), size(step, step));
                    // A failed atlas insert leaves the panel without grain, never broken.
                    let _ = window.paint_image(
                        bounds,
                        image_bounds,
                        Corners::default(),
                        tile.clone(),
                        0,
                        false,
                    );
                    x += step;
                }
                y += step;
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fallback_tint_is_dense_and_keeps_the_color() {
        let frost = Frost::PANEL;
        assert_eq!(frost.tint_for(true), frost.tint);
        let fallback = frost.tint_for(false);
        assert_eq!(fallback.a, Frost::FALLBACK_ALPHA);
        assert_eq!(
            (fallback.h, fallback.s, fallback.l),
            (frost.tint.h, frost.tint.s, frost.tint.l)
        );
        let dense = Frost {
            tint: Hsla {
                a: 0.95,
                ..frost.tint
            },
            ..frost
        };
        assert_eq!(dense.tint_for(false).a, 0.95, "a denser tint is kept");
    }

    #[test]
    fn grain_is_balanced_bounded_and_the_same_every_run() {
        let texels = grain_texels(0.04);
        assert_eq!(texels, grain_texels(0.04), "deterministic");
        let max_alpha = (0.04f32 * 255.).round() as u8;
        let (mut light, mut dark) = (0usize, 0usize);
        for texel in texels.as_chunks::<4>().0 {
            assert!(
                texel[3] <= max_alpha,
                "alpha bounded by the strength: {}",
                texel[3]
            );
            if texel[0] == 255 {
                light += 1
            } else {
                dark += 1
            }
        }
        let total = (light + dark) as f64;
        assert!(
            (light as f64 / total - 0.5).abs() < 0.01,
            "as much light grain as dark: {light} / {dark}"
        );
        assert!(
            grain_texels(0.)
                .as_chunks::<4>()
                .0
                .iter()
                .all(|t| t[3] == 0),
            "no grain at 0"
        );
    }

    #[test]
    fn the_looks_stay_in_the_blur_s_linear_range_at_2x() {
        // 25 device pixels is where the renderer's blur saturates.
        for frost in [Frost::PANEL, Frost::SHEET] {
            assert!(frost.radius * 2. <= px(25.), "{frost:?}");
            assert!(frost.radius > px(0.));
        }
        assert_eq!(Frost::PANEL.without_grain().grain, 0.);
    }
}

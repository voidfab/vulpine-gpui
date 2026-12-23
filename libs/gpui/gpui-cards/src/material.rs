//! Card and button materials: a surface axis beside the panel looks. A look says which colors a card wears; a material
//! says what the card is made of: flat paper, glass with a catchlight, a raised bevel, a recessed well, a soft
//! neumorphic slab, clay, or chrome.
//!
//! Every material is a few static quads painted inside the element's own bounds by a [canvas](crate::gpui::canvas)
//! child, plus a shadow stack on the element itself ([shadows]). Chrome can also catch the window's liquid
//! metal on its top edge. A card at rest asks for no frame.
//!
//! The quads are planned first, as plain numbers ([layers]), and painted second ([paint_material]), so the geometry is
//! tested without a window:
//!
//! - **Rims** are inset rounded quads with a transparent fill and borders on one or two sides only. A rim inset by
//!   `k` points has the corner radius `min(r, w/2, h/2) - k`, so a top catchlight or a bottom depth line follows the
//!   corner exactly instead of running straight past it.
//! - **The specular capsule** (glass, clay, chrome) is a short, fading pill under the top edge. Its sides are pulled in by
//!   the chord distance `r - sqrt(r^2 - (r - pad)^2)`, which is how far the corner's arc sits from the straight side at
//!   the capsule's top, so the capsule can never leave the corner. It is drawn only on surfaces at least 34 x 24
//!   points inside their border.
//! - **Bevels** are two rims, a light top-left pair and a dark bottom-right pair; a well is the same two rims with
//!   their colors swapped.
//!
//! Technique credit: the concentric rim, the chord-inset capsule and the two-rim bevel follow the approach of the
//! refractor-ui-rust project's optical surfaces. This file is our own code and words; no source text was copied.
//!
//! The module names no vulpine type: a [Surface] is a radius, a border width, a tint and a specular strength.

use crate::gpui::{
    canvas, div, linear_color_stop, linear_gradient, point, px, quad, size, transparent_black,
    AnyElement, App, Background, BorderStyle, Bounds, BoxShadow, Corners, Edges, Hsla, IntoElement,
    ParentElement, Pixels, Styled, Window,
};

/// What a surface is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Material {
    /// No material: the element's own fill and border, as every card was drawn before materials.
    #[default]
    Flat,
    /// A soft sheen with a faint catchlight along the top: no rim on the other sides, no capsule, no shadow.
    Satin,
    /// A thin glass edge, a catchlight along the top and a fading specular capsule.
    Glass,
    /// A raised bevel: light on the top and left, dark on the bottom and right.
    Bevel,
    /// A recessed well: the bevel's colors swapped.
    Well,
    /// A soft slab lifted by a light and a dark shadow.
    Neumorphic,
    /// A thick, matte, puffy surface with a deep drop shadow.
    Clay,
    /// A polished sheen with crisp edges.
    Chrome,
}

impl Material {
    pub const ALL: [Material; 8] = [
        Material::Flat,
        Material::Satin,
        Material::Glass,
        Material::Bevel,
        Material::Well,
        Material::Neumorphic,
        Material::Clay,
        Material::Chrome,
    ];

    /// The material's id (a flag value, a kept setting).
    pub fn id(self) -> &'static str {
        match self {
            Material::Flat => "flat",
            Material::Satin => "satin",
            Material::Glass => "glass",
            Material::Bevel => "bevel",
            Material::Well => "well",
            Material::Neumorphic => "neumorphic",
            Material::Clay => "clay",
            Material::Chrome => "chrome",
        }
    }

    /// The material in words, for a labeled control.
    pub fn words(self) -> &'static str {
        match self {
            Material::Flat => "Flat",
            Material::Satin => "Satin",
            Material::Glass => "Glass",
            Material::Bevel => "Bevel",
            Material::Well => "Well",
            Material::Neumorphic => "Neumorphic",
            Material::Clay => "Clay",
            Material::Chrome => "Chrome",
        }
    }

    pub fn parse(id: &str) -> Option<Material> {
        Material::ALL.into_iter().find(|m| m.id() == id)
    }

    /// The moving twin of Chrome's specular capsule. Only the narrow top
    /// edge shades and feels the pointer, not the whole dashboard card.
    /// Add after the static finish on a relative parent.
    #[cfg(target_os = "macos")]
    pub fn liquid_edge(self, surface: Surface) -> Option<impl IntoElement> {
        use vulpine_gpui_components::metal;
        if self != Self::Chrome || surface.specular <= 0. {
            return None;
        }
        let mut look = metal::pills()?;
        look.opacity *= surface.specular.min(1.) * 0.68;
        let inset = surface.border + chord_inset(surface.radius, CAPSULE_PAD) + 3.;
        Some(
            metal::rim(look, 1.5, 1.5, 0)
                .absolute()
                .top(px(surface.border + CAPSULE_PAD))
                .left(px(inset))
                .right(px(inset))
                .h(px(3.)),
        )
    }
}

/// The surface a material is painted on: its corner radius and border width (points), the ground's color, and how
/// strong the highlights are (0 none, 1 as designed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub radius: f32,
    pub border: f32,
    pub tint: Hsla,
    pub specular: f32,
    /// Whether the surface's own corner is continuous (the superellipse, where the build draws one), so the rims follow
    /// that curve. False for a surface whose corner stays circular in every build: a frosted or clipping box
    /// (`vulpine_gpui_components::continuous` says which), whose rims must stay concentric with it.
    pub continuous: bool,
    /// Whether the rims designed 1 pt wide are drawn one device pixel wide at the scale of the window
    /// they paint in (the thicker designed rims keep their points). False: 1 pt, as before.
    pub hairline: bool,
}

impl Surface {
    /// A surface with a 1 point border, full highlights and a continuous corner where the build draws one.
    pub fn new(radius: f32, tint: impl Into<Hsla>) -> Surface {
        Surface {
            radius,
            border: 1.0,
            tint: tint.into(),
            specular: 1.0,
            continuous: true,
            hairline: false,
        }
    }

    /// The same surface with its 1 pt rims one device pixel wide in the window it paints in.
    pub fn hairline(self) -> Surface {
        Surface {
            hairline: true,
            ..self
        }
    }

    /// The same surface with a circular corner in every build.
    pub fn circular(self) -> Surface {
        Surface {
            continuous: false,
            ..self
        }
    }

    /// Whether the ground is light (porcelain, paper): highlights get stronger, shadows softer.
    pub fn light(&self) -> bool {
        self.tint.l > 0.6
    }
}

/// A rectangle in points, relative to the painted bounds' origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// What a planned quad is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// An inset rounded rim (borders only, or a sheen fill), concentric with the surface.
    Rim,
    /// The specular capsule under the top edge.
    Capsule,
    /// A flat-colored band across the inner width, one step of a stepped sheen (no gradient, so no shader dither).
    Wash,
}

/// Which corners of a planned quad are rounded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    All,
    /// The top two (a band hung from the top edge: its lower edge is straight across the card).
    Top,
    /// The bottom two (a band standing on the bottom edge).
    Bottom,
}

/// How a planned quad is filled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fill {
    None,
    /// One flat color, no gradient: the renderer dithers a gradient with per-pixel noise (which a PNG cannot
    /// compress); a flat band costs nothing.
    Solid(Hsla),
    /// A vertical fade from the top color to the bottom one.
    Fade {
        top: Hsla,
        bottom: Hsla,
    },
}

/// Border widths, clockwise from the top.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sides {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

/// One planned quad.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub part: Part,
    pub rect: Rect,
    pub radius: f32,
    /// Which corners take `radius` (the others are square).
    pub round: Round,
    pub fill: Fill,
    pub sides: Sides,
    pub color: Hsla,
}

/// The radius of a rim inset by `inset` inside a `w` x `h` surface with corner radius `r`: the corner as drawn
/// (never more than half a side) less the inset, and never below zero.
pub fn concentric_radius(r: f32, w: f32, h: f32, inset: f32) -> f32 {
    (r.min(w * 0.5).min(h * 0.5) - inset).max(0.0)
}

/// How many flat light bands make Satin's sheen ramp (a step of the sheen's alpha each).
pub const SATIN_LIGHT_STEPS: usize = 6;
/// How many flat shade bands make Satin's foot.
pub const SATIN_SHADE_STEPS: usize = 3;

/// The capsule's gap below the rim's top edge, in points.
pub const CAPSULE_PAD: f32 = 2.0;
/// The smallest inner size that gets a capsule.
pub const CAPSULE_MIN: (f32, f32) = (34.0, 24.0);

/// How far the corner's arc (radius `r`) sits from the straight side at `pad` points below the top: the chord
/// distance `r - sqrt(r^2 - (r - pad)^2)`; zero once `pad` is below the corner.
pub fn chord_inset(r: f32, pad: f32) -> f32 {
    if r <= 0.0 {
        return 0.0;
    }
    let dy = (r - pad).max(0.0);
    r - (r * r - dy * dy).max(0.0).sqrt()
}

/// The specular capsule inside an inner rect `iw` x `ih` with radius `ir`, in that rect's coordinates, and its own
/// radius; none on a surface too small for one.
pub fn capsule(iw: f32, ih: f32, ir: f32) -> Option<(Rect, f32)> {
    if iw < CAPSULE_MIN.0 || ih < CAPSULE_MIN.1 {
        return None;
    }
    let h = (ih * 0.34).clamp(5.0, 12.0);
    let x = (chord_inset(ir, CAPSULE_PAD) + 3.0).max(5.0);
    let w = iw - 2.0 * x;
    if w < 14.0 {
        return None;
    }
    let radius = (h * 0.5).min((ir - CAPSULE_PAD).max(0.0));
    Some((
        Rect {
            x,
            y: CAPSULE_PAD,
            w,
            h,
        },
        radius,
    ))
}

fn white(a: f32) -> Hsla {
    Hsla {
        h: 0.0,
        s: 0.0,
        l: 1.0,
        a: a.clamp(0.0, 1.0),
    }
}

fn black(a: f32) -> Hsla {
    Hsla {
        h: 0.0,
        s: 0.0,
        l: 0.0,
        a: a.clamp(0.0, 1.0),
    }
}

/// The ground's own hue, much darker: depth lines read as shade of the surface, not as grey.
fn shade(tint: Hsla, a: f32) -> Hsla {
    Hsla {
        l: tint.l * 0.3,
        a: a.clamp(0.0, 1.0),
        ..tint
    }
}

/// A bevel's two colors (top-left, bottom-right) on this surface.
pub fn bevel_colors(surface: &Surface) -> (Hsla, Hsla) {
    let s = surface.specular;
    if surface.light() {
        (white(0.9 * s), shade(surface.tint, 0.32))
    } else {
        (white(0.2 * s), black(0.55))
    }
}

/// The quads `material` paints on a `w` x `h` surface, back to front. Flat plans none, nor does a surface too small
/// to hold a rim.
pub fn layers(w: f32, h: f32, surface: &Surface, material: Material) -> Vec<Layer> {
    let inset = surface.border.max(0.5);
    let (iw, ih) = (w - 2.0 * inset, h - 2.0 * inset);
    if material == Material::Flat || iw <= 1.0 || ih <= 1.0 {
        return Vec::new();
    }
    let ir = concentric_radius(surface.radius, w, h, inset);
    let inner = Rect {
        x: inset,
        y: inset,
        w: iw,
        h: ih,
    };
    let light = surface.light();
    let s = surface.specular;
    let pick = |dark: f32, lit: f32| if light { lit } else { dark };
    let rim = |sides: Sides, color: Hsla| Layer {
        part: Part::Rim,
        rect: inner,
        radius: ir,
        round: Round::All,
        fill: Fill::None,
        sides,
        color,
    };
    let sheen = |top: Hsla, bottom: Hsla| Layer {
        part: Part::Rim,
        rect: inner,
        radius: ir,
        round: Round::All,
        fill: Fill::Fade { top, bottom },
        sides: Sides::default(),
        color: transparent_black(),
    };
    let top = |width: f32| Sides {
        top: width,
        ..Sides::default()
    };
    let bottom = |width: f32| Sides {
        bottom: width,
        ..Sides::default()
    };
    let all = |width: f32| Sides {
        top: width,
        right: width,
        bottom: width,
        left: width,
    };
    let top_left = Sides {
        top: 2.0,
        left: 2.0,
        ..Sides::default()
    };
    let bottom_right = Sides {
        bottom: 2.0,
        right: 2.0,
        ..Sides::default()
    };
    let capsule_of = |alpha: f32| {
        capsule(iw, ih, ir).map(|(r, radius)| Layer {
            part: Part::Capsule,
            rect: Rect {
                x: r.x + inset,
                y: r.y + inset,
                ..r
            },
            radius,
            round: Round::All,
            fill: Fill::Fade {
                top: white(alpha),
                bottom: white(0.0),
            },
            sides: Sides::default(),
            color: transparent_black(),
        })
    };
    let mut out = Vec::new();
    match material {
        Material::Flat => {}
        Material::Satin => {
            // The sheen as an undithered ramp: SATIN_LIGHT_STEPS flat light bands hung from the top (each shorter one
            // adds a step, so the light ramps from the full sheen at the top to none at 60% of the height) and
            // SATIN_SHADE_STEPS shade bands standing on the bottom. A gradient here would be dithered by the renderer
            // with per-pixel noise, which a PNG cannot compress (the Admin's stills went over the gate's byte budget);
            // flat rows cost next to nothing. Each band keeps the inner corner on its own edge and is never shorter
            // than that corner, so its square corners sit where the sides are already straight.
            // On paper the sheen also crosses dark titles and hairlines.
            // Keep the brighter catchlight confined to the top edge.
            let lit = white(pick(0.05, 0.08) * s).a;
            let dim = pick(0.06, 0.02);
            let band = |from_top: bool, frac: f32, color: Hsla| {
                let h = (ih * frac).clamp(ir.max(1.0).min(ih), ih);
                Layer {
                    part: Part::Wash,
                    rect: Rect {
                        x: inner.x,
                        y: if from_top { inner.y } else { inner.y + ih - h },
                        w: iw,
                        h,
                    },
                    radius: ir,
                    round: if from_top { Round::Top } else { Round::Bottom },
                    fill: Fill::Solid(color),
                    sides: Sides::default(),
                    color: transparent_black(),
                }
            };
            for i in (1..=SATIN_LIGHT_STEPS).rev() {
                let frac = 0.6 * i as f32 / SATIN_LIGHT_STEPS as f32;
                out.push(band(true, frac, white(lit / SATIN_LIGHT_STEPS as f32)));
            }
            for i in (1..=SATIN_SHADE_STEPS).rev() {
                let frac = 0.5 * i as f32 / SATIN_SHADE_STEPS as f32;
                out.push(band(false, frac, black(dim / SATIN_SHADE_STEPS as f32)));
            }
            out.push(rim(top(1.0), white(pick(0.12, 0.55) * s)));
        }
        Material::Glass => {
            out.push(rim(all(1.0), white(pick(0.08, 0.5) * s)));
            out.push(rim(top(1.5), white(pick(0.4, 0.95) * s)));
            out.push(rim(bottom(1.0), shade(surface.tint, pick(0.6, 0.22))));
            out.extend(capsule_of(pick(0.2, 0.6) * s));
        }
        Material::Bevel | Material::Well => {
            let (lit, dim) = bevel_colors(surface);
            let (tl, br) = if material == Material::Well {
                (dim, lit)
            } else {
                (lit, dim)
            };
            out.push(rim(top_left, tl));
            out.push(rim(bottom_right, br));
        }
        Material::Neumorphic => {
            out.push(rim(top(1.0), white(pick(0.07, 0.7) * s)));
            out.push(rim(bottom(1.0), shade(surface.tint, pick(0.35, 0.12))));
        }
        Material::Clay => {
            out.push(sheen(white(pick(0.035, 0.18) * s), black(pick(0.1, 0.04))));
            out.push(rim(top(2.0), white(pick(0.16, 0.8) * s)));
            out.push(rim(bottom(3.0), shade(surface.tint, pick(0.55, 0.2))));
            out.extend(capsule_of(pick(0.1, 0.4) * s));
        }
        Material::Chrome => {
            out.push(sheen(white(pick(0.09, 0.45) * s), black(pick(0.16, 0.06))));
            out.push(rim(all(1.0), white(pick(0.14, 0.6) * s)));
            out.push(rim(top(1.0), white(pick(0.55, 1.0) * s)));
            out.push(rim(bottom(1.5), black(pick(0.5, 0.22))));
            out.extend(capsule_of(pick(0.26, 0.7) * s));
        }
    }
    out
}

/// The shadow stack `material` puts on the element itself (Neumorphic, Clay and Chrome; the rest wear none).
pub fn shadows(material: Material, tint: impl Into<Hsla>) -> Vec<BoxShadow> {
    let tint = tint.into();
    let light = tint.l > 0.6;
    let pick = |dark: f32, lit: f32| if light { lit } else { dark };
    let drop = |x: f32, y: f32, blur: f32, color: Hsla| BoxShadow {
        blur_radius: px(blur),
        ..BoxShadow::new(px(x), px(y), color)
    };
    match material {
        Material::Neumorphic => vec![
            drop(-6.0, -6.0, 16.0, white(pick(0.045, 0.85))),
            drop(6.0, 6.0, 16.0, shade(tint, pick(0.7, 0.28))),
        ],
        Material::Clay => vec![
            drop(0.0, 14.0, 30.0, black(pick(0.45, 0.16))),
            drop(0.0, 3.0, 6.0, black(pick(0.3, 0.1))),
        ],
        Material::Chrome => vec![
            drop(0.0, 1.0, 0.0, black(pick(0.6, 0.18))),
            drop(0.0, 6.0, 14.0, black(pick(0.35, 0.12))),
        ],
        Material::Flat | Material::Satin | Material::Glass | Material::Bevel | Material::Well => {
            Vec::new()
        }
    }
}

/// Paints `material`'s quads inside `bounds` (a canvas's own bounds).
pub fn paint_material(
    bounds: Bounds<Pixels>,
    surface: &Surface,
    material: Material,
    window: &mut Window,
) {
    let w: f32 = bounds.size.width.into();
    let h: f32 = bounds.size.height.into();
    // A rim side designed 1 pt wide, one device pixel in this window when the surface asks for it.
    let device = 1.0 / window.scale_factor().max(0.5);
    let side = |points: f32| {
        if surface.hairline && points == 1.0 {
            px(device)
        } else {
            px(points)
        }
    };
    for layer in layers(w, h, surface, material) {
        let at = Bounds::new(
            point(
                bounds.origin.x + px(layer.rect.x),
                bounds.origin.y + px(layer.rect.y),
            ),
            size(px(layer.rect.w), px(layer.rect.h)),
        );
        let background: Background = match layer.fill {
            Fill::None => transparent_black().into(),
            Fill::Solid(color) => color.into(),
            Fill::Fade { top, bottom } => linear_gradient(
                180.0,
                linear_color_stop(top, 0.0),
                linear_color_stop(bottom, 1.0),
            ),
        };
        let r = px(layer.radius);
        let corners = match layer.round {
            Round::All => Corners::all(r),
            Round::Top => Corners {
                top_left: r,
                top_right: r,
                bottom_right: px(0.0),
                bottom_left: px(0.0),
            },
            Round::Bottom => Corners {
                top_left: px(0.0),
                top_right: px(0.0),
                bottom_right: r,
                bottom_left: r,
            },
        };
        let rim = quad(
            at,
            corners,
            background,
            Edges {
                top: side(layer.sides.top),
                right: side(layer.sides.right),
                bottom: side(layer.sides.bottom),
                left: side(layer.sides.left),
            },
            layer.color,
            BorderStyle::Solid,
        );
        // The rims follow a continuous card's corner; and a circular surface's circle.
        if surface.continuous {
            vulpine_gpui_components::continuous::paint_continuous_quad(window, rim);
        } else {
            window.paint_quad(rim);
        }
    }
}

/// A canvas that fills its parent's padding box and paints `material` there. Put it first among a
/// `.relative()` element's children, so the content paints over it; give the surface the element's corner radius
/// less its border width (the padding box's corner).
pub fn material_canvas(surface: Surface, material: Material) -> impl IntoElement {
    material_canvas_by(material, move |_| surface)
}

/// [material_canvas] with the surface read at paint time (a control whose corner comes from the app's theme).
pub fn material_canvas_by(
    material: Material,
    surface: impl Fn(&App) -> Surface + 'static,
) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| paint_material(bounds, &surface(cx), material, window),
    )
    .absolute()
    .top_0()
    .left_0()
    .right_0()
    .bottom_0()
}

/// A control (a button) wearing `material`: the material painted over it, its rims inside its own corner, its shadow
/// none (a control's shadow is its own). Flat hands the control back untouched, so a flat control is drawn exactly
/// as before. The material paints no hitbox, so the control keeps its clicks.
pub fn wear(
    control: impl IntoElement,
    material: Material,
    surface: impl Fn(&App) -> Surface + 'static,
) -> AnyElement {
    if material == Material::Flat {
        return control.into_any_element();
    }
    div()
        .relative()
        .flex()
        .child(control)
        .child(material_canvas_by(material, surface))
        .into_any_element()
}

#[cfg(test)]
#[path = "material_tests.rs"]
mod tests;

//! The hex transition's looks: an original style, no marks or copied assets. Every effect is SELECTIVE: it sits on the
//! boundary cells, the readouts or the bezel, never on the whole pane, and the settled cells stay quiet.
//!
//! - [`Grain::Plain`]: the dissolve on two layers: boundary cells are flat hexagons that grow out of the old pane and
//!   fade off the new one. The baseline for "look on / off".
//! - [`Grain::Grit`]: per boundary stage, the lattice stage lights the cell's outline with a soft outer glow, a glint
//!   races along its edges (from a corner its hash picks, across 18 % of the perimeter, in the stage's 70 ms) and a
//!   seven-point nanolattice fades in inside it; the hatch stage fills it opaque with diagonal hazard hatching that
//!   slides one stripe as the stage passes ("under construction"); the lock stage flashes the edge from white to the
//!   palette's edge color and stamps three rivets at alternate vertices, both gone in 80 ms. Over the pane: a
//!   stamped-steel bezel (brushed hairlines, a light inner bevel and a dark outer one, chamfered corners), rivets where
//!   the lattice's columns and rows meet the bezel, registration crosshairs in the corners, a tick ladder with a caret
//!   at the progress, hazard chevrons on the top band only while a move runs, a reticle and a grid-reference readout on
//!   the front cell (scanlines inside its box only), and a stencil-cut serial plate.
//!
//! Costs: the boundary marks are triangles batched by color into a few GPUI paths, so a busy frame (300 boundary cells)
//! is ~20 k triangles in ~40 draws; the bezel is ~600 triangles; text is two short lines.

use std::collections::BTreeMap;

use gpui::{
    fill, font, point, px, size, App, Bounds, Path, Rgba, SharedString, TextAlign, TextRun, Window,
};

use crate::hex::{self, mix};
use crate::hex_transition::{CellCover, Rendition, Stage};
use vulpine_gpui_surface::hex::{Hex, Layout};

/// The transition's look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Grain {
    /// Flat cells, no overlay.
    Plain,
    /// Military grit / nanosystems / American industrial.
    #[default]
    Grit,
}

impl Grain {
    pub const ALL: [Grain; 2] = [Grain::Plain, Grain::Grit];

    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Grain::Plain => "plain",
            Grain::Grit => "grit",
        }
    }

    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Grain::Plain => "Plain",
            Grain::Grit => "Grit",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Grain> {
        Grain::ALL.into_iter().find(|l| l.key() == key)
    }
}

/// The colors a look draws with, by role.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swatch {
    pub key: &'static str,
    pub word: &'static str,
    /// A lit cell edge, the caret, the hatching.
    pub edge: Rgba,
    /// The soft glow outside a lit edge.
    pub glow: Rgba,
    /// A glint and a lock flash.
    pub flash: Rgba,
    /// The hatch fill's ground.
    pub hatch_ground: Rgba,
    /// Readout ink, and its dim form (ticks, crosshairs).
    pub ink: Rgba,
    pub ink_dim: Rgba,
    /// A readout box and the serial plate.
    pub plate: Rgba,
    /// The bezel's steel: body, light bevel, dark bevel.
    pub steel: Rgba,
    pub steel_light: Rgba,
    pub steel_dark: Rgba,
    /// Hazard chevrons, light and dark.
    pub hazard: Rgba,
    pub hazard_dark: Rgba,
    /// A rivet's head.
    pub rivet: Rgba,
}

const fn rgb(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

fn alpha(c: Rgba, a: f32) -> Rgba {
    Rgba {
        a: c.a * a.clamp(0.0, 1.0),
        ..c
    }
}

/// The ember tokens: orange edges, rose glow, blue-black steel (the honeycomb page's own colors).
pub const EMBER: Swatch = Swatch {
    key: "ember",
    word: "Ember",
    edge: rgb(0xff7a1a),
    glow: rgb(0xff3d6e),
    flash: rgb(0xfff1dc),
    hatch_ground: rgb(0x121826),
    ink: rgb(0xe6edf7),
    ink_dim: rgb(0x8a97ad),
    plate: rgb(0x0d121c),
    steel: rgb(0x1b2333),
    steel_light: rgb(0x3d4a62),
    steel_dark: rgb(0x080b12),
    hazard: rgb(0xff7a1a),
    hazard_dark: rgb(0x0b0e15),
    rivet: rgb(0x5b6884),
};

/// American industrial: safety yellow, signal orange, gunmetal and olive drab, a warm paper ink.
pub const INDUSTRIAL: Swatch = Swatch {
    key: "industrial",
    word: "Industrial",
    edge: rgb(0xf2c014),
    glow: rgb(0xff5a1f),
    flash: rgb(0xfffbe6),
    hatch_ground: rgb(0x23282d),
    ink: rgb(0xece6d2),
    ink_dim: rgb(0x9a9c7e),
    plate: rgb(0x3b4228),
    steel: rgb(0x3a4046),
    steel_light: rgb(0x737b83),
    steel_dark: rgb(0x16191c),
    hazard: rgb(0xf2c014),
    hazard_dark: rgb(0x15181a),
    rivet: rgb(0x8d959c),
};

/// The palettes a picker offers, in order.
pub const PALETTES: [Swatch; 2] = [EMBER, INDUSTRIAL];

/// The palette a key names.
#[must_use]
pub fn palette(key: &str) -> Option<Swatch> {
    PALETTES.into_iter().find(|p| p.key == key)
}

/// A look, its palette and the mono face its readouts use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Livery {
    pub look: Grain,
    pub palette: Swatch,
    pub font: &'static str,
}

// ------------------------------------------------------------------------------------------------ triangles

/// One triangle's corners.
pub type Triangle = [(f32, f32); 3];
/// One color's batch: the color and its triangles.
pub type Fill = (Rgba, Vec<Triangle>);

/// Triangles batched by color (colors rounded to 6 bits a channel, as the hex painter's), and round dots.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tris {
    pub fills: BTreeMap<u32, Fill>,
    pub dots: Vec<((f32, f32), f32, Rgba)>,
}

const STEPS: f32 = 63.0;

impl Tris {
    /// One triangle.
    pub fn tri(&mut self, color: Rgba, a: (f32, f32), b: (f32, f32), c: (f32, f32)) {
        let q = |v: f32| (v.clamp(0.0, 1.0) * STEPS).round();
        let (r, g, bl, al) = (q(color.r), q(color.g), q(color.b), q(color.a));
        if al <= 0.0 {
            return;
        }
        let key = ((r as u32) << 18) | ((g as u32) << 12) | ((bl as u32) << 6) | al as u32;
        let rounded = Rgba {
            r: r / STEPS,
            g: g / STEPS,
            b: bl / STEPS,
            a: al / STEPS,
        };
        self.fills
            .entry(key)
            .or_insert_with(|| (rounded, Vec::new()))
            .1
            .push([a, b, c]);
    }

    /// A convex polygon, as a fan.
    pub fn polygon(&mut self, color: Rgba, points: &[(f32, f32)]) {
        for i in 1..points.len().saturating_sub(1) {
            self.tri(color, points[0], points[i], points[i + 1]);
        }
    }

    /// A quad `a b c d` (in order around it).
    pub fn quad(
        &mut self,
        color: Rgba,
        a: (f32, f32),
        b: (f32, f32),
        c: (f32, f32),
        d: (f32, f32),
    ) {
        self.tri(color, a, b, c);
        self.tri(color, a, c, d);
    }

    /// An axis-aligned rectangle.
    pub fn rect(&mut self, color: Rgba, (x, y, w, h): (f32, f32, f32, f32)) {
        self.quad(color, (x, y), (x + w, y), (x + w, y + h), (x, y + h));
    }

    /// A round dot, as a ten-sided polygon in the batch (small marks need no quad of their own).
    pub fn dot(&mut self, color: Rgba, at: (f32, f32), radius: f32) {
        if color.a > 0.0 && radius > 0.0 {
            let pts: Vec<(f32, f32)> = (0..10)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / 10.0;
                    (at.0 + radius * a.cos(), at.1 + radius * a.sin())
                })
                .collect();
            self.polygon(color, &pts);
        }
    }

    /// How many triangles the fills hold.
    #[must_use]
    pub fn triangles(&self) -> usize {
        self.fills.values().map(|(_, t)| t.len()).sum()
    }

    /// How many draws [`paint_tris`] makes (a path per color and chunk, a quad per dot).
    #[must_use]
    pub fn draws(&self) -> usize {
        self.fills
            .values()
            .map(|(_, t)| t.len().div_ceil(CHUNK))
            .sum::<usize>()
            + self.dots.len()
    }
}

/// Triangles per GPUI path.
const CHUNK: usize = 8192;

/// Paints `tris` with the grid's origin at `origin` (window points).
pub fn paint_tris(tris: &Tris, origin: (f32, f32), window: &mut Window) {
    let (ox, oy) = origin;
    let at = |(x, y): (f32, f32)| point(px(ox + x), px(oy + y));
    let solid = (point(0.0, 1.0), point(0.0, 1.0), point(0.0, 1.0));
    for (color, triangles) in tris.fills.values() {
        for chunk in triangles.chunks(CHUNK) {
            let Some(first) = chunk.first() else {
                continue;
            };
            let mut path = Path::new(at(first[0]));
            for t in chunk {
                path.push_triangle((at(t[0]), at(t[1]), at(t[2])), solid);
            }
            window.paint_path(path, *color);
        }
    }
    for &((x, y), r, color) in &tris.dots {
        let b = Bounds::new(at((x - r, y - r)), size(px(2.0 * r), px(2.0 * r)));
        window.paint_quad(fill(b, color).corner_radii(px(r)));
    }
}

// ------------------------------------------------------------------------------------------------ cell geometry

/// The six corners of `hex` at `scale`.
fn corners(layout: &Layout, hex: Hex, scale: f32) -> [(f32, f32); 6] {
    layout.corners(hex, scale)
}

/// A hexagonal ring: the band between the corners at `scale` and the corners `width` points inside them.
pub fn ring(tris: &mut Tris, layout: &Layout, hex: Hex, scale: f32, width: f32, color: Rgba) {
    let outer = corners(layout, hex, scale);
    let inner_scale = (scale - width / layout.size.0.max(1.0)).max(0.0);
    let inner = corners(layout, hex, inner_scale);
    for i in 0..6 {
        let j = (i + 1) % 6;
        tris.quad(color, outer[i], outer[j], inner[j], inner[i]);
    }
}

/// A piece of the ring from perimeter fraction `from` to `to` (0..1 from corner `start`, wrapping): a glint.
#[allow(clippy::too_many_arguments)]
pub fn arc(
    tris: &mut Tris,
    layout: &Layout,
    hex: Hex,
    start: usize,
    from: f32,
    to: f32,
    width: f32,
    color: Rgba,
) {
    if to <= from {
        return;
    }
    let outer = corners(layout, hex, 1.0);
    let inner = corners(layout, hex, (1.0 - width / layout.size.0.max(1.0)).max(0.0));
    let lerp =
        |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    for edge in 0..6 {
        let (e0, e1) = (edge as f32 / 6.0, (edge + 1) as f32 / 6.0);
        let (lo, hi) = (from.max(e0), to.min(e1));
        if hi <= lo {
            continue;
        }
        let (i, j) = ((start + edge) % 6, (start + edge + 1) % 6);
        let (t0, t1) = ((lo - e0) * 6.0, (hi - e0) * 6.0);
        tris.quad(
            color,
            lerp(outer[i], outer[j], t0),
            lerp(outer[i], outer[j], t1),
            lerp(inner[i], inner[j], t1),
            lerp(inner[i], inner[j], t0),
        );
    }
}

/// Clips a convex polygon to the half-plane `p · n >= c` (Sutherland-Hodgman, one edge).
fn clip(points: &[(f32, f32)], n: (f32, f32), c: f32) -> Vec<(f32, f32)> {
    let side = |p: (f32, f32)| p.0 * n.0 + p.1 * n.1 - c;
    let mut out = Vec::with_capacity(points.len() + 2);
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        let (sa, sb) = (side(a), side(b));
        if sa >= 0.0 {
            out.push(a);
        }
        if (sa >= 0.0) != (sb >= 0.0) {
            let t = sa / (sa - sb);
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }
    out
}

/// Diagonal stripes inside `hex` (45 degrees), `spacing` apart and `width` wide, slid by `shift` (0..1 of a spacing).
pub fn hatch(
    tris: &mut Tris,
    layout: &Layout,
    hex: Hex,
    spacing: f32,
    width: f32,
    shift: f32,
    color: Rgba,
) {
    let shape = corners(layout, hex, 0.97);
    let (cx, cy) = layout.center(hex);
    let n = (
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    );
    let mid = cx * n.0 + cy * n.1;
    let reach = layout.size.0.max(layout.size.1);
    let first = ((mid - reach) / spacing).floor() as i32;
    let last = ((mid + reach) / spacing).ceil() as i32;
    for k in first..=last {
        let a = (k as f32 + shift) * spacing;
        let band = clip(&clip(&shape, n, a), (-n.0, -n.1), -(a + width));
        if band.len() >= 3 {
            tris.polygon(color, &band);
        }
    }
}

/// Seven tiny hexagons inside `hex` (the center and six around it): the nanolattice's micro-structure.
pub fn nanolattice(tris: &mut Tris, layout: &Layout, hex: Hex, color: Rgba) {
    let (cx, cy) = layout.center(hex);
    let s = layout.size.0 * 0.085;
    let mut spots = vec![(cx, cy)];
    for i in 0..6 {
        let a = std::f32::consts::TAU * i as f32 / 6.0;
        let r = layout.size.0 * 0.45;
        spots.push((cx + r * a.cos(), cy + r * a.sin()));
    }
    for (x, y) in spots {
        let pts: Vec<(f32, f32)> = (0..6)
            .map(|i| {
                let a = std::f32::consts::TAU * (i as f32 + 0.5) / 6.0;
                (x + s * a.cos(), y + s * a.sin())
            })
            .collect();
        tris.polygon(color, &pts);
    }
}

/// A rivet head as a small hexagon (in the triangle batch, so a hundred rivets are no extra draws).
pub fn stud(tris: &mut Tris, (x, y): (f32, f32), r: f32, color: Rgba) {
    let pts: Vec<(f32, f32)> = (0..6)
        .map(|i| {
            let a = std::f32::consts::TAU * (i as f32 + 0.5) / 6.0;
            (x + r * a.cos(), y + r * a.sin())
        })
        .collect();
    tris.polygon(color, &pts);
}

// ------------------------------------------------------------------------------------------------ the boundary

/// The boundary cells' marks for `frame` in `style`'s look (pure).
#[must_use]
pub fn boundary(frame: &CellCover, layout: &Layout, style: &Livery) -> Tris {
    let mut tris = Tris::default();
    if frame.mode != Rendition::Cells {
        return tris;
    }
    let p = &style.palette;
    // Colors and opacities move in quarter steps (shapes stay continuous): every distinct color is one GPUI path the
    // size of the pane to rasterize, so a busy frame's color count, not its triangle count, is what the GPU pays for.
    let q = |t: f32| (t.clamp(0.0, 1.0) * 4.0).round() / 4.0;
    for b in &frame.boundary {
        match (style.look, b.stage) {
            (Grain::Plain, Stage::Lattice(t)) => {
                let k = q(t) * 0.5;
                tris.polygon(
                    hex::ramp(&[p.edge, p.glow], k),
                    &corners(layout, b.hex, hex::ease_out(k) * 1.04),
                );
            }
            (Grain::Plain, Stage::Hatch(t)) => {
                let k = 0.5 + q(t) * 0.5;
                tris.polygon(
                    hex::ramp(&[p.edge, p.glow], k),
                    &corners(layout, b.hex, hex::ease_out(k) * 1.04),
                );
            }
            (Grain::Plain, Stage::Lock(t)) => {
                tris.polygon(alpha(p.glow, 1.0 - q(t)), &corners(layout, b.hex, 1.04));
            }
            (Grain::Grit, Stage::Lattice(t)) => {
                // The outline lights, a glow outside it, a glint racing along the edges, the nanolattice inside.
                ring(
                    &mut tris,
                    layout,
                    b.hex,
                    1.06,
                    3.0,
                    alpha(p.glow, 0.22 * (1.0 - 0.5 * q(t))),
                );
                ring(
                    &mut tris,
                    layout,
                    b.hex,
                    0.97,
                    1.1,
                    mix(p.steel_light, p.edge, q(hex::ease_out(t))),
                );
                let head = hex::ease_out(t) * 1.18;
                let start = (b.hash % 6) as usize;
                arc(
                    &mut tris,
                    layout,
                    b.hex,
                    start,
                    (head - 0.18).max(0.0),
                    head.min(1.0),
                    1.8,
                    alpha(p.flash, 0.95),
                );
                nanolattice(&mut tris, layout, b.hex, alpha(p.edge, 0.55 * q(t)));
            }
            (Grain::Grit, Stage::Hatch(t)) => {
                tris.polygon(alpha(p.hatch_ground, 0.94), &corners(layout, b.hex, 0.98));
                let spacing = layout.size.0 * 0.42;
                hatch(
                    &mut tris,
                    layout,
                    b.hex,
                    spacing,
                    spacing * 0.28,
                    t,
                    alpha(p.edge, 0.72),
                );
                ring(&mut tris, layout, b.hex, 0.98, 1.0, alpha(p.edge, 0.8));
                nanolattice(
                    &mut tris,
                    layout,
                    b.hex,
                    alpha(p.flash, 0.35 * (1.0 - q(t))),
                );
            }
            (Grain::Grit, Stage::Lock(t)) => {
                let fade = q((1.0 - t).powf(1.5));
                ring(
                    &mut tris,
                    layout,
                    b.hex,
                    0.98,
                    1.6,
                    alpha(mix(p.flash, p.edge, q(t)), fade),
                );
                let c = corners(layout, b.hex, 0.84);
                let first = (b.hash % 2) as usize;
                for i in [first, first + 2, first + 4] {
                    stud(&mut tris, c[i], 1.7, alpha(p.steel_dark, fade));
                    stud(
                        &mut tris,
                        (c[i].0 - 0.4, c[i].1 - 0.4),
                        0.9,
                        alpha(p.rivet, fade),
                    );
                }
            }
            (_, Stage::Out | Stage::In) => {}
        }
    }
    tris
}

// ------------------------------------------------------------------------------------------------ the overlay

/// Words on the overlay: top-left at `at`, in `color`; `stencil` cuts each letter with a bridge of that color.
#[derive(Clone, Debug, PartialEq)]
pub struct Caption {
    pub at: (f32, f32),
    pub text: String,
    pub size: f32,
    pub color: Rgba,
    pub stencil: Option<Rgba>,
}

/// The look's overlay for one frame: geometry and words.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overlay {
    pub tris: Tris,
    pub readouts: Vec<Caption>,
}

/// The bezel's width, points.
pub const BEZEL: f32 = 12.0;

/// The overlay of `frame` on a `w` x `h` pane in `style` (empty for the plain look). `plate` is the serial plate's
/// text; the overlay adds the progress.
#[must_use]
pub fn overlay(
    frame: &CellCover,
    layout: &Layout,
    (w, h): (f32, f32),
    style: &Livery,
    plate: &str,
) -> Overlay {
    let mut o = Overlay::default();
    if style.look != Grain::Grit || w < 4.0 * BEZEL || h < 4.0 * BEZEL {
        return o;
    }
    let p = &style.palette;
    bezel(&mut o.tris, layout, (w, h), p);
    for (cx, cy, sx, sy) in [
        (BEZEL + 16.0, BEZEL + 16.0, 1.0, 1.0),
        (w - BEZEL - 16.0, BEZEL + 16.0, -1.0, 1.0),
        (BEZEL + 16.0, h - BEZEL - 16.0, 1.0, -1.0),
        (w - BEZEL - 16.0, h - BEZEL - 16.0, -1.0, -1.0),
    ] {
        crosshair(&mut o.tris, (cx, cy), (sx, sy), alpha(p.ink_dim, 0.85));
    }
    ladder(&mut o.tris, (w, h), frame.progress, p);
    if frame.moving {
        // On only while a move runs, eased in and out over the clock's first and last tenth.
        let a = (frame.clock / 0.1)
            .min((1.0 - frame.clock) / 0.1)
            .clamp(0.0, 1.0);
        let a = if frame.clock <= 0.0 || frame.clock >= 1.0 {
            1.0
        } else {
            a
        };
        chevrons(&mut o.tris, (w / 2.0 - 64.0, 2.0, 128.0, BEZEL - 4.0), p, a);
    }
    let pct = (frame.progress * 100.0).round() as u32;
    if let (Some(f), true) = (frame.front, frame.moving) {
        front_readout(&mut o, layout, f, (w, h), frame, p, pct);
    }
    let state = if frame.moving {
        format!("{} {pct:03}%", frame.direction.key().to_uppercase())
    } else if frame.progress >= 1.0 {
        "LOCKED".to_string()
    } else {
        "STANDBY".to_string()
    };
    let text = format!("{plate}  ·  {state}");
    let size = 11.0;
    let width = text.chars().count() as f32 * size * 0.62 + 20.0;
    let (x, y) = (BEZEL + 34.0, h - BEZEL - 30.0);
    o.tris
        .rect(p.steel_dark, (x - 1.0, y - 1.0, width + 2.0, 22.0));
    o.tris.rect(p.plate, (x, y, width, 20.0));
    o.tris.dot(p.rivet, (x + 5.0, y + 10.0), 1.6);
    o.tris.dot(p.rivet, (x + width - 5.0, y + 10.0), 1.6);
    o.readouts.push(Caption {
        at: (x + 12.0, y + 3.0),
        text,
        size,
        color: p.ink,
        stencil: Some(p.plate),
    });
    o
}

/// The stamped-steel bezel: four bands with brushed hairlines, bevels, chamfered corners and rivets on the lattice.
fn bezel(tris: &mut Tris, layout: &Layout, (w, h): (f32, f32), p: &Swatch) {
    let b = BEZEL;
    for band in [
        (0.0, 0.0, w, b),
        (0.0, h - b, w, b),
        (0.0, b, b, h - 2.0 * b),
        (w - b, b, b, h - 2.0 * b),
    ] {
        tris.rect(p.steel, band);
    }
    // Brushed: hairlines along each band, each a hashed shade between the bevels (the grain runs with the stamping).
    for i in 0..(b as i32) {
        let y = i as f32 + 0.25;
        let shade = |seed: u32| {
            let h = vulpine_gpui_surface::hex::reveal::hash(Hex::new(i, 0), seed);
            alpha(
                mix(
                    p.steel_dark,
                    p.steel_light,
                    0.35 + 0.3 * ((h & 0xff) as f32 / 255.0),
                ),
                0.55,
            )
        };
        tris.rect(shade(1), (0.0, y, w, 0.5));
        tris.rect(shade(2), (0.0, h - b + y, w, 0.5));
        tris.rect(shade(3), (y, b, 0.5, h - 2.0 * b));
        tris.rect(shade(4), (w - b + y, b, 0.5, h - 2.0 * b));
    }
    // Bevels: light along the inner edge, dark along the outer one.
    tris.rect(p.steel_light, (b - 1.0, b - 1.0, w - 2.0 * b + 2.0, 1.0));
    tris.rect(p.steel_light, (b - 1.0, b - 1.0, 1.0, h - 2.0 * b + 2.0));
    tris.rect(p.steel_dark, (b - 1.0, h - b, w - 2.0 * b + 2.0, 1.0));
    tris.rect(p.steel_dark, (w - b, b - 1.0, 1.0, h - 2.0 * b + 2.0));
    tris.rect(p.steel_dark, (0.0, 0.0, w, 1.0));
    tris.rect(p.steel_dark, (0.0, h - 1.0, w, 1.0));
    tris.rect(p.steel_dark, (0.0, 0.0, 1.0, h));
    tris.rect(p.steel_dark, (w - 1.0, 0.0, 1.0, h));
    // Chamfers: the stamped plate's cut corners.
    let c = b * 1.6;
    tris.tri(p.steel_dark, (0.0, 0.0), (c, 0.0), (0.0, c));
    tris.tri(p.steel_dark, (w, 0.0), (w - c, 0.0), (w, c));
    tris.tri(p.steel_dark, (0.0, h), (c, h), (0.0, h - c));
    tris.tri(p.steel_dark, (w, h), (w - c, h), (w, h - c));
    // Rivets where every fourth column of the lattice meets the top and bottom bands, every fourth row the sides.
    let (cw, rh) = layout.pitch();
    let mut rivet = |at: (f32, f32)| {
        tris.dot(p.steel_dark, at, 2.3);
        tris.dot(p.rivet, (at.0 - 0.5, at.1 - 0.5), 1.3);
    };
    let mut x = layout.origin.0.rem_euclid(cw * 4.0);
    while x < w {
        if x > 2.0 * b && x < w - 2.0 * b {
            rivet((x, b / 2.0));
            rivet((x, h - b / 2.0));
        }
        x += cw * 4.0;
    }
    let mut y = layout.origin.1.rem_euclid(rh * 4.0);
    while y < h {
        if y > 2.0 * b && y < h - 2.0 * b {
            rivet((b / 2.0, y));
            rivet((w - b / 2.0, y));
        }
        y += rh * 4.0;
    }
}

/// A registration mark: a cross with a ring, arms reaching into the pane (`dir` points inward).
fn crosshair(tris: &mut Tris, (x, y): (f32, f32), dir: (f32, f32), color: Rgba) {
    let arm = 10.0;
    tris.rect(color, (x - arm, y - 0.5, 2.0 * arm, 1.0));
    tris.rect(color, (x - 0.5, y - arm, 1.0, 2.0 * arm));
    let ring: Vec<(f32, f32)> = (0..=16)
        .map(|i| std::f32::consts::TAU * i as f32 / 16.0)
        .map(|a| (a.cos(), a.sin()))
        .collect();
    for pair in ring.windows(2) {
        let (r0, r1) = (4.5, 5.5);
        tris.quad(
            color,
            (x + r0 * pair[0].0, y + r0 * pair[0].1),
            (x + r0 * pair[1].0, y + r0 * pair[1].1),
            (x + r1 * pair[1].0, y + r1 * pair[1].1),
            (x + r1 * pair[0].0, y + r1 * pair[0].1),
        );
    }
    // A short corner bracket toward the pane.
    tris.rect(
        color,
        (
            x + dir.0 * 8.0 - 0.5 + dir.0 * 0.5,
            y + dir.1 * 14.0 - 4.0 * (1.0 + dir.1).min(1.0),
            1.0,
            4.0,
        ),
    );
}

/// The tick ladder inside the left bezel: a tick every 5 %, longer every 25 %, and a caret at `progress`.
fn ladder(tris: &mut Tris, (_, h): (f32, f32), progress: f32, p: &Swatch) {
    let (top, bottom) = (BEZEL + 34.0, h - BEZEL - 44.0);
    if bottom <= top {
        return;
    }
    let x = BEZEL + 3.0;
    for i in 0..=20 {
        let y = top + (bottom - top) * i as f32 / 20.0;
        let len = if i % 5 == 0 { 9.0 } else { 4.5 };
        tris.rect(alpha(p.ink_dim, 0.8), (x, y - 0.5, len, 1.0));
    }
    let y = top + (bottom - top) * progress.clamp(0.0, 1.0);
    tris.tri(
        p.edge,
        (x + 11.0, y),
        (x + 17.0, y - 4.0),
        (x + 17.0, y + 4.0),
    );
    tris.rect(alpha(p.edge, 0.9), (x, y - 0.75, 11.0, 1.5));
}

/// Hazard chevrons in `(x, y, w, h)`: slanted stripes, light and dark, at opacity `a`.
fn chevrons(tris: &mut Tris, (x, y, w, h): (f32, f32, f32, f32), p: &Swatch, a: f32) {
    tris.rect(alpha(p.hazard_dark, a), (x, y, w, h));
    let step = h * 1.4;
    let mut k = 0.0;
    while k < w {
        let x0 = x + k;
        let x1 = (x0 + step * 0.5).min(x + w);
        let lean = h * 0.6;
        let pts = [
            (x0, y + h),
            ((x0 + lean).min(x + w), y),
            ((x1 + lean).min(x + w), y),
            (x1, y + h),
        ];
        tris.polygon(alpha(p.hazard, a), &pts);
        k += step;
    }
}

/// The front's reticle, leader and readout box: the cell's grid reference and how many cells have locked.
fn front_readout(
    o: &mut Overlay,
    layout: &Layout,
    f: Hex,
    (w, h): (f32, f32),
    frame: &CellCover,
    p: &Swatch,
    pct: u32,
) {
    let (cx, cy) = layout.center(f);
    let r = layout.size.0 * 1.15;
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let (x, y) = (cx + sx * r, cy + sy * r);
        o.tris
            .rect(p.edge, (x.min(x - sx * 5.0), y - 0.6, 5.0, 1.2));
        o.tris
            .rect(p.edge, (x - 0.6, y.min(y - sy * 5.0), 1.2, 5.0));
    }
    let lines = [
        format!("GRD Q{:+03} R{:+03}", f.q, f.r),
        format!(
            "LCK {:04}/{:04} {pct:03}",
            frame.incoming.len(),
            frame.total
        ),
    ];
    let (bw, bh) = (122.0, 32.0);
    // The box sits up and right of the cell, flipped to stay inside the bezel.
    let bx = if cx + r + 14.0 + bw < w - BEZEL - 6.0 {
        cx + r + 14.0
    } else {
        cx - r - 14.0 - bw
    };
    let by = if cy - r - 10.0 - bh > BEZEL + 6.0 {
        cy - r - 10.0 - bh
    } else {
        cy + r + 10.0
    };
    let by = by.clamp(BEZEL + 6.0, (h - BEZEL - 6.0 - bh).max(BEZEL + 6.0));
    let corner = (
        if bx > cx { bx } else { bx + bw },
        if by > cy { by } else { by + bh },
    );
    let (dx, dy) = (corner.0 - cx, corner.1 - cy);
    let len = dx.hypot(dy).max(1.0);
    let (nx, ny) = (-dy / len * 0.5, dx / len * 0.5);
    let start = (cx + dx / len * r, cy + dy / len * r);
    o.tris.quad(
        alpha(p.edge, 0.85),
        (start.0 + nx, start.1 + ny),
        (corner.0 + nx, corner.1 + ny),
        (corner.0 - nx, corner.1 - ny),
        (start.0 - nx, start.1 - ny),
    );
    o.tris.rect(alpha(p.plate, 0.88), (bx, by, bw, bh));
    o.tris.rect(p.edge, (bx, by, 2.0, bh));
    // Scanlines inside the box only (the one place they earn their keep: a readout that looks like a sensor feed).
    let mut y = by + 1.0;
    while y < by + bh {
        o.tris.rect(alpha(p.steel_dark, 0.35), (bx, y, bw, 1.0));
        y += 3.0;
    }
    for (i, line) in lines.into_iter().enumerate() {
        o.readouts.push(Caption {
            at: (bx + 8.0, by + 3.0 + i as f32 * 13.0),
            text: line,
            size: 10.0,
            color: if i == 0 { p.ink } else { p.edge },
            stencil: None,
        });
    }
}

/// Paints an overlay's geometry and its words (the stencil bridges after the words) at `origin`.
pub fn paint_overlay(
    o: &Overlay,
    style: &Livery,
    origin: (f32, f32),
    window: &mut Window,
    cx: &mut App,
) {
    paint_tris(&o.tris, origin, window);
    for r in &o.readouts {
        if r.text.is_empty() {
            continue;
        }
        let run = TextRun {
            len: r.text.len(),
            font: font(style.font),
            color: r.color.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window.text_system().shape_line(
            SharedString::from(r.text.clone()),
            px(r.size),
            &[run],
            None,
        );
        let at = point(px(origin.0 + r.at.0), px(origin.1 + r.at.1));
        let _ = line.paint(at, px(r.size * 1.3), TextAlign::Left, None, window, cx);
        if let Some(bridge) = r.stencil {
            let chars = r.text.chars().count().max(1);
            let advance = f32::from(line.width) / chars as f32;
            let mut cuts = Tris::default();
            for (i, ch) in r.text.chars().enumerate() {
                if ch.is_alphanumeric() {
                    let x = r.at.0 + (i as f32 + 0.5) * advance - 0.45;
                    cuts.rect(bridge, (x, r.at.1 + r.size * 0.3, 0.9, r.size * 0.9));
                }
            }
            paint_tris(&cuts, origin, window);
        }
    }
}

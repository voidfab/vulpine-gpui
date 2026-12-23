//! A dot switch (feature `dot-switch`): an on and off switch whose raised knob carries its state as a small glyph of
//! square dots (a sun, a moon: the host's two glyphs). A press slides the knob across while the glyph breaks into a
//! cloud of smaller dots and gathers as the other state's glyph, a rim light runs round the knob's edge from low on its
//! left to high on its right, and the track, the knob, the dots and the light all cross from the off inks to the on
//! inks (vulpine-gpui-motion's `dot_flip`).
//!
//! - [`dot_switch`]: `Role::Switch` named by the host, "on" or "off" its value; a press hands the host the state it asks
//!   for ([`DotSwitch::on_toggle`]); the host owns the state and hands it back next draw.
//! - **The first draw is not a flip**: a switch that opens is drawn at rest in its state.
//! - **0 frames at rest.** A frame asks the next only while a flip is on its way; never while a gate or a capture holds
//!   the clock (`crate::presence::hold_clock`), which steps it itself.
//! - **Reduce Motion** (`presence::lands_at_once`): a flip lands at once; nothing is asked.
//! - **Colors.** [`SwitchInk`]: none of a host's types; [`SwitchInk::dusk`] is a light day and a dark night.
//! - [`sun`] and [`moon`]: two glyphs of our own drawing, for a gallery or a first use.
//! - **Two sizes** ([`SwitchSize`]): [`SwitchSize::REGULAR`], 104 by 56, for a switch that stands alone (a sample, a
//!   gallery); [`SwitchSize::COMPACT`] ([`DotSwitch::compact`]), 42 by 22, the height of a plain settings switch, so a
//!   row of settings keeps its rhythm. The compact knob's glyph fills more of it and its glow and shadow are smaller.

use std::rc::Rc;

use gpui::{
    canvas, point, px, size, App, Bounds, ElementId, IntoElement, ParentElement, PathBuilder,
    Pixels, RenderOnce, Rgba, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};
use vulpine_gpui_motion::dot_flip::{knob, poses, rim, DotFlip, DotGlyph};

use crate::a11y::{labeled, Name};
use crate::presence::{self, blend};

/// The regular switch's size, width and height, in points.
pub const TRACK: (f32, f32) = (104.0, 56.0);
/// The room between the track's edge and the knob, in points.
pub const KNOB_INSET: f32 = 5.0;
/// The knob's corner, in points.
pub const KNOB_CORNER: f32 = 14.0;
/// The glyph's side as a share of the knob's.
pub const GLYPH_SHARE: f32 = 0.6;
/// A dot's side as a share of its cell.
pub const DOT_FILL: f32 = 0.78;
/// The rim light's core, in points.
pub const RIM_W: f32 = 1.6;
/// The dots' scatter: the same flight every flip.
const SEED: u32 = 0x5eed;
/// How many pieces the rim light is drawn in (its ends fade).
const RIM_PIECES: usize = 40;

/// A switch's measures, in points: its track, the room round its knob, the knob's corner, how much of the knob its
/// glyph fills and how much of a cell a dot fills, the rim light's core, and how wide its glow and the knob's shadow
/// are as a share of the regular switch's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchSize {
    pub track: (f32, f32),
    pub knob_inset: f32,
    pub knob_corner: f32,
    pub glyph_share: f32,
    pub dot_fill: f32,
    pub rim_w: f32,
    pub glow: f32,
}

impl SwitchSize {
    /// A switch that stands alone: 104 by 56.
    pub const REGULAR: SwitchSize = SwitchSize {
        track: TRACK,
        knob_inset: KNOB_INSET,
        knob_corner: KNOB_CORNER,
        glyph_share: GLYPH_SHARE,
        dot_fill: DOT_FILL,
        rim_w: RIM_W,
        glow: 1.0,
    };

    /// A switch in a row of settings: 42 by 22, the plain settings switch's height (38 by 22), its glyph filling
    /// four fifths of an 18 pt knob so a dot's cell stays over 1.25 pt (two and a half device pixels at 2x).
    pub const COMPACT: SwitchSize = SwitchSize {
        track: (42.0, 22.0),
        knob_inset: 2.0,
        knob_corner: 6.0,
        glyph_share: 0.8,
        dot_fill: 0.86,
        rim_w: 1.0,
        glow: 0.4,
    };

    /// The knob's side, points.
    pub fn knob_side(&self) -> f32 {
        (self.track.1 - 2.0 * self.knob_inset).max(0.0)
    }

    /// A glyph cell's side for a glyph `cells` dots across, points.
    pub fn cell(&self, cells: usize) -> f32 {
        self.knob_side() * self.glyph_share / cells.max(1) as f32
    }
}

impl Default for SwitchSize {
    fn default() -> Self {
        SwitchSize::REGULAR
    }
}

/// The switch's colors, off and on: the track, the knob, the glyph's dots, the rim light, and a shade for the knob's
/// shadow and the track's edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SwitchInk {
    pub track_off: Rgba,
    pub track_on: Rgba,
    pub knob_off: Rgba,
    pub knob_on: Rgba,
    pub dots_off: Rgba,
    pub dots_on: Rgba,
    pub rim_off: Rgba,
    pub rim_on: Rgba,
    pub shade: Rgba,
}

const fn rgb(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

impl SwitchInk {
    /// Off a light day (a pale track, a white knob, dark dots, an amber light), on a dark night (a near-black track, a
    /// slate knob, pale dots, a periwinkle light).
    pub const fn dusk() -> SwitchInk {
        SwitchInk {
            track_off: rgb(0xe4e1db),
            track_on: rgb(0x111217),
            knob_off: rgb(0xf6f4ef),
            knob_on: rgb(0x2b2d36),
            dots_off: rgb(0x2a2724),
            dots_on: rgb(0xeef0ff),
            rim_off: rgb(0xffb52e),
            rim_on: rgb(0x8f98ff),
            shade: Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.28,
            },
        }
    }
}

impl Default for SwitchInk {
    fn default() -> Self {
        SwitchInk::dusk()
    }
}

/// A sun of square dots on an 11-cell grid (our own drawing).
pub const SUN: [&str; 11] = [
    ".....#.....",
    ".....#.....",
    "..#.....#..",
    "....###....",
    "...#####...",
    "##.#####.##",
    "...#####...",
    "....###....",
    "..#.....#..",
    ".....#.....",
    ".....#.....",
];

/// A crescent moon and a small star of square dots on an 11-cell grid (our own drawing).
pub const MOON: [&str; 11] = [
    "...........",
    "........#..",
    "...##..###.",
    "..###...#..",
    ".###.......",
    ".###.......",
    ".####......",
    "..#####....",
    "...#######.",
    "....#####..",
    "...........",
];

/// [`SUN`] as a glyph.
pub fn sun() -> DotGlyph {
    DotGlyph::from_rows(&SUN)
}

/// [`MOON`] as a glyph.
pub fn moon() -> DotGlyph {
    DotGlyph::from_rows(&MOON)
}

type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A dot switch; see the module.
#[derive(IntoElement)]
pub struct DotSwitch {
    id: SharedString,
    name: SharedString,
    on: bool,
    off_glyph: DotGlyph,
    on_glyph: DotGlyph,
    ink: SwitchInk,
    size: SwitchSize,
    on_toggle: Option<OnToggle>,
}

/// A switch `id` named `name` (what a reader hears), standing `on` or off, its knob wearing `off_glyph` while off and
/// `on_glyph` while on.
pub fn dot_switch(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    on: bool,
    off_glyph: DotGlyph,
    on_glyph: DotGlyph,
) -> DotSwitch {
    DotSwitch {
        id: id.into(),
        name: name.into(),
        on,
        off_glyph,
        on_glyph,
        ink: SwitchInk::dusk(),
        size: SwitchSize::REGULAR,
        on_toggle: None,
    }
}

impl DotSwitch {
    /// The switch's colors.
    pub fn ink(mut self, ink: SwitchInk) -> Self {
        self.ink = ink;
        self
    }

    /// The switch's measures ([`SwitchSize::REGULAR`] unless set).
    pub fn size(mut self, size: SwitchSize) -> Self {
        self.size = size;
        self
    }

    /// The compact switch for a row of settings ([`SwitchSize::COMPACT`]).
    pub fn compact(self) -> Self {
        self.size(SwitchSize::COMPACT)
    }

    /// The measures it is drawn at.
    pub fn measures(&self) -> SwitchSize {
        self.size
    }

    /// What a press does: `f` is handed the state the person asks for (the other one).
    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
}

/// The knob's square at `travel` (0 off, 1 on) in a track of `bounds`, a switch of `measures`.
pub fn knob_bounds(bounds: Bounds<Pixels>, travel: f32, measures: SwitchSize) -> Bounds<Pixels> {
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let inset = measures.knob_inset;
    let side = (h - 2.0 * inset).max(0.0);
    let x = inset + travel.clamp(0.0, 1.0) * (w - 2.0 * inset - side).max(0.0);
    Bounds::new(
        point(bounds.origin.x + px(x), bounds.origin.y + px(inset)),
        size(px(side), px(side)),
    )
}

/// A point on the edge of a rounded square of half side `half` centered at `c`, toward `angle` (a squircle's edge: close
/// to the knob's rounded corners without a seam).
fn edge_point(c: (f32, f32), half: f32, angle: f32) -> (f32, f32) {
    let (dx, dy) = (angle.cos(), angle.sin());
    let n = 5.0_f32;
    let k = (dx.abs().powf(n) + dy.abs().powf(n)).powf(1.0 / n);
    (c.0 + half * dx / k, c.1 + half * dy / k)
}

fn with_alpha(ink: Rgba, a: f32) -> Rgba {
    Rgba {
        a: ink.a * a.clamp(0.0, 1.0),
        ..ink
    }
}

fn paint_rim(
    window: &mut Window,
    knob: Bounds<Pixels>,
    progress: f32,
    ink: SwitchInk,
    measures: SwitchSize,
) {
    let light = rim(progress);
    let tone = blend(ink.rim_off, ink.rim_on, light.warmth);
    let side = f32::from(knob.size.width);
    let c = (
        f32::from(knob.origin.x) + side / 2.0,
        f32::from(knob.origin.y) + side / 2.0,
    );
    let half = side / 2.0 - measures.rim_w / 2.0;
    let start = light.centre - light.sweep / 2.0;
    let step = light.sweep / RIM_PIECES as f32;
    let glow = measures.glow;
    for (width, strength) in [(7.0 * glow, 0.12), (3.6 * glow, 0.3), (measures.rim_w, 1.0)] {
        for i in 0..RIM_PIECES {
            let u = (i as f32 + 0.5) / RIM_PIECES as f32;
            let fade = (std::f32::consts::PI * u).sin().powf(0.7);
            let a = edge_point(c, half, start + step * i as f32);
            let b = edge_point(c, half, start + step * (i + 1) as f32);
            let mut path = PathBuilder::stroke(px(width));
            path.move_to(point(px(a.0), px(a.1)));
            path.line_to(point(px(b.0), px(b.1)));
            if let Ok(path) = path.build() {
                window.paint_path(path, with_alpha(tone, strength * fade));
            }
        }
    }
}

/// The ink of one dot `turn` of the way from the off glyph to the on glyph (`DotPose::turn`): the off glyph's dots' ink
/// until it is half way, the on glyph's after, so a cloud midway is both glyphs' dots, each clear on the knob.
pub fn dot_ink(turn: f32, ink: &SwitchInk) -> Rgba {
    if turn < 0.5 {
        ink.dots_off
    } else {
        ink.dots_on
    }
}

fn paint_dots(
    window: &mut Window,
    knob: Bounds<Pixels>,
    progress: f32,
    glyphs: (&DotGlyph, &DotGlyph),
    ink: &SwitchInk,
    measures: SwitchSize,
) {
    let cells = glyphs.0.side().max(glyphs.1.side()).max(1) as f32;
    let side = f32::from(knob.size.width);
    let cell = side * measures.glyph_share / cells;
    let o = (
        f32::from(knob.origin.x) + (side - cell * cells) / 2.0,
        f32::from(knob.origin.y) + (side - cell * cells) / 2.0,
    );
    for p in poses(glyphs.0, glyphs.1, progress, SEED) {
        let d = cell * measures.dot_fill * p.size;
        let at = point(
            px(o.0 + p.x * cell - d / 2.0),
            px(o.1 + p.y * cell - d / 2.0),
        );
        window.paint_quad(
            gpui::fill(
                Bounds::new(at, size(px(d), px(d))),
                with_alpha(dot_ink(p.turn, ink), p.alpha),
            )
            .corner_radii(px(d * 0.2)),
        );
    }
}

/// The whole switch of `measures` at `progress` (0 off, 1 on) in `bounds`: the track, the knob's shadow and face, the
/// glyph, the rim.
pub fn paint_switch(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    progress: f32,
    glyphs: (&DotGlyph, &DotGlyph),
    ink: SwitchInk,
    measures: SwitchSize,
) {
    let warmth = rim(progress).warmth;
    let h = f32::from(bounds.size.height);
    window.paint_quad(
        gpui::fill(bounds, blend(ink.track_off, ink.track_on, warmth))
            .corner_radii(px(h / 2.0))
            .border_widths(px(1.0))
            .border_color(with_alpha(ink.shade, 0.5)),
    );
    let face = knob_bounds(bounds, knob(progress), measures);
    let corner = measures.knob_corner;
    // A soft shadow under the knob: two widening, fainter copies a little below it.
    let glow = measures.glow;
    for (grow, drop, a) in [
        (3.0 * glow, 3.0 * glow, 0.35),
        (1.0 * glow, 1.5 * glow, 0.6),
    ] {
        let shadow = Bounds::new(
            point(
                face.origin.x - px(grow),
                face.origin.y - px(grow) + px(drop),
            ),
            size(
                face.size.width + px(2.0 * grow),
                face.size.height + px(2.0 * grow),
            ),
        );
        window.paint_quad(
            gpui::fill(shadow, with_alpha(ink.shade, a)).corner_radii(px(corner + grow)),
        );
    }
    let knob_ink = blend(ink.knob_off, ink.knob_on, warmth);
    window.paint_quad(
        gpui::fill(face, knob_ink)
            .corner_radii(px(corner))
            .border_widths(px(1.0))
            .border_color(blend(knob_ink, rgb(0xffffff), 0.35)),
    );
    // The off glyph is the flip's start, so a flip off→on runs `poses(off, on, p)`.
    paint_dots(window, face, progress, glyphs, &ink, measures);
    paint_rim(window, face, progress, ink, measures);
}

impl RenderOnce for DotSwitch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = presence::clock_secs();
        let still = presence::lands_at_once(cx);
        let memory = window.use_keyed_state(
            ElementId::Name(format!("{}-flip", self.id).into()),
            cx,
            |_, _| DotFlip::default(),
        );
        let frame = memory.update(cx, |m, _| m.observe(self.on, now, still));
        if frame.moving && !still && !presence::clock_held() {
            presence::ask_frame(window);
        }
        let progress = frame.progress;
        let ink = self.ink;
        let measures = self.size;
        let glyphs = (self.off_glyph, self.on_glyph);
        let on = self.on;
        let toggle = self.on_toggle.clone();
        labeled(
            ElementId::Name(self.id.clone()),
            Role::Switch,
            Name::from(self.name.clone()),
        )
        .value(if on { "on" } else { "off" })
        .relative()
        .flex_none()
        .w(px(measures.track.0))
        .h(px(measures.track.1))
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            if let Some(f) = &toggle {
                f(!on, window, cx);
            }
        })
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window: &mut Window, _: &mut App| {
                    paint_switch(
                        window,
                        bounds,
                        progress,
                        (&glyphs.0, &glyphs.1),
                        ink,
                        measures,
                    );
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

#[cfg(test)]
#[path = "dot_switch_tests.rs"]
mod tests;

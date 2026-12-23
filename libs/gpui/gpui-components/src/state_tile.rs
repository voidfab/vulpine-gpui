//! A state tile (feature `state-tile`): a raised key whose face of dots says the state of something that works on its
//! own (an agent, a job, a build), in that state's own glowing ink, read at a glance from across a room. Eight states
//! (vulpine-gpui-motion's `state_face`): a resting prompt, working eyes that scan while a light runs round the edge, a
//! done face that squints happy as a sheen laps once and a few dots burst away, a ringed prompt whose cursor blinks
//! while it asks you, ready eyes, tidying eyes that blink happy once, leaving eyes that narrow, stuck crosses that shake.
//!
//! - [`state_tile`]: `Role::Image` named by the host, its value the state in a word; the host owns the state and hands
//!   it in each draw. **The first draw is not an entrance**: a tile that opens is drawn settled.
//! - [`tile_decor`]: the same tile as decoration (no node) on the host's own clock and young flag, for a row whose
//!   words already say the state (an Agents table).
//! - **Moves stop.** Entrances play once; a working or asking face loops only while its state is young
//!   (`state_face::YOUNG_SECS`), then holds still: 0 frames at rest, never asked while a gate or a capture holds the
//!   clock (`crate::presence::hold_clock`), which steps it itself.
//! - **Reduce Motion** (`presence::lands_at_once`): the settled pose at once; nothing is asked.
//! - **Colors.** [`StateInk`]: none of a host's types; [`StateInk::night`] is a dark key with eight state inks.
//! - [`paint_tile`]: the whole tile at one pose, for a host that draws it on its own canvas.

use gpui::{
    canvas, div, point, px, size, App, Bounds, Div, ElementId, IntoElement, ParentElement,
    PathBuilder, Pixels, RenderOnce, Rgba, Role, SharedString, Styled, Window,
};
use vulpine_gpui_motion::state_face::{
    cell_centre, cursor, glyph, looping, pose, settled, DotFace, FaceClock, FacePose, TileState,
    GRID,
};

use std::f32::consts::{FRAC_PI_2, PI};

use crate::a11y::{labeled, Name};
use crate::presence::{self, blend};

/// The regular tile's size, width and height, in points.
pub const TILE: (f32, f32) = (120.0, 92.0);
/// A small tile, for a row of a table: the face still reads at 1.4 pt a cell.
pub const SMALL_TILE: (f32, f32) = (40.0, 22.0);
/// A dot's side as a share of its cell.
pub const DOT_FILL: f32 = 0.72;
/// The room above and below the face, as a share of the tile's height.
pub const FACE_PAD: f32 = 0.14;
/// The room beside the face, as a share of the tile's height (a scan's eyes pass close to the edges).
pub const SIDE_PAD: f32 = 0.06;
/// The tile's corner, as a share of its height.
pub const CORNER: f32 = 0.22;
/// How far round the edge a light's tail reaches behind its head, as a share of the way round.
const TAIL: f32 = 0.24;
/// How many pieces a light is drawn in (its tail fades).
const LIGHT_PIECES: usize = 28;
/// The burst's dots.
const BURST_DOTS: usize = 10;

/// A tile's colors: its body, its edge and shadow, the white of a sheen, and each state's ink.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StateInk {
    pub body: Rgba,
    pub edge: Rgba,
    pub shade: Rgba,
    pub sheen: Rgba,
    pub rest: Rgba,
    pub working: Rgba,
    pub done: Rgba,
    pub asks: Rgba,
    pub ready: Rgba,
    pub tidying: Rgba,
    pub leaving: Rgba,
    pub stuck: Rgba,
}

const fn rgb(hex: u32) -> Rgba {
    Rgba {
        r: ((hex >> 16) & 0xff) as f32 / 255.0,
        g: ((hex >> 8) & 0xff) as f32 / 255.0,
        b: (hex & 0xff) as f32 / 255.0,
        a: 1.0,
    }
}

impl StateInk {
    /// A near-black key with a pale edge; gray rest, blue work, green done and asking, a softer green ready, violet
    /// tidying, red leaving, amber stuck.
    pub const fn night() -> StateInk {
        StateInk {
            body: rgb(0x1a1c22),
            edge: rgb(0x3a3d47),
            shade: Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.45,
            },
            sheen: rgb(0xffffff),
            rest: rgb(0x9a9eaa),
            working: rgb(0x5b8cff),
            done: rgb(0x5fe0a0),
            asks: rgb(0x5fe0a0),
            ready: rgb(0x58c98a),
            tidying: rgb(0xb68cff),
            leaving: rgb(0xff6b6b),
            stuck: rgb(0xffc857),
        }
    }

    /// The ink of `state`.
    pub fn of(&self, state: TileState) -> Rgba {
        match state {
            TileState::Rest => self.rest,
            TileState::Working => self.working,
            TileState::Done => self.done,
            TileState::AsksYou => self.asks,
            TileState::Ready => self.ready,
            TileState::Tidying => self.tidying,
            TileState::Leaving => self.leaving,
            TileState::Stuck => self.stuck,
        }
    }
}

impl Default for StateInk {
    fn default() -> Self {
        StateInk::night()
    }
}

fn with_alpha(ink: Rgba, a: f32) -> Rgba {
    Rgba {
        a: ink.a * a.clamp(0.0, 1.0),
        ..ink
    }
}

/// A face cell's side on a tile `w` by `h` points: the grid fits inside the tile's padding, odd rows' half cell
/// included.
pub fn face_cell(w: f32, h: f32) -> f32 {
    let pad = h * FACE_PAD;
    let across = (w - 2.0 * h * SIDE_PAD) / (GRID.0 as f32 + 0.5);
    let down = (h - 2.0 * pad) / GRID.1 as f32;
    across.min(down).max(0.0)
}

/// The face's lit cells at `pose`, as `(column, row)` after its shift (whole cells, a dot matrix steps) and its squint,
/// copies a scan wraps in included and cells off the grid left out.
pub fn lit_cells(pose: &FacePose) -> Vec<(i32, u8)> {
    let mut cells = glyph(pose.face);
    if pose.face == DotFace::Prompt && pose.cursor {
        cells.extend(cursor());
    }
    let shift = pose.shift.round() as i32;
    let span = vulpine_gpui_motion::state_face::scan_span().round() as i32;
    let wraps = if shift == 0 { 0 } else { 1 };
    let middle = (GRID.1 / 2) as f32;
    let reach = 3.0 * pose.squint + 0.01;
    let mut out = Vec::new();
    for copy in -wraps..=wraps {
        for &(c, r) in &cells {
            if (r as f32 - middle).abs() > reach {
                continue;
            }
            let col = c as i32 + shift + copy * span;
            if (0..GRID.0 as i32).contains(&col) {
                out.push((col, r));
            }
        }
    }
    out
}

/// A point a share `f` of the way round a rounded rectangle (`x`, `y`, `w`, `h`, corner `r`) clockwise from the top
/// edge's left end.
pub fn round_point(rect: (f32, f32, f32, f32), r: f32, f: f32) -> (f32, f32) {
    let (x, y, w, h) = rect;
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let (sw, sh) = (w - 2.0 * r, h - 2.0 * r);
    let arc = std::f32::consts::FRAC_PI_2 * r;
    let total = 2.0 * (sw + sh) + 4.0 * arc;
    let mut d = f.rem_euclid(1.0) * total;
    let corner = |cx: f32, cy: f32, from: f32, d: f32| {
        let a = from + d / r.max(1e-6);
        (cx + r * a.cos(), cy + r * a.sin())
    };
    if d < sw {
        return (x + r + d, y);
    }
    d -= sw;
    if d < arc {
        return corner(x + w - r, y + r, -FRAC_PI_2, d);
    }
    d -= arc;
    if d < sh {
        return (x + w, y + r + d);
    }
    d -= sh;
    if d < arc {
        return corner(x + w - r, y + h - r, 0.0, d);
    }
    d -= arc;
    if d < sw {
        return (x + w - r - d, y + h);
    }
    d -= sw;
    if d < arc {
        return corner(x + r, y + h - r, FRAC_PI_2, d);
    }
    d -= arc;
    if d < sh {
        return (x, y + h - r - d);
    }
    d -= sh;
    corner(x + r, y + r, PI, d.min(arc))
}

fn paint_light(
    window: &mut Window,
    rect: (f32, f32, f32, f32),
    r: f32,
    head: f32,
    tone: Rgba,
    core: f32,
) {
    for (width, strength) in [(core * 3.2, 0.18), (core, 1.0)] {
        for i in 0..LIGHT_PIECES {
            let u0 = i as f32 / LIGHT_PIECES as f32;
            let u1 = (i + 1) as f32 / LIGHT_PIECES as f32;
            // u runs from the tail (0) to the head (1); the light brightens toward its head.
            let a = round_point(rect, r, head - TAIL * (1.0 - u0));
            let b = round_point(rect, r, head - TAIL * (1.0 - u1));
            let mut path = PathBuilder::stroke(px(width));
            path.move_to(point(px(a.0), px(a.1)));
            path.line_to(point(px(b.0), px(b.1)));
            if let Ok(path) = path.build() {
                window.paint_path(path, with_alpha(tone, strength * u1 * u1));
            }
        }
    }
}

fn quad(window: &mut Window, b: (f32, f32, f32, f32), ink: Rgba, corner: f32) {
    window.paint_quad(
        gpui::fill(
            Bounds::new(point(px(b.0), px(b.1)), size(px(b.2), px(b.3))),
            ink,
        )
        .corner_radii(px(corner)),
    );
}

fn ring(window: &mut Window, b: (f32, f32, f32, f32), ink: Rgba, corner: f32, width: f32) {
    window.paint_quad(
        gpui::fill(
            Bounds::new(point(px(b.0), px(b.1)), size(px(b.2), px(b.3))),
            with_alpha(ink, 0.0),
        )
        .corner_radii(px(corner))
        .border_widths(px(width))
        .border_color(ink),
    );
}

fn grow(b: (f32, f32, f32, f32), by: f32) -> (f32, f32, f32, f32) {
    (b.0 - by, b.1 - by, b.2 + 2.0 * by, b.3 + 2.0 * by)
}

/// The whole tile of `state` at `pose` in `bounds`: its glow and shadow, its body, ring and edge, the face's unlit and
/// lit dots, then the edge light, the sheen and the burst.
pub fn paint_tile(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    state: TileState,
    pose: &FacePose,
    ink: &StateInk,
) {
    let rect = (
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    );
    let (w, h) = (rect.2, rect.3);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let s = h / TILE.1;
    let corner = h * CORNER;
    let tone = ink.of(state);
    let lit = state != TileState::Rest;
    // The state's glow round the key, then its shadow below it.
    if lit {
        quad(
            window,
            grow(rect, 5.0 * s),
            with_alpha(tone, 0.07),
            corner + 5.0 * s,
        );
        quad(
            window,
            grow(rect, 2.0 * s),
            with_alpha(tone, 0.12),
            corner + 2.0 * s,
        );
    }
    for (by, drop, a) in [(1.5 * s, 3.0 * s, 0.5), (0.0, 1.5 * s, 0.8)] {
        let b = grow(rect, by);
        quad(
            window,
            (b.0, b.1 + drop, b.2, b.3),
            with_alpha(ink.shade, a),
            corner + by,
        );
    }
    // The body, tinted by its state, its hairline edge and a light along its top.
    let tint = match state {
        TileState::Rest => 0.03,
        _ if state.ringed() => 0.22,
        _ => 0.10,
    };
    let body = blend(ink.body, tone, tint);
    window.paint_quad(
        gpui::fill(bounds, body)
            .corner_radii(px(corner))
            .border_widths(px(1.0))
            .border_color(blend(ink.edge, tone, if lit { 0.35 } else { 0.0 })),
    );
    quad(
        window,
        (rect.0 + corner, rect.1 + 1.0, w - 2.0 * corner, 1.0),
        with_alpha(rgb(0xffffff), 0.10),
        0.5,
    );
    if state.ringed() {
        // A thick ring on the key's own edge: it wants to be seen.
        let width = (5.0 * s).max(1.5);
        ring(window, rect, tone, corner, width);
    } else if lit && pose.runner.is_none() {
        // The state's light caught along the key's two sides.
        let side_h = (h - 2.0 * corner).max(0.0);
        for x in [rect.0 + 1.0, rect.0 + w - 1.0] {
            for (width, a) in [(6.0 * s, 0.10), (2.5 * s, 0.30)] {
                let left = if x < rect.0 + w / 2.0 { x } else { x - width };
                quad(
                    window,
                    (left, rect.1 + corner, width, side_h),
                    with_alpha(tone, a),
                    width / 2.0,
                );
            }
        }
    }
    // The face: every cell's dot faint, the lit ones in the state's ink over a soft glow.
    let cell = face_cell(w, h);
    let origin = (
        rect.0 + (w - cell * (GRID.0 as f32 + 0.5)) / 2.0,
        rect.1 + (h - cell * GRID.1 as f32) / 2.0,
    );
    let d = cell * DOT_FILL;
    let at = |c: f32, r: u8| {
        let (cx, cy) = cell_centre(0, r);
        (origin.0 + (cx + c) * cell, origin.1 + cy * cell)
    };
    let unlit = with_alpha(tone, if lit { 0.06 } else { 0.04 });
    for r in 0..GRID.1 as u8 {
        for c in 0..GRID.0 {
            let (x, y) = at(c as f32, r);
            quad(window, (x - d / 2.0, y - d / 2.0, d, d), unlit, d / 2.0);
        }
    }
    let cells = lit_cells(pose);
    let glow = d * 2.0;
    if lit {
        for &(c, r) in &cells {
            let (x, y) = at(c as f32, r);
            quad(
                window,
                (x - glow / 2.0, y - glow / 2.0, glow, glow),
                with_alpha(tone, 0.16),
                glow / 2.0,
            );
        }
    }
    let dot = if lit { tone } else { with_alpha(tone, 0.85) };
    for &(c, r) in &cells {
        let (x, y) = at(c as f32, r);
        quad(window, (x - d / 2.0, y - d / 2.0, d, d), dot, d / 2.0);
    }
    // The lights round the edge, just inside it.
    let inner = grow(rect, -1.0);
    let core = (3.0 * s).max(1.0);
    if let Some(head) = pose.runner {
        paint_light(window, inner, corner - 1.0, head, tone, core);
    }
    if let Some(head) = pose.sheen {
        paint_light(window, inner, corner - 1.0, head, ink.sheen, core);
    }
    // A burst of square dots from the face's middle, out and fading.
    if let Some(k) = pose.burst {
        let (cx, cy) = (rect.0 + w / 2.0, rect.1 + h / 2.0);
        let eased = 1.0 - (1.0 - k) * (1.0 - k);
        for i in 0..BURST_DOTS {
            let angle = i as f32 * 2.399_963 + 0.4;
            let reach = (0.32 + 0.12 * ((i * 7 % 5) as f32 / 4.0)) * w * eased;
            let side = d * 1.2 * (1.0 - 0.6 * k);
            let (x, y) = (cx + reach * angle.cos(), cy + 0.55 * reach * angle.sin());
            quad(
                window,
                (x - side / 2.0, y - side / 2.0, side, side),
                with_alpha(tone, 1.0 - k),
                side * 0.2,
            );
        }
    }
}

/// A state tile; see the module.
#[derive(IntoElement)]
pub struct StateTile {
    id: SharedString,
    name: SharedString,
    state: TileState,
    ink: StateInk,
    size: (f32, f32),
}

/// A tile `id` named `name` (what a reader hears), showing `state`.
pub fn state_tile(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    state: TileState,
) -> StateTile {
    StateTile {
        id: id.into(),
        name: name.into(),
        state,
        ink: StateInk::night(),
        size: TILE,
    }
}

impl StateTile {
    /// The tile's colors.
    pub fn ink(mut self, ink: StateInk) -> Self {
        self.ink = ink;
        self
    }

    /// The tile's size, width and height in points ([`TILE`] unless set).
    pub fn size(mut self, size: (f32, f32)) -> Self {
        self.size = size;
        self
    }
}

fn tile_canvas(state: TileState, pose: FacePose, ink: StateInk) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window: &mut Window, _: &mut App| {
            paint_tile(window, bounds, state, &pose, &ink);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl RenderOnce for StateTile {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = presence::clock_secs();
        let still = presence::lands_at_once(cx);
        let memory = window.use_keyed_state(
            ElementId::Name(format!("{}-face", self.id).into()),
            cx,
            |_, _| FaceClock::default(),
        );
        let age = memory.update(cx, |m, _| m.observe(self.state, now));
        let pose = pose(self.state, age, still);
        if pose.moving && !still && !presence::clock_held() {
            presence::ask_frame(window);
        }
        labeled(
            ElementId::Name(self.id.clone()),
            Role::Image,
            Name::from(self.name.clone()),
        )
        .value(self.state.word())
        .relative()
        .flex_none()
        .w(px(self.size.0))
        .h(px(self.size.1))
        .child(tile_canvas(self.state, pose, self.ink))
    }
}

/// The tile of `state` as decoration (no node), `size` points, on the host's clock: `t` seconds on it, `settled` when
/// the host's motion is reduced or the state is no longer young (the settled pose); otherwise the state's loop. No
/// entrance: a host that wants one keeps a [`FaceClock`] and draws [`paint_tile`] itself.
pub fn tile_decor(
    state: TileState,
    t: f64,
    settled_now: bool,
    size: (f32, f32),
    ink: StateInk,
) -> Div {
    let pose = if settled_now {
        settled(state)
    } else {
        looping(state, t)
    };
    div()
        .relative()
        .flex_none()
        .w(px(size.0))
        .h(px(size.1))
        .child(tile_canvas(state, pose, ink))
}

#[cfg(test)]
#[path = "state_tile_tests.rs"]
mod tests;

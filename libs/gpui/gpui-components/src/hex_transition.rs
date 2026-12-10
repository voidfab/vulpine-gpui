//! A two-layer honeycomb transition. The outgoing and the incoming pane are both live while a per-cell mask moves
//! between them; a reveal and a hide are the same machine run either way, reversible mid-flight, and any dispersion
//! order ([`vulpine_gpui_surface::hex_disperse`]) plugs in.
//!
//! The machine. [`Transition`] holds one clock in `0..=1` (0: only the outgoing pane, 1: only the incoming) and a
//! target. [`Transition::run`] points it at either end from wherever it is, so interrupting a reveal with a hide runs
//! the same cells back the way they came. The clock moves linearly in time; a named [`Ease`] shapes it; each cell then
//! takes its own share of the move by its delay ([`crate::hex::stagger`] with [`SPREAD`]). Under Reduce Motion the
//! same clock drives a plain crossfade of [`CROSSFADE_S`] instead of cells.
//!
//! A cell's states. A cell does not pop: its phase passes through [`Stage::Lattice`] (its outline lights over the
//! outgoing pane), [`Stage::Hatch`] (an opaque hatched "under construction" fill), [`Stage::Lock`] (the incoming pane
//! shows through, the cell's edge flashes as it locks) and [`Stage::In`] (quiet: just the incoming pane). Only the
//! cells in the first three stages (the boundary) carry any effect.
//!
//! The mask. GPUI's content masks are rectangles, so the incoming pane's content is drawn once per run of settled
//! cells in a row, clipped to that run's brick (the rows of a pointy honeycomb tile the plane as offset bricks). The
//! incoming ground is drawn as exact hexagons, and the boundary cells, drawn on top, cover the brick's corners where
//! they differ from the hexagon. [`Plan`] holds what does not change during a move (the cells in row order, the
//! delays, a hash per cell), so a frame is one pass over the cells.
//!
//! Library-shaped: no caller types. A layer is its ground color and a closure that paints its content (told the clip
//! it is under, so it can skip what lies outside, and an opacity for the crossfade). The look and its palette are
//! [`crate::hex_grit`]'s.

use gpui::{fill, point, px, size, App, Bounds, ContentMask, Pixels, Rgba, Window};

use vulpine_gpui_surface::hex_disperse::{self as disperse, Algorithm, Params};

use crate::hex;
use crate::hex_grit::{self, Livery, Tris};
use vulpine_gpui_surface::hex::{Hex, Layout, Orientation};

/// Which way a move runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    /// The incoming pane covers the outgoing one (the clock runs to 1).
    #[default]
    Reveal,
    /// The incoming pane withdraws and the outgoing one comes back (the clock runs to 0).
    Hide,
}

impl Direction {
    pub const ALL: [Direction; 2] = [Direction::Reveal, Direction::Hide];

    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Direction::Reveal => "reveal",
            Direction::Hide => "hide",
        }
    }

    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Direction::Reveal => "Reveal",
            Direction::Hide => "Hide",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Direction> {
        Direction::ALL.into_iter().find(|d| d.key() == key)
    }

    /// The other way.
    #[must_use]
    pub fn flip(self) -> Direction {
        match self {
            Direction::Reveal => Direction::Hide,
            Direction::Hide => Direction::Reveal,
        }
    }
}

/// A named easing for the transition's clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ease {
    /// Even speed.
    Linear,
    /// Quick start, long settle (cubic).
    OutCubic,
    /// Slow in and out (cubic): the default; the front gathers, runs and lands.
    #[default]
    InOutCubic,
    /// A hard start that brakes late (quartic): a mechanical shutter.
    OutQuart,
    /// Gentle in and out (sine).
    InOutSine,
}

impl Ease {
    pub const ALL: [Ease; 5] = [
        Ease::Linear,
        Ease::OutCubic,
        Ease::InOutCubic,
        Ease::OutQuart,
        Ease::InOutSine,
    ];

    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Ease::Linear => "linear",
            Ease::OutCubic => "out-cubic",
            Ease::InOutCubic => "in-out-cubic",
            Ease::OutQuart => "out-quart",
            Ease::InOutSine => "in-out-sine",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Ease> {
        Ease::ALL.into_iter().find(|e| e.key() == key)
    }

    /// The eased value at `t` (clamped to `0..=1`); 0 and 1 are fixed points.
    #[must_use]
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Linear => t,
            Ease::OutCubic => 1.0 - (1.0 - t).powi(3),
            Ease::InOutCubic => hex::ease_in_out(t),
            Ease::OutQuart => 1.0 - (1.0 - t).powi(4),
            Ease::InOutSine => 0.5 - 0.5 * (std::f32::consts::PI * t).cos(),
        }
    }
}

/// A full pane transition, seconds.
pub const DURATION_S: f32 = 0.8;
/// How much of the move the delays take up: each cell's own passage is the last quarter, 200 ms at [`DURATION_S`]. A
/// narrow passage keeps the boundary a band (about a quarter of the cells at the busiest frame) rather than the pane:
/// at 0.6 (the first cut) 40 % of the pane was hatched at once and the effect stopped being selective.
pub const SPREAD: f32 = 0.75;
/// The Reduce Motion crossfade, seconds.
pub const CROSSFADE_S: f32 = 0.12;
/// Where a cell's phase leaves the lattice stage (70 ms at the defaults: the outline lights and the glint runs) and the
/// hatch stage (50 ms); the lock flash takes the last 80 ms.
pub const LATTICE_END: f32 = 0.35;
pub const HATCH_END: f32 = 0.6;

/// The transition's state: a clock, its target, its speed and its easing. Time is the caller's ([`Transition::step`]
/// takes seconds), so a test or a capture drives it on a fixed clock and a window at rest asks for no frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    clock: f32,
    target: f32,
    duration: f32,
    ease: Ease,
    reduce_motion: bool,
}

impl Transition {
    /// At rest on the outgoing pane.
    #[must_use]
    pub fn new(duration: f32, ease: Ease, reduce_motion: bool) -> Transition {
        Transition {
            clock: 0.0,
            target: 0.0,
            duration: duration.clamp(0.05, 10.0),
            ease,
            reduce_motion,
        }
    }

    /// Runs toward `direction`'s end from wherever the clock is (a reveal interrupted by a hide runs back).
    pub fn run(&mut self, direction: Direction) {
        self.target = match direction {
            Direction::Reveal => 1.0,
            Direction::Hide => 0.0,
        };
    }

    /// Turns the move around mid-flight (or starts the other way from rest).
    pub fn reverse(&mut self) {
        self.run(self.direction().flip());
    }

    /// Sets the clock to `direction`'s end at once (a cut; a replay starts from here).
    pub fn jump(&mut self, direction: Direction) {
        self.run(direction);
        self.clock = self.target;
    }

    /// Advances the clock by `dt` seconds toward the target; true while it still moves.
    pub fn step(&mut self, dt: f32) -> bool {
        let span = if self.reduce_motion {
            CROSSFADE_S
        } else {
            self.duration
        };
        let delta = (dt.max(0.0) / span).min(1.0);
        if self.clock < self.target {
            self.clock = (self.clock + delta).min(self.target);
        } else if self.clock > self.target {
            self.clock = (self.clock - delta).max(self.target);
        }
        // Land on the target when within a hair, so float sums of frame steps never cost a stray extra frame.
        if (self.clock - self.target).abs() < 1e-4 {
            self.clock = self.target;
        }
        self.moving()
    }

    /// Whether the clock has not reached its target.
    #[must_use]
    pub fn moving(&self) -> bool {
        (self.clock - self.target).abs() > f32::EPSILON
    }

    /// Where the move is headed.
    #[must_use]
    pub fn direction(&self) -> Direction {
        if self.target >= 0.5 {
            Direction::Reveal
        } else {
            Direction::Hide
        }
    }

    /// The linear clock, `0..=1`.
    #[must_use]
    pub fn clock(&self) -> f32 {
        self.clock
    }

    /// The eased progress, `0..=1` (how far the incoming pane has come).
    #[must_use]
    pub fn progress(&self) -> f32 {
        self.ease.apply(self.clock)
    }

    #[must_use]
    pub fn ease(&self) -> Ease {
        self.ease
    }

    pub fn set_ease(&mut self, ease: Ease) {
        self.ease = ease;
    }

    #[must_use]
    pub fn duration(&self) -> f32 {
        self.duration
    }

    #[must_use]
    pub fn reduce_motion(&self) -> bool {
        self.reduce_motion
    }

    pub fn set_reduce_motion(&mut self, on: bool) {
        self.reduce_motion = on;
    }
}

/// Where one cell is in its passage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// Not started: the outgoing pane shows.
    Out,
    /// The outline lights over the outgoing pane (0 to 1 through the stage).
    Lattice(f32),
    /// An opaque hatched fill.
    Hatch(f32),
    /// The incoming pane shows; the edge flashes as the cell locks.
    Lock(f32),
    /// Done: the incoming pane, quiet.
    In,
}

impl Stage {
    /// The stage at a cell's `phase` (0 not started, 1 done).
    #[must_use]
    pub fn of(phase: f32) -> Stage {
        if phase <= 0.0 {
            Stage::Out
        } else if phase >= 1.0 {
            Stage::In
        } else if phase < LATTICE_END {
            Stage::Lattice(phase / LATTICE_END)
        } else if phase < HATCH_END {
            Stage::Hatch((phase - LATTICE_END) / (HATCH_END - LATTICE_END))
        } else {
            Stage::Lock((phase - HATCH_END) / (1.0 - HATCH_END))
        }
    }

    /// The cell's phase this stage stands for (0 not started, 1 done): [`Stage::of`] read back.
    #[must_use]
    pub fn phase(self) -> f32 {
        match self {
            Stage::Out => 0.0,
            Stage::Lattice(t) => t * LATTICE_END,
            Stage::Hatch(t) => LATTICE_END + t * (HATCH_END - LATTICE_END),
            Stage::Lock(t) => HATCH_END + t * (1.0 - HATCH_END),
            Stage::In => 1.0,
        }
    }

    /// Whether the incoming pane shows in this cell.
    #[must_use]
    pub fn shows_incoming(self) -> bool {
        matches!(self, Stage::Lock(_) | Stage::In)
    }

    /// Whether the cell is on the boundary (carries an effect).
    #[must_use]
    pub fn is_boundary(self) -> bool {
        matches!(self, Stage::Lattice(_) | Stage::Hatch(_) | Stage::Lock(_))
    }
}

/// A nanoswarm cell's shown stage: before it settles (phase 0.82), it flickers among the stages on a 14-step schedule
/// keyed by its hash, more often early; then it locks into its true stage. A function of the phase (not the wall
/// clock), so a reversed move flickers back through the same states.
#[must_use]
pub fn flicker(phase: f32, hash: u32) -> Stage {
    let truth = Stage::of(phase);
    if phase <= 0.0 || phase >= 0.82 {
        return truth;
    }
    let step = (phase * 14.0).floor() as u32;
    let h = vulpine_gpui_surface::hex::reveal::hash(Hex::new(step as i32, 0), hash);
    if ((h & 0xff) as f32 / 255.0) < 0.45 * (1.0 - phase / 0.82) {
        match (h >> 8) % 4 {
            0 => Stage::Out,
            1 => Stage::Lattice(0.8),
            2 => Stage::Hatch(((h >> 12) & 0xff) as f32 / 255.0),
            _ => Stage::Lock(0.2),
        }
    } else {
        truth
    }
}

/// One cell on the boundary this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boundary {
    pub hex: Hex,
    pub stage: Stage,
    /// A stable per-cell hash (the glint's start corner, the rivets).
    pub hash: u32,
}

/// How a frame is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rendition {
    /// Cells move between the layers.
    Cells,
    /// Reduce Motion: the incoming layer at this opacity over the outgoing one.
    Crossfade(f32),
}

/// One frame of a transition: which cells show the incoming pane, the bricks its content is clipped to, the boundary
/// cells with their stages, and a readout anchor on the front.
#[derive(Clone, Debug, PartialEq)]
pub struct CellCover {
    pub mode: Rendition,
    /// The eased progress, `0..=1`.
    pub progress: f32,
    /// The linear clock, `0..=1`.
    pub clock: f32,
    /// Where the move is headed and whether it still moves.
    pub direction: Direction,
    pub moving: bool,
    /// Cells showing the incoming pane (locking or in): its ground is drawn as these exact hexagons.
    pub incoming: Vec<Hex>,
    /// Bricks `(x, y, w, h)` in grid points, one per run of incoming cells in a row: its content's clips.
    pub runs: Vec<(f32, f32, f32, f32)>,
    /// Cells carrying an effect.
    pub boundary: Vec<Boundary>,
    /// Every cell.
    pub total: usize,
    /// A boundary cell for the front's readout (kept while it stays on the boundary).
    pub front: Option<Hex>,
}

impl CellCover {
    /// Whether every cell shows the incoming pane.
    #[must_use]
    pub fn all_in(&self) -> bool {
        match self.mode {
            Rendition::Cells => self.incoming.len() == self.total && self.boundary.is_empty(),
            Rendition::Crossfade(a) => a >= 1.0,
        }
    }

    /// Whether every cell shows the outgoing pane.
    #[must_use]
    pub fn all_out(&self) -> bool {
        match self.mode {
            Rendition::Cells => self.incoming.is_empty() && self.boundary.is_empty(),
            Rendition::Crossfade(a) => a <= 0.0,
        }
    }
}

/// What a move keeps: the cells in row order, their delays and hashes, the grid. Made once per transition (or when the
/// pane's size, the order or the ignition changes).
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    layout: Layout,
    cells: Vec<Hex>,
    delays: Vec<f32>,
    hashes: Vec<u32>,
    flicker: bool,
}

impl Plan {
    /// A plan for `cells` on `layout` moving in `delays`' order (one per cell; missing ones read 1). `flicker` turns
    /// on the nanoswarm's flicker.
    #[must_use]
    pub fn new(layout: Layout, cells: &[Hex], delays: &[f32], flicker: bool) -> Plan {
        let mut rows: Vec<(Hex, f32)> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| (*c, delays.get(i).copied().unwrap_or(1.0)))
            .collect();
        // Runs follow the straight lines of the grid: rows for pointy tops, columns for flat tops.
        match layout.orientation {
            Orientation::Pointy => rows.sort_by_key(|(c, _)| (c.r, c.q)),
            Orientation::Flat => rows.sort_by_key(|(c, _)| (c.q, c.r)),
        }
        let hashes = rows
            .iter()
            .map(|(c, _)| vulpine_gpui_surface::hex::reveal::hash(*c, 0x4858))
            .collect();
        Plan {
            layout,
            cells: rows.iter().map(|(c, _)| *c).collect(),
            delays: rows.iter().map(|(_, d)| *d).collect(),
            hashes,
            flicker,
        }
    }

    /// A plan for `algorithm` over every cell of a `w` x `h` pane on `layout`.
    #[must_use]
    pub fn for_pane(layout: Layout, w: f32, h: f32, algorithm: Algorithm, params: &Params) -> Plan {
        let cells = layout.covering((0.0, 0.0, w, h));
        let delays = disperse::order(algorithm, &cells, &layout, params);
        Plan::new(layout, &cells, &delays, algorithm.flickers())
    }

    #[must_use]
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The cells, in row order.
    #[must_use]
    pub fn cells(&self) -> &[Hex] {
        &self.cells
    }

    /// The delays, in the cells' order.
    #[must_use]
    pub fn delays(&self) -> &[f32] {
        &self.delays
    }

    /// A cell's phase at eased progress `progress` (a cell index past the plan reads as not started).
    #[must_use]
    pub fn phase(&self, i: usize, progress: f32) -> f32 {
        self.delays
            .get(i)
            .map_or(0.0, |d| hex::stagger(*d, progress, SPREAD))
    }

    /// The frame at `transition`'s clock; `keep_front` is the last frame's readout anchor.
    #[must_use]
    pub fn frame(&self, transition: &Transition, keep_front: Option<Hex>) -> CellCover {
        let progress = transition.progress();
        let mut frame = CellCover {
            mode: Rendition::Cells,
            progress,
            clock: transition.clock(),
            direction: transition.direction(),
            moving: transition.moving(),
            incoming: Vec::new(),
            runs: Vec::new(),
            boundary: Vec::new(),
            total: self.cells.len(),
            front: None,
        };
        if transition.reduce_motion() {
            frame.mode = Rendition::Crossfade(progress);
            return frame;
        }
        let (w, h) = brick(&self.layout);
        let mut run: Option<(Hex, Hex)> = None;
        let close = |run: &mut Option<(Hex, Hex)>, frame: &mut CellCover| {
            if let Some((a, b)) = run.take() {
                let (ax, ay) = self.layout.center(a);
                let (bx, by) = self.layout.center(b);
                let (x0, y0) = (ax.min(bx) - w / 2.0, ay.min(by) - h / 2.0);
                let (x1, y1) = (ax.max(bx) + w / 2.0, ay.max(by) + h / 2.0);
                frame.runs.push((x0, y0, x1 - x0, y1 - y0));
            }
        };
        for (i, &cell) in self.cells.iter().enumerate() {
            let phase = self.phase(i, progress);
            let stage = if self.flicker {
                flicker(phase, self.hashes[i])
            } else {
                Stage::of(phase)
            };
            if stage.is_boundary() {
                frame.boundary.push(Boundary {
                    hex: cell,
                    stage,
                    hash: self.hashes[i],
                });
            }
            if stage.shows_incoming() {
                frame.incoming.push(cell);
                run = match run {
                    Some((a, b)) if same_line(&self.layout, b, cell) => Some((a, cell)),
                    other => {
                        let mut other = other;
                        close(&mut other, &mut frame);
                        Some((cell, cell))
                    }
                };
            } else {
                close(&mut run, &mut frame);
            }
        }
        close(&mut run, &mut frame);
        frame.front = front(&frame.boundary, keep_front);
        frame
    }
}

/// A cell's brick: its row's share of the plane (pointy: the hexagon's width by the row pitch).
/// (Pointy: a row's pitch along it by the row spacing; flat: the same for a column. Either way the grid's pitch, and
/// the bricks of neighbouring lines interleave to tile the plane.)
fn brick(layout: &Layout) -> (f32, f32) {
    layout.pitch()
}

/// Whether `next` continues `last`'s run (the next cell along the same straight line of the grid).
fn same_line(layout: &Layout, last: Hex, next: Hex) -> bool {
    match layout.orientation {
        Orientation::Pointy => next.r == last.r && next.q == last.q + 1,
        Orientation::Flat => next.q == last.q && next.r == last.r + 1,
    }
}

/// The readout's anchor: the last one while it stays on the boundary, else the boundary cell nearest the boundary's
/// middle among those in the hatch stage (the front's body), else any boundary cell.
fn front(boundary: &[Boundary], keep: Option<Hex>) -> Option<Hex> {
    if let Some(k) = keep
        && boundary.iter().any(|b| b.hex == k)
    {
        return Some(k);
    }
    if boundary.is_empty() {
        return None;
    }
    let n = boundary.len() as f32;
    let (q, r) = boundary.iter().fold((0.0, 0.0), |(q, r), b| {
        (q + b.hex.q as f32 / n, r + b.hex.r as f32 / n)
    });
    let mid = vulpine_gpui_surface::hex::FracHex::new(f64::from(q), f64::from(r)).round();
    let hatched = boundary
        .iter()
        .filter(|b| matches!(b.stage, Stage::Hatch(_)));
    hatched
        .min_by_key(|b| b.hex.distance(mid))
        .or_else(|| boundary.iter().min_by_key(|b| b.hex.distance(mid)))
        .map(|b| b.hex)
}

/// A clip `(x, y, w, h)` in grid points.
pub type Clip = (f32, f32, f32, f32);
/// A layer's content painter: the clip it is drawn under (none: the whole pane), an opacity, the window.
pub type LayerPainter<'a> = dyn FnMut(Option<Clip>, f32, &mut Window, &mut App) + 'a;

/// A layer: its ground and a closure that paints its content. The closure is told the clip it is drawn under (grid
/// points relative to the canvas; none: the whole pane) so it can skip what lies outside, and an opacity (1 except in
/// a crossfade).
pub struct Layer<'a> {
    pub ground: Rgba,
    pub content: &'a mut LayerPainter<'a>,
}

/// What one paint cost: content-mask passes of the incoming layer, triangles and draws of the cell marks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    pub masks: usize,
    pub triangles: usize,
    pub draws: usize,
}

/// Paints `frame` into `bounds`: the layers, the boundary cells in `style`'s look, then the look's overlay (the bezel
/// and the readouts, if any); `plate` is the overlay's serial plate text. The grid's origin is the bounds' origin.
#[allow(clippy::too_many_arguments)]
fn paint_unclipped(
    frame: &CellCover,
    layout: &Layout,
    style: &Livery,
    plate: &str,
    bounds: Bounds<Pixels>,
    outgoing: Layer,
    incoming: Layer,
    window: &mut Window,
    cx: &mut App,
) -> Cost {
    let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let mut cost = Cost::default();
    let ground = |color: Rgba, window: &mut Window| window.paint_quad(fill(bounds, color));
    match frame.mode {
        Rendition::Crossfade(a) => {
            if a < 1.0 {
                ground(outgoing.ground, window);
                (outgoing.content)(None, 1.0, window, cx);
            }
            if a > 0.0 {
                ground(
                    Rgba {
                        a: incoming.ground.a * a,
                        ..incoming.ground
                    },
                    window,
                );
                (incoming.content)(None, a, window, cx);
            }
        }
        Rendition::Cells if frame.all_in() => {
            ground(incoming.ground, window);
            (incoming.content)(None, 1.0, window, cx);
        }
        Rendition::Cells => {
            ground(outgoing.ground, window);
            (outgoing.content)(None, 1.0, window, cx);
            if !frame.incoming.is_empty() {
                let mut tris = Tris::default();
                let seam = 1.0 + 0.6 / layout.size.0.max(1.0);
                for c in &frame.incoming {
                    tris.polygon(incoming.ground, &layout.corners(*c, seam));
                }
                cost.triangles += tris.triangles();
                cost.draws += tris.draws();
                hex_grit::paint_tris(&tris, origin, window);
                for &(x, y, rw, rh) in &frame.runs {
                    let clip = Bounds::new(
                        point(px(origin.0 + x), px(origin.1 + y)),
                        size(px(rw), px(rh)),
                    );
                    window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
                        (incoming.content)(Some((x, y, rw, rh)), 1.0, window, cx);
                    });
                    cost.masks += 1;
                }
            }
            let marks = hex_grit::boundary(frame, layout, style);
            cost.triangles += marks.triangles();
            cost.draws += marks.draws();
            hex_grit::paint_tris(&marks, origin, window);
        }
    }
    let overlay = hex_grit::overlay(frame, layout, (w, h), style, plate);
    cost.triangles += overlay.tris.triangles();
    cost.draws += overlay.tris.draws() + overlay.readouts.len();
    hex_grit::paint_overlay(&overlay, style, origin, window, cx);
    cost
}

/// Paints `frame` into `bounds`, clipped to them (the cells that cover a pane's edge stop at it): the layers, the
/// boundary cells in `style`'s look, then the look's overlay; `plate` is the overlay's serial plate text. The grid's
/// origin is the bounds' origin.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    frame: &CellCover,
    layout: &Layout,
    style: &Livery,
    plate: &str,
    bounds: Bounds<Pixels>,
    outgoing: Layer,
    incoming: Layer,
    window: &mut Window,
    cx: &mut App,
) -> Cost {
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        paint_unclipped(
            frame, layout, style, plate, bounds, outgoing, incoming, window, cx,
        )
    })
}

#[cfg(test)]
#[path = "hex_transition_tests.rs"]
mod tests;

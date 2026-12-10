//! Hand-overs between looks. When a window changes its look (Flat to Pixel, Fox to Slate, dark to light) the change can
//! be drawn five ways, each a choice the host offers: none at all ([`Kind::None`], the default: the new look is drawn
//! at once), a Feistel pixel dissolve ([`Kind::Dissolve`]), a stepped pixelize ([`Kind::Pixelize`]), a burst of TV
//! static ([`Kind::Static`]) and the hex dissolve ([`Kind::Hexagons`]). It also adds a sixth, the datamosh
//! ([`Kind::Mosh`]), for a host that holds its picture as a texture (a surface3d scene): this module is its clock and
//! its name, and `vulpine_gpui_looks::passes::mosh` draws it, so it is in [`Kind::WITH_PICTURE`] and not in
//! [`Kind::ALL`] (the cell covers a host without the texture offers). The host's own fade is not a
//! pick: its 180 ms rise is two thirds in place by the third frame and read as no transition at all; a key of
//! `fade` kept by an older build reads as none.
//!
//! How the covers draw: cells over the window, in the look's own ground. The cover grows over the outgoing look
//! until it hides it, the host swaps the look underneath at the middle, and the cover withdraws from the incoming
//! look. The cover is quads (the hexagons: triangles) on a canvas: the page beneath is never copied or read back,
//! so a hand-over costs its cells and nothing else (no offscreen pass, no second draw of the page).
//!
//! - the dissolve covers every cell exactly once, in an order that looks random and is complete: a cell's rank is a
//!   Feistel permutation of its index ([`feistel`]), and the cells whose rank lies in a band that sweeps the ranks
//!   are covered, so the first cell covered is the first one cleared;
//! - the pixelize is twelve steps ([`PIXELIZE_STEPS`]): the blocks double from one cell to eight and come back, each
//!   block a little lighter or darker than its neighbours, opaque only at the two middle steps. It is a mosaic
//!   veil: the blocks do not average the page (that needs the page as a texture, the effect renderer's job);
//! - the static redraws its grain [`STATIC_HZ`] times a second in four grey levels between the ground and the ink;
//! - the hexagons are [`crate::hex_cover`], the cover the gateway's setup window moves between its steps through
//!   (one implementation, two hosts): ground hexagons grown and withdrawn in the eikonal dispersion order, the
//!   boundary cells carrying the grit marks. The cover is whole for [`HEX_HOLD`] of the hand-over either side of
//!   the middle, so the swap underneath is never drawn uncovered.
//!
//! A page change runs the same covers, as a pass ([`Pass`]): a look change is [`Pass::Even`] (the cover grows in and
//! withdraws out, the same both ways), going forward is [`Pass::Forward`] and going back [`Pass::Backward`], the
//! forward pass run backwards in time. The hexagons' forward pass is the reveal (the front runs out from the ignition,
//! the cover arriving behind it and then leaving behind it); the backward pass is the hide (the same cells back the way
//! they came, the front closing on the ignition). The dissolve's order leans the same way (from the right edge back);
//! the pixelize and the static have no direction and run the same both ways.
//!
//! A directed hexagon pass ignites on the whole left edge ([`hex_cover::plan_from_left`]), so going forward the front
//! crosses the box from the left edge to the right one, coming in and going out, and going back (the forward pass run
//! backwards in time) from the right edge to the left. The ignition at the control pressed is gone: a page change has
//! no point. The grit marks' palette is the host's pick ([`Cover::set_marks`]; ember unless asked).
//!
//! The clock is [`Handover`], vulpine-gpui-motion's stepper under it: a frame is asked only while a hand-over runs, so
//! a window at rest draws 0 frames. Under Reduce Motion a change is already over when it is asked for: the new look is
//! drawn at rest at once, no cover, no frame. The first look a window shows is drawn at rest too.
//!
//! Library-shaped: a key's change in, the key to draw and a list of rectangles out. It knows no caller's types.
//! [`feistel`]'s mixer is the public-domain lowbias32; the technique references (a SWF player's pixel dissolve, a
//! compute-shader pixelize and static) were read for the idea only, none of their code is here.

use gpui::{canvas, fill, point, px, size, App, Bounds, IntoElement, Pixels, Rgba, Styled, Window};
use vulpine_gpui_motion::cellfx::{self, mix, Spread};
use vulpine_gpui_motion::{Easing, Stepper, Wake};

use crate::hex_cover;
use crate::hex_grit::{self, Tris};
use crate::hex_transition::{self, Direction, Ease};

/// How a look change is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// No hand-over: the new look is drawn at once. Nothing is drawn here and no frame is asked.
    #[default]
    None,
    /// Cells covered and cleared in a Feistel order: random to the eye, every cell exactly once.
    Dissolve,
    /// Blocks that double in size to the middle and halve back, in twelve steps.
    Pixelize,
    /// A burst of TV static that thickens to the middle and clears.
    Static,
    /// The hex dissolve: ground hexagons grown over the look left and withdrawn from the new one, grit marks on
    /// the boundary.
    Hexagons,
    /// The datamosh. The outgoing picture held still and the incoming one decoded onto it block by block
    /// (`vulpine_gpui_looks::mosh`'s rules), healing to the clean new look. It reads the picture, so only a host that
    /// holds it as a texture offers it ([`Kind::WITH_PICTURE`]); this module draws no cover for it.
    Mosh,
    /// Small hexagons in the look's ground, each stepping through a few tones as a ragged front grows out of the
    /// top-right corner (a page change: the left edge) and withdraws the same way ([`ToneCells`],
    /// `vulpine_gpui_motion::tone_sweep`). Unfinished work: a host offers it from [`Kind::LABS`].
    Halftone,
}

impl Kind {
    /// Every kind, in the order a picker shows them (none first: it is what a window does unasked).
    pub const ALL: [Kind; 5] = [
        Kind::None,
        Kind::Dissolve,
        Kind::Pixelize,
        Kind::Static,
        Kind::Hexagons,
    ];

    /// Every kind a host that holds its picture as a texture offers (a surface3d scene, `vulpine_gpui_looks::passes::mosh`):
    /// the cell covers, then the datamosh.
    pub const WITH_PICTURE: [Kind; 6] = [
        Kind::None,
        Kind::Dissolve,
        Kind::Pixelize,
        Kind::Static,
        Kind::Hexagons,
        Kind::Mosh,
    ];

    /// The kinds a host offers only as unfinished work, behind its own Labs switch (not in [`Kind::ALL`]): the
    /// halftone.
    pub const LABS: [Kind; 1] = [Kind::Halftone];

    /// The kind's name in words.
    pub fn word(self) -> &'static str {
        match self {
            Kind::None => "None",
            Kind::Dissolve => "Pixel dissolve",
            Kind::Pixelize => "Pixelize",
            Kind::Static => "TV static",
            Kind::Hexagons => "Hexagons",
            Kind::Mosh => "Datamosh",
            Kind::Halftone => "Halftone",
        }
    }

    /// The kind's key, for a remembered choice and a capture's name.
    pub fn key(self) -> &'static str {
        match self {
            Kind::None => "none",
            Kind::Dissolve => "dissolve",
            Kind::Pixelize => "pixelize",
            Kind::Static => "static",
            Kind::Hexagons => "hexagons",
            Kind::Mosh => "mosh",
            Kind::Halftone => "halftone",
        }
    }

    /// The kind a key names, if any (the Labs kinds too: a host decides whether it draws them).
    pub fn from_key(key: &str) -> Option<Kind> {
        Kind::WITH_PICTURE
            .into_iter()
            .chain(Kind::LABS)
            .find(|kind| kind.key() == key)
    }

    /// Whether the kind reads the picture (a host draws it over a texture of the page, `vulpine_gpui_looks::passes::mosh`,
    /// and this module draws no cover): the datamosh.
    pub fn reads_picture(self) -> bool {
        self == Kind::Mosh
    }

    /// The mosh this kind runs, at the block size a host picked from [`Kind::cells`] (none for the cell covers).
    pub fn mosh(self, block: f32) -> Option<vulpine_gpui_looks::mosh::Mosh> {
        (self == Kind::Mosh).then(|| vulpine_gpui_looks::mosh::Mosh {
            block: block.round().clamp(4.0, 64.0) as u32,
            ..vulpine_gpui_looks::mosh::Mosh::HANDOVER
        })
    }

    /// Whether this module draws the change: a cover over the window and a clock (not for none, which is no
    /// hand-over).
    pub fn covers(self) -> bool {
        self != Kind::None
    }

    /// How long the hand-over takes, in seconds (0 for none). The square cells are each under 400 ms; the hexagons take
    /// 800 ms, the cover's way in and its way out together; the halftone 900 ms (its front crosses the whole window
    /// twice).
    pub fn duration(self) -> f64 {
        match self {
            Kind::None => 0.0,
            Kind::Dissolve | Kind::Pixelize => 0.36,
            Kind::Static => 0.32,
            Kind::Hexagons => 0.8,
            Kind::Mosh => vulpine_gpui_looks::mosh::DURATION,
            Kind::Halftone => 0.9,
        }
    }

    /// The cell sizes this kind is offered in, px: the first is the one a host draws unless it picks the other.
    /// (A hexagon's size is center to corner: the first is the setup window's.)
    pub fn cells(self) -> [f32; 2] {
        match self {
            Kind::None => [0.0, 0.0],
            Kind::Dissolve => [8.0, 4.0],
            Kind::Pixelize => [8.0, 6.0],
            Kind::Static => [8.0, 5.0],
            Kind::Hexagons => [hex_cover::CELL, 14.0],
            // The mosh's block sizes: the hand-over's, and a finer one.
            Kind::Mosh => [16.0, 8.0],
            // The reference's small hexagons (center to corner), and a finer screen.
            Kind::Halftone => [9.0, 6.0],
        }
    }
}

/// Which way a hand-over runs: a look change has no direction; a page change goes forward or back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Pass {
    /// A look change: the cover grows and withdraws the same way either side of the middle.
    #[default]
    Even,
    /// Going forward: the cover's front runs away from the left edge, coming in and going out.
    Forward,
    /// Going back: the forward pass run backwards in time (the frame at `p` is the forward frame at `1 - p`).
    Backward,
}

impl Pass {
    pub const ALL: [Pass; 3] = [Pass::Even, Pass::Forward, Pass::Backward];

    /// The pass's key, for a capture's name and a trace.
    pub fn key(self) -> &'static str {
        match self {
            Pass::Even => "even",
            Pass::Forward => "forward",
            Pass::Backward => "backward",
        }
    }
}

/// The pixelize's steps over the whole hand-over (six up, six down).
pub const PIXELIZE_STEPS: u32 = 12;
/// How often the static redraws its grain, per second.
pub const STATIC_HZ: f64 = 30.0;
/// How long the hexagons' cover stays whole either side of the middle, as a share of the hand-over: 40 ms of its
/// 800, over two frames at 60 Hz, so the look is never swapped under a cover with a cell still open.
pub const HEX_HOLD: f32 = 0.05;

/// The hexagons at `progress`: how much of the window shows (1 at both ends, 0 for [`HEX_HOLD`] either side of
/// the middle, linear between) and which way the cover moves (it grows until the middle, then withdraws).
pub fn hexagons_step(progress: f32) -> (f32, Direction) {
    hexagons_shown(progress, Direction::Hide, Direction::Reveal)
}

/// The hexagons of `pass` at `progress`: the dispersion clock to ask the plan at, which
/// way it runs, and which cells the cover is ([`hex_cover::Covered`]). An even pass covers the cells the page does not
/// show yet both ways (the hide in, its reveal out); the forward pass is the reveal twice (the cover arrives on the
/// cells the front has passed, then leaves them in the same order); the backward pass is the hide twice, the forward
/// pass reversed. The cover draws only the even pass this way (a page change is [`page_hexagons`]); the directed
/// arms stay for a "today | new" film of the two sweeps.
pub fn hexagons_pass(progress: f32, pass: Pass) -> (f32, Direction, hex_cover::Covered) {
    use hex_cover::Covered::{Settled, Unsettled};
    let (shown, _) = hexagons_step(progress);
    let growing = progress.clamp(0.0, 1.0) < 0.5;
    match (pass, growing) {
        (Pass::Even, true) => (shown, Direction::Hide, Unsettled),
        (Pass::Even, false) => (shown, Direction::Reveal, Unsettled),
        (Pass::Forward, true) => (1.0 - shown, Direction::Reveal, Settled),
        (Pass::Forward, false) => (shown, Direction::Reveal, Unsettled),
        (Pass::Backward, true) => (shown, Direction::Hide, Unsettled),
        (Pass::Backward, false) => (1.0 - shown, Direction::Hide, Settled),
    }
}

fn hexagons_shown(progress: f32, growing: Direction, withdrawing: Direction) -> (f32, Direction) {
    let progress = progress.clamp(0.0, 1.0);
    let away = (2.0 * progress - 1.0).abs();
    let shown = ((away - 2.0 * HEX_HOLD) / (1.0 - 2.0 * HEX_HOLD)).clamp(0.0, 1.0);
    let direction = if progress < 0.5 { growing } else { withdrawing };
    (shown, direction)
}

const CLOCK: &str = "handover";

// Where `index` goes in a permutation of `0..n` picked by `seed`: the dissolve's Feistel order, every cell exactly
// once. It lives in vulpine-gpui-motion's cellfx
// (`vulpine_gpui_motion::cellfx::feistel`), where it is one of the orders a grid transition can take; this is that one
// implementation.
use vulpine_gpui_motion::cellfx::feistel;

/// One frame of a hand-over in flight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub kind: Kind,
    /// 0 (just changed) to 1 (at rest), linear in time; the look underneath swaps at 0.5.
    pub progress: f32,
    /// Which redraw of the static's grain this is ([`STATIC_HZ`] a second since the change).
    pub tick: u32,
    /// Which way it runs (a page change goes forward or back; a look change is even).
    pub pass: Pass,
}

impl Crossing {
    /// How much of the window the cover hides: 0 at both ends, 1 at the middle.
    pub fn cover(&self) -> f32 {
        1.0 - (2.0 * self.progress.clamp(0.0, 1.0) - 1.0).abs()
    }

    /// Whether the look underneath is still the outgoing one (before [`Kind::swap`]: the middle, or a hexagon page
    /// change's veil whole).
    pub fn outgoing(&self) -> bool {
        self.progress < self.kind.swap(self.pass)
    }
}

/// A look change's clock, keyed by the caller's look key.
#[derive(Clone, Debug)]
pub struct Handover<K> {
    kind: Kind,
    pass: Pass,
    shown: Option<K>,
    left: Option<K>,
    stepper: Stepper<&'static str>,
    started: f64,
    now: f64,
    /// How much faster than its own length a hand-over plays (1 unless the host asks, `Handover::set_speed`).
    speed: f64,
}

impl<K: PartialEq + Clone> Handover<K> {
    /// At rest, no look shown yet; `reduce_motion` is the user's setting.
    pub fn new(kind: Kind, reduce_motion: bool) -> Self {
        let mut stepper = Stepper::new(reduce_motion);
        stepper.set(CLOCK, 1.0);
        Handover {
            kind,
            pass: Pass::Even,
            shown: None,
            left: None,
            stepper,
            started: 0.0,
            now: 0.0,
            speed: 1.0,
        }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Another kind from the next change on; a hand-over in flight ends at once (the new look at rest).
    pub fn set_kind(&mut self, kind: Kind) {
        if kind != self.kind {
            self.kind = kind;
            self.stepper.set(CLOCK, 1.0);
        }
    }

    pub fn reduce_motion(&self) -> bool {
        self.stepper.reduce_motion()
    }

    /// Reduced motion on or off; turning it on ends a hand-over in flight (the new look at rest).
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.stepper.set_reduce_motion(on);
    }

    /// The look drawn this frame is `key`, at `now` (seconds): a change of key starts the hand-over (the first key is
    /// drawn at rest), the same key changes nothing. A change while the cover still grows only renames where it is
    /// going; a change while it withdraws turns it around from the coverage it has.
    pub fn show(&mut self, key: &K, now: f64) {
        self.show_as(key, Pass::Even, now);
    }

    /// [`Handover::show`], a change of key running as `pass` (a page change forward or back; a change that only renames
    /// where a growing cover goes keeps the pass it has). The clock is stepped to `now` first: a change after skipped
    /// frames is judged at its own time, not at the last frame drawn.
    pub fn show_as(&mut self, key: &K, pass: Pass, now: f64) {
        self.stepper.step(now);
        self.now = now;
        if self.shown.as_ref() == Some(key) {
            return;
        }
        let first = self.shown.is_none();
        let (moving, progress) = (self.moving(), self.progress());
        let swapped = self.kind.swap(self.pass);
        if moving && progress < swapped {
            self.shown = Some(key.clone());
            return;
        }
        self.left = self.shown.replace(key.clone());
        if first || !self.kind.covers() {
            return;
        }
        self.pass = pass;
        // Turned around while the cover withdraws: the new change starts at the cover it has (the share still
        // covered, on the new pass's way in; with both swaps at the middle this is `1 - progress`).
        let start = if moving {
            let covered = (1.0 - progress) / (1.0 - swapped).max(f32::EPSILON);
            f64::from(self.kind.swap(pass) * covered.clamp(0.0, 1.0))
        } else {
            0.0
        };
        let duration = self.kind.duration_of(pass) / self.speed;
        self.stepper.set(CLOCK, start);
        self.stepper
            .tween_to(CLOCK, 1.0, duration * (1.0 - start), Easing::Linear, now);
        self.started = now - duration * start;
        self.now = now;
    }

    /// The key shown now (the one a change is going to; none before the first [`Handover::show`]).
    pub fn shown(&self) -> Option<&K> {
        self.shown.as_ref()
    }

    /// Plays the picked kind once over the look shown, as a preview (a pick is seen when it is made). Nothing for none,
    /// under Reduce Motion or before a look is shown.
    pub fn replay(&mut self, now: f64) {
        if !self.kind.covers() || self.reduce_motion() || self.shown.is_none() {
            return;
        }
        self.left = self.shown.clone();
        self.pass = Pass::Even;
        self.stepper.set(CLOCK, 0.0);
        let length = self.kind.duration() / self.speed;
        self.stepper
            .tween_to(CLOCK, 1.0, length, Easing::Linear, now);
        self.started = now;
        self.now = now;
    }

    /// Advance to `now` and say what the host does next: [`Wake::Frame`] while the hand-over runs, [`Wake::Idle`] at
    /// rest.
    pub fn step(&mut self, now: f64) -> Wake {
        self.now = now;
        self.stepper.step(now);
        self.stepper.next_wake()
    }

    /// Whether a hand-over runs (a frame is wanted).
    pub fn moving(&self) -> bool {
        self.stepper.needs_frame()
    }

    /// How far along the hand-over is at the last step, 0 to 1 (1 at rest).
    pub fn progress(&self) -> f32 {
        self.stepper.value(CLOCK).unwrap_or(1.0).clamp(0.0, 1.0) as f32
    }

    /// The key whose look the host draws this frame: the one left while the cover still grows, the new one from
    /// the middle on and at rest. None before the first [`Handover::show`].
    pub fn drawn(&self) -> Option<&K> {
        if self.moving() && self.progress() < self.kind.swap(self.pass) {
            self.left.as_ref().or(self.shown.as_ref())
        } else {
            self.shown.as_ref()
        }
    }

    /// The frame to cover the window with (`None` at rest, under Reduce Motion and for none: nothing
    /// is drawn).
    pub fn frame(&self) -> Option<Crossing> {
        self.moving().then(|| Crossing {
            kind: self.kind,
            progress: self.progress(),
            tick: ((self.now - self.started).max(0.0) * STATIC_HZ) as u32,
            pass: self.pass,
        })
    }

    /// [`Handover::show`] and [`Handover::step`], then one frame asked of GPUI while the hand-over runs; the frame to
    /// cover the window with.
    pub fn drive(&mut self, key: &K, now: f64, window: &mut Window) -> Option<Crossing> {
        self.drive_as(key, Pass::Even, now, window)
    }

    /// [`Handover::drive`], a change of key running as `pass`.
    pub fn drive_as(
        &mut self,
        key: &K,
        pass: Pass,
        now: f64,
        window: &mut Window,
    ) -> Option<Crossing> {
        self.show_as(key, pass, now);
        if self.step(now) == Wake::Frame {
            window.request_animation_frame();
        }
        self.frame()
    }
}

/// The cover's colors: the ground of the look left, the ground of the look shown, and an ink (the static's bright
/// grain and the pixelize's shading are mixed from the ground toward it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverColors {
    pub from: Rgba,
    pub to: Rgba,
    pub ink: Rgba,
}

/// One rectangle of the cover, in px from the covered box's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: Rgba,
}

fn lerp(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// The cover's ground at `progress`: the outgoing look's until the middle, then a smooth step to the incoming look's
/// by 0.7 (while the cover still hides most of the window), so a dark to light change has no flash and a host
/// needs the incoming ground only once it draws the incoming look.
pub fn ground(palette: &CoverColors, progress: f32) -> Rgba {
    ground_from(palette, progress, 0.5, 0.2)
}

/// [`ground`] for a swap at `swap`, the step taking `span` of the hand-over.
fn ground_from(palette: &CoverColors, progress: f32, swap: f32, span: f32) -> Rgba {
    if progress >= swap + span {
        return palette.to;
    }
    let t = ((progress - swap) / span).clamp(0.0, 1.0);
    lerp(palette.from, palette.to, t * t * (3.0 - 2.0 * t))
}

/// A cover's grid over a box: square cells, centred on the box (the cells that overhang an edge are clipped by the
/// painter), and for the dissolve each cell's rank.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    kind: Kind,
    pass: Pass,
    cell: f32,
    cols: u32,
    rows: u32,
    origin: (f32, f32),
    ranks: Vec<u32>,
    /// The dissolve's order: [`DISSOLVE_ORDER`], the Feistel shuffle, unless the host picked a shape.
    order: Spread,
}

/// The dissolve's seed (any constant: the order is the same on every change, so a still of it is repeatable).
const SEED: u32 = 0x5f0c_0de5;

/// The order the dissolve covers its cells in unless the host picks another ([`Cover::set_order`]): the Feistel
/// shuffle, random to the eye, every cell exactly once.
pub const DISSOLVE_ORDER: Spread = Spread::Shuffle {
    seed: SEED,
    band: 0.0,
};

impl Plan {
    /// The grid for a `size` box in `cell` px cells (at least 2 px).
    pub fn new(kind: Kind, size: (f32, f32), cell: f32) -> Plan {
        Plan::for_pass(kind, Pass::Even, size, cell)
    }

    /// [`Plan::new`] for a hand-over running as `pass`: the dissolve's ranks lean from the left edge going
    /// forward (three parts the cell's column, two parts its Feistel place) and are that order reversed going back,
    /// so the backward frame at `p` is the forward frame at `1 - p`; even, they are the Feistel order itself.
    pub fn for_pass(kind: Kind, pass: Pass, size: (f32, f32), cell: f32) -> Plan {
        Plan::ordered(kind, pass, size, cell, DISSOLVE_ORDER)
    }

    /// [`Plan::for_pass`] with the dissolve's cells covered in `order`'s order (a radial, spiral or diamond dissolve;
    /// [`DISSOLVE_ORDER`] is the Feistel one): an even pass covers them in that order; a directed pass leans it from
    /// the left edge as it leans the Feistel order. The other kinds have no order.
    pub fn ordered(kind: Kind, pass: Pass, size: (f32, f32), cell: f32, order: Spread) -> Plan {
        let cell = cell.max(2.0).round();
        // The pixelize's largest block is eight cells: its grid is whole blocks, so every block size is centred.
        let unit = if kind == Kind::Pixelize { 8 } else { 1 };
        let whole = |v: f32| ((v.max(0.0) / cell).ceil().max(1.0) as u32).div_ceil(unit) * unit;
        let (cols, rows) = (whole(size.0), whole(size.1));
        let origin = (
            ((size.0 - cols as f32 * cell) / 2.0).floor(),
            ((size.1 - rows as f32 * cell) / 2.0).floor(),
        );
        let n = cols * rows;
        let ranks = match (kind, pass) {
            (Kind::Dissolve, Pass::Even) => order_ranks(&order, n, cols, rows),
            (Kind::Dissolve, _) => leaning(n, cols, pass, &order_ranks(&order, n, cols, rows)),
            _ => Vec::new(),
        };
        Plan {
            kind,
            pass,
            cell,
            cols,
            rows,
            origin,
            ranks,
            order,
        }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The dissolve's order.
    pub fn order(&self) -> Spread {
        self.order
    }

    pub fn pass(&self) -> Pass {
        self.pass
    }

    /// The grid's columns and rows.
    pub fn grid(&self) -> (u32, u32) {
        (self.cols, self.rows)
    }

    /// The cell's side, px.
    pub fn cell(&self) -> f32 {
        self.cell
    }

    /// Whether the dissolve covers cell `index` (row by row from the top-left) at `progress`.
    pub fn dissolved(&self, index: u32, progress: f32) -> bool {
        let n = self.cols * self.rows;
        let Some(rank) = self.ranks.get(index as usize) else {
            return false;
        };
        let r = (*rank as f32 + 0.5) / n as f32;
        let p = 2.0 * progress.clamp(0.0, 1.0);
        r < p && r >= p - 1.0
    }

    /// The cover at `frame`: rectangles in paint order, runs of same-colored cells in a row joined into one. Empty
    /// for none and the hexagons (whose cells are [`Cover::drawn`]'s triangles), and for a frame of
    /// another kind than the plan's.
    pub fn rects(&self, frame: &Crossing, palette: &CoverColors) -> Vec<Rect> {
        if frame.kind != self.kind {
            return Vec::new();
        }
        let base = ground(palette, frame.progress);
        match self.kind {
            Kind::None | Kind::Hexagons | Kind::Mosh | Kind::Halftone => Vec::new(),
            Kind::Dissolve => self.runs(1, |col, row| {
                self.dissolved(row * self.cols + col, frame.progress)
                    .then_some(base)
            }),
            Kind::Pixelize => {
                let (level, strength) = pixelize_step(frame.progress);
                let block = 1u32 << level;
                self.runs(block, |col, row| {
                    let h = mix((col / block) ^ mix((row / block) ^ mix(level + 1)));
                    let (a, b) = ((h & 0xffff) as f32 / 65536.0, (h >> 16) as f32 / 65536.0);
                    let alpha = (strength * 1.5 - a * 0.5).clamp(0.0, 1.0);
                    (alpha > 0.02).then(|| Rgba {
                        a: base.a * alpha,
                        ..lerp(base, palette.ink, 0.12 * b)
                    })
                })
            }
            Kind::Static => {
                let density = (frame.cover() * 1.25).min(1.0);
                let salt = mix(frame.tick.wrapping_add(SEED));
                let greys = [0.0, 0.22, 0.5, 0.86].map(|t| lerp(base, palette.ink, t));
                self.runs(1, |col, row| {
                    let h = mix((row * self.cols + col) ^ salt);
                    ((h & 0xffff) as f32 / 65536.0 < density).then(|| greys[(h >> 30) as usize])
                })
            }
        }
    }

    /// Rows of `block` cells: `color` is asked once per block (by its first cell), and neighbours in a row with the
    /// same color become one rectangle.
    fn runs(&self, block: u32, color: impl Fn(u32, u32) -> Option<Rgba>) -> Vec<Rect> {
        let mut out = Vec::new();
        let side = self.cell * block as f32;
        let mut row = 0;
        while row < self.rows {
            let y = self.origin.1 + row as f32 * self.cell;
            let mut run: Option<Rect> = None;
            let mut col = 0;
            while col < self.cols {
                let x = self.origin.0 + col as f32 * self.cell;
                match (color(col, row), run.as_mut()) {
                    (Some(c), Some(r)) if r.color == c => r.w += side,
                    (c, _) => {
                        out.extend(run.take());
                        run = c.map(|color| Rect {
                            x,
                            y,
                            w: side,
                            h: side,
                            color,
                        });
                    }
                }
                col += block;
            }
            out.extend(run);
            row += block;
        }
        out
    }
}

/// Each of `n` cells' rank in `order` over a `cols` x `rows` grid of square cells: the Feistel permutation for the
/// shuffle (any size), cellfx's ranks for a shape (a grid past u16 cells a side falls back to the Feistel order).
fn order_ranks(order: &Spread, n: u32, cols: u32, rows: u32) -> Vec<u32> {
    let seed = match *order {
        Spread::Shuffle { seed, .. } => seed,
        _ => match (u16::try_from(cols), u16::try_from(rows)) {
            (Ok(c), Ok(r)) => return cellfx::ranks(order, cellfx::Grid::square(c, r)),
            _ => SEED,
        },
    };
    (0..n).map(|i| feistel(i, n, seed)).collect()
}

/// The dissolve's ranks for a directed pass over `n` cells in `cols` columns: each cell keyed by its distance from the
/// left edge in columns (0.6) and its place in the order (0.4; the Feistel place unless a shape was picked), ranked;
/// reversed going back (it leaned from the trailing, right edge forward).
fn leaning(n: u32, cols: u32, pass: Pass, placed: &[u32]) -> Vec<u32> {
    let span = cols.saturating_sub(1).max(1) as f32;
    let key = |i: u32| {
        let from_left = (i % cols) as f32 / span;
        0.6 * from_left + 0.4 * placed[i as usize] as f32 / n as f32
    };
    let mut order: Vec<u32> = (0..n).collect();
    order.sort_by(|a, b| key(*a).total_cmp(&key(*b)).then(a.cmp(b)));
    let mut ranks = vec![0; n as usize];
    for (rank, cell) in order.into_iter().enumerate() {
        ranks[cell as usize] = match pass {
            Pass::Backward => n - 1 - rank as u32,
            _ => rank as u32,
        };
    }
    ranks
}

/// The pixelize at `progress`: the block's size as a power of two of the cell (0 to 3) and the veil's strength
/// (1/6 to 1), both stepped [`PIXELIZE_STEPS`] times over the hand-over and the same going out as coming in.
pub fn pixelize_step(progress: f32) -> (u32, f32) {
    let steps = PIXELIZE_STEPS;
    let step = ((progress.clamp(0.0, 1.0) * steps as f32) as u32).min(steps - 1);
    let half = steps / 2;
    let tri = if step < half { step } else { steps - 1 - step };
    ((tri * 4 / half).min(3), (tri + 1) as f32 / half as f32)
}

/// Paints `rects` into `bounds`, clipped to them, each on the window's device pixels.
pub fn paint(rects: &[Rect], bounds: Bounds<Pixels>, window: &mut Window) {
    let scale = window.scale_factor();
    let snap = |v: f32| (v * scale).round() / scale;
    let (ox, oy) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
        for r in rects {
            let (x0, y0) = (snap(ox + r.x), snap(oy + r.y));
            let (x1, y1) = (snap(ox + r.x + r.w), snap(oy + r.y + r.h));
            window.paint_quad(fill(
                Bounds::new(point(px(x0), px(y0)), size(px(x1 - x0), px(y1 - y0))),
                r.color,
            ));
        }
    });
}

/// What a cover draws in one frame: rectangles (the square cells), then batches of triangles (the hexagons' ground
/// cells, then their marks), each in paint order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    pub rects: Vec<Rect>,
    pub tris: Vec<Tris>,
}

impl Drawn {
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
            && self
                .tris
                .iter()
                .all(|t| t.triangles() == 0 && t.dots.is_empty())
    }

    /// How many triangles the batches hold.
    pub fn triangles(&self) -> usize {
        self.tris.iter().map(Tris::triangles).sum()
    }

    /// How many draws painting it makes: a quad per rectangle, and the batches' own count (a path per color).
    pub fn draws(&self) -> usize {
        self.rects.len() + self.tris.iter().map(Tris::draws).sum::<usize>()
    }
}

impl From<Vec<Rect>> for Drawn {
    fn from(rects: Vec<Rect>) -> Self {
        Drawn {
            rects,
            tris: Vec::new(),
        }
    }
}

/// Paints `drawn` into `bounds`, clipped to them: the rectangles, then the triangles.
pub fn paint_drawn(drawn: &Drawn, bounds: Bounds<Pixels>, window: &mut Window) {
    if !drawn.rects.is_empty() {
        paint(&drawn.rects, bounds, window);
    }
    if drawn.tris.is_empty() {
        return;
    }
    let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
        for tris in &drawn.tris {
            hex_grit::paint_tris(tris, origin, window);
        }
    });
}

/// What the hexagons' plan was made for: the box, the cell, and whether it is a directed pass's (from the left edge)
/// or an even one's (from the dispersion's own start).
type HexKey = (u32, u32, u32, bool);

/// A host's kept cover: the plan made once per change and box size, the cells made once per frame.
#[derive(Clone, Debug, Default)]
pub struct Cover {
    plan: Option<((u32, u32), Plan)>,
    hex: Option<(HexKey, hex_transition::Plan)>,
    /// The grit marks' palette (`None`: ember, the setup window's).
    marks: Option<hex_grit::Swatch>,
    /// The dissolve's order (`None`: [`DISSOLVE_ORDER`], the Feistel shuffle).
    order: Option<Spread>,
    /// The halftone's cells, made once per change and box.
    halftone: Option<ToneCells>,
}

impl Cover {
    /// The dissolve covers its cells in `order`'s order from the next change on (a radial, spiral or diamond dissolve
    /// out of vulpine-gpui-motion's cellfx); [`DISSOLVE_ORDER`] is the Feistel one it has unasked.
    pub fn set_order(&mut self, order: Spread) {
        self.order = Some(order);
    }

    /// The dissolve's order drawn now.
    pub fn order(&self) -> Spread {
        self.order.unwrap_or(DISSOLVE_ORDER)
    }

    /// The hexagons' grit marks in `palette` from the next frame on (the ember or industrial, [`hex_grit::PALETTES`]).
    pub fn set_marks(&mut self, palette: hex_grit::Swatch) {
        self.marks = Some(palette);
    }

    /// The grit marks' palette drawn now.
    pub fn marks(&self) -> hex_grit::Swatch {
        self.marks.unwrap_or(hex_grit::EMBER)
    }

    /// The cover's rectangles for `frame` over a `size` box in `cell` px cells (none for the hexagons: see
    /// [`Cover::drawn`]).
    pub fn rects(
        &mut self,
        frame: &Crossing,
        size: (f32, f32),
        cell: f32,
        palette: &CoverColors,
    ) -> Vec<Rect> {
        let key = (size.0.round() as u32, size.1.round() as u32);
        let stale = self.plan.as_ref().is_none_or(|(k, plan)| {
            *k != key
                || plan.kind() != frame.kind
                || plan.pass() != frame.pass
                || plan.cell() != cell.max(2.0).round()
                || plan.order() != self.order()
        });
        if stale {
            let plan = Plan::ordered(frame.kind, frame.pass, size, cell, self.order());
            self.plan = Some((key, plan));
        }
        self.plan
            .as_ref()
            .map(|(_, plan)| plan.rects(frame, palette))
            .unwrap_or_default()
    }

    /// The hexagons for `frame` over a `size` box in `cell` px cells (center to corner, at least 6 px): the ground
    /// cells in the cover's ground, then the boundary's marks; a page change's veil is one rectangle.
    fn hexagons(
        &mut self,
        frame: &Crossing,
        size: (f32, f32),
        cell: f32,
        palette: &CoverColors,
    ) -> Drawn {
        let cell = cell.max(6.0).round();
        let directed = frame.pass != Pass::Even;
        let key = (
            size.0.round() as u32,
            size.1.round() as u32,
            cell as u32,
            directed,
        );
        if self.hex.as_ref().is_none_or(|(k, _)| *k != key) {
            // A page change is an edge pass (forward left to right, back right to left); a look change starts where the
            // dispersion starts.
            let plan = if directed {
                // One even sweep (the page change crossed on the eikonal front, `plan_from_left`).
                hex_cover::plan_sweep(size, cell)
            } else {
                hex_cover::plan(size, cell, None)
            };
            self.hex = Some((key, plan));
        }
        let Some((_, plan)) = self.hex.as_ref() else {
            return Drawn::default();
        };
        if directed {
            let ground = ground_from(palette, frame.progress, HEX_VEIL, HEX_PAGE_HOLD);
            return page_cover(plan, frame, size, ground, self.marks().edge);
        }
        let (clock, direction, covered) = hexagons_pass(frame.progress, frame.pass);
        let at = hex_cover::frame_at(plan, clock, direction, Ease::Linear);
        let style = hex_cover::style_in(self.marks());
        let cells =
            hex_cover::cells_styled(plan, &at, ground(palette, frame.progress), covered, &style);
        Drawn {
            rects: Vec::new(),
            tris: vec![cells.cover, cells.marks],
        }
    }

    /// Everything the cover draws for `frame` over a `size` box in `cell` px cells: the square cells' rectangles,
    /// or the hexagons' triangles.
    pub fn drawn(
        &mut self,
        frame: &Crossing,
        size: (f32, f32),
        cell: f32,
        palette: &CoverColors,
    ) -> Drawn {
        if frame.kind == Kind::Hexagons {
            self.plan = None;
            self.halftone = None;
            return self.hexagons(frame, size, cell, palette);
        }
        self.hex = None;
        if frame.kind == Kind::Halftone {
            self.plan = None;
            return ToneCells::kept(&mut self.halftone, frame, size, cell, palette);
        }
        self.halftone = None;
        self.rects(frame, size, cell, palette).into()
    }

    /// Forget the plan (at rest: a window that changed its look once keeps no grid).
    pub fn clear(&mut self) {
        self.plan = None;
        self.hex = None;
        self.halftone = None;
    }
}

/// The cover as an element: laid over its parent's whole box (the parent is `relative`), painted after the content
/// it follows. It takes no input and names nothing: the page beneath stays the page a reader hears.
pub fn overlay(drawn: impl Into<Drawn>) -> impl IntoElement {
    let drawn = drawn.into();
    canvas(
        |_, _, _| (),
        move |bounds, (), window: &mut Window, _: &mut App| paint_drawn(&drawn, bounds, window),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[path = "look_handover_halftone.rs"]
mod halftone;
pub use halftone::{ToneCells, HALFTONE_EDGE, HALFTONE_FRONT, HALFTONE_HOLD, HALFTONE_SHEEN};

// The hexagon page change (one calm sweep): its timing and its frame.
#[path = "look_handover_page.rs"]
mod page;
pub use page::{page_cover, page_hexagons, HEX_PAGE_HOLD, HEX_PAGE_S, HEX_VEIL, SPEEDS};

#[cfg(test)]
#[path = "look_handover_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "look_handover_pass_tests.rs"]
mod pass_tests;

#[cfg(test)]
#[path = "look_handover_calm_tests.rs"]
mod calm_tests;

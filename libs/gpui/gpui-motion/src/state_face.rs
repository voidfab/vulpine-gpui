//! A state face: the state of something that works on its own (an agent, a job, a build) said by a small face of dots on
//! a tile, read at a glance from across a room. Each state has its face (a prompt, two eyes, a happy squint, two crosses)
//! and its move: a working face's eyes scan across the tile while a light runs round its edge, a done face squints happy
//! as a sheen runs round once and a few dots burst away, a face that asks you blinks its cursor, a stuck one shakes once.
//! Plain numbers, no toolkit and no colors: vulpine-gpui-components' `state_tile` draws it.
//!
//! - [`TileState`]: the eight states, and each one's [`DotFace`].
//! - [`glyph`]: a face's lit cells on a 23 by 9 grid (odd rows sit half a cell over, a honeycomb of dots).
//! - [`pose`]: what a tile shows `age` seconds after it entered its state, a pure function of the state, the age and
//!   Reduce Motion. **Moves stop**: a state's entrance plays once, a working or asking face loops only for
//!   [`YOUNG_SECS`], then every face holds its settled pose (the one Reduce Motion draws), so a fleet left open all day
//!   asks no frames. [`looping`] is the loop alone, for a host that keeps its own clock and its own young flag.
//! - [`FaceClock`]: the memory a host keeps per tile: when its state began. **The first look is not an entrance.**

use std::f64::consts::TAU;

/// The face grid's columns and rows.
pub const GRID: (usize, usize) = (23, 9);
/// How long a working face scans, or an asking face blinks, before it holds still, in seconds.
pub const YOUNG_SECS: f64 = 30.0;
/// One scan of a working face's eyes across the tile, in seconds.
pub const SCAN_SECS: f64 = 1.8;
/// One lap of a working tile's edge light, in seconds.
pub const RUN_SECS: f64 = 2.4;
/// One blink of an asking face's cursor, in seconds (lit for the first [`BLINK_LIT`] of it).
pub const BLINK_SECS: f64 = 1.0;
const BLINK_LIT: f64 = 0.55;
/// A done face's entrance: the happy squint, the sheen's lap and the burst, in seconds.
pub const CELEBRATE_SECS: f64 = 1.2;
const HAPPY_AT: f64 = 0.15;
const SHEEN_SECS: f64 = 0.6;
const BURST_SECS: f64 = 0.9;
/// A tidying face's entrance: one happy blink, in seconds.
pub const BLINK_ONCE_SECS: f64 = 0.75;
const BLINK_FROM: f64 = 0.25;
/// A leaving face's entrance: its eyes narrow to [`SQUINT`] of their height, in seconds.
pub const NARROW_SECS: f64 = 0.5;
/// How tall a leaving face's eyes stand, as a share of their height.
pub const SQUINT: f32 = 0.55;
/// A stuck face's entrance: one shake, in seconds.
pub const SHAKE_SECS: f64 = 0.5;
const SHAKE_CELLS: f32 = 0.9;
/// Where a still working tile's edge light sits (Reduce Motion, a settled tile): its head an eighth of the way round.
pub const RUNNER_AT_REST: f32 = 0.125;

/// What a tile's state is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TileState {
    /// Nothing to do: a dim prompt.
    Rest,
    /// At work: eyes scanning, a light running round the edge.
    Working,
    /// Finished: a ring, a happy squint (a sheen and a burst on the way in).
    Done,
    /// Waiting for an answer: a ring and a prompt whose cursor blinks.
    AsksYou,
    /// Ready and waiting to be picked up: still eyes.
    Ready,
    /// Busy with its own housekeeping: eyes that blink happy once on the way in.
    Tidying,
    /// Going away: eyes that narrow.
    Leaving,
    /// Stopped by an error: two crosses that shake once on the way in.
    Stuck,
}

impl TileState {
    /// All eight, in the order a gallery shows them.
    pub const ALL: [TileState; 8] = [
        TileState::Rest,
        TileState::Working,
        TileState::Done,
        TileState::AsksYou,
        TileState::Ready,
        TileState::Tidying,
        TileState::Leaving,
        TileState::Stuck,
    ];

    /// The face a tile in this state settles on.
    pub fn face(self) -> DotFace {
        match self {
            TileState::Rest | TileState::AsksYou => DotFace::Prompt,
            TileState::Done => DotFace::Happy,
            TileState::Stuck => DotFace::Cross,
            TileState::Working | TileState::Ready | TileState::Tidying | TileState::Leaving => {
                DotFace::Eyes
            }
        }
    }

    /// Whether the tile wears a ring (it wants to be seen).
    pub fn ringed(self) -> bool {
        matches!(self, TileState::Done | TileState::AsksYou)
    }

    /// The state in a word, for a reader and a label.
    pub fn word(self) -> &'static str {
        match self {
            TileState::Rest => "resting",
            TileState::Working => "working",
            TileState::Done => "done",
            TileState::AsksYou => "asks you",
            TileState::Ready => "ready",
            TileState::Tidying => "tidying up",
            TileState::Leaving => "leaving",
            TileState::Stuck => "stuck",
        }
    }
}

/// A face of dots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DotFace {
    /// A prompt, `>` and its cursor.
    Prompt,
    /// Two square eyes.
    Eyes,
    /// Two happy squints, `^ ^`.
    Happy,
    /// Two crosses, `x x`.
    Cross,
}

const EYES: [&str; 9] = [
    ".......................",
    "....######...######....",
    "....######...######....",
    "....######...######....",
    "....######...######....",
    "....######...######....",
    "....######...######....",
    "....######...######....",
    ".......................",
];
const HAPPY: [&str; 9] = [
    ".......................",
    ".......................",
    ".......................",
    "......##.......##......",
    ".....####.....####.....",
    "....##..##...##..##....",
    "...##....##.##....##...",
    ".......................",
    ".......................",
];
const CROSS: [&str; 9] = [
    ".......................",
    "...##....##.##....##...",
    "....##..##...##..##....",
    ".....####.....####.....",
    "......##.......##......",
    ".....####.....####.....",
    "....##..##...##..##....",
    "...##....##.##....##...",
    ".......................",
];
const PROMPT: [&str; 9] = [
    ".......................",
    "...##..................",
    "....##.................",
    ".....##................",
    "......##...............",
    ".....##................",
    "....##.................",
    "...##..................",
    ".......................",
];
/// The prompt's cursor, lit or dark on its own.
const CURSOR: [&str; 9] = [
    ".......................",
    ".......................",
    ".......................",
    ".......................",
    ".......................",
    ".......................",
    "...........########....",
    "...........########....",
    ".......................",
];

fn cells(rows: &[&str]) -> Vec<(u8, u8)> {
    let mut out = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        for (c, ch) in row.chars().enumerate() {
            if ch == '#' {
                out.push((c as u8, r as u8));
            }
        }
    }
    out
}

/// A face's lit cells, `(column, row)` on the [`GRID`], top row first; the prompt's cursor is [`cursor`], apart.
pub fn glyph(face: DotFace) -> Vec<(u8, u8)> {
    cells(match face {
        DotFace::Prompt => &PROMPT,
        DotFace::Eyes => &EYES,
        DotFace::Happy => &HAPPY,
        DotFace::Cross => &CROSS,
    })
}

/// The prompt's cursor's cells.
pub fn cursor() -> Vec<(u8, u8)> {
    cells(&CURSOR)
}

/// Where cell `(column, row)`'s dot sits on the grid, in cells from the grid's top left corner: odd rows half a cell
/// over (a honeycomb), each dot at its cell's center.
pub fn cell_centre(column: u8, row: u8) -> (f32, f32) {
    let offset = if row % 2 == 1 { 0.5 } else { 0.0 };
    (column as f32 + 0.5 + offset - 0.25, row as f32 + 0.5)
}

/// What a tile shows at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FacePose {
    /// The face drawn.
    pub face: DotFace,
    /// How far the face sits from its place, in cells (a scan, a shake); dots off the tile are not drawn.
    pub shift: f32,
    /// Whether the prompt's cursor is lit.
    pub cursor: bool,
    /// The eyes' height as a share of their own (a leaving face narrows), about the grid's middle row.
    pub squint: f32,
    /// The edge light's head, a share of the way round the tile from its top left corner (working).
    pub runner: Option<f32>,
    /// A sheen's head on its one lap round the edge (done, on the way in).
    pub sheen: Option<f32>,
    /// A burst of dots flying off, 0 to 1 (done, on the way in).
    pub burst: Option<f32>,
    /// Whether a later moment draws something else (the host asks its next frame only then).
    pub moving: bool,
}

impl FacePose {
    fn still(face: DotFace) -> FacePose {
        FacePose {
            face,
            shift: 0.0,
            cursor: true,
            squint: 1.0,
            runner: None,
            sheen: None,
            burst: None,
            moving: false,
        }
    }
}

/// How far a working face's eyes travel in one scan, in cells: from all the way off the left edge to all the way off the
/// right, so they wrap.
pub fn scan_span() -> f32 {
    GRID.0 as f32 + 8.0
}

/// The settled pose of `state`: what Reduce Motion draws, and what every tile holds once its moves are over.
pub fn settled(state: TileState) -> FacePose {
    let mut pose = FacePose::still(state.face());
    match state {
        TileState::Working => pose.runner = Some(RUNNER_AT_REST),
        TileState::Leaving => pose.squint = SQUINT,
        _ => {}
    }
    pose
}

/// The loop of `state` at `t` seconds on the host's clock, its entrance left out: a working face scanning with its edge
/// light running, an asking face blinking; every other state is its settled pose.
pub fn looping(state: TileState, t: f64) -> FacePose {
    let mut pose = settled(state);
    match state {
        TileState::Working => {
            let u = (t / SCAN_SECS).rem_euclid(1.0) as f32;
            pose.shift = (u - 0.5) * scan_span();
            pose.runner = Some((t / RUN_SECS).rem_euclid(1.0) as f32);
            pose.moving = true;
        }
        TileState::AsksYou => {
            pose.cursor = (t / BLINK_SECS).rem_euclid(1.0) < BLINK_LIT;
            pose.moving = true;
        }
        _ => {}
    }
    pose
}

/// What a tile in `state` shows `age` seconds after it entered it; `still` (Reduce Motion) is the settled pose at once.
pub fn pose(state: TileState, age: f64, still: bool) -> FacePose {
    if still || age < 0.0 {
        return settled(state);
    }
    let mut pose = settled(state);
    match state {
        TileState::Working | TileState::AsksYou if age < YOUNG_SECS => pose = looping(state, age),
        TileState::Done if age < CELEBRATE_SECS => {
            if age < HAPPY_AT {
                pose.face = DotFace::Eyes;
            }
            pose.sheen = (age < SHEEN_SECS).then(|| (age / SHEEN_SECS) as f32);
            pose.burst = (HAPPY_AT..HAPPY_AT + BURST_SECS)
                .contains(&age)
                .then(|| ((age - HAPPY_AT) / BURST_SECS) as f32);
            pose.moving = true;
        }
        TileState::Tidying if age < BLINK_ONCE_SECS => {
            if age >= BLINK_FROM {
                pose.face = DotFace::Happy;
            }
            pose.moving = true;
        }
        TileState::Leaving if age < NARROW_SECS => {
            let k = (age / NARROW_SECS) as f32;
            let eased = k * k * (3.0 - 2.0 * k);
            pose.squint = 1.0 + (SQUINT - 1.0) * eased;
            pose.moving = true;
        }
        TileState::Stuck if age < SHAKE_SECS => {
            let fade = 1.0 - (age / SHAKE_SECS) as f32;
            pose.shift = (age * TAU * 7.0).sin() as f32 * SHAKE_CELLS * fade;
            pose.moving = true;
        }
        _ => {}
    }
    pose
}

/// The memory a host keeps per tile: its state, and when it began on the host's clock.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaceClock {
    state: Option<TileState>,
    since: f64,
}

impl FaceClock {
    /// The tile's state this draw, at `now` seconds: answers how long it has been in it. The first look answers an age
    /// past every entrance and loop (a tile that opens is drawn settled), a change starts the age at 0.
    pub fn observe(&mut self, state: TileState, now: f64) -> f64 {
        match self.state {
            None => {
                self.state = Some(state);
                self.since = now - YOUNG_SECS - 1.0;
            }
            Some(was) if was != state => {
                self.state = Some(state);
                self.since = now;
            }
            Some(_) => {}
        }
        now - self.since
    }
}

#[cfg(test)]
#[path = "state_face_tests.rs"]
mod tests;

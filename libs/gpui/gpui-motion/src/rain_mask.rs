//! A mark condensing out of falling grains: short streaks of dots and dashes fall down a strip of cells and, where they
//! pass a picture's lit cells, they stay. The fall thins to nothing, the picture's cells are left standing, and a host
//! brings its crisp picture up over them. Let go, and the standing cells drop out of the strip's foot.
//!
//! - [`RainMask`]: any alpha picture as each cell's coverage (the mean alpha under it).
//! - [`RainField`]: the strip, the mask at its place in it and the fall drawn from a seed. [`RainField::cells`] answers
//!   the lit cells at a [`RainMoment`], a pure function: each cell once, never outside the strip, and at settle exactly
//!   the mask's cells at or over the threshold, at their coverage.
//! - [`RainRun`]: the switch a host keeps. On starts a fall, off lets go of whatever has landed by then, and it asks for
//!   no frame once either ends. Under reduced motion the mark is simply there, or not.
//!
//! No characters and no color: the cells are levels, the host paints them. Plain numbers, no toolkit; an original
//! design.

use crate::cellfx::mix;
use crate::easing::{smoothstep, smoothstep_f64};

/// Seconds from the first grain to the mask standing alone, every streak gone.
pub const SETTLE_SECS: f64 = 1.1;
/// Seconds the crisp picture then takes to come up over its cells.
pub const CRISP_SECS: f64 = 0.24;
/// Seconds from letting go to an empty strip.
pub const LET_GO_SECS: f64 = 0.5;

/// A picture's coverage on a grid of cells, 0 to 1, row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct RainMask {
    cols: usize,
    rows: usize,
    cover: Vec<f32>,
}

/// The strip and the fall in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RainSpec {
    /// The strip, cells across and down.
    pub cols: usize,
    pub rows: usize,
    /// The mask's top-left cell in the strip (it may hang over an edge; what hangs over is not drawn).
    pub at: (i32, i32),
    /// The least coverage that holds a grain.
    pub threshold: f32,
    /// Streaks a column drops far from the mask (over the mask every column drops enough to fill it).
    pub density: f32,
    pub seed: u32,
}

/// One lit cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RainCell {
    pub col: u16,
    pub row: u16,
    /// How lit, 0 to 1.
    pub level: f32,
}

/// Where a run stands: how long it has fallen, and what has been let go.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RainMoment {
    /// Seconds since the fall began (none: no fall; past [`SETTLE_SECS`]: the mask stands).
    pub fall: Option<f64>,
    /// What was let go: how long it had fallen by then, and seconds since.
    pub gone: Option<(f64, f64)>,
}

/// Seconds from letting go to the first grain gone from under the crisp picture.
const CRISP_OUT_SECS: f64 = 0.1;
/// The streaks over the mask's own columns that its cells are shared between.
const CATCHERS: usize = 3;
/// A streak's speed, strips a second, and its length, cells: the slowest one set off last is gone by the settle.
const SPEED: (f64, f64) = (1.9, 3.0);
const LEN: (u32, u32) = (2, 6);
/// The share of [`SETTLE_SECS`] over which streaks set off; most go early, so the fall thins by itself.
const SET_OFF: f64 = 0.42;
const EARLY: f64 = 1.6;
/// A streak's level far from the mask and over it, and how many columns away the first takes over.
const FAR: f32 = 0.26;
const NEAR: f32 = 0.85;
const REACH: f32 = 30.0;
/// Let go: how long the cells take to set off (the lowest first), and their fall, strips a second squared.
const LOOSEN: (f64, f64) = (0.1, 0.05);
const GRAVITY: f64 = 14.0;
/// Within a nanosecond of its end a run has ended (a clock summed from a start and a length).
const NANO: f64 = 1e-9;

impl RainMask {
    /// The mean alpha of a `width` by `height` picture (one byte a pixel, row by row) under each cell of a `cols` by
    /// `rows` grid laid over it. A picture shorter than it says reads clear where it ends.
    pub fn from_alpha(
        alpha: &[u8],
        width: usize,
        height: usize,
        cols: usize,
        rows: usize,
    ) -> RainMask {
        // the pixels of a side of `n` under cell `i` of `cells`, and how much of each: a cell's edge cuts a pixel
        let spans = |n: usize, cells: usize| -> Vec<Vec<(usize, f64)>> {
            (0..cells)
                .map(|i| {
                    let a = i as f64 * n as f64 / cells as f64;
                    let b = (i + 1) as f64 * n as f64 / cells as f64;
                    (a.floor() as usize..(b.ceil() as usize).min(n))
                        .map(|p| (p, (b.min((p + 1) as f64) - a.max(p as f64)).max(0.0)))
                        .collect()
                })
                .collect()
        };
        let (across, down) = (spans(width, cols), spans(height, rows));
        let mut cover = Vec::with_capacity(cols * rows);
        for ys in &down {
            for xs in &across {
                let (mut sum, mut area) = (0.0, 0.0);
                for &(y, h) in ys {
                    for &(x, w) in xs {
                        let a = alpha.get(y * width + x).copied().unwrap_or(0);
                        sum += f64::from(a) * w * h;
                        area += w * h;
                    }
                }
                cover.push(if area > 0.0 {
                    (sum / area / 255.0) as f32
                } else {
                    0.0
                });
            }
        }
        RainMask { cols, rows, cover }
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// The coverage of a cell (0 outside the mask).
    pub fn cover(&self, col: usize, row: usize) -> f32 {
        if col < self.cols && row < self.rows {
            self.cover[row * self.cols + col]
        } else {
            0.0
        }
    }
}

/// A short run of grains on its way down one column.
#[derive(Clone, Copy, Debug)]
struct Streak {
    col: usize,
    start: f64,
    /// Rows a second.
    speed: f64,
    len: i64,
    /// Every other cell only.
    dotted: bool,
    level: f32,
}

impl Streak {
    /// The row its lowest grain is on at `t` (under 0: not in the strip yet).
    fn head(&self, t: f64) -> i64 {
        ((t - self.start) * self.speed).floor() as i64
    }
}

/// A cell of the mask in the strip, and when a grain lands on it.
#[derive(Clone, Copy, Debug)]
struct Held {
    col: usize,
    row: usize,
    cover: f32,
    lands: f64,
    /// Seconds after letting go before it drops.
    loose: f64,
}

/// The fall over one strip: its streaks and the cells they fill, drawn once from the seed.
#[derive(Clone, Debug)]
pub struct RainField {
    cols: usize,
    rows: usize,
    streaks: Vec<Streak>,
    held: Vec<Held>,
    levels: Vec<f32>,
}

impl RainField {
    pub fn new(spec: &RainSpec, mask: &RainMask) -> RainField {
        let (cols, rows) = (spec.cols, spec.rows);
        let mut state = mix(spec.seed ^ 0x9e37_79b9);
        let mut roll = move || {
            state = state.wrapping_add(0x9e37_79b9);
            f64::from(mix(state)) / f64::from(u32::MAX)
        };
        let streak = |col: usize, level: f32, roll: &mut dyn FnMut() -> f64| Streak {
            col,
            start: SETTLE_SECS * SET_OFF * roll().powf(EARLY),
            speed: rows as f64 * (SPEED.0 + (SPEED.1 - SPEED.0) * roll()),
            len: i64::from(LEN.0) + (roll() * f64::from(LEN.1 - LEN.0 + 1)) as i64,
            dotted: roll() < 0.45,
            level: level * (0.7 + 0.3 * roll() as f32),
        };
        let left = f64::from(spec.at.0);
        let right = left + mask.cols as f64;
        let (mut streaks, mut held) = (Vec::new(), Vec::new());
        for col in 0..cols {
            let x = col as f64 + 0.5;
            let away = (left - x).max(x - right).max(0.0) as f32;
            let near = (-away / REACH).exp();
            let level = FAR + (NEAR - FAR) * near;
            let mut due = spec.density * (1.0 + near);
            while due > 0.0 {
                if roll() < f64::from(due) {
                    streaks.push(streak(col, level, &mut roll));
                }
                due -= 1.0;
            }
            // the mask's cells in this column, shared between a few streaks of its own
            let own: Vec<(usize, f32)> = (0..rows)
                .filter_map(|row| {
                    let at = |v: usize, o: i32| usize::try_from(v as i64 - i64::from(o)).ok();
                    let cover = mask.cover(at(col, spec.at.0)?, at(row, spec.at.1)?);
                    (cover >= spec.threshold && cover > 0.0).then_some((row, cover))
                })
                .collect();
            if own.is_empty() {
                continue;
            }
            let catchers: [Streak; CATCHERS] =
                std::array::from_fn(|_| streak(col, NEAR, &mut roll));
            streaks.extend(catchers);
            for (row, cover) in own {
                let by = catchers[((roll() * CATCHERS as f64) as usize).min(CATCHERS - 1)];
                held.push(Held {
                    col,
                    row,
                    cover: cover.min(1.0),
                    lands: by.start + row as f64 / by.speed,
                    loose: LOOSEN.0 * (1.0 - row as f64 / rows as f64) + LOOSEN.1 * roll(),
                });
            }
        }
        RainField {
            cols,
            rows,
            streaks,
            held,
            levels: vec![0.0; cols * rows],
        }
    }

    /// The lit cells at `moment`, row by row, into `out` (cleared first).
    pub fn cells(&mut self, moment: &RainMoment, out: &mut Vec<RainCell>) {
        out.clear();
        self.levels.fill(0.0);
        if let Some(t) = moment.fall {
            self.streaks_at(t, f64::INFINITY, 1.0);
            for h in &self.held {
                if t >= SETTLE_SECS || t >= h.lands {
                    light(
                        &mut self.levels,
                        self.cols,
                        self.rows,
                        h.col,
                        h.row as i64,
                        h.cover,
                    );
                }
            }
        }
        if let Some((fell, since)) = moment.gone {
            let fade = 1.0 - smoothstep_f64(0.0, LET_GO_SECS, since) as f32;
            self.streaks_at(fell + since, fell, fade);
            for h in &self.held {
                if fell < SETTLE_SECS && fell < h.lands {
                    continue;
                }
                let t = (since - h.loose).max(0.0);
                let down = (0.5 * GRAVITY * self.rows as f64 * t * t).floor() as i64;
                let row = h.row as i64 + down;
                light(
                    &mut self.levels,
                    self.cols,
                    self.rows,
                    h.col,
                    row,
                    h.cover * fade,
                );
            }
        }
        for (i, level) in self.levels.iter().enumerate() {
            if *level > 0.0 {
                out.push(RainCell {
                    col: (i % self.cols) as u16,
                    row: (i / self.cols) as u16,
                    level: *level,
                });
            }
        }
    }

    /// The streaks in the air at `t`, of those that set off before `until`, at `fade` of their level.
    fn streaks_at(&mut self, t: f64, until: f64, fade: f32) {
        if t >= SETTLE_SECS {
            return;
        }
        for s in &self.streaks {
            if t < s.start || s.start >= until {
                continue;
            }
            let head = s.head(t);
            for back in (0..s.len).step_by(if s.dotted { 2 } else { 1 }) {
                let level = s.level * fade;
                light(
                    &mut self.levels,
                    self.cols,
                    self.rows,
                    s.col,
                    head - back,
                    level,
                );
            }
        }
    }
}

/// Lights a cell to at least `level`, if it is in the strip.
fn light(levels: &mut [f32], cols: usize, rows: usize, col: usize, row: i64, level: f32) {
    if col < cols && (0..rows as i64).contains(&row) {
        let cell = &mut levels[row as usize * cols + col];
        *cell = cell.max(level);
    }
}

impl RainMoment {
    /// How much of the host's crisp picture shows over the cells, 0 to 1.
    pub fn crisp(&self) -> f32 {
        let up = |t: f64| smoothstep_f64(SETTLE_SECS, SETTLE_SECS + CRISP_SECS, t) as f32;
        let fall = self.fall.map_or(0.0, up);
        let gone = self.gone.map_or(0.0, |(fell, since)| {
            up(fell) * (1.0 - smoothstep_f64(0.0, CRISP_OUT_SECS, since) as f32)
        });
        fall.max(gone)
    }

    /// How much the cells show under it: whole until the picture is half up, none once it stands alone.
    pub fn grain(&self) -> f32 {
        let up = self.fall.map_or(0.0, |t| {
            smoothstep_f64(SETTLE_SECS, SETTLE_SECS + CRISP_SECS, t) as f32
        });
        1.0 - smoothstep(0.5, 1.0, up)
    }
}

/// The switch: on, off, and the fall or the drop after its last turn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RainRun {
    on: bool,
    fell_from: Option<f64>,
    let_go: Option<(f64, f64)>,
}

impl RainRun {
    /// Turned on or off at `now` (nothing if it is already so). `reduced`: no fall and no drop.
    pub fn turn(&mut self, on: bool, now: f64, reduced: bool) {
        if on == self.on {
            return;
        }
        if reduced {
            self.hold(on);
            return;
        }
        let whole = SETTLE_SECS + CRISP_SECS;
        if on {
            self.fell_from = Some(now);
        } else {
            let fell = self
                .fell_from
                .map_or(whole, |at| (now - at).clamp(0.0, whole));
            self.let_go = Some((now, fell));
            self.fell_from = None;
        }
        self.on = on;
    }

    /// On or off with nothing moving (nothing if it is already so).
    pub fn hold(&mut self, on: bool) {
        if on != self.on {
            *self = RainRun {
                on,
                ..RainRun::default()
            };
        }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// The fall or the drop at `now`; none at rest (on: the crisp picture alone; off: nothing).
    pub fn moment(&self, now: f64) -> Option<RainMoment> {
        let fall = self
            .fell_from
            .map(|at| (now - at).max(0.0))
            .filter(|t| *t < SETTLE_SECS + CRISP_SECS - NANO);
        let gone = self
            .let_go
            .map(|(at, fell)| (fell, (now - at).max(0.0)))
            .filter(|(_, since)| *since < LET_GO_SECS - NANO);
        (fall.is_some() || gone.is_some()).then_some(RainMoment { fall, gone })
    }

    /// Whether a later frame differs.
    pub fn needs_frame(&self, now: f64) -> bool {
        self.moment(now).is_some()
    }
}

#[cfg(test)]
#[path = "rain_mask_tests.rs"]
mod tests;

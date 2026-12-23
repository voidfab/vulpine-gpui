//! A live plan card's numbers: an agent's steps ticking done one by one, the step under way sweeping its wedge, its
//! sub-steps unfolding beneath it and turning to their past tense as they finish, a finished step's check popping in
//! while its sub-steps fold away. A host hands [`Memory::observe`] the plan as it stands each draw; it answers how open,
//! turned and popped each part is, and whether a later frame differs.
//!
//! - **A card that opens is drawn whole.** What the first draw sees is not a change: a step already done shows its
//!   check, a sub-step already there is open. Only what changes after that moves.
//! - **0 frames at rest.** [`Headway::moving`] is true only while a share is on its way or a step works (its wedge
//!   sweeps, its words shimmer); a plan of waiting and done steps asks nothing.
//! - **Reduce Motion.** `still` lands every change at once and holds the wedge and the shimmer: nothing is asked.
//! - [`sweep`] and [`shimmer`] are pure functions of the clock (a gate or a capture pins it).
//!
//! Plain data, no toolkit and no colors: vulpine-gpui-components' `plan_run` draws it.

use std::collections::HashMap;

/// A sub-step's row opening, in seconds.
pub const UNFOLD_SECS: f64 = 0.34;
/// A finished step's sub-steps folding away, in seconds.
pub const FOLD_SECS: f64 = 0.30;
/// A sub-step's words crossfading to their past tense, in seconds.
pub const TENSE_SECS: f64 = 0.24;
/// A finished step's check popping in (a small overshoot, then landing), in seconds.
pub const POP_SECS: f64 = 0.42;
/// One turn of the working step's wedge, in seconds.
pub const SWEEP_SECS: f64 = 1.2;
/// One pass of the band of light across the working step's words, in seconds.
pub const SHIMMER_SECS: f64 = 1.8;

/// Where a step stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Standing {
    /// Not started.
    Waiting,
    /// Under way: its wedge sweeps, its sub-steps are open.
    Working,
    /// Finished: a check.
    Done,
    /// Not started, and it asks the person before it runs.
    Asks,
    /// Stopped short (blocked, incomplete): its sub-steps stay open to say where.
    Stuck,
}

impl Standing {
    /// Whether a step at this mark shows its sub-steps.
    pub const fn shows_lines(self) -> bool {
        matches!(self, Standing::Working | Standing::Stuck)
    }
}

/// One step as the host sees it this draw: a key stable across draws, its mark, and its sub-steps (each a key and
/// whether it finished).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepIn {
    pub key: String,
    pub mark: Standing,
    pub lines: Vec<(String, bool)>,
}

/// A sub-step this draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineOut {
    /// How open its row is (0 shut, 1 open).
    pub open: f32,
    /// How far its words have turned to the past tense (0 doing, 1 done).
    pub tense: f32,
}

/// A step this draw.
#[derive(Clone, Debug, PartialEq)]
pub struct StepOut {
    pub mark: Standing,
    /// The scale of its mark (1 at rest; a finished step's check starts small and overshoots a little).
    pub pop: f32,
    /// How open its block of sub-steps is (a finished step folds it away).
    pub lines_open: f32,
    pub lines: Vec<LineOut>,
}

/// The plan this draw.
#[derive(Clone, Debug, PartialEq)]
pub struct Headway {
    pub steps: Vec<StepOut>,
    /// Whether a later frame differs (the host asks for one).
    pub moving: bool,
}

/// When a step took its mark, and the mark before it.
#[derive(Clone, Copy, Debug)]
struct StepSeen {
    mark: Standing,
    was: Option<Standing>,
    since: f64,
}

/// When a sub-step was first seen, and when it finished.
#[derive(Clone, Copy, Debug)]
struct LineSeen {
    born: f64,
    finished: Option<f64>,
}

/// What a card remembers between draws (keyed by its steps' and sub-steps' keys; what leaves the plan is forgotten).
#[derive(Clone, Debug, Default)]
pub struct Memory {
    opened: bool,
    steps: HashMap<String, StepSeen>,
    lines: HashMap<String, LineSeen>,
}

/// The ease-out cubic over `secs`, from `age` seconds after the change (1 once landed, 1 for a change never seen).
fn ease_out(age: f64, secs: f64) -> f32 {
    if !age.is_finite() || age >= secs {
        return 1.0;
    }
    let t = (age / secs).clamp(0.0, 1.0);
    (1.0 - (1.0 - t).powi(3)) as f32
}

/// A check's scale `age` seconds after its step finished: from 0.45 up past 1, then landing on 1 (ease-out-back).
fn pop_at(age: f64) -> f32 {
    if !age.is_finite() || age >= POP_SECS {
        return 1.0;
    }
    let t = (age / POP_SECS).clamp(0.0, 1.0) - 1.0;
    let (c1, c3) = (2.2, 3.2);
    let back = 1.0 + c3 * t.powi(3) + c1 * t.powi(2);
    (0.45 + 0.55 * back) as f32
}

impl Memory {
    /// The plan at `now` (seconds on the host's clock). `still` (Reduce Motion, a gate) lands every change at once.
    pub fn observe(&mut self, plan: &[StepIn], now: f64, still: bool) -> Headway {
        // What the first draw sees is not a change.
        let then = if self.opened { now } else { f64::NEG_INFINITY };
        self.opened = true;
        let mut moving = false;
        let mut steps = Vec::with_capacity(plan.len());
        for step in plan {
            let seen = self.steps.entry(step.key.clone()).or_insert(StepSeen {
                mark: step.mark,
                was: None,
                since: then,
            });
            if seen.mark != step.mark {
                *seen = StepSeen {
                    mark: step.mark,
                    was: Some(seen.mark),
                    since: now,
                };
            }
            if still {
                seen.since = f64::NEG_INFINITY;
            }
            let age = now - seen.since;
            let pop = if step.mark == Standing::Done {
                pop_at(age)
            } else {
                1.0
            };
            let lines_open = if step.mark.shows_lines() {
                1.0
            } else if seen.was.is_some_and(Standing::shows_lines) {
                1.0 - ease_out(age, FOLD_SECS)
            } else {
                0.0
            };
            let mut lines = Vec::with_capacity(step.lines.len());
            for (key, finished) in &step.lines {
                let line = self
                    .lines
                    .entry(format!("{}\u{1f}{key}", step.key))
                    .or_insert(LineSeen {
                        born: then,
                        finished: None,
                    });
                match (line.finished, *finished) {
                    // It turns from this draw (a first draw's has landed).
                    (None, true) => line.finished = Some(then),
                    (Some(_), false) => line.finished = None,
                    _ => {}
                }
                if still {
                    line.born = f64::NEG_INFINITY;
                    line.finished = line.finished.map(|_| f64::NEG_INFINITY);
                }
                let open = ease_out(now - line.born, UNFOLD_SECS);
                let tense = line
                    .finished
                    .map_or(0.0, |at| ease_out(now - at, TENSE_SECS));
                moving |= step.mark.shows_lines()
                    && (open < 1.0 || (line.finished.is_some() && tense < 1.0));
                lines.push(LineOut { open, tense });
            }
            moving |= pop != 1.0 || (lines_open > 0.0 && lines_open < 1.0);
            moving |= step.mark == Standing::Working && !still;
            steps.push(StepOut {
                mark: step.mark,
                pop,
                lines_open,
                lines,
            });
        }
        self.forget(plan);
        Headway { steps, moving }
    }

    /// Drops what left the plan.
    fn forget(&mut self, plan: &[StepIn]) {
        self.steps
            .retain(|key, _| plan.iter().any(|s| &s.key == key));
        self.lines.retain(|key, _| {
            plan.iter().any(|s| {
                key.strip_prefix(s.key.as_str())
                    .and_then(|rest| rest.strip_prefix('\u{1f}'))
                    .is_some_and(|line| s.lines.iter().any(|(k, _)| k == line))
            })
        });
    }

    /// How many steps and sub-steps it remembers (a host's or a test's check that nothing piles up).
    pub fn remembered(&self) -> (usize, usize) {
        (self.steps.len(), self.lines.len())
    }
}

/// The working step's wedge at `clock` seconds: the share of a turn it has swept (0 to below 1, then again).
pub fn sweep(clock: f64) -> f32 {
    if !clock.is_finite() {
        return 0.0;
    }
    (clock / SWEEP_SECS).rem_euclid(1.0) as f32
}

/// Where the band of light crossing the working step's words stands at `clock` seconds, as a share of the words'
/// width: from -0.3 (before the first letter) to 1.3 (past the last), then again; -1 when the clock is not a number.
pub fn shimmer(clock: f64) -> f32 {
    if !clock.is_finite() {
        return -1.0;
    }
    ((clock / SHIMMER_SECS).rem_euclid(1.0) * 1.6 - 0.3) as f32
}

#[cfg(test)]
#[path = "plan_run_tests.rs"]
mod tests;

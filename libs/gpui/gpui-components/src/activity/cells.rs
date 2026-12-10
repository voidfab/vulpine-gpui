//! The eleven activities and their cells: pure functions of an activity, a cell and a clock step (neko's
//! `NekoActivity`, MIT, Copyright (c) 2026 Neko contributors; the time is quantized to the clock's steps).

use super::clock::{REPRESENTATIVE, STEP_SECS};

/// What something is doing. Each has its own motion as well as its own colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Activity {
    Thinking,
    Analyzing,
    Reading,
    Creating,
    Debugging,
    Watching,
    NeedsYou,
    Ready,
    Done,
    Failed,
    Idle,
}

/// Every activity, in the order the gallery shows them.
pub const ALL: [Activity; 11] = [
    Activity::Thinking,
    Activity::Analyzing,
    Activity::Reading,
    Activity::Creating,
    Activity::Debugging,
    Activity::Watching,
    Activity::NeedsYou,
    Activity::Ready,
    Activity::Done,
    Activity::Failed,
    Activity::Idle,
];

/// A cell's brightness from 0 (unlit) to 1; `None` means the cell is not part of the glyph's shape.
pub type Cell = Option<f32>;

impl Activity {
    /// The word a screen reader and a row say.
    pub fn label(self) -> &'static str {
        match self {
            Activity::Thinking => "Thinking",
            Activity::Analyzing => "Analyzing",
            Activity::Reading => "Reading",
            Activity::Creating => "Creating",
            Activity::Debugging => "Checking",
            Activity::Watching => "Watching",
            Activity::NeedsYou => "Needs you",
            Activity::Ready => "Ready to review",
            Activity::Done => "Done",
            Activity::Failed => "Needs attention",
            Activity::Idle => "Waiting",
        }
    }

    /// Cells per side of the grid.
    pub fn grid(self) -> usize {
        match self {
            Activity::Reading | Activity::Debugging | Activity::Watching => 5,
            Activity::Thinking | Activity::Analyzing | Activity::Creating | Activity::Ready => 4,
            Activity::NeedsYou | Activity::Done | Activity::Failed | Activity::Idle => 3,
        }
    }

    /// Whether the glyph moves: settled states hold still, working states move.
    pub fn animates(self) -> bool {
        !matches!(
            self,
            Activity::Done | Activity::Idle | Activity::Failed | Activity::Ready
        )
    }

    /// Whether it moves for a viewer who may have asked for reduced motion (then nothing moves).
    pub fn moving(self, reduced: bool) -> bool {
        self.animates() && !reduced
    }

    /// The step a glyph draws: the clock's, or the one representative frame when it is settled or reduced.
    pub fn shown(self, step: u64, reduced: bool) -> u64 {
        if self.moving(reduced) {
            step
        } else {
            REPRESENTATIVE
        }
    }

    /// Cell (`x`, `y`) at clock step `step`.
    pub fn cell(self, x: usize, y: usize, step: u64) -> Cell {
        let t = step as f64 * STEP_SECS;
        let (xf, yf) = (x as f64, y as f64);
        let v = match self {
            Activity::Thinking => {
                // A pulse travelling down a staircase diagonal.
                if x.abs_diff(y) > 1 {
                    return None;
                }
                let phase = (t * 5.0) % 9.0 - 1.0;
                (1.0 - ((xf + yf) - phase).abs() / 2.4).max(0.08)
            }
            Activity::Analyzing => {
                // A scanner bar sweeping back and forth.
                let raw = (t * 4.0) % 6.0;
                let head = if raw < 3.0 { raw } else { 6.0 - raw };
                (1.0 - (xf - head).abs() / 1.7).max(0.08)
                    * if y == 0 || y == 3 { 0.75 } else { 1.0 }
            }
            Activity::Reading => {
                // Lines of text, read one cell at a time.
                if !y.is_multiple_of(2) || !(y < 4 || x < 3) {
                    return None;
                }
                let index = ((y / 2) * 5 + x) as f64;
                let cursor = (t * 9.0) % 17.0;
                if index > cursor {
                    0.0
                } else if cursor - index < 1.0 {
                    1.0
                } else {
                    0.55
                }
            }
            Activity::Creating => {
                // A staircase that builds step by step, then clears.
                const STEPS: [(usize, usize); 7] =
                    [(0, 3), (1, 3), (1, 2), (2, 2), (2, 1), (3, 1), (3, 0)];
                let index = STEPS.iter().position(|&p| p == (x, y))?;
                let built = (t * 6.0) as usize % (STEPS.len() + 4);
                if index > built {
                    0.0
                } else if index == built {
                    1.0
                } else {
                    0.62
                }
            }
            Activity::Debugging => {
                // A dense corner that flickers as it tests, fading toward the far edge.
                let distance = (x + (4 - y.min(4))) as f64;
                if distance > 6.0 {
                    return None;
                }
                let flicker = 0.45 + 0.55 * noise(x, y, (t * 7.0) as usize);
                (1.0 - distance / 7.0) * flicker
            }
            Activity::Watching => {
                // A light orbiting the edge, leaving a tail.
                let Some(ring) = ring_index(x, y, 5) else {
                    return (x == 2 && y == 2).then_some(0.25);
                };
                let head = (t * 10.0) % 16.0;
                let behind = (head - ring as f64 + 16.0) % 16.0;
                if behind < 8.0 {
                    1.0 - behind / 8.0
                } else {
                    0.05
                }
            }
            Activity::NeedsYou => {
                // A plus that breathes slowly, like a raised hand.
                if x != 1 && y != 1 {
                    return None;
                }
                let breath = 0.55 + 0.45 * (0.5 + 0.5 * (t * 2.4).sin());
                if x == 1 && y == 1 {
                    1.0
                } else {
                    breath
                }
            }
            Activity::Ready => {
                const CHECK: [(usize, usize); 5] = [(0, 2), (1, 3), (2, 2), (3, 1), (3, 0)];
                return CHECK.contains(&(x, y)).then_some(1.0);
            }
            Activity::Done => 1.0,
            Activity::Failed => {
                return (x == y || x + y == 2).then_some(1.0);
            }
            Activity::Idle => 0.18,
        };
        Some((v as f32).clamp(0.0, 1.0))
    }

    /// Every cell of the glyph, row by row (`grid` * `grid` entries).
    pub fn frame(self, step: u64) -> Vec<Cell> {
        let n = self.grid();
        (0..n)
            .flat_map(|y| (0..n).map(move |x| (x, y)))
            .map(|(x, y)| self.cell(x, y, step))
            .collect()
    }

    /// The activity a task status shows (a ticket's daemon status words, as neko's `forTask`).
    pub fn for_status(status: &str) -> Activity {
        match status {
            "Planning" => Activity::Thinking,
            "Building" => Activity::Creating,
            "Reviewing" => Activity::Debugging,
            "AwaitingApproval" => Activity::NeedsYou,
            "ReadyForReview" => Activity::Ready,
            "Completed" => Activity::Done,
            "Failed" => Activity::Failed,
            _ => Activity::Idle,
        }
    }
}

/// Position of a border cell going clockwise from the top-left, or `None` for an interior cell.
pub fn ring_index(x: usize, y: usize, size: usize) -> Option<usize> {
    let last = size - 1;
    if y == 0 {
        Some(x)
    } else if x == last {
        Some(last + y)
    } else if y == last {
        Some(2 * last + (last - x))
    } else if x == 0 {
        Some(3 * last + (last - y))
    } else {
        None
    }
}

/// Deterministic 0..1 noise so every frame is reproducible.
fn noise(x: usize, y: usize, frame: usize) -> f64 {
    let value = (((x * 127 + y * 311 + frame * 74) as f64) * 12.9898).sin() * 43758.5453;
    value - value.floor()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn key(frame: &[Cell]) -> Vec<i64> {
        frame
            .iter()
            .map(|c| c.map_or(-1, |v| (v * 1000.0) as i64))
            .collect()
    }

    #[test]
    fn every_glyph_draws_cells_within_range_at_every_step() {
        for activity in ALL {
            for step in 0..120 {
                let frame = activity.frame(step);
                assert_eq!(frame.len(), activity.grid().pow(2));
                let lit: Vec<f32> = frame.iter().flatten().copied().collect();
                assert!(!lit.is_empty(), "{activity:?} step {step}");
                assert!(lit.iter().all(|v| (0.0..=1.0).contains(v)), "{activity:?}");
            }
        }
    }

    #[test]
    fn working_glyphs_move_and_settled_ones_hold_still() {
        for activity in ALL {
            let frames: HashSet<Vec<i64>> =
                (0..40).map(|step| key(&activity.frame(step))).collect();
            assert_eq!(frames.len() > 1, activity.animates(), "{activity:?}");
        }
    }

    #[test]
    fn a_settled_or_reduced_glyph_shows_one_frame_and_does_not_move() {
        for activity in ALL {
            assert!(!activity.moving(true), "{activity:?} reduced");
            assert_eq!(activity.shown(500, true), activity.shown(3, true));
            assert_eq!(
                activity.shown(500, false) == activity.shown(3, false),
                !activity.animates()
            );
        }
    }

    #[test]
    fn the_cell_functions_are_pure() {
        for activity in ALL {
            assert_eq!(activity.frame(37), activity.frame(37), "{activity:?}");
        }
    }

    #[test]
    fn the_ring_visits_every_border_cell_once() {
        let mut ring: Vec<usize> = (0..5)
            .flat_map(|y| (0..5).filter_map(move |x| ring_index(x, y, 5)))
            .collect();
        ring.sort_unstable();
        assert_eq!(ring, (0..16).collect::<Vec<_>>());
    }

    #[test]
    fn statuses_map_to_activities() {
        for (status, want) in [
            ("Planning", Activity::Thinking),
            ("Building", Activity::Creating),
            ("Reviewing", Activity::Debugging),
            ("AwaitingApproval", Activity::NeedsYou),
            ("ReadyForReview", Activity::Ready),
            ("Completed", Activity::Done),
            ("Failed", Activity::Failed),
            ("Queued", Activity::Idle),
        ] {
            assert_eq!(Activity::for_status(status), want, "{status}");
        }
    }
}

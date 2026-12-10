//! Trace: a motion written down as a time/value table, so a test, a log or a coding agent sees the whole curve without
//! a screen, and a golden test diffs it line by line. One row per step, the time in ms, one column per channel, and
//! `settled` on the row where the motion came to rest (the trace stops there: settled is the same signal that stops a
//! host's frames). A trace holds at most [`MOST_ROWS`] rows, settled or not.
//!
//! After ginga's `Trace` (MIT OR Apache-2.0, Copyright (c) 2026 the ginga authors; taken under MIT, the notice in
//! `LICENSE-ginga` beside this crate), re-derived over this crate's motions with times in seconds on the caller's
//! clock. The trait is open: a host's own motion implements [`Traceable`] and prints the same.

use std::fmt;

use crate::coast::{Glide, Throw};
use crate::presence::Presence;
use crate::spring::Spring;
use crate::timeline::{Keyframes, Tween};

/// A trace stops after this many rows, settled or not.
pub const MOST_ROWS: usize = 2_000;

/// One row: the time (seconds), each channel's value, and whether the motion has come to rest.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub at: f64,
    pub values: Vec<f64>,
    pub settled: bool,
}

/// What a [`Trace`] can write down.
pub trait Traceable {
    /// The row for the time `at` (seconds).
    fn row(&self, at: f64) -> Row;

    /// A name for each channel; none prints one `value` header over them all.
    fn columns(&self) -> Vec<&'static str> {
        Vec::new()
    }
}

/// A motion's value at regular times, as rows of text.
#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    columns: Vec<&'static str>,
    rows: Vec<Row>,
}

impl Trace {
    /// Reads `motion` every `step` seconds from `from` until it settles (a step under a millisecond counts as one).
    pub fn of(motion: &impl Traceable, from: f64, step: f64) -> Trace {
        let step = if step.is_finite() {
            step.max(0.001)
        } else {
            0.001
        };
        let mut rows = Vec::new();
        for k in 0..MOST_ROWS {
            let row = motion.row(from + k as f64 * step);
            let settled = row.settled;
            rows.push(row);
            if settled {
                break;
            }
        }
        Trace {
            columns: motion.columns(),
            rows,
        }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Keeps the first `rows` rows (a motion about to change course).
    pub fn truncate(&mut self, rows: usize) {
        self.rows.truncate(rows);
    }

    /// Adds `later`'s rows after this trace's own, to write down a motion that changed course.
    ///
    /// # Panics
    ///
    /// When `later` names other columns: its rows would print under the wrong names.
    pub fn extend(&mut self, later: Trace) {
        assert_eq!(
            self.columns, later.columns,
            "the later trace names other columns; print the two traces one after another"
        );
        self.rows.extend(later.rows);
    }
}

impl fmt::Display for Trace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:<6}", "ms")?;
        if self.columns.is_empty() {
            if self.rows.iter().any(|row| !row.values.is_empty()) {
                write!(f, "  {:>10}", "value")?;
            }
        } else {
            for column in &self.columns {
                write!(f, "  {column:>10}")?;
            }
        }
        writeln!(f)?;
        for row in &self.rows {
            write!(f, "{:<6}", (row.at * 1000.0).round() as i64)?;
            for value in &row.values {
                // -0.000 prints as 0.000.
                let value = if value.abs() < 0.0005 { 0.0 } else { *value };
                write!(f, "  {value:>10.3}")?;
            }
            writeln!(f, "{}", if row.settled { "  settled" } else { "" })?;
        }
        Ok(())
    }
}

impl Traceable for Spring {
    fn row(&self, at: f64) -> Row {
        let settled = self.is_settled(at);
        Row {
            at,
            values: vec![if settled {
                self.target()
            } else {
                self.position(at)
            }],
            settled,
        }
    }
}

impl Traceable for Tween {
    fn row(&self, at: f64) -> Row {
        Row {
            at,
            values: vec![self.value(at)],
            settled: self.is_done(at),
        }
    }
}

impl Traceable for Keyframes {
    fn row(&self, at: f64) -> Row {
        Row {
            at,
            values: vec![self.value(at)],
            settled: self.is_done(at),
        }
    }
}

impl Traceable for Presence {
    fn row(&self, at: f64) -> Row {
        Row {
            at,
            values: vec![self.amount(at)],
            settled: !self.needs_frame(at),
        }
    }
}

impl Traceable for Glide {
    fn row(&self, at: f64) -> Row {
        Row {
            at,
            values: vec![self.position(at)],
            settled: self.is_settled(at),
        }
    }
}

impl Traceable for Throw {
    fn row(&self, at: f64) -> Row {
        Row {
            at,
            values: vec![self.position(at)],
            settled: self.is_settled(at),
        }
    }
}

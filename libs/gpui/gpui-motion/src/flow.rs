//! Choreography: whole animations composed as data and read as a pure function of time, after Motion Canvas's `flow`
//! (MIT; the algebra of sequence, all, any, chain, delay and loopFor re-derived, no code ported).
//!
//! A [`Choreography`] is a value: a [`Choreography::Move`] eases one output slot from one number to another, [`Choreography::Wait`] holds,
//! and [`Choreography::Seq`], [`Choreography::All`], [`Choreography::Any`], [`Choreography::Stagger`] and [`Choreography::LoopFor`] compose them. Nothing runs:
//! [`Choreography::at`] writes every slot a started move has reached at a time, and [`Choreography::duration`] says when the whole
//! flow comes to rest, so a host asks frames only while `t` is short of it ([`Choreography::needs_frame`]) and none at rest.
//! The same time always draws the same frame (a gate or a film scrubs it).
//!
//! - `Seq` plays its parts one after another; its length is their sum.
//! - `All` plays them together and ends with the longest.
//! - `Any` plays them together and ends with the first to end: the others stop where they stand then.
//! - `Stagger(gap, parts)` starts part `i` at `i × gap` without waiting for the one before, and ends with the last to
//!   end (Motion Canvas's `sequence`: six cards entering one after another).
//! - `LoopFor(secs, part)` plays `part` again and again while `secs` have not passed; the play under way when they pass
//!   finishes, so the flow rests on `part`'s end pose (Motion Canvas's documented overrun) and lasts a whole number of
//!   plays.
//!
//! A slot no started move has touched is left as the caller set it. Library-shaped: numbers in, no toolkit.

use crate::easing::Easing;

/// One composed animation (see the module).
#[derive(Clone, Debug, PartialEq)]
pub enum Choreography {
    /// Slot `slot` eased from `from` to `to` over `secs` on `easing`.
    Move {
        slot: usize,
        from: f64,
        to: f64,
        secs: f64,
        easing: Easing,
    },
    /// Nothing moves for this many seconds.
    Wait(f64),
    /// The parts one after another.
    Seq(Vec<Choreography>),
    /// The parts together, until the longest ends.
    All(Vec<Choreography>),
    /// The parts together, until the first ends.
    Any(Vec<Choreography>),
    /// Part `i` starts at `i ×` the gap (seconds), each without waiting for the last.
    Stagger(f64, Vec<Choreography>),
    /// The part played over and over until the seconds pass; the last play finishes.
    LoopFor(f64, Box<Choreography>),
}

impl Choreography {
    /// A move of `slot` from `from` to `to` over `secs` seconds on `easing`.
    pub fn tween(slot: usize, from: f64, to: f64, secs: f64, easing: Easing) -> Choreography {
        Choreography::Move {
            slot,
            from,
            to,
            secs: secs.max(0.0),
            easing,
        }
    }

    /// How long the flow runs, seconds; `None` never (no part here runs forever, but a host's own leaf might: kept for
    /// the algebra, `LoopFor` over nothing that moves is `Some(0)`).
    pub fn duration(&self) -> Option<f64> {
        match self {
            Choreography::Move { secs, .. } => Some(secs.max(0.0)),
            Choreography::Wait(secs) => Some(secs.max(0.0)),
            Choreography::Seq(parts) => parts.iter().map(Choreography::duration).sum(),
            Choreography::All(parts) => parts
                .iter()
                .map(Choreography::duration)
                .try_fold(0.0_f64, |m, d| d.map(|d| m.max(d))),
            Choreography::Any(parts) => parts
                .iter()
                .filter_map(Choreography::duration)
                .reduce(f64::min)
                .or_else(|| parts.is_empty().then_some(0.0)),
            Choreography::Stagger(gap, parts) => {
                parts.iter().enumerate().try_fold(0.0_f64, |m, (i, part)| {
                    part.duration().map(|d| m.max(gap.max(0.0) * i as f64 + d))
                })
            }
            Choreography::LoopFor(secs, part) => {
                let one = part.duration()?;
                if one <= 0.0 {
                    return Some(0.0);
                }
                // A hair under a whole count is that count (0.9 / 0.3 is 3.0000000000000004 in floats).
                let plays = (secs.max(0.0) / one - 1e-9).ceil().max(1.0);
                Some(plays * one)
            }
        }
    }

    /// Writes into `out` every slot a started move has reached at `t` seconds since the flow began (a slot past the
    /// end of `out` is skipped). Before 0 nothing has started.
    pub fn at(&self, t: f64, out: &mut [f64]) {
        if t < 0.0 {
            return;
        }
        match self {
            Choreography::Move {
                slot,
                from,
                to,
                secs,
                easing,
            } => {
                let p = if *secs <= 0.0 {
                    1.0
                } else {
                    (t / secs).clamp(0.0, 1.0)
                };
                if let Some(v) = out.get_mut(*slot) {
                    *v = if p >= 1.0 {
                        *to
                    } else {
                        from + (to - from) * easing.apply(p)
                    };
                }
            }
            Choreography::Wait(_) => {}
            Choreography::Seq(parts) => {
                let mut start = 0.0;
                for part in parts {
                    if t < start {
                        break;
                    }
                    part.at(t - start, out);
                    match part.duration() {
                        Some(d) => start += d,
                        None => break,
                    }
                }
            }
            Choreography::All(parts) => parts.iter().for_each(|part| part.at(t, out)),
            Choreography::Any(parts) => {
                let t = self.duration().map_or(t, |end| t.min(end));
                parts.iter().for_each(|part| part.at(t, out));
            }
            Choreography::Stagger(gap, parts) => {
                for (i, part) in parts.iter().enumerate() {
                    let start = gap.max(0.0) * i as f64;
                    if t >= start {
                        part.at(t - start, out);
                    }
                }
            }
            Choreography::LoopFor(_, part) => {
                let (Some(one), Some(end)) = (part.duration(), self.duration()) else {
                    return part.at(t, out);
                };
                // A hair under the end is the end (3 × 0.4 is 1.2000000000000002 in floats).
                if one <= 0.0 || t >= end - 1e-9 {
                    return part.at(one.max(0.0), out);
                }
                part.at(t % one, out);
            }
        }
    }

    /// Whether a host should ask another frame at `t`: only while the flow has not come to rest.
    pub fn needs_frame(&self, t: f64) -> bool {
        self.duration().is_none_or(|end| t < end)
    }
}

#[cfg(test)]
#[path = "flow_tests.rs"]
mod tests;

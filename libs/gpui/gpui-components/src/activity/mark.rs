//! The 3 by 3 progress mark: dots that ripple while work runs, fill the ring with progress, dip while waiting or settle
//! into a shape (ELYTerminal's `sessions/orb.rs`, MIT, Copyright (c) 2026 ELYTerminal contributors), on the shared
//! 80 ms clock.

use std::cmp::Ordering;
use std::f64::consts::TAU;
use std::time::Duration;

use super::clock::{steps_in, STEP_SECS};

/// What a mark shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// A ripple from the centre; with progress (percent), the outer ring fills clockwise from the top.
    Working(Option<u8>),
    /// Lit, with two quick dips.
    Waiting,
    /// A program's error, or a failed last command.
    Error,
    Done,
    Idle,
}

/// A mark: a look, the clock's step and how many steps the look has been shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub look: Status,
    pub step: u64,
    pub held: u64,
}

/// One ripple, in seconds, and how far a dot one dot out from the centre lags it.
const RIPPLE: f64 = 1.2;
const LAG: f64 = 0.3;
/// Steps in one round of a waiting mark's dips.
const BLINK: u64 = 20;
/// A working dot at its lowest, a waiting mark in a dip, and a dot outside a settled shape.
pub const DIM: f32 = 0.35;
pub const DIP: f32 = 0.25;
pub const FAINT: f32 = 0.12;
/// Steps a settled shape's dot takes to light, and between one dot and the next.
const FADE: u64 = 2;
const STAGGER: u64 = 1;
/// The outer ring clockwise from the top, then the centre: the order progress fills.
pub const FILL: [usize; 9] = [1, 2, 5, 8, 7, 6, 3, 0, 4];

/// A settled look's dots in the order they light, and how bright they end; none for a look that keeps moving.
fn shape(look: Status) -> Option<(&'static [usize], f32)> {
    match look {
        Status::Working(_) | Status::Waiting => None,
        Status::Error => Some((&[0, 4, 8, 2, 6], 1.0)),
        Status::Done => Some((&[3, 7, 5, 2], 1.0)),
        Status::Idle => Some((&FILL[..8], 0.6)),
    }
}

/// A dot's brightness `t` seconds into its ripple.
fn crest(t: f64) -> f32 {
    let wave = 0.5 + 0.5 * (TAU * t / RIPPLE).cos();
    DIM + (1.0 - DIM) * wave as f32
}

impl Mark {
    pub fn new(look: Status, step: u64, held: u64) -> Mark {
        Mark { look, step, held }
    }

    /// A mark whose clock is a duration (the original's shape).
    pub fn at(look: Status, clock: Duration, held: Duration) -> Mark {
        Mark::new(look, steps_in(clock), steps_in(held))
    }

    /// Each dot's opacity, row by row.
    pub fn dots(self) -> [f32; 9] {
        let t = self.step as f64 * STEP_SECS;
        let mut levels = [DIM; 9];
        match self.look {
            Status::Working(None) => {
                for (dot, level) in levels.iter_mut().enumerate() {
                    let (x, y) = ((dot % 3) as f64 - 1.0, (dot / 3) as f64 - 1.0);
                    *level = crest(t - x.hypot(y) * LAG);
                }
            }
            Status::Working(Some(progress)) => {
                let filled = (usize::from(progress) * FILL.len() / 100).min(FILL.len() - 1);
                for (rank, &dot) in FILL.iter().enumerate() {
                    levels[dot] = match rank.cmp(&filled) {
                        Ordering::Less => 1.0,
                        Ordering::Equal => crest(t),
                        Ordering::Greater => DIM,
                    };
                }
            }
            Status::Waiting => {
                let dip = matches!(self.step % BLINK, 0 | 1 | 4 | 5);
                levels = [if dip { DIP } else { 1.0 }; 9];
            }
            settled => {
                let (shape, bright) = shape(settled).expect("a settled look has a shape");
                levels = [FAINT; 9];
                for (rank, &dot) in shape.iter().enumerate() {
                    let lit = self.held.saturating_sub(rank as u64 * STAGGER).min(FADE) as f32
                        / FADE as f32;
                    levels[dot] = bright * lit + FAINT * (1.0 - lit);
                }
            }
        }
        levels
    }

    /// Whether the mark still changes: work and waiting always, a settled shape until it is drawn; never under
    /// Reduce Motion (then it shows the finished frame).
    pub fn moving(self, reduced: bool) -> bool {
        !reduced
            && shape(self.look)
                .is_none_or(|(s, _)| self.held < (s.len() as u64 - 1) * STAGGER + FADE)
    }

    /// The mark under Reduce Motion: the settled shape drawn, a moving look at one representative step.
    pub fn reduced(self) -> Mark {
        Mark {
            step: super::clock::REPRESENTATIVE,
            held: u64::MAX / 2,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dots(look: Status, step: u64, held: u64) -> [f32; 9] {
        Mark::new(look, step, held).dots()
    }

    #[test]
    fn work_ripples_from_the_centre_to_the_edges_then_the_corners() {
        let levels = |steps| dots(Status::Working(None), steps, 0);
        let peak = |dot: usize| {
            (0..15)
                .max_by(|&a, &b| levels(a)[dot].total_cmp(&levels(b)[dot]))
                .expect("steps")
        };
        let (centre, edge, corner) = (peak(4), peak(1), peak(0));
        assert_eq!(centre, 0);
        assert!(centre < edge && edge < corner, "{centre} {edge} {corner}");
        assert_eq!(peak(3), edge, "every edge together");
        assert_eq!(peak(8), corner, "every corner together");
        assert!(
            levels(0)
                .iter()
                .zip(levels(15))
                .all(|(a, b)| (a - b).abs() < 1e-4),
            "one ripple every 15 steps"
        );
    }

    #[test]
    fn progress_fills_the_ring_clockwise_from_the_top_then_the_centre() {
        let lit = |progress, steps| dots(Status::Working(Some(progress)), steps, 0);
        let half = lit(50, 9);
        assert!([1, 2, 5, 8].iter().all(|&d| half[d] == 1.0), "{half:?}");
        assert!([6, 3, 0, 4].iter().all(|&d| half[d] == DIM), "{half:?}");
        assert!(lit(50, 0)[7] > half[7], "the next dot pulses");
        let full = lit(100, 9);
        assert!(FILL[..8].iter().all(|&d| full[d] == 1.0), "{full:?}");
        assert!(lit(100, 0)[4] > full[4], "then the centre pulses");
    }

    #[test]
    fn waiting_stays_lit_and_dips_twice() {
        let blink = |steps| dots(Status::Waiting, steps, 0);
        let dips: Vec<u64> = (0..20).filter(|&s| blink(s)[0] == DIP).collect();
        assert_eq!(dips, [0, 1, 4, 5]);
        assert_eq!(blink(2), [1.0; 9]);
    }

    #[test]
    fn a_settled_look_draws_its_shape_dot_by_dot_then_holds() {
        let done = |held| dots(Status::Done, 1000, held);
        assert_eq!(done(0), [FAINT; 9]);
        assert!(
            done(1)[3] > FAINT && done(1)[2] == FAINT,
            "drawn from its left end"
        );
        let drawn = done(5);
        let check = [3, 7, 5, 2];
        assert!((0..9).all(|d| drawn[d] == if check.contains(&d) { 1.0 } else { FAINT }));
        assert_eq!(done(500), drawn);
        let moves = |look, held| Mark::new(look, 0, held).moving(false);
        assert!(moves(Status::Done, 4) && !moves(Status::Done, 5));
        assert!(!moves(Status::Idle, 9) && moves(Status::Idle, 8));
    }

    #[test]
    fn work_and_waiting_never_stop_unless_reduced() {
        for look in [
            Status::Working(None),
            Status::Working(Some(40)),
            Status::Waiting,
        ] {
            let m = Mark::new(look, 5, 1_000_000);
            assert!(m.moving(false), "{look:?}");
            assert!(!m.moving(true), "{look:?} reduced");
            assert!(!m.reduced().moving(false) || shape(look).is_none());
        }
    }
}

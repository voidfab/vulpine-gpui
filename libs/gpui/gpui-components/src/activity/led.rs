//! LED matrix activity glyphs: a 7 by 7 grid of round LEDs whose lit dots say what something is doing: thinking,
//! searching, translating, sorting, deploying, done, and more ways of saying thinking (written for this kit, after a
//! dot-matrix status pill seen as a design reference). The unlit LEDs stay visible as a dim grid, as on a real
//! dot-matrix panel; the lit ones glow in the activity's tint with a white-hot core.
//!
//! Pure, like [`super::cells`]: a pattern and a clock step in, 49 brightnesses out ([`LedPattern::frame`]). Every pattern
//! moves on the kit's shared 80 ms clock ([`super::clock`]), so a page of LED glyphs draws once a step, and a settled
//! pattern (or any under Reduce Motion) draws one representative frame ([`LedPattern::shown`]) and asks for nothing.
//! [`LedPattern::of`] draws the eleven [`Activity`] glyphs in LEDs, so a host can offer either look for the same states.
//! [`super::pill`] paints them and puts them in the pill.

use super::cells::Activity;
use super::clock::{REPRESENTATIVE, STEP_SECS};

/// LEDs per side.
pub const SIDE: usize = 7;

/// One frame: the brightness of each LED from 0 (unlit, still drawn dim) to 1, row by row.
pub type LedLevels = [f32; SIDE * SIDE];

/// What the LEDs draw. Each has its own motion as well as the tint its host gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LedPattern {
    /// Thinking: a constellation of stars that twinkle in and out.
    Constellation,
    /// Searching: a light wandering the grid with a short tail.
    Scan,
    /// Translating: one letterform dissolving into another and back.
    Morph,
    /// Sorting: seven bars bubble-sorted one comparison a step, the compared pair white-hot.
    Bars,
    /// Deploying: a light climbing a column off a launch pad and bursting at the top.
    Rise,
    /// Done: a check drawn on stroke by stroke, then held.
    Check,
    /// Thinking, another way: a light orbiting a ring with a fading tail.
    Orbit,
    /// Thinking, another way: four lights turning on a diamond around a dim core.
    Diamond,
    /// Thinking, another way: an arc that turns and breathes its length.
    Arc,
    /// Thinking, another way: a snake running the border.
    Sweep,
    /// Thinking, another way: a pulse running out along a plus.
    Pulse,
    /// Needs you: an exclamation mark that breathes.
    Alert,
    /// Failed: a cross, held.
    Cross,
    /// Idle: one dim ember in the middle, held.
    Ember,
}

/// Every pattern, in the order a gallery shows them.
pub const ALL: [LedPattern; 14] = [
    LedPattern::Constellation,
    LedPattern::Scan,
    LedPattern::Morph,
    LedPattern::Bars,
    LedPattern::Rise,
    LedPattern::Check,
    LedPattern::Orbit,
    LedPattern::Diamond,
    LedPattern::Arc,
    LedPattern::Sweep,
    LedPattern::Pulse,
    LedPattern::Alert,
    LedPattern::Cross,
    LedPattern::Ember,
];

/// The ways of saying "thinking": the constellation and five more.
pub const THINKING: [LedPattern; 6] = [
    LedPattern::Constellation,
    LedPattern::Orbit,
    LedPattern::Diamond,
    LedPattern::Arc,
    LedPattern::Sweep,
    LedPattern::Pulse,
];

/// The letterforms [`LedPattern::Morph`] dissolves between: a Latin A and an ideograph-like mark.
const LATIN: [&str; SIDE] = [
    "..###..", ".#...#.", "#.....#", "#######", "#.....#", "#.....#", "#.....#",
];
const IDEOGRAPH: [&str; SIDE] = [
    "...#...", "#######", ".#...#.", "..#.#..", "...#...", "..#.#..", "##...##",
];

/// The check's stroke, in drawing order: the short arm down, the long arm up.
const CHECK: [(usize, usize); 7] = [(0, 3), (1, 4), (2, 5), (3, 4), (4, 3), (5, 2), (6, 1)];

/// Steps a [`LedPattern::Check`] takes to draw on.
pub const CHECK_STEPS: u64 = CHECK.len() as u64;

/// Steps of one sorting round: 21 comparisons, then the sorted bars held.
const SORT_COMPARES: u64 = 21;
const SORT_ROUND: u64 = SORT_COMPARES + 8;

/// Steps of one morph cycle: hold, dissolve, hold, dissolve back.
const MORPH_CYCLE: u64 = 32;

impl LedPattern {
    /// The pattern's name in a picker.
    pub fn word(self) -> &'static str {
        match self {
            LedPattern::Constellation => "Constellation",
            LedPattern::Scan => "Scan",
            LedPattern::Morph => "Morph",
            LedPattern::Bars => "Bars",
            LedPattern::Rise => "Rise",
            LedPattern::Check => "Check",
            LedPattern::Orbit => "Orbit",
            LedPattern::Diamond => "Diamond",
            LedPattern::Arc => "Arc",
            LedPattern::Sweep => "Sweep",
            LedPattern::Pulse => "Pulse",
            LedPattern::Alert => "Alert",
            LedPattern::Cross => "Cross",
            LedPattern::Ember => "Ember",
        }
    }

    /// How the LEDs draw one of the eleven activities (the same states as the pixel glyphs).
    pub fn of(activity: Activity) -> LedPattern {
        match activity {
            Activity::Thinking => LedPattern::Constellation,
            Activity::Analyzing => LedPattern::Bars,
            Activity::Reading => LedPattern::Scan,
            Activity::Creating => LedPattern::Rise,
            Activity::Debugging => LedPattern::Pulse,
            Activity::Watching => LedPattern::Orbit,
            Activity::NeedsYou => LedPattern::Alert,
            Activity::Ready | Activity::Done => LedPattern::Check,
            Activity::Failed => LedPattern::Cross,
            Activity::Idle => LedPattern::Ember,
        }
    }

    /// Whether the pattern moves: a settled one holds still (a check draws on once, as an entrance, then holds).
    pub fn animates(self) -> bool {
        !matches!(
            self,
            LedPattern::Check | LedPattern::Cross | LedPattern::Ember
        )
    }

    /// Whether it moves for a viewer who may have asked for reduced motion (then nothing moves).
    pub fn moving(self, reduced: bool) -> bool {
        self.animates() && !reduced
    }

    /// The step a pattern draws: the clock's, or the one representative frame when it is settled or reduced.
    pub fn shown(self, step: u64, reduced: bool) -> u64 {
        if self.moving(reduced) {
            step
        } else {
            REPRESENTATIVE
        }
    }

    /// LED (`x`, `y`) at clock step `step`, 0 to 1.
    pub fn cell(self, x: usize, y: usize, step: u64) -> f32 {
        let t = step as f64 * STEP_SECS;
        let v: f64 = match self {
            LedPattern::Constellation => {
                let (epoch, into) = (step / 5, (step % 5) as f64 / 5.0);
                let star = |e: u64| {
                    let h = hash(x, y, e);
                    if h < 0.38 {
                        0.35 + 1.7 * h
                    } else {
                        0.0
                    }
                };
                star(epoch) * (1.0 - into) + star(epoch + 1) * into
            }
            LedPattern::Scan => {
                const TAIL: [f64; 6] = [1.0, 0.7, 0.5, 0.35, 0.22, 0.12];
                let mut v: f64 = 0.0;
                for (behind, level) in TAIL.iter().enumerate() {
                    if let Some(k) = step.checked_sub(behind as u64)
                        && wander(k) == (x, y)
                    {
                        v = v.max(*level);
                    }
                }
                v
            }
            LedPattern::Morph => {
                let s = step % MORPH_CYCLE;
                let (from, to, start) = if s < 16 {
                    (&LATIN, &IDEOGRAPH, 12)
                } else {
                    (&IDEOGRAPH, &LATIN, 28)
                };
                let progress = (s as f64 - start as f64 + 1.0) / 5.0;
                let switched = progress > 0.0 && hash(x, y, 0) < progress;
                let shape = if switched { to } else { from };
                if lit(shape, x, y) {
                    if switched && progress < 1.0 {
                        1.0
                    } else {
                        0.9
                    }
                } else {
                    0.0
                }
            }
            LedPattern::Bars => {
                let (heights, compared) = bars(step);
                let h = heights[x] as usize;
                if y + h < SIDE {
                    0.0
                } else if compared.is_some_and(|(a, b)| a == x || b == x) {
                    1.0
                } else if y + h == SIDE {
                    0.85
                } else {
                    0.55
                }
            }
            LedPattern::Rise => {
                let k = step % 10;
                if y == SIDE - 1 {
                    if x == 3 {
                        0.7
                    } else {
                        0.3
                    }
                } else if k < 6 {
                    let head = SIDE - 2 - k as usize;
                    if x != 3 || y < head {
                        0.0
                    } else if y == head {
                        1.0
                    } else {
                        0.4
                    }
                } else {
                    // The burst at the top, fading over four steps.
                    let fade = 1.0 - (k - 6) as f64 / 4.0;
                    match (x.abs_diff(3), y) {
                        (0, 0) => fade,
                        (1, 0) | (0, 1) => 0.6 * fade,
                        (1, 1) | (2, 0) => 0.3 * fade,
                        _ => 0.0,
                    }
                }
            }
            LedPattern::Check => match CHECK.iter().position(|&p| p == (x, y)) {
                Some(i) if (i as u64) < step => 0.9,
                Some(i) if i as u64 == step => 1.0,
                _ => 0.0,
            },
            LedPattern::Orbit => {
                let Some(angle) = ring_angle(x, y) else {
                    return 0.0;
                };
                let behind = (t * 4.2 - angle).rem_euclid(std::f64::consts::TAU);
                if behind < 2.6 {
                    1.0 - behind / 2.6
                } else {
                    0.0
                }
            }
            LedPattern::Diamond => {
                if (x, y) == (3, 3) {
                    0.35
                } else {
                    let at = |k: u64| {
                        let turn = k as f64 * std::f64::consts::FRAC_PI_8;
                        (0..4).any(|i| {
                            let a = turn + i as f64 * std::f64::consts::FRAC_PI_2;
                            (
                                (3.0 + 2.2 * a.cos()).round() as usize,
                                (3.0 + 2.2 * a.sin()).round() as usize,
                            ) == (x, y)
                        })
                    };
                    if at(step) {
                        1.0
                    } else if step > 0 && at(step - 1) {
                        0.4
                    } else {
                        0.0
                    }
                }
            }
            LedPattern::Arc => {
                let Some(angle) = ring_angle(x, y) else {
                    return 0.0;
                };
                let length = 1.4 + 1.6 * (0.5 + 0.5 * (t * 3.0).sin());
                let behind = (t * 2.6 - angle).rem_euclid(std::f64::consts::TAU);
                if behind < length {
                    if behind < 0.5 || length - behind < 0.5 {
                        0.6
                    } else {
                        1.0
                    }
                } else {
                    0.0
                }
            }
            LedPattern::Sweep => {
                const SNAKE: [f64; 6] = [1.0, 0.8, 0.6, 0.45, 0.3, 0.18];
                let Some(at) = super::cells::ring_index(x, y, SIDE) else {
                    return 0.0;
                };
                let around = 4 * (SIDE as u64 - 1);
                let behind = (step % around + around - at as u64) % around;
                SNAKE.get(behind as usize).copied().unwrap_or(0.0)
            }
            LedPattern::Pulse => {
                if x != 3 && y != 3 {
                    return 0.0;
                }
                let distance = (x.abs_diff(3) + y.abs_diff(3)) as f64;
                let wave = (t * 6.0) % 5.0;
                let v = (1.0 - (distance - wave).abs() / 1.5).max(0.12);
                if distance == 0.0 {
                    v.max(0.5)
                } else {
                    v
                }
            }
            LedPattern::Alert => {
                if x != 3 || y == 5 {
                    return 0.0;
                }
                0.55 + 0.45 * (0.5 + 0.5 * (t * 2.4).sin())
            }
            LedPattern::Cross => {
                if (1..SIDE - 1).contains(&x) && (x == y || x + y == SIDE - 1) {
                    1.0
                } else {
                    0.0
                }
            }
            LedPattern::Ember => {
                if (x, y) == (3, 3) {
                    0.35
                } else {
                    0.0
                }
            }
        };
        (v as f32).clamp(0.0, 1.0)
    }

    /// Every LED at step `step`, row by row.
    pub fn frame(self, step: u64) -> LedLevels {
        let mut out = [0.0; SIDE * SIDE];
        for (i, v) in out.iter_mut().enumerate() {
            *v = self.cell(i % SIDE, i / SIDE, step);
        }
        out
    }
}

/// Whether a letterform lights LED (`x`, `y`).
fn lit(shape: &[&str; SIDE], x: usize, y: usize) -> bool {
    shape[y].as_bytes()[x] == b'#'
}

/// The angle (radians, 0 to a full turn) of an LED on the ring around the centre, or `None` off it.
fn ring_angle(x: usize, y: usize) -> Option<f64> {
    let (dx, dy) = (x as f64 - 3.0, y as f64 - 3.0);
    let r = (dx * dx + dy * dy).sqrt();
    (2.2..=3.3)
        .contains(&r)
        .then(|| dy.atan2(dx).rem_euclid(std::f64::consts::TAU))
}

/// Where the searching light is at step `k`: a Lissajous walk across the grid.
fn wander(k: u64) -> (usize, usize) {
    let t = k as f64 * STEP_SECS;
    let x = (3.0 + 3.0 * (t * 2.3).sin()).round();
    let y = (3.0 + 3.0 * (t * 1.7 + 0.9).sin()).round();
    (x as usize, y as usize)
}

/// The bars at step `step`: each column's height (1 to 7) and the pair being compared, if any.
fn bars(step: u64) -> ([u8; SIDE], Option<(usize, usize)>) {
    let (round, k) = (step / SORT_ROUND, step % SORT_ROUND);
    let mut heights = shuffled(round);
    let mut done = 0;
    for pass in 0..SIDE - 1 {
        for j in 0..SIDE - 1 - pass {
            if done == k {
                return (heights, Some((j, j + 1)));
            }
            if heights[j] > heights[j + 1] {
                heights.swap(j, j + 1);
            }
            done += 1;
        }
    }
    (heights, None)
}

/// Heights 1 to 7 in a round's own order (a Fisher-Yates shuffle on the deterministic hash).
fn shuffled(round: u64) -> [u8; SIDE] {
    let mut out = [1, 2, 3, 4, 5, 6, 7];
    for i in (1..SIDE).rev() {
        let j = (hash(i, 7, round) * (i + 1) as f64) as usize;
        out.swap(i, j.min(i));
    }
    out
}

/// Deterministic 0..1 noise from integers (no floating sine), the same on every machine.
fn hash(x: usize, y: usize, e: u64) -> f64 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ e.wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
#[path = "led_tests.rs"]
mod tests;

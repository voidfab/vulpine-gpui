//! How content that was loading appears, without a flash. A panel asks [`plan`] once, when its
//! answer lands, with what it knows ([`RevealContext`]: how long the reader waited, whether they just typed or
//! clicked, whether this is a refetch, how tall the content is and in how many pieces) and draws what it says:
//!
//! - an answer that came in under [`HOLD_SKELETON_MS`] never showed a skeleton, and appears at once ([`RevealPlan::Instant`]);
//! - after input in the last [`INPUT_QUIET_MS`], or for a refetch, no staged reveal: one quick fade
//!   ([`REFETCH_FADE_MS`]);
//! - content taller than [`CROSSFADE_SCREENS`] screens crossfades instead of wiping ([`RevealPlan::Crossfade`]);
//! - small content (under [`SMALL_HEIGHT`] points, or [`FEW_PIECES`] pieces or fewer) fades in together;
//! - anything else reveals top to bottom, piece by piece ([`RevealPlan::Sequence`]).
//!
//! Reveals that land within [`GROUP_MS`] of each other share one top-to-bottom order ([`group`]); a staged reveal
//! that drops frames finishes as a crossfade ([`stalled`]). An entrance may change opacity and translation only,
//! never layout. [`Shimmer`] is the skeleton's light: its band crosses at the same speed in points at every width
//! (paced against a [`REFERENCE_PX`] line), at most [`BAND_MAX_PX`] wide, slanted, and it asks frames only while
//! something loads.
//!
//! Pure: no GPUI, no clock of its own. The numbers and rules are after skullet (MIT, Copyright (c) skullet
//! contributors; packages/skullet/src/lib/plan.ts:69-111, 291-390 and lib/shimmer.ts:6-49), re-derived in Rust; no code is taken.

/// A skeleton up for less than this is held back: the content appears at once instead (ms).
pub const HOLD_SKELETON_MS: f64 = 150.0;
/// A refetch's content fades in over this (ms).
pub const REFETCH_FADE_MS: f32 = 120.0;
/// Reveals landing within this of each other share one top-to-bottom order (ms).
pub const GROUP_MS: f64 = 150.0;
/// Input this recent means no staged reveal (ms).
pub const INPUT_QUIET_MS: f64 = 400.0;
/// Content taller than this many screens crossfades instead of wiping.
pub const CROSSFADE_SCREENS: f32 = 1.5;
/// Content shorter than this reveals all at once (points).
pub const SMALL_HEIGHT: f32 = 72.0;
/// Content in this many pieces or fewer reveals all at once.
pub const FEW_PIECES: usize = 3;
/// A plain reveal's fade (ms).
pub const FADE_MS: f32 = 200.0;
/// Each piece of a staged reveal starts this long after the one above it (ms).
pub const STAGGER_MS: f32 = 40.0;
/// Pieces past this many in a staged reveal start with the last staged one (no reveal runs past ~0.5 s).
pub const STAGED_MAX: usize = 12;
/// A frame gap longer than this during a wipe means it is dropping frames (ms).
pub const STALL_GAP_MS: f64 = 50.0;

/// What a panel knows when its answer lands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RevealContext {
    /// How long the reader waited for it (ms).
    pub waited_ms: f64,
    /// How long ago the reader last typed or clicked here, if they did (ms).
    pub input_ago_ms: Option<f64>,
    /// A refetch of something already shown.
    pub refetch: bool,
    /// The content's height and the screen's (points).
    pub height: f32,
    pub screen: f32,
    /// How many pieces (rows, cards) it is made of.
    pub pieces: usize,
    /// Reduce Motion: everything lands at once.
    pub reduced: bool,
}

impl Default for RevealContext {
    fn default() -> Self {
        RevealContext {
            waited_ms: 600.0,
            input_ago_ms: None,
            refetch: false,
            height: 400.0,
            screen: 800.0,
            pieces: 8,
            reduced: false,
        }
    }
}

/// How the content appears.
#[derive(Clone, Debug, PartialEq)]
pub enum RevealPlan {
    /// At once: no fade, no skeleton was shown.
    Instant,
    /// Every piece fades in together.
    Together { delay_ms: f32, dur_ms: f32 },
    /// The old content crossfades into the new.
    Crossfade { dur_ms: f32 },
    /// Top to bottom: each piece's start (ms after the answer); `None` for a piece that lands with no fade.
    Sequence(Vec<Option<f32>>),
}

/// Whether a skeleton is drawn yet after `waited_ms`: not before [`HOLD_SKELETON_MS`].
pub fn shows_skeleton(waited_ms: f64) -> bool {
    waited_ms >= HOLD_SKELETON_MS
}

/// The reveal for `c` (skullet's `planReveal` and `smart`).
pub fn plan(c: &RevealContext) -> RevealPlan {
    if c.reduced || !shows_skeleton(c.waited_ms) {
        return RevealPlan::Instant;
    }
    if c.input_ago_ms.is_some_and(|ago| ago < INPUT_QUIET_MS) || c.refetch {
        return RevealPlan::Together {
            delay_ms: 0.0,
            dur_ms: REFETCH_FADE_MS,
        };
    }
    if c.height > c.screen * CROSSFADE_SCREENS {
        return RevealPlan::Crossfade { dur_ms: FADE_MS };
    }
    if c.height < SMALL_HEIGHT || c.pieces <= FEW_PIECES {
        return RevealPlan::Together {
            delay_ms: 0.0,
            dur_ms: FADE_MS,
        };
    }
    RevealPlan::Sequence(
        (0..c.pieces)
            .map(|i| (i < STAGED_MAX).then_some(i as f32 * STAGGER_MS))
            .collect(),
    )
}

/// The group of each reveal, by when it landed (ms): a reveal within [`GROUP_MS`] of its group's first joins it, so
/// they share one top-to-bottom order; a later one starts a new group. Groups count from 0 in time order.
pub fn group(landed_ms: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..landed_ms.len()).collect();
    order.sort_by(|a, b| landed_ms[*a].total_cmp(&landed_ms[*b]));
    let mut out = vec![0; landed_ms.len()];
    let mut current: Option<(usize, f64)> = None;
    for i in order {
        let at = landed_ms[i];
        let g = match current {
            Some((g, first)) if at - first <= GROUP_MS => g,
            Some((g, _)) => {
                current = Some((g + 1, at));
                g + 1
            }
            None => {
                current = Some((0, at));
                0
            }
        };
        out[i] = g;
    }
    out
}

/// Whether a staged reveal is dropping frames (any gap over [`STALL_GAP_MS`]): it then finishes as a crossfade.
pub fn stalled(frame_gaps_ms: &[f64]) -> bool {
    frame_gaps_ms.iter().any(|gap| *gap > STALL_GAP_MS)
}

/// The width the shimmer's pace is set against (points).
pub const REFERENCE_PX: f32 = 1280.0;
/// The widest the band gets (points).
pub const BAND_MAX_PX: f32 = 320.0;
/// The band's slant from vertical (degrees).
pub const SLANT_DEG: f32 = 20.0;
/// The band's brightest level.
pub const PEAK: f32 = 0.85;
/// How many gradient stops a host draws the band with.
pub const STOPS: usize = 12;
/// The shimmer steps at most this often a second while loading.
pub const SHIMMER_HZ: f64 = 30.0;

/// The skeleton's light: one band crossing a line at the same speed in points whatever the line's width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shimmer {
    /// One crossing of a [`REFERENCE_PX`] line (ms).
    pub period_ms: f64,
}

impl Default for Shimmer {
    fn default() -> Self {
        Shimmer { period_ms: 1500.0 }
    }
}

impl Shimmer {
    /// The band's width on a line `width` wide: a quarter of it, at most [`BAND_MAX_PX`].
    pub fn band_px(self, width: f32) -> f32 {
        (width * 0.25).min(BAND_MAX_PX)
    }

    /// The band's speed (points a ms), the same at every width.
    pub fn speed(self) -> f32 {
        (REFERENCE_PX + 2.0 * BAND_MAX_PX) / self.period_ms as f32
    }

    /// One crossing of a line `width` wide (ms): longer for a wider line, so the speed holds.
    pub fn period_for(self, width: f32) -> f64 {
        // In f64 from the period itself (the f32 speed would put the reference width's crossing off by 30 ns).
        let reference = f64::from(REFERENCE_PX + 2.0 * BAND_MAX_PX);
        f64::from(width + 2.0 * self.band_px(width)) * self.period_ms / reference
    }

    /// The band's center at `t_ms` on a line `width` wide (points from its left; it enters from off the left edge).
    pub fn centre(self, t_ms: f64, width: f32) -> f32 {
        let band = self.band_px(width);
        let travel = width + 2.0 * band;
        ((t_ms as f32 * self.speed()) % travel) - band
    }

    /// The light at point (`x`, `y`) at `t_ms`: a raised cosine of its distance from the slanted band, 0 to [`PEAK`].
    pub fn level(self, x: f32, y: f32, t_ms: f64, width: f32) -> f32 {
        let band = self.band_px(width);
        let along = x + y * SLANT_DEG.to_radians().tan();
        let d = (along - self.centre(t_ms, width)).abs() / band.max(1.0);
        if d >= 1.0 {
            0.0
        } else {
            PEAK * 0.5 * (1.0 + (d * std::f32::consts::PI).cos())
        }
    }

    /// The band as [`STOPS`] gradient stops across the line at `t_ms` (position 0..1, level).
    pub fn stops(self, t_ms: f64, width: f32) -> [(f32, f32); STOPS] {
        let mut out = [(0.0, 0.0); STOPS];
        for (i, stop) in out.iter_mut().enumerate() {
            let at = i as f32 / (STOPS - 1) as f32;
            *stop = (at, self.level(at * width, 0.0, t_ms, width));
        }
        out
    }

    /// Ms until the next frame: one step at [`SHIMMER_HZ`] while `loading`, none at rest.
    pub fn next_frame(self, loading: bool) -> Option<f64> {
        loading.then_some(1000.0 / SHIMMER_HZ)
    }
}

#[cfg(test)]
#[path = "reveal_tests.rs"]
mod tests;

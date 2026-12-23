//! slice_cut: a headline cut across into 5 to 9 horizontal slices that jump sideways, each with a color fringe, for
//! a moment (under 200 ms, [`DURATION`]), then heal one by one: the cut a page change puts through its title. Each
//! slice's offset and fringe are a pure function of progress, and the identity at both ends (0 and 1).
//!
//! The heal follows the datamosh hand-over's rules ([`crate::mosh`]): slice `i` heals when its own threshold (the
//! mosh's block hash of `(i, seed)`, the same every frame) falls under [`Mosh::heal_at`], a trickle first and every
//! slice by [`mosh::HEAL_ALL`]; the share only rises, so a healed slice stays healed; and an unhealed slice's jump fades
//! as the mosh's drift does, to none by [`mosh::HEAL_ALL`]. Pure numbers: no window, no color, nothing of vulpine's.
//! The host draws each slice's band of its own picture at `dx`, with the fringe's two color copies split by
//! `fringe` either side.

use vulpine_gpui_motion::easing::smoothstep;

use crate::mosh::{self, block_hash, drift_direction, Mosh};

/// The fewest and the most slices a cut has.
pub const MIN_SLICES: u8 = 5;
pub const MAX_SLICES: u8 = 9;
/// How long a cut lasts, seconds (under 200 ms).
pub const DURATION: f64 = 0.18;
/// The share of a cut over which the slices open to their full jump.
pub const ATTACK: f32 = 0.1;
/// How often in a cut a slice may twitch back the other way (steps over the whole cut).
const TWITCHES: f32 = 7.0;

/// One slice at a moment: its band (shares of the headline's height, top to bottom), how far it jumps (the host's
/// units, + right) and how far its fringe's color copies split either side; healed is the clean picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slice {
    pub top: f32,
    pub bottom: f32,
    pub dx: f32,
    pub fringe: f32,
    pub healed: bool,
}

/// One cut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliceCut {
    /// How many slices (clamped into [`MIN_SLICES`]..=[`MAX_SLICES`] when used).
    pub slices: u8,
    /// Picks the bands, the jumps and the heal order.
    pub seed: u32,
    /// The widest jump, the host's units.
    pub shift: f32,
    /// The widest fringe split, the host's units.
    pub fringe: f32,
    /// The heal's rules.
    pub mosh: Mosh,
}

impl SliceCut {
    /// The heal: the hand-over's mosh with a heavier trickle, so a short cut heals in steps rather than all at the
    /// end.
    pub const HEAL: Mosh = Mosh {
        heal_rate: 0.3,
        ..Mosh::HANDOVER
    };

    /// A cut picked by `seed`: 5 to 9 slices, jumps up to `shift`, a fringe a sixth of that.
    pub fn new(seed: u32, shift: f32) -> SliceCut {
        let spread = f32::from(MAX_SLICES - MIN_SLICES + 1);
        let slices = MIN_SLICES + (block_hash(seed, 0x51ce) * spread) as u8;
        SliceCut {
            slices: slices.min(MAX_SLICES),
            seed,
            shift,
            fringe: shift / 6.0,
            mosh: SliceCut::HEAL,
        }
    }

    /// How many slices it cuts.
    pub fn count(&self) -> usize {
        usize::from(self.slices.clamp(MIN_SLICES, MAX_SLICES))
    }

    /// Slice `i`'s band, shares of the height: uneven heights (0.6 to 1.4 of an even share) that tile 0 to 1.
    pub fn band(&self, i: usize) -> (f32, f32) {
        let n = self.count();
        let weight = |j: usize| 0.6 + 0.8 * block_hash(j as u32, self.seed ^ 0xba5e);
        let total: f32 = (0..n).map(weight).sum();
        let top: f32 = (0..i.min(n)).map(weight).sum::<f32>() / total;
        let bottom = if i + 1 >= n {
            1.0
        } else {
            (0..=i).map(weight).sum::<f32>() / total
        };
        (top, bottom)
    }

    /// Slice `i` at `progress` (0 to 1).
    pub fn slice(&self, i: usize, progress: f32) -> Slice {
        let (top, bottom) = self.band(i);
        let p = if progress.is_nan() {
            0.0
        } else {
            progress.clamp(0.0, 1.0)
        };
        let healed = p >= 1.0 || self.mosh.healed(i as u32, self.seed, 0.0, p);
        let open = smoothstep(0.0, ATTACK, p);
        // the mosh's drift fades linearly to none by HEAL_ALL; the jump fades with it
        let fade = (1.0 - p / mosh::HEAL_ALL).max(0.0);
        let amp = open * fade;
        if healed || amp <= 0.0 {
            return Slice {
                top,
                bottom,
                dx: 0.0,
                fringe: 0.0,
                healed,
            };
        }
        let ix = i as u32;
        let dir = match drift_direction(ix, self.seed).0 {
            0 if block_hash(ix, self.seed ^ 0xd1) < 0.5 => -1.0,
            0 => 1.0,
            d => d as f32,
        };
        let mag = 0.4 + 0.6 * block_hash(ix, self.seed ^ 0x5bd1);
        let step = (p * TWITCHES) as u32;
        let twitch = if block_hash(ix.wrapping_add(step.wrapping_mul(31)), self.seed) < 0.3 {
            -0.5
        } else {
            1.0
        };
        Slice {
            top,
            bottom,
            dx: self.shift * dir * mag * amp * twitch,
            fringe: self.fringe * amp * (0.5 + 0.5 * mag),
            healed,
        }
    }

    /// Every slice at `progress`, top first, into `out` (cleared first).
    pub fn at(&self, progress: f32, out: &mut Vec<Slice>) {
        out.clear();
        out.extend((0..self.count()).map(|i| self.slice(i, progress)));
    }

    /// A cut that started at `start`, at `now`: its progress, 0 to 1.
    pub fn progress(start: f64, now: f64) -> f32 {
        (((now - start) / DURATION) as f32).clamp(0.0, 1.0)
    }

    /// Whether a cut that started at `start` still moves at `now`.
    pub fn needs_frame(start: f64, now: f64) -> bool {
        now >= start && now < start + DURATION
    }
}

/// Whether every slice is the clean picture (no jump, no fringe).
pub fn is_identity(slices: &[Slice]) -> bool {
    slices.iter().all(|s| s.dx == 0.0 && s.fringe == 0.0)
}

#[cfg(test)]
#[path = "slice_cut_tests.rs"]
mod tests;

//! Phosphor ghosting's rules (the CRT family's persistence): a lit phosphor fades over a few frames instead of going
//! dark at once, so a moving picture leaves a trail and a still one is itself. Pure and library-shaped: no window, no
//! device, nothing of vulpine's; `passes::ghost` runs the same rule in WGSL (`wgsl/ghost.wgsl`) over the previous-frame
//! buffer (`passes::history`) and its tests hold the GPU to [`Ghost::pixel`].
//!
//! The rule, per channel of a premultiplied pixel: the shown value is the larger of the new frame's and the last shown
//! value faded by [`Ghost::fade`] (the persistence per 60 Hz frame, raised to the frames that passed, so a 120 Hz
//! screen trails as long as a 60 Hz one). A still picture is its own maximum: once the trail has faded under
//! [`SETTLED`] the pass lets go of its buffer and the frame is the scene's own, 0 frames at rest
//! ([`Ghost::settle_seconds`] is that bound, from the last frame the scene moved).
//!
//! Technique references only, no code taken: ratatui-wgpu's CRT (MIT OR Apache-2.0) keeps an accumulate target beside
//! its CRT pass; the P31 / P7 phosphors' short and long decay are the presets.

/// A trail fainter than this (a quarter of an 8-bit step) is gone.
pub const SETTLED: f32 = 1.0 / 1020.0;

/// The longest gap between two frames the fade reads (a stalled window does not wipe the trail in one frame or leave
/// it forever: past this the fade is this gap's).
pub const MAX_DT: f64 = 0.1;

/// The most persistence a ghost keeps per frame (past this a trail never reads as fading).
pub const MAX_PERSISTENCE: f32 = 0.97;

/// One phosphor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ghost {
    /// The share of the last shown value kept per 60 Hz frame (0: no ghost; [`MAX_PERSISTENCE`] at most).
    pub persistence: f32,
}

impl Ghost {
    /// No trail: the pass steps aside.
    pub const OFF: Ghost = Ghost { persistence: 0.0 };
    /// A short green-white phosphor (P31-like): a trail of about a sixth of a second.
    pub const SHORT: Ghost = Ghost { persistence: 0.7 };
    /// The look's default: a trail you see on a turn of the fox's head, gone in about half a second.
    pub const DEFAULT: Ghost = Ghost { persistence: 0.85 };
    /// A long radar phosphor (P7-like): about a second and a half.
    pub const LONG: Ghost = Ghost { persistence: 0.93 };

    /// The persistence a control's value names, held to 0..[`MAX_PERSISTENCE`].
    pub fn new(persistence: f32) -> Ghost {
        Ghost {
            persistence: if persistence.is_finite() {
                persistence.clamp(0.0, MAX_PERSISTENCE)
            } else {
                0.0
            },
        }
    }

    /// Whether there is any trail.
    pub fn on(&self) -> bool {
        self.persistence > 0.0
    }

    /// What is kept of the last shown value after `dt` seconds (persistence per 60 Hz frame, `dt` held to 0..[`MAX_DT`]).
    pub fn fade(&self, dt: f64) -> f32 {
        if !self.on() {
            return 0.0;
        }
        let frames = (dt.clamp(0.0, MAX_DT) * 60.0) as f32;
        self.persistence.powf(frames)
    }

    /// One premultiplied pixel: the new frame's `cur` over the last shown `prev`, `dt` seconds later.
    pub fn pixel(&self, prev: [f32; 4], cur: [f32; 4], dt: f64) -> [f32; 4] {
        let k = self.fade(dt);
        std::array::from_fn(|c| cur[c].max(prev[c].clamp(0.0, 1.0) * k))
    }

    /// How long after the scene last moved a trail can still show (a value of 1 faded under [`SETTLED`]), seconds.
    pub fn settle_seconds(&self) -> f64 {
        if !self.on() {
            return 0.0;
        }
        let frames = (SETTLED.ln() / self.persistence.ln()).ceil();
        f64::from(frames) / 60.0
    }
}

#[cfg(test)]
#[path = "ghost_tests.rs"]
mod tests;

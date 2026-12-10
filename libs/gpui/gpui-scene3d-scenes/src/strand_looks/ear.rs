//! What the strand looks hear: the signals a window can derive from a level alone, sixty times a second (no new wire
//! field): a slow envelope, a sprung follower that overshoots and settles, how far the level stands above its own
//! recent mean (a loud word, whatever the track's gain), and onsets from the level's rise. The shaders read the last
//! [HIST] frames, so a strand answers the voice as it was a moment ago: a wave that travels.

use std::collections::VecDeque;

/// The frames of history a shader reads (a little over a second).
pub const HIST: usize = 64;
/// The onsets kept.
pub const ONSETS: usize = 4;
/// The ear's step, seconds.
pub const STEP: f64 = 1.0 / 60.0;

#[derive(Clone, Debug)]
pub struct Ear {
    pub level: f32,
    pub slow: f32,
    pub spring: f32,
    pub loud: f32,
    mean: f32,
    vel: f32,
    prev: f32,
    since_onset: f32,
    /// (seconds ago, strength), the newest first.
    pub onsets: VecDeque<[f32; 2]>,
    /// (level, slow, loud, spring) a frame, the newest first.
    pub hist: VecDeque<[f32; 4]>,
}

impl Default for Ear {
    fn default() -> Self {
        Ear {
            level: 0.0,
            slow: 0.0,
            spring: 0.0,
            loud: 0.0,
            mean: 0.0,
            vel: 0.0,
            prev: 0.0,
            since_onset: 1.0,
            onsets: VecDeque::from(vec![[99.0, 0.0]; ONSETS]),
            hist: VecDeque::from(vec![[0.0; 4]; HIST]),
        }
    }
}

impl Ear {
    /// One step ([STEP]) with the raw level: held to 0..1, and anything that is not a number heard as silence, so
    /// no caller's track can poison the history or drive a strand without limit.
    pub fn step(&mut self, raw: f32) {
        let raw = if raw.is_finite() {
            raw.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let dt = STEP as f32;
        self.level += (raw - self.level) * (dt / 0.025).min(1.0);
        self.slow += (raw - self.slow) * (dt / 0.18).min(1.0);
        self.mean += (raw - self.mean) * (dt / 0.9).min(1.0);
        // loud is well above both the recent mean and an ordinary syllable, so a phrase's first word is not
        let over = ((raw - self.mean.max(0.25) - 0.20) / 0.30).clamp(0.0, 1.0);
        let over = over * over * (3.0 - 2.0 * over);
        self.loud += (over - self.loud) * (dt / 0.05).min(1.0);
        // an underdamped follower: 3 Hz, a third of critical damping, so it settles inside the look's rest time
        let w = std::f32::consts::TAU * 3.0;
        let acc = w * w * (raw - self.spring) - 2.0 * 0.36 * w * self.vel;
        self.vel += acc * dt;
        self.spring += self.vel * dt;
        for o in &mut self.onsets {
            o[0] += dt;
        }
        self.since_onset += dt;
        if raw - self.prev > 0.045 && raw > 0.12 && self.since_onset > 0.14 {
            self.onsets.pop_back();
            self.onsets
                .push_front([0.0, (0.35 + raw * 0.9).clamp(0.0, 1.0)]);
            self.since_onset = 0.0;
        }
        self.prev = raw;
        self.hist.pop_back();
        self.hist
            .push_front([self.level, self.slow, self.loud, self.spring]);
    }

    /// The shaders' block: [ONSETS] rows of (seconds ago, strength, 0, 0) then [HIST] rows of history, every
    /// strength and row times release (1 while the voice speaks, falling to 0 by the look's rest).
    pub fn block(&self, release: f32) -> Vec<f32> {
        let mut out = Vec::with_capacity((ONSETS + HIST) * 4);
        for o in &self.onsets {
            out.extend_from_slice(&[o[0], o[1] * release, 0.0, 0.0]);
        }
        for h in &self.hist {
            out.extend(h.iter().map(|v| v * release));
        }
        out
    }
}

//! The beat clock: bars, beats and sixteenth steps at a fixed tempo, a pure function of time.

/// The demo's tempo. A sixteenth is 0.12 s: 5292 samples at 44.1 kHz, so the music's steps are whole samples.
pub const BPM: f64 = 125.0;
pub const BEATS_PER_BAR: u32 = 4;
pub const STEPS_PER_BEAT: u32 = 4;
pub const STEPS_PER_BAR: u32 = BEATS_PER_BAR * STEPS_PER_BEAT;

/// Where a time falls in the music.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beat {
    /// The bar, from 0.
    pub bar: u32,
    /// The beat in its bar, 0..4.
    pub beat: u32,
    /// The sixteenth in its bar, 0..16.
    pub step: u32,
    /// Beats since the start.
    pub total_beats: u64,
    /// 0..1 through the beat (a saw that restarts on every beat).
    pub phase: f64,
    /// 0..1 through the bar.
    pub bar_phase: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tempo {
    pub bpm: f64,
}

/// A boundary the clock computed itself (`bar_start`) lands in the bar it starts, whatever the division rounds to.
const EDGE: f64 = 1e-9;

impl Tempo {
    pub const fn new(bpm: f64) -> Tempo {
        Tempo { bpm }
    }

    pub fn beat_s(&self) -> f64 {
        60.0 / self.bpm
    }

    pub fn step_s(&self) -> f64 {
        self.beat_s() / f64::from(STEPS_PER_BEAT)
    }

    pub fn bar_s(&self) -> f64 {
        self.beat_s() * f64::from(BEATS_PER_BAR)
    }

    pub fn bar_start(&self, bar: u32) -> f64 {
        f64::from(bar) * self.bar_s()
    }

    /// The start of sixteenth `step` of `bar`.
    pub fn step_start(&self, bar: u32, step: u32) -> f64 {
        f64::from(bar * STEPS_PER_BAR + step) * self.step_s()
    }

    /// Before the start is the start.
    pub fn at(&self, t: f64) -> Beat {
        let t = t.max(0.0);
        let steps = (t / self.step_s() + EDGE).floor() as u64;
        let total_beats = steps / u64::from(STEPS_PER_BEAT);
        let bar = (steps / u64::from(STEPS_PER_BAR)) as u32;
        let step = (steps % u64::from(STEPS_PER_BAR)) as u32;
        let phase = (t - total_beats as f64 * self.beat_s()) / self.beat_s();
        let bar_phase = (t - self.bar_start(bar)) / self.bar_s();
        Beat {
            bar,
            beat: step / STEPS_PER_BEAT,
            step,
            total_beats,
            phase: phase.clamp(0.0, 1.0 - 1e-9),
            bar_phase: bar_phase.clamp(0.0, 1.0 - 1e-9),
        }
    }
}

//! Auto-tune on a stream: push input samples, pull tuned samples a fixed delay later.
//!
//! [`TuneStream`] is [`crate::tune::tune`] made causal: the same candidates and pitch HMM decided frame by frame
//! ([`crate::pitch`]: the forward pass's likeliest state, where the whole-signal tracker reads the path back from the
//! end), the same plan ([`crate::tune`], which never looks ahead) and the same TD-PSOLA machine ([`crate::psola`]).
//! What comes out does not depend on how the input is cut into pushes (tests/stream.rs holds that for voices from
//! 95 Hz up, sample for sample). Against the whole-signal tune it differs
//! where the two trackers decide a frame differently (mostly a run's first and last frames) and where the
//! whole-signal tune bridges a short unvoiced gap; tests/stream.rs states the tolerance.
//!
//! Latency: output sample n is final once sample n + [`TuneStream::latency`] has been pushed. A pitch frame reads
//! half its window and half the longest lag past its centre; a pitch mark waits for the frame nearest the mark
//! before it; a sample waits for every grain that can reach it: about 2.5 longest periods in all. With
//! [`PitchParams::speech`] (90 Hz and up) that is 702 samples at 24 kHz, 29.3 ms, and 30 ms or less at every rate
//! from 16 to 48 kHz (at 8 kHz the rounding to whole samples makes it 30.6 ms).
//!
//! Nothing is allocated after [`TuneStream::new`]: push and pull work in the buffers made there.

use crate::pitch::{PitchParams, StreamTracker};
use crate::psola::Psola;
use crate::tune::{Planner, TuneParams};

/// A tune running on a stream.
pub struct TuneStream {
    rate: u32,
    tracker: StreamTracker,
    planner: Planner,
    core: Psola,
    ended: bool,
}

impl TuneStream {
    /// A stream at rate tuned by params, tracking a speaking voice ([`PitchParams::speech`]).
    pub fn new(rate: u32, params: &TuneParams) -> Self {
        Self::with_pitch(rate, params, &PitchParams::speech(rate))
    }

    /// A stream with its own tracker settings; a lower floor tracks lower voices and costs latency.
    pub fn with_pitch(rate: u32, params: &TuneParams, pitch: &PitchParams) -> Self {
        let rate = rate.max(1);
        let tracker = StreamTracker::new(rate, pitch);
        let p = tracker.params;
        Self {
            rate,
            planner: Planner::new(params, rate, p.hop),
            core: Psola::new(rate, p.hop, p.fmin, p.lookahead(rate)),
            tracker,
            ended: false,
        }
    }

    /// The fixed delay in samples: output sample n is final once input sample n + latency() has been pushed.
    pub fn latency(&self) -> usize {
        self.core.latency()
    }

    /// The fixed delay in milliseconds.
    pub fn latency_ms(&self) -> f32 {
        self.core.latency() as f32 * 1000.0 / self.rate as f32
    }

    /// The samples push can take now; pull makes room.
    pub fn room(&self) -> usize {
        self.core.room()
    }

    /// The samples pull can give now.
    pub fn ready(&self) -> usize {
        self.core.ready()
    }

    fn work(&mut self) {
        while self.core.frame_due() && !self.done_frames() {
            let i = self.core.frames();
            let f = self.tracker.next(&self.core);
            let plan = self.planner.next(i, &f);
            let voiced = plan.in_hz > 0.0 && plan.out_hz > 0.0;
            self.core.push_frame(
                voiced,
                plan.in_hz,
                if voiced {
                    plan.out_hz / plan.in_hz
                } else {
                    1.0
                },
                plan.exact,
            );
        }
        self.core.advance();
    }

    /// True once the input has ended and every frame of it is decided.
    fn done_frames(&self) -> bool {
        self.ended && self.core.frames() >= self.core.pushed().div_ceil(self.tracker.params.hop)
    }

    /// Takes input, up to room() samples of it; returns how many it took.
    pub fn push(&mut self, input: &[f32]) -> usize {
        let hop = self.tracker.params.hop;
        let mut taken = 0;
        while taken < input.len() {
            let n = self.core.room().min(hop).min(input.len() - taken);
            if n == 0 {
                break;
            }
            self.core.push(&input[taken..taken + n]);
            taken += n;
            self.work();
        }
        taken
    }

    /// Writes tuned samples to out; returns how many (at most ready()).
    pub fn pull(&mut self, out: &mut [f32]) -> usize {
        self.core.pull(out)
    }

    /// The input has ended: everything pushed can now be pulled.
    pub fn finish(&mut self) {
        self.ended = true;
        self.core.finish();
        self.work();
    }
}

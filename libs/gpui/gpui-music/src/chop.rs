//! Click-free chops: a sound cut into steps (a 16th note each, say) and played back in any order, each join landing
//! on the offset that best matches the outgoing audio and crossfaded there.
//!
//! Ported from radar by André Michelle (typescript/audio/radar/processor.ts:8-9, 60-90 and 98-112, MIT; the notice is
//! LICENSE-radar beside this crate): `bestCorrelation` as [`best_splice`] (the least squared difference over a
//! 512-sample window, searched over the 512 offsets after the target, the first least one kept) and the two read heads
//! crossfaded linearly over 1024 samples as [`Chopper::render`]. Upstream reads its loop circularly and swaps heads
//! on a timer; here the swap is at each step, reads past either end of the sound are silence, a candidate whose window
//! would run off the end is not searched, and a rest (`None`) fades to and from silence over the same crossfade, as
//! does the end of the render.

/// Upstream's `BestCorrelationWindow`: the samples compared, and the offsets searched.
pub const SPLICE_WINDOW: usize = 512;
/// Upstream's `CrossLength`: the crossfade in samples.
pub const CROSSFADE: usize = 1024;

/// The offset at or after `to` (within `window` samples) whose next `window` samples differ least, by summed squared
/// difference, from the `window` samples at `from`: where a jump from `from` to near `to` joins most smoothly.
/// Returns `to` when no candidate fits inside `buf`.
pub fn best_splice(buf: &[f32], from: usize, to: usize, window: usize) -> usize {
    let at = |i: usize| buf.get(i).copied().unwrap_or(0.0) as f64;
    let mut best = to;
    let mut least = f64::INFINITY;
    for cand in to..to.saturating_add(window) {
        if cand.saturating_add(window) > buf.len() {
            break;
        }
        let ssd: f64 = (0..window)
            .map(|i| {
                let d = at(from.saturating_add(i)) - buf[cand + i] as f64;
                d * d
            })
            .sum();
        if ssd < least {
            least = ssd;
            best = cand;
        }
    }
    best
}

/// Plays steps of a source sound with best-splice joins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chopper {
    /// The window [`best_splice`] compares and searches.
    pub window: usize,
    /// The crossfade at each join, in samples (held to the step's length).
    pub crossfade: usize,
}

impl Default for Chopper {
    fn default() -> Self {
        Self {
            window: SPLICE_WINDOW,
            crossfade: CROSSFADE,
        }
    }
}

impl Chopper {
    /// `steps.len() × step_len` samples: step k plays `source` from near `steps[k]` (`None` is a rest). At each join
    /// the outgoing read head runs on while the incoming one, placed by [`best_splice`] against it, fades in.
    pub fn render(&self, source: &[f32], steps: &[Option<usize>], step_len: usize) -> Vec<f32> {
        let at = |i: usize| source.get(i).copied().unwrap_or(0.0);
        let xf = self.crossfade.min(step_len);
        let mut out = vec![0.0f32; steps.len() * step_len];
        let mut head: Option<usize> = None;
        for (step, chunk) in steps.iter().zip(out.chunks_exact_mut(step_len.max(1))) {
            let incoming = match (*step, head) {
                (Some(target), Some(from)) => Some(best_splice(source, from, target, self.window)),
                (Some(target), None) => Some(target),
                (None, _) => None,
            };
            for (i, y) in chunk.iter_mut().enumerate() {
                let inc = incoming.map_or(0.0, |h| at(h.saturating_add(i)));
                *y = if i < xf {
                    let a = i as f32 / xf as f32;
                    let out_s = head.map_or(0.0, |h| at(h.saturating_add(i)));
                    out_s * (1.0 - a) + inc * a
                } else {
                    inc
                };
            }
            head = incoming.map(|h| h.saturating_add(step_len));
        }
        let n = out.len();
        let fade = xf.min(n);
        for i in 0..fade {
            out[n - 1 - i] *= i as f32 / fade as f32;
        }
        out
    }
}

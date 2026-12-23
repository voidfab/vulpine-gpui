//! Viewer-gated, mono log spectrum.
//!
//! After meliora's `playback/dsp/spectrum.rs` and `ui/equalizer/spectrum.rs`
//! (Apache-2.0, see LICENSE-meliora). Adapted for one stream, explicit
//! viewer lifetimes, a host clock and amplitude-domain smoothing. No device
//! opens here. Only the producer belongs on an audio callback.

use realfft::{num_complex::Complex32, RealFftPlanner, RealToComplex};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

pub const TAP_CAPACITY: usize = 65_536;
pub const POINTS: usize = 240;
pub const FLOOR: f32 = -96.;
pub const FRAME_MS: u64 = 33;
const FFT: usize = 4096;
const HOP: usize = 1024;
const TAU_MS: f32 = 250.;
const HOLD_MS: u64 = 8 * FRAME_MS;
const CLIP: f32 = 1.122;

#[cfg(all(
    target_os = "macos",
    any(feature = "program-frame", feature = "view3d")
))]
#[path = "spectrum_ridge.rs"]
mod ridge;

// Low word counts viewers. High word changes at the last release, so even a
// producer that was mid-block when a view closed cannot leak into a new view.
const COUNT: u64 = u32::MAX as u64;
type Audience = Arc<AtomicU64>;

pub struct Producer {
    ring: rtrb::Producer<(u32, f32)>,
    audience: Audience,
}

pub struct SpectrumInput {
    ring: rtrb::Consumer<(u32, f32)>,
    audience: Audience,
}

#[must_use = "dropping the last viewer stops the producer"]
pub struct Viewer(Audience);

impl Drop for Viewer {
    fn drop(&mut self) {
        let _ = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| {
                Some(if v & COUNT == 1 {
                    v.wrapping_add(COUNT)
                } else {
                    v - 1
                })
            });
    }
}

/// Bounded, single-producer single-consumer tap. Capacity is in mono samples.
pub fn spectrum_tap(capacity: usize) -> (Producer, SpectrumInput) {
    let (writer, reader) = rtrb::RingBuffer::new(capacity);
    let audience = Arc::new(AtomicU64::new(0));
    (
        Producer {
            ring: writer,
            audience: Arc::clone(&audience),
        },
        SpectrumInput {
            ring: reader,
            audience,
        },
    )
}

impl Producer {
    /// No allocation or waiting. Drops overflow, returning the accepted count.
    pub fn push(&mut self, samples: &[f32]) -> usize {
        let audience = self.audience.load(Ordering::Acquire);
        if audience & COUNT == 0 {
            return 0;
        }
        let epoch = (audience >> 32) as u32;
        let count = self.ring.slots().min(samples.len());
        for &x in &samples[..count] {
            // Only this producer consumes empty slots.
            self.ring.push((epoch, x)).expect("reserved slot");
        }
        count
    }
}

impl SpectrumInput {
    fn subscribe(&mut self) -> (Viewer, bool) {
        let old = self.audience.fetch_add(1, Ordering::AcqRel);
        let first = old & COUNT == 0;
        if first {
            // Discard only old generations: valid writes can race this loop.
            let epoch = (old >> 32) as u32;
            while self.ring.peek().is_ok_and(|&(e, _)| e != epoch) {
                let _ = self.ring.pop();
            }
        }
        (Viewer(Arc::clone(&self.audience)), first)
    }

    pub fn watch(&mut self) -> Viewer {
        self.subscribe().0
    }

    pub fn poll_ms(&self) -> u64 {
        if self.audience.load(Ordering::Acquire) & COUNT == 0 {
            1000
        } else {
            FRAME_MS
        }
    }

    pub fn drain(&mut self, output: &mut [f32]) -> usize {
        let audience = self.audience.load(Ordering::Acquire);
        if audience & COUNT == 0 {
            return 0;
        }
        let mut n = 0;
        for _ in 0..self.ring.slots().min(output.len()) {
            if let Ok((epoch, x)) = self.ring.pop()
                && epoch == (audience >> 32) as u32
            {
                output[n] = x;
                n += 1;
            }
        }
        n
    }
}

/// Log-frequency display in dBFS, with a 4.5 dB/octave visual tilt about
/// 1 kHz. The peak and clipping flag use the *untilted* time-domain signal.
#[derive(Clone, Debug)]
pub struct SpectrumCurve {
    pub db: [f32; POINTS],
    pub peak_db: f32,
    pub clipping: bool,
}

impl Default for SpectrumCurve {
    fn default() -> Self {
        Self {
            db: [FLOOR; POINTS],
            peak_db: FLOOR,
            clipping: false,
        }
    }
}

fn db(x: f32) -> f32 {
    (20. * x.log10()).max(FLOOR)
}

struct Band {
    hz: f32,
    first: usize,
    weights: Vec<f32>,
    gain: f32,
}

impl Band {
    fn new(i: usize, rate: f32) -> Self {
        let step = 1000_f32.ln() / (POINTS - 1) as f32;
        let hz = 20. * (step * i as f32).exp();
        let center = hz * FFT as f32 / rate;
        let width = (center * step).max(1.);
        let first = (center - width).ceil().max(1.) as usize;
        let end = if hz > rate * 0.5 {
            0
        } else {
            ((center + width) as usize).min(FFT / 2)
        };
        let weights: Vec<_> = (first..=end)
            .map(|k| (1. - (k as f32 - center).abs() / width).max(0.))
            .collect();
        let tilt = 4.5 * (hz / 1000.).log2();
        let gain = 10_f32.powf(tilt / 20.) * (4. / FFT as f32)
            / weights.iter().sum::<f32>().max(f32::EPSILON).sqrt();
        Self {
            hz,
            first,
            weights,
            gain,
        }
    }
}

pub struct Analyzer {
    plan: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    hann: Vec<f32>,
    time: Vec<f32>,
    bins: Vec<Complex32>,
    scratch: Vec<Complex32>,
    filled: usize,
    bands: Vec<Band>,
    amplitude: [f32; POINTS],
    mix: f32,
    curve: SpectrumCurve,
}

impl Analyzer {
    /// Plan and allocate once on the consumer side. A missing rate uses 48 kHz.
    pub fn new(sample_rate: u32) -> Self {
        let rate = if sample_rate == 0 {
            48000.
        } else {
            sample_rate as f32
        };
        let plan = RealFftPlanner::new().plan_fft_forward(FFT);
        Self {
            window: vec![0.; FFT],
            hann: (0..FFT)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos())
                .collect(),
            time: plan.make_input_vec(),
            bins: plan.make_output_vec(),
            scratch: plan.make_scratch_vec(),
            plan,
            filled: FFT - HOP,
            bands: (0..POINTS).map(|i| Band::new(i, rate)).collect(),
            amplitude: [0.; POINTS],
            mix: 1. - (-1000. * HOP as f32 / rate / TAU_MS).exp(),
            curve: SpectrumCurve::default(),
        }
    }

    /// The frequency of the curve's point `index`, Hz.
    ///
    /// # Panics
    ///
    /// When `index` is [`POINTS`] or more.
    pub fn hz(&self, index: usize) -> f32 {
        self.bands[index].hz
    }

    /// Windows overlap by 75%. Advance smoothing once per hop, not once per
    /// paint. Initial history is silence. The block peak does not wait for a hop.
    pub fn push(&mut self, samples: &[f32]) -> SpectrumCurve {
        let mut peak = 0_f32;
        for &sample in samples {
            let x = if sample.is_finite() {
                sample.clamp(-16., 16.)
            } else {
                0.
            };
            peak = peak.max(x.abs());
            self.window[self.filled] = x;
            self.filled += 1;
            if self.filled == FFT {
                self.transform();
                self.window.copy_within(HOP.., 0);
                self.filled -= HOP;
            }
        }
        self.curve.peak_db = db(peak);
        self.curve.clipping = peak > CLIP;
        self.curve.clone()
    }

    fn transform(&mut self) {
        for ((out, x), hann) in self.time.iter_mut().zip(&self.window).zip(&self.hann) {
            *out = x * hann;
        }
        self.plan
            .process_with_scratch(&mut self.time, &mut self.bins, &mut self.scratch)
            .expect("buffers from the same plan");
        for (i, band) in self.bands.iter().enumerate() {
            let power = band
                .weights
                .iter()
                .enumerate()
                .map(|(j, w)| self.bins[band.first + j].norm_sqr() * w)
                .sum::<f32>();
            let value = &mut self.amplitude[i];
            *value += self.mix * (power.sqrt() * band.gain - *value);
            self.curve.db[i] = db(*value).min(12.);
        }
    }

    fn coast(&mut self, ms: u64) {
        self.window.fill(0.);
        self.filled = FFT - HOP;
        let decay = (-(ms as f32) / TAU_MS).exp();
        for (level, value) in self.amplitude.iter_mut().zip(&mut self.curve.db) {
            *level *= decay;
            *value = db(*level).min(12.);
        }
    }
}

/// The application owns scheduling. No producer, FFT worker, timer or
/// subscription is created at startup. A hidden host drops its viewer.
pub struct Monitor {
    input: SpectrumInput,
    rate: u32,
    analyzer: Option<Analyzer>,
    block: Vec<f32>,
    previous: Option<u64>,
    last_signal: u64,
    clip_until: u64,
}

impl Monitor {
    pub fn new(input: SpectrumInput, rate: u32) -> Self {
        Self {
            input,
            rate,
            analyzer: None,
            block: Vec::new(),
            previous: None,
            last_signal: 0,
            clip_until: 0,
        }
    }

    pub fn watch(&mut self) -> Viewer {
        let (viewer, first) = self.input.subscribe();
        if first {
            self.analyzer = None;
            self.previous = None;
            self.clip_until = 0;
        }
        viewer
    }

    pub fn poll_ms(&self) -> u64 {
        self.input.poll_ms()
    }

    /// Milliseconds on a monotonic host clock. Publish at most every 33 ms,
    /// coast over short gaps and return `None` when the display can sleep.
    pub fn tick(&mut self, ms: u64) -> Option<SpectrumCurve> {
        if self.poll_ms() != FRAME_MS {
            self.analyzer = None;
            self.previous = None;
            return None;
        }
        if self
            .previous
            .is_some_and(|last| ms.saturating_sub(last) < FRAME_MS)
        {
            return None;
        }
        self.block.resize(self.input.ring.slots(), 0.);
        let n = self.input.drain(&mut self.block);
        if n == 0 && self.previous.is_none() {
            return None;
        }
        let analyzer = self
            .analyzer
            .get_or_insert_with(|| Analyzer::new(self.rate));
        let until = self.last_signal.saturating_add(HOLD_MS);
        let elapsed = ms.saturating_sub(self.previous.unwrap_or(ms).max(until));
        if elapsed > 0 {
            analyzer.coast(elapsed);
        }
        let mut curve = analyzer.push(&self.block[..n]);
        if n > 0 {
            self.last_signal = ms;
        }
        if curve.clipping {
            self.clip_until = ms.saturating_add(1000);
        }
        curve.clipping = ms < self.clip_until;
        let settled =
            n == 0 && ms >= until && !curve.clipping && curve.db.iter().all(|&v| v <= FLOOR);
        self.previous = (!settled).then_some(ms);
        Some(curve)
    }
}

#[cfg(test)]
#[path = "spectrum_tests.rs"]
mod tests;

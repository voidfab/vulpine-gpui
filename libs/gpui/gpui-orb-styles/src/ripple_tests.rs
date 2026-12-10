//! The Ripple and the Spectrogram looks, read off pictures drawn headless on Metal from a synthetic voice (no
//! audio played): pitch sets the ring spacing and moves the trace, level sets the amplitude, silence is flat water and
//! an empty band, and both come to rest.

use crate::bands::{centre_hz, estimate, BANDS};
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, Phase};

const SIDE: u32 = 96;

struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
    fn raw() -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(|_| raw(), |_| {}, |_| {}, |_| {});
    // SAFETY: the vtable's functions ignore the data pointer, so a null one is never read.
    let waker = unsafe { Waker::from_raw(raw()) };
    let mut cx = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

fn gpu() -> Gpu {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("a Metal adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .expect("a Metal device");
    Gpu { device, queue }
}

fn change(a: &[u8], b: &[u8]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(p, q)| f64::from(p.abs_diff(*q)))
        .sum::<f64>()
        / (a.len() as f64 * 255.0)
}

/// A speaking face on `id`, fed a synthetic voice; its picture.
struct Rig {
    gpu: Gpu,
    renderer: StyleRenderer,
    face: OrbFace,
    phase: Phase,
    /// The band tap's reading handed to the face each frame (`None`: the host has no tap).
    bands: Option<[f32; BANDS]>,
}

impl Rig {
    fn new(id: &str) -> Rig {
        let style = find(id).expect("the look is in the registry");
        let gpu = gpu();
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let face = OrbFace::new(
            &FaceInputs {
                style,
                ..FaceInputs::default()
            },
            0.0,
        );
        Rig {
            gpu,
            renderer,
            face,
            phase: Phase::Speaking,
            bands: None,
        }
    }

    fn frame(&mut self, t: f64, level: f64, hz: f64, reduced: bool) -> (Vec<u8>, bool) {
        let style = self.face.style();
        let inputs = FaceInputs {
            style,
            phase: self.phase,
            output: level,
            reduced_motion: reduced,
            ..FaceInputs::default()
        };
        self.face.set_pitch(if level > 0.0 && hz > 0.0 {
            Some(hz)
        } else {
            None
        });
        self.face.set_bands(self.bands);
        let out = self.face.step(&inputs, t, [SIDE as f32; 2]);
        let pic = picture(
            &self.gpu.device,
            &self.gpu.queue,
            &self.renderer,
            &out.uniforms,
            (SIDE, SIDE),
        );
        (pic, out.settled)
    }

    /// Syllables about three a second at `hz` for `seconds` from `from`; the last picture and the clock.
    fn speak(&mut self, from: f64, seconds: f64, hz: f64) -> (Vec<u8>, f64) {
        let frames = (seconds * 60.0) as usize;
        let mut last = Vec::new();
        for k in 1..=frames {
            let t = from + k as f64 / 60.0;
            let syl = (t * 3.0).fract();
            let level = if syl < 0.65 {
                (std::f64::consts::PI * syl / 0.65).sin() * 0.9
            } else {
                0.0
            };
            last = self.frame(t, level, hz, false).0;
        }
        (last, from + frames as f64 / 60.0)
    }

    /// The reply is over: silence until the face is at rest, or `seconds` pass; whether it rested.
    fn fall_silent(&mut self, mut t: f64, seconds: f64) -> Option<f64> {
        self.phase = Phase::Idle;
        for k in 1..=(seconds * 60.0) as usize {
            t += 1.0 / 60.0;
            if self.frame(t, 0.0, 400.0, false).1 {
                return Some(f64::from(k as u32) / 60.0);
            }
        }
        None
    }
}

#[test]
fn ripple_pitch_sets_the_ring_spacing_and_the_same_voice_draws_the_same_pond() {
    let mut low = Rig::new("ripple");
    let mut high = Rig::new("ripple");
    let mut again = Rig::new("ripple");
    // stop just after a syllable starts so a young ring is on the water
    let (a, _) = low.speak(0.0, 0.42, 110.0);
    let (b, _) = high.speak(0.0, 0.42, 1800.0);
    let (c, _) = again.speak(0.0, 0.42, 110.0);
    assert!(
        change(&a, &b) > 0.002,
        "two pitches, two spacings: {}",
        change(&a, &b)
    );
    assert!(
        change(&a, &c) < 1e-6,
        "one voice, one pond: {}",
        change(&a, &c)
    );
}

#[test]
fn ripple_level_sets_the_ring_amplitude() {
    let lit = |level: f64| {
        let mut r = Rig::new("ripple");
        for k in 1..=24 {
            r.frame(
                f64::from(k) / 60.0,
                if k < 6 { level } else { 0.0 },
                400.0,
                false,
            );
        }
        r.frame(25.0 / 60.0, 0.0, 400.0, false)
            .0
            .iter()
            .map(|b| u64::from(*b))
            .sum::<u64>()
    };
    let (soft, loud) = (lit(0.25), lit(0.95));
    assert!(
        loud > soft,
        "a loud syllable is a brighter ring: {soft} vs {loud}"
    );
}

#[test]
fn ripple_is_flat_water_at_silence_and_comes_to_rest() {
    let mut rig = Rig::new("ripple");
    let (_, t) = rig.speak(0.0, 2.0, 400.0);
    let s = rig
        .fall_silent(t, 8.0)
        .expect("the pond comes to rest after the voice stops");
    assert!(s < 6.0, "at rest after {s} s");
    let (p, _) = rig.frame(t + 9.0, 0.0, 400.0, false);
    let (q, _) = rig.frame(t + 10.0, 0.0, 400.0, false);
    assert!(
        change(&p, &q) < 1e-6,
        "flat water does not move: {}",
        change(&p, &q)
    );
}

#[test]
fn ripple_under_reduced_motion_is_one_picture() {
    let mut rig = Rig::new("ripple");
    let (a, _) = rig.frame(1.0, 0.9, 400.0, true);
    let (b, _) = rig.frame(2.0, 0.2, 900.0, true);
    assert!(change(&a, &b) < 1e-6, "{}", change(&a, &b));
}

#[test]
fn spectrogram_scrolls_with_the_voice_and_a_pitch_moves_its_trace() {
    let mut low = Rig::new("spectrogram");
    let mut high = Rig::new("spectrogram");
    let (a, _) = low.speak(0.0, 1.5, 110.0);
    let (b, _) = high.speak(0.0, 1.5, 1500.0);
    assert!(
        change(&a, &b) > 0.004,
        "two pitches, two traces: {}",
        change(&a, &b)
    );
    // it scrolls: a frame later the band has moved
    let (p, t) = low.speak(1.5, 0.05, 110.0);
    let (q, _) = low.speak(t, 0.1, 110.0);
    assert!(
        change(&p, &q) > 0.001,
        "the band slides: {}",
        change(&p, &q)
    );
}

#[test]
fn spectrogram_empties_to_rest_after_the_voice_and_holds_still() {
    let mut rig = Rig::new("spectrogram");
    let (_, t) = rig.speak(0.0, 2.0, 400.0);
    let s = rig
        .fall_silent(t, 8.0)
        .expect("the strip rests once its columns are silent");
    // two seconds of history, then rest: never longer than that and a settling second
    assert!(s < 4.5, "at rest after {s} s");
    let (p, _) = rig.frame(t + 9.0, 0.0, 400.0, false);
    let (q, _) = rig.frame(t + 10.0, 0.0, 400.0, false);
    assert!(
        change(&p, &q) < 1e-6,
        "an empty band does not move: {}",
        change(&p, &q)
    );
}

#[test]
fn spectrogram_under_reduced_motion_is_one_picture() {
    let mut rig = Rig::new("spectrogram");
    let (a, _) = rig.frame(1.0, 0.9, 400.0, true);
    let (b, _) = rig.frame(2.0, 0.2, 900.0, true);
    assert!(change(&a, &b) < 1e-6, "{}", change(&a, &b));
}

/// The played reply's band tap on a synthetic clip of `hz` tones (nothing played), the way the page reads it.
fn tap(hz: &[f64]) -> [f32; BANDS] {
    let pcm: Vec<f32> = (0..crate::bands::WINDOW)
        .map(|i| {
            hz.iter()
                .map(|f| 0.25 * (std::f64::consts::TAU * f * i as f64 / 48_000.0).sin())
                .sum::<f64>() as f32
        })
        .collect();
    estimate(&pcm, 48_000.0).expect("a full frame")
}

/// A face that hears `bands` steadily for two seconds (the strip full), no pitch reported; its last picture.
fn hear(bands: [f32; BANDS]) -> Vec<u8> {
    let mut rig = Rig::new("spectrogram");
    rig.bands = Some(bands);
    let mut last = Vec::new();
    for k in 1..=120 {
        last = rig.frame(f64::from(k) / 60.0, 0.9, 0.0, false).0;
    }
    last
}

/// The brightness of each picture row down the newest columns (x near the right of the band), the red channel.
fn profile(pic: &[u8]) -> Vec<f64> {
    let x = (SIDE as usize * 4) / 5;
    (0..SIDE as usize)
        .map(|y| {
            (0..5)
                .map(|d| f64::from(pic[(y * SIDE as usize + x + d) * 4 + 1]))
                .sum::<f64>()
                / 5.0
        })
        .collect()
}

/// The row of the brightest point of a profile.
fn peak(p: &[f64]) -> usize {
    (0..p.len()).max_by(|a, b| p[*a].total_cmp(&p[*b])).unwrap()
}

#[test]
fn spectrogram_lights_the_two_rows_of_a_two_tone_signal() {
    let (lo, hi) = (centre_hz(5), centre_hz(11));
    let low = profile(&hear(tap(&[lo])));
    let high = profile(&hear(tap(&[hi])));
    let both = profile(&hear(tap(&[lo, hi])));
    let (rl, rh) = (peak(&low), peak(&high));
    // frequency runs up the band: the higher tone sits higher on the screen (a smaller row), six bands is 6/16 of a
    // band that is 0.72 of the orb tall
    assert!(
        rh + 8 < rl,
        "the high tone sits above the low one: rows {rh} and {rl}"
    );
    // the two tones together light both rows, and the water between them is darker than either
    let mid = (rl + rh) / 2;
    for r in [rl, rh] {
        assert!(
            both[r] > both[mid] + 20.0,
            "row {r} is lit: {} against {}",
            both[r],
            both[mid]
        );
        assert!(
            (both[r] - if r == rl { low[r] } else { high[r] }).abs() < 12.0,
            "row {r} is as bright as alone"
        );
    }
}

#[test]
fn spectrogram_draws_the_taps_bands_in_place_of_the_voiced_model() {
    // the same level, no pitch: a host with no tap paints noise; the tap's tone is a row
    let mut none = Rig::new("spectrogram");
    let mut last = Vec::new();
    for k in 1..=120 {
        last = none.frame(f64::from(k) / 60.0, 0.9, 0.0, false).0;
    }
    let tone = hear(tap(&[centre_hz(8)]));
    assert!(
        change(&last, &tone) > 0.003,
        "the tap's tone is not the untapped noise: {}",
        change(&last, &tone)
    );
}

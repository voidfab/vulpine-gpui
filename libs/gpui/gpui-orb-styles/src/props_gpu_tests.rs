//! The pictures, as properties. Any style through a generated voice (syllables at 2 to 12 a second, any duty and
//! loudness), phase changes, barge-ins and the mic switched off and on, every 60 Hz frame drawn headless on Metal:
//!
//! 1. **No flashes** (WCAG 2.3.1): the frame's mean relative luminance never swings by 0.1 more than six times (three
//!    flashes) in any one second, the rule `alive_tests::no_style_flashes_more_than_three_times_a_second` reads on a
//!    fixed voice, here over generated ones.
//! 2. **No pops**: no frame differs from the one before by more than [`POP`] (the mean absolute change over every
//!    channel of every pixel, 0..1). A spring-driven face moves a few hundredths a frame; a pop is a frame that
//!    changes a large part of the picture at once.
//!
//! Each case prints nothing; a failure names the style, the second and the measured value. The seed is fixed
//! (`props_tests::SEED`); `PROPTEST_RNG_SEED` and `PROPTEST_CASES` override it.

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use crate::props_tests::config;
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{FaceInputs, OrbFace, Phase, STYLES};

const HZ: f64 = 60.0;
const SIDE: u32 = 64;
/// The largest mean change one frame may make over the frame before it (0..1 of full scale).
const POP: f64 = 0.12;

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

/// One stretch of a generated conversation.
#[derive(Clone, Copy, Debug)]
struct Stretch {
    phase: Phase,
    mic: bool,
    /// Syllables a second, the share of each syllable that is voiced, and its level.
    rate: f64,
    duty: f64,
    loud: f64,
    frames: u16,
}

fn stretch() -> impl Strategy<Value = Stretch> {
    (
        prop_oneof![
            Just(Phase::Idle),
            Just(Phase::Listening),
            Just(Phase::Armed),
            Just(Phase::Thinking),
            Just(Phase::Speaking),
        ],
        prop_oneof![5 => Just(true), 1 => Just(false)],
        2.0..12.0f64,
        0.2..0.8f64,
        0.3..=1.0f64,
        12..90u16,
    )
        .prop_map(|(phase, mic, rate, duty, loud, frames)| Stretch {
            phase,
            mic,
            rate,
            duty,
            loud,
            frames,
        })
}

/// The frame's mean relative luminance (sRGB to linear, Rec. 709 weights), premultiplied pixels over black.
fn luminance(rgba: &[u8]) -> f64 {
    let lin = |b: u8| {
        let c = f64::from(b) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let n = rgba.len() / 4;
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|px| 0.2126 * lin(px[0]) + 0.7152 * lin(px[1]) + 0.0722 * lin(px[2]))
        .sum::<f64>()
        / n as f64
}

/// The mean absolute change between two pictures, 0..1.
fn change(a: &[u8], b: &[u8]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(p, q)| f64::from(p.abs_diff(*q)))
        .sum::<f64>()
        / (a.len() as f64 * 255.0)
}

/// The times of the luminance swings of at least `delta` (`alive_tests`' rule).
fn swings(series: &[f64], delta: f64) -> Vec<f64> {
    let mut out = Vec::new();
    let (mut lo, mut hi) = (series[0], series[0]);
    let mut rising: Option<bool> = None;
    for (k, v) in series.iter().copied().enumerate() {
        lo = lo.min(v);
        hi = hi.max(v);
        if rising != Some(true) && v - lo >= delta {
            out.push(k as f64 / HZ);
            rising = Some(true);
            hi = v;
        } else if rising != Some(false) && hi - v >= delta {
            out.push(k as f64 / HZ);
            rising = Some(false);
            lo = v;
        }
    }
    out
}

proptest! {
    #![proptest_config(config(48))]

    /// Properties 1 and 2: no flashes over three a second and no frame that pops, under any generated conversation.
    #[test]
    fn no_style_flashes_or_pops_under_any_conversation(
        style in 0..STYLES.len(),
        stretches in proptest::collection::vec(stretch(), 2..7),
    ) {
        let style = STYLES[style];
        let gpu = gpu();
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let mut face = OrbFace::new(&FaceInputs { style, ..FaceInputs::default() }, 0.0);
        let res = [SIDE as f32; 2];
        let (mut k, mut series, mut prev): (usize, Vec<f64>, Option<Vec<u8>>) = (0, Vec::new(), None);
        for s in &stretches {
            for _ in 0..s.frames {
                k += 1;
                let t = k as f64 / HZ;
                let level = if (t * s.rate).fract() < s.duty { s.loud } else { 0.0 };
                let inputs = FaceInputs {
                    style,
                    phase: s.phase,
                    audio_enabled: s.mic,
                    input: if matches!(s.phase, Phase::Listening | Phase::Armed) { level } else { 0.0 },
                    output: if s.phase == Phase::Speaking { level } else { 0.0 },
                    ..FaceInputs::default()
                };
                let u = face.step(&inputs, t, res).uniforms;
                let pic = picture(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE));
                series.push(luminance(&pic));
                if let Some(p) = &prev {
                    let c = change(p, &pic);
                    if c > POP {
                        return Err(TestCaseError::fail(format!(
                            "{} at {t:.3} s ({:?}, mic {}): the frame changed {c:.3} of full scale at once",
                            style.id, s.phase, s.mic
                        )));
                    }
                }
                prev = Some(pic);
            }
        }
        let times = swings(&series, 0.1);
        let worst = times
            .iter()
            .map(|t0| times.iter().filter(|t| **t >= *t0 && **t < *t0 + 1.0).count())
            .max()
            .unwrap_or(0);
        prop_assert!(worst <= 6, "{}: {worst} luminance swings in one second (three flashes are six)", style.id);
    }
}

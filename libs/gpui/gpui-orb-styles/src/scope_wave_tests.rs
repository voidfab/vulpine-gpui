//! The Scope look draws fox's real voice, read off pictures drawn headless on Metal from a synthetic reply (no audio
//! played): the wave changes the trace, a steady voice draws one picture whatever the frame's offset, a host that stops
//! feeding it gets the synthesized trace back, and Reduce Motion ignores it.

use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::wave::{capture, Wave};
use crate::{find, FaceInputs, OrbFace, Phase};

const SIDE: u32 = 128;
const RATE: f32 = 24_000.0;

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

/// A 220 Hz voice with a second partial, from sample `from`, as the played audio's frame.
fn voice(from: usize) -> Wave {
    let pcm: Vec<f32> = (from..from + 2_048)
        .map(|i| {
            let t = i as f64 / f64::from(RATE);
            (0.3 * (std::f64::consts::TAU * 220.0 * t).sin()
                + 0.12 * (std::f64::consts::TAU * 440.0 * t + 0.6).sin()) as f32
        })
        .collect();
    capture(&pcm, RATE, Some(220.0)).expect("a voiced frame has a wave")
}

struct Rig {
    gpu: Gpu,
    renderer: StyleRenderer,
    face: OrbFace,
}

impl Rig {
    /// The Scope on a speaking face that has settled into it.
    fn speaking(reduced: bool) -> Rig {
        let style = find("scope").expect("the Scope is in the registry");
        let gpu = gpu();
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let face = OrbFace::new(
            &FaceInputs {
                style,
                ..FaceInputs::default()
            },
            0.0,
        );
        let mut rig = Rig {
            gpu,
            renderer,
            face,
        };
        for k in 0..120 {
            rig.draw(k as f64 / 60.0, reduced);
        }
        // the clock the pictures below are drawn at, so a frame at it again is a frame at the same moment
        rig.draw(2.0, reduced);
        rig
    }

    fn draw(&mut self, t: f64, reduced: bool) -> Vec<u8> {
        let inputs = FaceInputs {
            style: self.face.style(),
            phase: Phase::Speaking,
            output: 0.7,
            reduced_motion: reduced,
            ..FaceInputs::default()
        };
        let out = self.face.step(&inputs, t, [SIDE as f32; 2]);
        picture(
            &self.gpu.device,
            &self.gpu.queue,
            &self.renderer,
            &out.uniforms,
            (SIDE, SIDE),
        )
    }

    /// One more frame at the same moment with `wave` fed (or not).
    fn with(&mut self, wave: Option<&Wave>, reduced: bool) -> Vec<u8> {
        self.renderer.set_wave(&self.gpu.queue, wave);
        self.draw(2.0, reduced)
    }
}

#[test]
fn the_real_wave_changes_the_speaking_trace() {
    let mut rig = Rig::speaking(false);
    let synth = rig.with(None, false);
    let real = rig.with(Some(&voice(0)), false);
    assert!(
        change(&synth, &real) > 0.004,
        "the wave is drawn: {}",
        change(&synth, &real)
    );
    assert!(real.chunks(4).any(|p| p[3] > 0), "and it is a picture");
}

#[test]
fn a_steady_voice_draws_one_picture_whatever_the_frames_offset() {
    let mut rig = Rig::speaking(false);
    let a = rig.with(Some(&voice(0)), false);
    for from in [37, 311, 4_113] {
        let b = rig.with(Some(&voice(from)), false);
        assert!(change(&a, &b) < 0.002, "offset {from}: {}", change(&a, &b));
    }
}

#[test]
fn a_different_voice_draws_a_different_figure() {
    let mut rig = Rig::speaking(false);
    let a = rig.with(Some(&voice(0)), false);
    let pcm: Vec<f32> = (0..2_048)
        .map(|i| (0.3 * (std::f64::consts::TAU * 150.0 * i as f64 / f64::from(RATE)).sin()) as f32)
        .collect();
    let plain = capture(&pcm, RATE, Some(150.0)).unwrap();
    let b = rig.with(Some(&plain), false);
    assert!(change(&a, &b) > 0.004, "{}", change(&a, &b));
}

#[test]
fn stopping_the_feed_gives_the_synthesized_trace_back() {
    // two rigs step the same clock; one is fed a wave for a while and then none, the other never is
    let (mut never, mut fed) = (Rig::speaking(false), Rig::speaking(false));
    let wave = voice(0);
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for k in 0..90 {
        let t = 2.0 + f64::from(k) / 60.0;
        never.renderer.set_wave(&never.gpu.queue, None);
        a = never.draw(t, false);
        let feed = (k < 45).then_some(&wave);
        fed.renderer.set_wave(&fed.gpu.queue, feed);
        b = fed.draw(t, false);
    }
    assert!(change(&a, &b) < 1e-6, "{}", change(&a, &b));
}

#[test]
fn reduce_motion_ignores_the_wave() {
    let mut rig = Rig::speaking(true);
    let still = rig.with(None, true);
    let fed = rig.with(Some(&voice(0)), true);
    assert!(change(&still, &fed) < 1e-6, "{}", change(&still, &fed));
}

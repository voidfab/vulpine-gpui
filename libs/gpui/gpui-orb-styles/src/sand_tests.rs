//! The three promises, read off pictures drawn headless on Metal from a synthetic level and pitch track (no audio
//! played):
//!
//! 1. **Pitch picks the figure.** The same sand at two pitches is two different pictures; the same pitch twice is one.
//! 2. **Level drives the dance.** Loud, the sand moves from frame to frame; at silence it does not move at all, whatever
//!    the clock says, and it holds the nodal lines (the picture is the same a second later).
//! 3. **Silence settles.** After the voice stops the face comes to rest (the host stops asking for frames) within the
//!    sand's own settling time.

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

/// A speaking face on the sand, fed `level` and `hz`, stepped to `t`; its picture.
struct Rig {
    gpu: Gpu,
    renderer: StyleRenderer,
    face: OrbFace,
    /// The phase the next frame is drawn in (speaking until a test says the reply is over).
    phase: Phase,
}

impl Rig {
    fn new() -> Rig {
        let style = find("sand").expect("the sand look is in the registry");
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
        }
    }

    /// One 60 Hz frame at `t` speaking at `level` on a voice at `hz`; the picture and whether the face is at rest.
    fn frame(&mut self, t: f64, level: f64, hz: f64) -> (Vec<u8>, bool) {
        let style = self.face.style();
        let inputs = FaceInputs {
            style,
            phase: self.phase,
            output: level,
            ..FaceInputs::default()
        };
        self.face.set_pitch(Some(hz));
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

    /// Speaks steadily at `level` and `hz` for `seconds`, returns the last picture.
    fn hold(&mut self, from: f64, seconds: f64, level: f64, hz: f64) -> (Vec<u8>, f64) {
        let frames = (seconds * 60.0) as usize;
        let mut last = Vec::new();
        for k in 1..=frames {
            last = self.frame(from + k as f64 / 60.0, level, hz).0;
        }
        (last, from + frames as f64 / 60.0)
    }
}

#[test]
fn pitch_picks_the_figure() {
    let mut low = Rig::new();
    let mut high = Rig::new();
    let (a, _) = low.hold(0.0, 3.0, 0.0, 120.0);
    let (b, _) = high.hold(0.0, 3.0, 0.0, 1500.0);
    let mut again = Rig::new();
    let (c, _) = again.hold(0.0, 3.0, 0.0, 120.0);
    assert!(
        change(&a, &b) > 0.01,
        "two pitches, two figures: {}",
        change(&a, &b)
    );
    assert!(
        change(&a, &c) < 1e-6,
        "one pitch, one figure: {}",
        change(&a, &c)
    );
}

#[test]
fn level_makes_the_sand_dance_and_silence_holds_it_still() {
    let mut loud = Rig::new();
    let (_, t) = loud.hold(0.0, 2.0, 0.9, 400.0);
    let (p, _) = loud.frame(t + 1.0 / 60.0, 0.9, 400.0);
    let (q, _) = loud.frame(t + 2.0 / 60.0, 0.9, 400.0);
    let dance = change(&p, &q);
    assert!(dance > 0.004, "loud sand moves between frames: {dance}");

    let mut quiet = Rig::new();
    let (_, t) = quiet.hold(0.0, 4.0, 0.0, 400.0);
    let (p, _) = quiet.frame(t + 1.0 / 60.0, 0.0, 400.0);
    let (q, _) = quiet.frame(t + 1.0, 0.0, 400.0);
    assert!(
        change(&p, &q) < 1e-6,
        "silent sand holds the lines: {}",
        change(&p, &q)
    );
}

#[test]
fn silence_settles_the_sand_to_rest() {
    let mut rig = Rig::new();
    let (_, mut t) = rig.hold(0.0, 2.0, 0.9, 400.0);
    // The reply is over: the phase goes back to idle (a face at rest is an idle one, as for every style).
    rig.phase = Phase::Idle;
    let mut rested = None;
    for k in 1..=60 * 8 {
        t += 1.0 / 60.0;
        let (_, settled) = rig.frame(t, 0.0, 400.0);
        if settled && rested.is_none() {
            rested = Some(f64::from(k) / 60.0);
        }
    }
    let s = rested.expect("the sand comes to rest after the voice stops");
    assert!(s < 6.0, "settled after {s} s");
}

/// The figure follows the pitch the played audio has. Two synthetic vowels (140 Hz and 260 Hz) are read by
/// `f0::estimate` the way the Glyph reads what plays and handed to the face: two clips, two figures; the same clip
/// twice, one.
#[test]
fn the_estimate_of_reply_audio_picks_the_figure() {
    use crate::f0::estimate;
    use crate::f0_tests::{vowel, RATE};
    let drawn = |f0: f64| {
        let clip = vowel(f0, 0.2);
        let hz = estimate(&clip, RATE).expect("a vowel is voiced");
        let mut rig = Rig::new();
        rig.hold(0.0, 3.0, 0.0, hz).0
    };
    let (low, high, again) = (drawn(140.0), drawn(260.0), drawn(140.0));
    assert!(
        change(&low, &high) > 0.005,
        "two voices, two figures: {}",
        change(&low, &high)
    );
    assert!(change(&low, &again) < 1e-6, "one voice, one figure");
}

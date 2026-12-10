//! The Hypercube look, read off pictures drawn headless on Metal: a tesseract is drawn in every state and at every
//! size, it turns while a state moves and rests (0 frames) when the face does, the mic twists and lights it, the comet
//! runs and each state wears its own colours; Reduce Motion is one picture.

use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, Phase};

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

/// One face on the Hypercube, stepped on a 60 Hz clock.
struct Rig {
    gpu: Gpu,
    renderer: StyleRenderer,
    face: OrbFace,
    side: u32,
}

impl Rig {
    fn new(side: u32) -> Rig {
        let style = find("hypercube").expect("the look is in the registry");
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
            side,
        }
    }

    /// One frame at `t` in `phase` with the mic at `input` and the voice at `output`: the picture and whether the
    /// face is at rest.
    fn frame(
        &mut self,
        t: f64,
        phase: Phase,
        input: f64,
        output: f64,
        reduced: bool,
    ) -> (Vec<u8>, bool) {
        let style = self.face.style();
        let inputs = FaceInputs {
            style,
            phase,
            input,
            output,
            reduced_motion: reduced,
            ..FaceInputs::default()
        };
        let out = self.face.step(&inputs, t, [self.side as f32; 2]);
        let pic = picture(
            &self.gpu.device,
            &self.gpu.queue,
            &self.renderer,
            &out.uniforms,
            (self.side, self.side),
        );
        (pic, out.settled)
    }

    /// `seconds` of `phase` from `from` (a steady level), the last picture and the clock.
    fn run(
        &mut self,
        from: f64,
        seconds: f64,
        phase: Phase,
        input: f64,
        output: f64,
    ) -> (Vec<u8>, f64) {
        let frames = (seconds * 60.0) as usize;
        let mut last = Vec::new();
        for k in 1..=frames {
            last = self
                .frame(from + k as f64 / 60.0, phase, input, output, false)
                .0;
        }
        (last, from + frames as f64 / 60.0)
    }
}

/// The light the picture carries: the sum of its premultiplied colour, and its mean colour over the lit pixels.
fn light(pic: &[u8]) -> u64 {
    pic.as_chunks::<4>()
        .0
        .iter()
        .map(|p| u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]))
        .sum()
}

fn mean_rgb(pic: &[u8]) -> [f64; 3] {
    let mut sum = [0.0f64; 3];
    let mut n = 0.0f64;
    for p in pic.as_chunks::<4>().0.iter().filter(|p| p[3] > 0) {
        for k in 0..3 {
            sum[k] += f64::from(p[k]);
        }
        n += 1.0;
    }
    sum.map(|s| s / n.max(1.0))
}

/// Pixels bright enough to be a line, not the glass (the glass is under 60 in every channel).
fn lines(pic: &[u8]) -> usize {
    pic.as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0].max(p[1]).max(p[2]) > 110)
        .count()
}

#[test]
fn the_tesseract_is_drawn_in_every_state_and_at_every_size() {
    for side in [12u32, 20, 32, 64, 128, 256] {
        let mut rig = Rig::new(side);
        for (k, phase) in [
            Phase::Idle,
            Phase::Listening,
            Phase::Thinking,
            Phase::Speaking,
        ]
        .into_iter()
        .enumerate()
        {
            let (pic, _) = rig.run(k as f64 * 3.0, 1.0, phase, 0.4, 0.4);
            assert!(lines(&pic) > 0, "{phase:?} at {side} px draws no line");
            // premultiplied: no channel is lit past the pixel's coverage
            assert!(
                pic.as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[0].max(p[1]).max(p[2]) <= p[3].saturating_add(1)),
                "{phase:?} at {side} px"
            );
        }
    }
}

#[test]
fn nothing_is_drawn_outside_the_disc() {
    let mut rig = Rig::new(128);
    let (pic, _) = rig.run(0.0, 2.0, Phase::Speaking, 0.0, 1.0);
    let side = 128usize;
    for (i, p) in pic.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (
            (i % side) as f64 + 0.5 - 64.0,
            (i / side) as f64 + 0.5 - 64.0,
        );
        if (x * x + y * y).sqrt() > 64.0 {
            assert_eq!(p, &[0, 0, 0, 0], "pixel {i} is lit outside the stage");
        }
    }
}

#[test]
fn it_turns_while_a_state_moves_and_comes_to_rest() {
    let mut rig = Rig::new(96);
    let (a, t) = rig.run(0.0, 1.0, Phase::Thinking, 0.0, 0.0);
    let (b, t) = rig.run(t, 0.5, Phase::Thinking, 0.0, 0.0);
    assert!(
        change(&a, &b) > 0.004,
        "a thinking cube turns: {}",
        change(&a, &b)
    );
    // the comet runs: its head is on another edge half a second later even where the cube is the same pose
    let mut rested = None;
    let mut t = t;
    for k in 1..=(12.0 * 60.0) as usize {
        t += 1.0 / 60.0;
        if rig.frame(t, Phase::Idle, 0.0, 0.0, false).1 {
            rested = Some(k as f64 / 60.0);
            break;
        }
    }
    let s = rested.expect("the cube comes to rest after the state goes idle");
    assert!(s < 6.0, "at rest after {s} s");
    let (p, _) = rig.frame(t + 5.0, Phase::Idle, 0.0, 0.0, false);
    let (q, _) = rig.frame(t + 6.0, Phase::Idle, 0.0, 0.0, false);
    assert!(
        change(&p, &q) < 1e-6,
        "an idle cube does not move: {}",
        change(&p, &q)
    );
}

#[test]
fn the_mic_twists_and_lights_the_cube_while_it_listens() {
    let lit = |level: f64| {
        let mut rig = Rig::new(96);
        let (pic, _) = rig.run(0.0, 1.0, Phase::Listening, level, 0.0);
        pic
    };
    let (quiet, loud) = (lit(0.0), lit(0.9));
    assert!(
        change(&quiet, &loud) > 0.004,
        "the level moves the picture: {}",
        change(&quiet, &loud)
    );
    assert!(
        light(&loud) > light(&quiet),
        "a louder mic is a brighter cube: {} vs {}",
        light(&quiet),
        light(&loud)
    );
}

#[test]
fn the_voice_swells_the_cube_while_it_speaks() {
    let lit = |level: f64| {
        let mut rig = Rig::new(96);
        let (pic, _) = rig.run(0.0, 1.0, Phase::Speaking, 0.0, level);
        pic
    };
    let (soft, loud) = (lit(0.05), lit(0.95));
    assert!(
        light(&loud) > light(&soft),
        "a loud reply is a brighter cube: {} vs {}",
        light(&soft),
        light(&loud)
    );
    assert!(
        lines(&loud) > lines(&soft),
        "and a thicker one: {} vs {}",
        lines(&soft),
        lines(&loud)
    );
}

#[test]
fn each_state_wears_its_own_colours() {
    let mean = |phase: Phase| {
        let mut rig = Rig::new(96);
        mean_rgb(&rig.run(0.0, 2.0, phase, 0.3, 0.3).0)
    };
    let (idle, listening, thinking, speaking) = (
        mean(Phase::Idle),
        mean(Phase::Listening),
        mean(Phase::Thinking),
        mean(Phase::Speaking),
    );
    // listening is teal (green over red), thinking violet (blue over green), speaking amber (red over blue)
    assert!(listening[1] > listening[0], "teal: {listening:?}");
    assert!(thinking[2] > thinking[1], "violet: {thinking:?}");
    assert!(speaking[0] > speaking[2], "amber: {speaking:?}");
    for (name, other) in [
        ("listening", listening),
        ("thinking", thinking),
        ("speaking", speaking),
    ] {
        let gap: f64 = idle.iter().zip(other).map(|(a, b)| (a - b).abs()).sum();
        assert!(
            gap > 4.0,
            "{name} wears idle's colours: {idle:?} vs {other:?}"
        );
    }
}

#[test]
fn the_same_clock_draws_the_same_cube_byte_for_byte() {
    let mut a = Rig::new(96);
    let mut b = Rig::new(96);
    let (p, _) = a.run(0.0, 1.5, Phase::Thinking, 0.0, 0.0);
    let (q, _) = b.run(0.0, 1.5, Phase::Thinking, 0.0, 0.0);
    assert!(change(&p, &q) < 1e-9, "{}", change(&p, &q));
}

#[test]
fn under_reduced_motion_it_is_one_picture() {
    let mut rig = Rig::new(96);
    let (a, _) = rig.frame(1.0, Phase::Thinking, 0.0, 0.0, true);
    let (b, _) = rig.frame(3.0, Phase::Thinking, 0.0, 0.7, true);
    assert!(change(&a, &b) < 1e-6, "{}", change(&a, &b));
    assert!(lines(&a) > 0, "the still shows the tesseract");
}

//! Every style but the Iris drawn on the GPU in each voice state and held apart, frame against frame.
//!
//! - **The states read apart.** Each state is drawn at silence after 3 s, and every other state's frame is redrawn on
//!   the first one's clocks (the ambient and flow clocks and every integrated rate), so only what the state means can
//!   tell two frames apart. Listening before the user says a word must not look like idle.
//! - **The voice shapes it.** Listening on a loud mic against a silent one, and speaking on a loud voice against a
//!   quiet one, on the same clocks: the level alone must move the picture.
//! - **The mic off wears the shared grey.** Every style's mic-off frame is near the warm grey, a style whose colours
//!   live in its WGSL too.
//! - **Nothing flashes more than three times a second** (WCAG 2.3.1). Each style is driven through a fast voice (8
//!   syllables a second) listening and speaking, every 60 Hz frame drawn, and the frame's mean relative luminance is
//!   read as one signal: a flash is a pair of opposing swings of at least 0.1, and no second may hold more than three.
//!   The whole frame is one region, the strictest reading for an orb this size.

use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{FaceInputs, OrbFace, OrbStyle, Phase, Uniforms, IRIS, STYLES};

const SIZE: u32 = 128;
const HZ: f64 = 60.0;
/// A pixel differs when a channel moves by more than this many levels of 255.
const PIXEL_DELTA: u8 = 8;
/// Two frames read apart when at least this share of the target's pixels differ.
const APART: f64 = 0.04;

pub(crate) struct Gpu {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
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

/// A headless Metal device (the shutter's and Signal's GPU tests share it).
pub(crate) fn gpu() -> Gpu {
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

/// The styles this test answers for: every style but the Iris, and every face: a face is held to what an orb is held to
/// (four states apart, both voices, the mic off, no flashing).
fn styles() -> impl Iterator<Item = &'static OrbStyle> {
    STYLES
        .iter()
        .copied()
        .filter(|s| !std::ptr::eq(*s, IRIS))
        .chain(crate::faces::FACES.iter().map(|f| f.style))
}

/// The share of the picture two states, or a quiet and a loud voice, must differ by. An orb fills its stage, so a
/// change moves a share of the whole picture ([`APART`]), and so do the LED faces' lamps and housings. The SVG faces
/// are a few strokes on bare ground and the Cast faces a sparse grid of glyphs: both are told apart by where their
/// marks are, and are held to a quarter of it.
fn apart(style: &OrbStyle) -> f64 {
    if style.id.starts_with("phonogram/") || style.id.starts_with("cast/") {
        APART / 4.0
    } else {
        APART
    }
}

/// The face's frame after `seconds` at 60 Hz in `phase`, from rest at idle.
fn settled(style: &'static OrbStyle, inputs: FaceInputs, seconds: f64) -> Uniforms {
    let mut face = OrbFace::new(
        &FaceInputs {
            style,
            ..FaceInputs::default()
        },
        0.0,
    );
    let inputs = FaceInputs { style, ..inputs };
    let mut u = Uniforms::default();
    for k in 1..=(seconds * HZ) as usize {
        u = face
            .step(&inputs, k as f64 / HZ, [SIZE as f32, SIZE as f32])
            .uniforms;
    }
    u
}

/// `u` on `reference`'s clocks: the ambient and flow clocks and every integrated rate.
fn on_clocks_of(style: &OrbStyle, reference: &Uniforms, u: &Uniforms) -> Uniforms {
    let mut out = *u;
    let [time, anim, _, _] = reference.clocks_and_levels();
    out.set_clocks(time, anim);
    for (i, p) in style.params.iter().enumerate() {
        if p.integrate {
            out.set_param(i, reference.param(i));
        }
    }
    out
}

/// The share of pixels where any channel differs by more than [`PIXEL_DELTA`].
fn differing(a: &[u8], b: &[u8]) -> f64 {
    let n = a.len() / 4;
    let moved = a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .filter(|(x, y)| {
            x.iter()
                .zip(y.iter())
                .any(|(p, q)| p.abs_diff(*q) > PIXEL_DELTA)
        })
        .count();
    moved as f64 / n as f64
}

fn phase_at(phase: Phase, input: f64, output: f64) -> FaceInputs {
    FaceInputs {
        phase,
        input,
        output,
        ..FaceInputs::default()
    }
}

/// Every pair of the four states reads apart at silence on the same clocks.
#[test]
fn every_style_draws_its_four_states_apart_on_the_same_clock() {
    let gpu = gpu();
    let states = [
        ("idle", phase_at(Phase::Idle, 0.0, 0.0)),
        ("listening", phase_at(Phase::Listening, 0.0, 0.0)),
        ("thinking", phase_at(Phase::Thinking, 0.0, 0.0)),
        ("speaking", phase_at(Phase::Speaking, 0.0, 0.0)),
    ];
    let mut alike = Vec::new();
    for style in styles() {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let frames: Vec<Uniforms> = states
            .iter()
            .map(|(_, f)| settled(style, *f, 3.0))
            .collect();
        // The listening frame's clocks: the idle frame's have stopped, so they would hold every state still.
        let reference = frames[1];
        let pictures: Vec<Vec<u8>> = frames
            .iter()
            .map(|u| {
                let u = on_clocks_of(style, &reference, u);
                picture(&gpu.device, &gpu.queue, &renderer, &u, (SIZE, SIZE))
            })
            .collect();
        let mut closest = (f64::INFINITY, 0, 0);
        for a in 0..states.len() {
            for b in a + 1..states.len() {
                let share = differing(&pictures[a], &pictures[b]);
                if share < closest.0 {
                    closest = (share, a, b);
                }
                if share < apart(style) {
                    alike.push(format!(
                        "{} {}~{} ({:.3})",
                        style.id, states[a].0, states[b].0, share
                    ));
                }
            }
        }
        // the margin, printed under --nocapture: the closest pair of states and the share of pixels between them
        eprintln!(
            "{} closest: {}~{} {:.3}",
            style.id, states[closest.1].0, states[closest.2].0, closest.0
        );
    }
    assert!(
        alike.is_empty(),
        "states that read alike at silence on one clock: {alike:?}"
    );
}

/// The user's level moves a listening frame and the agent's level a speaking one, on the same clocks.
#[test]
fn the_voice_shapes_every_style_while_listening_and_while_speaking() {
    let gpu = gpu();
    let mut deaf = Vec::new();
    for style in styles() {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        for (word, quiet, loud) in [
            (
                "listening",
                phase_at(Phase::Listening, 0.0, 0.0),
                phase_at(Phase::Listening, 0.7, 0.0),
            ),
            (
                "speaking",
                phase_at(Phase::Speaking, 0.0, 0.1),
                phase_at(Phase::Speaking, 0.0, 0.8),
            ),
        ] {
            let q = settled(style, quiet, 3.0);
            let l = on_clocks_of(style, &q, &settled(style, loud, 3.0));
            let share = differing(
                &picture(&gpu.device, &gpu.queue, &renderer, &q, (SIZE, SIZE)),
                &picture(&gpu.device, &gpu.queue, &renderer, &l, (SIZE, SIZE)),
            );
            if share < apart(style) {
                deaf.push(format!("{} {word} ({share:.3})", style.id));
            }
        }
    }
    assert!(deaf.is_empty(), "the level does not move: {deaf:?}");
}

/// The mean chroma (max minus min channel, straight alpha) of a frame's covered pixels.
fn chroma(rgba: &[u8]) -> f64 {
    let (mut sum, mut n) = (0.0, 0usize);
    for px in rgba.as_chunks::<4>().0 {
        let a = f64::from(px[3]) / 255.0;
        if a < 0.5 {
            continue;
        }
        let c = |i: usize| f64::from(px[i]) / 255.0 / a;
        let (r, g, b) = (c(0), c(1), c(2));
        sum += r.max(g).max(b) - r.min(g).min(b);
        n += 1;
    }
    if n == 0 {
        0.0
    } else {
        sum / n as f64
    }
}

/// With the mic off every style fades toward the shared warm grey, including one whose colours live in its WGSL.
#[test]
fn the_mic_off_greys_every_style_on_the_gpu() {
    let gpu = gpu();
    let mut bright = Vec::new();
    for style in styles() {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let off = FaceInputs {
            audio_enabled: false,
            ..FaceInputs::default()
        };
        let u = settled(style, off, 3.0);
        let c = chroma(&picture(
            &gpu.device,
            &gpu.queue,
            &renderer,
            &u,
            (SIZE, SIZE),
        ));
        if c > 0.15 {
            bright.push(format!("{} ({c:.3})", style.id));
        }
    }
    assert!(
        bright.is_empty(),
        "kept their colour with the mic off: {bright:?}"
    );
}

/// Baked-colour SHDR-11 responds to small mode while retaining the existing mic-off fade.
#[test]
fn baked_colour_orbital_small_and_mic_off() {
    let gpu = gpu();
    let style = STYLES.iter().copied().find(|s| s.id == "orbital").unwrap();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let on = settled(style, FaceInputs::default(), 3.0);
    let small = settled(
        style,
        FaceInputs {
            small: true,
            ..FaceInputs::default()
        },
        3.0,
    );
    let off = settled(
        style,
        FaceInputs {
            audio_enabled: false,
            ..FaceInputs::default()
        },
        3.0,
    );
    let small = on_clocks_of(style, &on, &small);
    let off = on_clocks_of(style, &on, &off);
    let draw = |u| picture(&gpu.device, &gpu.queue, &renderer, u, (SIZE, SIZE));
    let (on_picture, small_picture, off_picture) = (draw(&on), draw(&small), draw(&off));
    assert!(
        differing(&on_picture, &small_picture) > APART,
        "small mode did not affect the picture"
    );
    assert!(
        chroma(&on_picture) > chroma(&off_picture) * 1.2,
        "muting did not reduce chroma"
    );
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

/// A storm must remain weather between strikes, not re-roll most of its face every frame. The full-frame WCAG average
/// can hide local flashes that cancel out spatially; measure the opaque disc too.
#[test]
fn storm_keeps_its_weather_between_frames() {
    let gpu = gpu();
    let style = STYLES.iter().copied().find(|s| s.id == "storm").unwrap();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    for phase in [Phase::Listening, Phase::Thinking, Phase::Speaking] {
        let inputs = FaceInputs {
            style,
            phase,
            input: 0.65,
            output: 0.65,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&inputs, 0.0);
        let mut previous: Option<Vec<u8>> = None;
        let mut worst = 0.0_f64;
        for k in 1..=300 {
            let u = face
                .step(&inputs, k as f64 / HZ, [SIZE as f32, SIZE as f32])
                .uniforms;
            let frame = picture(&gpu.device, &gpu.queue, &renderer, &u, (SIZE, SIZE));
            if k > 180
                && let Some(before) = &previous
            {
                let mut opaque = 0;
                let mut flashed = 0;
                for (a, b) in before
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(frame.as_chunks::<4>().0)
                {
                    if a[3] < 250 || b[3] < 250 {
                        continue;
                    }
                    opaque += 1;
                    if (luminance(a) - luminance(b)).abs() > 0.1 {
                        flashed += 1;
                    }
                }
                assert!(opaque > 100, "storm disappeared in {phase:?}, frame {k}");
                worst = worst.max(flashed as f64 / f64::from(opaque));
            }
            previous = Some(frame);
        }
        eprintln!("storm {phase:?}: largest share flashing per frame {worst:.4}");
        assert!(
            worst < 0.25,
            "{phase:?}: {:.1}% of the opaque storm flashes in one 60 Hz frame",
            worst * 100.0
        );
    }
}

/// The times (seconds) of the swings in `series` (one value per 60 Hz frame): a swing is a turn of at least `delta`
/// from the last extreme, in the opposite direction to the swing before it.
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

/// WCAG 2.3.1 on every style: a fast voice never makes a style flash more than three times in any second.
#[test]
fn no_style_flashes_more_than_three_times_a_second() {
    const SMALL: u32 = 64;
    let gpu = gpu();
    let mut flashing = Vec::new();
    for style in styles() {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        for phase in [Phase::Listening, Phase::Speaking] {
            let mut face = OrbFace::new(
                &FaceInputs {
                    style,
                    ..FaceInputs::default()
                },
                0.0,
            );
            let mut series = Vec::new();
            for k in 1..=(5.0 * HZ) as usize {
                let t = k as f64 / HZ;
                // 8 syllables a second, full level, silence between: harsher than speech.
                let level = if (t * 8.0).fract() < 0.45 { 1.0 } else { 0.0 };
                let inputs = FaceInputs {
                    style,
                    phase,
                    input: if phase == Phase::Listening {
                        level
                    } else {
                        0.0
                    },
                    output: if phase == Phase::Speaking { level } else { 0.0 },
                    ..FaceInputs::default()
                };
                let u = face.step(&inputs, t, [SMALL as f32, SMALL as f32]).uniforms;
                series.push(luminance(&picture(
                    &gpu.device,
                    &gpu.queue,
                    &renderer,
                    &u,
                    (SMALL, SMALL),
                )));
            }
            // Skip the first second (the state's own glide in), then count swings in every one-second window.
            let times: Vec<f64> = swings(&series, 0.1)
                .into_iter()
                .filter(|t| *t >= 1.0)
                .collect();
            let worst = times
                .iter()
                .map(|t0| {
                    times
                        .iter()
                        .filter(|t| **t >= *t0 && **t < *t0 + 1.0)
                        .count()
                })
                .max()
                .unwrap_or(0);
            // three flashes are six opposing swings
            if worst > 6 {
                flashing.push(format!(
                    "{} {phase:?}: {worst} swings in a second",
                    style.id
                ));
            }
        }
    }
    assert!(
        flashing.is_empty(),
        "flash more than three times a second: {flashing:?}"
    );
}

/// The Iris's two thinking reticles on the GPU, through a search, its hand-off to the speaking lock and back: inside
/// the lens no frame lights or darkens more than a quarter of its pixels by 0.1 of luminance at once (a pop, as
/// `storm_keeps_its_weather_between_frames` reads it), and the lens's mean luminance swings at most six times in any
/// second (WCAG 2.3.1's three flashes). The sparks, the brackets and the lock flash are held to it.
#[test]
fn the_iris_reticles_neither_pop_nor_flash_on_the_gpu() {
    const SIDE: u32 = 256;
    let gpu = gpu();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, IRIS);
    let ret_style = IRIS.param_index("ret_style").expect("ret_style");
    let script = [
        (0.5, Phase::Idle),
        (4.0, Phase::Thinking),
        (1.5, Phase::Speaking),
        (1.0, Phase::Thinking),
        (1.0, Phase::Idle),
    ];
    let half = f64::from(SIDE) / 2.0;
    // Inside the blades' circle (51 face units, the bezel's 57 at 0.9 of the half side since the resize).
    let lens = |i: usize| {
        let (x, y) = (
            (i % SIDE as usize) as f64 + 0.5 - half,
            (i / SIDE as usize) as f64 + 0.5 - half,
        );
        (x * x + y * y).sqrt() < half * 0.9 * 51.0 / 57.0
    };
    let inside: Vec<usize> = (0..(SIDE * SIDE) as usize).filter(|i| lens(*i)).collect();
    for (word, variant) in [("arcs", 0.0), ("target lock", 1.0)] {
        let first = FaceInputs {
            style: IRIS,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&first, 0.0);
        let (mut t, mut previous) = (0.0, None::<Vec<u8>>);
        let (mut worst, mut series) = (0.0_f64, Vec::new());
        for (seconds, phase) in script {
            for _ in 0..(seconds * HZ) as usize {
                t += 1.0 / HZ;
                let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
                let inputs = FaceInputs {
                    phase,
                    output: if phase == Phase::Speaking {
                        syllable
                    } else {
                        0.0
                    },
                    ..first
                };
                let mut u = face.step(&inputs, t, [SIDE as f32, SIDE as f32]).uniforms;
                u.set_param(ret_style, variant);
                let frame = picture(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE));
                let px = frame.as_chunks::<4>().0;
                series.push(
                    inside.iter().map(|i| luminance(&px[*i])).sum::<f64>() / inside.len() as f64,
                );
                if let Some(before) = &previous {
                    let was = before.as_chunks::<4>().0;
                    let jumped = inside
                        .iter()
                        .filter(|i| (luminance(&was[**i]) - luminance(&px[**i])).abs() > 0.1)
                        .count();
                    worst = worst.max(jumped as f64 / inside.len() as f64);
                }
                previous = Some(frame);
            }
        }
        let times = swings(&series, 0.1);
        let flashes = times
            .iter()
            .map(|t0| {
                times
                    .iter()
                    .filter(|t| **t >= *t0 && **t < *t0 + 1.0)
                    .count()
            })
            .max()
            .unwrap_or(0);
        eprintln!("iris {word}: largest share of the lens jumping in a frame {worst:.4}, {flashes} swings in a second");
        assert!(
            worst < 0.25,
            "{word}: {:.1}% of the lens jumps in one frame",
            worst * 100.0
        );
        assert!(
            flashes <= 6,
            "{word}: {flashes} swings of the lens's luminance in one second"
        );
    }
}

/// The coverage that marks a style's body: a half, or for Cloud, a soft volume whose density thins to nothing at its
/// silhouette, a fifth (its half-opaque core is two thirds of its silhouette, and growing it to the others' size threw
/// wisps past the clip).
fn soft(style: &OrbStyle) -> f64 {
    if style.id == "cloud" {
        0.2
    } else {
        0.5
    }
}

/// How far a picture's body reaches, as a fraction of the frame's half side: the outermost ring (bins of 0.01) whose
/// pixels are on average at least `opaque` covered (a half for a solid body). A faint halo beyond the body does not
/// count.
pub(crate) fn body_reach(rgba: &[u8], side: u32, opaque: f64) -> f64 {
    const BINS: usize = 101;
    let half = f64::from(side) / 2.0;
    let (mut sum, mut n) = ([0.0_f64; BINS], [0usize; BINS]);
    for (i, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (
            (i % side as usize) as f64 + 0.5 - half,
            (i / side as usize) as f64 + 0.5 - half,
        );
        let bin = ((x * x + y * y).sqrt() / half * 100.0) as usize;
        if bin < BINS {
            sum[bin] += f64::from(px[3]) / 255.0;
            n[bin] += 1;
        }
    }
    (0..BINS)
        .rev()
        .find(|b| n[*b] > 0 && sum[*b] / n[*b] as f64 >= opaque)
        .map_or(0.0, |b| b as f64 / 100.0)
}

/// The styles whose ring is light, not a body, each with why. Aura lost its dark glass; what remains is a ring of light
/// at its own radius, whose half-covered reach (0.73 of the frame) is the hoop's, not a body's. It is held to no other
/// bound less: the no-pulse limit (`aura_veil_tests`) and every other test stay as they are. The only exemption.
pub(crate) const LIGHT_NOT_A_BODY: &[(&str, &str)] = &[(
    "aura",
    "a ring of light with no glass behind it: its reach is the hoop's, not a body's",
)];

/// Every registry style's body fills the same band of its frame, in every awake state and drawn small. Each style is
/// drawn settled under Reduce Motion, and its body's reach must lie between 0.05 under and 0.06 over the registry's
/// median reach for that state.
#[test]
fn every_style_fills_the_same_share_of_its_frame() {
    const SIDE: u32 = 200;
    let gpu = gpu();
    // The mic off is not measured here: every style but Signal then wears the shutter, which fills the clip
    // (`the_mic_off_shutter_fills_the_clip_and_nothing_spills`), and Signal's is its sparse no-signal dither.
    let states: [(&str, Phase, bool, bool); 5] = [
        ("idle", Phase::Idle, true, false),
        ("listening", Phase::Listening, true, false),
        ("thinking", Phase::Thinking, true, false),
        ("speaking", Phase::Speaking, true, false),
        ("small", Phase::Idle, true, true),
    ];
    let mut off = Vec::new();
    for (word, phase, audio, small) in states {
        let mut reach = Vec::new();
        for style in STYLES
            .iter()
            .copied()
            .filter(|s| !LIGHT_NOT_A_BODY.iter().any(|(id, _)| *id == s.id))
        {
            let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
            let inputs = FaceInputs {
                style,
                phase,
                audio_enabled: audio,
                small,
                reduced_motion: true,
                ..FaceInputs::default()
            };
            let mut face = OrbFace::new(&inputs, 0.0);
            face.step(&inputs, 0.0, [SIDE as f32; 2]);
            let u = face.step(&inputs, 1.0, [SIDE as f32; 2]).uniforms;
            let rgba = picture(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE));
            reach.push((style.id, body_reach(&rgba, SIDE, soft(style))));
        }
        let mut sorted: Vec<f64> = reach.iter().map(|r| r.1).collect();
        sorted.sort_by(f64::total_cmp);
        let median = sorted[sorted.len() / 2];
        eprintln!("{word}: median reach {median:.2}: {reach:?}");
        for (id, r) in reach {
            // A style may swell a little past the others while it speaks or thinks (Orbital reaches 0.92 thinking).
            if r < median - 0.05 || r > median + 0.06 {
                off.push(format!("{id} {word} {r:.2} (median {median:.2})"));
            }
        }
    }
    assert!(
        off.is_empty(),
        "a style's body is not the others' size: {off:?}"
    );
}

/// How a Storm run's frames arrive: a fixed rate, or a loaded laptop's uneven frames (dropped frames, stalls of 33 to
/// 80 ms, short bursts), as an orb window saw them while other jobs ran WebKit gates and bun tests on the same machine.
#[derive(Clone, Copy, PartialEq)]
enum Pace {
    Hz(f64),
    Loaded,
}

/// One Storm scenario for [`storm_stays_weather_on_every_axis_a_viewer_can_reach`].
struct StormRun {
    word: &'static str,
    /// (seconds, phase, mic on) in turn.
    script: &'static [(f64, Phase, bool)],
    pace: Pace,
    /// A speech-like level (syllables at 4 to 8 a second, square edges) rather than a held one.
    spiky: bool,
    /// Seconds already on the clocks, as after hours of a Glyph left running.
    aged: f64,
    small: bool,
    /// Switching between the Iris and Storm every 0.7 s.
    switching: bool,
}

const fn storm_run(
    word: &'static str,
    script: &'static [(f64, Phase, bool)],
    pace: Pace,
) -> StormRun {
    StormRun {
        word,
        script,
        pace,
        spiky: true,
        aged: 0.0,
        small: false,
        switching: false,
    }
}

/// The bound held only for a held level of 0.65 from a fresh clock at a steady 60 Hz. Storm is walked over what a live
/// orb reaches: a spiky voice and mic (the onsets kick the lightning), every state change and the mic off and on,
/// switching from the Iris and back, hours on the clocks, the 120 Hz laptop, frames arriving unevenly under load, and
/// the small size. Between two frames a person sees (at a fixed rate, a sixtieth of a second apart; under load, each
/// frame drawn), under a quarter of the opaque ball may change luminance by more than 0.1; at a fixed rate the ball's
/// mean luminance swings at most six times in any second (three flashes).
#[test]
fn storm_stays_weather_on_every_axis_a_viewer_can_reach() {
    use Phase::{Idle, Listening, Speaking, Thinking};
    const WALK: &[(f64, Phase, bool)] = &[
        (1.0, Idle, true),
        (2.0, Listening, true),
        (1.5, Thinking, true),
        (2.5, Speaking, true),
        (0.8, Idle, false),
        (0.8, Idle, true),
        (1.5, Speaking, true),
        (1.0, Idle, true),
    ];
    const SPEAK: &[(f64, Phase, bool)] = &[(0.5, Idle, true), (4.0, Speaking, true)];
    const LISTEN: &[(f64, Phase, bool)] = &[(0.5, Idle, true), (4.0, Listening, true)];
    let runs = [
        storm_run("speaking, a spiky voice", SPEAK, Pace::Hz(60.0)),
        storm_run("listening, a spiky mic", LISTEN, Pace::Hz(60.0)),
        storm_run("every state, spiky", WALK, Pace::Hz(60.0)),
        storm_run("every state, 120 Hz", WALK, Pace::Hz(120.0)),
        storm_run("every state, frames under load", WALK, Pace::Loaded),
        StormRun {
            switching: true,
            ..storm_run("switching from the Iris and back", WALK, Pace::Hz(60.0))
        },
        StormRun {
            switching: true,
            ..storm_run("switching, frames under load", WALK, Pace::Loaded)
        },
        // Reported on a desktop Mac: fine for about two minutes, then flashing at random, coming and going.
        StormRun {
            aged: 120.0,
            ..storm_run("every state, two minutes in", WALK, Pace::Hz(60.0))
        },
        StormRun {
            aged: 300.0,
            ..storm_run("every state, five minutes in", WALK, Pace::Hz(60.0))
        },
        StormRun {
            aged: 900.0,
            ..storm_run("every state, fifteen minutes in", WALK, Pace::Hz(60.0))
        },
        StormRun {
            aged: 3600.0,
            ..storm_run("every state, an hour in", WALK, Pace::Hz(60.0))
        },
        StormRun {
            aged: 7200.0,
            ..storm_run("every state, two hours in", WALK, Pace::Hz(60.0))
        },
        StormRun {
            aged: 86_400.0,
            spiky: false,
            ..storm_run("every state, a day in", WALK, Pace::Hz(60.0))
        },
        StormRun {
            small: true,
            ..storm_run("every state, small", WALK, Pace::Hz(60.0))
        },
    ];
    let gpu = gpu();
    let storm = STYLES.iter().copied().find(|s| s.id == "storm").unwrap();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, storm);
    let (speed, spin) = (
        storm.param_index("speed").unwrap(),
        storm.param_index("spin").unwrap(),
    );
    let mut flashy = Vec::new();
    for run in runs {
        let first = FaceInputs {
            style: storm,
            small: run.small,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&first, 0.0);
        let mut next = crate::face::splitmix32(0x3e04);
        let (mut t, mut since_sample) = (0.0, 0.0);
        let mut last: Option<Vec<u8>> = None;
        let (mut series, mut worst) = (Vec::new(), (0.0_f64, 0.0_f64));
        for (seconds, phase, audio) in run.script {
            let end = t + seconds;
            while t < end {
                let dt = match run.pace {
                    Pace::Hz(hz) => 1.0 / hz,
                    Pace::Loaded => {
                        let r = next();
                        if r < 0.55 {
                            1.0 / 60.0
                        } else if r < 0.7 {
                            1.0 / 120.0
                        } else if r < 0.85 {
                            0.033
                        } else if r < 0.95 {
                            0.05
                        } else {
                            0.08
                        }
                    }
                };
                t += dt;
                since_sample += dt;
                let level = if run.spiky {
                    let rate = 4.0 + 4.0 * (0.5 + 0.5 * (t * 0.7).sin());
                    if (t * rate).fract() < 0.4 {
                        0.9
                    } else {
                        0.05
                    }
                } else {
                    0.65
                };
                let style = if run.switching && (t / 0.7) as usize % 2 == 1 {
                    IRIS
                } else {
                    storm
                };
                let inputs = FaceInputs {
                    phase: *phase,
                    audio_enabled: *audio,
                    input: if *phase == Listening { level } else { 0.0 },
                    output: if *phase == Speaking { level } else { 0.0 },
                    style,
                    ..first
                };
                let mut u = face.step(&inputs, t, [SIZE as f32, SIZE as f32]).uniforms;
                if !std::ptr::eq(style, storm) {
                    // The Iris's frames are not Storm's: the next Storm frame is compared with nothing.
                    last = None;
                    continue;
                }
                if run.aged > 0.0 {
                    let [time, anim, _, _] = u.clocks_and_levels();
                    u.set_clocks(time + (run.aged * 0.5) as f32, anim + run.aged as f32);
                    u.set_param(speed, u.param(speed) + (run.aged * 0.9) as f32);
                    u.set_param(spin, u.param(spin) + (run.aged * 0.12) as f32);
                }
                // At a fixed rate, the frames a sixtieth apart; under load, every frame drawn.
                if let Pace::Hz(_) = run.pace
                    && since_sample + 1e-9 < 1.0 / 60.0
                {
                    continue;
                }
                since_sample = 0.0;
                let frame = picture(&gpu.device, &gpu.queue, &renderer, &u, (SIZE, SIZE));
                let px = frame.as_chunks::<4>().0;
                let (mut opaque, mut lum) = (0usize, 0.0);
                for p in px {
                    if p[3] >= 250 {
                        opaque += 1;
                        lum += luminance(p);
                    }
                }
                series.push(lum / opaque.max(1) as f64);
                if let Some(before) = &last {
                    let (mut both, mut jumped) = (0usize, 0usize);
                    for (a, b) in before.as_chunks::<4>().0.iter().zip(px) {
                        if a[3] >= 250 && b[3] >= 250 {
                            both += 1;
                            if (luminance(a) - luminance(b)).abs() > 0.1 {
                                jumped += 1;
                            }
                        }
                    }
                    let share = jumped as f64 / both.max(1) as f64;
                    if share > worst.0 {
                        worst = (share, t);
                    }
                }
                last = Some(frame);
            }
        }
        let flashes = if let (Pace::Hz(_), false) = (run.pace, run.switching) {
            let times = swings(&series, 0.1);
            times
                .iter()
                .map(|t0| {
                    times
                        .iter()
                        .filter(|t| **t >= *t0 && **t < *t0 + 1.0)
                        .count()
                })
                .max()
                .unwrap_or(0)
        } else {
            0
        };
        eprintln!(
            "storm {}: worst share {:.4} at {:.2} s, {flashes} swings in a second",
            run.word, worst.0, worst.1
        );
        if worst.0 >= 0.25 || flashes > 6 {
            flashy.push(format!(
                "{}: {:.3} at {:.2} s, {flashes} swings",
                run.word, worst.0, worst.1
            ));
        }
    }
    assert!(flashy.is_empty(), "Storm flashes: {flashy:?}");
}

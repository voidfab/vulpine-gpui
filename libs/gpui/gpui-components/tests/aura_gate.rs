//! `vulpine_gpui_components::aura`, the listening glow, drawn headless on Metal.
//!
//! - **Silence asks nothing.** Three draws of a glow that hears nothing ask no frame and draw only the ground.
//! - **A voice asks frames, then rests exactly.** A second of speech asks a frame every draw; the silence after it
//!   asks frames while the envelope falls, then none at all (`voice_env`'s exact rest), and the ground is back.
//! - **The GPU draws the twin.** A loud glow's pixels are `Aura::shade`'s over the ground, device pixel for device
//!   pixel, within a few 8-bit steps; above its reach the ground is untouched.
//! - **Reduce Motion holds the beam still.** Thinking under Reduce Motion is one still picture: no frame asked, the
//!   same pixels draw after draw.
//! - `aura_reel` (ignored, run by name): a turn (listen, think, speak) at 60 fps 2x on the capture kit, on a
//!   speech-shaped loudness (the conversation window's reel, plays real recordings' loudness).
//! - `aura_cost` (ignored, run by name with `VULPINE_GPU_PAINT_TIMING=1`): the CPU and GPU milliseconds a frame.
//! - `aura_stills` (ignored, run by name): the glow at five loudness levels, the thinking beam, and the recording pill
//!   beside voice-glow's own demo card.

#[path = "support/headless.rs"]
mod support;
#[path = "support/turn.rs"]
mod turn;

use std::path::Path;

use image::RgbaImage;
use vulpine_gpui_components::aura::{self, AuraView};
use vulpine_gpui_components::gpui::{
    canvas, div, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement,
    Render, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_gate::capture::{self, Flow, LabelStyle, Options, Reel, Timeline, Track};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_looks::aura::{Aura, BeamPose, Colorway, Dress, Kind, Sweep, Voice};
use vulpine_gpui_motion::onsets::{Onsets, Pulses};

const FRAME: f64 = 1.0 / 60.0;
const GROUND: u32 = 0x0011_1111;
const SIZE: (f32, f32) = (440.0, 300.0);
const SCALE: f32 = 2.0;

/// The glow over a dark box.
struct Stage {
    glow: Entity<AuraView>,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(GROUND)).child(self.glow.clone())
    }
}

fn open(
    gate: &mut Headless,
    reduced: bool,
    size: (f32, f32),
    style: Dress,
) -> (AnyWindowHandle, Entity<AuraView>) {
    let mut glow = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · aura", size.0, size.1, |window, cx| {
            let g = cx.new(|_| {
                AuraView::new(style)
                    .with_manual_clock()
                    .with_reduced_motion(reduced)
            });
            glow = Some(g.clone());
            let stage = cx.new(|_| Stage { glow: g });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the glow opens headless");
    (handle.into(), glow.expect("the glow"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

/// One draw `dt` later with the mic hearing `loudness`; the frames it asked for.
fn step(
    gate: &mut Headless,
    window: AnyWindowHandle,
    glow: &Entity<AuraView>,
    dt: f64,
    loudness: f32,
) -> usize {
    gate.app().update(|cx| {
        glow.update(cx, |g, cx| {
            g.hear(loudness, cx);
            g.advance(dt, cx);
        })
    });
    gate.draw(window).expect("draws");
    frames_asked(gate, window)
}

fn at_rest(gate: &mut Headless, glow: &Entity<AuraView>) -> bool {
    gate.app().update(|cx| glow.read(cx).at_rest())
}

#[test]
fn silence_asks_nothing_and_paints_nothing() {
    let mut gate = support::headless();
    let (window, glow) = open(&mut gate, false, SIZE, Dress::default());
    frames_asked(&mut gate, window);
    let ground = gate.capture(window).expect("captures");
    let asked: usize = (0..3)
        .map(|_| step(&mut gate, window, &glow, FRAME, 0.0))
        .sum();
    assert_eq!(asked, 0, "frames asked in silence");
    assert!(at_rest(&mut gate, &glow));
    assert_eq!(
        gate.capture(window).expect("captures"),
        ground,
        "nothing drawn"
    );
    let px = ground.get_pixel(10, 10).0;
    assert_eq!([px[0], px[1], px[2]], [0x11, 0x11, 0x11]);
}

#[test]
fn a_voice_asks_frames_then_rests_exactly() {
    let mut gate = support::headless();
    let (window, glow) = open(&mut gate, false, SIZE, Dress::default());
    frames_asked(&mut gate, window);
    let ground = gate.capture(window).expect("captures");
    let speaking: Vec<usize> = (0..60)
        .map(|_| step(&mut gate, window, &glow, FRAME, 0.1))
        .collect();
    assert!(
        speaking.iter().sum::<usize>() >= 58,
        "a voice asks frames: {speaking:?}"
    );
    let lit = gate.capture(window).expect("captures");
    assert_ne!(lit, ground, "a voice lights the foot");
    let foot = lit
        .get_pixel((SIZE.0 * SCALE / 2.0) as u32, (SIZE.1 * SCALE - 6.0) as u32)
        .0;
    assert!(
        foot[0].max(foot[1]).max(foot[2]) > 0x40,
        "the foot's centre glows: {foot:?}"
    );
    let mut falling = 0;
    while !at_rest(&mut gate, &glow) {
        falling += step(&mut gate, window, &glow, FRAME, 0.0);
        assert!(falling < 60 * 5, "never rested");
    }
    let resting: usize = (0..3)
        .map(|_| step(&mut gate, window, &glow, FRAME, 0.0))
        .sum();
    assert_eq!(resting, 0, "frames asked at rest");
    eprintln!("aura: rest after {falling} frames of silence");
    assert_eq!(
        gate.capture(window).expect("captures"),
        ground,
        "the ground is back"
    );
}

/// Room noise under the envelope's gate (0.06 / 15 = 0.004 RMS) is silence: held at 0.001 or 0.003
/// RMS for three seconds the glow asks for no frame at all.
#[test]
fn room_noise_under_the_gate_asks_nothing() {
    for rms in [0.001_f32, 0.003] {
        let mut gate = support::headless();
        let (window, glow) = open(&mut gate, false, SIZE, Dress::default());
        frames_asked(&mut gate, window);
        let asked: usize = (0..180)
            .map(|_| step(&mut gate, window, &glow, FRAME, rms))
            .sum();
        assert_eq!(asked, 0, "{rms} RMS held asks frames");
        assert!(at_rest(&mut gate, &glow), "{rms} RMS held is rest");
    }
}

/// One draw `dt` later with no new reading at all.
fn advance_only(
    gate: &mut Headless,
    window: AnyWindowHandle,
    glow: &Entity<AuraView>,
    dt: f64,
) -> usize {
    gate.app()
        .update(|cx| glow.update(cx, |g, cx| g.advance(dt, cx)));
    gate.draw(window).expect("draws");
    frames_asked(gate, window)
}

/// A reading that stops coming (a lost `level off` or `speak off`) reads as silence after
/// [`AuraView::STALE`]: the glow falls to rest instead of holding the voice and 60 fps for ever.
#[test]
fn a_reading_that_stops_coming_reads_as_silence() {
    for spoken in [false, true] {
        let mut gate = support::headless();
        let (window, glow) = open(&mut gate, false, SIZE, Dress::default());
        frames_asked(&mut gate, window);
        gate.app().update(|cx| {
            glow.update(cx, |g, cx| {
                if spoken {
                    g.speak(Some(0.1), cx);
                } else {
                    g.hear(0.1, cx);
                }
            })
        });
        let mut frames = 0;
        while !at_rest(&mut gate, &glow) {
            advance_only(&mut gate, window, &glow, FRAME);
            frames += 1;
            assert!(
                frames < 60 * 4,
                "never let go of a reading that stopped coming (spoken {spoken})"
            );
        }
        let resting: usize = (0..3)
            .map(|_| advance_only(&mut gate, window, &glow, FRAME))
            .sum();
        assert_eq!(resting, 0, "frames asked once rested (spoken {spoken})");
    }
}

/// A fixed look over the whole window.
struct Still {
    aura: Aura,
}

impl Render for Still {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let aura = self.aura.clone();
        div().size_full().bg(rgb(GROUND)).child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| aura::paint(window, bounds, aura.clone()),
            )
            .size_full(),
        )
    }
}

fn voice(rise: f32) -> Voice {
    Voice {
        level: rise,
        rise,
        hue: -8.0,
        ..Voice::silent()
    }
}

fn ground() -> [f32; 3] {
    [0x11 as f32 / 255.0; 3]
}

#[test]
fn the_gpu_draws_the_twin() {
    let aura = Aura::new(
        &voice(0.85),
        &BeamPose::REST,
        &Dress::default(),
        [SIZE.0, SIZE.1],
    );
    let mut gate = support::headless();
    let handle = gate
        .open("aura still", SIZE.0, SIZE.1, |_, cx| {
            cx.new(|_| Still { aura: aura.clone() })
        })
        .expect("opens headless");
    let window: AnyWindowHandle = handle.into();
    let before = aura::snapshot();
    gate.draw(window).expect("draws");
    let shot = gate.capture(window).expect("capture");
    let after = aura::snapshot();
    assert_eq!(after.errors, before.errors, "no painter error");
    assert!(after.paints > before.paints, "{before:?} -> {after:?}");
    let reach = aura.reach();
    let top = ((SIZE.1 - reach) * SCALE) as u32;
    let g = ground();
    let (mut compared, mut worst, mut over2) = (0u32, 0u8, 0u32);
    for y in 0..(SIZE.1 * SCALE) as u32 {
        for x in 0..(SIZE.0 * SCALE) as u32 {
            let got = shot.get_pixel(x, y).0;
            if y < top {
                assert_eq!(
                    [got[0], got[1], got[2]],
                    [0x11; 3],
                    "above the reach at {x},{y}"
                );
                continue;
            }
            let c = aura.shade([(x as f32 + 0.5) / SCALE, (y as f32 + 0.5) / SCALE]);
            let want = [0, 1, 2]
                .map(|k| ((c[k] + g[k] * (1.0 - c[3])).clamp(0.0, 1.0) * 255.0).round() as u8);
            let d = (0..3).map(|k| got[k].abs_diff(want[k])).max().unwrap_or(0);
            worst = worst.max(d);
            over2 += u32::from(d > 2);
            compared += 1;
        }
    }
    eprintln!("aura: {compared} px against the twin, worst channel {worst}, {over2} over 2 steps");
    assert!(compared > 50_000, "{compared}");
    assert!(
        worst <= 4,
        "the GPU's pass is the twin's (worst channel {worst})"
    );
    assert!(
        over2 * 1000 < compared,
        "{over2} of {compared} over 2 steps"
    );
}

#[test]
fn reduce_motion_holds_the_beam_still() {
    let mut gate = support::headless();
    let (window, glow) = open(&mut gate, true, SIZE, Dress::default());
    frames_asked(&mut gate, window);
    gate.app()
        .update(|cx| glow.update(cx, |g, cx| g.set_thinking(true, cx)));
    step(&mut gate, window, &glow, FRAME, 0.0);
    let first = gate.capture(window).expect("captures");
    let asked: usize = (0..3)
        .map(|_| step(&mut gate, window, &glow, FRAME, 0.0))
        .sum();
    assert_eq!(asked, 0, "a still beam asks no frame");
    assert_eq!(
        gate.capture(window).expect("captures"),
        first,
        "the same picture"
    );
    let ground_px = first.get_pixel(4, 4).0;
    assert_eq!([ground_px[0], ground_px[1], ground_px[2]], [0x11; 3]);
    let foot = first
        .get_pixel((SIZE.0 * SCALE / 2.0) as u32, (SIZE.1 * SCALE - 6.0) as u32)
        .0;
    assert!(
        foot[0].max(foot[1]).max(foot[2]) > 0x30,
        "the beam shows: {foot:?}"
    );
}

// ------------------------------------------------------------------------------------------------ the films

/// A speech-shaped loudness (an RMS), frame by frame at 60 Hz: syllables inside phrases with short gaps, never audio.
fn sentence(n: usize, gain: f32) -> f32 {
    let t = n as f32 / 60.0;
    let syllable = (t * 4.3 * std::f32::consts::PI).sin().abs().powf(0.8);
    let phrase = ((t * 0.9).sin() * 0.5 + 0.5).powf(0.6);
    let gap = if (t % 1.7) > 1.45 { 0.0 } else { 1.0 };
    gain * (0.01 + 0.06 * syllable * phrase) * gap
}

#[test]
#[ignore = "films a spoken turn: run by name"]
fn aura_reel() {
    let heard: Vec<f32> = (0..150).map(|n| sentence(n, 1.0)).collect();
    let spoken: Vec<f32> = (0..240).map(|n| sentence(n + 40, 0.8)).collect();
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "aura-reel");
    let mut reel = Reel::create(
        &dir,
        Options {
            labels: true,
            ..Options::default()
        },
    )
    .expect("the reel folder");
    let mut gate = support::headless();
    let style = Dress {
        palette: vulpine_gpui_looks::aura::Colorway::Ocean,
        second: vulpine_gpui_looks::aura::Colorway::Colorful,
        ..Dress::default()
    };
    let (window, glow) = open(&mut gate, false, SIZE, style);
    let lead = 24;
    let (h, s) = (heard.clone(), spoken.clone());
    let timeline = Timeline::new(60)
        .frames("at rest", 20, Track::Rest)
        .frames(
            "listening",
            lead + h.len() + 30,
            Track::curve(move |n| Some(h.get(n.wrapping_sub(lead)).copied().unwrap_or(0.0))),
        )
        .frames("thinking", 150, Track::Rest)
        .frames(
            "speaking",
            s.len() + 10,
            Track::curve(move |n| Some(s.get(n).copied().unwrap_or(0.0))),
        )
        .until("settling", 400, Track::Rest)
        .frames("at rest again", 20, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let level = step.level.unwrap_or(0.0);
        gate.app().update(|cx| {
            glow.update(cx, |g, cx| {
                match step.segment {
                    "listening" => g.hear(level, cx),
                    "thinking" => {
                        g.hear(0.0, cx);
                        g.set_thinking(true, cx);
                    }
                    "speaking" => {
                        g.set_thinking(false, cx);
                        g.speak(Some(level), cx);
                    }
                    _ => {
                        g.hear(0.0, cx);
                        g.speak(None, cx);
                    }
                }
                g.advance(f64::from(step.dt), cx);
            })
        });
        if step.segment == "settling" && step.local > 2 && at_rest(gate, &glow) {
            return Flow::Done;
        }
        Flow::Go
    })
    .expect("films the glow");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("aura reel: {frames} frames in {}", dir.display());
}

#[test]
#[ignore = "writes the stills: run by name"]
fn aura_stills() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "aura-stills");
    std::fs::create_dir_all(&dir).expect("the stills folder");
    let shoot = |aura: Aura, size: (f32, f32)| -> RgbaImage {
        let mut gate = support::headless();
        let handle = gate
            .open("aura still", size.0, size.1, |_, cx| {
                cx.new(|_| Still { aura: aura.clone() })
            })
            .expect("opens headless");
        let window: AnyWindowHandle = handle.into();
        gate.draw(window).expect("draws");
        gate.capture(window).expect("capture")
    };
    let mut cells = Vec::new();
    for rise in [0.2_f32, 0.4, 0.6, 0.8, 1.0] {
        let shot = shoot(
            Aura::new(
                &voice(rise),
                &BeamPose::REST,
                &Dress::default(),
                [SIZE.0, SIZE.1],
            ),
            SIZE,
        );
        capture::save_png(
            &dir,
            &format!("level-{:03}.png", (rise * 100.0) as u32),
            &shot,
        )
        .expect("saves");
        cells.push(shot);
    }
    let sheet = capture::stack(&cells, false, 8, [0x11, 0x11, 0x11, 0xff]);
    capture::save_png(&dir, "levels-sheet.png", &sheet).expect("saves");
    let mut sweep = Sweep::new(false);
    sweep.set_on(true);
    for _ in 0..80 {
        sweep.step(1.0 / 60.0);
    }
    let thinking = shoot(
        Aura::new(
            &Voice::silent(),
            &sweep.motion(),
            &Dress::default(),
            [SIZE.0, SIZE.1],
        ),
        SIZE,
    );
    capture::save_png(&dir, "thinking.png", &thinking).expect("saves");
    // the recording pill at voice-glow's demo card's size (its poster shows a 240 x 70 pt pill)
    let pill = Dress {
        kind: Kind::Pill,
        corner_radius: 35.0,
        ..Dress::default()
    };
    let shot = shoot(
        Aura::new(&voice(0.85), &BeamPose::REST, &pill, [240.0, 70.0]),
        (240.0, 70.0),
    );
    capture::save_png(&dir, "pill.png", &shot).expect("saves");
    let _ = LabelStyle::default();
    eprintln!("aura stills in {}", dir.display());
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
}

/// The glow's cost a frame at the conversation window's size (440 x 640 at 2x): the CPU's step and build (the
/// envelope, the sweep and the uniforms; release), and the GPU's whole frame with the glow at full level against the
/// same window without it (`VULPINE_GPU_PAINT_TIMING=1`, gpui-fast-apple's frame timer; empty without it).
#[test]
#[ignore = "the cost read: run by name with VULPINE_GPU_PAINT_TIMING=1"]
fn aura_cost() {
    use std::time::Instant;
    let size = (440.0_f32, 640.0_f32);
    // the CPU: one step of the driver and the sweep, and the look's uniforms, as AuraView's render does
    let mut driver = vulpine_gpui_motion::voice_env::Driver::default();
    let mut sweep = Sweep::new(false);
    sweep.set_on(true);
    let mut cpu = Vec::new();
    for n in 0..2000 {
        let t = Instant::now();
        let frame = driver.step(
            1.0 / 60.0,
            vulpine_gpui_motion::voice_env::Levels::loudness(0.05 + 0.04 * (n as f32 * 0.2).sin()),
        );
        let motion = sweep.step(1.0 / 60.0);
        let look = Aura::new(
            &aura::voice_of(&frame),
            &motion,
            &Dress::default(),
            [size.0, size.1],
        );
        std::hint::black_box(look.reach());
        cpu.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let cpu_ms = median(&mut cpu[200..]);
    // the GPU: the window's frame with the glow at full level, and without it
    let gpu = |aura: Aura| -> Vec<f64> {
        let mut gate = support::headless();
        let handle = gate
            .open("aura cost", size.0, size.1, |_, cx| {
                cx.new(|_| Still { aura: aura.clone() })
            })
            .expect("opens headless");
        let window: AnyWindowHandle = handle.into();
        let mut times = Vec::new();
        for _ in 0..90 {
            let _ = vulpine_gpui_components::light::take_frame_gpu_ms();
            gate.draw(window).expect("draw");
            let _ = gate.capture(window).expect("capture");
            if let Some(ms) = vulpine_gpui_components::light::take_frame_gpu_ms().last() {
                times.push(*ms);
            }
        }
        times
    };
    let mut with = gpu(Aura::new(
        &voice(1.0),
        &BeamPose::REST,
        &Dress::default(),
        [size.0, size.1],
    ));
    let mut without = gpu(Aura::new(
        &Voice::silent(),
        &BeamPose::REST,
        &Dress::default(),
        [size.0, size.1],
    ));
    let (w, wo) = (median(&mut with), median(&mut without));
    eprintln!(
        "aura cost: CPU step + build {cpu_ms:.4} ms (median of 1800, release); GPU frame {w:.3} ms with the glow at full \
         level, {wo:.3} ms without, the glow's share {:.3} ms ({} and {} timed frames, 440 x 640 at 2x)",
        w - wo,
        with.len(),
        without.len()
    );
    assert!(
        cpu_ms < 1.0,
        "the CPU half stays well under a millisecond: {cpu_ms}"
    );
}

// ──: the noise floor and the onset pulse ─────────────────────────────────────────────

/// A glow made by `build` from a plain one, on the manual clock.
fn open_with(
    gate: &mut Headless,
    build: impl FnOnce(AuraView) -> AuraView,
) -> (AnyWindowHandle, Entity<AuraView>) {
    let mut glow = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · aura pulse", SIZE.0, SIZE.1, |window, cx| {
            let g = cx.new(|_| build(AuraView::new(Dress::default()).with_manual_clock()));
            glow = Some(g.clone());
            let stage = cx.new(|_| Stage { glow: g });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the glow opens headless");
    (handle.into(), glow.expect("the glow"))
}

/// A fan's RMS read 30 times a second: 0.02 (well over the envelope's gate) with a little flutter.
fn fan(k: usize) -> f32 {
    let t = k as f32 / 30.0;
    0.02 * (1.0 + 0.02 * (t * 37.0).sin() + 0.01 * (t * 91.0 + 1.3).sin())
}

/// A fan in the room asks no frame and paints nothing over the adaptive noise floor; without the floor the same fan
/// lights the glow (the control: this is what the floor takes away).
#[test]
fn a_fan_asks_nothing_over_the_noise_floor() {
    for floored in [true, false] {
        let mut gate = support::headless();
        let (window, glow) = open_with(
            &mut gate,
            |v| {
                if floored {
                    v.with_noise_floor()
                } else {
                    v
                }
            },
        );
        frames_asked(&mut gate, window);
        let ground = gate.capture(window).expect("captures");
        let asked: usize = (0..30 * 6)
            .map(|k| step(&mut gate, window, &glow, 1.0 / 30.0, fan(k)))
            .sum();
        if floored {
            assert_eq!(asked, 0, "a fan over the floor asks frames");
            assert!(at_rest(&mut gate, &glow));
            assert_eq!(
                gate.capture(window).expect("captures"),
                ground,
                "nothing drawn"
            );
        } else {
            assert!(
                asked > 100,
                "the control: a fan with no floor lights the glow ({asked} frames)"
            );
        }
    }
}

/// The band tap's centres (16 log-spaced bands, 80 Hz to 5 kHz: what a `speak-bands` line holds).
fn centres() -> Vec<f32> {
    (0..16)
        .map(|i| 80.0 * (5_000.0f32 / 80.0).powf((i as f32 + 0.5) / 16.0))
        .collect()
}

/// One draw `dt` later while a reply plays at `loudness` with `bins` as its spectrum (`None`: the reply stopped).
fn play(
    gate: &mut Headless,
    window: AnyWindowHandle,
    glow: &Entity<AuraView>,
    dt: f64,
    reading: Option<(f32, &[f32])>,
) -> usize {
    gate.app().update(|cx| {
        glow.update(cx, |g, cx| {
            g.speak(reading.map(|(l, _)| l), cx);
            g.speak_spectrum(reading.map(|(_, b)| b), cx);
            g.advance(dt, cx);
        })
    });
    gate.draw(window).expect("draws");
    frames_asked(gate, window)
}

/// How many pixels of two shots differ by more than [`NOISE`], and the worst channel step.
fn differ(a: &RgbaImage, b: &RgbaImage) -> (usize, u8) {
    let mut n = 0;
    let mut worst = 0u8;
    for (p, q) in a.pixels().zip(b.pixels()) {
        let d = (0..3).map(|k| p.0[k].abs_diff(q.0[k])).max().unwrap_or(0);
        if d > NOISE {
            n += 1;
        }
        worst = worst.max(d);
    }
    (n, worst)
}

/// Two windows drawing the same glow state agree to within this many 8-bit steps (measured on an M2 Max and an M3: up
/// to four, with the pulse spent to exact rest in one of them; the twin test holds one window to its CPU twin within
/// one). An onset's swell moves tens of thousands of pixels by eight steps and more.
const NOISE: u8 = 4;

/// The same reply into a glow with the pulse and one without, side by side: equal until a syllable rises out of a
/// pause, different on that onset (the lobes swell), equal again once the pulse is spent; after the reply both come to
/// exact rest. Under Reduce Motion the pulse never shows.
#[test]
fn an_onset_pulses_the_glow_and_the_pulse_is_spent_to_rest() {
    for reduced in [false, true] {
        let mut gate = support::headless();
        let (pw, pulsed) = open_with(&mut gate, |v| {
            v.with_pulse(Onsets::with_centres(&centres()))
                .with_reduced_motion(reduced)
        });
        let (bw, plain) = open_with(&mut gate, |v| v.with_reduced_motion(reduced));
        frames_asked(&mut gate, pw);
        frames_asked(&mut gate, bw);
        let held = [0.35f32; 16];
        let syllable = [0.8f32; 16];
        let dt = 1.0 / 30.0;
        // a second and a half of a held vowel: the history settles, its first pulse is spent, nothing fires after it
        for _ in 0..45 {
            play(&mut gate, pw, &pulsed, dt, Some((0.06, &held)));
            play(&mut gate, bw, &plain, dt, Some((0.06, &held)));
        }
        let spent = gate.app().update(|cx| pulsed.read(cx).pulses());
        assert_eq!(
            spent,
            Pulses::REST,
            "a held vowel's first pulse is spent (reduced {reduced})"
        );
        let (n, worst) = differ(
            &gate.capture(pw).expect("captures"),
            &gate.capture(bw).expect("captures"),
        );
        assert!(
            worst <= NOISE,
            "a held vowel: no pulse (reduced {reduced}): {n} px over the noise, worst channel {worst}"
        );
        // a syllable rises
        play(&mut gate, pw, &pulsed, dt, Some((0.06, &syllable)));
        play(&mut gate, bw, &plain, dt, Some((0.06, &syllable)));
        let (n, worst) = differ(
            &gate.capture(pw).expect("captures"),
            &gate.capture(bw).expect("captures"),
        );
        eprintln!(
            "aura pulse onset (reduced {reduced}): {n} px over the noise, worst channel {worst}"
        );
        if reduced {
            assert!(
                worst <= NOISE,
                "Reduce Motion: no pulse ({n} px, worst {worst})"
            );
        } else {
            assert!(
                n > 2_000 && worst > 8,
                "the onset swells the glow ({n} px, worst {worst})"
            );
        }
        // the pulse is spent within a second and a half of the syllable held
        for _ in 0..45 {
            play(&mut gate, pw, &pulsed, dt, Some((0.06, &syllable)));
            play(&mut gate, bw, &plain, dt, Some((0.06, &syllable)));
        }
        let spent = gate.app().update(|cx| pulsed.read(cx).pulses());
        assert_eq!(
            spent,
            Pulses::REST,
            "the pulse is spent to exact rest (reduced {reduced})"
        );
        let (n, worst) = differ(
            &gate.capture(pw).expect("captures"),
            &gate.capture(bw).expect("captures"),
        );
        assert!(
            worst <= NOISE,
            "the pulse spent (reduced {reduced}): {n} px over the noise, worst channel {worst}"
        );
        // the reply ends: exact rest, no frame
        let mut draws = 0;
        while !at_rest(&mut gate, &pulsed) {
            play(&mut gate, pw, &pulsed, FRAME, None);
            draws += 1;
            assert!(draws < 60 * 8, "never rested (reduced {reduced})");
        }
        eprintln!("aura pulse: rest {draws} draws after the reply (reduced {reduced})");
        let resting: usize = (0..3)
            .map(|_| play(&mut gate, pw, &pulsed, FRAME, None))
            .sum();
        assert_eq!(resting, 0, "frames asked at rest (reduced {reduced})");
    }
}

/// The most a full pulse may move a pixel's relative luminance: WCAG 2.3.1's flash is 0.1; asked for a margin, since
/// nothing rate-limits the pulses (each group may fire again on any reading), so safety rests on this.
const FLASH_BOUND: f32 = 0.085;

/// sRGB 0..1 to linear light, and a colour's relative luminance (WCAG 2.x).
fn luminance([r, g, b]: [f32; 3]) -> f32 {
    let lin = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// A full pulse is seen but is no flash (WCAG 2.3.1: a flash is a change of 0.1 or more in relative luminance): over
/// the dark ground, for every palette the conversation window shows (finding 1: the listening Ocean, the speaking
/// Sunset, the two half mixed, and the library's default), dark and light, at a quiet, a speaking, a loud and a full
/// rise, no pixel's luminance moves by 0.1 between the glow and the same glow fully pulsed, and the strip does move (on
/// the dark page; on a light one the glow is a pale wash). The bound has a margin: [`FLASH_BOUND`].
#[test]
fn a_pulse_is_seen_and_is_no_flash() {
    let g = ground();
    let window = |dark: bool, mix: f32| Dress {
        kind: Kind::Standard,
        dark,
        palette: Colorway::Ocean,
        second: Colorway::Sunset,
        mix,
        corner_radius: 14.0,
        ..Dress::default()
    };
    let styles = [
        ("default", Dress::default()),
        ("Ocean, dark", window(true, 0.0)),
        ("half mixed, dark", window(true, 0.5)),
        ("Sunset, dark", window(true, 1.0)),
        ("Ocean, light", window(false, 0.0)),
        ("Sunset, light", window(false, 1.0)),
    ];
    let mut worst_of_all = 0.0f32;
    for ((name, style), rise) in styles
        .iter()
        .flat_map(|s| [0.3f32, 0.6, 0.9, 1.0].map(move |r| (s, r)))
    {
        let style = *style;
        // each theme over its own page: the dark ground, or a light one
        let g = if style.dark {
            g
        } else {
            [0xf4 as f32 / 255.0; 3]
        };
        let calm = Aura::new(&voice(rise), &BeamPose::REST, &style, [SIZE.0, SIZE.1]);
        let full = Pulses::from_array([1.0; 3]);
        let pulsed = aura::pulse_voice(voice(rise), full);
        let swollen = Aura::new(&pulsed, &BeamPose::REST, &style, [SIZE.0, SIZE.1]);
        let (mut worst, mut moved, mut sum, mut n) = (0.0f32, 0u32, 0.0f32, 0u32);
        let reach = calm.reach().max(swollen.reach());
        for y in ((SIZE.1 - reach).max(0.0) as u32)..SIZE.1 as u32 {
            for x in 0..SIZE.0 as u32 {
                let q = [x as f32 + 0.5, y as f32 + 0.5];
                let over =
                    |c: [f32; 4]| [0, 1, 2].map(|k| (c[k] + g[k] * (1.0 - c[3])).clamp(0.0, 1.0));
                let d = (luminance(over(swollen.shade(q))) - luminance(over(calm.shade(q)))).abs();
                worst = worst.max(d);
                moved += u32::from(d > 0.01);
                sum += d;
                n += 1;
            }
        }
        eprintln!(
            "aura pulse {name} at rise {rise}: worst luminance change {worst:.4}, mean {:.4}, {moved} of {n} px over 0.01",
            sum / n.max(1) as f32
        );
        worst_of_all = worst_of_all.max(worst);
        assert!(
            worst < FLASH_BOUND,
            "a full pulse, {name} at rise {rise}, comes within the margin of a flash: {worst}"
        );
        // a light page's glow is a pale wash: the pulse there only has to stay no flash
        assert!(
            !style.dark || moved > n / 40,
            "a full pulse, {name} at rise {rise}, is hardly seen: {moved} of {n} px"
        );
    }
    eprintln!(
        "aura pulse: the worst luminance change over every palette and rise {worst_of_all:.4}"
    );
    // a silent glow stays silent, and no pulse is no change
    assert_eq!(
        aura::pulse_voice(voice(0.0), Pulses::from_array([1.0; 3])),
        voice(0.0)
    );
    assert_eq!(aura::pulse_voice(voice(0.5), Pulses::REST), voice(0.5));
}

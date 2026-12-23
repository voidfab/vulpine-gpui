//! The strand looks off screen, beside the filaments' gate (its module, so the native gate runs it with no new
//! command): Signal Carrier and Signal Pelt held to the ladder's GPU budgets at the fox window's stage and at the
//! showcase's size, the rest rule (0 frames at rest, reached [AFTER_S] after the voice), the Reduce Motion still (the
//! picture at rest, byte for byte), the low-power rule, the mark's silhouette at the fox window's stage, and the
//! captures of each rung and the still (tests/visual/strand_looks/metal-darwin). Scripted clock, no window, nothing
//! heard.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Duration;

use image::RgbaImage;
use vulpine_gpui_components::view3d::quality::{Choice, Power, Stop};
use vulpine_gpui_gate::gate::{out_dir, BaselinePolicy, BaselineSet, Outcome};
use vulpine_gpui_scene3d_scenes::filaments::presence_level;
use vulpine_gpui_scene3d_scenes::strand_looks::{
    tier, Fiber, LevelTrack, Link, Speech, StrandScene, Weave, AFTER_S, GROW_S, RUNGS,
};
use vulpine_gpui_surface::offscreen::Offscreen;
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

use super::{crate_dir, gpu, quantile, CARD, FOX, FPS, LARGE};

struct Run {
    link: Arc<Link>,
    scene: Weave,
    target: Offscreen,
    size: (u32, u32),
    frame: u64,
}

impl Run {
    fn new(gpu: &Gpu, size: (u32, u32), look: StrandScene, choice: Choice, power: Power) -> Run {
        let link = Arc::new(Link::new(choice));
        link.set_power_override(Some(power));
        Run {
            scene: Weave::new(gpu, FORMAT, link.clone(), look),
            link,
            target: Offscreen::new(gpu, size),
            size,
            frame: 0,
        }
    }

    fn open(gpu: &Gpu, size: (u32, u32), style: Fiber, choice: Choice) -> Run {
        let look = StrandScene {
            ground: CARD,
            ..StrandScene::new(style)
        };
        Run::new(gpu, size, look, choice, Power::default())
    }

    fn now(&self) -> f64 {
        self.frame as f64 / FPS
    }

    fn step(&mut self, gpu: &Gpu) -> Wake {
        let now = self.now();
        let wake = self.target.draw(gpu, &mut self.scene, now, 2.0);
        self.frame += 1;
        wake
    }

    fn until(&mut self, gpu: &Gpu, t: f64) {
        while self.now() < t {
            self.step(gpu);
        }
    }

    fn run_until_rest(&mut self, gpu: &Gpu, limit: u64) -> (u64, Wake) {
        for n in 1..=limit {
            let wake = self.step(gpu);
            if wake != Wake::Frame {
                return (n, wake);
            }
        }
        (limit, Wake::Frame)
    }

    /// The presence's stand-in speaks from at on the scripted clock, until hushed.
    fn speak_at(&self, at: f64) {
        let epoch = self.link.epoch().expect("after the first draw");
        self.link
            .voice
            .speak_at(Speech::Presence, epoch + Duration::from_secs_f64(at));
    }

    /// One second of the stand-in's level from at, as a track: the voice stops by itself when it ends.
    fn speak_a_second_at(&self, at: f64) {
        let epoch = self.link.epoch().expect("after the first draw");
        let out = (0..60)
            .map(|k| presence_level(f64::from(k) / 60.0))
            .collect();
        let levels = Arc::new(LevelTrack {
            rate_hz: 60.0,
            source: "stand-in".into(),
            out,
        });
        let speech = Speech::Levels {
            levels,
            looping: false,
        };
        self.link
            .voice
            .speak_at(speech, epoch + Duration::from_secs_f64(at));
    }

    fn picture(&self, gpu: &Gpu) -> RgbaImage {
        RgbaImage::from_raw(self.size.0, self.size.1, self.target.read_rgba(gpu))
            .expect("a picture")
    }
}

/// A rung's GPU ms a frame while the voice speaks (after the entry and the first second).
fn rung_cost(gpu: &Gpu, size: (u32, u32), style: Fiber, rung: usize) -> Vec<f32> {
    let mut run = Run::open(gpu, size, style, Choice::Fixed(rung));
    run.step(gpu);
    run.speak_at(0.0);
    let mut times = Vec::new();
    let mut seen = 0;
    for _ in 0..240 {
        assert_eq!(run.step(gpu), Wake::Frame, "the voice speaks: it moves");
        let r = run.link.readout.read();
        if r.measured > seen {
            seen = r.measured;
            if run.now() > 1.0 {
                times.push(r.gpu_ms);
            }
        }
        assert_eq!(r.rung, rung, "a fixed choice holds its rung");
    }
    assert_eq!(gpu.errors(), 0, "the device reported validation errors");
    times
}

/// The bar: every rung of both looks within its GPU budget (full 2.0, medium 1.0, low 0.5 ms) at the
/// fox window's stage and at the showcase's size, by the lower quartile of its frames' GPU times, as the filaments'
/// are (VULPINE_FILAMENTS_COSTS keeps the rows as JSON lines). No timestamps: BLOCKED, never a pass.
#[test]
fn every_rung_of_both_strand_looks_draws_under_its_gpu_budget() {
    let gpu = gpu();
    let probe = Run::open(&gpu, FOX, Fiber::Carrier, Choice::Auto);
    assert!(
        probe.scene.measures(),
        "BLOCKED: the device has no GPU timestamps; the ladder cannot be measured"
    );
    let _ = rung_cost(&gpu, LARGE, Fiber::Pelt, 0);
    let keep = std::env::var("VULPINE_FILAMENTS_COSTS").ok();
    let mut over = Vec::new();
    for style in Fiber::ALL {
        for size in [FOX, LARGE] {
            for rung in (0..RUNGS.len()).rev() {
                let times = rung_cost(&gpu, size, style, rung);
                let (p25, p50, p90) = (
                    quantile(&times, 0.25),
                    quantile(&times, 0.5),
                    quantile(&times, 0.9),
                );
                let t = tier(style, rung);
                let row = serde_json::json!({
                    "look": style.word(), "rung": RUNGS[rung].word, "size_px": [size.0, size.1],
                    "strands": t.strands_at((size.1 as f32 * t.scale) as u32), "segments": t.segments,
                    "scale": t.scale, "frames": times.len(), "gpu_ms_p25": p25, "gpu_ms_p50": p50,
                    "gpu_ms_p90": p90, "budget_ms": RUNGS[rung].budget_ms,
                });
                eprintln!("strand looks: {row}");
                if let Some(path) = &keep {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(path)
                    {
                        let _ = writeln!(f, "{row}");
                    }
                }
                assert!(times.len() >= 30, "only {} frames read back", times.len());
                if p25 >= RUNGS[rung].budget_ms {
                    over.push(format!(
                        "{} {} at {}x{}: {p25:.3} ms over its {} ms budget",
                        style.word(),
                        RUNGS[rung].word,
                        size.0,
                        size.1,
                        RUNGS[rung].budget_ms
                    ));
                }
            }
        }
    }
    assert!(over.is_empty(), "{}", over.join("\n"));
}

/// The rest rule: it draws its entry, rests (Idle, nothing moving after), wakes for the voice, rests again AFTER_S
/// (1.2 s) after the voice stops; a frame at rest (a resize) moves nothing.
#[test]
fn the_strands_move_only_for_the_entry_and_the_voice_and_rest_in_time() {
    let gpu = gpu();
    for style in Fiber::ALL {
        let mut run = Run::open(&gpu, FOX, style, Choice::Auto);
        let (frames, wake) = run.run_until_rest(&gpu, 600);
        assert_eq!(wake, Wake::Idle);
        let grow = (GROW_S * FPS) as u64;
        assert!(
            (grow..=grow + 2).contains(&frames),
            "{style:?} entered in {frames} frames"
        );
        let moving = run.link.stats.moving.load(Relaxed);
        assert_eq!(run.step(&gpu), Wake::Idle);
        assert_eq!(
            run.link.stats.moving.load(Relaxed),
            moving,
            "nothing moves at rest"
        );
        assert!(run.link.stats.at_rest.load(Relaxed));
        let t = run.now();
        run.speak_a_second_at(t);
        let (frames, wake) = run.run_until_rest(&gpu, 600);
        assert_eq!(wake, Wake::Idle);
        let expected = ((1.0 + AFTER_S) * FPS) as u64;
        assert!(
            (expected - 1..=expected + 2).contains(&frames),
            "{style:?}: {frames} frames for 1 s of voice and {AFTER_S} s after"
        );
        assert_eq!(run.link.stats.rests.load(Relaxed), 2);
        assert_eq!(gpu.errors(), 0);
    }
}

/// Reduce Motion: one still and never a moving frame, whatever the voice does; the still is the picture the moving
/// look comes to rest on, byte for byte (so nothing jumps when the setting changes, and rest is one known picture).
#[test]
fn the_reduce_motion_still_is_the_picture_at_rest() {
    let gpu = gpu();
    for style in Fiber::ALL {
        let still_look = StrandScene {
            ground: CARD,
            reduce_motion: true,
            ..StrandScene::new(style)
        };
        let mut still = Run::new(&gpu, FOX, still_look, Choice::Fixed(0), Power::default());
        assert_eq!(still.step(&gpu), Wake::Idle);
        still.speak_at(still.now());
        assert_eq!(still.step(&gpu), Wake::Idle);
        assert_eq!(still.link.stats.moving.load(Relaxed), 0);
        assert!(still.link.stats.stills.load(Relaxed) >= 1);
        let mut moved = Run::open(&gpu, FOX, style, Choice::Fixed(0));
        moved.step(&gpu);
        moved.speak_a_second_at(1.0);
        moved.until(&gpu, 1.5);
        let speaking = moved.picture(&gpu);
        moved.until(&gpu, 2.0 + AFTER_S + 0.2);
        assert_eq!(moved.step(&gpu), Wake::Idle);
        let rest = moved.picture(&gpu);
        assert!(
            still.picture(&gpu) == rest,
            "{style:?}: the still is not the picture at rest"
        );
        let changed = speaking
            .pixels()
            .zip(rest.pixels())
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            changed > 2000,
            "{style:?}: the voice moved only {changed} pixels"
        );
    }
}

/// The low-power rule on the scene, as on the filaments: battery drops a rung, Low Power Mode holds the cheapest, a
/// critical thermal state stops it (the still, then nothing; a look at the power again only while the voice speaks).
#[test]
fn the_low_power_rule_lowers_the_strands_rung_or_stops_them() {
    let gpu = gpu();
    let look = StrandScene::new(Fiber::Pelt);
    for (words, rung) in [("ac", 0), ("battery", 1), ("lpm", 2)] {
        let power = Power::parse(words).unwrap();
        let mut run = Run::new(&gpu, FOX, look, Choice::Fixed(0), power);
        assert_eq!(run.step(&gpu), Wake::Frame);
        let r = run.link.readout.read();
        assert_eq!((r.rung, r.stopped), (rung, None), "{words}");
    }
    let hot = Power::parse("thermal-critical").unwrap();
    let mut run = Run::new(&gpu, FOX, look, Choice::Auto, hot);
    assert_eq!(
        run.step(&gpu),
        Wake::Idle,
        "stopped and quiet: nothing more"
    );
    assert_eq!(run.link.readout.read().stopped, Some(Stop::ThermalCritical));
    assert_eq!(run.link.stats.moving.load(Relaxed), 0);
    let t = run.now();
    run.speak_at(t);
    match run.step(&gpu) {
        Wake::At(at) => assert!((at - (t + 2.0)).abs() < 0.05, "looks again in 2 s: {at}"),
        other => panic!("stopped while the voice speaks: {other:?}"),
    }
    run.link.set_power_override(Some(Power::default()));
    assert_eq!(run.step(&gpu), Wake::Frame);
}

/// The mean light (the brightest channel) of the 9 x 9 pixels around a place of the mark's unit frame, at the fox
/// window's stage.
fn light(picture: &RgbaImage, at: [f32; 2]) -> f32 {
    lights(picture, at).0
}

/// The same place's mean luminance (Rec. 709 weights on the bytes): the ice visor outshines the cyan ears by it,
/// though a cyan ear's blue channel is as high.
fn luma(picture: &RgbaImage, at: [f32; 2]) -> f32 {
    lights(picture, at).1
}

fn lights(picture: &RgbaImage, at: [f32; 2]) -> (f32, f32) {
    let (w, h) = (FOX.0 as f32, FOX.1 as f32);
    // the scene's own framing: the head fills 0.8 of a wide view's height, a little above the middle
    let x = ((at[0] * 0.80 * h / w) * 0.5 + 0.5) * w;
    let y = (0.5 - (at[1] * 0.80 + 0.03) * 0.5) * h;
    let (mut sum, mut y709) = (0.0, 0.0);
    for dy in -4..=4 {
        for dx in -4..=4 {
            let p = picture.get_pixel((x as i32 + dx) as u32, (y as i32 + dy) as u32);
            sum += f32::from(p[0].max(p[1]).max(p[2]));
            y709 += 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]);
        }
    }
    (sum / 81.0, y709 / 81.0)
}

/// The Vulpi Mark reads at the fox window's real stage (338 x 124 pt at 2x), at rest, on every rung: the visor is
/// the brightest, the ears and the face are lit, and the card shows above the crown between the ears and beside them.
#[test]
fn the_marks_silhouette_reads_at_the_fox_windows_stage_on_every_rung() {
    let gpu = gpu();
    let mut wrong = Vec::new();
    for style in Fiber::ALL {
        for (rung, r) in RUNGS.iter().enumerate() {
            let mut run = Run::open(&gpu, FOX, style, Choice::Fixed(rung));
            run.until(&gpu, GROW_S + 0.2);
            let p = run.picture(&gpu);
            let card = light(&p, [2.6, 0.0]).max(1.0);
            let (visor, ear, face) = (
                light(&p, [0.0, -0.58]),
                light(&p, [0.58, 0.36]),
                light(&p, [0.0, 0.05]),
            );
            let (gap, beside) = (light(&p, [0.0, 0.66]), light(&p, [1.02, 0.62]));
            let name = format!(
                "{} {}: card {card:.0}, visor {visor:.0}, ear {ear:.0}, face {face:.0}, between the ears {gap:.0}, \
                 beside an ear {beside:.0}",
                style.word(),
                r.word
            );
            let (top, ear_luma, face_luma) = (
                luma(&p, [0.0, -0.58]),
                luma(&p, [0.58, 0.36]),
                luma(&p, [0.0, 0.05]),
            );
            let name = format!(
                "{name}; by luminance the visor {top:.0}, an ear {ear_luma:.0}, the face {face_luma:.0}"
            );
            let mut hold = |ok: bool, what: &str| {
                if !ok {
                    wrong.push(format!("{what}: {name}"));
                }
            };
            hold(visor > card + 70.0, "the visor is lit");
            hold(
                top > ear_luma && top > face_luma,
                "the visor is the brightest",
            );
            // the coat ends at the outline; the traces run on past it, thin and dim, so the mark stands over them
            let (lit, off) = match style {
                Fiber::Pelt => (card + 20.0, card + 12.0),
                Fiber::Carrier => (gap.max(beside) + 12.0, card + 75.0),
            };
            hold(ear > lit && face > lit, "the ears and the face are lit");
            hold(gap < off && beside < off, "the card shows round the mark");
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn pelt_keeps_the_loudest_guard_hairs_inside_the_picture() {
    let gpu = gpu();
    for size in [(640, 580), (960, 600), (300, 440)] {
        for rung in 0..RUNGS.len() {
            let mut run = Run::open(&gpu, size, Fiber::Pelt, Choice::Fixed(rung));
            run.link.speak_on_frame(
                Speech::Levels {
                    levels: Arc::new(LevelTrack {
                        rate_hz: 60.,
                        source: "loud syllables".into(),
                        out: (0..180)
                            .map(|i| if i % 18 < 11 { 1. } else { 0. })
                            .collect(),
                    }),
                    looping: false,
                },
                0.,
            );
            for frame in (60..=134).step_by(3) {
                run.until(&gpu, f64::from(frame) / FPS);
                let picture = run.picture(&gpu);
                let (w, h) = size;
                let edge = (0..w)
                    .flat_map(|x| [(x, 0), (x, h - 1)])
                    .chain((1..h - 1).flat_map(|y| [(0, y), (w - 1, y)]));
                let peak = edge.map(|(x, y)| picture.get_pixel(x, y)[2]).max().unwrap();
                assert!(
                    peak < 65,
                    "clipped at {size:?} rung {rung}, frame {frame}: blue {peak}"
                );
            }
        }
    }
}

/// The captures: each look's rungs 1.5 s into the voice and its still, over the fox window's card.
#[test]
fn the_strand_looks_states_match_their_baselines() {
    let policy = BaselinePolicy::from_env().expect("VULPINE_NATIVE_GATE");
    let mut set = BaselineSet::open(
        crate_dir().join("tests/visual/strand_looks/metal-darwin"),
        out_dir(
            std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
            "kit-strand-looks",
        ),
        "native-kit-strand-looks",
        policy,
    )
    .expect("the set opens");
    let gpu = gpu();
    let mut findings = Vec::new();
    let mut shoot =
        |set: &mut BaselineSet, name: &str, shot: &RgbaImage| match set.apply(name, shot) {
            Ok(Outcome::Matched(c)) => eprintln!("{name}: matched ({} pixels moved)", c.differing),
            Ok(other) => eprintln!("{name}: {other:?}"),
            Err(e) => findings.push(e),
        };
    for style in Fiber::ALL {
        for (rung, r) in RUNGS.iter().enumerate() {
            let mut run = Run::open(&gpu, FOX, style, Choice::Fixed(rung));
            run.step(&gpu);
            run.speak_at(1.0);
            run.until(&gpu, 2.5);
            let name = format!("{}-{}@{}", style.word(), r.word, FOX.0 / 2);
            shoot(&mut set, &name, &run.picture(&gpu));
        }
        let look = StrandScene {
            ground: CARD,
            reduce_motion: true,
            ..StrandScene::new(style)
        };
        let mut run = Run::new(&gpu, FOX, look, Choice::Auto, Power::default());
        run.step(&gpu);
        let name = format!("{}-still@{}", style.word(), FOX.0 / 2);
        shoot(&mut set, &name, &run.picture(&gpu));
    }
    if let Err(e) = set.finish() {
        findings.push(e);
    }
    assert!(
        findings.is_empty(),
        "visual findings:\n{}",
        findings.join("\n")
    );
}

//! The signal filaments off screen: the quality ladder held to its GPU budgets, the low-power rule and the rest rule on
//! the scene itself, and the native gate's captures of each rung and of the still.
//!
//! `cargo test --release --test filaments_gate` (the native gate runs it beside the kit's gallery);
//! `VULPINE_NATIVE_GATE=update` blesses the captures (`tests/visual/filaments/metal-darwin`). Each case draws on a
//! scripted clock (sixty frames a second, the voice spoken at a set second), so a run draws the same picture every
//! time; GPU times come from the scene's own timestamp queries. No window, nothing heard.

use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::Duration;

use image::RgbaImage;
use vulpine_gpui_components::view3d::quality::{Choice, Power, Stop};
use vulpine_gpui_gate::gate::{out_dir, BaselinePolicy, BaselineSet, Outcome};
use vulpine_gpui_scene3d_scenes::filaments::{
    wish, FilamentScene, Filaments, Link, Speech, AFTER_S, GROW_S, RUNGS, TIERS,
};
use vulpine_gpui_surface::offscreen::Offscreen;
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

/// The fox window's Signal picture at its default stage (338 x 124 pt: 340 wide, under the header and above the
/// state's strip) at scale 2.
const FOX: (u32, u32) = (676, 248);
/// The showcase tile's picture (the size the concept was measured at): the budgets hold here too.
const LARGE: (u32, u32) = (1680, 1300);
/// The card the picture is laid over in the fox window (the kit's SLATE_900), premultiplied.
const CARD: [f64; 4] = [0.059, 0.090, 0.165, 1.0];
const FPS: f64 = 60.0;

// The strand looks (Signal Carrier, Signal Pelt) held by the same gate.
#[path = "strand_looks/gate.rs"]
mod strand_looks;

fn gpu() -> Gpu {
    Gpu::headless_with(&wish()).expect("a Metal device")
}

struct Run {
    link: Arc<Link>,
    scene: Filaments,
    target: Offscreen,
    frame: u64,
}

impl Run {
    fn new(gpu: &Gpu, size: (u32, u32), choice: Choice, look: FilamentScene, power: Power) -> Run {
        let link = Arc::new(Link::new(choice));
        link.set_power_override(Some(power));
        let scene = Filaments::new(gpu, FORMAT, link.clone(), look);
        Run {
            link,
            scene,
            target: Offscreen::new(gpu, size),
            frame: 0,
        }
    }

    fn now(&self) -> f64 {
        self.frame as f64 / FPS
    }

    /// One frame at the next tick of the scripted clock.
    fn step(&mut self, gpu: &Gpu) -> Wake {
        let now = self.now();
        let wake = self.target.draw(gpu, &mut self.scene, now, 2.0);
        self.frame += 1;
        wake
    }

    /// Frames until the scene answers something other than `Frame` (at most `limit`); the answers' count.
    fn run_until_rest(&mut self, gpu: &Gpu, limit: u64) -> (u64, Wake) {
        for n in 1..=limit {
            let wake = self.step(gpu);
            if wake != Wake::Frame {
                return (n, wake);
            }
        }
        (limit, Wake::Frame)
    }

    /// The voice speaks the presence's stand-in from `at` seconds on the scripted clock.
    fn speak_at(&self, at: f64, speech: Speech) {
        let epoch = self.link.epoch().expect("after the first draw");
        self.link
            .voice
            .speak_at(speech, epoch + Duration::from_secs_f64(at));
    }

    fn hush_at(&self, at: f64) {
        let epoch = self.link.epoch().expect("after the first draw");
        self.link.voice.hush_at(epoch + Duration::from_secs_f64(at));
    }

    fn picture(&self, gpu: &Gpu) -> RgbaImage {
        let (w, h) = FOX;
        RgbaImage::from_raw(w, h, self.target.read_rgba(gpu)).expect("a picture")
    }
}

/// The `q` quantile (0..1) of `v`.
fn quantile(v: &[f32], q: f32) -> f32 {
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let at = ((v.len().max(1) - 1) as f32 * q).round() as usize;
    v.get(at).copied().unwrap_or(f32::NAN)
}

/// A rung's GPU ms a frame while the voice speaks: the frames read back after the growth's first second.
fn rung_cost(gpu: &Gpu, size: (u32, u32), rung: usize) -> Vec<f32> {
    let mut run = Run::new(
        gpu,
        size,
        Choice::Fixed(rung),
        FilamentScene::default(),
        Power::default(),
    );
    run.step(gpu);
    run.speak_at(0.0, Speech::Presence);
    let mut times = Vec::new();
    let mut seen = 0;
    for _ in 0..240 {
        assert_eq!(run.step(gpu), Wake::Frame, "the voice speaks: it moves");
        let r = run.link.readout.read();
        if r.measured > seen {
            seen = r.measured;
            // the growth's first second compiles and warms: count the rest
            if run.now() > 1.0 {
                times.push(r.gpu_ms);
            }
        }
        assert_eq!(r.rung, rung, "a fixed choice holds its rung");
    }
    eprintln!(
        "filaments: {} frames, {} read back, unreadable by pass {:?}",
        run.frame,
        run.link.readout.read().measured,
        run.scene.unreadable()
    );
    assert_eq!(gpu.errors(), 0, "the device reported validation errors");
    times
}

/// The bar: every rung within its GPU budget at the fox window's size and at the showcase's, the
/// cheapest one first. A rung's cost is the lower quartile of its frames' GPU times: a frame's time on the GPU also
/// counts the time other processes' work held it (between two runs, with other GPU work on the machine, the cheapest
/// rung's median at the showcase's size moved from 0.10 to 0.45 ms), and the lower quartile is the rung's own cost
/// with a quarter of its frames to spare; the median and the
/// 90th percentile are printed beside it (`VULPINE_FILAMENTS_COSTS=<file>` keeps them as JSON lines). A device
/// without timestamps cannot measure: BLOCKED, never a pass.
#[test]
fn every_rung_draws_under_its_gpu_budget_the_cheapest_first() {
    let gpu = gpu();
    let probe = Filaments::new(
        &gpu,
        FORMAT,
        Arc::new(Link::new(Choice::Auto)),
        FilamentScene::default(),
    );
    assert!(
        probe.measures(),
        "BLOCKED: the device has no GPU timestamps; the ladder cannot be measured"
    );
    // the GPU's clocks ramp up under load: a warm-up burst first, so the first rung measured is not the coldest
    let _ = rung_cost(&gpu, LARGE, 0);
    let keep = std::env::var("VULPINE_FILAMENTS_COSTS").ok();
    let mut rows = Vec::new();
    for size in [FOX, LARGE] {
        for rung in (0..RUNGS.len()).rev() {
            let times = rung_cost(&gpu, size, rung);
            let n = times.len();
            let (p25, p50, p90) = (
                quantile(&times, 0.25),
                quantile(&times, 0.5),
                quantile(&times, 0.9),
            );
            let row = serde_json::json!({
                "rung": RUNGS[rung].word, "size_px": [size.0, size.1], "particles": TIERS[rung].particles,
                "trail_scale": TIERS[rung].trail_scale, "frames": n, "gpu_ms_p25": p25, "gpu_ms_p50": p50,
                "gpu_ms_p90": p90, "budget_ms": RUNGS[rung].budget_ms,
            });
            eprintln!("filaments: {row}");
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
            assert!(n >= 30, "{}: only {n} frames read back", RUNGS[rung].word);
            rows.push((rung, size, p25));
        }
    }
    for (rung, size, ms) in rows {
        assert!(
            ms < RUNGS[rung].budget_ms,
            "{} at {}x{}: {ms:.3} ms over its {} ms budget",
            RUNGS[rung].word,
            size.0,
            size.1,
            RUNGS[rung].budget_ms
        );
    }
}

/// The rest rule on the scene: it grows, rests (Idle, nothing stepped after), wakes for the voice, settles
/// [`AFTER_S`] after it stops and rests again; a frame at rest (a resize) steps nothing.
#[test]
fn it_moves_only_while_it_grows_or_the_voice_speaks_then_rests() {
    let gpu = gpu();
    let mut run = Run::new(
        &gpu,
        FOX,
        Choice::Auto,
        FilamentScene::default(),
        Power::default(),
    );
    let (frames, wake) = run.run_until_rest(&gpu, 600);
    assert_eq!(wake, Wake::Idle);
    let grow = (GROW_S * FPS) as u64;
    assert!((grow..=grow + 2).contains(&frames), "grew {frames} frames");
    let moving = run.link.stats.moving.load(Relaxed);
    // at rest: a frame (a resize) draws the last picture and steps nothing
    assert_eq!(run.step(&gpu), Wake::Idle);
    let after = run.link.stats.moving.load(Relaxed);
    assert_eq!(after, moving, "nothing stepped at rest");
    assert!(run.link.stats.at_rest.load(Relaxed));
    // the voice: moves while it speaks and AFTER_S after
    let t = run.now();
    run.speak_at(t, Speech::Presence);
    run.hush_at(t + 1.0);
    let (frames, wake) = run.run_until_rest(&gpu, 600);
    assert_eq!(wake, Wake::Idle);
    let expected = ((1.0 + AFTER_S) * FPS) as u64;
    assert!(
        (expected - 1..=expected + 2).contains(&frames),
        "{frames} frames for 1 s of voice and {AFTER_S} s after"
    );
    assert_eq!(run.link.stats.rests.load(Relaxed), 2);
}

/// The low-power rule on the scene: battery drops a rung, Low Power Mode holds the cheapest, a critical thermal state
/// stops it (a still, then nothing; it looks again every STOPPED_RECHECK_S only while the voice speaks).
#[test]
fn the_low_power_rule_lowers_the_rung_or_stops_the_strands() {
    let gpu = gpu();
    for (words, rung) in [
        ("ac", 0),
        ("battery", 1),
        ("battery+thermal-fair", 2),
        ("lpm", 2),
    ] {
        let power = Power::parse(words).unwrap();
        let mut run = Run::new(&gpu, FOX, Choice::Fixed(0), FilamentScene::default(), power);
        assert_eq!(run.step(&gpu), Wake::Frame);
        let r = run.link.readout.read();
        assert_eq!((r.rung, r.stopped), (rung, None), "{words}");
        assert_eq!(r.power, power);
    }
    let hot = Power::parse("thermal-critical").unwrap();
    let mut run = Run::new(&gpu, FOX, Choice::Auto, FilamentScene::default(), hot);
    assert_eq!(
        run.step(&gpu),
        Wake::Idle,
        "stopped and quiet: nothing more"
    );
    assert_eq!(run.link.readout.read().stopped, Some(Stop::ThermalCritical));
    assert_eq!(run.link.stats.stills.load(Relaxed), 1);
    assert_eq!(run.link.stats.moving.load(Relaxed), 0);
    let t = run.now();
    run.speak_at(t, Speech::Presence);
    match run.step(&gpu) {
        Wake::At(at) => assert!((at - (t + 2.0)).abs() < 0.05, "looks again in 2 s: {at}"),
        other => panic!("stopped while the voice speaks: {other:?}"),
    }
    // power back while it still speaks: it moves again
    run.link.set_power_override(Some(Power::default()));
    assert_eq!(run.step(&gpu), Wake::Frame);
    assert_eq!(run.link.readout.read().stopped, None);
}

/// Reduce Motion: one still (the strands grown), then nothing, whatever the voice does.
#[test]
fn under_reduce_motion_it_draws_one_still_and_never_moves() {
    let gpu = gpu();
    let look = FilamentScene {
        reduce_motion: true,
        ..FilamentScene::default()
    };
    let mut run = Run::new(&gpu, FOX, Choice::Auto, look, Power::default());
    assert_eq!(run.step(&gpu), Wake::Idle);
    run.speak_at(run.now(), Speech::Presence);
    assert_eq!(run.step(&gpu), Wake::Idle);
    let stats = &run.link.stats;
    assert_eq!(stats.stills.load(Relaxed), 1);
    assert_eq!(stats.moving.load(Relaxed), 0);
}

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The captures: each rung 1.5 s into the voice (the strands flared), and the still (Reduce Motion), over the fox
/// window's card, against the blessed set.
#[test]
fn the_filaments_states_match_their_baselines() {
    let policy = BaselinePolicy::from_env().expect("VULPINE_NATIVE_GATE");
    let mut set = BaselineSet::open(
        crate_dir().join("tests/visual/filaments/metal-darwin"),
        out_dir(
            std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
            "kit-filaments",
        ),
        "native-kit-filaments",
        policy,
    )
    .expect("the set opens");
    let gpu = gpu();
    let card = FilamentScene {
        ground: CARD,
        ..FilamentScene::default()
    };
    let mut findings = Vec::new();
    let mut shoot =
        |set: &mut BaselineSet, name: &str, shot: &RgbaImage| match set.apply(name, shot) {
            Ok(Outcome::Matched(c)) => eprintln!("{name}: matched ({} pixels moved)", c.differing),
            Ok(other) => eprintln!("{name}: {other:?}"),
            Err(e) => findings.push(e),
        };
    for (rung, r) in RUNGS.iter().enumerate() {
        let mut run = Run::new(&gpu, FOX, Choice::Fixed(rung), card, Power::default());
        run.step(&gpu);
        run.speak_at(1.0, Speech::Presence);
        while run.now() < 2.5 {
            run.step(&gpu);
        }
        shoot(
            &mut set,
            &format!("{}@{}", r.word, FOX.0 / 2),
            &run.picture(&gpu),
        );
    }
    let still = FilamentScene {
        reduce_motion: true,
        ..card
    };
    let mut run = Run::new(&gpu, FOX, Choice::Auto, still, Power::default());
    run.step(&gpu);
    shoot(
        &mut set,
        &format!("still@{}", FOX.0 / 2),
        &run.picture(&gpu),
    );
    if let Err(e) = set.finish() {
        findings.push(e);
    }
    assert!(
        findings.is_empty(),
        "visual findings:\n{}",
        findings.join("\n")
    );
}

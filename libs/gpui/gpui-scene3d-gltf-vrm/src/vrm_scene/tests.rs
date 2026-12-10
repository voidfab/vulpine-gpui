//! The VRM scene's picks, its rest gate and its expressions.
//!
//! The pick tests run anywhere. The scene's own tests draw a real VRM on an offscreen device of their own (bounded
//! frames, nothing on screen) and read the public-domain VRMs by path (`VRM_DIR`), never from git, so they are
//! `#[ignore]`d and run by name with `--ignored`: `VRM_HAPPY` names the VRM the happy test draws (default the Cool
//! Tiger, which has the preset; the Devil, which has none, is its failing case), `VRM_SPRINGS` the one the rest gate
//! draws.

use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::avatar::Ease;
use vulpine_gpui_surface::offscreen::Offscreen;
use vulpine_gpui_surface::DeviceWish;

pub(super) const DT: f64 = 1.0 / 60.0;

#[test]
#[ignore = "needs a VRM of your own whose licence allows it, named by VRM_PORTRAIT"]
fn portrait_frames_upper_body_without_changing_full_body_bounds() {
    let path = std::env::var_os("VRM_PORTRAIT").expect("VRM_PORTRAIT must name an approved asset");
    let model = VrmModel::load(std::path::Path::new(&path)).expect("approved VRM loads");
    eprintln!("intake: {:#?}", model.info);
    assert!(model.portrait_bounds.min.y > model.bounds.min.y);
    assert!(model.portrait_bounds.max.y <= model.bounds.max.y);
    assert!(model.portrait_bounds.max.x <= model.bounds.max.x);
    assert!(model.portrait_bounds.min.x >= model.bounds.min.x);
    assert!(model.portrait_bounds.max.y - model.portrait_bounds.min.y > 0.05);
}

#[test]
fn a_reply_s_nouls_become_picks_and_an_unasked_or_out_of_range_answer_refuses_it() {
    let hold = Some(Duration::from_millis(400));
    let picks = picks_from_nouls(&[("happy", 0.8), ("blink", 0.0)], hold).unwrap();
    assert_eq!(picks.len(), 2);
    assert_eq!(picks[0].expression, Expression::Happy);
    assert!((picks[0].weight - 0.8).abs() < 1e-6);
    assert_eq!(picks[1].hold, hold);
    assert_eq!(
        picks_from_nouls(&[("happy", 0.8), ("wink", 1.0)], None),
        Err(PickError::Unasked("wink".into()))
    );
    assert!(matches!(
        picks_from_nouls(&[("aa", 1.2)], None),
        Err(PickError::OutOfRange { .. })
    ));
    assert!(picks_from_nouls(&[("aa", f64::NAN)], None).is_err());
}

#[test]
fn every_expression_drives_its_arkit_channels() {
    for e in Expression::ALL {
        assert_eq!(Expression::from_question(e.question()), Some(e));
    }
    // The three keep their ARKit fallback; relaxed, surprised and ih have none (they need the preset)
    for e in [Expression::Blink, Expression::Happy, Expression::Aa] {
        assert!(!e.channels().is_empty(), "{e:?}");
    }
    assert_eq!(Expression::Happy.channels().len(), 2, "both smile sides");
}

/// The three weights (blink, happy, aa), the rest 0 (added eight).
fn three(blink: f32, happy: f32, aa: f32) -> Weights {
    let mut w = [0.0; EXPRESSIONS];
    w[..3].copy_from_slice(&[blink, happy, aa]);
    w
}

#[test]
fn the_fake_stream_blinks_and_stays_in_range() {
    let mut closed = 0;
    for i in 0..480 {
        let w = stream_pick(i as f64 * 0.01);
        assert!(w.iter().all(|v| (0.0..=1.0).contains(v)), "{w:?}");
        if w[0] > 0.9 {
            closed += 1;
        }
    }
    assert!((2..=12).contains(&closed), "{closed}");
}

#[test]
fn a_held_pick_eases_in_rests_then_lets_go_at_its_release() {
    let mut ease = Ease::default();
    ease.take(
        Command::Pick(Pick {
            expression: Expression::Happy,
            weight: 1.0,
            hold: Some(Duration::from_secs(1)),
        }),
        0.0,
    );
    let mut t = 0.0;
    let mut frames = 0;
    while ease.step(t).0 {
        t += DT;
        frames += 1;
        assert!(frames < 120, "the ease never settled");
    }
    assert_eq!(ease.now, three(0.0, 1.0, 0.0));
    assert!((ease.next_release().unwrap() - 1.0).abs() < 1e-9);
    // at the release the target drops and the weight eases out again
    assert!(ease.step(1.0).0 || ease.step(1.0 + DT).0);
    assert_eq!(ease.next_release(), None);
}

/// `set` (an env var's value) as a path, else `default` in `VRM_DIR`, the folder of sample VRMs the caller names
/// (never in git). Neither set is a refusal naming both: the test has no file to draw.
pub(super) fn asset(set: Option<std::ffi::OsString>, default: &str) -> PathBuf {
    set.map(PathBuf::from).unwrap_or_else(|| {
        let dir = std::env::var_os("VRM_DIR")
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| {
                panic!("name the VRM to draw: its own variable, or VRM_DIR holding {default}")
            });
        PathBuf::from(dir).join(default)
    })
}

/// A scene on a headless device of its own with the renderer's device wish, and its pick channel.
pub(super) fn open(path: &std::path::Path) -> (Gpu, VrmScene, mpsc::Sender<Command>, Arc<Probe>) {
    let gpu = Gpu::headless_with(&DeviceWish::renderer()).expect("a headless Metal device");
    let model = VrmModel::load(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (tx, rx) = mpsc::channel();
    let probe = Arc::new(Probe::default());
    let scene = VrmScene::new(&gpu, vulpine_gpui_surface::FORMAT, model, rx, probe.clone())
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    (gpu, scene, tx, probe)
}

/// Draws until the scene stops answering `Wake::Frame` (at most `cap` frames); the frames drawn, the last answer and
/// the clock after them.
pub(super) fn run(
    gpu: &Gpu,
    off: &Offscreen,
    scene: &mut VrmScene,
    t: &mut f64,
    cap: u32,
) -> (u32, Wake) {
    let mut frames = 0;
    loop {
        let wake = off.draw(gpu, scene, *t, 1.0);
        frames += 1;
        *t += DT;
        if !matches!(wake, Wake::Frame) || frames >= cap {
            return (frames, wake);
        }
    }
}

#[test]
#[ignore = "draws a public-domain VRM read by path (VRM_DIR or its own variable; never in git)"]
fn the_scene_rests_at_once_after_a_pick_and_after_its_springs_settle() {
    let (gpu, mut scene, tx, probe) =
        open(&asset(std::env::var_os("VRM_SPRINGS"), "283_CoolTiger.vrm"));
    let off = Offscreen::new(&gpu, (320, 200));
    let mut t = 0.0;
    // a fresh scene draws its first frame and rests
    assert!(matches!(off.draw(&gpu, &mut scene, t, 1.0), Wake::Idle));
    // the stream for 2 s: every frame asks for the next, and the body sways
    tx.send(Command::Stream(true)).unwrap();
    for _ in 0..120 {
        t += DT;
        assert!(matches!(off.draw(&gpu, &mut scene, t, 1.0), Wake::Frame));
    }
    // the stream stops: the springs get exactly SETTLE_FRAMES frames, then the scene rests
    tx.send(Command::Stream(false)).unwrap();
    let mut tips = Vec::new();
    let mut frames = 0;
    let rest = loop {
        t += DT;
        let wake = off.draw(&gpu, &mut scene, t, 1.0);
        frames += 1;
        tips.extend(scene.spring_tip());
        if !matches!(wake, Wake::Frame) || frames > 400 {
            break wake;
        }
    };
    assert!(matches!(rest, Wake::Idle), "{rest:?}");
    assert_eq!(frames, SETTLE_FRAMES, "frames after the stream stopped");
    let travel = probe.spring_mm.load(Relaxed);
    assert!(
        travel > 20,
        "the spring tip moved {travel} mm in the avatar's own space"
    );
    if let [.., a, b] = tips.as_slice() {
        let still_mm = (*b - *a).length() * 1000.0;
        assert!(
            still_mm < 1.0,
            "the tip still moves {still_mm:.2} mm a frame at rest"
        );
    }
    // a held pick eases in (about 0.55 s to within 1e-3 at 80 ms) and sleeps until its release; after the release it
    // eases out and rests
    tx.send(Command::Pick(Pick {
        expression: Expression::Happy,
        weight: 1.0,
        hold: Some(Duration::from_millis(1500)),
    }))
    .unwrap();
    let (n, wake) = run(&gpu, &off, &mut scene, &mut t, 200);
    assert!(n < 60, "{n} frames to settle a pick");
    let Wake::At(release) = wake else {
        panic!("a held pick sleeps until its release: {wake:?}")
    };
    t = t.max(release);
    let (n, wake) = run(&gpu, &off, &mut scene, &mut t, 200);
    assert!(matches!(wake, Wake::Idle), "{wake:?} after {n} frames");
    // at rest: a redraw (a resize, an expose) draws one frame and rests again
    assert!(matches!(
        off.draw(&gpu, &mut scene, t + 5.0, 1.0),
        Wake::Idle
    ));
    assert_eq!(
        probe.errors.load(Relaxed),
        0,
        "{:?}",
        probe.notes.lock().unwrap()
    );
}

#[test]
#[ignore = "draws a public-domain VRM read by path (VRM_DIR or its own variable; never in git)"]
fn a_happy_pick_moves_a_morph_on_a_vrm_with_the_preset() {
    let path = asset(std::env::var_os("VRM_HAPPY"), "283_CoolTiger.vrm");
    let (gpu, mut scene, tx, probe) = open(&path);
    let off = Offscreen::new(&gpu, (320, 200));
    let mut t = 0.0;
    off.draw(&gpu, &mut scene, t, 1.0);
    let neutral: Vec<f32> = scene.weights().to_vec();
    tx.send(Command::Pick(Pick {
        expression: Expression::Happy,
        weight: 1.0,
        hold: None,
    }))
    .unwrap();
    t += DT;
    let (_, wake) = run(&gpu, &off, &mut scene, &mut t, 200);
    assert!(matches!(wake, Wake::Idle), "{wake:?}");
    assert_eq!(scene.expression_weights(), three(0.0, 1.0, 0.0));
    let moved = scene
        .weights()
        .iter()
        .zip(&neutral)
        .map(|(w, n)| (w - n).abs())
        .fold(0.0f32, f32::max);
    assert!(
        moved > 0.5,
        "{}: a happy pick moved no morph (largest change {moved}); notes {:?}",
        path.display(),
        probe.notes.lock().unwrap()
    );
}

#[test]
#[ignore = "draws a public-domain VRM read by path (VRM_DIR or its own variable; never in git)"]
fn an_mtoon_vrm_draws_its_blink_and_aa_and_rests() {
    // The Devil: MToon (the Cool Tiger has none) and blink and aa presets, no happy one
    let path = asset(std::env::var_os("VRM_MTOON"), "031_Devil.vrm");
    let model = VrmModel::load(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert!(model.info.mtoon_materials >= 1, "{:?}", model.info);
    let (gpu, mut scene, tx, probe) = open(&path);
    let off = Offscreen::new(&gpu, (320, 200));
    let mut t = 0.0;
    off.draw(&gpu, &mut scene, t, 1.0);
    for expression in [Expression::Blink, Expression::Aa] {
        tx.send(Command::Pick(Pick {
            expression,
            weight: 1.0,
            hold: None,
        }))
        .unwrap();
    }
    t += DT;
    let (_, wake) = run(&gpu, &off, &mut scene, &mut t, 200);
    assert!(matches!(wake, Wake::Idle), "{wake:?}");
    assert!(
        probe.weight_milli.load(Relaxed) > 500,
        "blink and aa moved no morph"
    );
    assert_eq!(
        probe.errors.load(Relaxed),
        0,
        "{:?}",
        probe.notes.lock().unwrap()
    );
}

#[test]
fn a_timed_stream_stops_itself_on_the_scene_s_clock() {
    let mut ease = Ease::default();
    ease.take(Command::StreamFor(Duration::from_secs(2)), 10.0);
    assert!(ease.streaming);
    ease.step(10.0);
    ease.step(11.9);
    assert!(ease.streaming, "still within its 2 s");
    ease.step(12.0);
    assert!(!ease.streaming, "stopped at its end");
    let mut t = 12.0;
    while ease.step(t).0 {
        t += DT;
    }
    assert_eq!(ease.now, [0.0; EXPRESSIONS], "eased back to neutral");
}

/// The process's own `phys_footprint` (proc_pid_rusage, flavor 4), bytes (the showcase's `footprint`).
fn footprint() -> u64 {
    #[repr(C)]
    struct RusageV4 {
        uuid: [u8; 16],
        fields: [u64; 40],
    }
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut RusageV4) -> i32;
    }
    let mut info = RusageV4 {
        uuid: [0; 16],
        fields: [0; 40],
    };
    // SAFETY: a plain out-buffer the size of rusage_info_v4 or larger.
    let rc = unsafe { proc_pid_rusage(std::process::id() as i32, 4, &mut info) };
    if rc == 0 {
        info.fields[7]
    } else {
        0
    }
}

/// The receipt's numbers, headless: at the size (1600x1000 px) on a device with timestamps, the build, the first frame,
/// the bracket's GPU ms over 10 s of stream, the process footprint streaming and at rest, and the frames the scene asks
/// for after the stream (the springs' 90). One `VRM_MEASURE` line of JSON. Not a gate: run it by name
/// with `--ignored`, `VRM_DIR` (or `VRM_SPRINGS`) naming the model.
#[test]
#[ignore = "a measurement, not a gate: run by name with --ignored and VRM_DIR set"]
fn measure() {
    let path = asset(std::env::var_os("VRM_SPRINGS"), "283_CoolTiger.vrm");
    let base = footprint();
    // the CPU half alone (read, import, prepare: what the producer does before the renderer), warm on the second read
    let read = std::time::Instant::now();
    let info = VrmModel::load(&path).map(|m| m.info).ok();
    let cold_load_ms = read.elapsed().as_secs_f64() * 1e3;
    let read = std::time::Instant::now();
    let _ = VrmModel::load(&path);
    let warm_load_ms = read.elapsed().as_secs_f64() * 1e3;
    let (gpu, mut scene, tx, probe) = open(&path);
    let off = Offscreen::new(&gpu, (1600, 1000));
    let mut t = 0.0;
    off.draw(&gpu, &mut scene, t, 2.0);
    let first_ms = probe.first_draw_ns.load(Relaxed) as f64 / 1e6;
    tx.send(Command::Stream(true)).unwrap();
    let start = std::time::Instant::now();
    for _ in 0..600 {
        t += DT;
        off.draw(&gpu, &mut scene, t, 2.0);
    }
    let cpu_ms = start.elapsed().as_secs_f64() * 1e3 / 600.0;
    let streaming = footprint();
    let gpu_ms = probe.gpu_ms();
    tx.send(Command::Stream(false)).unwrap();
    let (after, wake) = run(&gpu, &off, &mut scene, &mut t, 400);
    let rest = footprint();
    let mib = |b: u64| b as f64 / 1048576.0;
    println!(
        "VRM_MEASURE {}",
        serde_json::json!({
            "file": path.file_name().map(|n| n.to_string_lossy().into_owned()),
            "size_px": [1600, 1000],
            "load_ms_first": cold_load_ms,
            "load_ms_again": warm_load_ms,
            "model": info.map(|i| serde_json::json!({
                "version": i.version, "meshes": i.meshes, "mtoon": i.mtoon_materials,
                "expressions": i.expressions, "spring_chains": i.spring_chains,
                "height_m": i.height_m, "findings": i.findings,
            })),
            "build_ms": probe.build_ns.load(Relaxed) as f64 / 1e6,
            "first_draw_ms": first_ms,
            "gpu_ms_bracket_mean": gpu_ms,
            "gpu_frames": probe.gpu_frames.load(Relaxed),
            "frame_ms_with_wait": cpu_ms,
            "footprint_mib_before_load": mib(base),
            "footprint_mib_streaming": mib(streaming),
            "footprint_mib_at_rest": mib(rest),
            "frames_after_stream": after,
            "rest": format!("{wake:?}"),
            "spring_mm": probe.spring_mm.load(Relaxed),
            "errors": probe.errors.load(Relaxed),
            "notes": probe.notes.lock().map(|n| n.clone()).unwrap_or_default(),
        })
    );
}

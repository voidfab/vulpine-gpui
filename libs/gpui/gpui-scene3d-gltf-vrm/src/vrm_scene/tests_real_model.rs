//! The VRM finished on a real model. The public-domain Cool Tiger (CC0, read from `VRM_DIR`, never from git) shows its
//! license, lives at rest when asked (breath and blinks, drawn at `LIFE_HZ`, and rests again when told still), and
//! plays the code-authored CC0 idle clip with crossfades. `#[ignore]`d like the scene's other asset tests, run by name
//! with `--ignored`.
//!
//! `VRM_SHOTS` names a folder for the receipt's same-frame pictures (1280x800 @2x offscreen, the same clock):
//! `still.png`, `alive.png` (the breath's top) and `clip.png` (the idle clip one second in). `measure_real_model` prints the
//! frame-time table (p50 / p95 over 300 frames per condition) as a `VRM_MEASURE` line.

use std::sync::mpsc;
use std::time::Instant;

use crate::fixture::vrma::idle_vrma;
use omuzaki_anim_api::HumanoidBone;

use super::tests::{asset, open, DT};
use super::*;
use vulpine_gpui_surface::offscreen::Offscreen;

fn tiger() -> std::path::PathBuf {
    asset(std::env::var_os("VRM_SPRINGS"), "283_CoolTiger.vrm")
}

/// The idle clip as the scene's one clip.
fn idle_clip() -> Vrma {
    Vrma::read(&idle_vrma()).expect("the fixture VRMA")
}

/// A bone's model-space rotation as the last frame posed it.
fn turn(scene: &VrmScene, bone: HumanoidBone) -> omuzaki_core::glam::Quat {
    let id = scene
        .frame
        .avatar
        .skeleton
        .humanoid_bone(bone)
        .unwrap_or_else(|| panic!("the Tiger has a {bone:?}"));
    let m = scene.frame.bone_world(id).expect("a posed bone");
    omuzaki_core::glam::Quat::from_mat4(&m).normalize()
}

/// Writes the offscreen picture as `name` into `VRM_SHOTS` (nothing when it is unset).
pub(super) fn shot(gpu: &Gpu, off: &Offscreen, size: (u32, u32), name: &str) {
    let Some(dir) = std::env::var_os("VRM_SHOTS") else {
        return;
    };
    use image::ImageEncoder;
    let rgba = off.read_rgba(gpu);
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes)
        .write_image(&rgba, size.0, size.1, image::ExtendedColorType::Rgba8)
        .expect("a PNG encodes");
    let path = std::path::Path::new(&dir).join(name);
    std::fs::write(&path, bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    eprintln!("VRM shot {}", path.display());
}

#[test]
#[ignore = "reads a public-domain VRM by path (VRM_DIR or its own variable; never in git)"]
fn the_tiger_s_license_and_gaze_route_are_read() {
    let model = VrmModel::load(&tiger()).expect("the Tiger loads");
    let meta = &model.info.meta;
    eprintln!(
        "VRM meta: {}; gaze route: {}",
        meta.line(),
        model.info.gaze_route
    );
    assert_eq!(meta.title, "Cool Tiger");
    assert_eq!(meta.license, "CC0-1.0");
    assert_eq!(meta.avatar_use, "everyone");
    assert!(meta.redistribution);
    // the Tiger's eyes are painted: no eye bones, so the bone route is not its own
    assert_ne!(model.info.gaze_route, "eye bones");
}

#[test]
#[ignore = "draws a public-domain VRM read by path (VRM_DIR or its own variable; never in git)"]
fn a_living_tiger_breathes_and_blinks_at_rest_then_rests_when_told_still() {
    let (gpu, scene, _tx, probe) = open(&tiger());
    let (life_tx, life_rx) = mpsc::channel();
    let mut scene = scene.with_motion(life_rx, false).with_life(Life::Alive);
    let size = (1280, 800);
    let off = Offscreen::new(&gpu, size);
    let mut t = 0.0;
    let chest0 = {
        off.draw(&gpu, &mut scene, t, 2.0);
        turn(&scene, HumanoidBone::Chest)
    };
    // eight seconds of rest on the scene's own schedule: it never answers Idle, wakes about LIFE_HZ times a second,
    // the chest rises and falls, and the eyes blink
    let (mut frames, mut biggest) = (0u32, 0.0f32);
    while t < 8.0 {
        let wake = off.draw(&gpu, &mut scene, t, 2.0);
        frames += 1;
        biggest = biggest.max(turn(&scene, HumanoidBone::Chest).angle_between(chest0));
        t = match wake {
            Wake::Idle => panic!("a living avatar rested at {t:.2} s"),
            Wake::At(at) => at.max(t + 1e-3),
            Wake::Frame => t + DT,
        };
    }
    let blinks = scene.ease.director.counts.blinks;
    eprintln!("VRM alive: {frames} frames over 8 s, chest {biggest:.4} rad, {blinks} blinks");
    // the clock starts half-way into a breath (0.02 rad top to bottom), so it swings 0.01 rad either side of t = 0
    assert!(biggest > 0.008, "the chest breathes: {biggest} rad");
    assert!(blinks >= 1, "it blinks at rest");
    assert!(
        (240..=520).contains(&frames),
        "{frames} frames over 8 s: about LIFE_HZ with 60 Hz blinks"
    );
    // told still, it settles and rests at 0 frames again
    life_tx.send(Routine::Life(Life::Still)).unwrap();
    let mut after = 0;
    let rest = loop {
        let wake = off.draw(&gpu, &mut scene, t, 2.0);
        after += 1;
        t += DT;
        match wake {
            Wake::Frame if after < 600 => {}
            Wake::At(at) if after < 600 => t = at.max(t),
            other => break other,
        }
    };
    assert!(matches!(rest, Wake::Idle), "{rest:?} after {after} frames");
    assert_eq!(
        probe.errors.load(Relaxed),
        0,
        "{:?}",
        probe.notes.lock().map(|n| n.clone())
    );
}

#[test]
#[ignore = "draws a public-domain VRM read by path (VRM_DIR or its own variable; never in git)"]
fn the_idle_clip_plays_on_the_tiger_crossfades_and_the_scene_rests_after_it() {
    let (gpu, scene, _tx, probe) = open(&tiger());
    let (motion_tx, motion_rx) = mpsc::channel();
    let mut scene = scene
        .with_motion(motion_rx, false)
        .with_clips(vec![idle_clip()]);
    assert_eq!(scene.clip_names(), ["idle"]);
    let off = Offscreen::new(&gpu, (320, 200));
    let mut t = 0.0;
    off.draw(&gpu, &mut scene, t, 1.0);
    let elbow0 = turn(&scene, HumanoidBone::LeftLowerArm);
    let head0 = turn(&scene, HumanoidBone::Head);
    motion_tx.send(Routine::Clip(Some(0))).unwrap();
    // half a crossfade in, the elbow is between the at-ease pose and the clip's
    let steps = |scene: &mut VrmScene, t: &mut f64, s: f64| {
        let end = *t + s;
        while *t < end {
            *t += DT;
            assert!(matches!(off.draw(&gpu, scene, *t, 1.0), Wake::Frame));
        }
    };
    steps(&mut scene, &mut t, CROSSFADE_S / 2.0);
    let half = turn(&scene, HumanoidBone::LeftLowerArm).angle_between(elbow0);
    steps(&mut scene, &mut t, 1.0);
    let full = turn(&scene, HumanoidBone::LeftLowerArm).angle_between(elbow0);
    assert!(full > 0.05, "the clip bends the elbow: {full} rad");
    assert!(
        half > 0.1 * full && half < 0.9 * full,
        "half way in: {half} of {full}"
    );
    // the head turns with the clip's slow side-to-side
    let mut head = 0.0f32;
    for _ in 0..4 {
        steps(&mut scene, &mut t, 0.5);
        head = head.max(turn(&scene, HumanoidBone::Head).angle_between(head0));
    }
    assert!(head > 0.03, "the head turns: {head} rad");
    // stopped, it crossfades back, the springs settle and the scene rests
    motion_tx.send(Routine::Clip(None)).unwrap();
    let mut after = 0;
    let rest = loop {
        t += DT;
        let wake = off.draw(&gpu, &mut scene, t, 1.0);
        after += 1;
        if !matches!(wake, Wake::Frame) || after > 600 {
            break wake;
        }
    };
    assert!(matches!(rest, Wake::Idle), "{rest:?} after {after} frames");
    let back = turn(&scene, HumanoidBone::LeftLowerArm).angle_between(elbow0);
    assert!(back < 1e-3, "back at ease: {back} rad");
    assert_eq!(probe.errors.load(Relaxed), 0);
}

/// The receipt's pictures: the same clock (2.05 s, near the breath's top) still, alive, and one second into the clip.
#[test]
#[ignore = "draws a public-domain VRM read by path (VRM_DIR or its own variable; never in git)"]
fn shots_real_model() {
    let size = (1280, 800);
    let at = 2.05;
    for (name, life, clip) in [
        ("still.png", Life::Still, false),
        ("alive.png", Life::Alive, false),
        ("clip.png", Life::Still, true),
    ] {
        let (gpu, scene, _tx, _probe) = open(&tiger());
        let (motion_tx, motion_rx) = mpsc::channel();
        let mut scene = scene
            .with_motion(motion_rx, false)
            .with_life(life)
            .with_clips(vec![idle_clip()]);
        let off = Offscreen::new(&gpu, size);
        let mut t = 0.0;
        off.draw(&gpu, &mut scene, t, 2.0);
        if clip {
            motion_tx.send(Routine::Clip(Some(0))).unwrap();
        }
        while t < at {
            t += DT;
            off.draw(&gpu, &mut scene, t, 2.0);
        }
        shot(&gpu, &off, size, name);
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    let i = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[i.min(sorted.len() - 1)]
}

/// Frame times on the Tiger at 1280x800 @2x offscreen, 300 frames per condition after a 30-frame warm-up: the stream
/// (master's own condition), idle life, the idle clip. CPU wall time per draw includes the GPU wait (offscreen submit
/// and wait); the GPU bracket is the scene's own mean.
#[test]
#[ignore = "draws a public-domain VRM read by path (VRM_DIR or its own variable; never in git)"]
fn measure_real_model() {
    let size = (1280, 800);
    let mut rows = Vec::new();
    for (name, life, clip, stream) in [
        ("stream", Life::Still, false, true),
        ("alive", Life::Alive, false, false),
        ("clip", Life::Still, true, false),
    ] {
        let load = Instant::now();
        let (gpu, scene, tx, probe) = open(&tiger());
        let load_ms = load.elapsed().as_secs_f64() * 1e3;
        let (motion_tx, motion_rx) = mpsc::channel();
        let mut scene = scene
            .with_motion(motion_rx, false)
            .with_life(life)
            .with_clips(vec![idle_clip()]);
        let off = Offscreen::new(&gpu, size);
        if clip {
            motion_tx.send(Routine::Clip(Some(0))).unwrap();
        }
        if stream {
            tx.send(Command::Stream(true)).unwrap();
        }
        let mut t = 0.0;
        let mut ms = Vec::with_capacity(300);
        for i in 0..330 {
            t += DT;
            let start = Instant::now();
            off.draw(&gpu, &mut scene, t, 2.0);
            if i >= 30 {
                ms.push(start.elapsed().as_secs_f64() * 1e3);
            }
        }
        ms.sort_by(f64::total_cmp);
        rows.push(serde_json::json!({
            "condition": name,
            "frames": ms.len(),
            "frame_ms_p50": percentile(&ms, 0.5),
            "frame_ms_p95": percentile(&ms, 0.95),
            "gpu_ms_bracket_mean": probe.gpu_ms(),
            "load_and_build_ms": load_ms,
            "build_ms": probe.build_ns.load(Relaxed) as f64 / 1e6,
            "errors": probe.errors.load(Relaxed),
        }));
    }
    println!(
        "VRM_MEASURE real-model {}",
        serde_json::json!({"size_px": [1280, 800], "scale": 2.0, "rows": rows})
    );
}

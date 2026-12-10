//! The clip's clock, and the asset's own clips drawn on a headless Metal device: playing asks for frames, paused or
//! finished draws nothing more, and a frame at rest poses nothing.

use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

use super::play::{Player, Step};
use super::{Control, MeshyScene, Playback, Source, TextureBudget};
use crate::fixture;
use vulpine_gpui_surface::offscreen::{render, Picture};
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

const SIZE: (u32, u32) = (160, 120);

fn moving(t: f32) -> Step {
    Step {
        t,
        moving: true,
        finished: false,
    }
}

fn still(t: f32) -> Step {
    Step {
        t,
        moving: false,
        finished: false,
    }
}

#[test]
fn once_plays_through_then_holds_and_plays_again_from_the_start() {
    let mut p = Player::default();
    assert_eq!(p.step(10.0, Playback::Once, false, 2.0), moving(0.0));
    assert_eq!(p.step(11.0, Playback::Once, false, 2.0), moving(1.0));
    let end = p.step(12.5, Playback::Once, false, 2.0);
    assert_eq!(
        end,
        Step {
            t: 2.0,
            moving: false,
            finished: true
        }
    );
    // the control is paused at the end; later frames hold the last pose
    assert_eq!(p.step(20.0, Playback::Paused, false, 2.0), still(2.0));
    // a fresh play from the end starts over
    assert_eq!(p.step(30.0, Playback::Once, true, 2.0), moving(0.0));
    assert_eq!(p.step(30.5, Playback::Once, false, 2.0), moving(0.5));
}

#[test]
fn loop_wraps_and_pause_holds_then_resumes_where_it_stopped() {
    let mut p = Player::default();
    assert_eq!(p.step(0.0, Playback::Loop, true, 2.0), moving(0.0));
    assert_eq!(p.step(5.5, Playback::Loop, false, 2.0), moving(1.5));
    assert_eq!(p.step(6.0, Playback::Paused, false, 2.0), still(1.5));
    assert_eq!(p.step(60.0, Playback::Paused, false, 2.0), still(1.5));
    assert_eq!(p.step(100.0, Playback::Loop, true, 2.0), moving(1.5));
    let next = p.step(100.25, Playback::Loop, false, 2.0);
    assert!((next.t - 1.75).abs() < 1e-6 && next.moving);
    // a clip of no length never asks for frames
    let mut p = Player::default();
    assert_eq!(p.step(1.0, Playback::Loop, true, 0.0), still(0.0));
}

// ------------------------------------------------------------------------------------------------- on the device

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

fn scene(gpu: &Gpu, bytes: Vec<u8>, control: &Arc<Control>) -> MeshyScene {
    MeshyScene::new(
        gpu,
        FORMAT,
        Source::Bytes(bytes.into()),
        TextureBudget::default(),
        control.clone(),
    )
}

/// Pixels whose color moved by more than a little.
fn changed(a: &Picture, b: &Picture) -> usize {
    a.rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.rgba.as_chunks::<4>().0)
        .filter(|(p, q)| (0..3).any(|k| p[k].abs_diff(q[k]) > 12))
        .count()
}

#[test]
fn the_first_clip_plays_once_on_load_then_rests_and_poses_nothing() {
    let gpu = gpu();
    let control = Arc::new(Control::default());
    let mut s = scene(&gpu, fixture::tail(), &control);
    let start = render(&gpu, &mut s, SIZE, 1.0, 0.0).unwrap();
    assert_eq!(start.wake, Wake::Frame, "the wag plays on load");
    let info = control.report().unwrap().unwrap();
    let rig = info.rig.expect("the report names the rig");
    assert_eq!((rig.joints, rig.clips.len()), (3, 2));
    let swung = render(&gpu, &mut s, SIZE, 1.0, 0.4).unwrap();
    assert_eq!(swung.wake, Wake::Frame);
    assert!(
        changed(&start, &swung) > 200,
        "the tail moved: {} pixels",
        changed(&start, &swung)
    );
    // past the wag's 1.6 s: the last pose, the clip paused, the scene at rest
    let end = render(&gpu, &mut s, SIZE, 1.0, 1.7).unwrap();
    assert_eq!(end.wake, Wake::Idle);
    assert_eq!(control.playback(), Playback::Paused);
    assert!((control.clip_time() - 1.6).abs() < 1e-6);
    assert_eq!(control.rests.load(Relaxed), 1);
    // a frame at rest (the window redrew it) poses nothing and draws the same picture
    let posed = control.posed.load(Relaxed);
    let again = render(&gpu, &mut s, SIZE, 1.0, 9.0).unwrap();
    assert_eq!(again.wake, Wake::Idle);
    assert_eq!(control.posed.load(Relaxed), posed);
    assert_eq!(changed(&end, &again), 0);
}

#[test]
fn loop_asks_for_frames_until_paused_and_another_clip_starts_from_its_start() {
    let gpu = gpu();
    let control = Arc::new(Control::default());
    control.play(Playback::Loop);
    let mut s = scene(&gpu, fixture::tail(), &control);
    for k in 0..8 {
        let now = 0.5 * f64::from(k);
        assert_eq!(
            render(&gpu, &mut s, SIZE, 1.0, now).unwrap().wake,
            Wake::Frame
        );
    }
    // 3.5 s into a 1.6 s loop
    assert!(
        (control.clip_time() - 0.3).abs() < 1e-4,
        "{}",
        control.clip_time()
    );
    control.pause();
    let held = render(&gpu, &mut s, SIZE, 1.0, 4.0).unwrap();
    assert_eq!(held.wake, Wake::Idle);
    let t = control.clip_time();
    assert!((t - 0.3).abs() < 1e-4, "paused where it was: {t}");
    let later = render(&gpu, &mut s, SIZE, 1.0, 50.0).unwrap();
    assert_eq!((later.wake, control.clip_time()), (Wake::Idle, t));
    assert_eq!(changed(&held, &later), 0);
    // the second clip, from its start
    control.set_clip(1);
    control.play(Playback::Once);
    assert_eq!(
        render(&gpu, &mut s, SIZE, 1.0, 60.0).unwrap().wake,
        Wake::Frame
    );
    assert_eq!(control.clip_time(), 0.0);
}

#[test]
fn the_fox_runs_on_the_device_and_a_swap_loads_another_model() {
    let gpu = gpu();
    let control = Arc::new(Control::default());
    let mut s = scene(&gpu, fixture::showcase(), &control);
    let spheres = render(&gpu, &mut s, SIZE, 1.0, 0.0).unwrap();
    assert_eq!(spheres.wake, Wake::Idle);
    assert!(control.report().unwrap().unwrap().rig.is_none());
    control.load(Source::Bytes(fixture::FOX.into()));
    control.set_clip(2);
    control.play(Playback::Loop);
    let first = render(&gpu, &mut s, SIZE, 1.0, 1.0).unwrap();
    let info = control.report().unwrap().unwrap();
    let rig = info.rig.expect("the fox's rig");
    assert_eq!(rig.joints, 24);
    assert_eq!(rig.clips[2].0, "Run");
    assert!(changed(&spheres, &first) > 500);
    let mut costs = Vec::new();
    for k in 1..=60 {
        let now = 1.0 + f64::from(k) / 60.0;
        let p = render(&gpu, &mut s, SIZE, 1.0, now).unwrap();
        assert_eq!(p.wake, Wake::Frame);
        costs.push(control.pose_us.load(Relaxed));
        if k == 20 {
            assert!(changed(&first, &p) > 50, "the fox ran a third of a second");
        }
    }
    costs.sort_unstable();
    println!(
        "MESHY_ANIM fox vertices={} pose_us_median={} pose_us_max={} upload_bytes_per_frame={}",
        rig.vertices,
        costs[costs.len() / 2],
        costs[costs.len() - 1],
        rig.vertices * 32
    );
}

/// Stills for the eye (no screen capture: drawn off screen): the fox's three clips at four times each, 480x360 PNGs
/// into `meshy-stills/` beside the test binary's folder (the cargo target's profile folder).
/// `cargo test --features meshy --lib meshy::play_tests::stills -- --ignored --nocapture` prints each path.
#[test]
#[ignore = "writes PNG stills into the cargo target"]
fn stills() {
    let exe = std::env::current_exe().unwrap();
    let dir = exe
        .parent()
        .and_then(std::path::Path::parent)
        .unwrap()
        .join("meshy-stills");
    std::fs::create_dir_all(&dir).unwrap();
    let gpu = gpu();
    for clip in 0..3 {
        let control = Arc::new(Control::default());
        control.set_clip(clip);
        control.play(Playback::Loop);
        let mut s = scene(&gpu, fixture::FOX.to_vec(), &control);
        for k in 0..4 {
            let now = f64::from(k) * 0.2;
            let p = render(&gpu, &mut s, (480, 360), 1.0, now).unwrap();
            let name = control.report().unwrap().unwrap().rig.unwrap().clips[clip]
                .0
                .to_lowercase();
            let path = dir.join(format!("fox-{name}-{:.1}s.png", control.clip_time()));
            image::save_buffer(
                &path,
                &p.rgba,
                p.width,
                p.height,
                image::ExtendedColorType::Rgba8,
            )
            .unwrap();
            println!("MESHY_STILL {}", path.display());
        }
    }
}

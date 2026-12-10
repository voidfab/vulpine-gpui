//! The shared puppeting contract on a real VRM. The public-domain Cool Tiger (CC0, read from `VRM_DIR`, never from git)
//! turns its head to a gaze and keeps a smile and a blink from stacking; `#[ignore]`d like the scene tests, run by
//! name with `--ignored`.

use omuzaki_anim_api::HumanoidBone;

use super::tests::{asset, open, run, DT};
use super::*;
use crate::avatar::gaze::GazePick;
use vulpine_gpui_surface::offscreen::Offscreen;

/// Draws until the scene rests (`Wake::Idle`), jumping the clock to each `Wake::At` it answers; the last answer.
fn rest(gpu: &Gpu, off: &Offscreen, scene: &mut VrmScene, t: &mut f64) -> Wake {
    for _ in 0..40 {
        let (_, wake) = run(gpu, off, scene, t, 400);
        match wake {
            Wake::At(at) => *t = at.max(*t + DT),
            other => return other,
        }
    }
    Wake::Frame
}

#[test]
#[ignore = "draws a public-domain VRM read by path (VRM_DIR or its own variable; never in git)"]
fn a_gaze_turns_the_head_and_a_smile_thins_the_blink_then_the_scene_rests() {
    let path = asset(std::env::var_os("VRM_HAPPY"), "283_CoolTiger.vrm");
    let head = VrmModel::load(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .avatar
        .skeleton
        .humanoid_bone(HumanoidBone::Head)
        .expect("a humanoid head");
    let (gpu, mut scene, tx, _probe) = open(&path);
    let off = Offscreen::new(&gpu, (320, 200));
    let mut t = 0.0;
    off.draw(&gpu, &mut scene, t, 1.0);
    let ahead = scene.frame.bone_world(head).expect("the head").z_axis.x;
    // the gaze: a point at the frame's right edge turns the head toward +X, and the scene rests on it
    tx.send(Command::Gaze(GazePick::Point { x: 1.0, y: 0.0 }))
        .unwrap();
    t += DT;
    assert!(matches!(rest(&gpu, &off, &mut scene, &mut t), Wake::Idle));
    let turned = scene.frame.bone_world(head).expect("the head").z_axis.x;
    assert!(turned > ahead + 0.2, "head forward x {ahead} -> {turned}");
    // a director smile and a full blink pick on the same frames: the drawn blink is thinned by the smile
    tx.send(Command::Face(Mood::Happy.face(1.0))).unwrap();
    tx.send(Command::Pick(Pick {
        expression: Expression::Blink,
        weight: 1.0,
        hold: None,
    }))
    .unwrap();
    for _ in 0..60 {
        off.draw(&gpu, &mut scene, t, 1.0);
        t += DT;
    }
    let face = scene.drawn_face();
    assert!(face[Expression::Happy.index()] > 0.6, "{face:?}");
    assert!(face[Expression::Blink.index()] < 0.35, "{face:?}");
    // back: neutral, the blink let go, the gaze ahead; the scene rests again
    tx.send(Command::Face(Mood::Neutral.face(1.0))).unwrap();
    tx.send(Command::Pick(Pick {
        expression: Expression::Blink,
        weight: 0.0,
        hold: None,
    }))
    .unwrap();
    tx.send(Command::Gaze(GazePick::User)).unwrap();
    t += 2.0;
    assert!(matches!(rest(&gpu, &off, &mut scene, &mut t), Wake::Idle));
    let back = scene.frame.bone_world(head).expect("the head").z_axis.x;
    assert!((back - ahead).abs() < 0.02, "{ahead} vs {back}");
}

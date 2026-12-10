//! A VRM animation read and sampled: the code-authored idle loop (`fixture::vrma`), its rotations retargeted into VRM's
//! normalized space, its hips' bob and its blink.

use crate::fixture::vrma::{idle_vrma, left_arm_motion, BLINK_AT, HIPS_Y, IDLE_S};
use crate::vrma::{Sample, Vrma, VrmaError};

fn same(a: [f32; 4], b: [f32; 4], eps: f32) -> bool {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    1.0 - dot.abs() <= eps
}

fn rotation(clip: &Vrma, sample: &Sample, bone: &str) -> [f32; 4] {
    let i = clip
        .bones()
        .position(|b| b == bone)
        .unwrap_or_else(|| panic!("{bone} among {:?}", clip.bones().collect::<Vec<_>>()));
    sample.rotations[i]
}

/// The direction a rotation carries +X (where a T-pose left arm points) to.
fn carries_x(q: [f32; 4]) -> [f32; 3] {
    let [x, y, z, w] = q;
    [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y + w * z),
        2.0 * (x * z - w * y),
    ]
}

#[test]
fn the_idle_loop_reads_as_a_vrm_animation() {
    let clip = Vrma::read(&idle_vrma()).expect("the fixture is a VRMA");
    assert_eq!(clip.name, "idle");
    assert!((clip.duration - IDLE_S).abs() < 1e-6);
    let bones: Vec<&str> = clip.bones().collect();
    for bone in [
        "chest",
        "head",
        "leftUpperArm",
        "rightUpperArm",
        "leftLowerArm",
        "rightLowerArm",
    ] {
        assert!(bones.contains(&bone), "{bone} in {bones:?}");
    }
    assert_eq!(clip.expressions().collect::<Vec<_>>(), ["blink"]);
    assert!((clip.rest_hips_height() - HIPS_Y).abs() < 1e-6);
    assert!(clip.findings.is_empty(), "{:?}", clip.findings);
}

#[test]
fn a_twisted_rest_is_retargeted_out_of_the_pose() {
    let clip = Vrma::read(&idle_vrma()).expect("a VRMA");
    let mut sample = Sample::default();
    for k in 0..9 {
        let t = IDLE_S * k as f32 / 8.0;
        clip.sample(t, &mut sample);
        let left = rotation(&clip, &sample, "leftUpperArm");
        // the motion alone: the rest's 0.4 rad twist about X is gone
        assert!(
            same(left, left_arm_motion(t), 1e-5),
            "t {t}: {left:?} vs {:?}",
            left_arm_motion(t)
        );
        // the arm hangs: +X carried well below the horizontal, toward -Y
        let arm = carries_x(left);
        assert!(arm[1] < -0.85, "t {t}: the left arm points {arm:?}");
        assert!(
            arm[2].abs() < 1e-3,
            "t {t}: no twist leaks into the swing: {arm:?}"
        );
    }
}

#[test]
fn the_hips_bob_from_their_rest_and_the_eyes_blink_once() {
    let clip = Vrma::read(&idle_vrma()).expect("a VRMA");
    let mut sample = Sample::default();
    clip.sample(0.0, &mut sample);
    let rest = sample.hips.expect("the hips move");
    assert!(rest.iter().all(|v| v.abs() < 1e-6), "{rest:?}");
    clip.sample(IDLE_S / 2.0, &mut sample);
    let top = sample.hips.expect("the hips move");
    assert!((top[1] - 0.004).abs() < 1e-5, "{top:?}");
    let blink = |t| {
        let mut s = Sample::default();
        clip.sample(t, &mut s);
        s.expressions[0]
    };
    assert!((blink(BLINK_AT) - 1.0).abs() < 1e-6);
    assert_eq!(blink(0.5), 0.0);
    assert_eq!(blink(3.5), 0.0);
    // past the end it holds the last key (looping is the player's)
    clip.sample(IDLE_S + 3.0, &mut sample);
    let end = rotation(&clip, &sample, "leftUpperArm");
    assert!(same(end, left_arm_motion(IDLE_S), 1e-5));
}

#[test]
fn a_plain_gltf_and_a_still_vrma_are_refused_with_a_reason() {
    match Vrma::read(&crate::fixture::tail()) {
        Err(VrmaError::NotVrma(why)) => assert!(why.contains("VRMC_vrm_animation"), "{why}"),
        other => panic!("a plain glTF read as {other:?}"),
    }
    assert!(matches!(Vrma::read(b"nope"), Err(VrmaError::Glb(_))));
}

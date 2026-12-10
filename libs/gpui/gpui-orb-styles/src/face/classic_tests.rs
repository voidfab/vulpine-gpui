//! The classic face's drive, apart from the GPU. The lines the port carries are held to the Glyph's source where the
//! page is, in the orb window's tests.

use super::*;
use crate::face::FaceInputs;

const DT: f64 = 1.0 / 60.0;
const RES: [f32; 2] = [96.0, 96.0];

fn frames_to_rest(motion: &mut DiscMotion, inputs: &FaceInputs, limit: usize) -> Option<usize> {
    (1..=limit).find(|k| motion.step(inputs, *k as f64 * DT, RES).1)
}

#[test]
fn thinking_never_rests_and_idle_comes_to_rest() {
    let mut motion = DiscMotion::default();
    let thinking = FaceInputs {
        phase: Phase::Thinking,
        ..FaceInputs::default()
    };
    assert!((1..=600).all(|k| !motion.step(&thinking, k as f64 * DT, RES).1));
    let idle = FaceInputs::default();
    let rested = frames_to_rest(&mut motion, &idle, 600);
    assert!(
        rested.is_some(),
        "the face never came to rest from thinking"
    );
    // At rest a step changes nothing and says so again.
    assert!(motion.step(&idle, 20.0, RES).1);
}

/// Reduce Motion: the face takes its pose at once (one frame per change), whatever the phase, as the page's still
/// branch does.
#[test]
fn reduce_motion_rests_on_the_first_frame() {
    for phase in Phase::ALL {
        let mut motion = DiscMotion::default();
        let inputs = FaceInputs {
            phase,
            reduced_motion: true,
            input: 0.8,
            output: 0.6,
            ..FaceInputs::default()
        };
        assert_eq!(
            frames_to_rest(&mut motion, &inputs, 1),
            Some(1),
            "{phase:?}"
        );
        let recoloured = FaceInputs {
            colors: [[0xff, 0, 0], [0, 0xff, 0]],
            ..inputs
        };
        assert_eq!(frames_to_rest(&mut motion, &recoloured, 1), Some(1));
    }
}

#[test]
fn a_colour_change_eases_over_frames_then_rests() {
    let mut motion = DiscMotion::default();
    let first = FaceInputs::default();
    assert_eq!(frames_to_rest(&mut motion, &first, 1), Some(1));
    let next = FaceInputs {
        colors: [[0xc8, 0xa2, 0xff], [0x9d, 0x7b, 0xdb]],
        ..first
    };
    let frames = frames_to_rest(&mut motion, &next, 600).expect("the colours settle");
    assert!(
        frames > 30,
        "a colour change should ease, it took {frames} frames"
    );
    let (u, _) = motion.step(&next, 100.0, RES);
    // The classic style's colours are display values (its fragment makes them linear again).
    let got = u.color(0);
    let want = [0xc8, 0xa2, 0xff].map(|b: u8| f32::from(b) / 255.0);
    assert!(
        got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-5),
        "{got:?} vs {want:?}"
    );
}

#[test]
fn mic_off_greys_the_colours_and_rests() {
    let mut motion = DiscMotion::default();
    let off = FaceInputs {
        audio_enabled: false,
        ..FaceInputs::default()
    };
    let (u, rested) = motion.step(&off, DT, RES);
    assert!(rested, "a fresh mic-off face starts at its pose");
    let grey = linear(WARM_GREY);
    let tint = linear(FaceInputs::default().colors[0]);
    let expected = display([tint[0] + (grey[0] - tint[0]) * 0.88, 0.0, 0.0])[0];
    assert!(
        (u.color(0)[0] - expected).abs() < 1e-5,
        "{} vs {expected}",
        u.color(0)[0]
    );
}

#[test]
fn the_look_scales_the_pose_as_apply_orb_look_does() {
    let look = PoseScales {
        energy_scale: 0.5,
        flow_scale: 2.0,
        level_gain: 0.5,
        ..PoseScales::DEFAULT
    };
    let p = pose(Phase::Listening, true, false);
    let scaled = apply_look(p, Some(&look));
    assert!((scaled.energy - 0.31).abs() < 1e-12);
    assert!((scaled.flow - 0.7).abs() < 1e-12);
    assert!((scaled.flow_gain - 0.5 * 2.0 * 0.5).abs() < 1e-12);
    assert!((scaled.energy_gain - 0.15).abs() < 1e-12);
    // Mic off keeps its still pose under any look.
    let off = pose(Phase::Listening, false, false);
    assert_eq!(apply_look(off, Some(&look)), off);
    assert_eq!(apply_look(p, None), p);
}

/// The window asks for a frame only when what the face rests on changed (the page's `restKey`): a level the pose
/// does not read changes nothing; one it reads does.
#[test]
fn the_rest_key_holds_what_a_settled_face_depends_on() {
    let idle = FaceInputs::default();
    let louder = FaceInputs {
        input: 0.9,
        output: 0.9,
        ..idle
    };
    assert_eq!(idle.rest_key(), louder.rest_key(), "idle reads no level");
    let listening = FaceInputs {
        phase: Phase::Listening,
        ..idle
    };
    let listening_loud = FaceInputs {
        input: 0.5,
        ..listening
    };
    assert_ne!(listening.rest_key(), listening_loud.rest_key());
    assert_ne!(
        idle.rest_key(),
        FaceInputs {
            small: true,
            ..idle
        }
        .rest_key()
    );
    assert_ne!(
        idle.rest_key(),
        FaceInputs {
            look: Some(PoseScales::DEFAULT),
            ..idle
        }
        .rest_key()
    );
}

#[test]
fn the_uniforms_carry_small_and_the_disc() {
    let mut motion = DiscMotion::default();
    let small = FaceInputs {
        small: true,
        ..FaceInputs::default()
    };
    let (u, _) = motion.step(&small, DT, RES);
    let at = |key: &str| u.param(CLASSIC.param_index(key).expect(key));
    assert_eq!(at("small"), 1.0, "small");
    assert!(
        (at("radius") - 0.912_26).abs() < 1e-4,
        "radius {}",
        at("radius")
    );
    let offsets = petal_offsets(1000);
    assert_eq!(at("o0"), offsets[0]);
    assert_eq!(at("o6"), offsets[6]);
    assert_eq!(at("time"), 6.0 + 0.0, "the page's 6 + time × 0.9 at rest");
}

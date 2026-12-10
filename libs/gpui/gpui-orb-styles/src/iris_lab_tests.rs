//! The Iris lab: its defaults draw the Iris as before, its moves are micro-animations that end, and it rests.

use super::*;
use crate::face::{FaceInputs, OrbFace};

const DT: f64 = 1.0 / 60.0;
const RES: [f32; 2] = [256.0, 256.0];

fn face_uniforms(phase: Phase) -> Uniforms {
    let inputs = FaceInputs {
        phase,
        style: IRIS,
        reduced_motion: true,
        ..FaceInputs::default()
    };
    OrbFace::new(&inputs, 0.0).step(&inputs, 0.0, RES).uniforms
}

#[test]
fn the_lab_moves_are_micro_animations() {
    for m in LAB_MOVES {
        for (seconds, easing) in m.segments {
            assert!((0.12..=0.40).contains(seconds), "{}: {seconds}", m.name);
            assert!(!easing.is_empty());
        }
    }
}

/// A lab at its defaults (machined, steady, no effects) leaves every param but the pose's at the face's own values,
/// and at rest the pose is front-on: the Iris as it was.
#[test]
fn a_default_lab_at_rest_draws_the_iris_as_before() {
    let mut lab = Lab::default();
    let f = lab.step(Phase::Idle, true, 0.0, false);
    assert!(f.settled);
    let before = face_uniforms(Phase::Idle);
    let mut after = before;
    lab.apply(&f, &mut after);
    assert_eq!(before, after);
}

/// Listening turns the eye toward the speaker and leans it in; acknowledging (into thinking) nods once; back at idle
/// it faces front and rests.
#[test]
fn listening_turns_and_leans_thinking_nods_idle_rests() {
    let mut lab = Lab::default();
    lab.step(Phase::Idle, true, 0.0, false);
    let mut t = 0.0;
    let mut run = |lab: &mut Lab, phase: Phase, seconds: f64| {
        let mut frames = Vec::new();
        for _ in 0..(seconds / DT) as usize {
            t += DT;
            frames.push(lab.step(phase, true, t, false));
        }
        frames
    };
    let listen = run(&mut lab, Phase::Listening, 0.6);
    let last = listen.last().expect("frames");
    assert!((last.yaw - 0.22).abs() < 1e-3 && (last.dolly - 0.9).abs() < 1e-3);
    let think = run(&mut lab, Phase::Thinking, 1.0);
    let nod = think
        .iter()
        .take(30)
        .map(|f| f.pitch)
        .fold(f32::MIN, f32::max);
    assert!(nod > 0.1, "a nod dips the pitch: {nod}");
    assert!(think.iter().all(|f| !f.settled || f.yaw != 0.0));
    let idle = run(&mut lab, Phase::Idle, 1.0);
    let rest = idle.last().expect("frames");
    assert!(rest.settled && rest.yaw == 0.0 && rest.pitch == 0.0 && rest.dolly == 0.0);
}

/// The scan-light plays once as the eye starts to speak; the caustics' clock runs while the eye moves and stops at
/// idle, so the lab rests.
#[test]
fn the_effects_end_and_the_lab_rests() {
    let mut lab = Lab {
        scan: true,
        caustics: true,
        ..Lab::default()
    };
    lab.step(Phase::Idle, true, 0.0, false);
    let mut t = 0.0;
    let mut amts = Vec::new();
    let mut clocks = Vec::new();
    for _ in 0..60 {
        t += DT;
        let f = lab.step(Phase::Speaking, true, t, false);
        amts.push(f.scan_amt);
        clocks.push(f.caustic_t);
    }
    assert!(
        amts.iter().copied().fold(0.0, f32::max) > 0.9,
        "the scan plays"
    );
    assert_eq!(*amts.last().expect("frames"), 0.0, "once");
    assert!(clocks[59] > clocks[30], "caustics move while speaking");
    let mut rested = None;
    for k in 0..120 {
        t += DT;
        if lab.step(Phase::Idle, true, t, false).settled {
            rested = Some(k);
            break;
        }
    }
    assert!(rested.is_some_and(|k| k < 40), "{rested:?}");
}

/// Under Reduce Motion every pose lands at once and no one-shot plays.
#[test]
fn reduce_motion_lands_the_pose() {
    let mut lab = Lab {
        scan: true,
        ..Lab::default()
    };
    lab.step(Phase::Listening, true, 0.0, true);
    let f = lab.step(Phase::Thinking, true, 0.1, true);
    assert!(f.settled);
    assert_eq!((f.pitch, f.scan_amt), (-0.1, 0.0));
}

/// A mood changes the palette, the pupil and the glimmer; the mic-off fade still greys it.
#[test]
fn a_mood_recolours_and_the_mic_off_greys_it() {
    let mut lab = Lab {
        mood: Temper::Calm,
        ..Lab::default()
    };
    let f = lab.step(Phase::Idle, true, 0.0, false);
    let mut u = face_uniforms(Phase::Idle);
    lab.apply(&f, &mut u);
    let calm = hex_rgb("#a8cbe8").expect("calm ink");
    assert!((0..3).all(|i| (u.color(0)[i] - calm[i]).abs() < 1e-5));
    let off = FaceInputs {
        audio_enabled: false,
        reduced_motion: true,
        style: IRIS,
        ..FaceInputs::default()
    };
    let mut u = OrbFace::new(&off, 0.0).step(&off, 0.0, RES).uniforms;
    lab.apply(&f, &mut u);
    let g = muted(calm);
    assert!((0..3).all(|i| (u.color(0)[i] - g[i]).abs() < 1e-5));
}

/// The lab picks the thinking reticle: the three arcs by default, the Reticulating splines when chosen; the target-lock
/// red is a palette colour the mic-off fade greys like the others.
#[test]
fn the_lab_picks_the_reticle_and_the_lock_red_greys() {
    assert_eq!(Reticle::from_key("splines"), Some(Reticle::Splines));
    assert_eq!(Reticle::Splines.word(), "Reticulating splines");
    let mut lab = Lab::default();
    let f = lab.step(Phase::Thinking, true, 0.0, false);
    let style = |u: &Uniforms| u.param(IRIS.param_index("ret_style").expect("ret_style"));
    let mut u = face_uniforms(Phase::Thinking);
    lab.apply(&f, &mut u);
    assert_eq!(style(&u), 0.0, "arcs by default");
    lab.reticle = Reticle::Splines;
    lab.apply(&f, &mut u);
    assert_eq!(style(&u), 1.0);
    let off = FaceInputs {
        audio_enabled: false,
        reduced_motion: true,
        style: IRIS,
        ..FaceInputs::default()
    };
    let u = OrbFace::new(&off, 0.0).step(&off, 0.0, RES).uniforms;
    let red = hex_rgb("#ff3b2f").expect("lock red");
    let g = muted(red);
    assert!((0..3).all(|i| (u.color(2)[i] - g[i]).abs() < 1e-5));
}

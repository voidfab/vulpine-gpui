//! The face asks for a look's quiet step only in a quiet room, and keeps real time on it. The classic disc listening
//! with nobody talking drifts (its flow and its turn at their pose's rates) and asks for its step; a change of state, a
//! voice, a burst, thinking's breath, rest and Reduce Motion are drawn every frame or not at all. The pictures on the
//! step are judged in `quiet_step_tests` (wgpu).

use crate::face::classic::{QUIET_LONGEST_S, QUIET_STEP_S};
use crate::{find, quiet, BurstKind, FaceInputs, OrbFace, Phase, CLASSIC};

const HZ: f64 = 60.0;
const RES: [f32; 2] = [128.0; 2];

fn classic(phase: Phase) -> FaceInputs {
    FaceInputs {
        style: CLASSIC,
        phase,
        audio_enabled: true,
        ..FaceInputs::default()
    }
}

/// Steps `face` every display frame for `seconds` from `*now`; whether its last step rested.
fn run(face: &mut OrbFace, with: &FaceInputs, now: &mut f64, seconds: f64) -> bool {
    let mut settled = false;
    for _ in 0..(seconds * HZ).round() as usize {
        *now += 1.0 / HZ;
        settled = face.step(with, *now, RES).settled;
    }
    settled
}

#[test]
fn every_quiet_step_is_a_registered_look_on_a_step_slower_than_a_frame() {
    assert!(
        quiet::QUIET_STEPS.len() >= 2,
        "the classic disc and the Iris"
    );
    for &(id, step) in quiet::QUIET_STEPS {
        let style = find(id).unwrap_or_else(|| panic!("{id} is not a registered look"));
        assert_eq!(quiet::step_for(style), Some(step));
        assert!(
            step > 1.0 / HZ && step <= 0.25,
            "{id}: a step between a display frame and a quarter second ({step})"
        );
    }
    assert_eq!(quiet::step_for(CLASSIC), Some(QUIET_STEP_S));
    const { assert!(QUIET_LONGEST_S >= QUIET_STEP_S) };
}

#[test]
fn a_quiet_room_asks_for_the_classic_disc_s_quiet_step() {
    let mut face = OrbFace::new(&classic(Phase::Idle), 0.0);
    let mut now = 0.0;
    assert!(run(&mut face, &classic(Phase::Idle), &mut now, 1.0) && face.slow_step().is_none());
    let rested = run(&mut face, &classic(Phase::Listening), &mut now, 0.1);
    assert!(
        !rested && face.slow_step().is_none(),
        "the change of state is drawn every frame"
    );
    let rested = run(&mut face, &classic(Phase::Listening), &mut now, 4.0);
    assert!(
        !rested && face.slow_step() == Some(QUIET_STEP_S),
        "then a quiet room is drawn on the disc's quiet step"
    );
    // a voice moves more than the drift
    let voiced = FaceInputs {
        input: 0.6,
        ..classic(Phase::Listening)
    };
    run(&mut face, &voiced, &mut now, 0.05);
    assert!(face.slow_step().is_none(), "a voice is drawn every frame");
    // and once it has gone and the disc has eased back, the quiet step again
    run(&mut face, &classic(Phase::Listening), &mut now, 4.0);
    assert_eq!(face.slow_step(), Some(QUIET_STEP_S));
    // a burst is drawn every frame
    face.burst(BurstKind::Pop, now);
    run(&mut face, &classic(Phase::Listening), &mut now, 0.05);
    assert!(face.slow_step().is_none(), "a burst is drawn every frame");
    run(&mut face, &classic(Phase::Listening), &mut now, 4.0);
    assert_eq!(face.slow_step(), Some(QUIET_STEP_S));
    // thinking breathes: every frame
    let rested = run(&mut face, &classic(Phase::Thinking), &mut now, 6.0);
    assert!(
        !rested && face.slow_step().is_none(),
        "thinking's breath is drawn every frame"
    );
    // Reduce Motion and idle rest, asking for nothing
    let reduced = FaceInputs {
        reduced_motion: true,
        ..classic(Phase::Listening)
    };
    assert!(run(&mut face, &reduced, &mut now, 0.1) && face.slow_step().is_none());
    assert!(run(&mut face, &classic(Phase::Idle), &mut now, 4.0) && face.slow_step().is_none());
    // the mic off rests too (no flow, no turn)
    let off = FaceInputs {
        audio_enabled: false,
        ..classic(Phase::Listening)
    };
    assert!(run(&mut face, &off, &mut now, 4.0) && face.slow_step().is_none());
}

/// A host on the quiet step draws the drift where a host on every frame draws it: the disc's clocks keep real time on
/// the step (its `time` and `animation` params, at the same moment, within a thousandth).
#[test]
fn the_quiet_step_keeps_the_drift_s_real_time() {
    let read = |u: &crate::Uniforms, key: &str| {
        f64::from(u.param(CLASSIC.param_index(key).expect("a param")))
    };
    let listening = classic(Phase::Listening);
    let (mut every, mut paced) = (
        OrbFace::new(&classic(Phase::Idle), 0.0),
        OrbFace::new(&classic(Phase::Idle), 0.0),
    );
    let (mut due, mut drawn, mut last) = (0.0, 0usize, None);
    let mut shown = None;
    for k in 1..=(20.0 * HZ) as usize {
        let now = k as f64 / HZ;
        let truth = every.step(&listening, now, RES).uniforms;
        if now + 1e-9 >= due {
            let u = paced.step(&listening, now, RES).uniforms;
            due = now + paced.slow_step().unwrap_or(0.0);
            drawn += 1;
            last = Some((
                read(&truth, "time"),
                read(&u, "time"),
                read(&truth, "animation"),
                read(&u, "animation"),
            ));
            shown = Some(u);
        }
    }
    assert!(shown.is_some());
    let (t_every, t_paced, a_every, a_paced) = last.expect("a step");
    assert!(
        (t_every - t_paced).abs() < 1e-3 && (a_every - a_paced).abs() < 1e-3,
        "the drift keeps real time on the step (time {t_paced} against {t_every}, animation {a_paced} against {a_every})"
    );
    // most of 20 s of a quiet room went by on the step
    let every_frame = (20.0 * HZ) as usize;
    assert!(
        drawn < every_frame * 2 / 3,
        "a quiet room is drawn on the step ({drawn} pictures in 20 s)"
    );
}

/// A voice held for a second (a speech-shaped level, never still) puts the classic disc back on every display frame for
/// the whole second, and the quiet step comes back once the voice has gone and the disc has eased.
#[test]
fn a_voice_held_for_a_second_is_drawn_every_frame() {
    let mut face = OrbFace::new(&classic(Phase::Idle), 0.0);
    let mut now = 0.0;
    run(&mut face, &classic(Phase::Listening), &mut now, 4.0);
    assert_eq!(face.slow_step(), Some(QUIET_STEP_S));
    let mut paced = 0;
    for k in 0..HZ as usize {
        now += 1.0 / HZ;
        let t = k as f64 / HZ;
        let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
        let voiced = FaceInputs {
            input: 0.2 + 0.6 * syllable,
            ..classic(Phase::Listening)
        };
        face.step(&voiced, now, RES);
        paced += usize::from(face.slow_step().is_some());
    }
    assert_eq!(
        paced, 0,
        "{paced} frames of the held voice asked for the quiet step"
    );
    run(&mut face, &classic(Phase::Listening), &mut now, 4.0);
    assert_eq!(
        face.slow_step(),
        Some(QUIET_STEP_S),
        "then the quiet step again"
    );
}

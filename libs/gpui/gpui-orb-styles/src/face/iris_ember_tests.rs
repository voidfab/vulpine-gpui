//! The Iris's ember wakes with a live session, banks at idle and with the mic off, never wakes under Reduce Motion,
//! runs its clock only forward and only while it shows, and a voice quickens it.

use super::super::EyeMotion;
use super::{rate, Ember, LOOP, WAKE_S};
use crate::face::{FaceInputs, Phase};
use crate::IRIS;

const HZ: f64 = 60.0;

fn inputs(phase: Phase) -> FaceInputs {
    FaceInputs {
        style: IRIS,
        phase,
        audio_enabled: true,
        ..FaceInputs::default()
    }
}

fn read(u: &crate::Uniforms, key: &str) -> f64 {
    f64::from(u.param(IRIS.param_index(key).expect("a param")))
}

/// Steps `motion` for `seconds` from `from`; the last frame's (fire, clock) and whether it rests.
fn run(motion: &mut EyeMotion, with: &FaceInputs, from: f64, seconds: f64) -> ([f64; 2], bool) {
    let mut out = ([0.0; 2], false);
    for k in 1..=(seconds * HZ) as usize {
        let (u, rest) = motion.step(with, from + k as f64 / HZ, [128.0; 2]);
        out = ([read(&u, "fire"), read(&u, "fire_t")], rest);
    }
    out
}

#[test]
fn the_ember_is_banked_at_idle_and_the_face_rests() {
    let mut motion = EyeMotion::default();
    let ([fire, clock], rest) = run(&mut motion, &inputs(Phase::Idle), 0.0, 2.0);
    assert!(fire == 0.0 && clock == 0.0 && rest);
}

#[test]
fn it_wakes_while_listening_burns_on_and_banks_again_at_idle() {
    let mut motion = EyeMotion::default();
    run(&mut motion, &inputs(Phase::Idle), 0.0, 1.0);
    let ([fire, early], rest) = run(&mut motion, &inputs(Phase::Listening), 1.0, WAKE_S / 2.0);
    assert!(fire > 0.2 && fire < 0.8 && !rest, "waking ({fire})");
    let ([fire, later], rest) = run(&mut motion, &inputs(Phase::Listening), 2.0, 10.0);
    assert!(
        fire == 1.0 && !rest,
        "a listening face in a quiet room is not at rest"
    );
    let drift = (later - early) / 10.0;
    assert!(
        (drift - rate(Phase::Listening)).abs() < 0.05,
        "the clock runs at the listening rate ({drift})"
    );
    let ([fire, held], rest) = run(&mut motion, &inputs(Phase::Idle), 12.0, 3.0);
    assert!(fire == 0.0 && rest, "banked and at rest again");
    let ([_, still], _) = run(&mut motion, &inputs(Phase::Idle), 15.0, 1.0);
    assert!(
        held == still && held >= later,
        "the clock holds while banked and never runs back"
    );
}

#[test]
fn the_mic_off_and_reduce_motion_never_show_it() {
    let mut motion = EyeMotion::default();
    let off = FaceInputs {
        audio_enabled: false,
        ..inputs(Phase::Listening)
    };
    let ([fire, ..], rest) = run(&mut motion, &off, 0.0, 3.0);
    assert!(fire == 0.0 && rest, "the mic off");
    let mut motion = EyeMotion::default();
    for phase in [Phase::Listening, Phase::Thinking, Phase::Speaking] {
        let reduced = FaceInputs {
            reduced_motion: true,
            ..inputs(phase)
        };
        let ([fire, clock], rest) = run(&mut motion, &reduced, 0.0, 1.0);
        assert!(
            fire == 0.0 && clock == 0.0 && rest,
            "Reduce Motion, {}",
            phase.word()
        );
    }
}

#[test]
fn a_voice_draws_the_fire_quicker() {
    let quiet = {
        let mut motion = EyeMotion::default();
        run(&mut motion, &inputs(Phase::Speaking), 0.0, 4.0).0
    };
    let voiced = {
        let mut motion = EyeMotion::default();
        let with = FaceInputs {
            output: 0.8,
            ..inputs(Phase::Speaking)
        };
        run(&mut motion, &with, 0.0, 4.0).0
    };
    assert!(
        voiced[1] > quiet[1] * 1.8,
        "and the clock runs quicker under it ({} against {})",
        voiced[1],
        quiet[1]
    );
}

/// The clock wraps at LOOP (where the fragment's looping noise has gone whole loops), so it stays small enough for an
/// f32 however long a session lasts: an hour of speaking on a full voice wraps it several times and never leaves 0..LOOP.
#[test]
fn the_clock_wraps_and_stays_small() {
    let mut ember = Ember::banked();
    let (mut wraps, mut last, mut at) = (0, 0.0, 0.0);
    for _ in 0..(3600 * 20) {
        at += 0.05;
        ember.step(true, Phase::Speaking, 1.0, 0.05, at);
        let [_, clock] = ember.params(at);
        assert!((0.0..LOOP).contains(&clock), "inside the loop ({clock})");
        if clock < last {
            wraps += 1;
        }
        last = clock;
    }
    assert!(wraps >= 5, "an hour on a full voice wraps it ({wraps})");
}

/// In a quiet room all that moves is the ember, so the face asks for its slow step (a host then draws twelve times a
/// second, not every display frame); a voice, a change of state, rest and Reduce Motion do not.
#[test]
fn a_quiet_listening_face_asks_for_the_embers_slow_step() {
    use crate::OrbFace;
    let res = [128.0; 2];
    let mut face = OrbFace::new(&inputs(Phase::Idle), 0.0);
    let mut now = 0.0;
    let mut run = |face: &mut OrbFace, with: &FaceInputs, seconds: f64| {
        let mut settled = false;
        for _ in 0..(seconds * HZ) as usize {
            now += 1.0 / HZ;
            settled = face.step(with, now, res).settled;
        }
        settled
    };
    assert!(run(&mut face, &inputs(Phase::Idle), 1.0) && face.slow_step().is_none());
    let rested = run(&mut face, &inputs(Phase::Listening), 0.1);
    assert!(
        !rested && face.slow_step().is_none(),
        "the change of state is drawn every frame"
    );
    let rested = run(&mut face, &inputs(Phase::Listening), 3.0);
    assert!(
        !rested && face.slow_step() == Some(super::STEP_S),
        "then the ember alone"
    );
    let voiced = FaceInputs {
        input: 0.6,
        ..inputs(Phase::Listening)
    };
    run(&mut face, &voiced, 0.05);
    assert!(face.slow_step().is_none(), "a voice is drawn every frame");
    let reduced = FaceInputs {
        reduced_motion: true,
        ..inputs(Phase::Listening)
    };
    assert!(run(&mut face, &reduced, 0.1) && face.slow_step().is_none());
    assert!(run(&mut face, &inputs(Phase::Idle), 3.0) && face.slow_step().is_none());
}

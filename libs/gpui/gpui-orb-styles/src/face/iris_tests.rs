//! The Iris's face: the page's poses, the micro-animations' timing, rest and Reduce Motion.

use super::*;
use crate::face::{FaceInputs, OrbFace, Phase};
use crate::IRIS;

const DT: f64 = 1.0 / 60.0;
const RES: [f32; 2] = [260.0, 260.0];

fn inputs(phase: Phase) -> FaceInputs {
    FaceInputs {
        phase,
        style: IRIS,
        ..FaceInputs::default()
    }
}

fn param(u: &Uniforms, key: &str) -> f32 {
    u.param(IRIS.param_index(key).expect(key))
}

#[test]
fn reticle_lap_count_drives_the_flash_on_the_last_result_not_speech() {
    let peak = |calls| {
        let mut i = inputs(Phase::Thinking);
        let mut face = OrbFace::new(&i, 0.);
        run(&mut face, &i, 0, 29);
        i.tools.started = calls;
        i.tools.finished = calls - 1;
        let waiting = run(&mut face, &i, 30, 269);
        assert!(waiting.iter().all(|(u, _)| param(u, "ret_flash") == 0.));
        i.tools.finished = calls;
        let result = run(&mut face, &i, 270, 329);
        let flash = |(u, _): &(Uniforms, bool)| param(u, "ret_flash");
        let peak = result.iter().map(flash).fold(0.0, f32::max);
        assert!(peak > 0.3, "no result lock for {calls} calls: {peak}");
        i.phase = Phase::Speaking;
        assert!(run(&mut face, &i, 330, 370).iter().all(|f| flash(f) == 0.));
        peak
    };
    let (one, two, three) = (peak(1), peak(2), peak(3));
    assert!(one < two && two < three && three <= 1.);
}

#[test]
fn reticle_intermediate_result_moves_the_brackets_without_a_lock_flash() {
    let mut i = inputs(Phase::Thinking);
    i.tools.started = 3;
    let mut face = OrbFace::new(&i, 0.);
    run(&mut face, &i, 0, 59);
    i.tools.finished = 1;
    let result = run(&mut face, &i, 60, 90);
    assert!(result.iter().all(|(u, _)| param(u, "ret_flash") == 0.));
    let distance = |k: usize| param(&result[k].0, "ret_pull");
    assert!(
        distance(12) > distance(6) && distance(6) > 0.,
        "the bracket did not move"
    );
    assert_eq!(distance(30), 0.);
}

#[test]
fn reticle_one_bounded_lap_per_call_even_when_starts_coalesce() {
    let mut i = inputs(Phase::Thinking);
    i.tools.started = 2;
    let mut face = OrbFace::new(&i, 0.);
    let frames = run(&mut face, &i, 0, 300);
    let distance: f32 = frames
        .windows(2)
        .map(|pair| {
            let step =
                (param(&pair[1].0, "ret_head") - param(&pair[0].0, "ret_head")).rem_euclid(60.);
            assert!(step <= 1.001, "jumped {step}");
            step
        })
        .sum();
    assert!(
        (distance - 120.).abs() < 0.02,
        "two laps covered {distance} fibres"
    );
    i.reduced_motion = true;
    i.tools.finished = 2;
    for (u, still) in run(&mut face, &i, 301, 307) {
        assert!(still && param(&u, "ret_flash") == 0. && param(&u, "ret_search") == 0.);
    }
}

#[cfg(all(feature = "wgpu", feature = "stills"))]
#[test]
fn reticle_tools_reach_the_native_small_lens() {
    use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
    let gpu = crate::alive_tests::gpu();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, IRIS);
    for side in [64, 128, 520] {
        let pixels = |calls| {
            let mut i = inputs(Phase::Thinking);
            i.tools.started = calls;
            let mut face = OrbFace::new(&i, 0.);
            let mut last = Uniforms::default();
            for k in 0..=45 {
                last = face.step(&i, f64::from(k) * DT, [side as f32; 2]).uniforms;
            }
            picture(&gpu.device, &gpu.queue, &renderer, &last, (side, side))
        };
        let changed = pixels(0)
            .into_iter()
            .zip(pixels(1))
            .filter(|(a, b)| a.abs_diff(*b) > 24)
            .count();
        assert!(
            changed > (side * side / 200) as usize,
            "{side}px: {changed} changed channels"
        );
    }
}

/// Steps `face` at 60 Hz from frame `from` through frame `to` (inclusive) under `inputs`, returning every frame.
fn run(face: &mut OrbFace, inputs: &FaceInputs, from: usize, to: usize) -> Vec<(Uniforms, bool)> {
    (from..=to)
        .map(|k| {
            let out = face.step(inputs, k as f64 * DT, RES);
            (out.uniforms, out.settled)
        })
        .collect()
}

#[test]
fn every_segment_is_a_micro_animation() {
    for m in MOVES {
        assert!(!m.segments.is_empty(), "{}", m.name);
        for (seconds, easing) in m.segments {
            assert!(
                (0.12..=0.40).contains(seconds),
                "{}: a {seconds} s segment",
                m.name
            );
            assert!(!easing.is_empty(), "{}: a named easing", m.name);
        }
        assert!(!m.element.is_empty() && !m.why.is_empty() && !m.trigger.is_empty());
    }
}

#[test]
fn a_fresh_idle_iris_rests_at_once_and_stays() {
    let idle = inputs(Phase::Idle);
    let mut face = OrbFace::new(&idle, 0.0);
    let frames = run(&mut face, &idle, 1, 3);
    assert!(frames[1].1, "rests by its second frame");
    let later = face.step(&idle, 30.0, RES);
    assert!(later.settled);
    assert_eq!(frames[1].0, later.uniforms, "nothing moves at rest");
    assert!((param(&later.uniforms, "open") - 0.5).abs() < 1e-6);
}

/// Listening dilation: entering listening (no level yet) the pupil opens past its pose, then settles on it.
#[test]
fn listening_dilates_past_its_pose_then_settles() {
    let idle = inputs(Phase::Idle);
    let mut face = OrbFace::new(&idle, 0.0);
    run(&mut face, &idle, 1, 10);
    let listening = inputs(Phase::Listening);
    let frames = run(&mut face, &listening, 11, 200);
    let peak = frames
        .iter()
        .take(30)
        .map(|(u, _)| param(u, "open"))
        .fold(0.0f32, f32::max);
    assert!(peak > 0.56 + 0.03, "the perk opens past the pose: {peak}");
    let (last, rested) = frames.last().expect("frames");
    // The pupil settles on its pose, but a listening face is no longer at rest: the ember burns (face/iris_ember.rs).
    assert!(!*rested, "the ember keeps a listening face live");
    assert!((param(last, "open") - 0.56).abs() < 0.003);
    assert_eq!(
        (param(last, "look_x"), param(last, "look_y")),
        (0.0, 0.0),
        "listening looks straight out, exactly centred"
    );
}

/// The idle breath: back at idle from speaking, the pupil breathes out once (opens past its pose) and rests.
#[test]
fn idle_breathes_out_once_then_rests() {
    let speaking = FaceInputs {
        output: 0.5,
        ..inputs(Phase::Speaking)
    };
    let mut face = OrbFace::new(&speaking, 0.0);
    run(&mut face, &speaking, 1, 120);
    let idle = inputs(Phase::Idle);
    let frames = run(&mut face, &idle, 121, 600);
    let rested = frames.iter().position(|(_, r)| *r).expect("rests") + 121;
    assert!(
        rested < 121 + 180,
        "rested {} frames after speaking",
        rested - 121
    );
    // The breath: after the pose's own ease has nearly landed, the opening still rises past 0.5 once.
    let opens: Vec<f32> = frames.iter().map(|(u, _)| param(u, "open")).collect();
    let crossing = opens
        .iter()
        .position(|o| *o < 0.52)
        .expect("the pose eases down");
    assert!(
        opens[crossing..].iter().any(|o| *o > 0.5),
        "the out-breath lifts the pupil past its rest"
    );
    assert!(frames[rested - 121..]
        .iter()
        .all(|(u, _)| (param(u, "open") - 0.5).abs() < 1e-6));
}

/// No whole-surface pulse, a reticle acquiring a target. Thinking searches: the arcs fade in by 240 ms and move on
/// every frame, surging and easing (the beats held still a third of the time, the "second hand on a watch" of 14:23);
/// thinking never rests; leaving it, the search goes and the face rests. The core's glow holds still while thinking (no
/// breath).
#[test]
fn thinking_searches_without_a_hold_and_the_search_ends_with_it() {
    let thinking = inputs(Phase::Thinking);
    let idle = inputs(Phase::Idle);
    let mut face = OrbFace::new(&idle, 0.0);
    run(&mut face, &idle, 1, 5);
    let frames = run(&mut face, &thinking, 6, 300);
    assert!(frames.iter().all(|(_, r)| !r), "thinking never rests");
    assert!(param(&frames[16].0, "ret_search") > 0.999, "in by 240 ms");
    let angle: Vec<f32> = frames.iter().map(|(u, _)| param(u, "ret_angle")).collect();
    // The arcs move on every frame once the search shows (no hold, then a step).
    let held = angle[1..]
        .windows(2)
        .filter(|w| (w[1] - w[0]).abs() <= 1e-5)
        .count();
    assert_eq!(held, 0, "the arcs held still on {held} frames");
    let glows: Vec<f32> = frames[60..].iter().map(|(u, _)| param(u, "glow")).collect();
    let spread = glows.iter().copied().fold(f32::MIN, f32::max)
        - glows.iter().copied().fold(f32::MAX, f32::min);
    assert!(
        spread < 1e-3,
        "the core does not pulse while thinking: {spread}"
    );
    let rotation = param(&frames[290].0, "rotation") - param(&frames[100].0, "rotation");
    assert!(rotation.abs() > 0.5, "the blades turn while thinking");
    let after = run(&mut face, &idle, 301, 900);
    assert!(param(&after[20].0, "ret_search") < 1e-6, "out by 240 ms");
    assert!(after.iter().any(|(_, r)| *r), "rests after thinking");
}

/// Listening tightens on the speaker (a ring closes in on entering, and at each onset of the level); speaking locks on
/// with a snap past the mark and back; stopping, the lock lets go and the face rests.
#[test]
fn listening_tightens_and_speaking_locks() {
    let idle = inputs(Phase::Idle);
    let mut face = OrbFace::new(&idle, 0.0);
    run(&mut face, &idle, 1, 5);
    let mut rings = 0;
    let mut was = 0.0f32;
    for k in 6..=186 {
        let t = k as f64 * DT;
        let level = if (t * 4.0).fract() < 0.5 { 0.7 } else { 0.05 };
        let s = FaceInputs {
            input: level,
            ..inputs(Phase::Listening)
        };
        let amt = param(&face.step(&s, t, RES).uniforms, "ret_ring_amt");
        if amt > 0.0 && was == 0.0 {
            rings += 1;
        }
        was = amt;
    }
    assert!(rings >= 6, "a ring per onset: {rings}");
    let speaking = run(&mut face, &inputs(Phase::Speaking), 187, 240);
    let peak = speaking
        .iter()
        .take(12)
        .map(|(u, _)| param(u, "ret_lock"))
        .fold(0.0f32, f32::max);
    assert!(peak > 1.02, "the lock snaps past the mark: {peak}");
    assert!((param(&speaking.last().expect("frames").0, "ret_lock") - 1.0).abs() < 1e-4);
    let after = run(&mut face, &idle, 241, 600);
    assert_eq!(param(&after.last().expect("frames").0, "ret_lock"), 0.0);
    assert!(after.last().expect("frames").1, "rests");
}

/// The speaking pulse follows the output level's onsets: a syllable lights it, a held level lets it go.
#[test]
fn the_speaking_pulse_follows_syllable_onsets() {
    let mut face = OrbFace::new(&inputs(Phase::Speaking), 0.0);
    let mut pulses = Vec::new();
    for k in 1..=240 {
        let t = k as f64 * DT;
        // A syllable every 250 ms for two seconds, then a held level.
        let level = if t < 2.0 {
            (0.5 - 0.5 * (t * std::f64::consts::TAU * 4.0).cos()) * 0.8
        } else {
            0.4
        };
        let s = FaceInputs {
            output: level,
            ..inputs(Phase::Speaking)
        };
        pulses.push(param(&face.step(&s, t, RES).uniforms, "pulse"));
    }
    let syllables = pulses[30..120].iter().copied().fold(0.0f32, f32::max);
    assert!(syllables > 0.3, "onsets light the rim: {syllables}");
    assert!(
        pulses[239] < 0.01,
        "a held level lets it go: {}",
        pulses[239]
    );
}

/// The mic-off fade: 300 ms on easeInOutCubic to the shared grey, half way at 150 ms.
#[test]
fn the_mic_off_fade_lands_in_300_ms_on_the_shared_grey() {
    let idle = inputs(Phase::Idle);
    let off = FaceInputs {
        audio_enabled: false,
        ..idle
    };
    let mut face = OrbFace::new(&idle, 0.0);
    run(&mut face, &idle, 1, 5);
    let frames = run(&mut face, &off, 6, 120);
    let grey = |k: usize| param(&frames[k - 6].0, "grey");
    assert!(
        (grey(6 + 9) - 0.5).abs() < 0.08,
        "half way at 150 ms: {}",
        grey(15)
    );
    assert!((grey(6 + 18) - 1.0).abs() < 1e-6, "there at 300 ms");
    let u = &frames.last().expect("frames").0;
    let ink = hex_rgb("#e8c48c").expect("ink");
    let m = muted(ink);
    assert!((0..3).all(|i| (u.color(0)[i] - m[i]).abs() < 1e-5));
    assert!(frames.last().expect("frames").1, "rests muted");
}

/// The wake reflex: held wide while the shutter opens, then constricting past the pose and settling on it.
#[test]
fn the_wake_reflex_holds_wide_then_constricts_and_settles() {
    let idle = inputs(Phase::Idle);
    let mut face = OrbFace::new(&idle, 0.0);
    run(&mut face, &idle, 1, 5);
    face.wake(6.0 * DT, 0.5);
    let frames = run(&mut face, &idle, 6, 200);
    let open = |k: usize| param(&frames[k - 6].0, "open");
    assert!(open(20) > 0.95, "held wide: {}", open(20));
    // The hold ends at frame 36; the constriction peaks 180 ms later.
    let low = (36..=60).map(open).fold(1.0f32, f32::min);
    assert!(low < 0.5 - 0.05, "constricts past the pose: {low}");
    assert!((open(36 + 25) - 0.5).abs() < 1e-3, "settled by 400 ms");
    assert!(frames[60 - 6].1, "rests after the reflex");
}

/// Under Reduce Motion every move lands at once: a phase change rests on its first frame, a wake does nothing.
#[test]
fn reduce_motion_lands_every_move_at_once() {
    let reduced = |phase| FaceInputs {
        reduced_motion: true,
        input: 0.6,
        output: 0.7,
        ..inputs(phase)
    };
    let mut face = OrbFace::new(&reduced(Phase::Idle), 0.0);
    face.step(&reduced(Phase::Idle), DT, RES);
    for (k, phase) in Phase::ALL.into_iter().enumerate() {
        face.wake(k as f64, 0.3);
        let out = face.step(&reduced(phase), 1.0 + k as f64, RES);
        assert!(out.settled, "{phase:?}");
        assert_eq!(param(&out.uniforms, "sweep_amt"), 0.0);
        assert_eq!(param(&out.uniforms, "pulse"), 0.0);
        assert_eq!(param(&out.uniforms, "ret_search"), 0.0);
        assert_eq!(param(&out.uniforms, "ret_ring_amt"), 0.0);
        let p = pose(phase, true, true);
        assert!((param(&out.uniforms, "open") - p.open as f32).abs() < 1e-6);
    }
}

/// A change of phase sends one glint across the bezel: there at 300 ms, gone by 600 ms.
#[test]
fn a_change_of_phase_sweeps_the_bezel_once() {
    let idle = inputs(Phase::Idle);
    let mut face = OrbFace::new(&idle, 0.0);
    run(&mut face, &idle, 1, 5);
    let frames = run(&mut face, &inputs(Phase::Speaking), 6, 60);
    assert!(param(&frames[18].0, "sweep_amt") > 0.9);
    assert_eq!(param(&frames[54].0, "sweep_amt"), 0.0);
}

/// The thinking pupil looked "not perfectly centered". Now it is exactly centred unless it means it: thinking
/// wanders between fixations far enough apart to read (held, with a small drift), and leaving thinking the eye returns
/// to exactly the centre.
#[test]
fn thinking_wanders_deliberately_and_the_eye_recentres() {
    let idle = inputs(Phase::Idle);
    let mut face = OrbFace::new(&idle, 0.0);
    run(&mut face, &idle, 1, 5);
    let frames = run(&mut face, &inputs(Phase::Thinking), 6, 6 + 240);
    let at = |k: usize| {
        let u = &frames[k - 6].0;
        (param(u, "look_x"), param(u, "look_y"))
    };
    // A hold: inside one fixation the eye drifts a little (alive) but stays put.
    let (a, b) = (at(6 + 30), at(6 + 50));
    let hold = ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt();
    assert!(
        hold > 0.01 && hold < 0.8,
        "a held fixation drifts a little: {hold}"
    );
    // Far from the centre during a hold, and a saccade moves it far.
    assert!(
        (a.0.powi(2) + a.1.powi(2)).sqrt() > 2.5,
        "an intentional offset: {a:?}"
    );
    let c = at(6 + 30 + 58);
    assert!(
        ((a.0 - c.0).powi(2) + (a.1 - c.1).powi(2)).sqrt() > 3.0,
        "the next fixation: {c:?}"
    );
    let back = run(&mut face, &idle, 247, 600);
    let (u, rested) = back.last().expect("frames");
    assert!(*rested);
    assert_eq!((param(u, "look_x"), param(u, "look_y")), (0.0, 0.0));
}

/// The splines' target lock runs on the search's clock: the head glides on while the face thinks and its tail grows as
/// the laps tighten; going to speak, the search hands off to the lock with one flash; at rest nothing is lit, and under
/// Reduce Motion nothing searches.
#[test]
fn the_target_lock_runs_only_while_thinking_and_flashes_into_the_lock() {
    let idle = inputs(Phase::Idle);
    let mut face = OrbFace::new(&idle, 0.0);
    run(&mut face, &idle, 1, 5);
    let frames = run(&mut face, &inputs(Phase::Thinking), 6, 6 + 180);
    let head = |k: usize| param(&frames[k].0, "ret_head");
    let travelled = (1..=180)
        .map(|k| (head(k) - head(k - 1)).rem_euclid(60.0))
        .sum::<f32>();
    let expected = reticle::head(181.0 * DT) - reticle::head(DT);
    assert!(
        (f64::from(travelled) - expected).abs() < 0.5,
        "three seconds of laps: {travelled} fibres, {expected} expected"
    );
    assert!(param(&frames[180].0, "ret_tail") > param(&frames[10].0, "ret_tail") + 2.0);
    assert_eq!(
        param(&frames[180].0, "ret_flash"),
        0.0,
        "no flash while it searches"
    );
    let speaking = run(&mut face, &inputs(Phase::Speaking), 187, 187 + 40);
    let flash: Vec<f32> = speaking
        .iter()
        .map(|(u, _)| param(u, "ret_flash"))
        .collect();
    let peak = flash.iter().copied().fold(0.0f32, f32::max);
    assert!(peak > 0.95, "one flash as the lock takes over: {peak}");
    assert_eq!(flash[30], 0.0, "and gone within 500 ms");
    assert!(
        param(&speaking[30].0, "ret_lock") > 0.99,
        "the lock holds after it"
    );
    let after = run(&mut face, &idle, 228, 600);
    let (u, rested) = after.last().expect("frames");
    assert!(*rested);
    assert_eq!(param(u, "ret_search"), 0.0, "nothing lit at rest");
    let reduced = FaceInputs {
        reduced_motion: true,
        ..inputs(Phase::Thinking)
    };
    let u = OrbFace::new(&reduced, 0.0)
        .step(&reduced, 0.0, RES)
        .uniforms;
    assert_eq!(
        (param(&u, "ret_search"), param(&u, "ret_flash")),
        (0.0, 0.0),
        "Reduce Motion: no search, no flash"
    );
}

//! The stepped idle clock. A face at rest asks for at most [`FRAMES_PER_MINUTE`] frames a minute, holds bit-identical
//! between steps, breathes (its picture changes from step to step) and rests exactly as before when the host has it
//! off, under Reduce Motion, with the mic off and for a style that does not declare a breath.

use super::*;
use crate::{FaceInputs, OrbFace, Phase};

const RES: [f32; 2] = [296.0, 296.0];

fn style(id: &str) -> &'static OrbStyle {
    crate::faces::find(id)
        .map(|f| f.style)
        .or_else(|| crate::find(id))
        .unwrap_or_else(|| panic!("{id}"))
}

fn idle(id: &str) -> FaceInputs {
    FaceInputs {
        style: style(id),
        phase: Phase::Idle,
        audio_enabled: true,
        ..FaceInputs::default()
    }
}

/// A host that draws only when asked: a frame every 60th of a second while the face moves, then only at the face's
/// own next step. Returns the times it drew at, over `seconds`.
fn host_frames(
    face: &mut OrbFace,
    inputs: &FaceInputs,
    seconds: f64,
) -> Vec<(f64, crate::Uniforms)> {
    let mut drawn = Vec::new();
    let mut now = 0.0;
    while now < seconds {
        let out = face.step(inputs, now, RES);
        drawn.push((now, out.uniforms));
        now = if out.settled {
            match face.next_step() {
                Some(at) => {
                    assert!(
                        at > now,
                        "the next step is ahead of the frame ({at} after {now})"
                    );
                    at
                }
                None => break,
            }
        } else {
            now + 1.0 / 60.0
        };
    }
    drawn
}

/// The ASCII fox and two dotted looks, the faces this test breathes.
const BREATHERS: [&str; 3] = ["cast/ascii", "orbits", "web"];

#[test]
fn the_clock_is_stepped_and_starts_at_the_bottom_of_a_breath() {
    assert_eq!(FRAMES_PER_MINUTE, (60.0 / STEP_S) as u32);
    let first = at(0.0);
    assert_eq!(
        (first.breath, first.peek),
        (0.0, 0.0),
        "the rest's first frame is the old still"
    );
    assert_eq!(first.next, STEP_S);
    // Bit-identical inside a step, whatever the moment in it.
    for k in 0..40u32 {
        let start = f64::from(k) * STEP_S;
        let beat = at(start);
        for frac in [0.0, 0.1, 0.37, 0.5, 0.99] {
            let inside = at(start + frac * STEP_S);
            assert_eq!(
                inside.breath.to_bits(),
                beat.breath.to_bits(),
                "step {k} at {frac}"
            );
            assert_eq!(
                inside.peek.to_bits(),
                beat.peek.to_bits(),
                "step {k} at {frac}"
            );
            assert!(
                (inside.next - (start + STEP_S)).abs() < 1e-9,
                "step {k} at {frac}"
            );
        }
        // A timer a hair early still counts as the step it asked for.
        assert!(
            (at(start - 1e-9).next - (start + STEP_S)).abs() < 1e-9,
            "step {k} a hair early"
        );
    }
    // It breathes: the swell climbs to the top of a breath and comes back.
    let swell: Vec<f32> = (0..STEPS_PER_BREATH)
        .map(|k| at(k as f64 * STEP_S).breath)
        .collect();
    assert!(swell.iter().any(|b| *b > 0.95), "{swell:?}");
    assert!(swell.iter().all(|b| (0.0..=1.0).contains(b)), "{swell:?}");
    assert_eq!(
        at(STEPS_PER_BREATH as f64 * STEP_S).breath,
        0.0,
        "a breath repeats"
    );
    // And it peeks now and then, one step at a time, never in the first breath.
    let peeks: Vec<u64> = (0..STEPS_PER_BREATH * 12)
        .filter(|k| at(*k as f64 * STEP_S).peek > 0.5)
        .collect();
    assert!(peeks.len() >= 2, "{peeks:?}");
    assert!(peeks.iter().all(|k| *k >= STEPS_PER_BREATH), "{peeks:?}");
    assert!(
        peeks.windows(2).all(|p| p[1] > p[0] + 1),
        "one step each: {peeks:?}"
    );
}

#[test]
fn a_breathing_face_at_rest_asks_for_at_most_60_frames_a_minute_and_holds_between_steps() {
    for id in BREATHERS {
        let s = style(id);
        assert!(s.param_index(BREATH).is_some(), "{id} declares a breath");
        let inputs = idle(id);
        let mut face = OrbFace::new(&inputs, 0.0);
        face.set_breathing(true);
        // Settle first (the face's own rest: under 3 s), then a minute of rest.
        let drawn = host_frames(&mut face, &inputs, 63.0);
        let rested_from = drawn
            .iter()
            .position(|(t, _)| *t >= 3.0)
            .unwrap_or_else(|| panic!("{id} never rested"));
        let minute: Vec<&(f64, crate::Uniforms)> = drawn[rested_from..]
            .iter()
            .filter(|(t, _)| *t < 63.0)
            .collect();
        assert!(
            minute.len() <= FRAMES_PER_MINUTE as usize,
            "{id}: {} frames in a minute at rest",
            minute.len()
        );
        assert!(
            minute.len() >= 50,
            "{id}: it breathes on its step ({} frames)",
            minute.len()
        );
        let distinct = {
            let mut seen: Vec<crate::Uniforms> = Vec::new();
            for (_, u) in &minute {
                if !seen.contains(u) {
                    seen.push(*u);
                }
            }
            seen.len()
        };
        assert!(
            distinct >= 4,
            "{id}: its picture changes from step to step ({distinct})"
        );
        // Between two steps, a frame forced by the host (a resize, a wake) is the step's picture, bit for bit.
        let (t, u) = minute[minute.len() / 2];
        let forced = face.step(&inputs, t + 0.2 * STEP_S, RES);
        assert!(forced.settled, "{id} is still at rest");
        let _ = u;
    }
}

#[test]
fn a_forced_frame_between_steps_is_the_steps_picture() {
    let inputs = idle("cast/ascii");
    let mut face = OrbFace::new(&inputs, 0.0);
    face.set_breathing(true);
    let drawn = host_frames(&mut face, &inputs, 20.0);
    let (t, u) = *drawn.last().expect("frames");
    let mut again = OrbFace::new(&inputs, 0.0);
    again.set_breathing(true);
    let _ = host_frames(&mut again, &inputs, 20.0);
    for frac in [0.05, 0.3, 0.6, 0.95] {
        let between = again.step(&inputs, t + frac * STEP_S, RES);
        assert_eq!(between.uniforms, u, "{frac} of a step after the last one");
    }
}

#[test]
fn off_under_reduce_motion_with_the_mic_off_or_without_a_breath_it_rests_as_before() {
    let cases: [(&str, bool, bool, bool); 5] = [
        // (style, breathing on, reduce motion, mic on)
        ("cast/ascii", false, false, true),
        ("cast/ascii", true, true, true),
        ("cast/ascii", true, false, false),
        // Every face breathes now; Iris (an orb style) declares no breath.
        ("iris", true, false, true),
        ("cast/seal", false, false, true),
    ];
    for (id, on, reduced, mic) in cases {
        let inputs = FaceInputs {
            reduced_motion: reduced,
            audio_enabled: mic,
            ..idle(id)
        };
        let mut face = OrbFace::new(&inputs, 0.0);
        face.set_breathing(on);
        let mut plain = OrbFace::new(&inputs, 0.0);
        let drawn = host_frames(&mut face, &inputs, 30.0);
        assert!(
            drawn.last().is_some_and(|(t, _)| *t < 5.0),
            "{id} (on {on}, reduced {reduced}, mic {mic}) rests and asks for nothing"
        );
        assert_eq!(face.next_step(), None);
        for (t, u) in &drawn {
            assert_eq!(
                &plain.step(&inputs, *t, RES).uniforms,
                u,
                "{id} at {t}: the same frames as before"
            );
        }
    }
}

#[test]
fn a_moving_face_has_no_idle_step() {
    let inputs = FaceInputs {
        phase: Phase::Listening,
        ..idle("cast/ascii")
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    face.set_breathing(true);
    for k in 0..120 {
        let out = face.step(&inputs, f64::from(k) / 60.0, RES);
        assert!(!out.settled);
        assert_eq!(face.next_step(), None);
    }
    // Back to idle: once it rests again it breathes from the bottom of a breath.
    let rest = idle("cast/ascii");
    let mut now = 2.0;
    let mut out = face.step(&rest, now, RES);
    while !out.settled {
        now += 1.0 / 60.0;
        out = face.step(&rest, now, RES);
        assert!(now < 12.0, "it comes to rest");
    }
    let breath = style("cast/ascii").param_index(BREATH).expect("breath");
    assert_eq!(out.uniforms.param(breath), 0.0);
    assert_eq!(face.next_step(), Some(now + STEP_S));
}

/// A peek is drawn only while the face sleeps at rest. The step that peeks, then a wake (the wake word, the
/// state leaves Idle): the very next frame draws `peek` 0 and `breath` the driver's own 0.
#[test]
fn a_peek_followed_by_a_wake_draws_no_peek_on_the_next_frame() {
    let ascii = style("cast/ascii");
    let (peek, breath) = (
        ascii.param_index(PEEK).expect("peek"),
        ascii.param_index(BREATH).expect("breath"),
    );
    let inputs = idle("cast/ascii");
    let mut face = OrbFace::new(&inputs, 0.0);
    face.set_breathing(true);
    let drawn = host_frames(&mut face, &inputs, 60.0);
    let (at, _) = *drawn
        .iter()
        .find(|(_, u)| u.param(peek) > 0.5)
        .expect("a peek within a minute");
    let woken = FaceInputs {
        phase: Phase::Armed,
        ..inputs
    };
    let next = face.step(&woken, at + 1.0 / 60.0, RES);
    assert_eq!(next.uniforms.param(peek), 0.0, "no peek once awake");
    assert_eq!(next.uniforms.param(breath), 0.0, "no breath once awake");
    assert_eq!(face.next_step(), None);
}

/// The swell moves by at most half its range from one step to the next (a breath, never a flash).
#[test]
fn the_swell_moves_by_at_most_half_its_range_a_step() {
    for k in 0..STEPS_PER_BREATH * 3 {
        let (a, b) = (at(k as f64 * STEP_S), at((k + 1) as f64 * STEP_S));
        assert!(
            (b.breath - a.breath).abs() <= 0.5 + 1e-6,
            "step {k}: {} to {}",
            a.breath,
            b.breath
        );
    }
}

/// The four faces that would otherwise be still: the Scanner (its parked glow lifts), the Bar (its LEDs light outward
/// from the pilot and fall back), Line (its tonearm settles, on `settle`: its own `breath` is a rate) and Bloom (its
/// bud swells).
const FACE_BREATHERS: [&str; 4] = [
    "scanner/scanner",
    "scanner/led",
    "phonogram/line",
    "phonogram/bloom",
];

/// The index of the param the face's breath pins: `breath` when it is plain, else `settle`.
fn pinned(s: &OrbStyle) -> usize {
    s.param_index(BREATH)
        .filter(|i| !s.params[*i].integrate)
        .or_else(|| s.param_index(SETTLE))
        .unwrap_or_else(|| panic!("{} pins no breath", s.id))
}

#[test]
fn scanner_bar_line_and_bloom_breathe_at_rest_and_move_nothing_else() {
    for id in FACE_BREATHERS {
        let s = style(id);
        assert!(breathes(s), "{id} declares a breath");
        let index = pinned(s);
        let inputs = idle(id);
        let mut face = OrbFace::new(&inputs, 0.0);
        face.set_breathing(true);
        let drawn = host_frames(&mut face, &inputs, 63.0);
        let minute: Vec<&(f64, crate::Uniforms)> = drawn
            .iter()
            .filter(|(t, _)| (3.0..63.0).contains(t))
            .collect();
        assert!(
            (50..=FRAMES_PER_MINUTE as usize).contains(&minute.len()),
            "{id}: {} frames in a minute at rest",
            minute.len()
        );
        let swells: Vec<u32> = {
            let mut seen: Vec<u32> = minute
                .iter()
                .map(|(_, u)| u.param(index).to_bits())
                .collect();
            seen.sort_unstable();
            seen.dedup();
            seen
        };
        assert!(swells.len() >= 3, "{id}: its swell moves ({swells:?})");
        // The breath moves its own param and nothing else: the same frames as a face that does not breathe, but for
        // that one value (Line's own `breath`, its tonearm ring's rate clock, included).
        let mut plain = OrbFace::new(&inputs, 0.0);
        for (t, u) in &drawn {
            let mut without = *u;
            without.set_param(index, 0.0);
            assert_eq!(
                plain.step(&inputs, *t, RES).uniforms,
                without,
                "{id} at {t}: only the breath moves"
            );
        }
    }
    // Line's own `breath` stays its rate: the stepped clock pins `settle`.
    let line = style("phonogram/line");
    let own = line.param_index(BREATH).expect("Line's rate");
    assert!(line.params[own].integrate, "Line's breath is a rate");
    assert_eq!(pinned(line), line.param_index(SETTLE).expect("settle"));
}

#[test]
fn every_face_of_the_library_breathes_at_rest() {
    for face in crate::faces::FACES {
        assert!(breathes(face.style), "{} breathes at rest", face.style.id);
    }
    assert!(!breathes(style("iris")), "an orb style without a breath");
}

/// The breath dozes. Awake for [`DOZE_AFTER_S`] (a step of [`STEP_S`]), then a step of [`DOZE_STEP_S`], the doze
/// starting at the bottom of a breath so the swell never jumps; bit-identical inside a dozing step too.
#[test]
fn the_breath_dozes_after_a_few_minutes_at_rest() {
    assert!((120.0..=600.0).contains(&DOZE_AFTER_S), "a few minutes");
    const {
        assert!(
            DOZE_STEP_S >= 3.0 * STEP_S,
            "the doze costs at most a third"
        )
    };
    assert_eq!(DOZE_FRAMES_PER_MINUTE, (60.0 / DOZE_STEP_S) as u32);
    let per_breath = STEP_S * STEPS_PER_BREATH as f64;
    assert_eq!(
        (DOZE_AFTER_S / per_breath).fract(),
        0.0,
        "a whole number of breaths"
    );
    // Awake up to the doze.
    let last = at(DOZE_AFTER_S - 0.5 * STEP_S);
    assert!((last.next - DOZE_AFTER_S).abs() < 1e-9, "{}", last.next);
    // The doze's first step is the bottom of a breath.
    let first = at(DOZE_AFTER_S);
    assert_eq!(first.breath, 0.0);
    assert!(
        (first.next - (DOZE_AFTER_S + DOZE_STEP_S)).abs() < 1e-9,
        "{}",
        first.next
    );
    for k in 0..60u32 {
        let start = DOZE_AFTER_S + f64::from(k) * DOZE_STEP_S;
        let beat = at(start);
        for frac in [0.0, 0.1, 0.5, 0.99] {
            let inside = at(start + frac * DOZE_STEP_S);
            assert_eq!(
                inside.breath.to_bits(),
                beat.breath.to_bits(),
                "doze step {k} at {frac}"
            );
            assert_eq!(
                inside.peek.to_bits(),
                beat.peek.to_bits(),
                "doze step {k} at {frac}"
            );
            assert!(
                (inside.next - (start + DOZE_STEP_S)).abs() < 1e-9,
                "doze step {k} at {frac}"
            );
        }
        assert!(
            (at(start - 1e-9).next - (start + DOZE_STEP_S)).abs() < 1e-9,
            "doze step {k} a hair early"
        );
        // Still a breath, never a flash.
        let following = at(start + DOZE_STEP_S);
        assert!(
            (following.breath - beat.breath).abs() <= 0.5 + 1e-6,
            "doze step {k}"
        );
    }
    let swell: Vec<f32> = (0..STEPS_PER_BREATH)
        .map(|k| at(DOZE_AFTER_S + k as f64 * DOZE_STEP_S).breath)
        .collect();
    assert!(
        swell.iter().any(|b| *b > 0.95),
        "a dozing breath still reaches its top: {swell:?}"
    );
}

/// A face left alone asks for the clock's frames in its first minute at rest and a quarter of them once it dozes.
#[test]
fn a_face_left_alone_asks_for_a_quarter_of_the_frames_once_it_dozes() {
    for id in ["cast/ascii", "scanner/led"] {
        let inputs = idle(id);
        let mut face = OrbFace::new(&inputs, 0.0);
        face.set_breathing(true);
        let drawn = host_frames(&mut face, &inputs, 11.0 * 60.0);
        let in_minute = |from: f64| {
            drawn
                .iter()
                .filter(|(t, _)| (from..from + 60.0).contains(t))
                .count()
        };
        let first = in_minute(3.0);
        let tenth = in_minute(9.0 * 60.0);
        assert!(
            (50..=FRAMES_PER_MINUTE as usize).contains(&first),
            "{id}: {first} frames in the first minute"
        );
        assert!(
            (12..=DOZE_FRAMES_PER_MINUTE as usize).contains(&tenth),
            "{id}: {tenth} frames in the tenth minute (dozing)"
        );
    }
}

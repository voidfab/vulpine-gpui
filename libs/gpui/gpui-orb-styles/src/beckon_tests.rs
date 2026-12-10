use super::*;
use crate::{face::OrbFace, FaceInputs, Uniforms, STYLES};

const DT: f64 = 1.0 / 60.0;
const RES: [f32; 2] = [96.0, 96.0];

fn frames(
    face: &mut OrbFace,
    inputs: &FaceInputs,
    from: f64,
    seconds: f64,
) -> Vec<(bool, Uniforms)> {
    let n = (seconds / DT).round() as usize;
    (0..n)
        .map(|k| {
            let out = face.step(inputs, from + k as f64 * DT, RES);
            (out.settled, out.uniforms)
        })
        .collect()
}

/// The cue is two nods: two peaks at least a third of a second apart (three flashes a second at most), the second
/// lower, and it is over before two seconds.
#[test]
fn the_cue_is_two_nods_and_ends_by_itself() {
    let levels: Vec<f64> = (0..(MAX * 600.0) as usize)
        .map(|k| at(k as f64 / 600.0, false).map_or(-1.0, |c| c.level))
        .collect();
    let peaks: Vec<usize> = (1..levels.len() - 1)
        .filter(|&k| levels[k] > 0.3 && levels[k] >= levels[k - 1] && levels[k] > levels[k + 1])
        .collect();
    assert_eq!(peaks.len(), 2, "two nods, not {peaks:?}");
    let gap = (peaks[1] - peaks[0]) as f64 / 600.0;
    assert!(
        gap >= 1.0 / 3.0,
        "a nod every {gap} s flashes past three a second"
    );
    assert!(
        levels[peaks[1]] < levels[peaks[0]],
        "the second nod is lower"
    );
    assert!(at(HOLD, false).is_none(), "the cue ends by itself");
    const { assert!(HOLD < 2.0, "a cue is short") };
    assert!(at(-0.1, false).is_none() && at(f64::NAN, false).is_none());
}

/// Reduce Motion keeps the cue and drops the motion: no level at any time, held a little longer, then gone.
#[test]
fn under_reduce_motion_the_cue_holds_still() {
    for k in 0..(STILL_HOLD * 60.0) as usize - 1 {
        let cue = at(k as f64 / 60.0, true).expect("held");
        assert_eq!(cue.level, 0.0, "no motion under Reduce Motion");
    }
    assert!(at(STILL_HOLD, true).is_none());
}

/// A face at idle, mic on, answers a new count with a cue; a count it already had is no ask; the mic off and every
/// other phase drop the ask.
#[test]
fn only_a_resting_awake_face_answers_a_new_count() {
    let mut b = Beckon::new(3);
    assert!(
        b.step(3, Phase::Idle, true, false, 0.0).is_none(),
        "the count it started on"
    );
    assert!(b.step(4, Phase::Idle, true, false, 1.0).is_some());
    assert!(
        b.step(4, Phase::Idle, true, false, 1.1).is_some(),
        "the same count goes on"
    );
    assert!(
        b.step(4, Phase::Idle, true, false, 1.0 + HOLD + 0.1)
            .is_none(),
        "and ends"
    );
    assert!(!b.active());
    assert!(
        b.step(5, Phase::Idle, false, false, 5.0).is_none(),
        "asleep: no cue"
    );
    for busy in [
        Phase::Listening,
        Phase::Armed,
        Phase::Thinking,
        Phase::Speaking,
    ] {
        assert!(
            b.step(6 + busy as u64, busy, true, false, 6.0).is_none(),
            "{busy:?}"
        );
    }
    assert!(b.step(20, Phase::Idle, true, false, 7.0).is_some());
    assert!(
        b.step(20, Phase::Speaking, true, false, 7.1).is_none(),
        "a turn starting takes the face back"
    );
    assert!(
        b.step(20, Phase::Idle, true, false, 7.2).is_none(),
        "and the cue does not come back"
    );
}

/// The face, every style: a resting face is moved by a new count (not settled, not the picture it rested on), comes
/// back to the same picture within two seconds and rests again. A face given the same count never moves.
#[test]
fn every_style_raises_a_hand_and_settles_on_its_own() {
    for style in STYLES {
        let rest = FaceInputs {
            style,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&rest, 0.0);
        let before = frames(&mut face, &rest, 0.0, 1.0);
        assert!(
            before.last().expect("frames").0,
            "{}: rests at idle",
            style.id
        );
        let resting = before.last().expect("frames").1;
        let same = frames(&mut face, &rest, 1.0, 0.5);
        assert!(same.iter().all(|f| f.0), "{}: no ask, no motion", style.id);

        let ask = FaceInputs { beckon: 1, ..rest };
        let cue = frames(&mut face, &ask, 1.5, 1.2);
        assert!(
            cue.iter().all(|f| !f.0),
            "{}: the cue is never at rest",
            style.id
        );
        let moved = cue.iter().any(|f| f.1 != resting);
        assert!(moved, "{}: the cue changes the picture", style.id);
        let after = frames(&mut face, &ask, 2.7, 4.0);
        assert!(
            after.last().expect("frames").0,
            "{}: settles on its own",
            style.id
        );
        assert!(
            close(style, after.last().expect("frames").1, resting),
            "{}: back to the rest picture",
            style.id
        );
    }
}

/// Whether two pictures are the same face: every float but the clocks, which a settled face leaves where it stopped
/// (the head's two, and the classic disc's own two params).
fn close(style: &crate::OrbStyle, a: Uniforms, b: Uniforms) -> bool {
    let clocks: Vec<usize> = ["time", "animation"]
        .iter()
        .filter_map(|k| crate::CLASSIC.param_index(k))
        .filter(|_| std::ptr::eq(style, crate::CLASSIC))
        .chain(
            style
                .params
                .iter()
                .enumerate()
                .filter(|(_, p)| p.integrate)
                .map(|(i, _)| i),
        )
        .map(|i| 8 + i)
        .chain([2, 3])
        .collect();
    a.as_floats()
        .iter()
        .zip(b.as_floats())
        .enumerate()
        .filter(|(i, _)| !clocks.contains(i))
        .all(|(i, (x, y))| {
            let same = (x - y).abs() < 1e-3;
            if !same {
                eprintln!("float {i}: {x} vs {y}");
            }
            same
        })
}

/// Reduce Motion: the picture changes once, holds without moving, and returns once.
#[test]
fn reduce_motion_shows_the_cue_without_moving() {
    for style in STYLES {
        let rest = FaceInputs {
            style,
            reduced_motion: true,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&rest, 0.0);
        let resting = frames(&mut face, &rest, 0.0, 0.5).last().expect("frames").1;
        let ask = FaceInputs { beckon: 1, ..rest };
        let cue = frames(&mut face, &ask, 0.5, 1.5);
        let held = cue[10].1;
        assert!(!close(style, held, resting), "{}: the cue shows", style.id);
        assert!(
            cue[10..].iter().all(|f| close(style, f.1, held)),
            "{}: held without motion",
            style.id
        );
        let after = frames(&mut face, &ask, 2.0, 2.0);
        assert!(
            close(style, after.last().expect("frames").1, resting),
            "{}",
            style.id
        );
    }
}

/// The mic off is asleep: a new count draws nothing new. A face that is speaking is not interrupted.
#[test]
fn a_sleeping_or_busy_face_is_left_alone() {
    let asleep = FaceInputs {
        audio_enabled: false,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&asleep, 0.0);
    let settled = frames(&mut face, &asleep, 0.0, 0.5);
    let resting = settled.last().expect("frames");
    let ask = FaceInputs {
        beckon: 1,
        ..asleep
    };
    let after = frames(&mut face, &ask, 0.5, 1.0);
    assert!(after
        .iter()
        .all(|f| f.0 && close(crate::CLASSIC, f.1, resting.1)));
}

/// The count is part of what a resting face rests on, so a host wakes a settled face by it.
#[test]
fn a_new_count_wakes_a_settled_face() {
    let rest = FaceInputs::default();
    assert_ne!(rest.rest_key(), FaceInputs { beckon: 1, ..rest }.rest_key());
}

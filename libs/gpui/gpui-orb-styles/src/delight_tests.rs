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

/// The beat is three bounces that fall away: three peaks, each at least a third of a second after the last (three
/// flashes a second at most), each lower than the one before, warm while it plays, and over before a second and a
/// half.
#[test]
fn the_beat_is_three_falling_bounces_and_ends_by_itself() {
    let beats: Vec<Option<Beat>> = (0..(MAX * 600.0) as usize)
        .map(|k| at(k as f64 / 600.0, false))
        .collect();
    let levels: Vec<f64> = beats.iter().map(|b| b.map_or(-1.0, |b| b.level)).collect();
    let peaks: Vec<usize> = (1..levels.len() - 1)
        .filter(|&k| levels[k] > 0.2 && levels[k] >= levels[k - 1] && levels[k] > levels[k + 1])
        .collect();
    assert_eq!(peaks.len(), 3, "three bounces, not {peaks:?}");
    for pair in peaks.windows(2) {
        let gap = (pair[1] - pair[0]) as f64 / 600.0;
        assert!(
            gap >= 1.0 / 3.0,
            "a bounce every {gap} s flashes past three a second"
        );
        assert!(levels[pair[1]] < levels[pair[0]], "each bounce is lower");
    }
    let warm = beats[peaks[0]].expect("beat").warmth;
    assert!(
        warm > 0.3 && warm <= WARMTH,
        "warm at the first bounce: {warm}"
    );
    assert!(at(HOLD, false).is_none(), "the beat ends by itself");
    const { assert!(HOLD < 1.5, "a beat is short") };
    assert!(at(-0.1, false).is_none() && at(f64::NAN, false).is_none());
}

/// Reduce Motion keeps the beat and drops the motion: no level, the warmth held, a little longer, then gone.
#[test]
fn under_reduce_motion_the_beat_holds_still() {
    for k in 0..(STILL_HOLD * 60.0) as usize - 1 {
        let beat = at(k as f64 / 60.0, true).expect("held");
        assert_eq!(beat.level, 0.0, "no motion under Reduce Motion");
        assert_eq!(beat.warmth, WARMTH);
        assert_eq!(beat.phase(), Phase::Armed);
    }
    assert!(at(STILL_HOLD, true).is_none());
}

/// The warm lean: none leaves the pair as it was, full warmth is the warm colour, half is between.
#[test]
fn the_tint_pair_leans_warm() {
    let pair = [[0xca, 0xdc, 0xfc], [0x00, 0x00, 0x00]];
    let beat = |warmth| Beat {
        level: 0.0,
        warmth,
        still: false,
    };
    assert_eq!(beat(0.0).colors(pair), pair);
    assert_eq!(beat(1.0).colors(pair), [WARM, WARM]);
    let half = beat(0.5).colors(pair);
    assert_eq!(half[1], [0x80, 0x4d, 0x27]);
    assert!(half[0][0] > pair[0][0] && half[0][2] < pair[0][2]);
}

/// A face resting or listening with the mic on answers a new count; a count it already had is no ask; the mic off,
/// thinking and speaking drop the ask; a beat started at idle keeps playing into listening.
#[test]
fn only_an_awake_free_face_answers_a_new_count() {
    let mut d = Delight::new(3);
    assert!(
        d.step(3, Phase::Idle, true, false, 0.0).is_none(),
        "the count it started on"
    );
    assert!(d.step(4, Phase::Idle, true, false, 1.0).is_some());
    assert!(
        d.step(4, Phase::Listening, true, false, 1.1).is_some(),
        "the follow-up window opening does not cut it"
    );
    assert!(
        d.step(4, Phase::Idle, true, false, 1.0 + HOLD + 0.1)
            .is_none(),
        "and ends"
    );
    assert!(!d.active());
    assert!(
        d.step(5, Phase::Listening, true, false, 3.0).is_some(),
        "listening answers"
    );
    assert!(
        d.step(6, Phase::Idle, false, false, 5.0).is_none(),
        "asleep: no beat"
    );
    for busy in [Phase::Armed, Phase::Thinking, Phase::Speaking] {
        assert!(
            d.step(7 + busy as u64, busy, true, false, 6.0).is_none(),
            "{busy:?}"
        );
    }
    assert!(d.step(20, Phase::Idle, true, false, 7.0).is_some());
    assert!(
        d.step(20, Phase::Thinking, true, false, 7.1).is_none(),
        "a turn starting takes the face back"
    );
    assert!(
        d.step(20, Phase::Idle, true, false, 7.2).is_none(),
        "and the beat does not come back"
    );
}

/// Whether two pictures are the same face: every float but the clocks (as the beckon's tests compare them).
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

/// The face, every style: a resting face is moved by a new count, comes back to the same picture and rests again. A
/// face given the same count never moves.
#[test]
fn every_style_chuckles_and_settles_on_its_own() {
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

        let ask = FaceInputs { delight: 1, ..rest };
        let beat = frames(&mut face, &ask, 1.5, 1.0);
        assert!(
            beat.iter().all(|f| !f.0),
            "{}: the beat is never at rest",
            style.id
        );
        assert!(
            beat.iter().any(|f| f.1 != resting),
            "{}: the beat changes the picture",
            style.id
        );
        let after = frames(&mut face, &ask, 2.5, 4.0);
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

/// Reduce Motion: the picture changes once, holds without moving, and returns.
#[test]
fn reduce_motion_shows_the_beat_without_moving() {
    for style in STYLES {
        let rest = FaceInputs {
            style,
            reduced_motion: true,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&rest, 0.0);
        let resting = frames(&mut face, &rest, 0.0, 0.5).last().expect("frames").1;
        let ask = FaceInputs { delight: 1, ..rest };
        let beat = frames(&mut face, &ask, 0.5, 1.4);
        let held = beat[30].1;
        assert!(!close(style, held, resting), "{}: the beat shows", style.id);
        assert!(
            beat[30..].iter().all(|f| close(style, f.1, held)),
            "{}: held without motion",
            style.id
        );
        let after = frames(&mut face, &ask, 1.9, 2.0);
        assert!(
            close(style, after.last().expect("frames").1, resting),
            "{}",
            style.id
        );
    }
}

/// A beckon (an announcement) wins over a beat asked at the same moment; the beat's ask is not kept for later.
#[test]
fn a_beckon_wins_over_a_beat() {
    let rest = FaceInputs::default();
    let mut both = OrbFace::new(&rest, 0.0);
    let mut beckon = OrbFace::new(&rest, 0.0);
    frames(&mut both, &rest, 0.0, 0.5);
    frames(&mut beckon, &rest, 0.0, 0.5);
    let asked_both = FaceInputs {
        beckon: 1,
        delight: 1,
        ..rest
    };
    let asked_beckon = FaceInputs { beckon: 1, ..rest };
    let a = frames(&mut both, &asked_both, 0.5, 1.0);
    let b = frames(&mut beckon, &asked_beckon, 0.5, 1.0);
    assert!(
        a.iter().zip(&b).all(|(x, y)| x.1 == y.1),
        "the beckon is drawn"
    );
}

/// The count is part of what a resting face rests on, so a host wakes a settled face by it.
#[test]
fn a_new_count_wakes_a_settled_face() {
    let rest = FaceInputs::default();
    assert_ne!(
        rest.rest_key(),
        FaceInputs { delight: 1, ..rest }.rest_key()
    );
}

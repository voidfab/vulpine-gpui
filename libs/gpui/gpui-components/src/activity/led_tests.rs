//! The LED patterns' frames (pure): in range, moving or held as their state says, one frame under Reduce Motion, the
//! same activities as the pixel glyphs, and each pattern's own motion.

use super::*;
use std::collections::HashSet;

fn key(frame: &LedLevels) -> Vec<i64> {
    frame.iter().map(|v| (v * 1000.0) as i64).collect()
}

fn lit(frame: &LedLevels) -> HashSet<(usize, usize)> {
    frame
        .iter()
        .enumerate()
        .filter(|(_, v)| **v > 0.2)
        .map(|(i, _)| (i % SIDE, i / SIDE))
        .collect()
}

#[test]
fn every_pattern_lights_something_within_range_at_every_step() {
    for pattern in ALL {
        for step in 0..240 {
            let frame = pattern.frame(step);
            assert!(
                frame.iter().all(|v| (0.0..=1.0).contains(v)),
                "{pattern:?} {step}"
            );
            assert!(
                frame.iter().any(|v| *v > 0.0),
                "{pattern:?} step {step} is dark"
            );
        }
    }
}

#[test]
fn moving_patterns_move_and_settled_ones_hold_still() {
    for pattern in ALL {
        let frames: HashSet<Vec<i64>> = (20..80).map(|s| key(&pattern.frame(s))).collect();
        assert_eq!(frames.len() > 1, pattern.animates(), "{pattern:?}");
    }
}

#[test]
fn reduce_motion_shows_one_frame_and_a_settled_pattern_its_finished_one() {
    for pattern in ALL {
        assert!(!pattern.moving(true), "{pattern:?}");
        assert_eq!(pattern.shown(3, true), pattern.shown(500, true));
    }
    let check = LedPattern::Check.frame(LedPattern::Check.shown(0, false));
    assert_eq!(lit(&check).len(), CHECK_STEPS as usize, "the whole check");
}

#[test]
fn the_frames_are_pure() {
    for pattern in ALL {
        assert_eq!(
            key(&pattern.frame(37)),
            key(&pattern.frame(37)),
            "{pattern:?}"
        );
    }
}

#[test]
fn the_eleven_activities_draw_in_leds_and_settle_as_the_pixel_glyphs_do() {
    let mut drawn = HashSet::new();
    for activity in crate::activity::ALL {
        let pattern = LedPattern::of(activity);
        assert_eq!(pattern.animates(), activity.animates(), "{activity:?}");
        drawn.insert(pattern);
    }
    assert!(drawn.len() >= 9, "most activities have their own pattern");
}

#[test]
fn the_check_draws_on_one_stroke_a_step_then_holds() {
    let counts: Vec<usize> = (0..10)
        .map(|s| lit(&LedPattern::Check.frame(s)).len())
        .collect();
    assert_eq!(counts, [1, 2, 3, 4, 5, 6, 7, 7, 7, 7]);
}

#[test]
fn the_bars_end_each_round_sorted_with_no_pair_compared() {
    for round in 0..4 {
        let (heights, compared) = bars(round * SORT_ROUND + SORT_COMPARES + 2);
        assert!(
            heights.windows(2).all(|w| w[0] < w[1]),
            "round {round}: {heights:?}"
        );
        assert_eq!(compared, None);
        let (first, pair) = bars(round * SORT_ROUND);
        assert_eq!(
            pair,
            Some((0, 1)),
            "a round starts comparing the first pair"
        );
        let mut sorted = first;
        sorted.sort_unstable();
        assert_eq!(sorted, [1, 2, 3, 4, 5, 6, 7], "every height once");
    }
}

#[test]
fn the_morph_holds_each_letterform_between_dissolves() {
    let shape = |rows: &[&str; SIDE]| -> HashSet<(usize, usize)> {
        (0..SIDE * SIDE)
            .map(|i| (i % SIDE, i / SIDE))
            .filter(|&(x, y)| super::lit(rows, x, y))
            .collect()
    };
    assert_eq!(lit(&LedPattern::Morph.frame(4)), shape(&LATIN));
    assert_eq!(lit(&LedPattern::Morph.frame(20)), shape(&IDEOGRAPH));
    let midway = lit(&LedPattern::Morph.frame(14));
    assert!(
        midway != shape(&LATIN) && midway != shape(&IDEOGRAPH),
        "dissolving"
    );
}

#[test]
fn the_six_ways_of_thinking_draw_six_different_frames() {
    let frames: HashSet<Vec<i64>> = THINKING.iter().map(|p| key(&p.frame(13))).collect();
    assert_eq!(frames.len(), THINKING.len());
}

#[test]
fn the_searching_light_stays_on_the_grid_and_leaves_a_tail() {
    for k in 0..400 {
        let (x, y) = wander(k);
        assert!(x < SIDE && y < SIDE, "step {k}");
    }
    let frame = LedPattern::Scan.frame(40);
    assert!(frame.contains(&1.0), "the head");
    assert!(frame.iter().any(|v| *v > 0.0 && *v < 1.0), "the tail");
}

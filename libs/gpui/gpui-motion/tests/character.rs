//! One motion Character for every panel, after takumi-motion's personality (MIT, elcoosp): the stagger curves, the
//! three characters, the entrance a card draws, and Reduce Motion collapsing every one to a fade.

use vulpine_gpui_motion::character::{self, Character, StaggerCurve};

#[test]
fn the_even_stagger_is_a_fixed_gap_and_the_out_stagger_spends_the_same_budget_front_loaded() {
    // Even: i x 30 ms.
    let even: Vec<f64> = (0..4)
        .map(|i| character::stagger_ms(StaggerCurve::Even, i, 4, 30.0))
        .collect();
    assert_eq!(even, [0.0, 30.0, 60.0, 90.0]);
    // Out (takumi's deceleratingStagger): the weights 2(n - k) / (n (n + 1)) over a budget of n x 30 ms = 120 ms.
    let out: Vec<f64> = (0..5)
        .map(|i| character::stagger_ms(StaggerCurve::Out, i, 4, 30.0))
        .collect();
    assert_eq!(out, [0.0, 48.0, 84.0, 108.0, 120.0]);
    let gaps: Vec<f64> = out.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(
        gaps.windows(2).all(|g| g[1] < g[0]),
        "each gap shorter than the last: {gaps:?}"
    );
    // One unit has no stagger; an index past the run holds the whole budget.
    assert_eq!(character::stagger_ms(StaggerCurve::Out, 0, 1, 30.0), 0.0);
    assert_eq!(character::stagger_ms(StaggerCurve::Out, 9, 4, 30.0), 120.0);
}

#[test]
fn three_characters_one_setting_and_calm_is_the_default() {
    assert_eq!(Character::default(), Character::CALM);
    let keys: Vec<&str> = Character::ALL.iter().map(|c| c.key).collect();
    assert_eq!(keys, ["calm", "snappy", "playful"]);
    for c in Character::ALL {
        assert_eq!(Character::from_key(c.key), Some(c));
        assert!(!c.word.is_empty() && !c.note.is_empty());
        assert!(
            c.enter_secs > 0.0 && c.exit_secs > 0.0 && c.exit_secs <= c.enter_secs,
            "{}",
            c.key
        );
    }
    assert_eq!(Character::from_key("mechanical"), None);
    // Calm keeps today's fade: 160 ms in on the Glyph's decelerating curve, 120 ms out, no spring, no overshoot.
    assert_eq!(Character::CALM.enter_secs, 0.16);
    assert_eq!(Character::CALM.exit_secs, 0.12);
    assert!(Character::CALM.spring.is_none());
    // Snappy and playful overshoot on a spring; playful bounces more (lower damping ratio).
    let zeta = |c: Character| c.spring.expect("a spring").damping_ratio();
    assert!(zeta(Character::PLAYFUL) < zeta(Character::SNAPPY));
    assert!(Character::CALM.hold(1.0) > Character::SNAPPY.hold(1.0));
}

#[test]
fn an_entrance_fades_and_rises_in_its_slot_then_lands_exactly() {
    for c in Character::ALL {
        let n = 4;
        let last = c.stagger(n - 1, n);
        assert!(last > 0.0);
        // Before its slot the last card is not drawn and sits one rise below.
        let before = c.enter(n - 1, n, last * 0.5, false);
        assert_eq!(before.opacity, 0.0, "{}", c.key);
        assert_eq!(before.offset, c.rise, "{}", c.key);
        assert!(!before.done);
        // Midway it is part drawn and moving.
        let mid = c.enter(0, n, c.enter_secs * 0.5, false);
        assert!(mid.opacity > 0.0 && mid.opacity < 1.0, "{} {mid:?}", c.key);
        // It ends exactly at rest: whole, in place, and done; and so does the run.
        let end = c.entrance_ends(n);
        for i in 0..n {
            let at = c.enter(i, n, end, false);
            assert_eq!(
                (at.opacity, at.offset, at.done),
                (1.0, 0.0, true),
                "{} card {i}",
                c.key
            );
        }
        assert!(
            !c.enter(n - 1, n, end - 0.02, false).done,
            "{}: the last card still moves",
            c.key
        );
    }
}

#[test]
fn snappy_and_playful_overshoot_their_place_and_calm_never_does() {
    let deepest = |c: Character| {
        (0..400)
            .map(|f| {
                c.enter(0, 1, f as f64 / 400.0 * c.entrance_ends(1), false)
                    .offset
            })
            .fold(f64::MAX, f64::min)
    };
    assert!(
        deepest(Character::CALM) >= 0.0,
        "calm stays above its place"
    );
    assert!(deepest(Character::SNAPPY) < 0.0, "snappy passes its place");
    assert!(
        deepest(Character::PLAYFUL) < deepest(Character::SNAPPY),
        "playful passes it further"
    );
    // Opacity never leaves 0..1 however the rise overshoots.
    for c in Character::ALL {
        for f in 0..200 {
            let o = c
                .enter(0, 1, f as f64 / 200.0 * c.entrance_ends(1), false)
                .opacity;
            assert!((0.0..=1.0).contains(&o), "{} {o}", c.key);
        }
    }
}

#[test]
fn reduce_motion_collapses_every_character_to_one_plain_fade() {
    let reduced: Vec<_> = Character::ALL
        .iter()
        .map(|c| {
            (0..=10)
                .map(|f| c.enter(3, 4, f as f64 * 0.02, true))
                .map(|e| (e.opacity, e.offset))
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(
        reduced.windows(2).all(|w| w[0] == w[1]),
        "the same fade whichever character"
    );
    for (opacity, offset) in &reduced[0] {
        assert_eq!(*offset, 0.0, "no rise, no overshoot");
        assert!((0.0..=1.0).contains(opacity));
    }
    // No stagger: the last card starts at once.
    assert!(Character::PLAYFUL.enter(3, 4, 0.05, true).opacity > 0.0);
    assert!(
        Character::PLAYFUL
            .enter(3, 4, character::REDUCED_FADE_SECS, true)
            .done
    );
    assert_eq!(
        Character::SNAPPY.entrance_ends_reduced(4),
        character::REDUCED_FADE_SECS
    );
}

#[test]
fn the_exit_leaves_on_the_exit_curve_and_ends_gone() {
    for c in Character::ALL {
        assert_eq!(c.exit_amount(0.0, false), 1.0);
        let mid = c.exit_amount(c.exit_secs * 0.5, false);
        assert!(mid > 0.0 && mid < 1.0, "{}", c.key);
        assert_eq!(c.exit_amount(c.exit_secs, false), 0.0);
    }
}

#[test]
fn the_glide_spring_is_the_characters_own_or_a_calm_one() {
    assert_eq!(Character::SNAPPY.glide(), Character::SNAPPY.spring.unwrap());
    let calm = Character::CALM.glide();
    assert!(
        (calm.damping_ratio() - 1.0).abs() < 1e-9,
        "calm glides critically damped"
    );
}

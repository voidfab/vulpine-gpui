//! The pill and the tour (pure, and the pill's node read back).

use super::*;
use crate::a11y::read_back;

#[test]
fn a_pill_is_a_status_named_once_saying_its_stops_words() {
    let stop = Stop::new(LedPattern::Scan, "Searching", color(Activity::Reading));
    let node = read_back(pill("p", "Agent", Shown::at(&stop, 3), false, 1.0)).expect("a node");
    assert_eq!(
        (node.role(), node.label(), node.value()),
        (Role::Status, Some("Agent"), Some("Searching"))
    );
}

#[test]
fn the_led_decor_is_no_node_for_a_screen_reader() {
    assert!(read_back(decor_for(Activity::Thinking, 4, false, 18.0)).is_none());
}

#[test]
fn an_unlit_led_stays_a_dim_dot_and_a_full_one_runs_toward_white() {
    // Every tint the sample tour wears (the bound was held for Thinking alone), and the activities' own.
    let luma = |c: Rgba| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let tints = Tour::sample()
        .stops
        .iter()
        .map(|s| (s.label.to_string(), s.tint))
        .chain(
            crate::activity::ALL
                .iter()
                .map(|a| (a.label().to_string(), color(*a))),
        )
        .collect::<Vec<_>>();
    for (name, tint) in tints {
        let (unlit, full) = (led_color(tint, 0.0), led_color(tint, 1.0));
        assert!(
            luma(unlit) > 0.0 && luma(unlit) < 0.12,
            "{name}: a visible dark grid, luma {}",
            luma(unlit)
        );
        assert!(
            luma(full) > luma(tint),
            "{name}: the core is hotter than the tint"
        );
        assert!(luma(led_color(tint, 0.5)) < luma(full), "{name}");
    }
}

#[test]
fn a_change_crossfades_over_its_switch_steps() {
    assert_eq!(switch_mix(0), 0.0);
    assert_eq!(switch_mix(SWITCH), 1.0);
    assert_eq!(switch_mix(SWITCH + 7), 1.0);
    let mut last = -1.0;
    for s in 0..=SWITCH {
        let m = switch_mix(s);
        assert!(m >= last, "rises");
        last = m;
    }
}

#[test]
fn the_highlight_runs_across_the_words_and_rests_under_reduce_motion() {
    let at = |step| {
        (0..8)
            .map(|i| shimmer(i, 8, step, false))
            .collect::<Vec<_>>()
    };
    let brightest = |v: Vec<f32>| {
        v.iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
            .unwrap_or(0)
    };
    assert!(
        brightest(at(3)) < brightest(at(6)),
        "the highlight moves on"
    );
    for step in 0..40 {
        for i in 0..8 {
            assert!((0.0..=1.0).contains(&shimmer(i, 8, step, false)));
            assert_eq!(shimmer(i, 8, step, true), shimmer(0, 8, 0, true), "even");
        }
    }
}

#[test]
fn the_tour_visits_each_stop_crossfading_in_and_holds_on_the_last() {
    let tour = Tour::sample();
    assert_eq!(tour.stops.len(), 6);
    let first = tour.at(0);
    assert_eq!(
        (first.to, first.from, first.mix),
        (0, None, 1.0),
        "opens on the first, no fade"
    );
    for i in 1..tour.stops.len() {
        let entering = tour.at(i as u64 * tour.dwell + 2);
        assert_eq!(entering.to, i);
        assert_eq!(
            entering.from.map(|f| f.0),
            Some(i - 1),
            "leaves the one before"
        );
        assert!(entering.mix > 0.0 && entering.mix < 1.0);
        let settled = tour.at(i as u64 * tour.dwell + SWITCH + 1);
        assert_eq!((settled.to, settled.from), (i, None));
    }
    let end = tour.length();
    assert!(!tour.finished(end - 1) && tour.finished(end));
    assert_eq!(tour.at(end), tour.still());
    assert_eq!(tour.at(end + 999), tour.still(), "never past the last");
    assert_eq!(tour.still().to, tour.stops.len() - 1);
}

#[test]
fn every_stop_of_the_sample_has_its_own_tint_and_pattern() {
    let tour = Tour::sample();
    for (i, a) in tour.stops.iter().enumerate() {
        for b in &tour.stops[i + 1..] {
            assert_ne!(a.pattern, b.pattern);
            assert_ne!(a.tint, b.tint);
        }
    }
}

#[test]
fn a_view_moves_only_while_it_plays_and_never_under_reduce_motion() {
    let view = TourView::new(Tour::sample(), "sample", "Sample");
    assert!(!view.moving(false), "still until played");
    assert_eq!(view.at(false), view.tour().still());
    let playing = TourView::new(Tour::sample(), "sample", "Sample").playing();
    assert!(playing.moving(false));
    assert!(!playing.moving(true), "reduced: nothing moves");
    assert_eq!(
        playing.at(true),
        playing.tour().still(),
        "reduced: the last stop"
    );
    let mut pinned = TourView::new(Tour::sample(), "sample", "Sample");
    pinned.fixed = Some(30);
    assert!(!pinned.moving(false), "a pinned film steps itself");
    assert_eq!(pinned.at(false), pinned.tour().at(30));
}

//! Motion you can test, after ginga's Trace (MIT OR Apache-2.0): a motion written down as a time/value table with a
//! settled marker, so a test diffs the curve, not one sample of it.

use vulpine_gpui_motion::presence::Presence;
use vulpine_gpui_motion::trace::{Row, Trace, Traceable, MOST_ROWS};
use vulpine_gpui_motion::{Easing, Keyframes, Repeat, Spring, SpringConfig, Stop, Tween};

/// The golden table of the 150 ms hover fade (the `Presence::hover`), read every 25 ms. Any change to the curve, its
/// length or where it settles changes a line here.
const HOVER_IN: &str = "\
ms           value
0            0.000
25           0.085
50           0.457
75           0.776
100          0.921
125          0.983
150          1.000  settled
";

#[test]
fn the_hover_fade_matches_its_golden_table() {
    let mut hover = Presence::hover();
    hover.set_open(true, 0.0);
    assert_eq!(Trace::of(&hover, 0.0, 0.025).to_string(), HOVER_IN);
}

/// The golden table of a linear tween, the simplest curve, so the format itself is pinned.
#[test]
fn a_linear_tween_prints_one_row_a_step_and_settles_on_its_target() {
    let tween = Tween::new(0.0, 100.0, 0.0, 0.2, Easing::Linear);
    assert_eq!(
        Trace::of(&tween, 0.0, 0.05).to_string(),
        "\
ms           value
0            0.000
50          25.000
100         50.000
150         75.000
200        100.000  settled
"
    );
}

#[test]
fn a_spring_trace_ends_on_its_first_settled_row() {
    let spring = Spring::new(0.0, 100.0, 0.0, SpringConfig::SNAPPY, 0.0);
    let trace = Trace::of(&spring, 0.0, 1.0 / 60.0);
    let (last, earlier) = trace.rows().split_last().unwrap();
    assert!(last.settled);
    assert!(earlier.iter().all(|row| !row.settled));
    assert!(earlier.len() > 5, "{} rows", trace.rows().len());
    assert!((last.values[0] - 100.0).abs() <= SpringConfig::SNAPPY.rest_delta);
}

#[test]
fn a_motion_that_never_settles_stops_at_the_row_cap() {
    let spin =
        Keyframes::new([Stop::new(0.0, 0.0), Stop::new(1.0, 1.0)], 1.0).repeat(Repeat::Forever);
    assert_eq!(Trace::of(&spin, 0.0, 0.001).rows().len(), MOST_ROWS);
    // A step under a millisecond counts as one.
    let tween = Tween::new(0.0, 1.0, 0.0, 0.01, Easing::Linear);
    assert_eq!(Trace::of(&tween, 0.0, 0.0).rows().len(), 11);
}

#[test]
fn a_value_at_rest_is_one_settled_row() {
    let mut hover = Presence::hover();
    hover.set_open(true, 0.0);
    assert_eq!(
        Trace::of(&hover, 1.0, 0.016).to_string(),
        "ms           value\n1000         1.000  settled\n"
    );
}

/// Any type can be written down: a host's own motion implements the trait.
struct TwoChannels;

impl Traceable for TwoChannels {
    fn row(&self, at: f64) -> Row {
        Row {
            at,
            values: vec![at, -at],
            settled: at >= 0.02,
        }
    }

    fn columns(&self) -> Vec<&'static str> {
        vec!["x", "y"]
    }
}

#[test]
fn named_columns_head_the_table() {
    assert_eq!(
        Trace::of(&TwoChannels, 0.0, 0.01).to_string(),
        "\
ms               x           y
0            0.000       0.000
10           0.010      -0.010
20           0.020      -0.020  settled
"
    );
}

#[test]
fn a_change_of_course_reads_as_one_trace() {
    let mut presence = Presence::hover();
    presence.set_open(true, 0.0);
    let mut trace = Trace::of(&presence, 0.0, 0.05);
    trace.truncate(2);
    presence.set_open(false, 0.05);
    trace.extend(Trace::of(&presence, 0.1, 0.05));
    assert!(trace.rows().last().unwrap().settled);
    assert_eq!(trace.rows().last().unwrap().values, [0.0]);
}

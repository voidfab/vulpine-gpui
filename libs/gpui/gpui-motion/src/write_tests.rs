//! The write's first test, ported from tellur's own cases (effect/write.rs): length-proportional slots, equal slots per
//! path whatever their length, the stagger onto the stroke span, the fill that follows and the completed stroke held
//! dim; and a write at rest asks for no frame.

use super::*;

fn p(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

/// A filled rectangle's outline, `w` by `h` at `(x, 0)` (tellur's `rect_path`).
fn rect(x: f32, w: f32, h: f32) -> VectorPath {
    VectorPath::filled(vec![
        Cmd::Move(p(x, 0.0)),
        Cmd::Line(p(x + w, 0.0)),
        Cmd::Line(p(x + w, h)),
        Cmd::Line(p(x, h)),
        Cmd::Close,
    ])
}

/// Two 10 × 10 squares (40 units each).
fn two_rects() -> Writing {
    Writing::new(vec![rect(0.0, 10.0, 10.0), rect(14.0, 10.0, 10.0)])
}

/// A 10 × 10 square (40) and a 30 × 10 box (80).
fn uneven_rects() -> Writing {
    Writing::new(vec![rect(0.0, 10.0, 10.0), rect(14.0, 30.0, 10.0)])
}

#[test]
fn by_length_slots_are_proportional_to_length() {
    let (mut slots, span) = write_slots(&[40.0, 80.0], Pacing::ByLength, 0.5);
    assert_eq!(span, 120.0);
    assert_eq!((slots[0].start, slots[0].duration), (0.0, 40.0));
    assert_eq!((slots[1].start, slots[1].duration), (40.0, 80.0));
    scale_slots(&mut slots, 1.0 / span);
    assert!(
        (slots[1].duration / slots[0].duration - 2.0).abs() < 1e-9,
        "twice the length, twice the time"
    );
    assert!((slots[1].start + slots[1].duration - 1.0).abs() < 1e-9);
}

#[test]
fn per_path_slots_give_long_and_short_paths_the_same_share() {
    let (slots, span) = write_slots(&[40.0, 80.0, 0.0, 5.0], Pacing::PerPath, 1.0);
    assert_eq!(span, 3.0);
    assert_eq!(
        slots[0].duration, slots[1].duration,
        "an equal slot whatever the length"
    );
    assert_eq!(slots[1].duration, slots[3].duration);
    assert_eq!(
        (slots[0].start, slots[1].start, slots[3].start),
        (0.0, 1.0, 2.0)
    );
    assert_eq!(
        slots[2].duration, 0.0,
        "nothing to draw completes where the pen is"
    );
    // Half overlapped: the next path starts halfway into the last.
    let (half, span) = write_slots(&[40.0, 80.0], Pacing::PerPath, 0.5);
    assert_eq!((half[1].start, span), (0.5, 1.5));
}

#[test]
fn progress_zero_draws_nothing_and_one_is_the_paths_as_they_are() {
    let w = two_rects();
    assert!(w.frame(&Write::new(0.0)).is_empty());
    let done = w.frame(&Write::new(1.0));
    assert_eq!(done.len(), 2);
    for span in &done {
        assert_eq!(span.fill, 1.0, "the fills whole");
        assert!(span.stroke.is_empty(), "no temporary stroke left");
    }
}

#[test]
fn half_progress_draws_half_of_a_rectangles_outline() {
    let w = Writing::new(vec![rect(0.0, 10.0, 10.0)]);
    let frame = w.frame(&Write::new(0.5).stroke_end(1.0).fill_lead(0.0));
    assert_eq!(
        frame[0].stroke,
        vec![
            Cmd::Move(p(0.0, 0.0)),
            Cmd::Line(p(10.0, 0.0)),
            Cmd::Line(p(10.0, 10.0))
        ]
    );
    assert_eq!(frame[0].fill, 0.0, "the fill waits for the outline");
}

#[test]
fn per_path_slots_are_staggered_onto_the_stroke_span() {
    // tellur's write_on_defaults_to_staggered_per_path_slots: slots onto [0, 0.75]: the first writes over [0, 0.5],
    // so progress 0.25 draws half its 40-unit outline; the second has not started.
    let frame = two_rects().frame(&Write::new(0.25).stroke_end(0.75));
    assert_eq!(
        frame[0].stroke,
        vec![
            Cmd::Move(p(0.0, 0.0)),
            Cmd::Line(p(10.0, 0.0)),
            Cmd::Line(p(10.0, 10.0))
        ]
    );
    assert!(frame[1].stroke.is_empty());
    assert!(frame.iter().all(|s| s.fill == 0.0), "no fill has started");
}

#[test]
fn every_outline_is_complete_and_dimmed_by_stroke_end() {
    let frame = two_rects().frame(&Write::new(0.75).stroke_end(0.75));
    for span in &frame {
        assert!(!span.stroke.is_empty());
        assert!((span.stroke_opacity - COMPLETED_STROKE_OPACITY).abs() < 1e-5);
    }
}

#[test]
fn a_completed_path_fills_while_a_later_one_still_writes() {
    let frame = two_rects().frame(&Write::new(0.5).by_length().stroke_end(0.8));
    assert!(
        frame[0].fill > 0.0 && frame[0].fill < 1.0,
        "the first fills: {}",
        frame[0].fill
    );
    assert_eq!(frame[1].fill, 0.0);
    assert!((frame[0].stroke_opacity - COMPLETED_STROKE_OPACITY).abs() < 1e-5);
    assert_eq!(
        frame[1].stroke_opacity, 1.0,
        "the second is still being written"
    );
    assert!(!frame[1].stroke.is_empty());
}

#[test]
fn per_path_pacing_writes_a_short_path_in_the_time_of_a_long_one() {
    // tellur's per_path_pacing_gives_long_and_short_paths_the_same_slot, on the progress clock: equal slots, one after
    // the other, onto [0, 1]; at 0.5 the 40-unit square is done and the 80-unit box has not begun.
    let frame = uneven_rects().frame(&Write::new(0.5).lag_ratio(1.0).stroke_end(1.0));
    assert!((frame[0].stroke_opacity - COMPLETED_STROKE_OPACITY).abs() < 1e-5);
    assert!(frame[1].stroke.is_empty());
    // By length the box takes two thirds of the time: at 0.5 the square is done and the box a quarter drawn.
    let by_length = uneven_rects().frame(&Write::new(0.5).by_length().stroke_end(1.0));
    let drawn = path_length(&by_length[1].stroke);
    assert!((drawn - 20.0).abs() < 1e-3, "a quarter of 80: {drawn}");
}

#[test]
fn a_fill_can_lead_its_outline_closing() {
    let w = Writing::new(vec![rect(0.0, 10.0, 10.0)]);
    let write = Write::new(0.45)
        .stroke_end(0.5)
        .fill_delay(0.0)
        .fill_lead(0.1)
        .fill_duration(0.2);
    let frame = w.frame(&write);
    assert!(frame[0].fill > 0.0 && frame[0].fill < 1.0);
    assert_eq!(frame[0].stroke_opacity, 1.0, "the outline still writing");
    assert!(path_length(&frame[0].stroke) < 40.0);
}

#[test]
fn a_completed_fill_keeps_its_dim_stroke_while_it_fades_in() {
    let w = Writing::new(vec![rect(0.0, 10.0, 10.0)]);
    let write = Write::new(0.7)
        .stroke_end(0.5)
        .fill_delay(0.1)
        .fill_lead(0.0)
        .fill_duration(0.2);
    let frame = w.frame(&write);
    assert!((frame[0].fill - 0.5).abs() < 1e-5, "{}", frame[0].fill);
    assert!((frame[0].stroke_opacity - COMPLETED_STROKE_OPACITY).abs() < 1e-5);
}

#[test]
fn a_partial_line_is_cut_to_the_remaining_length() {
    let cmds = vec![Cmd::Move(p(0.0, 0.0)), Cmd::Line(p(10.0, 0.0))];
    assert_eq!(
        trim(&cmds, 4.0),
        vec![Cmd::Move(p(0.0, 0.0)), Cmd::Line(p(4.0, 0.0))]
    );
    let curve = vec![
        Cmd::Move(p(0.0, 0.0)),
        Cmd::Cubic {
            c1: p(0.0, 10.0),
            c2: p(10.0, 10.0),
            to: p(10.0, 0.0),
        },
    ];
    let half = trim(&curve, path_length(&curve) / 2.0);
    assert!((path_length(&half) - path_length(&curve) / 2.0).abs() < 0.05);
}

#[test]
fn a_stroke_only_path_keeps_full_opacity_and_its_own_stroke_at_the_end() {
    let w = Writing::new(vec![VectorPath::stroked(vec![
        Cmd::Move(p(0.0, 0.0)),
        Cmd::Line(p(0.0, 10.0)),
    ])]);
    let mid = w.frame(&Write::new(0.9));
    assert_eq!(mid[0].stroke_opacity, 1.0, "its own stroke is never dimmed");
    assert_eq!(mid[0].fill, 0.0);
    let done = w.frame(&Write::new(1.0));
    assert_eq!(done[0].stroke, w.paths()[0].cmds);
}

#[test]
fn a_write_at_rest_asks_for_no_frame_and_reduce_motion_lands_at_once() {
    assert!(Write::new(0.0).wants_frame());
    assert!(Write::new(0.6).wants_frame());
    assert!(!Write::new(1.0).wants_frame());
    assert!(
        !Write::at(5.0, 1.2, false).wants_frame(),
        "past its duration it rests"
    );
    assert!(
        !Write::at(0.1, 1.2, true).wants_frame(),
        "Reduce Motion: landed"
    );
    assert_eq!(Write::at(0.5, 2.0, false).progress, 0.25);
}

#[test]
fn an_svg_path_reads_absolute_and_relative_commands() {
    let cmds = parse_svg("M137 89v16l-32 32v36").unwrap();
    assert_eq!(
        cmds,
        vec![
            Cmd::Move(p(137.0, 89.0)),
            Cmd::Line(p(137.0, 105.0)),
            Cmd::Line(p(105.0, 137.0)),
            Cmd::Line(p(105.0, 173.0)),
        ]
    );
    let more =
        parse_svg("M35 141 Q55 147 77.3 155.2 L102.1 168L128 182.9Z m1-1 h2 c1,1 2,2 3,3").unwrap();
    assert_eq!(
        more[1],
        Cmd::Quad {
            c: p(55.0, 147.0),
            to: p(77.3, 155.2)
        }
    );
    assert_eq!(more[4], Cmd::Close);
    assert_eq!(
        more[5],
        Cmd::Move(p(36.0, 140.0)),
        "a relative move after Z is from the subpath's start"
    );
    assert_eq!(more[6], Cmd::Line(p(38.0, 140.0)));
    assert_eq!(
        more[7],
        Cmd::Cubic {
            c1: p(39.0, 141.0),
            c2: p(40.0, 142.0),
            to: p(41.0, 143.0)
        }
    );
    assert!(
        parse_svg("M0 0 A1 1 0 0 1 2 2").is_err(),
        "an arc is refused by name"
    );
    assert_eq!(
        parse_svg("M1e1-2.5.5,1").unwrap(),
        vec![Cmd::Move(p(10.0, -2.5)), Cmd::Line(p(0.5, 1.0))],
        "packed numbers: an exponent, a sign and a dot each start a number"
    );
}

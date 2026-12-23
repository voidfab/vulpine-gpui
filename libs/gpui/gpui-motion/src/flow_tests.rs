use super::*;

fn mv(slot: usize, secs: f64) -> Choreography {
    Choreography::tween(slot, 0.0, 1.0, secs, Easing::Linear)
}

fn close(a: Option<f64>, b: f64) -> bool {
    a.is_some_and(|a| (a - b).abs() < 1e-9)
}

#[test]
fn a_sequence_lasts_the_sum_and_all_the_longest() {
    // Seq([a, b]) is a + b, All the max.
    assert!(close(
        Choreography::Seq(vec![mv(0, 0.3), mv(1, 0.5)]).duration(),
        0.8
    ));
    assert!(close(
        Choreography::All(vec![mv(0, 0.3), mv(1, 0.5)]).duration(),
        0.5
    ));
    assert!(close(
        Choreography::Any(vec![mv(0, 0.3), mv(1, 0.5)]).duration(),
        0.3
    ));
    assert!(close(
        Choreography::Seq(vec![Choreography::Wait(0.2), mv(0, 0.1)]).duration(),
        0.3
    ));
    // Six card enters 80 ms apart, each 200 ms: the last starts at 0.4 s and ends at 0.6 s.
    let six = Choreography::Stagger(0.08, (0..6).map(|i| mv(i, 0.2)).collect());
    assert!(close(six.duration(), 0.6));
    // One second of a 0.3 s play is four whole plays: the last one finishes (the documented overrun).
    assert!(close(
        Choreography::LoopFor(1.0, Box::new(mv(0, 0.3))).duration(),
        1.2
    ));
    assert!(close(
        Choreography::LoopFor(0.9, Box::new(mv(0, 0.3))).duration(),
        0.9
    ));
    assert!(close(Choreography::Seq(vec![]).duration(), 0.0));
}

#[test]
fn a_sequence_moves_its_parts_in_turn_and_leaves_unstarted_slots_alone() {
    let flow = Choreography::Seq(vec![mv(0, 1.0), mv(1, 1.0)]);
    let mut out = [-1.0, -1.0];
    flow.at(0.5, &mut out);
    assert_eq!(out, [0.5, -1.0], "the second has not started");
    flow.at(1.5, &mut out);
    assert_eq!(
        out,
        [1.0, 0.5],
        "the first holds its end while the second runs"
    );
    flow.at(9.0, &mut out);
    assert_eq!(out, [1.0, 1.0]);
}

#[test]
fn any_stops_the_others_where_they_stand_when_the_first_ends() {
    let flow = Choreography::Any(vec![mv(0, 0.5), mv(1, 2.0)]);
    let mut out = [0.0, 0.0];
    flow.at(5.0, &mut out);
    assert_eq!(out, [1.0, 0.25], "the slow one stopped at a quarter");
}

#[test]
fn stagger_starts_each_part_a_gap_after_the_last_without_waiting() {
    let flow = Choreography::Stagger(0.1, (0..3).map(|i| mv(i, 0.4)).collect());
    let mut out = [9.0; 3];
    flow.at(0.15, &mut out);
    assert!((out[0] - 0.375).abs() < 1e-9);
    assert!((out[1] - 0.125).abs() < 1e-9);
    assert_eq!(out[2], 9.0, "the third starts at 0.2 s");
}

#[test]
fn loop_for_wraps_and_rests_on_the_end_pose() {
    let flow = Choreography::LoopFor(1.0, Box::new(mv(0, 0.4)));
    let mut out = [0.0];
    flow.at(0.5, &mut out);
    assert!(
        (out[0] - 0.25).abs() < 1e-9,
        "the second play, a quarter in"
    );
    flow.at(1.1, &mut out);
    assert!(
        (out[0] - 0.75).abs() < 1e-9,
        "the third play runs past the second"
    );
    flow.at(1.2, &mut out);
    assert_eq!(out, [1.0], "rest on the end pose");
}

#[test]
fn a_flow_asks_frames_only_until_it_rests_and_draws_the_same_after() {
    let flow = Choreography::Seq(vec![
        Choreography::Stagger(0.08, (0..6).map(|i| mv(i, 0.2)).collect()),
        Choreography::Wait(0.1),
        Choreography::All(vec![
            Choreography::tween(6, 1.0, 0.0, 0.3, Easing::EaseOut),
            mv(7, 0.2),
        ]),
    ]);
    let end = flow.duration().unwrap();
    assert!((end - 1.0).abs() < 1e-9);
    assert!(flow.needs_frame(0.99));
    assert!(!flow.needs_frame(end));
    let (mut a, mut b) = ([0.0; 8], [0.0; 8]);
    flow.at(end, &mut a);
    flow.at(end + 5.0, &mut b);
    assert_eq!(a, b, "at rest the frame is the same");
    assert_eq!(a, [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0]);
}

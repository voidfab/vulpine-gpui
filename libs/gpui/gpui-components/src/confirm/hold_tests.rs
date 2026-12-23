//! The held-press confirm's state machine, without a window.

use super::*;

/// A hold pressed at (100, 100) with the defaults (1.8 s, 20 steps, drains at 2.5x, 10 px).
fn holding() -> HoldState {
    let mut s = HoldState::new(HoldTuning::default());
    assert_eq!(s.press(Some((100.0, 100.0))), HoldPhase::Holding);
    s
}

/// Steps `s` by `dt` ms `n` times; the last phase.
fn run(s: &mut HoldState, dt: f32, n: usize) -> HoldPhase {
    let mut phase = s.phase();
    for _ in 0..n {
        phase = s.step(dt);
    }
    phase
}

#[test]
fn the_defaults_are_interiors() {
    let h = HoldTuning::default();
    assert_eq!(h.duration_ms, 1800.0);
    assert_eq!(h.steps, 20);
    assert_eq!(h.release_rate, 2.5);
    assert_eq!(h.tolerance_px, 10.0);
}

#[test]
fn a_full_hold_commits_once_after_its_duration() {
    let mut s = holding();
    // 112 steps of 16 ms is 1792 ms: still holding, the ring one step short of full.
    assert_eq!(run(&mut s, 16.0, 112), HoldPhase::Holding);
    assert_eq!(s.lit(), 19);
    assert!(s.needs_frame(), "a frame each step while holding");
    assert_eq!(s.step(16.0), HoldPhase::Committed);
    assert_eq!(s.lit(), 20, "a committed ring is full");
    assert!(!s.needs_frame(), "committed asks for nothing");
    // A committed hold takes no second press until it is reset.
    assert_eq!(s.press(Some((100.0, 100.0))), HoldPhase::Committed);
    s.reset();
    assert_eq!(s.phase(), HoldPhase::Idle);
    assert_eq!(s.lit(), 0);
}

#[test]
fn half_way_lights_half_the_ring() {
    let mut s = holding();
    run(&mut s, 50.0, 18);
    assert_eq!(s.lit(), 10, "900 ms of 1800 lights 10 of 20");
    assert!((s.fill() - 0.5).abs() < 1e-6);
}

#[test]
fn a_release_drains_at_two_and_a_half_times_the_fill_rate() {
    let mut s = holding();
    run(&mut s, 50.0, 18); // 900 ms held
    assert_eq!(s.release(), HoldPhase::Releasing);
    s.step(50.0);
    assert_eq!(s.step(50.0), HoldPhase::Releasing);
    // 100 ms of letting go takes back 250 ms of hold: 650 ms left, 7 of 20 lit (not an instant reset).
    assert!((s.elapsed_ms() - 650.0).abs() < 1e-3, "{}", s.elapsed_ms());
    assert_eq!(s.lit(), 7);
    assert!(s.needs_frame(), "a frame each step while draining");
    // The rest drains in 260 ms more (650 / 2.5), then it is idle and asks for nothing.
    assert_eq!(run(&mut s, 20.0, 12), HoldPhase::Releasing);
    assert_eq!(run(&mut s, 20.0, 2), HoldPhase::Idle);
    assert_eq!(s.elapsed_ms(), 0.0);
    assert!(!s.needs_frame());
}

#[test]
fn pressing_again_while_it_drains_holds_on_from_where_it_was() {
    let mut s = holding();
    run(&mut s, 50.0, 18);
    s.release();
    s.step(40.0); // 900 - 100 = 800
    assert_eq!(s.press(None), HoldPhase::Holding);
    s.step(40.0);
    assert!((s.elapsed_ms() - 840.0).abs() < 1e-3, "{}", s.elapsed_ms());
}

#[test]
fn a_blur_or_a_hidden_window_lets_go_and_drains() {
    for abort in [HoldState::blur, HoldState::hidden, HoldState::cancel] {
        let mut s = holding();
        run(&mut s, 50.0, 10);
        assert_eq!(abort(&mut s), HoldPhase::Releasing);
        // Draining, never committing, however long it steps.
        assert_eq!(run(&mut s, 50.0, 40), HoldPhase::Idle);
    }
}

#[test]
fn an_unfocused_window_lets_go_only_on_the_wall_clock() {
    // The wall clock: a hold in a window that lost focus lets go; at rest, or with focus, nothing happens.
    assert!(lets_go_unfocused(false, HoldPhase::Holding, false));
    assert!(!lets_go_unfocused(false, HoldPhase::Holding, true));
    assert!(!lets_go_unfocused(false, HoldPhase::Idle, false));
    assert!(!lets_go_unfocused(false, HoldPhase::Releasing, false));
    // A manual clock (a host's script, as a capture's headless window, never the key window) keeps holding.
    assert!(!lets_go_unfocused(true, HoldPhase::Holding, false));
}

#[test]
fn a_pointer_that_drifts_past_ten_points_lets_go() {
    let mut s = holding();
    run(&mut s, 50.0, 4);
    // Within the tolerance (about 9.2 pt away): still holding.
    assert_eq!(s.moved((107.0, 106.0)), HoldPhase::Holding);
    // Past it (11 pt): released.
    assert_eq!(s.moved((111.0, 100.0)), HoldPhase::Releasing);
    // A keyboard hold has no origin, so a moving pointer does not end it.
    let mut keys = HoldState::new(HoldTuning::default());
    keys.press(None);
    assert_eq!(keys.moved((500.0, 500.0)), HoldPhase::Holding);
}

#[test]
fn escape_resets_at_once_while_holding_or_draining() {
    let mut s = holding();
    run(&mut s, 50.0, 10);
    assert_eq!(s.escape(), HoldPhase::Idle);
    assert_eq!(s.elapsed_ms(), 0.0);
    let mut d = holding();
    run(&mut d, 50.0, 10);
    d.release();
    assert_eq!(d.escape(), HoldPhase::Idle);
    // Escape at rest changes nothing.
    let mut idle = HoldState::new(HoldTuning::default());
    assert_eq!(idle.escape(), HoldPhase::Idle);
}

#[test]
fn a_long_gap_between_frames_counts_at_most_sixty_four_ms() {
    let mut s = holding();
    s.step(1000.0);
    assert_eq!(s.elapsed_ms(), 64.0);
    s.step(f32::NAN);
    s.step(-5.0);
    assert_eq!(
        s.elapsed_ms(),
        64.0,
        "a step that is not a time moves nothing"
    );
}

#[test]
fn reduced_motion_is_a_plain_confirm() {
    let mut s = HoldState::new(HoldTuning::default()).reduced(true);
    assert_eq!(s.press(Some((0.0, 0.0))), HoldPhase::Committed);
    assert!(!s.needs_frame(), "nothing animates");
}

#[test]
fn the_ring_starts_at_the_top_and_lights_clockwise() {
    let dots = ring_dots(20, 5, 40.0, 40.0, 2.0);
    assert_eq!(dots.len(), 20);
    assert_eq!(dots.iter().filter(|d| d.lit).count(), 5);
    assert!(dots[..5].iter().all(|d| d.lit), "the first five are lit");
    // The first dot is at the top center; the second to its right (clockwise on screen).
    assert!(
        (dots[0].x - 20.0).abs() < 1e-3 && dots[0].y < 10.0,
        "{:?}",
        dots[0]
    );
    assert!(dots[1].x > dots[0].x);
    // Every dot sits inside the box.
    assert!(dots.iter().all(|d| d.x - d.r >= -1e-3
        && d.x + d.r <= 40.0 + 1e-3
        && d.y - d.r >= -1e-3
        && d.y + d.r <= 40.0 + 1e-3));
}

#[test]
fn the_phase_has_a_word_for_a_screen_reader() {
    assert_eq!(HoldPhase::Idle.word(), "not held");
    assert_eq!(HoldPhase::Holding.word(), "holding");
    assert_eq!(HoldPhase::Releasing.word(), "letting go");
    assert_eq!(HoldPhase::Committed.word(), "confirmed");
}

use super::*;

/// Drags `pages` over `secs` in 120 Hz steps from `t0`, answering the time of the last step.
fn drag(deck: &mut FlingDeck, pages: f64, secs: f64, t0: f64) -> f64 {
    let steps = ((secs * 120.0).round() as usize).max(1);
    deck.grab(t0);
    let mut t = t0;
    for _ in 0..steps {
        t += secs / steps as f64;
        deck.drag_by(pages / steps as f64, t);
    }
    t
}

fn settle(deck: &FlingDeck, from: f64) -> f64 {
    let mut t = from;
    while deck.needs_frame(t) {
        t += 1.0 / 120.0;
        assert!(t - from < 5.0, "the deck settles within five seconds");
    }
    t
}

#[test]
fn a_slow_drag_past_half_a_page_lands_on_the_next_page() {
    let mut deck = FlingDeck::new(4);
    let t = drag(&mut deck, 0.62, 1.2, 0.0);
    let held = t + 0.3; // the hand stops, then lets go: no speed left
    assert_eq!(deck.release(held), 1);
    let rest = settle(&deck, held);
    assert_eq!(deck.position(rest), 1.0);
    assert_eq!(deck.page(rest), 1);
}

#[test]
fn a_slow_drag_short_of_half_a_page_springs_back() {
    let mut deck = FlingDeck::new(4);
    let t = drag(&mut deck, 0.38, 1.2, 0.0);
    assert_eq!(deck.release(t + 0.3), 0);
    let rest = settle(&deck, t + 0.3);
    assert_eq!(deck.position(rest), 0.0);
}

#[test]
fn a_quick_flick_of_a_tenth_of_a_page_lands_on_the_next_page() {
    let mut deck = FlingDeck::new(4);
    let t = drag(&mut deck, 0.1, 0.03, 0.0);
    assert_eq!(deck.release(t), 1, "a flick carries");
}

#[test]
fn a_hard_fling_crosses_pages_and_stops_at_the_end() {
    let mut deck = FlingDeck::new(4);
    let t = drag(&mut deck, 0.9, 0.05, 0.0);
    let page = deck.release(t);
    assert!(page >= 2, "a hard fling skips a page, landed on {page}");
    let rest = settle(&deck, t);
    assert!(deck.position(rest) <= 3.0);
    let mut back = FlingDeck::new(4);
    let t = drag(&mut back, -0.5, 0.04, 0.0);
    assert_eq!(back.release(t), 0, "never before the first page");
}

#[test]
fn a_drag_past_an_end_stretches_but_never_past_the_band() {
    let mut deck = FlingDeck::new(3);
    drag(&mut deck, -5.0, 0.5, 0.0);
    let at = deck.position(0.5);
    assert!(at < 0.0 && at > -STRETCH, "stretched to {at}");
}

#[test]
fn keys_step_a_page_and_stack() {
    let mut deck = FlingDeck::new(5);
    assert_eq!(deck.step(1, 0.0), 1);
    assert_eq!(
        deck.step(1, 0.05),
        2,
        "a second press mid-flight goes one further"
    );
    let rest = settle(&deck, 0.05);
    assert_eq!(deck.position(rest), 2.0);
    assert_eq!(deck.step(-9, rest), 0);
}

#[test]
fn a_resting_deck_asks_for_no_frame() {
    let mut deck = FlingDeck::new(3);
    assert!(!deck.needs_frame(0.0));
    deck.step(1, 0.0);
    assert!(deck.needs_frame(0.01));
    let rest = settle(&deck, 0.0);
    assert!(!deck.needs_frame(rest + 10.0));
}

#[test]
fn a_throw_in_flight_is_caught_where_it_is() {
    let mut deck = FlingDeck::new(4);
    deck.step(1, 0.0);
    let mid = deck.position(0.04);
    deck.grab(0.04);
    assert_eq!(deck.position(0.04), mid);
    assert!(!deck.needs_frame(0.2));
}

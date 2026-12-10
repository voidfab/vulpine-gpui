//! The risk tiers, the grants and the card's node, without a window.

use std::time::Duration;

use gpui::{Modifiers, Role};

use super::*;
use crate::a11y::read_back;

fn cmd() -> Modifiers {
    Modifiers {
        platform: true,
        ..Modifiers::default()
    }
}

fn plan() -> Plan {
    Plan {
        id: "stop".into(),
        title: "Stop the gateway".into(),
        words: "Stop the gateway's job: every session ends.".into(),
        confirm: "Confirm stop".into(),
    }
}

#[test]
fn a_plain_return_answers_no_card_only_its_focused_button() {
    let none = Modifiers::default();
    for risk in [Risk::Low, Risk::Medium, Risk::High] {
        assert_eq!(
            risk.answer("enter", none),
            None,
            "{risk:?}: Return is the focused button's"
        );
        assert_eq!(
            risk.answer("enter", cmd()),
            Some(Answer::Confirm),
            "{risk:?}"
        );
        assert_eq!(risk.answer("escape", none), Some(Answer::Keep), "{risk:?}");
        assert_eq!(risk.answer("a", cmd()), None);
    }
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    assert_eq!(Risk::High.answer("enter", shift), None);
    assert!(
        !Risk::High.keyboard_press_confirms(),
        "a High Confirm refuses Return and Space"
    );
    assert!(Risk::Low.keyboard_press_confirms() && Risk::Medium.keyboard_press_confirms());
}

#[test]
fn only_low_offers_a_standing_yes() {
    assert_eq!(Risk::Low.scopes(), &[Scope::Once, Scope::For(A_WHILE)]);
    assert_eq!(Risk::Medium.scopes(), &[Scope::Once]);
    assert_eq!(Risk::High.scopes(), &[Scope::Once]);
    let now = Now::current();
    let mut g = Grants::new();
    assert!(!g.grant(
        "admin_gateway_service",
        Risk::High,
        Scope::For(A_WHILE),
        now
    ));
    assert!(
        !g.grant("x", Risk::Low, Scope::Once, now),
        "once: nothing stands"
    );
    assert!(
        !g.grant("x", Risk::Low, Scope::Always, now),
        "a scope the risk does not offer"
    );
    assert!(g.grant("x", Risk::Low, Scope::For(A_WHILE), now));
    assert!(g.allows("x", now) && !g.allows("y", now));
}

#[test]
fn a_grant_counts_down_in_minutes_and_ends() {
    let t0 = Now::current();
    let g = Grant::new(Scope::For(A_WHILE), t0).unwrap();
    assert_eq!(g.words(t0), "allowed for 15 min");
    assert_eq!(
        g.words(t0.after(Duration::from_secs(60))),
        "allowed for 14 min"
    );
    assert_eq!(
        g.words(t0.after(Duration::from_secs(61))),
        "allowed for 14 min",
        "13 min 59 s left reads 14"
    );
    assert_eq!(
        g.words(t0.after(Duration::from_secs(120))),
        "allowed for 13 min"
    );
    assert_eq!(
        g.words(t0.after(Duration::from_secs(14 * 60 + 30))),
        "allowed for under a minute"
    );
    assert!(!g.live(t0.after(A_WHILE)));
    assert_eq!(g.words(t0.after(A_WHILE)), "no longer allowed");
    let wait = g.next_change(t0.after(Duration::from_secs(90))).unwrap();
    assert!(
        (wait.as_secs_f64() - 30.0).abs() < 0.01,
        "the next minute, got {wait:?}"
    );
    assert_eq!(g.next_change(t0.after(A_WHILE)), None);
    let s = Grant::new(Scope::Session, t0).unwrap();
    assert_eq!(
        (s.words(t0), s.next_change(t0)),
        ("allowed this session".to_string(), None)
    );
    assert_eq!(Grant::new(Scope::Once, t0), None);
}

#[test]
fn a_sleep_that_stops_the_monotonic_clock_still_ends_the_grant() {
    let t0 = Now::current();
    let g = Grant::new(Scope::For(A_WHILE), t0).unwrap();
    // The lid closed for an hour: the monotonic clock moved a second, the wall clock an hour.
    let woke = Now {
        at: t0.at + Duration::from_secs(1),
        wall: t0.wall + Duration::from_secs(3600),
    };
    assert!(!g.live(woke), "both clocks must say it stands");
    assert_eq!(g.words(woke), "no longer allowed");
    let mut all = Grants::new();
    all.grant("a", Risk::Low, Scope::For(A_WHILE), t0);
    all.grant("b", Risk::Low, Scope::For(A_WHILE), t0);
    assert_eq!(all.live(t0).len(), 2);
    assert!(all.live(woke).is_empty());
    assert_eq!(all.revoke_all(), 2);
    assert!(all.live(t0).is_empty());
}

#[test]
fn revoke_and_prune_end_grants() {
    let t0 = Now::current();
    let mut g = Grants::new();
    g.grant("a", Risk::Low, Scope::For(A_WHILE), t0);
    g.grant("b", Risk::Low, Scope::For(Duration::from_secs(60 * 15)), t0);
    assert!(g.revoke("a"));
    assert!(!g.revoke("a"));
    assert!(!g.allows("a", t0));
    assert!(g.next_change(t0).is_some());
    assert!(g.prune(t0.after(A_WHILE)));
    assert_eq!(g, Grants::new());
    assert_eq!(g.next_change(t0), None, "no grant: no redraw");
}

#[test]
fn the_card_says_its_risk_and_its_keys_to_a_screen_reader() {
    let high = read_back(risk_card(
        "c",
        &plan(),
        Risk::High,
        false,
        |_, _, _| {},
        |_, _| {},
    ))
    .expect("a node");
    assert_eq!(
        (high.role(), high.label()),
        (Role::Region, Some("Stop the gateway"))
    );
    assert_eq!(high.value(), Some("asking, high risk"));
    let said = high.description().unwrap_or_default();
    assert!(said.starts_with("High risk"), "{said}");
    assert!(said.contains(super::super::NOTHING_SENT_YET), "{said}");
    assert!(said.ends_with(Risk::High.keys()), "{said}");
    let low = read_back(risk_card(
        "c",
        &plan(),
        Risk::Low,
        true,
        |_, _, _| {},
        |_, _| {},
    ))
    .expect("a node");
    assert_eq!(low.value(), Some("sending, low risk"));
}

#[test]
fn the_folded_grant_is_one_status_line_with_its_time_left() {
    let t0 = Now::current();
    let g = Grant::new(Scope::For(A_WHILE), t0).unwrap();
    let node = read_back(folded_grant(
        "f",
        "Camera moves",
        &g,
        t0.after(Duration::from_secs(60)),
        |_, _| {},
    ))
    .expect("a node");
    assert_eq!(node.role(), Role::Status);
    assert_eq!(node.value(), Some("allowed for 14 min"));
    assert_eq!(node.description(), Some("Camera moves: allowed for 14 min"));
}

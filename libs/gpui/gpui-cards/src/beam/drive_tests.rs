//! The beam's clock as plain numbers: it fades in and out on CSS ease in upstream's times, travels at one lap a
//! lap_seconds, slows to a still glow after its laps (and then asks for nothing), comes to exact rest when off, and
//! under Reduce Motion stands still and fades at once.

use super::*;

const DT: f32 = 1.0 / 60.0;

fn run(d: &mut Circuit, seconds: f32) -> usize {
    let mut frames = 0;
    let mut t = 0.0;
    while t < seconds {
        if d.needs_frame() {
            frames += 1;
        }
        d.step(DT);
        t += DT;
    }
    frames
}

#[test]
fn at_rest_it_asks_nothing() {
    let mut d = Circuit::new(2.0, false);
    assert!(d.at_rest());
    assert!(!d.needs_frame());
    assert_eq!(run(&mut d, 1.0), 0);
    assert_eq!(d.fade(), 0.0);
}

#[test]
fn it_fades_in_on_css_ease_and_travels() {
    let mut d = Circuit::new(2.0, false);
    d.set_on(true);
    assert!(d.needs_frame());
    let start = d.turn();
    for _ in 0..18 {
        d.step(DT);
    }
    let mid = d.fade();
    assert!(mid > 0.5 && mid < 1.0, "ease is front-loaded: {mid}");
    run(&mut d, 0.4);
    assert_eq!(d.fade(), 1.0);
    // a lap of 2 s: one second after switching on, half a turn on
    let mut d = Circuit::new(2.0, false);
    d.set_on(true);
    for _ in 0..60 {
        d.step(DT);
    }
    let moved = fract(d.turn() - start);
    assert!((moved - 0.5).abs() < 0.01, "{moved}");
    assert!(d.hue_seconds() > 0.99);
}

#[test]
fn after_its_laps_it_holds_still_and_asks_nothing() {
    let mut d = Circuit::new(1.0, false).with_max_laps(Some(2.0));
    d.set_on(true);
    let frames = run(&mut d, 6.0);
    assert!(d.held(), "slowed to a still glow");
    assert!(!d.needs_frame());
    assert!(frames > 120 && frames < 360, "{frames}");
    assert_eq!(d.fade(), 1.0, "still lit");
    let turn = d.turn();
    assert_eq!(run(&mut d, 2.0), 0, "held asks nothing");
    assert_eq!(d.turn(), turn);
    // a replay travels the laps again without a fade
    d.restart();
    assert!(d.needs_frame());
    assert_eq!(d.fade(), 1.0);
    run(&mut d, 6.0);
    assert!(d.held());
    // switched on again, it travels again
    d.set_on(false);
    run(&mut d, 1.0);
    assert!(d.at_rest());
    d.set_on(true);
    assert!(d.needs_frame());
}

#[test]
fn off_it_fades_out_to_exact_rest() {
    let mut d = Circuit::new(2.0, false);
    d.set_on(true);
    run(&mut d, 1.0);
    d.set_on(false);
    let frames = run(&mut d, 2.0);
    assert!(d.at_rest());
    assert_eq!(d.fade(), 0.0);
    assert!((29..=32).contains(&frames), "a 0.5 s fade: {frames}");
    assert_eq!(run(&mut d, 1.0), 0);
}

#[test]
fn reduce_motion_is_a_still_glow() {
    let mut d = Circuit::new(2.0, true);
    d.set_on(true);
    assert_eq!(d.fade(), 1.0, "at once");
    assert!(!d.needs_frame());
    let turn = d.turn();
    assert_eq!(turn, Circuit::STILL_TURN);
    assert_eq!(run(&mut d, 2.0), 0);
    assert_eq!(d.turn(), turn);
    assert_eq!(d.hue_seconds(), 0.0);
    d.set_on(false);
    assert!(d.at_rest(), "gone at once");
    // turned on mid-travel, the beam stops where Reduce Motion stands it
    let mut d = Circuit::new(2.0, false);
    d.set_on(true);
    run(&mut d, 0.7);
    d.set_reduced(true);
    assert!(!d.needs_frame());
    assert_eq!(d.turn(), Circuit::STILL_TURN);
}

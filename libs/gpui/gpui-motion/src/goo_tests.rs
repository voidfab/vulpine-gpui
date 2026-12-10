//! The goo's motion, without a window: the trail at rest and after a move, the substep fix (one step of 1 s is sixty of
//! 1/60 s), the droplet strung out behind a moving body, a stall resumed on the wall clock, the jelly's lead and
//! corners, and the drip's split and return.

use super::*;

fn chip(x: f32) -> Blob {
    Blob::rect(x, 10.0, 60.0, 24.0, 12.0)
}

/// Steps `trail` at 60 Hz until it rests (at most `max` seconds); the seconds it took.
fn settle(trail: &mut Trail, max: f64) -> f64 {
    let mut t = 0.0;
    while !trail.is_settled() && t < max {
        trail.step(1.0 / 60.0);
        t += 1.0 / 60.0;
    }
    t
}

#[test]
fn a_trail_at_rest_puts_every_satellite_on_the_body() {
    let mut trail = Trail::new(chip(0.0));
    assert!(trail.is_settled());
    for d in trail.drops() {
        assert_eq!(d.center, trail.body().center, "{d:?}");
        assert_eq!(d.radius, 0.0);
    }
    trail.set_target(chip(180.0));
    assert!(!trail.is_settled(), "a move wakes it");
    let took = settle(&mut trail, 5.0);
    assert!(trail.is_settled(), "it rests within 5 s (took {took:.2} s)");
    assert_eq!(
        trail.body(),
        chip(180.0),
        "at rest the body is the target exactly"
    );
    for d in trail.drops() {
        assert_eq!(d.center, chip(180.0).center, "{d:?}");
        assert_eq!(d.radius, 0.0);
    }
    // Rest is for good: more steps change nothing.
    let before = trail;
    trail.step(1.0 / 60.0);
    assert_eq!(trail, before);
}

#[test]
fn one_step_of_a_second_is_sixty_steps_of_a_sixtieth() {
    for (from, to, dt) in [(0.0, 200.0, 1.0), (0.0, 40.0, 0.25), (300.0, 0.0, 0.5)] {
        let mut once = Trail::new(chip(from));
        once.set_target(chip(to));
        let mut many = once;
        once.step(dt);
        let n = (dt * 60.0).round() as usize;
        for _ in 0..n {
            many.step(1.0 / 60.0);
        }
        assert_eq!(once, many, "{from} -> {to} over {dt} s");
        assert_eq!(once.body(), many.body());
        assert_eq!(once.drops(), many.drops());
    }
    assert_eq!(substeps(1.0), (60, 1.0 / 60.0));
    assert_eq!(substeps(1.0 / 60.0), (1, 1.0 / 60.0));
    assert_eq!(substeps(0.0), (0, 0.0));
    assert_eq!(substeps(f64::NAN), (0, 0.0));
}

#[test]
fn a_moving_body_strings_a_droplet_behind_it() {
    let mut trail = Trail::new(chip(0.0));
    trail.set_target(chip(240.0));
    for _ in 0..6 {
        trail.step(1.0 / 60.0);
    }
    let body = trail.body();
    let [tail, a, b] = trail.drops();
    assert!(trail.speed() > 140.0, "it moves: {}", trail.speed());
    assert!(tail.radius > 1.0, "a tail: {tail:?}");
    assert!(
        tail.center[0] < body.center[0],
        "behind it: {tail:?} vs {body:?}"
    );
    assert!(
        a.radius < tail.radius && b.radius < a.radius,
        "the mid-droplets taper: {tail:?} {a:?} {b:?}"
    );
    assert!(
        body.size[0] > chip(0.0).size[0] && body.size[1] < chip(0.0).size[1],
        "it stretches along its motion: {body:?}"
    );
    assert!(
        body.size[0] <= chip(0.0).size[0] * (1.0 + Rubber::DEFAULT.stretch as f32) + 1e-3,
        "within the cap: {body:?}"
    );
}

#[test]
fn a_stall_resumes_on_the_wall_clock() {
    // Two seconds in one frame (a stalled window) lands where two seconds at 60 Hz land: at rest, not in slow motion.
    let mut trail = Trail::new(chip(0.0));
    trail.set_target(chip(200.0));
    trail.step(2.0);
    assert!(trail.is_settled());
    assert_eq!(trail.body(), chip(200.0));
}

#[test]
fn land_rests_at_once() {
    let mut trail = Trail::new(chip(0.0));
    trail.set_target(chip(100.0));
    trail.step(1.0 / 60.0);
    trail.land(chip(100.0));
    assert!(trail.is_settled());
    assert_eq!(trail.body(), chip(100.0));
    assert!(trail.drops().iter().all(|d| d.radius == 0.0));
}

#[test]
fn the_jelly_leads_with_its_mass_and_rounds_its_corners() {
    let pill = Blob::rect(100.0, 300.0, 120.0, 40.0, 20.0);
    let sheet = Blob::rect(20.0, 40.0, 280.0, 300.0, 28.0);
    let mut jelly = Evolve::new(pill);
    jelly.set_target(sheet);
    let mut seen_round = false;
    let mut led = false;
    for _ in 0..12 {
        jelly.step(1.0 / 60.0);
        let b = jelly.blob();
        let centre_share = (b.center[1] - pill.center[1]) / (sheet.center[1] - pill.center[1]);
        let size_share = (b.size[1] - pill.size[1]) / (sheet.size[1] - pill.size[1]);
        if centre_share > size_share + 0.05 {
            led = true;
        }
        // Mid-morph the corners run rounder than the sheet's.
        if b.radius > sheet.radius + 4.0 {
            seen_round = true;
        }
    }
    assert!(led, "the mass's centre leads the size");
    assert!(seen_round, "the corners run droplet-round mid-morph");
    let mut t = 0.0;
    while !jelly.is_settled() && t < 5.0 {
        jelly.step(1.0 / 60.0);
        t += 1.0 / 60.0;
    }
    assert!(jelly.is_settled(), "it rests within 5 s");
    assert_eq!(jelly.blob(), sheet, "exactly the sheet at rest");
    assert_eq!(jelly.corner_progress(), 1.0);
    assert_eq!(jelly.motion(), 0.0);
}

#[test]
fn the_drip_splits_off_and_is_taken_back() {
    let mut drip = Drip::new(18.0, 6.0, 0.5);
    let anchor = [100.0, 32.0];
    assert!(!drip.needs_frame(0.0), "never started: nothing");
    assert_eq!(drip.drop_at(anchor, 0.0), None);
    drip.start(1.0);
    assert!(drip.needs_frame(1.0));
    let out = drip.drop_at(anchor, 1.35).expect("out");
    assert!(out.center[1] > anchor[1] + 12.0, "it fell: {out:?}");
    assert!(out.radius > 5.0, "it swelled: {out:?}");
    let mut t = 1.5;
    while drip.needs_frame(t) && t < 6.0 {
        t += 1.0 / 60.0;
    }
    assert!(!drip.needs_frame(t), "taken back by {t:.2} s");
    assert!(t < 3.5, "within two seconds of the hold ({t:.2})");
    assert_eq!(drip.drop_at(anchor, t), None, "nothing left at rest");
    drip.start(10.0);
    drip.stop();
    assert!(!drip.needs_frame(10.1), "a stopped drip is gone at once");
}

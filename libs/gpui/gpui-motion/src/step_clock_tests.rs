use super::*;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn the_step_clock_cuts_a_stall_and_a_pin_names_the_moment() {
    let t0 = Instant::now();
    let mut clock = StepClock::new();
    assert_eq!(
        clock.tick(t0),
        Duration::ZERO,
        "the first tick takes no step"
    );
    assert_eq!(clock.tick(t0 + ms(16)), ms(16));
    assert_eq!(
        clock.tick(t0 + ms(316)),
        STEP_CAP,
        "a 300 ms stall costs one capped step"
    );
    assert_eq!(clock.now(), ms(66));
    clock.pin(ms(500));
    assert_eq!(clock.tick(t0 + ms(900)), Duration::ZERO);
    assert_eq!(clock.now(), ms(500));
}

#[test]
fn motion_moves_one_capped_step_over_a_stall_while_the_age_stays_true() {
    // A fade, a pass or a grow-in on the motion clock moves 16 ms, then one 50 ms step over a
    // 300 ms stall, not 300 ms; the age clock reads the whole 316 ms.
    let t0 = Instant::now();
    let mut clocks = Clocks::new();
    assert_eq!(clocks.motion_at(t0), 0.0);
    assert!((clocks.motion_at(t0 + ms(16)) - 0.016).abs() < 1e-9);
    let motion = clocks.motion_at(t0 + ms(316));
    assert!(
        (motion - 0.066).abs() < 1e-9,
        "motion after a stall: {motion}"
    );
    let age = clocks.age_at(t0 + ms(316));
    assert!((age - 0.316).abs() < 1e-9, "age after a stall: {age}");
}

#[test]
fn an_age_read_after_an_idle_window_is_the_whole_idle_time() {
    // A state stamped on the age clock, then ten minutes with nothing drawn: it reads ten minutes old, while motion
    // moved one capped step.
    let t0 = Instant::now();
    let mut clocks = Clocks::new();
    let stamped = clocks.age_at(t0);
    let motion_then = clocks.motion_at(t0);
    let later = t0 + Duration::from_secs(600);
    assert!((clocks.age_at(later) - stamped - 600.0).abs() < 1e-9);
    assert!((clocks.motion_at(later) - motion_then - 0.05).abs() < 1e-9);
}

#[test]
fn a_hold_pins_both_and_motion_resumes_where_it_stood() {
    let t0 = Instant::now();
    let mut clocks = Clocks::new();
    clocks.motion_at(t0);
    clocks.motion_at(t0 + ms(40));
    clocks.hold(Some(2.5));
    assert_eq!(clocks.motion_at(t0 + ms(80)), 2.5);
    assert_eq!(clocks.age_at(t0 + ms(80)), 2.5);
    assert_eq!(clocks.held(), Some(2.5));
    clocks.hold(None);
    // The first read after the hold takes no step: the held time does not count.
    assert!((clocks.motion_at(t0 + ms(5_000)) - 0.04).abs() < 1e-9);
    assert!((clocks.motion_at(t0 + ms(5_010)) - 0.05).abs() < 1e-9);
    assert!((clocks.age_at(t0 + ms(5_010)) - 5.01).abs() < 1e-9);
}

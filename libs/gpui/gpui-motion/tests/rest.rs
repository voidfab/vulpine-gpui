//! The two claims the native views lean on (the first test): a settled spring asks for no frame, and a spring
//! retargeted mid-flight hands its velocity over without a jump.

use vulpine_gpui_motion::{Spring, SpringConfig, Stepper, Wake};

const FRAME: f64 = 1.0 / 120.0;

#[test]
fn settled_spring_needs_no_frame() {
    let mut stepper = Stepper::new(false);
    stepper.set("orb", 0.0);
    stepper.spring_to("orb", 100.0, SpringConfig::default(), 0.0);
    assert!(
        stepper.needs_frame(),
        "a spring that has to travel asks for a frame"
    );
    assert_eq!(stepper.next_wake(), Wake::Frame);

    let mut now = 0.0;
    let mut frames = 0;
    while stepper.needs_frame() {
        now += FRAME;
        stepper.step(now);
        frames += 1;
        assert!(frames < 10_000, "the default spring settles");
    }
    assert_eq!(
        stepper.value("orb"),
        Some(100.0),
        "a settled value snaps exactly to its target"
    );
    assert_eq!(stepper.velocity("orb"), Some(0.0));
    assert_eq!(stepper.next_wake(), Wake::Idle);

    // Five seconds of a 120 Hz host after the settle: not one frame is asked for.
    let mut asked = 0;
    for _ in 0..600 {
        now += FRAME;
        if stepper.needs_frame() {
            asked += 1;
        }
        stepper.step(now);
    }
    assert_eq!(asked, 0);
}

#[test]
fn spring_that_starts_at_rest_on_target_needs_no_frame() {
    let mut stepper = Stepper::new(false);
    stepper.set("dot", 3.0);
    stepper.spring_to("dot", 3.0, SpringConfig::default(), 0.0);
    assert!(!stepper.needs_frame());
    assert_eq!(stepper.next_wake(), Wake::Idle);
}

#[test]
fn retarget_hands_velocity_over_without_a_jump() {
    let config = SpringConfig::new(170.0, 26.0);
    let mut spring = Spring::new(0.0, 100.0, 0.0, config, 0.0);
    let t = 0.12;
    let (x_before, v_before) = (spring.position(t), spring.velocity(t));
    assert!(
        v_before > 50.0,
        "mid-flight, moving fast toward 100: {v_before}"
    );

    spring.retarget(-40.0, t);
    assert!(
        (spring.position(t) - x_before).abs() < 1e-9,
        "no jump in position"
    );
    assert!(
        (spring.velocity(t) - v_before).abs() < 1e-9,
        "the velocity is handed over"
    );
    assert_eq!(spring.target(), -40.0);

    // The handed-over velocity carries the value on toward the old target for a moment before it turns back.
    assert!(spring.position(t + 0.01) > x_before);
    let mut now = t;
    while !spring.is_settled(now) {
        now += FRAME;
        assert!(now < 30.0);
    }
    assert!((spring.position(now) + 40.0).abs() <= config.rest_delta);
}

#[test]
fn stepper_retarget_keeps_value_and_velocity_continuous() {
    let mut stepper = Stepper::new(false);
    stepper.set("scroll", 0.0);
    stepper.spring_to("scroll", 500.0, SpringConfig::default(), 0.0);
    stepper.step(0.1);
    let (x, v) = (
        stepper.value("scroll").unwrap(),
        stepper.velocity("scroll").unwrap(),
    );
    stepper.spring_to("scroll", 800.0, SpringConfig::default(), 0.1);
    assert!((stepper.value("scroll").unwrap() - x).abs() < 1e-9);
    assert!((stepper.velocity("scroll").unwrap() - v).abs() < 1e-9);
    stepper.step(0.1);
    assert!((stepper.value("scroll").unwrap() - x).abs() < 1e-9);
}

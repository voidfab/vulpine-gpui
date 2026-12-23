//! The kit's two clocks on the real wall clock: the motion clock every fade, shimmer and
//! grow-in plays on cuts a stall to one 50 ms step, so nothing lands at its end in one frame after the window stalled,
//! while the age clock (a state's age, a host's stamp) moves the whole stall, so an age stays true across an idle
//! window. One test in its own binary: the clocks are process-wide, and a held clock elsewhere would stand in.

use std::time::Duration;

use vulpine_gpui_components::presence;

#[test]
fn a_stall_costs_motion_one_capped_step_and_the_age_clock_the_whole_stall() {
    presence::hold_clock(None);
    let (motion, age) = (presence::motion_secs(), presence::clock_secs());
    std::thread::sleep(Duration::from_millis(300));
    let (motion_after, age_after) = (presence::motion_secs(), presence::clock_secs());
    let moved = motion_after - motion;
    assert!(
        (0.0..=0.050_001).contains(&moved),
        "a 300 ms stall moved the motion clock {moved:.3} s, not one 50 ms step"
    );
    assert!(
        age_after - age >= 0.3,
        "the age clock moved {:.3} s over a 300 ms stall",
        age_after - age
    );
    // Held, both read the held moment; let go, motion runs on from where it stood (the held time does not count).
    presence::hold_clock(Some(42.0));
    assert_eq!(
        (presence::motion_secs(), presence::clock_secs()),
        (42.0, 42.0)
    );
    std::thread::sleep(Duration::from_millis(120));
    presence::hold_clock(None);
    let resumed = presence::motion_secs() - motion_after;
    assert!(
        (0.0..0.050_001).contains(&resumed),
        "motion after a hold jumped {resumed:.3} s"
    );
}

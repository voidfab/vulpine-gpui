//! The exact frame clock: a frame period is a rational number of seconds, so a frame index never drifts.

use vulpine_gpui_motion::Tick;

#[test]
fn at_24_fps_the_frame_index_at_1000_s_is_exactly_24000() {
    let tick = Tick::fps(24);
    assert_eq!(tick.frame_at_ms(1_000_000), 24_000);
    // The truncated 41 ms period it replaces drifts 16 ms a second: 24390 frames, 366 too many.
    assert_eq!(1_000_000 / 41, 24_390);
}

#[test]
fn a_frame_starts_on_the_millisecond_it_is_first_due() {
    let tick = Tick::fps(24);
    // Frame 1 is due at 41.67 ms: the first whole millisecond is 42.
    assert_eq!(tick.start_ms(1), 42);
    assert_eq!(tick.frame_at_ms(41), 0);
    assert_eq!(tick.frame_at_ms(42), 1);
    // The next boundary after any instant is the start of the frame after the one showing.
    assert_eq!(tick.next_boundary_ms(0), 42);
    assert_eq!(tick.next_boundary_ms(42), 84);
    // 24 frames are one second, to the millisecond.
    assert_eq!(tick.start_ms(24), 1_000);
    assert_eq!(tick.span_ms(24), 1_000);
}

#[test]
fn a_period_in_milliseconds_and_in_a_rational_of_seconds() {
    assert_eq!(Tick::from_ms(40).frame_at_ms(1_000), 25);
    // An APNG delay of 1/24 s and one of 2/48 s are the same clock.
    assert_eq!(Tick::from_delay(1, 24), Tick::from_delay(2, 48));
    assert_eq!(Tick::from_delay(1, 24), Tick::fps(24));
    // A zero denominator reads as 100 (the APNG rule); a delay under the 10 ms floor is the floor.
    assert_eq!(Tick::from_delay(3, 0), Tick::from_delay(3, 100));
    assert_eq!(Tick::from_delay(1, 1000), Tick::from_ms(10));
    assert_eq!(Tick::from_delay(0, 100), Tick::from_ms(10));
}

#[test]
fn the_span_of_n_frames_is_exact_in_seconds() {
    let tick = Tick::fps(24);
    assert_eq!(tick.span_s(24), 1.0);
    assert_eq!(tick.span_s(48_000), 2_000.0);
    assert!((Tick::fps(30).span_s(1) - 1.0 / 30.0).abs() < 1e-15);
}

//! The bars and caps match at 30 and 60 fps, a cap hangs before it falls, a bar falls at its rate, and everything comes
//! to rest exactly (0 frames at rest).

use super::*;

/// A fixed burst: a rising chord over 8 bins for 0.2 s, then silence.
fn burst(t: f32) -> [f32; 8] {
    if t < 0.2 {
        std::array::from_fn(|i| 0.3 + 0.08 * i as f32)
    } else {
        [0.0; 8]
    }
}

/// Runs the burst at `fps` for `seconds` and returns (bars, caps) every 1/30 s.
fn run(fps: u32, seconds: f32) -> Vec<(Vec<f32>, Vec<f32>)> {
    let mut b = Ballistics::new(0.5, 0.05);
    let dt = 1.0 / fps as f32;
    let per_sample = fps / 30;
    let frames = (seconds * fps as f32).round() as u32;
    let mut out = Vec::new();
    for f in 0..frames {
        b.step(&burst(f as f32 * dt), dt);
        if (f + 1) % per_sample == 0 {
            out.push((b.bars().to_vec(), b.caps().to_vec()));
        }
    }
    out
}

#[test]
fn caps_match_at_30_and_60_fps() {
    let slow = run(30, 2.0);
    let fast = run(60, 2.0);
    assert_eq!(slow.len(), fast.len());
    let mut worst = 0.0_f32;
    for ((bars30, caps30), (bars60, caps60)) in slow.iter().zip(&fast) {
        for i in 0..8 {
            worst = worst.max((bars30[i] - bars60[i]).abs());
            worst = worst.max((caps30[i] - caps60[i]).abs());
        }
    }
    assert!(worst < 1e-3, "30 and 60 fps differ by {worst}");
    // and at 120 fps too
    let faster = run(120, 2.0);
    for ((_, caps60), (_, caps120)) in fast.iter().zip(&faster) {
        for i in 0..8 {
            assert!((caps60[i] - caps120[i]).abs() < 1e-3);
        }
    }
}

#[test]
fn a_bar_jumps_up_at_once_and_falls_at_its_rate() {
    let mut b = Ballistics::new(0.5, 0.05);
    b.step(&[0.8], 1.0 / 60.0);
    assert_eq!(b.bars(), &[0.8], "instant attack");
    // falloff 0.5 -> 0.5/16 a reference frame -> 1.875 a second
    b.step(&[0.0], 0.1);
    assert!(
        (b.bars()[0] - (0.8 - 0.1875)).abs() < 1e-5,
        "{}",
        b.bars()[0]
    );
}

#[test]
fn a_cap_hangs_before_it_falls_with_no_hold_timer() {
    let mut b = Ballistics::new(4.0, 0.05);
    b.step(&[1.0], 1.0 / 60.0);
    let mut drops = Vec::new();
    let mut last = b.caps()[0];
    for _ in 0..40 {
        b.step(&[0.0], 1.0 / 60.0);
        let cap = b.caps()[0];
        drops.push(last - cap);
        last = cap;
    }
    // the bar is long gone; the cap's first frames barely move, then each frame drops further than the one before
    assert!(drops[0] < 0.004, "{drops:?}");
    assert!(drops.windows(2).take(25).all(|w| w[1] > w[0]), "{drops:?}");
    assert!(b.caps()[0] >= b.bars()[0]);
}

#[test]
fn a_cap_never_sits_under_its_bar() {
    let mut b = Ballistics::new(0.3, 0.2);
    for f in 0..600 {
        let t = f as f32 / 60.0;
        let v = (0.5 + 0.5 * (t * 7.0).sin()) * if (f / 90) % 2 == 0 { 1.0 } else { 0.2 };
        b.step(&[v, 1.0 - v], 1.0 / 60.0);
        for i in 0..2 {
            assert!(b.caps()[i] >= b.bars()[i], "frame {f}");
        }
    }
}

#[test]
fn everything_comes_to_rest_exactly() {
    let mut b = Ballistics::new(0.5, 0.05);
    assert!(b.at_rest(), "nothing yet");
    b.step(&burst(0.0), 1.0 / 60.0);
    assert!(!b.at_rest());
    let mut frames = 0;
    while !b.at_rest() {
        b.step(&[0.0; 8], 1.0 / 60.0);
        frames += 1;
        assert!(frames < 600, "never rests");
    }
    // under two seconds, and a step at rest leaves it at rest
    assert!(frames < 120, "{frames} frames");
    b.step(&[0.0; 8], 1.0 / 60.0);
    assert!(b.at_rest());
    assert!(b.bars().iter().chain(b.caps()).all(|&h| h == 0.0));
}

#[test]
fn the_bins_follow_the_values_and_bad_input_is_read_as_silence() {
    let mut b = Ballistics::new(0.5, 0.05);
    b.step(&[0.5, f32::NAN, 2.0], 1.0 / 60.0);
    assert_eq!(b.bars(), &[0.5, 0.0, 1.0]);
    b.step(&[0.1], f32::INFINITY);
    assert_eq!(b.bars().len(), 1);
    b.clear();
    assert!(b.at_rest());
}

#[test]
fn colour_is_a_function_of_height_and_the_backdrop_shows_it() {
    let ramp = Ramp::new(&[(1.0, [1.0, 0.0, 0.0, 1.0]), (0.0, [0.0, 1.0, 0.0, 1.0])]);
    assert_eq!(ramp.at(0.0), [0.0, 1.0, 0.0, 1.0]);
    assert_eq!(ramp.at(1.0), [1.0, 0.0, 0.0, 1.0]);
    let mid = ramp.at(0.5);
    assert!((mid[0] - 0.5).abs() < 1e-6 && (mid[1] - 0.5).abs() < 1e-6);
    // the unlit backdrop at a height is the lit colour there, dimmed
    let unlit = ramp.unlit(0.5, 0.25);
    assert_eq!(&unlit[..3], &mid[..3]);
    assert!((unlit[3] - 0.25).abs() < 1e-6);
    assert_eq!(Ramp::new(&[]).at(0.3), [1.0; 4]);
}

/// A cap that catches its bar while both fall (a slow bar, a quick cap): the cap re-seeds on the bar and rides it down;
/// 30 and 60 fps agree within one reference frame's fall of the bar.
#[test]
fn a_cap_that_catches_its_falling_bar_rides_it_the_same_at_30_and_60_fps() {
    let run = |fps: u32| {
        let mut b = Ballistics::new(0.5, 0.6);
        let dt = 1.0 / fps as f32;
        b.step(&[1.0], dt);
        let mut caught = false;
        let mut out = Vec::new();
        for f in 0..(fps as usize) {
            b.step(&[0.0], dt);
            assert!(b.caps()[0] >= b.bars()[0]);
            caught |= b.caps()[0] == b.bars()[0] && b.bars()[0] > 0.0;
            if (f + 1) % (fps as usize / 30) == 0 {
                out.push(b.caps()[0]);
            }
        }
        assert!(caught, "{fps} fps: the cap never caught its bar");
        out
    };
    let (slow, fast) = (run(30), run(60));
    // one reference frame's fall of the bar: 0.5 / 16
    let worst = slow
        .iter()
        .zip(&fast)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(
        worst <= 0.5 / 16.0 + 1e-4,
        "30 and 60 fps differ by {worst}"
    );
}

// ----: the held peak, the orb's Halo meter's tick moved here unchanged ----------------------------

/// The orb's Halo meter's figures (`PEAK_FALL_PER_S`).
fn halo_meter() -> HeldPeak {
    HeldPeak::new(900, 0.8)
}

#[test]
fn a_held_peak_holds_then_falls_in_a_line_while_the_fill_follows_at_once() {
    let mut m = halo_meter();
    m.read(0.8, 0);
    assert_eq!((m.fill(), m.peak()), (0.8, 0.8));
    // the fill follows its reading at once, down as well as up; the tick holds
    m.read(0.2, 100);
    assert_eq!((m.fill(), m.peak()), (0.2, 0.8));
    m.read(0.2, 900);
    assert_eq!(m.peak(), 0.8, "held through the 900 ms hold");
    // past the hold it falls 0.8 full scales a second over the step since the last reading
    m.read(0.2, 1_000);
    assert!((m.peak() - (0.8 - 0.8 * 0.1)).abs() < 1e-6, "{}", m.peak());
    // a long gap between readings moves it at most 250 ms of fall
    m.read(0.2, 1_400);
    assert!(
        (m.peak() - (0.72 - 0.8 * 0.25)).abs() < 1e-6,
        "{}",
        m.peak()
    );
    // never under the fill
    m.read(0.5, 1_650);
    assert_eq!(m.peak(), 0.5);
    // a reading of 0 rests both at once
    m.read(0.0, 1_700);
    assert_eq!((m.fill(), m.peak()), (0.0, 0.0));
    // a clock that steps back moves nothing and holds a fresh peak
    m.read(0.3, 1_800);
    m.read(0.2, 1_700);
    assert_eq!((m.fill(), m.peak()), (0.2, 0.3));
    // what a host cannot read is silence
    m.read(f32::NAN, 1_900);
    assert_eq!((m.fill(), m.peak()), (0.0, 0.0));
}

#[test]
fn a_held_peak_lights_whole_segments_and_shows_its_tick_only_above_the_fill() {
    let mut m = halo_meter();
    m.read(0.5, 0);
    assert_eq!(m.segments(8), (4, 0), "no tick on the fill's own segment");
    // a whisper under half a segment lights nothing; the tick stays where the peak was
    m.read(0.03, 10);
    assert_eq!(m.segments(8), (0, 4));
    m.read(1.0, 20);
    assert_eq!(m.segments(8), (8, 0));
    assert_eq!(HeldPeak::new(900, 0.8).segments(8), (0, 0), "at rest");
}

#[test]
fn no_ballistics_cap_holds_like_a_held_peak() {
    // Why the held peak is a type of its own rather than figures for Ballistics. A cap pushed to 0.8 over a bar at 0.2
    // has either fallen inside the 900 ms hold (any start speed above 0: its fall compounds from the first frame) or
    // never falls at all (a start speed of 0); the held peak sits 900 ms, then falls 0.8 full scales a second.
    for cap_start in [0.0, 0.0125, 0.05, 0.2, 1.0] {
        let mut b = Ballistics::new(16.0, cap_start);
        b.step(&[0.8], 1.0 / 60.0);
        for _ in 0..48 {
            b.step(&[0.2], 1.0 / 60.0);
        }
        let inside_the_hold = b.caps()[0];
        for _ in 0..60 {
            b.step(&[0.2], 1.0 / 60.0);
        }
        let after_it = b.caps()[0];
        let holds = (inside_the_hold - 0.8).abs() < 1e-3;
        let falls = after_it < 0.8 - 1e-3;
        assert!(
            !(holds && falls),
            "cap start {cap_start}: {inside_the_hold} in the hold, {after_it} after it"
        );
    }
    let mut held = halo_meter();
    held.read(0.8, 0);
    held.read(0.2, 800);
    assert_eq!(held.peak(), 0.8);
    for now in (850..=1_800).step_by(50) {
        held.read(0.2, now);
    }
    assert!(held.peak() < 0.8 - 1e-3);
}

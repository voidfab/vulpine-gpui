use super::*;

/// A 1440 x 900 page, a control near its top right, and a dozen parts of all sizes.
fn page() -> (Rect, (f64, f64), Vec<Rect>) {
    let control = Rect::new(940.0, 14.0, 120.0, 36.0);
    let boxes = vec![
        Rect::new(0.0, 0.0, 1440.0, 64.0),
        Rect::new(0.0, 868.0, 1440.0, 32.0),
        Rect::new(32.0, 92.0, 600.0, 196.0),
        Rect::new(32.0, 304.0, 600.0, 72.0),
        Rect::new(656.0, 92.0, 240.0, 136.0),
        Rect::new(912.0, 92.0, 240.0, 136.0),
        Rect::new(1168.0, 92.0, 240.0, 136.0),
        Rect::new(656.0, 244.0, 752.0, 232.0),
        Rect::new(32.0, 392.0, 600.0, 460.0),
        Rect::new(656.0, 492.0, 360.0, 360.0),
        Rect::new(1032.0, 492.0, 376.0, 360.0),
        Rect::new(1300.0, 700.0, 60.0, 40.0),
    ];
    (control, (1440.0, 900.0), boxes)
}

fn arm() -> Arm {
    let (control, size, boxes) = page();
    Arm::new(control, size, 1600.0, &boxes)
}

#[test]
fn at_level_0_every_part_is_plain_and_at_level_1_every_part_is_lit() {
    let a = arm();
    for i in 0..a.len() {
        let p = a.at_level(i, 0.0);
        assert_eq!(p.lit, 0.0, "part {i} at level 0: {p:?}");
        assert_eq!(p.plain, 1.0, "part {i} at level 0: {p:?}");
        assert!(p.trace.is_none(), "part {i} at level 0 traces: {p:?}");
        let p = a.at_level(i, 1.0);
        assert_eq!(p.plain, 0.0, "part {i} at level 1: {p:?}");
        assert_eq!(p.lit, 1.0, "part {i} at level 1: {p:?}");
        assert!(p.trace.is_none(), "part {i} at level 1 traces: {p:?}");
    }
    // and the two weights always sum to one, and never leave 0..1
    for i in 0..a.len() {
        for k in 0..=200 {
            let p = a.at_level(i, f64::from(k) / 200.0);
            assert!((p.lit + p.plain - 1.0).abs() < 1e-6, "{p:?}");
            assert!(
                (0.0..=1.0).contains(&p.lit) && (0.0..=1.0).contains(&p.progress),
                "{p:?}"
            );
        }
    }
}

#[test]
fn part_start_times_are_monotone_in_distance_from_the_control() {
    let a = arm();
    let mut by_distance: Vec<(f64, f64)> = (0..a.len())
        .map(|i| (a.distance(i), a.starts()[i]))
        .collect();
    by_distance.sort_by(|x, y| x.0.total_cmp(&y.0));
    for w in by_distance.windows(2) {
        assert!(
            w[1].1 >= w[0].1 - 1e-9,
            "a farther part starts sooner: {w:?}"
        );
        if w[1].0 > w[0].0 + 1.0 && w[1].0 > a.front_radius(0.0) {
            assert!(
                w[1].1 > w[0].1,
                "a part 1 pt farther starts no later: {w:?}"
            );
        }
    }
    // the part holding the control starts at once; a part starts as the front reaches its nearest point
    assert_eq!(a.starts()[0], 0.0);
    for i in 0..a.len() {
        if a.distance(i) > a.front_radius(0.0) + 1.0 {
            let r = a.front_radius(a.starts()[i]);
            assert!(
                (r - a.distance(i)).abs() < 0.5,
                "part {i}: front at {r}, part at {}",
                a.distance(i)
            );
        }
    }
    // random boxes too
    let mut seed = 0x9e37_79b9_u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        f64::from(seed % 10_000) / 10_000.0
    };
    let boxes: Vec<Rect> = (0..80)
        .map(|_| {
            Rect::new(
                next() * 1300.0,
                next() * 800.0,
                10.0 + next() * 140.0,
                10.0 + next() * 90.0,
            )
        })
        .collect();
    let (control, size, _) = page();
    let b = Arm::new(control, size, 1800.0, &boxes);
    let mut pairs: Vec<(f64, f64)> = (0..b.len())
        .map(|i| (b.distance(i), b.starts()[i]))
        .collect();
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
    assert!(pairs.windows(2).all(|w| w[1].1 >= w[0].1 - 1e-9));
}

#[test]
fn the_front_crosses_a_page_in_under_a_second_and_every_part_is_lit_by_the_span() {
    let a = arm();
    let last = a.starts().iter().copied().fold(0.0, f64::max);
    assert!(
        last > 0.15 && last < 0.8,
        "the front reaches the farthest part at {last} s"
    );
    assert!(a.span() < 1.2, "plain to lit takes {} s", a.span());
    assert!((a.span() - last - a.trace_secs()).abs() < 1e-9);
    // the front grows and never shrinks
    let mut r = a.front_radius(0.0);
    for k in 1..=120 {
        let n = a.front_radius(f64::from(k) / 100.0);
        assert!(n >= r - 1e-9, "the front shrank at {k}0 ms");
        r = n;
    }
    assert!(a.front(0.0).radius >= 0.0 && a.front(a.span()).launched);
}

#[test]
fn a_part_retraces_its_outline_while_it_changes_skin() {
    let a = arm();
    let i = 8;
    let s = a.starts()[i];
    let mid = a.part(i, s + a.trace_secs() * 0.5);
    let t = mid.trace.expect("tracing half way");
    assert!((t - 0.5).abs() < 1e-3, "{mid:?}");
    assert!(mid.lit > 0.3 && mid.lit < 0.7, "{mid:?}");
    // the trace runs round the outline as the part's own progress
    let mut last = 0.0;
    for k in 1..20 {
        let p = a.part(i, s + a.trace_secs() * f64::from(k) / 20.0);
        let t = p.trace.expect("tracing");
        assert!(t > last);
        last = t;
    }
}

#[test]
fn the_clock_rests_at_either_end_and_asks_for_frames_only_while_it_moves() {
    let a = arm();
    let mut c = ArmClock::plain(a.span());
    for now in [0.0, 1.0, 50.0] {
        assert!(!c.needs_frame(now), "plain at rest asks a frame at {now}");
        assert_eq!(c.level(now), 0.0);
    }
    c.arm(10.0);
    assert!(c.armed());
    assert!(c.needs_frame(10.0) && c.needs_frame(10.3));
    let settle = (10.0..20.0)
        .step_by_f64(0.001)
        .find(|t| !c.needs_frame(*t))
        .expect("comes to rest");
    assert!(settle < 10.0 + a.span() + RAMP_SECS, "rests at {settle}");
    assert_eq!(c.level(settle), 1.0, "rests lit");
    assert!(!c.needs_frame(settle + 30.0));
    assert_eq!(c.rate(settle + 1.0), 0.0);
    c.disarm(40.0);
    assert!(!c.armed() && c.needs_frame(40.01));
    assert_eq!(c.level(45.0), 0.0, "back to plain");
    assert!(!c.needs_frame(45.0));
    // a scrub holds where it is put
    c.scrub(a.span() * 0.4, 50.0);
    assert!(!c.needs_frame(50.0) && !c.needs_frame(51.0));
    assert!((c.level(52.0) - 0.4).abs() < 1e-9);
    // a lit clock starts at rest, lit
    let l = ArmClock::lit(a.span());
    assert!(!l.needs_frame(0.0) && l.level(0.0) == 1.0 && l.armed());
}

#[test]
fn reversing_mid_way_never_jumps_a_value_or_its_velocity() {
    let a = arm();
    let h = 1e-5;
    // every part, reversed at every 10 ms of the way out
    for k in 1..((a.span() / 0.01) as usize) {
        let flip = 5.0 + k as f64 * 0.01;
        let mut c = ArmClock::plain(a.span());
        c.arm(5.0);
        let before = c;
        c.disarm(flip);
        let at = |clock: &ArmClock, t: f64| clock.clock(t);
        // the clock itself: value and rate meet at the flip
        assert!(
            (at(&before, flip) - at(&c, flip)).abs() < 1e-9,
            "clock jumps at {flip}"
        );
        assert!(
            (before.rate(flip) - c.rate(flip)).abs() < 1e-9,
            "rate jumps at {flip}"
        );
        for i in 0..a.len() {
            let lit = |clock: &ArmClock, t: f64| f64::from(a.part(i, clock.clock(t)).lit);
            let v_in = (lit(&before, flip) - lit(&before, flip - h)) / h;
            let v_out = (lit(&c, flip + h) - lit(&c, flip)) / h;
            assert!(
                (lit(&before, flip) - lit(&c, flip)).abs() < 1e-6,
                "part {i} jumps at {flip}"
            );
            assert!(
                (v_in - v_out).abs() < 0.05,
                "part {i}'s velocity jumps at {flip}: {v_in} -> {v_out}"
            );
        }
        // and it comes back to rest, plain
        assert_eq!(c.level(flip + 5.0), 0.0);
        assert!(!c.needs_frame(flip + 5.0));
    }
    // flipped twice in quick succession, near the start (the clock must not run below plain)
    let mut c = ArmClock::plain(a.span());
    c.arm(0.0);
    c.disarm(0.02);
    c.arm(0.05);
    let samples: Vec<f64> = (0..400)
        .map(|k| c.clock(0.05 + f64::from(k) * 0.005))
        .collect();
    assert!(samples.iter().all(|v| (0.0..=a.span()).contains(v)));
    assert_eq!(c.level(5.0), 1.0);
}

#[test]
fn a_press_from_rest_starts_without_a_jump_in_velocity() {
    let a = arm();
    let mut c = ArmClock::plain(a.span());
    c.arm(1.0);
    assert_eq!(c.rate(1.0), 0.0, "the rate starts from rest");
    assert!(c.rate(1.0 + RAMP_SECS * 0.5) > 0.4 && c.rate(1.0 + RAMP_SECS * 0.5) < 0.6);
    assert!((c.rate(1.0 + RAMP_SECS) - 1.0).abs() < 1e-9);
}

#[test]
fn bad_inputs_still_give_a_sane_sweep() {
    let (control, size, boxes) = page();
    for speed in [0.0, -5.0, f64::NAN, f64::INFINITY] {
        let a = Arm::new(control, size, speed, &boxes);
        assert!(
            a.span().is_finite() && a.span() > 0.0,
            "speed {speed}: span {}",
            a.span()
        );
        assert_eq!(a.at_level(3, 1.0).lit, 1.0);
    }
    let empty = Arm::new(control, size, 2000.0, &[]);
    assert_eq!(empty.len(), 0);
    assert!(empty.span() > 0.0);
    let c = ArmClock::plain(f64::NAN);
    assert!(!c.needs_frame(0.0));
}

/// `(a..b).step_by_f64(s)`: the times from a to b at step s.
trait StepF64 {
    fn step_by_f64(self, s: f64) -> Box<dyn Iterator<Item = f64>>;
}

impl StepF64 for std::ops::Range<f64> {
    fn step_by_f64(self, s: f64) -> Box<dyn Iterator<Item = f64>> {
        let n = ((self.end - self.start) / s).ceil() as usize;
        let start = self.start;
        Box::new((0..n).map(move |k| start + k as f64 * s))
    }
}

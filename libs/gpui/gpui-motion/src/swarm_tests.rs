//! The swarm's rules: no dot is lost, a path is the same every time and at any frame rate, a swarm at rest asks for
//! nothing, paths seldom cross, nothing jumps, and a step at the cap is cheap.

use std::collections::HashSet;
use std::time::Instant;

use super::*;

const AREA: [f32; 4] = [20.0, 50.0, 560.0, 176.0];
const MID: (f32, f32) = (300.0, 138.0);
const FROM: (f32, f32) = (540.0, 30.0);
/// A board of four 5 x 7 figures, a column between.
const COLS: usize = 23;

/// A board with the figures `on` (a bit a figure) as filled boxes and the rest as hollow ones.
fn board(on: u8) -> Vec<bool> {
    (0..COLS * 7)
        .map(|i| {
            let (c, r) = (i % COLS, i / COLS);
            let (figure, col) = (c / 6, c % 6);
            col < 5 && (on >> figure & 1 == 1 || col == 0 || col == 4 || r == 0 || r == 6)
        })
        .collect()
}

/// A round blot in a 40 x 40 picture.
fn blot() -> Vec<u8> {
    (0..1600)
        .map(|i| {
            let (x, y) = ((i % 40) as f32 - 19.5, (i / 40) as f32 - 19.5);
            if x.hypot(y) < 14.0 {
                255
            } else {
                0
            }
        })
        .collect()
}

fn shapes(n: usize) -> Vec<(&'static str, SwarmShape)> {
    vec![
        ("grid", SwarmShape::grid(n, 80, AREA)),
        ("ball", SwarmShape::ball(n, MID, 86.0)),
        ("cells", SwarmShape::cells(n, COLS, &board(0b0101), AREA)),
        ("ring", SwarmShape::ring(n, MID, 54.0, 86.0, 12)),
        ("outline", SwarmShape::outline(n, 40, &blot(), 128, AREA)),
    ]
}

fn swarm(n: usize) -> DotSwarm {
    DotSwarm::new(&SwarmShape::grid(n, 80, AREA), 7, SwarmSpec::DEFAULT)
}

/// Steps from `t0` until it rests; when.
fn rest(s: &mut DotSwarm, t0: f64, hz: f64) -> f64 {
    for i in 1..(20.0 * hz) as usize {
        let t = t0 + i as f64 / hz;
        if !s.step(t) {
            return t;
        }
    }
    panic!("{} dots still aloft after 20 s", s.aloft());
}

#[test]
fn every_shape_holds_every_dot_at_a_place_of_its_own_inside_its_area() {
    for n in [1, 7, 500, 2_000] {
        for (name, shape) in shapes(n) {
            assert_eq!(shape.len(), n, "{name}");
            let places: HashSet<(u32, u32)> = shape
                .targets()
                .iter()
                .map(|t| (t.x.to_bits(), t.y.to_bits()))
                .collect();
            assert_eq!(places.len(), n, "{name} of {n}: two dots on one place");
            for t in shape.targets() {
                assert!(
                    t.x >= AREA[0] - 0.5
                        && t.x <= AREA[0] + AREA[2] + 0.5
                        && t.y >= AREA[1] - 0.5
                        && t.y <= AREA[1] + AREA[3] + 0.5
                        && (0.0..=1.0).contains(&t.shade),
                    "{name} of {n}: {t:?}"
                );
            }
        }
    }
    assert_eq!(SwarmShape::grid(9_999, 80, AREA).len(), SWARM_CAP);
}

#[test]
fn at_rest_every_dot_stands_on_its_own_place_and_no_frame_is_asked() {
    let mut s = swarm(2_000);
    assert!(!s.needs_frame() && !s.step(0.0), "at rest as it opens");
    let mut t = 1.0;
    for (name, shape) in shapes(2_000).into_iter().skip(1) {
        assert!(s.form(&shape, FROM, t));
        assert!(s.needs_frame(), "{name}: a press asks for frames");
        t = rest(&mut s, t, 60.0);
        assert!(!s.needs_frame(), "{name}");
        assert!(s.dots().iter().all(|d| d.quick == 0.0), "{name}: still");
        assert_eq!(s.dots().len(), 2_000, "{name}");
        let mut free: Vec<SwarmTarget> = shape.targets().to_vec();
        for d in s.dots() {
            let near = free
                .iter()
                .position(|p| (p.x - d.x).hypot(p.y - d.y) <= 0.5)
                .unwrap_or_else(|| panic!("{name}: {d:?} stands on no free place"));
            free.swap_remove(near);
        }
        // long after, still nothing asked and nothing moved
        let before = s.dots().to_vec();
        assert!(!s.step(t + 100.0) && !s.needs_frame());
        assert_eq!(before, s.dots());
        t += 101.0;
    }
}

#[test]
fn a_shape_of_another_count_is_refused() {
    let mut s = swarm(500);
    let before = s.dots().to_vec();
    assert!(!s.form(&SwarmShape::ball(499, MID, 80.0), FROM, 1.0));
    assert!(!s.place(&SwarmShape::ball(501, MID, 80.0)));
    assert!(!s.needs_frame());
    assert_eq!(before, s.dots());
}

/// Three dots at five times over two presses, the second mid-flight.
fn paths(hz: f64, seed: u32) -> Vec<(f32, f32)> {
    let sh = shapes(600);
    let mut s = DotSwarm::new(&sh[0].1, seed, SwarmSpec::DEFAULT);
    let mut out = vec![];
    let mut pressed = 0;
    for i in 0..=(3.0 * hz) as usize {
        let t = i as f64 / hz;
        if pressed == 0 && t >= 0.5 {
            s.form(&sh[1].1, FROM, 0.5);
            pressed = 1;
        }
        if pressed == 1 && t >= 1.0 {
            s.form(&sh[3].1, MID, 1.0);
            pressed = 2;
        }
        s.step(t);
        if [0.75, 1.0, 1.25, 1.75, 3.0]
            .iter()
            .any(|w| (w - t).abs() < 1e-9)
        {
            out.extend([0, 299, 599].map(|d| (s.dots()[d].x, s.dots()[d].y)));
        }
    }
    out
}

#[test]
fn the_same_seed_and_presses_give_the_same_paths_at_any_frame_rate() {
    let a = paths(60.0, 7);
    assert_eq!(a.len(), 15);
    assert_eq!(a, paths(60.0, 7), "run twice");
    for (p, q) in a.iter().zip(&paths(120.0, 7)) {
        assert!(
            (p.0 - q.0).hypot(p.1 - q.1) < 0.05,
            "60 and 120 frames a second: {p:?} {q:?}"
        );
    }
    let other = paths(60.0, 8);
    assert!(
        a.iter().zip(&other).any(|(p, q)| p != q),
        "another seed, other paths"
    );
    // it moved: the first dot is elsewhere at each time
    assert!(a[0] != a[3] && a[3] != a[6] && a[6] != a[9]);
}

/// The farthest a dot goes in one frame, and the most its speed changes from one frame to the next (units a second),
/// over three presses that each land mid-flight; then the farthest a dot goes to stand on its place when it lands.
fn roughest(hz: f64) -> (f32, f32, f32) {
    let sh = shapes(600);
    let mut s = DotSwarm::new(&sh[0].1, 7, SwarmSpec::DEFAULT);
    let mut was = s.dots().to_vec();
    let mut speed = vec![(0.0f32, 0.0f32); 600];
    let (mut far, mut swerve, mut snap) = (0.0f32, 0.0f32, 0.0f32);
    let mut presses = [(0.5, 1, FROM), (0.875, 2, MID), (1.25, 3, FROM)]
        .into_iter()
        .peekable();
    for i in 1..=(4.0 * hz) as usize {
        let t = i as f64 / hz;
        if let Some((_, to, from)) = presses.next_if(|(at, ..)| t >= *at) {
            assert!(s.form(&sh[to].1, from, t));
        }
        s.step(t);
        for ((d, w), v) in s.dots().iter().zip(&was).zip(&mut speed) {
            let (dx, dy) = (d.x - w.x, d.y - w.y);
            let now = (dx * hz as f32, dy * hz as f32);
            far = far.max(dx.hypot(dy));
            if d.quick == 0.0 && w.quick > 0.0 {
                snap = snap.max(dx.hypot(dy));
                *v = (0.0, 0.0);
                continue;
            }
            swerve = swerve.max((now.0 - v.0).hypot(now.1 - v.1));
            *v = now;
        }
        was = s.dots().to_vec();
    }
    (far, swerve, snap)
}

#[test]
fn nothing_jumps_even_when_pressed_mid_flight() {
    let (coarse, fine) = (roughest(240.0), roughest(960.0));
    println!("swarm roughest: 240 Hz {coarse:?}, 960 Hz {fine:?}");
    assert!(coarse.0 > 1.0, "it moved: {coarse:?}");
    // a 240th of a second: under 2400 units a second
    assert!(coarse.0 < 10.0, "a jump of {}", coarse.0);
    // a jump or a kink is as big however fine the frames are; a hard turn is spread over them
    assert!(fine.0 < 0.3 * coarse.0, "a jump: {coarse:?} {fine:?}");
    assert!(fine.1 < 0.35 * coarse.1, "a kink: {coarse:?} {fine:?}");
    // the last step onto its place is a tenth of a unit at most
    assert!(fine.2 < 0.1, "a hop on landing: {fine:?}");
}

/// Three dots' places at five times of one press, written down: a change of the paths is a change someone made.
#[test]
fn the_paths_are_the_ones_written_down() {
    const TIMES: [f64; 5] = [1.1, 1.3, 1.5, 1.8, 2.4];
    const PATHS: [[(f32, f32); 3]; 5] = [
        [(23.50, 113.50), (436.50, 134.50), (296.50, 162.50)],
        [(23.52, 113.50), (396.55, 121.74), (298.56, 178.50)],
        [(116.25, 110.35), (363.63, 111.49), (297.63, 204.86)],
        [(202.20, 107.33), (349.04, 107.85), (300.82, 219.93)],
        [(220.58, 106.75), (346.35, 107.04), (301.07, 222.47)],
    ];
    let sh = shapes(600);
    let mut s = DotSwarm::new(&sh[0].1, 7, SwarmSpec::DEFAULT);
    assert!(s.form(&sh[1].1, FROM, 1.0));
    let got = TIMES.map(|t| {
        s.step(t);
        [0, 299, 599].map(|i| (s.dots()[i].x, s.dots()[i].y))
    });
    println!("swarm paths: {got:.2?}");
    for (g, w) in got.iter().flatten().zip(PATHS.iter().flatten()) {
        assert!((g.0 - w.0).hypot(g.1 - w.1) < 0.05, "{g:?} is not {w:?}");
    }
}

#[test]
fn pairs_take_every_place_once_and_paths_seldom_cross() {
    let sh = shapes(2_000);
    for (a, from) in &sh {
        for (b, to) in &sh {
            let at: Vec<(f32, f32)> = from.targets().iter().map(|t| (t.x, t.y)).collect();
            let to_of = pair(&at, from.targets(), to.targets());
            let once: HashSet<u32> = to_of.iter().copied().collect();
            assert_eq!(once.len(), 2_000, "{a} to {b}");
            let (p, q) = (from.targets(), to.targets());
            let d2 = |i: usize, j: usize| {
                let (u, v) = (&p[i], &q[to_of[j] as usize]);
                (u.x - v.x).powi(2) + (u.y - v.y).powi(2)
            };
            // two paths that would both be shorter swapped cross each other
            let (mut crossed, mut seen) = (0, 0);
            for i in (0..2_000).step_by(7) {
                for j in (i + 1..2_000).step_by(11) {
                    seen += 1;
                    crossed +=
                        usize::from(d2(i, i) + d2(j, j) > (d2(i, j) + d2(j, i)) * 1.02 + 1.0);
                }
            }
            let share = crossed as f64 / f64::from(seen);
            println!("swarm {a:8} to {b:8} crossing {:.2} %", share * 100.0);
            assert!(share < 0.06, "{a} to {b}: {share:.3} of the paths cross");
            if a == b {
                assert!(to_of.iter().enumerate().all(|(i, j)| i as u32 == *j));
            }
        }
    }
}

#[test]
fn a_figure_that_changes_moves_few_dots() {
    let a = SwarmShape::cells(2_000, COLS, &board(0b0101), AREA);
    // one figure of four turns from hollow to filled
    let b = SwarmShape::cells(2_000, COLS, &board(0b1101), AREA);
    let mut s = DotSwarm::new(&a, 7, SwarmSpec::DEFAULT);
    assert!(s.form(&b, FROM, 1.0));
    println!("swarm one figure of four: {} dots set off", s.aloft());
    assert!(s.aloft() > 0 && s.aloft() < 700, "{}", s.aloft());
}

#[test]
fn the_front_reaches_the_near_dots_first() {
    let mut s = swarm(2_000);
    let was = s.dots().to_vec();
    s.form(&SwarmShape::ball(2_000, MID, 86.0), FROM, 0.0);
    s.step(0.2);
    let far = |i: usize| (was[i].x - FROM.0).hypot(was[i].y - FROM.1);
    let moved = |i: usize| s.dots()[i] != was[i];
    let near: Vec<usize> = (0..2_000).filter(|i| far(*i) < 60.0).collect();
    let away: Vec<usize> = (0..2_000).filter(|i| far(*i) > 450.0).collect();
    assert!(near.len() > 20 && away.len() > 20);
    assert!(near.iter().all(|i| moved(*i)), "the near dots have set off");
    assert!(!away.iter().any(|i| moved(*i)), "the far dots wait");
}

#[test]
fn still_puts_every_dot_there_at_once() {
    let spec = SwarmSpec {
        still: true,
        ..SwarmSpec::DEFAULT
    };
    let ball = SwarmShape::ball(400, MID, 80.0);
    let mut s = DotSwarm::new(&SwarmShape::grid(400, 40, AREA), 7, spec);
    assert!(s.form(&ball, FROM, 1.0));
    assert!(!s.needs_frame());
    let there: Vec<SwarmDot> = ball.targets().iter().map(SwarmDot::at).collect();
    assert_eq!(s.dots(), there);
}

#[test]
fn a_step_at_the_cap_is_under_a_millisecond() {
    let sh = shapes(2_000);
    let mut s = swarm(2_000);
    let (mut steps, mut presses) = (vec![], vec![]);
    let mut t = 0.0;
    for k in 0..6 {
        let t0 = Instant::now();
        s.form(&sh[1 + k % 3].1, FROM, t);
        presses.push(t0.elapsed().as_secs_f64() * 1e3);
        for _ in 0..60 {
            t += 1.0 / 60.0;
            let t0 = Instant::now();
            s.step(t);
            steps.push(t0.elapsed().as_secs_f64() * 1e3);
        }
    }
    steps.sort_by(f64::total_cmp);
    presses.sort_by(f64::total_cmp);
    let (median, p95) = (steps[steps.len() / 2], steps[steps.len() * 95 / 100]);
    println!(
        "swarm step at {SWARM_CAP}: n {} median {median:.4} ms p95 {p95:.4} ms · press median {:.3} ms",
        steps.len(),
        presses[presses.len() / 2]
    );
    assert!(p95 < 1.0, "a step's p95 is {p95} ms");
}

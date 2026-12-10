//! The thinking orbs' tests: the sub-pixel floor, parity with upstream's golden vectors, the presets, every state at
//! the three sheet sizes, the reused frame and 0 frames at rest.

use super::opts::K;
use super::raster::Canvas;
use super::*;

/// The clocks a test walks (seconds at speed 1), the still among them.
const CLOCKS: [f32; 6] = [0.0, 0.6, 1.3, 2.9, 4.4, 7.75];
/// The sheet's sizes and the clamp's two ends (the extras extrapolate past their 64 px anchor up to 256).
const SIZES: [f32; 5] = [12.0, 20.0, 32.0, 64.0, 256.0];
const GOLDEN: &str = include_str!("golden.txt");

/// The first test: no dot is drawn under half a logical pixel at 20 px, in any state, at any clock (upstream floors
/// radii at 0.3, so most of a 20 px orb shimmered as its dots crossed pixel centres).
#[test]
fn no_dot_under_half_a_pixel_at_20_px() {
    let mut frame = Linework::new();
    for state in ThinkingState::ALL {
        for clock in CLOCKS {
            draw(state, 20.0, clock, 1.0, &mut frame);
            for d in &frame.dots {
                assert!(
                    d.r >= MIN_DOT_RADIUS,
                    "{} at {clock}: a dot of radius {} at ({}, {})",
                    state.name(),
                    d.r,
                    d.x,
                    d.y
                );
            }
        }
    }
}

/// The floor keeps the ink: a 20 px orb with its small dots lifted to the floor puts down the ink upstream's did
/// (within the coverage noise of a 4 x 4 supersample), so the orb reads no heavier, only steadier.
#[test]
fn the_floor_keeps_the_ink() {
    let mut raw = Linework::new();
    for state in ThinkingState::ALL {
        for clock in [0.6_f64, 2.9] {
            let resolved = resolve(state, 20.0);
            draw_mode(&resolved, 20.0, clock * resolved.speed, &mut raw);
            let mut safe = raw.clone();
            safe.sub_pixel_safe(1.0);
            let ink = |f: &Linework| {
                let mut c = Canvas::new(20, 20);
                c.draw(f, Substrate::Light, 0.0, 0.0, 1.0);
                c.ink()
            };
            let (before, after) = (ink(&raw), ink(&safe));
            assert!(
                (after - before).abs() <= 0.12 * before + 0.5,
                "{} at {clock}: ink {before} became {after}",
                state.name()
            );
        }
    }
}

fn num(s: &str) -> f64 {
    s.parse().unwrap_or_else(|_| panic!("not a number: {s}"))
}

/// The official nine resolve to upstream's options at 20 and 64 px, key for key.
#[test]
fn presets_match_the_golden_spec() {
    let mut seen = 0;
    for line in GOLDEN.lines().filter(|l| l.starts_with("R ")) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let state = ThinkingState::from_name(f[1]).unwrap();
        let resolved = resolve(state, num(f[2]) as f32);
        assert_eq!(resolved.mode.name(), f[3], "{line}");
        assert!(
            (resolved.speed - num(f[4])).abs() < 1e-9,
            "{line}: speed {}",
            resolved.speed
        );
        let mut want: Vec<(String, f64)> = f[5..]
            .iter()
            .map(|kv| {
                let (k, v) = kv.split_once('=').unwrap();
                (k.to_string(), num(v))
            })
            .collect();
        let mut got: Vec<(String, f64)> = resolved
            .opts
            .values()
            .map(|(k, v)| (k.name().to_string(), v))
            .collect();
        want.sort_by(|a, b| a.0.cmp(&b.0));
        got.sort_by(|a, b| a.0.cmp(&b.0));
        let keys = |v: &[(String, f64)]| v.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>();
        assert_eq!(keys(&got), keys(&want), "{line}");
        for ((k, g), (_, w)) in got.iter().zip(&want) {
            assert!((g - w).abs() < 1e-6, "{line}: {k} is {g}");
        }
        seen += 1;
    }
    assert_eq!(seen, 18, "nine states at two sizes");
}

/// The official nine draw upstream's frames: at each golden case the counts match exactly, every field's sum and four
/// sampled dots (in draw order) to upstream's tolerance.
#[test]
fn frames_match_the_golden_vectors() {
    let mut frame = Linework::new();
    let mut seen = 0;
    for line in GOLDEN.lines().filter(|l| l.starts_with("C ")) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let state = ThinkingState::from_name(f[1]).unwrap();
        let size = num(f[2]);
        let resolved = resolve(state, size as f32);
        draw_mode(&resolved, size, num(f[3]), &mut frame);
        let (n, nl) = (num(f[4]) as usize, num(f[5]) as usize);
        assert_eq!(
            (frame.dots.len(), frame.lines.len()),
            (n, nl),
            "{} {} t={}",
            f[1],
            f[2],
            f[3]
        );
        let tol = 1e-5 * (n + nl) as f64 + 1e-4;
        let dot_fields = |d: &Dot| [d.x, d.y, d.z, d.r, d.white, d.a].map(f64::from);
        let line_fields = |l: &Line| [l.x1, l.y1, l.x2, l.y2, l.white, l.a, l.w].map(f64::from);
        for j in 0..6 {
            let sum: f64 = frame.dots.iter().map(|d| dot_fields(d)[j]).sum();
            assert!(
                (sum - num(f[6 + j])).abs() <= tol,
                "{line}\n dot field {j}: {sum}"
            );
        }
        for j in 0..7 {
            let sum: f64 = frame.lines.iter().map(|l| line_fields(l)[j]).sum();
            assert!(
                (sum - num(f[12 + j])).abs() <= tol,
                "{line}\n line field {j}: {sum}"
            );
        }
        for sample in f[19..].chunks(7) {
            let d = dot_fields(&frame.dots[num(sample[0]) as usize]);
            for j in 0..6 {
                assert!(
                    (d[j] - num(sample[1 + j])).abs() <= 1e-4,
                    "{line}\n dot {} field {j}: {}",
                    sample[0],
                    d[j]
                );
            }
        }
        seen += 1;
    }
    assert_eq!(seen, 72, "nine states, two sizes, four times");
}

/// Every state draws at the sheet's sizes and at 12 and 256 px: dots in the frame, finite, radius and alpha sane (upstream lets a dot's
/// alpha pass 1 a little where its depth does, as the braid's weave lifts it off the sphere; the ink clamps it).
#[test]
fn every_state_draws_at_every_size_from_12_to_256() {
    let mut frame = Linework::new();
    for state in ThinkingState::ALL {
        for size in SIZES {
            for clock in CLOCKS {
                draw(state, size, clock, 2.0, &mut frame);
                assert!(
                    !frame.dots.is_empty(),
                    "{} at {size}: no dots",
                    state.name()
                );
                for d in &frame.dots {
                    let ok = [d.x, d.y, d.z, d.r, d.white, d.a]
                        .iter()
                        .all(|v| v.is_finite());
                    assert!(
                        ok && d.a >= 0.0 && d.a < 1.25 && d.r > 0.0,
                        "{} {size}: {d:?}",
                        state.name()
                    );
                    let inside = |v: f32| v > -0.25 * size && v < 1.25 * size;
                    assert!(
                        inside(d.x) && inside(d.y),
                        "{} {size}: off the orb {d:?}",
                        state.name()
                    );
                    assert!(
                        d.r < 0.25 * size,
                        "{} {size}: a dot as big as the orb {d:?}",
                        state.name()
                    );
                }
            }
        }
    }
    let [grey, alpha] = Substrate::Dark.ink(0.1, 1.2);
    assert!(
        (grey - 0.9).abs() < 1e-6 && alpha == 1.0,
        "the ink mirrors on dark and clamps alpha"
    );
    assert_eq!(Substrate::Light.ink(-0.3, 0.5), [0.0, 0.5]);
    let connecting = resolve(ThinkingState::Connecting, 64.0);
    draw_resolved(&connecting, 2.0, 1.0, &mut frame);
    assert!(!frame.lines.is_empty(), "connecting wires its edges");
}

/// Upstream's names and labels, and the official nine first.
#[test]
fn names_round_trip_and_the_official_nine_lead() {
    for state in ThinkingState::ALL {
        assert_eq!(ThinkingState::from_name(state.name()), Some(state));
        assert!(!state.label().is_empty());
    }
    let official: Vec<_> = ThinkingState::ALL
        .iter()
        .filter(|s| s.is_official())
        .collect();
    assert_eq!(official.len(), 9);
    assert!(ThinkingState::ALL[..9].iter().all(|s| s.is_official()));
    assert_eq!(ThinkingState::from_name("thinking"), None);
}

/// A running orb allocates nothing once its timeline has been drawn: a second pass over the same clocks keeps every
/// buffer's capacity.
#[test]
fn a_running_frame_reuses_its_buffers() {
    // the sort swaps the dot buffer with its scratch every frame, so the pair is compared as a pair
    let caps = |f: &Linework| {
        let (a, b) = (f.dots.capacity(), f.sorted.capacity());
        [a.min(b), a.max(b), f.lines.capacity(), f.order.capacity()]
    };
    for (state, size) in ThinkingState::ALL
        .into_iter()
        .flat_map(|s| [12.0, 64.0, 256.0].map(|z| (s, z)))
    {
        let mut orb = ThinkingOrb::new(size);
        orb.set_state(Some(state));
        for _ in 0..300 {
            orb.tick(frame_interval(), 2.0);
        }
        let warm = caps(&orb.frame);
        orb.clock = 0.0;
        for i in 0..300 {
            orb.tick(frame_interval(), 2.0);
            assert_eq!(
                caps(&orb.frame),
                warm,
                "{} at {size} grew at frame {i}",
                state.name()
            );
        }
    }
}

/// 0 frames at rest. A host that asks for a frame only when the orb says so: showing nothing, it draws nothing and
/// asks for nothing; showing a state it asks every frame; back at rest it stops at once; under Reduce Motion it draws
/// one still (upstream's `t = 0.6`) and asks for nothing.
#[test]
fn zero_frames_at_rest() {
    // the host: tick once, then again only while the orb asks, for `seconds` of wall time
    fn host(orb: &mut ThinkingOrb, seconds: f32) -> usize {
        let mut asked = 0;
        let mut next = orb.tick(frame_interval(), 2.0);
        let mut elapsed = 0.0;
        while next == Next::Frame && elapsed < seconds {
            asked += 1;
            elapsed += frame_interval();
            next = orb.tick(frame_interval(), 2.0);
        }
        asked
    }
    let mut orb = ThinkingOrb::new(64.0);
    assert!(!orb.animating());
    assert_eq!(host(&mut orb, 10.0), 0, "at rest: no frames");
    assert!(
        orb.frame().dots.is_empty() && orb.frame().lines.is_empty(),
        "at rest: nothing drawn"
    );

    orb.set_state(Some(ThinkingState::Searching));
    assert!(orb.animating());
    let asked = host(&mut orb, 10.0);
    assert!(
        (299..=301).contains(&asked),
        "while thinking: {asked} frames in 10 s at 30 fps"
    );

    orb.set_state(None);
    assert_eq!(host(&mut orb, 10.0), 0, "back at rest: no frames");
    assert!(orb.frame().dots.is_empty());

    orb.set_state(Some(ThinkingState::Searching));
    orb.set_reduce_motion(true);
    assert!(!orb.animating());
    assert_eq!(
        host(&mut orb, 10.0),
        0,
        "Reduce Motion: one still, no frames asked"
    );
    let still = orb.frame().clone();
    assert!(!still.dots.is_empty(), "Reduce Motion still draws the orb");
    let mut want = Linework::new();
    draw(ThinkingState::Searching, 64.0, STILL_CLOCK, 2.0, &mut want);
    assert_eq!(still.dots, want.dots, "the still is upstream's t = 0.6");
    let drawn = orb.draws;
    for _ in 0..30 {
        assert_eq!(orb.tick(frame_interval(), 2.0), Next::Rest);
    }
    assert_eq!(orb.frame().dots, still.dots, "the still does not move");
    assert_eq!(orb.draws, drawn, "a host that ticks anyway costs no redraw");
    orb.tick(0.0, 1.0);
    assert_eq!(
        orb.draws,
        drawn + 1,
        "a new scale draws the still once more"
    );
    orb.set_state(Some(ThinkingState::Waiting));
    orb.tick(0.0, 1.0);
    orb.tick(0.0, 1.0);
    assert_eq!(orb.draws, drawn + 2, "a new state draws its still once");
}

/// A change of state keeps the clock (no jump back to the start), and a stalled host is not flung forward.
#[test]
fn the_clock_carries_across_states_and_clamps_a_stall() {
    let mut orb = ThinkingOrb::new(32.0);
    orb.set_state(Some(ThinkingState::Working));
    for _ in 0..30 {
        orb.tick(frame_interval(), 1.0);
    }
    let before = orb.clock;
    orb.set_state(Some(ThinkingState::Weaving));
    orb.tick(0.0, 1.0);
    assert_eq!(orb.clock, before);
    orb.tick(3.0, 1.0);
    assert!(
        (orb.clock - before - 0.1).abs() < 1e-6,
        "a 3 s stall advances 0.1 s"
    );
    assert_eq!(orb.state(), Some(ThinkingState::Weaving));
}

/// Sizes outside 12..=256 clamp; the fork's 128 px anchor holds for the official nine; any size draws.
#[test]
fn sizes_clamp_and_the_128_px_anchor_holds() {
    assert_eq!(resolve(ThinkingState::Working, 4.0).size, 12.0);
    assert_eq!(resolve(ThinkingState::Working, 999.0).size, 256.0);
    assert_eq!(resolve(ThinkingState::Working, f32::NAN).size, 64.0);
    assert_eq!(
        resolve(ThinkingState::Working, 0.0).size,
        12.0,
        "a 0 x 0 box gets the smallest orb"
    );
    assert_eq!(resolve(ThinkingState::Speaking, -1.0).size, 12.0);
    assert_eq!(resolve(ThinkingState::Speaking, f32::INFINITY).size, 256.0);
    let large = resolve(ThinkingState::Searching, 128.0);
    assert!((large.speed - 1.85).abs() < 1e-12);
    assert_eq!(large.opts.opt(K::ScanMul), Some(4.08));
    let mid = resolve(ThinkingState::Searching, 32.0);
    assert!(
        mid.speed > 2.015 && mid.speed < 2.665,
        "32 px lies between the 20 and 64 px anchors"
    );
}

/// The cost of a frame (the engine and the sub-pixel floor; the paint is the host's): each state's mean over 300
/// frames at 64 px on 2x, printed for the receipt (`-- --nocapture`), held under 4 ms even unoptimised under load.
#[test]
fn a_frame_costs_well_under_a_frame_budget() {
    let mut frame = Linework::new();
    for state in ThinkingState::ALL {
        let resolved = resolve(state, 64.0);
        draw_resolved(&resolved, 0.0, 2.0, &mut frame);
        let start = std::time::Instant::now();
        for i in 0..300 {
            draw_resolved(&resolved, i as f32 * frame_interval(), 2.0, &mut frame);
        }
        let us = start.elapsed().as_secs_f64() * 1e6 / 300.0;
        eprintln!(
            "thinking frame cost: {:10} {:7.1} us ({} dots, {} lines)",
            state.name(),
            us,
            frame.dots.len(),
            frame.lines.len()
        );
        assert!(us < 4000.0, "{}: {us} us a frame", state.name());
    }
}

/// The floor never loses a faint dot to the painter's skip, and a dot with no finite radius is dropped.
#[test]
fn the_floor_keeps_faint_dots_and_drops_broken_ones() {
    let mut f = Linework::new();
    f.dot(1.0, 1.0, 0.0, 0.05, 0.5, 1.0); // (0.05 / 0.5)^2 = 0.01: under the skip
    f.dot(2.0, 2.0, 0.0, 0.05, 0.5, 0.015); // already under the skip: kept as it was
    f.dot(3.0, 3.0, 0.0, 0.3, 0.5, 1.0); // 0.36: the plain cut
    f.dot(4.0, 4.0, 0.0, f64::NAN, 0.5, 1.0);
    f.sub_pixel_safe(1.0);
    let by_x = |x: f32| *f.dots.iter().find(|d| d.x == x).unwrap();
    assert_eq!(by_x(1.0).a, SKIP_ALPHA, "kept at the skip, not lost");
    assert_eq!(by_x(2.0).a, 0.015);
    assert!((by_x(3.0).a - 0.36).abs() < 1e-6);
    assert_eq!(by_x(4.0).a, 0.0, "no radius, no dot");
    assert!(f.dots.iter().all(|d| d.r == MIN_DOT_RADIUS));
}

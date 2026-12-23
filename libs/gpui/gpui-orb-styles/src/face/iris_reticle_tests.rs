//! The target lock's motion: a gliding head, laps that tighten, a comet tail, the flash bound.

use super::*;

#[test]
fn a_back_to_back_start_cancels_the_early_lock_and_park_consumes_results() {
    let mut sweep = Sweep::default();
    let mut jobs = ToolLaps {
        turn: 1,
        started: 1,
        finished: 0,
    };
    let mut hits = Vec::new();
    for k in 0..120 {
        match k {
            20 => jobs.finished = 1,
            24 => jobs.started = 2,
            34 => jobs.finished = 2,
            70 => {
                jobs.started = 3;
                jobs.finished = 3;
                sweep.park(jobs);
            }
            _ => {}
        }
        let t = f64::from(k) / 60.;
        if let Some(strength) = sweep.step(jobs, t, t, 1. / 60., false) {
            hits.push((k, strength));
        }
    }
    assert_eq!(hits, [(45, 0.8)]);
}

/// The head is the integral of its speed: it never jumps, and it never travels more than a fibre a 60 Hz frame.
#[test]
fn the_head_is_continuous_and_under_a_fibre_a_frame() {
    let mut last = head(0.0);
    assert_eq!(last, 0.0);
    for k in 1..=60 * 20 {
        let t = f64::from(k) / 60.0;
        let h = head(t);
        let moved = h - last;
        assert!(moved > 0.0, "the head moves on every frame ({t} s)");
        assert!(moved <= 1.0, "{moved} fibres in one frame at {t} s");
        // The integral agrees with the speed (a midpoint rule over the frame).
        let mid = speed(t - 1.0 / 120.0) / 60.0;
        assert!((moved - mid).abs() < 1e-4, "{moved} vs {mid}");
        last = h;
    }
    assert!(speed(1e6) <= MAX_FIBRES_PER_S);
}

/// The laps accelerate into the lock: each lap is quicker than the one before, the first is the slow acquiring lap,
/// and they close on the lock lap.
#[test]
fn the_laps_tighten_toward_the_lock() {
    let mut laps = Vec::new();
    let mut start = 0.0;
    let mut lap = 1.0;
    let mut t = 0.0;
    while laps.len() < 8 {
        t += 1e-3;
        if head(t) >= lap * FIBRES {
            laps.push(t - start);
            (start, lap) = (t, lap + 1.0);
        }
    }
    assert!(
        laps.windows(2).all(|w| w[1] < w[0]),
        "each lap quicker: {laps:?}"
    );
    assert!(
        laps[0] > 1.3 && laps[0] < LAP_START_S,
        "an acquiring first lap: {}",
        laps[0]
    );
    assert!(
        (laps[7] - LAP_LOCK_S).abs() < 0.05,
        "closing on the lock lap: {laps:?}"
    );
    assert!(
        tail(10.0) > tail(0.0) * 2.5,
        "the tail grows as it tightens"
    );
}

/// The comet tail: 1 under the head, cooling behind it, warming smoothly over the one fibre ahead, nothing else lit.
#[test]
fn a_fibre_flares_as_the_head_passes_and_cools_after() {
    let tail = 6.0;
    assert!((heat(10.0, 10.0, tail) - 1.0).abs() < 1e-9);
    let behind: Vec<f64> = (0..20)
        .map(|k| heat(10.0 - f64::from(k), 10.0, tail))
        .collect();
    assert!(
        behind.windows(2).all(|w| w[1] < w[0]),
        "cooling behind the head"
    );
    assert!(heat(10.0 - 3.0 * tail, 10.0, tail) < 0.06);
    // Ahead: warming over the last fibre only.
    assert!(heat(10.5, 10.0, tail) > 0.2 && heat(10.5, 10.0, tail) < 0.3);
    assert!(
        heat(11.5, 10.0, tail) < 1e-3,
        "nothing lit ahead of the head"
    );
    // Continuous as the head sweeps over a fibre (no pop at the moment it passes).
    let mut last = heat(20.0, 18.0, tail);
    for k in 1..=4000 {
        let h = 18.0 + f64::from(k) * 1e-3;
        let v = heat(20.0, h, tail);
        assert!((v - last).abs() < 0.01, "a jump at head {h}: {last} -> {v}");
        last = v;
    }
}

/// WCAG 2.3.1: a fibre flares once a lap, and a lap is never under a second, so no fibre lights more than once a
/// second; the gap between starts of the other lights allows three a second at most.
#[test]
fn no_fibre_flares_more_than_three_times_a_second() {
    let mut flares = Vec::new();
    let mut was = 0.0;
    for k in 0..60 * 12 {
        let t = f64::from(k) / 60.0;
        let v = heat(7.0, head(t), tail(t));
        if v > 0.5 && was <= 0.5 {
            flares.push(t);
        }
        was = v;
    }
    assert!(flares.len() >= 8, "{flares:?}");
    assert!(
        flares.windows(2).all(|w| w[1] - w[0] >= 1.0),
        "a fibre flares at most once a second: {flares:?}"
    );
}

/// The arcs never hold. Their place is the integral of their speed, which surges between 0.45 and 1.55 of its mean and
/// never reaches zero; on average they still turn a third of a turn every 360 ms, as the beats did.
#[test]
fn the_arcs_surge_and_ease_but_never_hold() {
    let mean = 1.0 / (3.0 * ARCS_BEAT_S) / 60.0;
    let mut last = arcs(0.0);
    assert_eq!(last, 0.0);
    let mut slowest = f64::MAX;
    let mut fastest: f64 = 0.0;
    for k in 1..=60 * 10 {
        let a = arcs(f64::from(k) / 60.0);
        let moved = a - last;
        (slowest, fastest) = (slowest.min(moved), fastest.max(moved));
        last = a;
    }
    assert!(
        slowest > 0.4 * mean,
        "{slowest} turns a frame against {mean}"
    );
    assert!(
        fastest < 1.6 * mean,
        "{fastest} turns a frame against {mean}"
    );
    let ten = arcs(10.0) * 3.0 * ARCS_BEAT_S;
    assert!(
        (ten - 10.0).abs() < 0.2,
        "a third of a turn a beat on average: {ten}"
    );
}

/// The brackets close from behind the blades onto the speaking lock's ticks (0.70 to 0.92 of the aperture's radius, at
/// the quarters), moving in and turning into line together, steadily.
#[test]
fn the_brackets_close_onto_the_lock_ticks() {
    let (far, twist) = bracket(0.0);
    assert!(
        far - BRACKET_HALF > 0.85,
        "they start under the blades' edge: {far}"
    );
    assert!((twist - BRACKET_TWIST).abs() < 1e-12);
    let (at, twist) = bracket(1.0);
    assert!((at - BRACKET_HALF - 0.70).abs() < 1e-9 && (at + BRACKET_HALF - 0.92).abs() < 1e-9);
    assert!(twist.abs() < 1e-12, "in line with the lock's ticks");
    let mut last = bracket(0.0);
    for k in 1..=100 {
        let now = bracket(f64::from(k) / 100.0);
        assert!(now.0 < last.0 && now.1 < last.1, "closing at {k}");
        assert!(
            last.0 - now.0 < 0.01 && last.1 - now.1 < 0.01,
            "steadily at {k}"
        );
        last = now;
    }
    assert_eq!(bracket(2.0), bracket(1.0));
}

/// The fragment draws the brackets from the same numbers (`iris.wgsl` writes them as literals).
#[test]
fn the_fragment_mirrors_the_brackets() {
    let frag = crate::IRIS.frag;
    let at = format!("mix({BRACKET_FAR}, {BRACKET_LOCK}, acq)");
    let half = format!("let b_half = {BRACKET_HALF} * vr;");
    assert!(frag.contains(&at), "{at}");
    assert!(frag.contains(&half), "{half}");
    assert!(frag.contains("thc - 0.78539816 * (1.0 - acq)"));
    assert_eq!(format!("{BRACKET_TWIST:.8}"), "0.78539816");
}

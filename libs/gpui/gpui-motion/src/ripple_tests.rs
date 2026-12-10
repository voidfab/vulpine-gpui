//! The water ring and its voice driver. The first test: an impulse decays below the rest line in bounded steps and the
//! ring stops asking for frames.

use super::*;

const FRAME: f32 = 1. / 60.;

fn energy(ring: &Ring) -> f32 {
    let (h, v, n) = (&ring.height, &ring.velocity, ring.nodes());
    let w = ring.water;
    (0..n)
        .map(|i| {
            let slope = h[(i + 1) % n] - h[i];
            v[i].powi(2) + (w.speed * slope).powi(2) + w.spring * h[i].powi(2)
        })
        .sum()
}

#[allow(clippy::cast_precision_loss)]
fn bump(nodes: usize, at: f32, wide: f32) -> Vec<f32> {
    (0..nodes)
        .map(|i| (-0.5 * ((i as f32 - at) / wide).powi(2)).exp())
        .collect()
}

#[test]
fn an_impulse_decays_below_epsilon_in_bounded_steps_and_stops_asking_for_frames() {
    let mut ring = Ring::new(128, 1);
    assert!(ring.rests() && !ring.needs_frame(), "a new ring rests");
    ring.kick(&bump(128, 40., 3.));
    ring.advance(FRAME, 0.);
    assert!(ring.needs_frame(), "a kick moves the water");
    let mut energies = Vec::new();
    let mut rested_at: Option<usize> = None;
    for frame in 0..600 {
        ring.advance(FRAME, 0.);
        energies.push(energy(&ring));
        if !ring.needs_frame() {
            rested_at = Some(frame);
            break;
        }
    }
    let rested_at = rested_at.expect("an impulse comes exactly to rest");
    assert!(
        (18..=150).contains(&rested_at),
        "rests after {rested_at} frames (0.3 s to 2.5 s)"
    );
    let peak = |from: usize, to: usize| {
        energies[from..to.min(energies.len())]
            .iter()
            .copied()
            .fold(0., f32::max)
    };
    for window in (0..rested_at.saturating_sub(12)).step_by(12) {
        assert!(
            peak(window + 12, window + 24) <= peak(window, window + 12) * 1.0001,
            "energy only falls: {energies:?}"
        );
    }
    // At rest it stays at rest and asks nothing, frame after frame.
    for _ in 0..600 {
        ring.advance(FRAME, 0.);
        assert!(ring.rests() && !ring.needs_frame());
    }
}

#[test]
fn a_kick_lifts_water_from_beside_it_and_adds_none() {
    let mut ring = Ring::new(96, 3);
    ring.kick(&bump(96, 20., 2.));
    let sum: f32 = ring.velocity.iter().sum();
    let biggest = ring.velocity.iter().fold(0_f32, |m, v| m.max(v.abs()));
    assert!(biggest > 1., "the kick moved the water: {biggest}");
    assert!(sum.abs() < 1e-3 * biggest * 96., "no mass added: {sum}");
    assert!(
        ring.velocity[20] > 0. && ring.velocity.iter().any(|&v| v < 0.),
        "a crest and a trough beside it"
    );
}

/// Talking: syllables at 4 Hz.
fn talk(t: f32) -> f32 {
    (TAU * 4. * t).sin().max(0.) * (0.6 + 0.4 * (1.3 * t).sin())
}

/// Furthest height per 0.1 s over 2 s of talk and 2.5 of silence, at `frame(n)`-second frames.
fn run(frame: impl Fn(usize) -> f32) -> Vec<f32> {
    let mut voice = Voice::new(128, 7);
    let (mut t, mut n) = (0., 0);
    let mut furthest = vec![0_f32; 45];
    while t < 4.5 {
        let dt = frame(n);
        t += dt;
        n += 1;
        voice.advance(dt, (t < 2.).then(|| talk(t)));
        let ring = voice.ring();
        assert!(ring
            .height
            .iter()
            .chain(&ring.velocity)
            .all(|x| x.is_finite()));
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let slot = ((t * 10.) as usize).min(44);
        let high = ring.surface().iter().fold(0_f32, |m, h| m.max(h.abs()));
        furthest[slot] = furthest[slot].max(high);
    }
    assert!(!voice.needs_frame(), "rests 2.5 s after the talking");
    furthest
}

#[test]
fn the_same_water_at_any_frame_rate() {
    let reference = run(|_| 1. / 240.);
    let peak = reference.iter().copied().fold(0., f32::max);
    assert!(peak > 0.2 && peak < 2., "{reference:?}");
    let rates: [&dyn Fn(usize) -> f32; 5] = [
        &|_| 1. / 24.,
        &|_| 1. / 60.,
        &|_| 1. / 144.,
        &|_| 1. / 1000.,
        &|n| [0.004, 0.03, 0.011, 0.05, 0.0][n % 5],
    ];
    for (k, rate) in rates.iter().enumerate() {
        let furthest = run(rate);
        for (slot, (a, b)) in furthest.iter().zip(&reference).enumerate().take(20).skip(3) {
            assert!(
                (a - b).abs() < 0.35 * peak,
                "rate {k}, {slot}: {furthest:?} vs {reference:?}"
            );
        }
    }
}

#[test]
fn the_voice_ripples_on_then_settles_within_two_seconds() {
    let mut voice = Voice::new(128, 11);
    let mut speaking = 0_f32;
    for frame in 0..60 {
        #[allow(clippy::cast_precision_loss)]
        voice.advance(FRAME, Some(talk(frame as f32 * FRAME)));
        speaking = speaking.max(voice.ring().amplitude());
    }
    assert!(speaking > 0.2, "speech moves the rim: {speaking}");
    let settled = (0..240)
        .position(|_| {
            voice.advance(FRAME, None);
            !voice.needs_frame()
        })
        .expect("settles");
    assert!(
        (15..=120).contains(&settled),
        "settles after {settled} frames"
    );
    assert_eq!(voice.level(), 0.);
}

#[test]
fn reduce_motion_holds_the_rim_still_and_asks_nothing() {
    let mut voice = Voice::new(128, 5);
    voice.advance(FRAME, Some(1.));
    assert!(voice.needs_frame());
    voice.set_reduce_motion(true);
    assert!(
        voice.ring().rests() && !voice.needs_frame(),
        "Reduce Motion snaps to rest"
    );
    for frame in 0..120 {
        #[allow(clippy::cast_precision_loss)]
        voice.advance(FRAME, Some(talk(frame as f32 * FRAME)));
        assert!(
            voice.ring().rests() && !voice.needs_frame(),
            "frame {frame}"
        );
    }
    voice.set_reduce_motion(false);
    voice.advance(FRAME, Some(1.));
    assert!(voice.needs_frame(), "moves again once Reduce Motion is off");
}

#[test]
fn no_two_seeds_ripple_alike() {
    let surface = |seed| {
        let mut voice = Voice::new(128, seed);
        voice.advance(FRAME, Some(0.9));
        for _ in 0..4 {
            voice.advance(FRAME, Some(0.9));
        }
        voice.ring().surface()
    };
    let (a, b) = (surface(1), surface(2));
    let peak = a.iter().fold(0_f32, |m, h| m.max(h.abs()));
    let apart = a
        .iter()
        .zip(&b)
        .fold(0_f32, |m, (x, y)| m.max((x - y).abs()));
    assert!(apart > 0.1 * peak, "{apart} apart, peak {peak}");
}

#[test]
fn bad_input_stays_finite_and_still_settles() {
    let mut voice = Voice::new(3, 9);
    for dt in [f32::NAN, f32::INFINITY, -1., 10., FRAME] {
        voice.advance(dt, Some(f32::NAN));
        voice.advance(dt, Some(7.));
        voice.ring_mut().kick(&[f32::NAN, f32::INFINITY, 1.]);
        voice.ring_mut().advance(dt, f32::NAN);
        let ring = voice.ring();
        assert!(ring.surface().iter().all(|h| h.is_finite()) && ring.amplitude().is_finite());
    }
    assert!((0..600).any(|_| {
        voice.advance(FRAME, None);
        !voice.needs_frame()
    }));
}

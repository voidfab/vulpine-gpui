//! The point feed: the same seed at the same time gives the same points, every point lies on the scene, the cloud
//! keeps its cap and drops the oldest first, a paused sweep makes and asks nothing, and a turn covers every step once.

use super::scene::Yard;
use super::*;

fn yard_sweep(seed: u64) -> SpinSweep<Yard> {
    SpinSweep::new(
        SweepSpec {
            seed,
            ..SweepSpec::default()
        },
        Yard::new(seed),
    )
}

/// The points made when the host's frames come at `times`.
fn run(sweep: &mut SpinSweep<Yard>, times: &[f64]) -> Vec<ScanPoint> {
    let mut out = Vec::new();
    sweep.start(0.0);
    for t in times {
        sweep.advance(*t, &mut out);
    }
    out
}

fn bits(ps: &[ScanPoint]) -> Vec<[u32; 4]> {
    ps.iter()
        .map(|p| {
            [
                p.at[0].to_bits(),
                p.at[1].to_bits(),
                p.at[2].to_bits(),
                p.range.to_bits(),
            ]
        })
        .collect()
}

#[test]
fn the_same_seed_at_the_same_time_gives_the_same_points() {
    // one host at 60 frames a second, another at a few uneven frames (each under a turn apart): the same points
    let even: Vec<f64> = (0..=150).map(|i| f64::from(i) / 60.0).collect();
    let a = run(&mut yard_sweep(7), &even);
    let b = run(&mut yard_sweep(7), &[0.37, 0.91, 1.66, 2.5]);
    assert!(
        a.len() > 10_000,
        "two and a half turns make points: {}",
        a.len()
    );
    assert_eq!(
        bits(&a),
        bits(&b),
        "the same seed and time, the same points"
    );
    let c = run(&mut yard_sweep(8), &[2.5]);
    assert_ne!(
        bits(&a[..100]),
        bits(&c[..100]),
        "another seed, another scan"
    );
}

#[test]
fn every_point_lies_on_the_scene_within_the_noise_bound() {
    let mut sweep = yard_sweep(3);
    let noise = sweep.spec.noise;
    let points = run(&mut sweep, &[1.0, 2.0, 3.0, 4.0, 5.9]);
    assert!(points.len() > 20_000, "three turns: {}", points.len());
    let yard = &sweep.field;
    let worst = points
        .iter()
        .map(|p| yard.distance(p.at))
        .fold(0.0f32, f32::max);
    assert!(
        worst <= noise + 1e-3,
        "every return within the noise bound of a surface: worst {worst}"
    );
    // the boxes and the posts are seen, not only the ground
    for (i, b) in yard.blocks.iter().enumerate() {
        let on = points
            .iter()
            .filter(|p| b.distance(p.at).abs() <= noise + 1e-3)
            .count();
        assert!(on > 0, "block {i} is hit");
    }
    assert!(
        yard.boxes >= 3 && yard.blocks.len() - yard.boxes >= 3,
        "boxes and posts stand"
    );
    // every return lies on the ray it was cast along, at its range
    for p in points.iter().step_by(97) {
        let d = direction(
            sweep.spec.elevation_of(p.beam, p.turn),
            sweep.spec.azimuth_of(p.step, p.turn),
        );
        for ((o, d), at) in sweep.spec.origin.iter().zip(d).zip(p.at) {
            let want = o + d * p.range;
            assert!((at - want).abs() < 1e-4, "on its ray");
        }
    }
}

#[test]
fn the_cloud_never_exceeds_its_cap_and_the_oldest_go_first() {
    let cap = 500;
    let mut cloud = ScanCloud::new(cap, 3.0);
    let point = |i: usize| ScanPoint {
        at: [i as f32, 0.0, 0.0],
        range: 1.0,
        born: i as f64,
        beam: 0,
        step: i as u32,
        turn: 0,
    };
    for i in 0..(3 * cap + 7) {
        cloud.push(point(i));
        assert!(cloud.len() <= cap, "never past its cap");
        let oldest = cloud.iter().next().map(|p| p.born as usize);
        assert_eq!(
            oldest,
            Some((i + 1).saturating_sub(cap)),
            "the oldest went first"
        );
    }
    let held: Vec<usize> = cloud.iter().map(|p| p.born as usize).collect();
    let want: Vec<usize> = (2 * cap + 7..3 * cap + 7).collect();
    assert_eq!(held, want, "the newest `cap` points, oldest first");
    // a point dims with its age on the sensor's clock and is gone after the fade
    let p = point(10);
    assert_eq!(cloud.alpha(&p, 10.0), 1.0);
    assert!((cloud.alpha(&p, 11.5) - 0.5).abs() < 1e-6);
    assert_eq!(cloud.alpha(&p, 13.0), 0.0);
}

#[test]
fn paused_it_makes_no_points_and_asks_no_frame() {
    let mut sweep = yard_sweep(5);
    let mut out = Vec::new();
    assert_eq!(sweep.advance(1.0, &mut out), 0, "not started: nothing");
    assert!(!sweep.needs_frame(1.0), "not started: no frame asked");
    sweep.start(1.0);
    assert!(sweep.needs_frame(1.0), "running: frames asked");
    assert!(sweep.advance(1.5, &mut out) > 0, "running: points");
    let beats = sweep.beats();
    sweep.set_running(1.5, false);
    // a paused second of 60 frames: none asked, none made, the clock held
    let mut asked = 0;
    for i in 1..=60 {
        let t = 1.5 + f64::from(i) / 60.0;
        asked += usize::from(sweep.needs_frame(t));
        assert_eq!(sweep.advance(t, &mut out), 0, "paused: no points");
    }
    assert_eq!(asked, 0, "paused: 0 frames asked");
    assert_eq!(sweep.beats(), beats, "no beat while paused");
    assert!(
        (sweep.clock(2.5) - 0.5).abs() < 1e-9,
        "the sensor's clock held"
    );
    // run again: it carries on from where it stopped, not from the wall's time
    sweep.set_running(2.5, true);
    assert!((sweep.clock(2.6) - 0.6).abs() < 1e-9);
    sweep.advance(2.6, &mut out);
    assert_eq!(sweep.beats(), (0.6 * BEAT_HZ).floor() as u64 + 1);
}

#[test]
fn one_turn_covers_every_azimuth_step_once() {
    // a field every ray hits and no drop-out: each (step, beam) shows up once a turn
    let spec = SweepSpec {
        steps: 721,
        beams: 5,
        dropout: 0.0,
        ..SweepSpec::default()
    };
    let wall = |_: [f32; 3], _: [f32; 3], _: f32| Some(5.0);
    let mut sweep = SpinSweep::new(spec, wall);
    sweep.start(0.0);
    let mut out = Vec::new();
    let bpt = spec.beats_per_turn();
    // just short of the turn's end: exactly one turn's beats are due
    sweep.advance(spec.turn_secs - 0.5 / BEAT_HZ, &mut out);
    assert_eq!(sweep.beats(), bpt, "one turn's beats");
    for beam in 0..spec.beams {
        let mut steps: Vec<u32> = out
            .iter()
            .filter(|p| p.beam == beam)
            .map(|p| {
                assert_eq!(p.turn, 0);
                p.step
            })
            .collect();
        steps.sort_unstable();
        assert_eq!(
            steps,
            (0..spec.steps).collect::<Vec<_>>(),
            "beam {beam}: every step once"
        );
    }
    // the next beat starts the next turn at step 0
    let made = out.len();
    sweep.advance(spec.turn_secs + 0.1 / BEAT_HZ, &mut out);
    let first = out.get(made).copied().expect("a point");
    assert_eq!((first.turn, first.step), (1, 0));
}

#[test]
fn colour_reads_range_or_height_through_the_callers_ramp() {
    let bands = Bands {
        range: (0.0, 10.0),
        height: (0.0, 2.0),
    };
    let p = ScanPoint {
        at: [0.0, 1.5, 0.0],
        range: 2.5,
        born: 0.0,
        beam: 0,
        step: 0,
        turn: 0,
    };
    assert_eq!(level(&p, PointTint::Range, &bands), 0.25);
    assert_eq!(level(&p, PointTint::Height, &bands), 0.75);
    let ramp = |t: f32| [t, 1.0 - t, 0.5];
    assert_eq!(
        colour(&p, PointTint::Height, &bands, ramp),
        [0.75, 0.25, 0.5]
    );
    assert_eq!(PointTint::Range.other(), PointTint::Height);
}

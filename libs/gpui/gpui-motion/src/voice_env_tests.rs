//! Voice_env against audio-borealis' own `borealis.test.ts` (math, config, driver and curves, the same assertions), and
//! frame for frame against borealis' driver: [`GOLDEN`] holds frames its `createDriver` made (f64, JavaScript) over
//! three scripted inputs at 60 Hz, and the f32 port must land within [`TOL`] of each field. Then the one addition:
//! silence is exact rest.

use super::*;

const DT: f32 = 1.0 / 60.0;
/// The f32 port against borealis' f64 frames: 0..1 fields to 2e-4, points (x, lift) and degrees to 2e-3.
const TOL: f32 = 2e-4;
const TOL_PT: f32 = 2e-3;

/// `seconds` of `levels` through `driver`, the last frame back (borealis' `run`).
fn run(driver: &mut Driver, seconds: f32, levels: Levels) -> AuraFrame {
    let mut frame = driver.step(DT, levels);
    let mut t = DT;
    while t < seconds {
        frame = driver.step(DT, levels);
        t += DT;
    }
    frame
}

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol * b.abs().max(1.0)
}

const LOUD: Levels = Levels::loudness(0.1);

// ── math ──────────────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn clamps_wraps_and_folds() {
    assert_eq!(clamp01(-1.0), 0.0);
    assert_eq!(clamp01(2.0), 1.0);
    assert_eq!(clamp01(0.4), 0.4);
    assert_eq!(wrap(-1.0, 10.0), 9.0);
    assert_eq!(wrap(11.0, 10.0), 1.0);
    assert_eq!(wrap_x(6.0, 10.0), -4.0);
    assert_eq!(wrap_x(-6.0, 10.0), 4.0);
}

#[test]
fn fades_a_lobe_out_at_the_edge_of_its_span() {
    assert_eq!(edge_envelope(0.0, 100.0), 1.0);
    assert_eq!(edge_envelope(54.0, 100.0), 0.0);
    assert_eq!(edge_envelope(80.0, 100.0), 0.0);
    assert!(edge_envelope(25.0, 100.0) > 0.5);
}

#[test]
fn ping_pongs_on_a_cosine() {
    assert!(ping_pong(0.0).abs() < 1e-6);
    assert!((ping_pong(0.5) - 1.0).abs() < 1e-6);
    assert!(ping_pong(1.0).abs() < 1e-6);
    assert!((ping_pong(0.25) - 0.5).abs() < 1e-6);
}

#[test]
fn gates_then_rounds_off() {
    assert_eq!(shape(0.05, 0.06), 0.0);
    assert_eq!(shape(0.06, 0.06), 0.0);
    assert!((shape(1.0, 0.06) - 1.0).abs() < 1e-5);
    assert_eq!(shape(2.0, 0.06), 1.0);
    let mut previous = 0.0;
    let mut raw = 0.07;
    while raw <= 1.0 {
        let value = shape(raw, 0.06);
        assert!(value > previous, "rises at {raw}");
        previous = value;
        raw += 0.01;
    }
    // the knee: halfway up the input is well past halfway up the output
    assert!(shape(0.53, 0.06) > 0.7);
}

#[test]
fn follows_up_faster_than_down() {
    let up = follow(0.0, 1.0, 0.05, 0.05, 0.2);
    let down = 1.0 - follow(1.0, 0.0, 0.05, 0.05, 0.2);
    assert!((up - (1.0 - (-1.0_f32).exp())).abs() < 1e-6);
    assert!((down - (1.0 - (-0.25_f32).exp())).abs() < 1e-6);
    assert!(up > down);
}

#[test]
fn draws_a_bell_that_is_1_at_the_centre_and_exactly_0_at_the_ends() {
    assert!((bell(0.0, 1.75, 0.87, 0.0) - 1.0).abs() < 1e-6);
    assert_eq!(bell(1.0, 1.75, 0.87, 0.0), 0.0);
    assert_eq!(bell(-1.0, 1.75, 0.87, 0.0), 0.0);
    assert!((bell(0.4, 1.75, 0.87, 0.0) - bell(-0.4, 1.75, 0.87, 0.0)).abs() < 1e-6);
    assert!(bell(0.4, 1.75, 0.87, 0.3) > bell(-0.4, 1.75, 0.87, 0.3));
}

#[test]
fn hashes_the_same_every_time_into_0_1() {
    assert_eq!(hash(3.0, 2.0), hash(3.0, 2.0));
    assert_ne!(hash(3.0, 2.0), hash(4.0, 2.0));
    for n in 0..200 {
        let value = hash(n as f32, 5.0);
        assert!((0.0..1.0).contains(&value));
    }
}

// ── config ────────────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn hands_out_the_apps_defaults() {
    let a = Config::default();
    assert_eq!(a, Config::default());
    assert_eq!(a.sensitivity, 3.0);
    assert_eq!(LOBES.len(), 7);
    assert_eq!(BAND_COUNT, 5);
    assert_eq!(LOBE_SPAN, 252.0);
}

// ── driver ────────────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn shows_nothing_in_silence() {
    let mut driver = Driver::default();
    let frame = run(&mut driver, 2.0, Levels::SILENCE);
    assert_eq!(frame.glow, 0.0);
    assert_eq!(frame.level, 0.0);
    assert!(frame.bands.iter().all(|b| *b == 0.0));
    assert!(frame.is_blank());
    assert!(driver.at_rest());
}

#[test]
fn rises_on_a_voice_and_falls_after_it() {
    let mut driver = Driver::default();
    let up = run(&mut driver, 1.0, LOUD);
    assert!(up.glow > 0.95);
    assert!((up.height - driver.config.reach * up.glow).abs() < 1e-5);
    assert!((up.width - (0.85 + driver.config.spread * up.glow)).abs() < 1e-5);
    let down = run(&mut driver, 1.5, Levels::SILENCE);
    assert!(down.glow < 0.05);
    assert!(down.glow < up.glow);
}

#[test]
fn stays_under_the_gate() {
    // 0.06 / 15: the gained loudness sits exactly on the threshold
    let frame = run(&mut Driver::default(), 1.0, Levels::loudness(0.004));
    assert_eq!(frame.glow, 0.0);
}

#[test]
fn scales_a_quiet_voice_up_to_its_own_peak_with_auto_gain() {
    let quiet = Levels::loudness(0.03);
    let with_gain = run(&mut Driver::default(), 1.0, quiet);
    let config = Config {
        auto_gain: false,
        ..Config::default()
    };
    let without = run(&mut Driver::new(config), 1.0, quiet);
    assert!(with_gain.level > 0.95);
    assert!(without.level < 0.8);
    assert!(without.level > 0.6);
}

#[test]
fn takes_the_bands_it_is_given_and_shapes_its_own_otherwise() {
    let given = run(
        &mut Driver::default(),
        1.0,
        Levels {
            loudness: 0.1,
            bands: Some([0.0, 0.0, 1.0, 0.0, 0.0]),
        },
    );
    assert!(given.bands[2] > 0.95);
    assert_eq!(given.bands[0], 0.0);
    assert_eq!(given.bands[4], 0.0);
    let shaped = run(&mut Driver::default(), 1.0, LOUD);
    assert!(shaped.bands.iter().any(|b| *b > 0.0));
}

#[test]
fn slides_the_lobes_while_a_voice_is_heard_and_holds_them_in_silence() {
    let mut driver = Driver::default();
    let still = run(&mut driver, 0.5, Levels::SILENCE);
    assert_eq!(still.flow, 0.0);
    let moving = run(&mut driver, 0.5, LOUD);
    assert!(moving.flow > 0.0);
    let later = run(&mut driver, 0.5, LOUD);
    assert_ne!(later.flow, moving.flow);
    let config = Config {
        flow: 0.0,
        ..Config::default()
    };
    assert_eq!(run(&mut Driver::new(config), 1.0, LOUD).flow, 0.0);
}

#[test]
fn keeps_every_lobe_inside_the_span_and_fades_it_at_the_edges() {
    let mut driver = Driver::default();
    let span = LOBE_SPAN * driver.config.lobe_spacing;
    for _ in 0..300 {
        let frame = driver.step(DT, LOUD);
        for x in frame.lobe_x {
            assert!(x.abs() <= span / 2.0 + 1e-4);
        }
        for a in frame.lobe_amplitude {
            assert!((0.0..=1.3).contains(&a));
        }
    }
}

#[test]
fn drifts_the_hue_out_and_back_or_not_at_all() {
    let mut driver = Driver::default();
    let range = driver.config.hue_range;
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    let mut t = 0.0;
    while t < driver.config.hue_duration {
        let hue = driver.step(DT, Levels::SILENCE).hue;
        low = low.min(hue);
        high = high.max(hue);
        t += DT;
    }
    assert!((low + range).abs() < 0.5);
    assert!((high - range).abs() < 0.5);
    let config = Config {
        hue_range: 0.0,
        ..Config::default()
    };
    assert_eq!(run(&mut Driver::new(config), 1.0, LOUD).hue, 0.0);
}

#[test]
fn breathes_in_silence_when_asked_to() {
    let config = Config {
        idle: 0.5,
        ..Config::default()
    };
    let mut driver = Driver::new(config);
    let mut frames = Vec::new();
    let mut t = 0.0;
    while t < config.breathe_duration {
        frames.push(driver.step(DT, Levels::SILENCE).glow);
        t += DT;
    }
    let max = frames.iter().copied().fold(0.0_f32, f32::max);
    let min = frames.iter().copied().fold(1.0_f32, f32::min);
    assert!(max > 0.5);
    assert!(min >= 0.0);
    assert!(max - min > 0.3);
    assert!(!driver.at_rest(), "a breathing glow never rests");
}

#[test]
fn resets_to_silence() {
    let mut driver = Driver::default();
    run(&mut driver, 1.0, LOUD);
    driver.reset();
    assert_eq!(driver.state().level, 0.0);
    assert_eq!(driver.state().phase, 0.0);
    assert_eq!(driver.state().time, 0.0);
    assert_eq!(driver.step(DT, Levels::SILENCE).glow, 0.0);
}

// ── curves ────────────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn rests_the_hills_centre_first_then_outward_in_pairs() {
    let offsets: Vec<f32> = (0..5).map(|k| curve_offset(k, 5, 0.5)).collect();
    assert_eq!(offsets, [0.0, -0.25, 0.25, -0.5, 0.5]);
    assert_eq!(curve_offset(0, 1, 0.5), 0.0);
    assert_eq!(curve_offset(9, 3, 0.5), 0.5);
}

#[test]
fn stands_the_hills_on_the_bands_low_to_high() {
    assert_eq!(
        (0..5).map(|k| curve_band(k, 5)).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4]
    );
    assert_eq!(
        (0..3).map(|k| curve_band(k, 3)).collect::<Vec<_>>(),
        [0, 2, 4]
    );
    assert_eq!(curve_band(0, 1), 0);
}

#[test]
fn samples_one_hill_per_band_across_the_width_never_below_the_base() {
    let mut driver = Driver::default();
    let frame = run(
        &mut driver,
        1.0,
        Levels {
            loudness: 0.1,
            bands: Some([1.0; 5]),
        },
    );
    let hills = frame.curves(400.0, 80.0, 1.0, 1.0, 40);
    assert_eq!(hills.len(), 5);
    let base = driver.config.curve_offset;
    for hill in &hills {
        assert_eq!(hill.len(), 41);
        assert_eq!(hill[0][0], 0.0);
        assert_eq!(hill[40][0], 400.0);
        for p in hill {
            assert!(p[1] >= base - 1e-6);
        }
        let crest = hill.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!(crest > base + 1.0);
        assert!(crest <= 80.0 * driver.config.curve_ceiling + base + 1e-4);
    }
    assert!((hills[3][40][1] - base).abs() < 1e-5);
}

#[test]
fn draws_no_hills_at_a_count_of_0() {
    let config = Config {
        curve_count: 0.0,
        ..Config::default()
    };
    let frame = run(&mut Driver::new(config), 1.0, LOUD);
    assert!(frame.curves(400.0, 80.0, 1.0, 1.0, 40).is_empty());
}

// ── frame for frame against borealis' driver ──────────────────────────────────────────────────────────────────

struct Golden {
    scenario: char,
    step: u32,
    level: f32,
    glow: f32,
    height: f32,
    width: f32,
    hue: f32,
    lift: f32,
    bend: f32,
    flow: f32,
    bands: [f32; 5],
    lobe_x: [f32; 7],
    lobe_amplitude: [f32; 7],
}

/// The scripted inputs: A, a loudness of 0.1 for 60 steps then silence for 60; B, 0.05 with bands read; C, a
/// loudness swinging on a sine (`0.05 + 0.04 sin(11 t)`).
fn input(scenario: char, step: u32) -> Levels {
    let t = step as f32 * DT;
    match scenario {
        'A' if step <= 60 => Levels::loudness(0.1),
        'A' => Levels::SILENCE,
        'B' => Levels {
            loudness: 0.05,
            bands: Some([0.2, 0.9, 0.5, 0.1, 0.7]),
        },
        _ => Levels::loudness(0.05 + 0.04 * (t * 11.0).sin()),
    }
}

/// borealis' `createDriver()` frames (`DT` = 1/60 s), at the steps named.
#[rustfmt::skip]
const GOLDEN: [Golden; 14] = [
    Golden { scenario: 'A', step: 1, level: 0.2834687, glow: 0.46935675, height: 0.79790646, width: 1.3428246, hue: -23.999086, lift: 28.161404, bend: 0.46935675, flow: 0.0021912078, bands: [0.20273769, 0.2834687, 0.041953526, 0.08168426, 0.172338], lobe_x: [0.46935675, -30.130644, 31.069357, -60.730644, 61.669357, -91.33064, 92.269356], lobe_amplitude: [0.7419031, 0.58307683, 0.58014756, 0.5053069, 0.49859872, 0.25886688, 0.24771845] },
    Golden { scenario: 'A', step: 10, level: 0.964326, glow: 0.9784403, height: 1.6633484, width: 1.8773623, hue: -23.908672, lift: 58.706417, bend: 0.9784403, flow: 0.03900631, bands: [0.94842607, 0.61344236, 0.20183364, 0.6104458, 0.30353597], lobe_x: [8.355152, -22.244848, 38.95515, -52.84485, 69.55515, -83.44485, 100.15515], lobe_amplitude: [1.2567501, 0.71156585, 0.6501484, 0.6286575, 0.49402568, 0.44869983, 0.19283114] },
    Golden { scenario: 'A', step: 30, level: 0.9999546, glow: 0.99997276, height: 1.6999537, width: 1.8999714, hue: -23.18222, lift: 59.998367, bend: 0.99997276, flow: 0.13212396, bands: [0.75005996, 0.6652772, 0.5162076, 0.5597583, 0.31880572], lobe_x: [28.300955, -2.299046, 58.900955, -32.899048, 89.50095, -63.499046, -94.099045], lobe_amplitude: [1.0520387, 0.9609336, 0.6911387, 0.7509827, 0.28895208, 0.71756613, 0.30119866] },
    Golden { scenario: 'A', step: 60, level: 1.0, glow: 1.0, height: 1.7, width: 1.9, hue: -20.784609, lift: 60.0, bend: 1.0, flow: 0.27217966, bands: [0.934982, 0.3960097, 0.5077756, 0.60076433, 0.5073312], lobe_x: [58.300884, 27.700886, 88.90089, -2.8991148, -94.69911, -33.499115, -64.09911], lobe_amplitude: [0.9090348, 0.896046, 0.34367204, 0.9544815, 0.26118365, 0.797455, 0.5852101] },
    Golden { scenario: 'A', step: 61, level: 0.9200444, glow: 0.9512294, height: 1.61709, width: 1.8487909, hue: -20.6791, lift: 57.073765, bend: 0.9512294, flow: 0.2766205, bands: [0.8696262, 0.3683284, 0.4722818, 0.5587706, 0.4718685], lobe_x: [59.252113, 28.652115, 89.85211, -1.9478855, -93.74789, -32.547886, -63.147884], lobe_amplitude: [0.8649336, 0.8687035, 0.32191554, 0.93002194, 0.26790604, 0.78420603, 0.58069533] },
    Golden { scenario: 'A', step: 90, level: 0.082085, glow: 0.22313017, height: 0.37932128, width: 1.0842867, hue: -16.970562, lift: 13.38781, bend: 0.22313017, flow: 0.34291822, bands: [0.1063371, 0.04503886, 0.057750188, 0.06832596, 0.057699643], lobe_x: [73.45309, 42.853085, 104.053085, 12.253084, -79.54691, -18.346916, -48.946915], lobe_amplitude: [0.37963244, 0.54514456, 0.07866597, 0.6326003, 0.31209576, 0.61430496, 0.5089486] },
    Golden { scenario: 'A', step: 120, level: 0.006737947, glow: 0.049787067, height: 0.084638014, width: 0.9022764, hue: -12.0, lift: 2.987224, bend: 0.049787067, flow: 0.35870212, bands: [0.0120939, 0.0051223463, 0.006568027, 0.0077708275, 0.006562279], lobe_x: [76.834, 46.233997, -106.76601, 15.633996, -76.166, -14.966003, -45.566], lobe_amplitude: [0.3174511, 0.4998941, 0.04625049, 0.5926213, 0.32043698, 0.5926329, 0.50205606] },
    Golden { scenario: 'B', step: 1, level: 0.2834687, glow: 0.46935675, height: 0.79790646, width: 1.3428246, hue: -23.999086, lift: 28.161404, bend: 0.46935675, flow: 0.0021912078, bands: [0.05380656, 0.2834687, 0.15223318, 0.02099768, 0.21785094], lobe_x: [0.46935675, -30.130644, 31.069357, -60.730644, 61.669357, -91.33064, 92.269356], lobe_amplitude: [0.63765323, 0.6545948, 0.6513062, 0.5276463, 0.52064157, 0.25886688, 0.24771845] },
    Golden { scenario: 'B', step: 15, level: 0.99326205, glow: 0.9959518, height: 1.693118, width: 1.8957493, hue: -23.794676, lift: 59.757107, bend: 0.9959518, flow: 0.06214337, bands: [0.18853585, 0.99326205, 0.53341854, 0.07357497, 0.7633403], lobe_x: [13.31111, -17.28889, 43.91111, -47.88889, 74.51111, -78.48889, 105.11111], lobe_amplitude: [0.7214677, 0.94982105, 0.8213351, 0.9235802, 0.62411934, 0.64880645, 0.13588172] },
    Golden { scenario: 'B', step: 45, level: 0.9999997, glow: 0.9999998, height: 1.6999997, width: 1.8999999, hue: -22.17311, lift: 59.99999, bend: 0.9999998, flow: 0.20215166, bands: [0.18981476, 0.9999997, 0.5370369, 0.07407405, 0.76851827], lobe_x: [43.300884, 12.700886, 73.90089, -17.899115, 104.500885, -48.499115, -79.09911], lobe_amplitude: [0.6215454, 0.9631715, 0.5441205, 1.108426, 0.1311705, 1.0522674, 0.64104074] },
    Golden { scenario: 'C', step: 5, level: 0.8111244, glow: 0.8819673, height: 1.4993443, width: 1.7760657, hue: -23.977158, lift: 52.918037, bend: 0.8819673, flow: 0.016769813, bands: [0.76077706, 0.72265726, 0.06030524, 0.4618735, 0.41133726], lobe_x: [3.592094, -27.007906, 34.192093, -57.607906, 64.79209, -88.20791, 95.3921], lobe_amplitude: [1.13136, 0.6042618, 0.5813858, 0.64920014, 0.58594257, 0.40877292, 0.29059878] },
    Golden { scenario: 'C', step: 30, level: 0.6682762, glow: 0.7851879, height: 1.3348194, width: 1.6744473, hue: -23.18222, lift: 47.111275, bend: 0.7851879, flow: 0.12525642, bands: [0.46760723, 0.22250682, 0.27657324, 0.22048944, 0.14704116], lobe_x: [26.829926, -3.770075, 57.429924, -34.370075, 88.02992, -64.97008, -95.570076], lobe_amplitude: [0.8732443, 0.7926874, 0.5815452, 0.6356553, 0.2616187, 0.497303, 0.19651683] },
    Golden { scenario: 'C', step: 60, level: 0.7527714, glow: 0.8433306, height: 1.433662, width: 1.7354971, hue: -20.784609, lift: 50.59984, bend: 0.8433306, flow: 0.2588199, bands: [0.32742602, 0.28088197, 0.43407407, 0.31795144, 0.20494336], lobe_x: [55.439224, 24.839226, 86.03922, -5.7607746, -97.560776, -36.360775, -66.96078], lobe_amplitude: [0.6227246, 0.85867196, 0.36177343, 0.74146146, 0.17016268, 0.71129006, 0.5072413] },
    Golden { scenario: 'C', step: 90, level: 0.9223974, glow: 0.9526883, height: 1.6195701, width: 1.8503227, hue: -16.970562, lift: 57.161297, bend: 0.9526883, flow: 0.39056903, bands: [0.44641116, 0.46373975, 0.42878813, 0.3665036, 0.29395747], lobe_x: [83.65988, 53.059887, -99.94012, 22.459885, -69.34012, -8.140115, -38.740116], lobe_amplitude: [0.3950794, 0.6948369, 0.17175616, 0.7728397, 0.4918985, 0.91965425, 0.81219465] },
];

#[test]
fn every_frame_matches_borealis_driver() {
    for scenario in ['A', 'B', 'C'] {
        let mut driver = Driver::default();
        let wanted: Vec<&Golden> = GOLDEN.iter().filter(|g| g.scenario == scenario).collect();
        let last = wanted.iter().map(|g| g.step).max().unwrap();
        for step in 1..=last {
            let frame = driver.step(DT, input(scenario, step));
            let Some(g) = wanted.iter().find(|g| g.step == step) else {
                continue;
            };
            let at = format!("{scenario} step {step}");
            let pairs = [
                ("level", frame.level, g.level, TOL),
                ("glow", frame.glow, g.glow, TOL),
                ("height", frame.height, g.height, TOL),
                ("width", frame.width, g.width, TOL),
                ("hue", frame.hue, g.hue, TOL_PT),
                ("lift", frame.lift, g.lift, TOL_PT),
                ("bend", frame.bend, g.bend, TOL),
                ("flow", frame.flow, g.flow, TOL),
            ];
            for (name, got, want, tol) in pairs {
                assert!(close(got, want, tol), "{at}: {name} {got} != {want}");
            }
            for i in 0..5 {
                assert!(
                    close(frame.bands[i], g.bands[i], TOL),
                    "{at}: band {i} {} != {}",
                    frame.bands[i],
                    g.bands[i]
                );
            }
            for i in 0..7 {
                assert!(
                    close(frame.lobe_x[i], g.lobe_x[i], TOL_PT),
                    "{at}: lobe {i} x {} != {}",
                    frame.lobe_x[i],
                    g.lobe_x[i]
                );
                assert!(
                    close(frame.lobe_amplitude[i], g.lobe_amplitude[i], TOL),
                    "{at}: lobe {i} amplitude {} != {}",
                    frame.lobe_amplitude[i],
                    g.lobe_amplitude[i]
                );
            }
        }
    }
}

/// borealis' `curves(frame, 400, 80, 1, 1, 8)` after a second of 0.1 with bands `[1, 0.5, 0.8, 0.3, 0.6]`.
#[rustfmt::skip]
const GOLDEN_HILLS: [[[f32; 2]; 9]; 5] = [
    [[0.0, -1.5], [50.0, 5.3274026], [100.0, 16.589226], [150.0, 28.528625], [200.0, 38.02305], [250.0, 39.883507], [300.0, 32.13563], [350.0, 20.5893], [400.0, 8.848326]],
    [[0.0, 11.062465], [50.0, 18.919613], [100.0, 21.865559], [150.0, 16.38319], [200.0, 8.02104], [250.0, 0.38159248], [300.0, -1.5], [350.0, -1.5], [400.0, -1.5]],
    [[0.0, -1.5], [50.0, -1.5], [100.0, -0.6220978], [150.0, 10.04858], [200.0, 22.479612], [250.0, 31.995983], [300.0, 30.34763], [350.0, 19.546219], [400.0, 7.227351]],
    [[0.0, 13.841663], [50.0, 12.12597], [100.0, 4.552954], [150.0, -1.5], [200.0, -1.5], [250.0, -1.5], [300.0, -1.5], [350.0, -1.5], [400.0, -1.5]],
    [[0.0, -1.5], [50.0, -1.5], [100.0, -1.5], [150.0, -1.5], [200.0, -1.5], [250.0, -1.5], [300.0, -1.2437376], [350.0, 10.454821], [400.0, 22.84206]],
];

#[test]
fn the_hills_match_borealis_curves() {
    let mut driver = Driver::default();
    let mut frame = driver.step(DT, Levels::SILENCE);
    let levels = Levels {
        loudness: 0.1,
        bands: Some([1.0, 0.5, 0.8, 0.3, 0.6]),
    };
    driver.reset();
    for _ in 0..60 {
        frame = driver.step(DT, levels);
    }
    let hills = frame.curves(400.0, 80.0, 1.0, 1.0, 8);
    for (k, (hill, want)) in hills.iter().zip(GOLDEN_HILLS).enumerate() {
        for (i, (p, w)) in hill.iter().zip(want).enumerate() {
            assert!(
                close(p[1], w[1], TOL_PT),
                "hill {k} point {i}: {} != {}",
                p[1],
                w[1]
            );
        }
    }
}

// ── the one addition: exact rest ──────────────────────────────────────────────────────────────────────────────

#[test]
fn silence_after_a_voice_comes_to_exact_rest_and_asks_for_nothing() {
    let mut driver = Driver::default();
    run(&mut driver, 1.0, LOUD);
    assert!(!driver.at_rest());
    let mut steps = 0;
    while !driver.at_rest() {
        let frame = driver.step(DT, Levels::SILENCE);
        steps += 1;
        assert!(steps < 60 * 4, "never rested");
        if driver.at_rest() {
            assert_eq!(frame.glow, 0.0, "the resting frame paints nothing");
            assert!(frame.is_blank());
        }
    }
    // about 2 s of release (0.2 s to 1e-4, the bands' a little slower)
    assert!((90..=150).contains(&steps), "rested after {steps} steps");
    let frame = driver.step(DT, Levels::SILENCE);
    assert_eq!(frame.glow, 0.0);
    assert_eq!(frame.level, 0.0);
    assert_eq!(frame.lift, 0.0);
}

// ──: voice-ring's adaptive noise floor ─────────────────────────────────────────────────────────────────

/// A fan's RMS read 30 times a second: `level` with a little deterministic flutter (about 3 %).
fn fan(level: f32, k: usize) -> f32 {
    let t = k as f32 / 30.0;
    level * (1.0 + 0.02 * (t * 37.0).sin() + 0.01 * (t * 91.0 + 1.3).sin())
}

#[test]
fn a_fan_never_reads_as_a_voice() {
    let config = Config::default();
    assert!(
        config.audible(fan(0.02, 0)),
        "without the floor a fan passes the gate"
    );
    let mut floor = NoiseFloor::default();
    let mut driver = Driver::default();
    for k in 0..30 * 20 {
        let heard = floor.read(fan(0.02, k), 1.0 / 30.0);
        assert!(!config.audible(heard), "reading {k}: the fan reads {heard}");
        let frame = driver.step(1.0 / 30.0, Levels::loudness(heard));
        assert!(frame.is_blank(), "reading {k}: the glow rose on a fan");
    }
    assert!(driver.at_rest());
}

#[test]
fn a_voice_over_the_fan_still_reads() {
    let config = Config::default();
    let mut floor = NoiseFloor::default();
    for k in 0..30 * 5 {
        floor.read(fan(0.02, k), 1.0 / 30.0);
    }
    // syllables four a second over the fan: half of each beat a voice at 0.08 RMS on top
    let mut driver = Driver::default();
    let mut loudest = 0.0f32;
    let mut heard_any = 0;
    for k in 0..30 * 3 {
        let t = k as f32 / 30.0;
        let voice = if (t * 4.0).fract() < 0.5 { 0.08 } else { 0.0 };
        let heard = floor.read(fan(0.02, k) + voice, 1.0 / 30.0);
        heard_any += usize::from(config.audible(heard));
        loudest = loudest.max(driver.step(1.0 / 30.0, Levels::loudness(heard)).glow);
    }
    assert!(
        heard_any >= 30,
        "the syllables are heard: {heard_any} readings"
    );
    assert!(loudest > 0.5, "the glow rises with the voice: {loudest}");
}

#[test]
fn the_floor_drops_at_once_and_creeps_up_over_eight_seconds() {
    let mut floor = NoiseFloor::default();
    assert_eq!(floor.floor(), 1.0, "no floor before the first reading");
    assert_eq!(
        floor.read(0.05, 1.0 / 30.0),
        0.0,
        "the first reading is the floor"
    );
    assert_eq!(floor.floor(), 0.05);
    assert_eq!(
        floor.read(0.01, 1.0 / 30.0),
        0.0,
        "a quieter reading is the floor at once"
    );
    assert_eq!(floor.floor(), 0.01);
    // the seeding half second ends on the quiet reading
    for _ in 0..13 {
        floor.read(0.01, 1.0 / 30.0);
    }
    // a louder steady sound: held well above the floor, its first HOLD seconds creep at CREEP_HELD, then at CREEP
    for _ in 0..90 {
        floor.read(0.05, 1.0 / 30.0);
    }
    let came = (floor.floor() - 0.01) / 0.04;
    let slow = 1.0 - (-NoiseFloor::HOLD / NoiseFloor::CREEP_HELD).exp();
    assert!(
        (came - slow).abs() < 0.01,
        "came {came} of the way in the held 3 s, want {slow}"
    );
    let at_hold = floor.floor();
    for _ in 0..240 {
        floor.read(0.05, 1.0 / 30.0);
    }
    let left = (0.05 - floor.floor()) / (0.05 - at_hold);
    assert!(
        (left - (-1.0f32).exp()).abs() < 0.01,
        "after CREEP more seconds {left} of the way is left"
    );
    // upstream's reading over the floor: (value - floor) / max(0.05, 1 - floor)
    let mut high = NoiseFloor::default();
    high.read(0.97, 0.0);
    assert!((high.read(0.99, 0.0) - 0.02 / 0.05).abs() < 1e-6);
    assert_eq!(high.read(f32::NAN, 0.1), 0.0, "no reading is silence");
}

/// Finding 4: a quiet vowel held 2.5 s over a fan keeps most of its height over the floor (upstream's 8 s creep took 27
/// % of it by then); the fan alone still reads as silence.
#[test]
fn a_quiet_held_vowel_over_a_fan_does_not_fade() {
    let mut floor = NoiseFloor::default();
    for k in 0..30 * 4 {
        floor.read(fan(0.02, k), 1.0 / 30.0);
    }
    let mut first = None;
    let mut last = 0.0;
    for k in 0..(30.0 * 2.5) as usize {
        let heard = floor.read(fan(0.02, 120 + k) + 0.02, 1.0 / 30.0);
        first.get_or_insert(heard);
        last = heard;
    }
    let first = first.expect("readings");
    assert!(
        last >= 0.85 * first,
        "a held vowel kept {:.0} % of its height over the floor after 2.5 s",
        100.0 * last / first
    );
    assert!(Config::default().audible(last));
}

/// Finding 4: the floor is seeded from the quietest of the first half second of readings, not from the first one: while
/// it seeds it only falls, never creeps up.
#[test]
fn the_floor_seeds_from_the_quietest_of_the_first_readings() {
    let mut floor = NoiseFloor::default();
    floor.read(0.06, 1.0 / 30.0);
    for _ in 0..5 {
        floor.read(0.09, 1.0 / 30.0);
    }
    assert_eq!(floor.floor(), 0.06, "seeding: the floor only falls");
    floor.read(0.01, 1.0 / 30.0);
    assert_eq!(floor.floor(), 0.01, "the quietest so far");
    for _ in 0..7 {
        floor.read(0.09, 1.0 / 30.0);
    }
    assert_eq!(
        floor.floor(),
        0.01,
        "still seeding (under half a second): no creep"
    );
}

/// A fan that starts while the mic is open (the floor seeded on a quiet room) is taken out within 18 s: the slow
/// creep for a held reading lasts its first 3 s only.
#[test]
fn a_fan_that_starts_mid_listen_fades_out() {
    let config = Config::default();
    let mut floor = NoiseFloor::default();
    for _ in 0..30 {
        floor.read(0.0, 1.0 / 30.0);
    }
    // the last reading the fan was heard (near the gate its flutter crosses it a few times before it is gone)
    let mut last_heard = None;
    for k in 0..30 * 25 {
        if config.audible(floor.read(fan(0.02, k), 1.0 / 30.0)) {
            last_heard = Some(k as f32 / 30.0);
        }
    }
    let gone = last_heard.expect("the fan was heard at first, as it starts");
    assert!(gone <= 18.0, "the fan read as a voice for {gone} s");
}

// ──: the lobes follow a real spectrum ──────────────────────────────────────────────────

/// The band tap's 16 centres (log-spaced, 80 Hz to 5 kHz: what a `speak-bands` or `level-bands` line holds).
fn tap_centres() -> Vec<f32> {
    (0..16)
        .map(|i| 80.0 * (5_000.0f32 / 80.0).powf((i as f32 + 0.5) / 16.0))
        .collect()
}

/// A tap reading with only the bins of lobe band `band` lit (at `value`), the rest dark.
fn only_band(band: usize, value: f32) -> Vec<f32> {
    tap_centres()
        .iter()
        .map(|hz| if band_of_hz(*hz) == band { value } else { 0.0 })
        .collect()
}

#[test]
fn the_tap_s_bins_fold_into_the_five_lobe_bands() {
    assert_eq!(band_of_hz(91.0), 0, "a voice's fundamental is the lows");
    assert_eq!(band_of_hz(335.0), 1);
    assert_eq!(band_of_hz(730.0), 2, "a vowel's first formant is the mids");
    assert_eq!(band_of_hz(2_066.0), 3);
    assert_eq!(band_of_hz(4_394.0), 4, "sibilance is the highs");
    let centres = tap_centres();
    let held: Vec<usize> = (0..BAND_COUNT)
        .map(|b| centres.iter().filter(|hz| band_of_hz(**hz) == b).count())
        .collect();
    assert_eq!(
        held,
        vec![4, 3, 4, 3, 2],
        "every band holds a bin of the tap"
    );
    for band in 0..BAND_COUNT {
        let grouped = group_bands(&only_band(band, 0.8), &centres);
        for (b, v) in grouped.iter().enumerate() {
            if b == band {
                assert!(
                    (v - 0.8).abs() < 1e-5,
                    "band {band} reads its bins: {grouped:?}"
                );
            } else {
                assert_eq!(*v, 0.0, "band {band} lights band {b}: {grouped:?}");
            }
        }
    }
    // one bright bin of four lights its band by the power mean (0.8 / 2), not the plain mean (0.8 / 4)
    let mut one = vec![0.0f32; 16];
    one[0] = 0.8;
    assert!((group_bands(&one, &centres)[0] - 0.4).abs() < 1e-5);
    // a bin without a centre is left out; a non-finite one reads 0
    assert_eq!(group_bands(&[0.5, 0.5], &[91.0]), [0.5, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(group_bands(&[f32::NAN], &[91.0]), [0.0; BAND_COUNT]);
}

/// The lobes of a band-shaped reading: a spectrum lit only in one band, held half a second at a speaking loudness,
/// lights the lobes on that band (each at its full height, 1.3 of its size) and leaves the others at their resting
/// 0.6; the wobble shaped from the loudness alone lights every band.
#[test]
fn a_band_shaped_spectrum_lights_its_lobes_and_not_the_others() {
    let centres = tap_centres();
    let height = |frame: &AuraFrame, i: usize| {
        let span = LOBE_SPAN * frame.config.lobe_spacing;
        frame.lobe_amplitude[i] / edge_envelope(frame.lobe_x[i], span)
    };
    for band in [0usize, 1, 2, 4] {
        let mut driver = Driver::default();
        driver.config.flow = 0.0;
        let levels = Levels {
            loudness: 0.08,
            bands: Some(group_bands(&only_band(band, 0.8), &centres)),
        };
        let frame = run(&mut driver, 0.5, levels);
        for (i, lobe) in LOBES.iter().enumerate() {
            let h = height(&frame, i);
            if lobe.band == band {
                assert!(h > 1.25, "band {band}: lobe {i} on it stands {h}");
            } else {
                assert!(
                    h < 0.65,
                    "band {band}: lobe {i} on band {} stands {h}",
                    lobe.band
                );
            }
        }
    }
    // the high mids hold no lobe: lit alone, every lobe rests
    let mut driver = Driver::default();
    driver.config.flow = 0.0;
    let frame = run(
        &mut driver,
        0.5,
        Levels {
            loudness: 0.08,
            bands: Some(group_bands(&only_band(3, 0.8), &centres)),
        },
    );
    assert!((0..LOBES.len()).all(|i| height(&frame, i) < 0.65));
    // the control: the loudness alone lights every band (each at some point of half a second's wobble)
    let mut driver = Driver::default();
    driver.config.flow = 0.0;
    let mut most = [0.0f32; BAND_COUNT];
    for _ in 0..30 {
        let frame = driver.step(DT, Levels::loudness(0.08));
        for (m, b) in most.iter_mut().zip(frame.bands) {
            *m = m.max(b);
        }
    }
    assert!(
        most.iter().all(|b| *b > 0.3),
        "the wobble lights every band: {most:?}"
    );
}

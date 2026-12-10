//! The Scope's real voice. The first test: on a 220 Hz sine the trigger stays phase-locked across buffers (every
//! frame's wave is the same wave), and the delay-embedded phase portrait is a circle (its radius varies under 5%).

use crate::wave::{capture, Wave, FRONT, TAIL, TEXELS, VIEW, WAVE};

const RATE: f32 = 24_000.0;

fn sine(hz: f64, amp: f64, from: usize, n: usize) -> Vec<f32> {
    (from..from + n)
        .map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin()) as f32)
        .collect()
}

/// The portrait's radius at each drawn sample: the sample against the one `delay` later.
fn radii(w: &Wave) -> Vec<f64> {
    let d = w.delay.round() as usize;
    (FRONT..FRONT + VIEW)
        .map(|i| {
            let (a, b) = (f64::from(w.samples[i]), f64::from(w.samples[i + d]));
            a.hypot(b)
        })
        .collect()
}

#[test]
fn a_steady_voice_is_phase_locked_across_buffers() {
    // buffers that start at arbitrary offsets, as the played audio's frames do
    let waves: Vec<Wave> = [0, 37, 311, 1_000, 4_113, 9_999]
        .into_iter()
        .map(|from| {
            capture(&sine(220.0, 0.3, from, 2_048), RATE, Some(220.0)).expect("a sine has an edge")
        })
        .collect();
    for w in &waves[1..] {
        for i in FRONT..FRONT + VIEW {
            let (a, b) = (waves[0].samples[i], w.samples[i]);
            assert!(
                (a - b).abs() < 0.02,
                "sample {i}: {a} against {b}: the trigger drifted"
            );
        }
    }
}

#[test]
fn the_trigger_puts_a_rising_zero_crossing_at_the_front_margin() {
    let w = capture(&sine(220.0, 0.3, 123, 2_048), RATE, Some(220.0)).unwrap();
    assert!(
        w.samples[FRONT - 1] < 0.0 && w.samples[FRONT + 1] > 0.0,
        "an edge at FRONT"
    );
    assert!(w.samples[FRONT].abs() < 0.05, "and it is the crossing");
}

#[test]
fn the_phase_portrait_of_a_sine_is_a_circle() {
    let w = capture(&sine(220.0, 0.3, 500, 2_048), RATE, Some(220.0)).unwrap();
    let r = radii(&w);
    let mean = r.iter().sum::<f64>() / r.len() as f64;
    let var = r.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / r.len() as f64;
    let cv = var.sqrt() / mean;
    assert!(
        cv < 0.05,
        "radius CV {cv:.4} (a quarter period apart a sine is a circle)"
    );
}

#[test]
fn the_delay_is_a_quarter_of_the_pitch_period() {
    let w = capture(&sine(220.0, 0.3, 0, 2_048), RATE, Some(220.0)).unwrap();
    let quarter = RATE / (4.0 * 220.0);
    assert!(
        (w.delay - quarter).abs() < 0.01,
        "{} against {quarter}",
        w.delay
    );
    let unvoiced = capture(&sine(220.0, 0.3, 0, 2_048), RATE, None).unwrap();
    assert!(
        unvoiced.delay >= 2.0 && unvoiced.delay <= TAIL as f32,
        "a default delay in bounds"
    );
}

#[test]
fn the_wave_is_scaled_to_a_peak_under_one_whatever_the_level() {
    for amp in [0.3, 0.9] {
        let w = capture(&sine(220.0, amp, 0, 2_048), RATE, Some(220.0)).unwrap();
        let peak = w.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((0.85..=0.95).contains(&peak), "amp {amp}: peak {peak}");
    }
}

/// A quiet tail is not blown up to full height: the gain is capped (20x), so a 0.02 peak draws at 0.4.
#[test]
fn a_quiet_tail_stays_small() {
    let w = capture(&sine(220.0, 0.02, 0, 2_048), RATE, Some(220.0)).unwrap();
    let peak = w.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!((0.35..=0.45).contains(&peak), "peak {peak}");
}

#[test]
fn silence_a_short_frame_and_a_bad_rate_have_no_wave() {
    assert!(capture(&vec![0.0; 2_048], RATE, None).is_none(), "silence");
    assert!(
        capture(&vec![0.001; 2_048], RATE, None).is_none(),
        "a hum under the floor"
    );
    assert!(
        capture(&sine(220.0, 0.3, 0, 300), RATE, None).is_none(),
        "too short"
    );
    assert!(
        capture(&sine(220.0, 0.3, 0, 2_048), 0.0, None).is_none(),
        "no rate"
    );
    assert!(
        capture(&vec![0.3; 2_048], RATE, None).is_none(),
        "a flat line has no edge"
    );
}

#[test]
fn the_texture_row_holds_the_samples_then_the_delay_then_the_live_flag() {
    let w = capture(&sine(220.0, 0.3, 0, 2_048), RATE, Some(220.0)).unwrap();
    let row = w.texels();
    assert_eq!(row.len(), TEXELS);
    assert_eq!(&row[..WAVE], &w.samples[..]);
    assert_eq!((row[WAVE], row[WAVE + 1]), (w.delay, 1.0));
    assert_eq!(
        crate::wave::rest_texels()[WAVE + 1],
        0.0,
        "no wave: the flag is down"
    );
}

#[test]
fn a_wire_wave_must_be_whole_and_finite() {
    let ok = vec![0.1f64; WAVE];
    assert!(Wave::from_wire(&ok, 27.0).is_some());
    assert!(Wave::from_wire(&ok[1..], 27.0).is_none(), "a short wave");
    assert!(Wave::from_wire(&ok, f64::NAN).is_none(), "no delay");
    let mut bad = ok.clone();
    bad[7] = f64::INFINITY;
    assert!(Wave::from_wire(&bad, 27.0).is_none(), "an infinite sample");
    let loud = Wave::from_wire(&vec![4.0; WAVE], 900.0).unwrap();
    assert_eq!(loud.samples[0], 1.0, "clamped");
    assert!(loud.delay <= TAIL as f32, "the delay stays inside the tail");
}

//! The spectrogram strip's analysis (a bin-centre full-scale sine reads 0 dB), its palette (equal perceived steps,
//! lightness rising, inside the sRGB gamut) and the strip drawn from a fed tone on a headless device.

use super::{
    fft, oklab_to_linear, path, rows_of, OklabRamp, Spectro, SpectroControl, Welch, COLUMNS, FFT,
    RATE, ROWS, ROW_HZ,
};
use vulpine_gpui_surface::offscreen::render;
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

fn sine(hz: f32, n: usize, amp: f32) -> Vec<f32> {
    (0..n)
        .map(|i| amp * (std::f32::consts::TAU * hz * i as f32 / RATE).sin())
        .collect()
}

#[test]
fn the_fft_finds_a_sine_in_its_bin() {
    let (mut re, mut im) = (sine(RATE * 8.0 / FFT as f32, FFT, 1.0), vec![0.0; FFT]);
    fft(&mut re, &mut im);
    let mag: Vec<f32> = (0..FFT / 2).map(|k| re[k].hypot(im[k])).collect();
    let top = mag
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap()
        .0;
    assert_eq!(top, 8);
}

#[test]
fn a_bin_centre_full_scale_sine_reads_zero_db_and_half_scale_reads_minus_six() {
    let w = Welch::new();
    let hz = RATE * 20.0 / FFT as f32;
    for (amp, want) in [(1.0, 0.0), (0.5, -6.02), (0.1, -20.0)] {
        let db = w.column_db(&sine(hz, Spectro::interval(), amp));
        let peak = db.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (peak - want).abs() < 0.3,
            "amp {amp}: {peak} dB, wanted {want}"
        );
        assert_eq!(db.iter().position(|&d| d == peak), Some(20), "in its bin");
    }
}

#[test]
fn the_welch_average_steadies_noise() {
    // The same noise slice read as 1 window and as 24: the average's bin-to-bin spread is smaller.
    let mut s = 1u32;
    let noise: Vec<f32> = (0..Spectro::interval())
        .map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        })
        .collect();
    let w = Welch::new();
    let spread = |db: &[f32]| {
        let m = db.iter().sum::<f32>() / db.len() as f32;
        (db.iter().map(|d| (d - m).powi(2)).sum::<f32>() / db.len() as f32).sqrt()
    };
    assert!(spread(&w.column_db(&noise)) < spread(&w.column_db(&noise[..FFT])) * 0.6);
}

#[test]
fn rows_run_low_to_high_and_a_tone_lights_its_row() {
    let w = Welch::new();
    let hz = 1_000.0;
    let rows = rows_of(&w.column_db(&sine(hz, Spectro::interval(), 0.5)));
    assert_eq!(rows.len(), ROWS as usize);
    let top = rows
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap()
        .0;
    let want = (ROWS as f32 * (hz / ROW_HZ.0).ln() / (ROW_HZ.1 / ROW_HZ.0).ln()) as usize;
    assert!(top.abs_diff(want) <= 2, "row {top}, wanted about {want}");
}

#[test]
fn the_palette_steps_are_equal_and_lightness_only_rises() {
    let p = OklabRamp::new();
    let steps: Vec<f32> = p
        .oklab
        .windows(2)
        .map(|w| {
            ((w[0][0] - w[1][0]).powi(2)
                + (w[0][1] - w[1][1]).powi(2)
                + (w[0][2] - w[1][2]).powi(2))
            .sqrt()
        })
        .collect();
    let (lo, hi) = steps
        .iter()
        .fold((f32::MAX, 0.0f32), |(a, b), &s| (a.min(s), b.max(s)));
    assert!(hi / lo < 1.1, "equal steps: {lo}..{hi}");
    for (i, w) in p.oklab.windows(2).enumerate() {
        assert!(
            w[1][0] > w[0][0],
            "lightness rises at {i}: {:?} {:?}",
            w[0],
            w[1]
        );
    }
}

#[test]
fn the_palette_stays_inside_the_srgb_gamut() {
    for k in 0..=100 {
        let rgb = oklab_to_linear(path(k as f32 / 100.0));
        assert!(
            rgb.iter().all(|c| (-0.004..=1.004).contains(c)),
            "t={k}: {rgb:?}"
        );
    }
}

#[test]
fn a_fed_tone_draws_a_stripe_and_the_strip_rests_when_the_feed_stops() {
    let gpu = Gpu::headless().expect("a Metal device");
    let control = SpectroControl::new();
    let mut scene = Spectro::new(&gpu, FORMAT, control.clone());
    control.push(&sine(1_000.0, RATE as usize * 2, 0.5));
    let pic = render(&gpu, &mut scene, (COLUMNS, ROWS), 1.0, 0.0).expect("drawn");
    let h = ROWS;
    let row_at = |y: u32| pic.pixel(COLUMNS - 3, y);
    let lum = |p: [u8; 4]| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
    let want =
        (h as f32 * (1.0 - (1_000.0f32 / ROW_HZ.0).ln() / (ROW_HZ.1 / ROW_HZ.0).ln())) as u32;
    let brightest = (0..h).max_by_key(|&y| lum(row_at(y))).unwrap();
    assert!(
        brightest.abs_diff(want) <= 3,
        "stripe at {brightest}, wanted about {want}"
    );
    assert!(
        lum(row_at(brightest)) > lum(row_at(h - 4)) * 3,
        "a stripe, not a wash"
    );
    let again = render(&gpu, &mut scene, (COLUMNS, ROWS), 1.0, 1.0).expect("drawn");
    assert_eq!(again.wake, Wake::Idle, "no feed, no frames");
}

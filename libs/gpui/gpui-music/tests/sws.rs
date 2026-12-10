//! sws: sine-wave speech of a synthetic vowel (a glottal pulse train through known formant resonators, built here;
//! no voice audio): the fit finds the formants, the partials sit on the chosen scale, the level stays bounded.
mod common;

use vulpine_gpui_music::analysis::{fft, fnv1a};
use vulpine_gpui_music::sws::{
    analyse, default_hop, fit_lpc, quantize_hz, rms, sws, synthesize, Scale, Tracks,
};

/// The rate the vowel is made and analysed at: the TTS's own.
const VOICE_RATE: u32 = 24_000;
/// /ʌ/ as in "but": Peterson and Barney's adult male F1..F3 and an F4 above them. Each sits at least 40 cents from
/// the boundary between two pentatonic notes, so the frame-to-frame wobble of a fit cannot flip its note.
const FORMANTS: [f32; 4] = [640.0, 1190.0, 2390.0, 3400.0];
const BANDWIDTHS: [f32; 4] = [60.0, 80.0, 120.0, 150.0];
const F0: f32 = 110.0;

/// A glottal pulse train at `f0` (impulses through a one-pole at 0.9, the tilt the analysis' pre-emphasis takes
/// off) through a two-pole resonator per formant, `secs` long, scaled to `peak`.
fn synthetic_vowel(
    rate: u32,
    f0: f32,
    formants: &[f32],
    bws: &[f32],
    secs: f32,
    peak: f32,
) -> Vec<f32> {
    let fs = rate as f64;
    let n = (secs as f64 * fs) as usize;
    let mut phase = 0.0f64;
    let mut tilt = 0.0f64;
    let mut x: Vec<f64> = (0..n)
        .map(|_| {
            phase += f0 as f64 / fs;
            let pulse = if phase >= 1.0 {
                phase -= 1.0;
                1.0
            } else {
                0.0
            };
            tilt = pulse + 0.9 * tilt;
            tilt
        })
        .collect();
    for (f, bw) in formants.iter().zip(bws) {
        let r = (-std::f64::consts::PI * *bw as f64 / fs).exp();
        let c1 = 2.0 * r * (std::f64::consts::TAU * *f as f64 / fs).cos();
        let c2 = -r * r;
        let (mut y1, mut y2) = (0.0, 0.0);
        for v in &mut x {
            let y = *v + c1 * y1 + c2 * y2;
            y2 = y1;
            y1 = y;
            *v = y;
        }
    }
    let p = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    x.iter().map(|v| (v * peak as f64 / p) as f32).collect()
}

fn vowel() -> Vec<f32> {
    synthetic_vowel(VOICE_RATE, F0, &FORMANTS, &BANDWIDTHS, 1.0, 0.5)
}

/// The Hann-windowed power spectrum of `n` samples from `from`.
fn power(x: &[f32], from: usize, n: usize) -> Vec<f64> {
    let mut re: Vec<f64> = (0..n)
        .map(|i| {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
            x.get(from + i).copied().unwrap_or(0.0) as f64 * w
        })
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    (0..n / 2).map(|k| re[k] * re[k] + im[k] * im[k]).collect()
}

/// The `count` strongest local maxima, each refined by a parabola through its log-power neighbours, in Hz.
fn strongest_peaks(p: &[f64], rate: u32, n: usize, count: usize) -> Vec<f32> {
    let mut idx: Vec<usize> = (2..p.len() - 2)
        .filter(|&k| p[k] > p[k - 1] && p[k] >= p[k + 1])
        .collect();
    idx.sort_by(|a, b| p[*b].total_cmp(&p[*a]));
    idx.truncate(count);
    idx.iter()
        .map(|&k| {
            let (a, b, c) = (p[k - 1].ln(), p[k].ln(), p[k + 1].ln());
            let d = 0.5 * (a - c) / (a - 2.0 * b + c);
            ((k as f64 + d) * rate as f64 / n as f64) as f32
        })
        .collect()
}

fn cents_off_scale(hz: f32, notes: &[f32]) -> f32 {
    1200.0 * (hz / quantize_hz(hz, notes)).log2()
}

fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

#[test]
fn default_hop_is_upstreams_256_at_48_khz() {
    assert_eq!(default_hop(48_000), 256);
    assert_eq!(default_hop(24_000), 128);
}

#[test]
fn quantize_snaps_in_cents_as_upstream() {
    // music.rs's own test: the break between 100 and 200 is at 141.42 Hz, not 150
    let notes = [100.0, 200.0, 300.0];
    for (hz, want) in [
        (50.0, 100.0),
        (110.0, 100.0),
        (145.0, 200.0),
        (210.0, 200.0),
        (250.0, 300.0),
        (350.0, 300.0),
    ] {
        assert_eq!(quantize_hz(hz, &notes), want, "{hz} Hz");
    }
    assert_eq!(quantize_hz(0.0, &notes), 0.0, "a silent slot stays silent");
}

#[test]
fn scales_hold_upstreams_notes() {
    let penta = Scale::Pentatonic.notes_hz();
    assert_eq!(penta.len(), 45);
    // octave 4 of upstream's table (music.rs octave_4_frequency): C, D, E, G, A
    for (got, want) in penta[20..25]
        .iter()
        .zip([261.63, 293.66, 329.63, 392.0, 440.0])
    {
        assert!((got - want).abs() < 0.01, "{got} against {want}");
    }
    assert_eq!(Scale::Diatonic.notes_hz().len(), 63);
    assert_eq!(Scale::Chromatic.notes_hz().len(), 108);
    assert!(penta.windows(2).all(|w| w[0] < w[1]), "ascending");
}

#[test]
fn fit_finds_the_vowels_formants() {
    let tracks = analyse(&vowel(), VOICE_RATE, 4);
    assert_eq!(tracks.n_waves, 4);
    let frames = tracks.frames();
    assert!(frames > 150, "{frames} frames");
    for (w, want) in FORMANTS.iter().enumerate() {
        let got = median((5..frames - 5).map(|f| tracks.hz[f * 4 + w]).collect());
        assert!(
            (got - want).abs() / want < 0.04,
            "wave {w}: median {got} Hz against the formant {want} Hz"
        );
    }
}

#[test]
fn fit_of_silence_is_silent() {
    let lpc = fit_lpc(&[0.0; 4800], VOICE_RATE, 8, 128, None);
    assert_eq!(lpc.frames(), 37);
    assert!(lpc.gain.iter().all(|g| *g == 0.0));
    let y = sws(
        &[0.0; 4800],
        VOICE_RATE,
        Some(Scale::Pentatonic),
        4,
        f32::sin,
    );
    assert!(!y.is_empty() && y.iter().all(|v| *v == 0.0));
}

#[test]
fn quantized_tracks_hold_only_scale_notes() {
    for scale in [Scale::Chromatic, Scale::Diatonic, Scale::Pentatonic] {
        let notes = scale.notes_hz();
        let mut tracks = analyse(&vowel(), VOICE_RATE, 4);
        tracks.quantize(scale);
        assert!(
            tracks.hz.iter().all(|f| *f == 0.0 || notes.contains(f)),
            "{scale:?}: a track off the scale"
        );
    }
}

#[test]
fn sws_partials_sit_on_the_pentatonic_scale() {
    let y = sws(&vowel(), VOICE_RATE, Some(Scale::Pentatonic), 4, f32::sin);
    let notes = Scale::Pentatonic.notes_hz();
    let n = 16_384;
    let p = power(&y, 2_400, n);
    // the four strongest partials (one a wave) land on notes: within 5 cents, the parabola's error at 1.46 Hz a bin
    for hz in strongest_peaks(&p, VOICE_RATE, n, 4) {
        let off = cents_off_scale(hz, &notes);
        assert!(
            off.abs() < 5.0,
            "a partial at {hz} Hz is {off} cents off the scale"
        );
    }
    // and nearly all the power is within 50 cents of one (the rest: the steps between frames, the atan's products)
    let bin = VOICE_RATE as f32 / n as f32;
    let (mut on, mut total) = (0.0f64, 0.0f64);
    for (k, v) in p.iter().enumerate().skip(1) {
        let hz = k as f32 * bin;
        total += v;
        if hz >= 20.0 && cents_off_scale(hz, &notes).abs() <= 50.0 {
            on += v;
        }
    }
    assert!(
        on / total > 0.9,
        "{:.3} of the power on the scale",
        on / total
    );
}

#[test]
fn sws_level_stays_within_bounds() {
    let x = vowel();
    let y = sws(&x, VOICE_RATE, Some(Scale::Pentatonic), 4, f32::sin);
    assert!(y.iter().all(|v| v.is_finite()));
    let peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak < 1.0, "peak {peak}");
    let db = 20.0 * (rms(&y) / rms(&x)).log10();
    assert!((-8.0..=1.0).contains(&db), "RMS {db} dB against the voice");
    // a full-scale voice is held under full scale by the atan
    let loud = synthetic_vowel(VOICE_RATE, F0, &FORMANTS, &BANDWIDTHS, 1.0, 1.0);
    let y = sws(&loud, VOICE_RATE, None, 4, f32::sin);
    assert!(y.iter().all(|v| v.is_finite() && v.abs() < 1.0));
}

#[test]
fn tracks_sing_at_another_rate() {
    let mut tracks = analyse(&vowel(), VOICE_RATE, 4);
    tracks.quantize(Scale::Pentatonic);
    let x = vowel();
    let at24 = synthesize(&tracks, VOICE_RATE, f32::sin, Some(rms(&x)));
    let at48 = synthesize(&tracks, 48_000, f32::sin, Some(rms(&x)));
    assert_eq!(at48.len(), 2 * at24.len());
    let n = 32_768;
    let top = strongest_peaks(&power(&at48, 4_800, n), 48_000, n, 1)[0];
    let off = 1200.0 * (top / 659.255).log2();
    assert!(
        off.abs() < 5.0,
        "the strongest partial at 48 kHz: {top} Hz, {off} cents from E5"
    );
}

#[test]
fn add_depth_lowers_the_first_wave_most() {
    let mut t = Tracks {
        n_waves: 4,
        hop_s: 0.01,
        hz: vec![400.0, 800.0, 1600.0, 3200.0],
        mag: vec![1.0; 4],
    };
    t.add_depth(1.0);
    let want = [
        200.0,
        800.0 * 0.5f32.powf(2.0 / 3.0),
        1600.0 * 0.5f32.powf(1.0 / 3.0),
        3200.0,
    ];
    for (got, want) in t.hz.iter().zip(want) {
        assert!((got - want).abs() < 1e-3, "{got} against {want}");
    }
    t.transpose(-12.0);
    assert!((t.hz[3] - 1600.0).abs() < 1e-2);
}

/// The pentatonic sws of the vowel, 4 sines (re-pinned after the onset, half-rate and magnitude-cap fixes).
const SWS_GOLDEN: u64 = 0x3669_8188_58b4_59d7;

#[test]
// The goldens hash exact f32 bits, and sin, exp, atan and powf come from the platform's libm: they are pinned on
// macOS/aarch64 (the build hosts) and only judged there; other targets run the behaviour tests alone.
#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    ignore = "golden hashes are pinned to macOS/aarch64 libm"
)]
fn sws_is_golden() {
    let y = sws(&vowel(), VOICE_RATE, Some(Scale::Pentatonic), 4, f32::sin);
    assert_eq!(fnv1a(&y), SWS_GOLDEN, "sws hash");
}

/// An onset: a slot silent (0 Hz) in frame 0 and at 440 Hz in frame 1. The magnitude ramps up across the first hop;
/// were the frequency held at 0 Hz there, the phase would stand still and the ramp would come out as a DC step
/// (shown with a cosine, whose phase 0 is its peak).
#[test]
fn onset_ramps_a_tone_not_dc() {
    let rate = 48_000;
    let t = Tracks {
        n_waves: 1,
        hop_s: 0.01,
        hz: vec![0.0, 440.0, 440.0],
        mag: vec![0.0, 1.0, 1.0],
    };
    let y = synthesize(&t, rate, f32::cos, None);
    let hop = (0.01 * rate as f64) as usize;
    assert_eq!(y.len(), 2 * hop);
    let mean = y[..hop].iter().sum::<f32>() / hop as f32;
    assert!(mean.abs() < 0.05, "first hop's mean {mean}");
    assert!(rms(&y[..hop]) > 0.05, "the onset still sounds");
}

/// A slot at or above half the rate is silent: a 15 kHz track sung at 24 kHz would fold to 9 kHz. At 24 kHz every
/// bin lies below 12 kHz, so no power at all may remain.
#[test]
fn tracks_above_half_the_rate_are_silent() {
    let t = Tracks {
        n_waves: 1,
        hop_s: 0.01,
        hz: vec![15_000.0; 4],
        mag: vec![1.0; 4],
    };
    let y = synthesize(&t, 24_000, f32::sin, None);
    assert!(!y.is_empty());
    assert!(rms(&y) < 1e-6, "aliased power {}", rms(&y));
}

/// Not-a-number and infinite frequencies come back silent.
#[test]
fn quantize_maps_non_finite_to_silence() {
    let notes = Scale::Pentatonic.notes_hz();
    assert_eq!(quantize_hz(f32::NAN, &notes), 0.0);
    assert_eq!(quantize_hz(f32::INFINITY, &notes), 0.0);
    assert_eq!(quantize_hz(f32::NEG_INFINITY, &notes), 0.0);
}

/// Tiny inputs: nothing panics, and nothing comes out loud.
#[test]
fn tiny_inputs_do_not_panic() {
    assert!(sws(&[], VOICE_RATE, Some(Scale::Pentatonic), 4, f32::sin).is_empty());
    let y = sws(&[0.1; 50], VOICE_RATE, Some(Scale::Pentatonic), 4, f32::sin);
    assert!(y.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    let lpc = fit_lpc(&[0.1, -0.2, 0.3, -0.1, 0.05], VOICE_RATE, 8, 2, None);
    assert!(lpc.gain.iter().all(|g| g.is_finite()));
    let t = Tracks::from_lpc(&lpc);
    assert!(t.hz.iter().chain(&t.mag).all(|v| v.is_finite()));
}

#[test]
fn sws_is_deterministic() {
    let a = sws(&vowel(), VOICE_RATE, Some(Scale::Pentatonic), 4, f32::sin);
    let b = sws(&vowel(), VOICE_RATE, Some(Scale::Pentatonic), 4, f32::sin);
    assert_eq!(fnv1a(&a), fnv1a(&b));
}

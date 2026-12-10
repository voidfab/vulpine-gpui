//! The band tap on synthetic played audio (no recording, nothing played): a two-tone signal lights the two matching
//! bands, a sweep walks up the bands, a vowel's harmonics read where the voice puts its energy, and silence, noise and
//! a short frame behave.

use crate::bands::{centre_hz, estimate, BANDS, WINDOW};

const RATE: f32 = 48_000.0;

fn tones(hz: &[(f64, f64)], rate: f32) -> Vec<f32> {
    (0..WINDOW)
        .map(|i| {
            hz.iter()
                .map(|(f, a)| a * (std::f64::consts::TAU * f * i as f64 / f64::from(rate)).sin())
                .sum::<f64>() as f32
        })
        .collect()
}

/// The band whose centre is nearest `hz`.
fn band_of(hz: f64) -> usize {
    (0..BANDS)
        .min_by(|a, b| {
            (centre_hz(*a) - hz)
                .abs()
                .total_cmp(&(centre_hz(*b) - hz).abs())
        })
        .unwrap()
}

#[test]
fn a_two_tone_signal_lights_the_two_matching_bands() {
    for rate in [24_000.0, 44_100.0, 48_000.0] {
        let (a, b) = (band_of(440.0), band_of(2200.0));
        let got = estimate(
            &tones(&[(centre_hz(a), 0.3), (centre_hz(b), 0.3)], rate),
            rate,
        )
        .unwrap();
        for (i, v) in got.iter().enumerate() {
            if i == a || i == b {
                assert!(*v > 0.8, "band {i} should be lit at {rate} Hz: {got:?}");
            } else {
                // a Hann window's skirt is about 32 dB down two bins out: a faint shoulder next door, never a band
                assert!(*v < 0.4, "band {i} should be dark at {rate} Hz: {got:?}");
            }
        }
    }
}

#[test]
fn a_louder_tone_reads_louder_in_its_band() {
    let at = |amp: f64| estimate(&tones(&[(1000.0, amp)], RATE), RATE).unwrap()[band_of(1000.0)];
    let (quiet, mid, loud) = (at(0.003), at(0.03), at(0.3));
    assert!(quiet < mid && mid < loud, "{quiet} {mid} {loud}");
    assert!(loud > 0.9 && quiet < 0.5);
}

#[test]
fn a_sweep_walks_up_the_bands() {
    let mut last = 0;
    for hz in [120.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0] {
        let got = estimate(&tones(&[(hz, 0.3)], RATE), RATE).unwrap();
        let top = (0..BANDS)
            .max_by(|a, b| got[*a].total_cmp(&got[*b]))
            .unwrap();
        assert_eq!(top, band_of(hz), "{hz} Hz");
        assert!(top > last);
        last = top;
    }
}

#[test]
fn silence_noise_and_a_short_frame() {
    assert_eq!(estimate(&vec![0.0; WINDOW], RATE), Some([0.0; BANDS]));
    assert_eq!(estimate(&vec![0.0004; WINDOW], RATE), Some([0.0; BANDS]));
    assert_eq!(estimate(&[0.3; 100], RATE), None);
    assert_eq!(estimate(&vec![0.3; WINDOW], 0.0), None);
    // white-ish noise lights every band, none of them alone
    let mut seed = 1u32;
    let noise: Vec<f32> = (0..WINDOW)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (f64::from(seed >> 8) / f64::from(1u32 << 24) - 0.5) as f32 * 0.6
        })
        .collect();
    let got = estimate(&noise, RATE).unwrap();
    assert!(got.iter().all(|v| *v > 0.2), "{got:?}");
}

#[test]
fn a_voiced_vowel_puts_its_energy_under_its_formants() {
    let pcm = crate::f0_tests::vowel(140.0, 0.2);
    let got = estimate(&pcm, 24_000.0).unwrap();
    let top = (0..BANDS)
        .max_by(|a, b| got[*a].total_cmp(&got[*b]))
        .unwrap();
    assert!((band_of(500.0)..=band_of(1500.0)).contains(&top), "{got:?}");
    // well above the second formant it is much quieter
    assert!(got[BANDS - 1] < got[top] - 0.3, "{got:?}");
}

#[test]
fn a_frame_costs_well_under_a_millisecond() {
    let pcm = tones(&[(300.0, 0.2), (1700.0, 0.1)], RATE);
    for _ in 0..50 {
        estimate(&pcm, RATE);
    }
    let runs = 400;
    let start = std::time::Instant::now();
    for _ in 0..runs {
        std::hint::black_box(estimate(std::hint::black_box(&pcm), RATE));
    }
    let each = start.elapsed().as_secs_f64() * 1e3 / f64::from(runs);
    eprintln!("bands::estimate: {each:.3} ms a frame");
    // The budget (0.040 ms a frame) is a release-build claim. A debug build on a loaded build host ran 1.05 and 1.7 ms,
    // so there it only catches a gross regression.
    let limit = if cfg!(debug_assertions) { 10.0 } else { 1.0 };
    assert!(each < limit, "{each} ms (limit {limit} ms)");
}

/// The onset detector's test fixture (`gpui-motion/tests/fixtures/onsets/sample-voice-bands.txt`) is this tap's reading
/// of a CC0 sample voice, as the Glyph's meter reads a reply while it plays: every 33 ms the newest [`WINDOW`] samples
/// at 24 kHz, silence before the first and 0.3 s of it after the last, whole percent. On a mismatch the readings this
/// tap makes are printed, to replace the fixture's.
///
/// No audio ships with the library, so the sample voice is named by path in `GPUI_SAMPLE_VOICE_WAV` (a 24 kHz 16-bit
/// mono WAV) and the test is ignored until it is run for it:
/// `GPUI_SAMPLE_VOICE_WAV=<path> cargo test -p vulpine-gpui-orb-styles --lib -- --ignored onsets_fixture`.
#[test]
#[ignore = "needs the sample voice by path in GPUI_SAMPLE_VOICE_WAV (no audio ships with the library)"]
fn the_onsets_fixture_is_the_taps_reading_of_the_sample_voice() {
    let voice = std::env::var_os("GPUI_SAMPLE_VOICE_WAV")
        .expect("GPUI_SAMPLE_VOICE_WAV names the sample voice");
    let wav = std::fs::read(&voice).expect("the sample voice");
    assert_eq!(&wav[..4], b"RIFF");
    let rate = u32::from_le_bytes(wav[24..28].try_into().expect("rate"));
    assert_eq!(rate, 24_000, "the meter's rate");
    let mut at = 12;
    let mut pcm: Vec<f32> = Vec::new();
    while at + 8 <= wav.len() {
        let len = u32::from_le_bytes(wav[at + 4..at + 8].try_into().expect("len")) as usize;
        if &wav[at..at + 4] == b"data" {
            pcm = wav[at + 8..(at + 8 + len).min(wav.len())]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| f32::from(i16::from_le_bytes(*p)) / 32_768.0)
                .collect();
            break;
        }
        at += 8 + len + (len & 1);
    }
    assert!(!pcm.is_empty(), "the data chunk");
    let mut played = vec![0.0f32; WINDOW];
    played.extend_from_slice(&pcm);
    played.extend(std::iter::repeat_n(0.0, (0.3 * rate as f32) as usize));
    let mut lines = Vec::new();
    for k in 0.. {
        let end = WINDOW + ((k as f64 * 0.033) * f64::from(rate)).round() as usize;
        if end > played.len() {
            break;
        }
        let bands = estimate(&played[..end], rate as f32).expect("a full window");
        lines.push(
            bands
                .iter()
                .map(|b| ((b * 100.0).round() as u8).to_string())
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    // The onset detector's copy (vulpine-gpui-motion's tests/fixtures/onsets) holds the same bytes: each crate reads its
    // own, so each tests on its own.
    let fixture = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/onsets/sample-voice-bands.txt"
    ))
    .expect("the fixture");
    let held: Vec<&str> = fixture
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .collect();
    if held != lines {
        println!(
            "--- the tap's readings ---\n{}\n--- end ---",
            lines.join("\n")
        );
    }
    assert_eq!(held.len(), lines.len(), "the fixture's reading count");
    assert!(
        held == lines,
        "the fixture is not this tap's reading (printed above)"
    );
}

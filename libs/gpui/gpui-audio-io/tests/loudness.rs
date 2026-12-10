//! The one loudness meter vulpine-gpui-music and vulpine-gpui-cues share (ITU-R BS.1770): the K-weighting at 48 kHz is the standard's
//! table, a full-scale 997 Hz sine reads -3.01 LUFS at any rate through both readings, and the integrated reading's two
//! gates drop silence.

use vulpine_gpui_audio_io::loudness::{integrated, loudest, peak, KWeighting};

const RATE: u32 = 48_000;

fn sine(freq: f64, amp: f64, seconds: f64, rate: u32) -> Vec<f32> {
    let n = (seconds * f64::from(rate)) as usize;
    (0..n)
        .map(|i| (amp * (std::f64::consts::TAU * freq * i as f64 / f64::from(rate)).sin()) as f32)
        .collect()
}

#[test]
fn the_k_weighting_at_48_khz_is_the_standards_table() {
    let k = KWeighting::at(48_000);
    let table = [
        [
            1.53512485958697,
            -2.69169618940638,
            1.19839281085285,
            -1.69065929318241,
            0.73248077421585,
        ],
        [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621],
    ];
    for (ours, theirs) in [k.shelf, k.highpass].iter().zip(&table) {
        for (a, b) in ours.iter().zip(theirs) {
            assert!((a - b).abs() < 1e-9, "{ours:?} against {theirs:?}");
        }
    }
}

#[test]
fn a_full_scale_997_hz_sine_reads_minus_3_01_lufs_over_its_loudest_100_ms() {
    for rate in [44_100u32, 48_000, 96_000] {
        let tone = sine(997.0, 1.0, 1.0, rate);
        let level = loudest(&tone, rate, 0.1);
        assert!((level + 3.01).abs() < 0.02, "{rate} Hz: {level:.3} LUFS");
        assert!((peak(&tone) - 1.0).abs() < 1e-3);
    }
}

#[test]
fn a_full_scale_997_hz_sine_in_one_channel_integrates_to_minus_3_01_lufs() {
    for rate in [44_100u32, 48_000] {
        let left = sine(997.0, 1.0, 10.0, rate);
        let right = vec![0.0; left.len()];
        let lufs = integrated(&[&left, &right], rate);
        assert!((lufs + 3.01).abs() < 0.05, "{rate} Hz: {lufs} LUFS");
        let mono = integrated(&[&left], rate);
        assert_eq!(mono, lufs, "a silent channel adds nothing");
    }
}

#[test]
fn the_integrated_reading_gates_out_silence() {
    let tone = sine(997.0, 0.1, 5.0, RATE);
    let alone = integrated(&[&tone, &tone], RATE);
    let mut padded = tone.clone();
    padded.extend(std::iter::repeat_n(0.0, 5 * RATE as usize));
    let gated = integrated(&[&padded, &padded], RATE);
    // ungated, half silence would read 3 dB lower; the gates drop the silent blocks and keep the four that straddle
    // the tone's end (BS.1770-4 keeps a block above -10 LU), which cost about 0.13 dB
    assert!((alone - gated).abs() < 0.25, "{alone} against {gated}");
}

#[test]
fn silence_and_a_render_shorter_than_one_block_integrate_to_minus_infinity() {
    let z = vec![0.0; 48_000];
    assert_eq!(integrated(&[&z, &z], RATE), f64::NEG_INFINITY);
    let short = sine(997.0, 1.0, 0.3, RATE);
    assert_eq!(integrated(&[&short], RATE), f64::NEG_INFINITY);
    assert_eq!(integrated(&[], RATE), f64::NEG_INFINITY);
}

#[test]
fn the_loudest_window_finds_the_burst_in_a_quiet_render() {
    let mut quiet = sine(997.0, 0.01, 2.0, RATE);
    let burst = sine(997.0, 1.0, 0.2, RATE);
    quiet[RATE as usize..RATE as usize + burst.len()].copy_from_slice(&burst);
    let level = loudest(&quiet, RATE, 0.1);
    assert!((level + 3.01).abs() < 0.05, "{level:.3} LUFS");
}

#[test]
fn the_peak_is_the_largest_absolute_sample() {
    assert_eq!(peak(&[]), 0.0);
    assert_eq!(peak(&[0.25, -0.75, 0.5]), 0.75);
}

//! drum: the k-synth 808 kick and clap, the eurorack-js 808 hat and the TR-909 bass drum.
mod common;

use common::*;
use vulpine_gpui_music::analysis::{fnv1a, spectral_centroid};
use vulpine_gpui_music::drum::{Clap808, Hat808, Kick808, Kick909};

// Goldens: FNV-1a over the f32 bits, pinned on macOS/aarch64 (see the gate on drums_are_golden).
const KICK808_GOLDEN: u64 = 0xa0d5_ef44_e55f_9209;
const CLAP808_GOLDEN: u64 = 0x0d11_4d5d_d56b_e29a;
const HAT808_GOLDEN: u64 = 0x7ec6_cb41_8b60_5c74;
const KICK909_GOLDEN: u64 = 0xaadc_022a_c4c3_ea36;

#[test]
fn kick808_sweeps_from_150_down_to_50_hz() {
    let k = Kick808 {
        sub_level: 0.0,
        click_level: 0.0,
        ..Kick808::default()
    };
    let y = k.render(RATE);
    assert_eq!(y.len(), (0.4 * RATE_F) as usize);
    // the first cycle averages about 110 Hz of the 150 Hz start's fall
    let early = first_cycle_hz(&y, RATE_F);
    let late = crossing_hz(&y, RATE_F, 0.15, 0.35);
    assert!(early > 90.0, "early pitch {early} Hz");
    assert!((late - 50.0).abs() < 3.0, "late pitch {late} Hz");
}

#[test]
fn kick808_is_normalised_and_decays_60_db() {
    let y = Kick808::default().render(RATE);
    assert!(all_finite(&y));
    assert!(
        (peak_in(&y, 0, y.len()) - 1.0).abs() < 1e-6,
        "k-synth's w normalises to a peak of 1"
    );
    let head = rms_in(&y, 0, 2_400);
    let tail = rms_in(&y, y.len() - 480, y.len());
    assert!(tail < head * 0.01, "tail {tail} against head {head}");
}

#[test]
fn kick909_glides_274_to_53_hz() {
    let k = Kick909 {
        click_level: 0.0,
        ..Kick909::default()
    };
    let y = k.render(RATE);
    // the first cycle averages about 215 Hz of the 274 Hz start's glide
    let early = first_cycle_hz(&y, RATE_F);
    let late = crossing_hz(&y, RATE_F, 0.08, 0.2);
    assert!(early > 150.0, "early pitch {early} Hz");
    assert!((late - 53.0).abs() < 3.0, "late pitch {late} Hz");
    // the gain holds for 60 ms, then falls by its decay time constant
    assert!(peak_in(&y, 2_400, 2_880) > 0.5);
    assert!(peak_in(&y, y.len() - 480, y.len()) < 0.01);
}

#[test]
fn clap808_sits_in_the_mids() {
    let y = Clap808::default().render(RATE);
    assert_eq!(y.len(), (0.2 * RATE_F) as usize);
    assert!((peak_in(&y, 0, y.len()) - 1.0).abs() < 1e-6);
    let c = spectral_centroid(&y, RATE);
    assert!((500.0..3_000.0).contains(&c), "clap centroid {c} Hz");
}

#[test]
fn hat808_is_bright_and_open_rings_longer() {
    let closed = Hat808::default().render(RATE);
    let open = Hat808 {
        open: true,
        ..Hat808::default()
    }
    .render(RATE);
    assert!(open.len() > 4 * closed.len());
    let c = spectral_centroid(&open, RATE);
    assert!(c > 4_000.0, "hat centroid {c} Hz");
    assert!(peak_in(&open, 0, open.len()) <= 1.0);
}

#[test]
fn drums_are_deterministic_per_seed() {
    assert_eq!(
        Kick808::default().render(RATE),
        Kick808::default().render(RATE)
    );
    let other = Kick808 {
        seed: 99,
        ..Kick808::default()
    };
    assert_ne!(Kick808::default().render(RATE), other.render(RATE));
    assert_eq!(
        Hat808::default().render(RATE),
        Hat808::default().render(RATE)
    );
}

#[test]
// The goldens hash exact f32 bits, and sin, exp, tanh and powf come from the platform's libm: they are pinned on
// macOS/aarch64 (the build hosts) and only judged there; other targets run the behaviour tests alone.
#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    ignore = "golden hashes are pinned to macOS/aarch64 libm"
)]
fn drums_are_golden() {
    let cases = [
        ("kick808", Kick808::default().render(RATE), KICK808_GOLDEN),
        ("clap808", Clap808::default().render(RATE), CLAP808_GOLDEN),
        ("hat808", Hat808::default().render(RATE), HAT808_GOLDEN),
        ("kick909", Kick909::default().render(RATE), KICK909_GOLDEN),
    ];
    let moved: Vec<String> = cases
        .iter()
        .filter(|(_, y, golden)| fnv1a(y) != *golden)
        .map(|(name, y, _)| format!("{name}: {:#018x}", fnv1a(y)))
        .collect();
    assert!(
        moved.is_empty(),
        "golden hashes moved: {}",
        moved.join(", ")
    );
}

//! fx: Freeverb (Jezar's public-domain tuning) and the eurorack-js Verb, judged by impulse responses and RT60.
mod common;

use common::*;
use vulpine_gpui_music::analysis::{fnv1a, rt60_schroeder};
use vulpine_gpui_music::fx::{Freeverb, FreeverbParams, Verb};

// Goldens: FNV-1a over the f32 bits, pinned on macOS/aarch64 (see the gate on each golden test).
/// Freeverb's left impulse response, room 0.5 / damp 0.5 / wet 1/3 / dry 0 / width 1, 8192 samples at 48 kHz.
const FREEVERB_IR_GOLDEN: u64 = 0x0471_4be5_d1ef_61d5;
/// The Verb's left impulse response, time 0.5 / damp 0.5 / mix 1, 8192 samples at 48 kHz.
const VERB_IR_GOLDEN: u64 = 0xe8ae_522f_530e_edae;

fn freeverb_ir(params: FreeverbParams, secs: f32) -> Vec<f32> {
    let mut fv = Freeverb::with_params(RATE, params);
    let mut l = impulse((secs * RATE_F) as usize);
    let mut r = l.clone();
    fv.process(&mut l, &mut r);
    l
}

fn verb_ir(time: f32, mix: f32, secs: f32) -> (Vec<f32>, Vec<f32>) {
    let mut v = Verb::new(RATE);
    v.time = time;
    v.damp = 0.5;
    v.mix = mix;
    let mut l = impulse((secs * RATE_F) as usize);
    let mut r = l.clone();
    v.process(&mut l, &mut r);
    (l, r)
}

#[test]
fn freeverb_rt60_follows_the_comb_feedback() {
    // room 0.5 is a comb feedback of 0.84 over a mean loop of 31 ms: 1.24 s at low frequencies, less once the
    // damping takes the highs; room 0.9 is 0.952: 4.4 s.
    let mid = rt60_schroeder(&freeverb_ir(FreeverbParams::default(), 4.0), RATE).unwrap();
    assert!((0.7..1.45).contains(&mid), "room 0.5 RT60 {mid} s");
    let big = FreeverbParams {
        room: 0.9,
        ..FreeverbParams::default()
    };
    let long = rt60_schroeder(&freeverb_ir(big, 8.0), RATE).unwrap();
    assert!((2.8..5.0).contains(&long), "room 0.9 RT60 {long} s");
    assert!(long > 2.5 * mid);
}

#[test]
fn freeverb_dry_only_passes_the_input_untouched() {
    let params = FreeverbParams {
        wet: 0.0,
        dry: 0.5,
        ..FreeverbParams::default()
    };
    let mut fv = Freeverb::with_params(RATE, params);
    let x = sine(440.0, 0.5, 0.1);
    let (mut l, mut r) = (x.clone(), x.clone());
    fv.process(&mut l, &mut r);
    assert_eq!(l, x);
    assert_eq!(r, x);
}

#[test]
fn freeverb_tail_starts_after_the_shortest_comb() {
    let ir = freeverb_ir(FreeverbParams::default(), 0.1);
    // the shortest comb is 1116 samples at 44.1 kHz: 1215 at 48 kHz; nothing comes out before it
    let first = ir.iter().position(|v| *v != 0.0).unwrap();
    assert_eq!(first, 1215);
}

#[test]
// The goldens hash exact f32 bits, and sin, exp, tanh and powf come from the platform's libm: they are pinned on
// macOS/aarch64 (the build hosts) and only judged there; other targets run the behaviour tests alone.
#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    ignore = "golden hashes are pinned to macOS/aarch64 libm"
)]
fn freeverb_impulse_is_golden() {
    let ir = freeverb_ir(FreeverbParams::default(), 8192.0 / RATE_F);
    assert!(all_finite(&ir));
    assert_eq!(fnv1a(&ir), FREEVERB_IR_GOLDEN, "freeverb impulse hash");
}

#[test]
fn verb_early_taps_land_at_11_and_13_ms() {
    let (l, r) = verb_ir(0.0, 1.0, 0.05);
    let first_l = l.iter().position(|v| *v != 0.0).unwrap();
    let first_r = r.iter().position(|v| *v != 0.0).unwrap();
    assert_eq!(first_l, 528, "0.011 s at 48 kHz");
    assert_eq!(first_r, 624, "0.013 s at 48 kHz");
    assert!((l[528] - 0.35).abs() < 1e-6, "the first tap's gain");
}

#[test]
fn verb_rt60_grows_with_time_and_stays_bounded() {
    let (short, _) = verb_ir(0.0, 1.0, 3.0);
    let (long, _) = verb_ir(0.5, 1.0, 5.0);
    let a = rt60_schroeder(&short, RATE).unwrap();
    let b = rt60_schroeder(&long, RATE).unwrap();
    assert!(b > 1.5 * a, "time 0.5 ({b} s) against time 0 ({a} s)");
    assert!(peak_in(&long, 0, long.len()) <= 1.0);
}

#[test]
// The goldens hash exact f32 bits, and sin, exp, tanh and powf come from the platform's libm: they are pinned on
// macOS/aarch64 (the build hosts) and only judged there; other targets run the behaviour tests alone.
#[cfg_attr(
    not(all(target_os = "macos", target_arch = "aarch64")),
    ignore = "golden hashes are pinned to macOS/aarch64 libm"
)]
fn verb_impulse_is_golden() {
    let (l, _) = verb_ir(0.5, 1.0, 8192.0 / RATE_F);
    assert_eq!(fnv1a(&l), VERB_IR_GOLDEN, "verb impulse hash");
}

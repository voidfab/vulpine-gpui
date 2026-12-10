//! master: the wavenerd lookahead limiter (musicdsp #274).
mod common;

use common::*;
use vulpine_gpui_music::master::{limit, Limiter, BLOCK, LATENCY};

fn run_raw(l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mut lim = Limiter::new(RATE, 0.1);
    let blocks = l.len().div_ceil(BLOCK);
    let (mut ol, mut or) = (vec![0.0; blocks * BLOCK], vec![0.0; blocks * BLOCK]);
    let mut il = vec![0.0; blocks * BLOCK];
    let mut ir = vec![0.0; blocks * BLOCK];
    il[..l.len()].copy_from_slice(l);
    ir[..r.len()].copy_from_slice(r);
    for b in 0..blocks {
        let s = b * BLOCK..(b + 1) * BLOCK;
        lim.process_block(
            &il[s.clone()],
            &ir[s.clone()],
            &mut ol[s.clone()],
            &mut or[s],
        );
    }
    (ol, or)
}

#[test]
fn limiter_holds_a_plus_6_dbfs_sine_at_unity() {
    let x = sine(997.0, 2.0, 1.0);
    let (mut l, mut r) = (x.clone(), x.clone());
    limit(&mut l, &mut r, RATE, 0.1, 1.0);
    assert!(peak_in(&l, 0, l.len()) <= 1.0);
    assert!(peak_in(&r, 0, r.len()) <= 1.0);
    // gain reduction, not clipping: past the attack the output is the input at half gain
    for i in 9_600..l.len() {
        assert!(
            (l[i] - 0.5 * x[i]).abs() < 0.01,
            "sample {i}: {} vs {}",
            l[i],
            0.5 * x[i]
        );
    }
}

#[test]
fn limiter_port_stays_within_a_hair_of_unity_before_the_catch() {
    let x = sine(997.0, 2.0, 1.0);
    let (l, _) = run_raw(&x, &x);
    assert!(peak_in(&l, 0, l.len()) <= 1.001);
}

#[test]
fn limiter_is_transparent_below_the_ceiling() {
    let x = sine(440.0, 0.5, 0.5);
    let (mut l, mut r) = (x.clone(), x.clone());
    limit(&mut l, &mut r, RATE, 0.1, 1.0);
    for i in 0..x.len() {
        assert!((l[i] - x[i]).abs() < 1e-6);
    }
}

#[test]
fn limiter_latency_is_two_blocks() {
    assert_eq!(LATENCY, 2 * BLOCK);
    let x = impulse(1024).iter().map(|v| v * 0.5).collect::<Vec<_>>();
    let (l, _) = run_raw(&x, &x);
    assert_eq!(l.iter().position(|v| *v != 0.0), Some(LATENCY));
    assert_eq!(l[LATENCY], 0.5);
}

#[test]
fn limit_keeps_lengths_off_the_block_grid() {
    let x = sine(220.0, 0.25, 1000.0 / RATE_F);
    assert_eq!(x.len(), 1000);
    let (mut l, mut r) = (x.clone(), x.clone());
    limit(&mut l, &mut r, RATE, 0.1, 1.0);
    assert_eq!(l.len(), 1000);
    assert!((l[999] - x[999]).abs() < 1e-6);
}

#[test]
fn limit_holds_a_lower_ceiling() {
    let x = sine(997.0, 1.0, 0.5);
    let (mut l, mut r) = (x.clone(), x.clone());
    limit(&mut l, &mut r, RATE, 0.1, 0.891);
    assert!(peak_in(&l, 0, l.len()) <= 0.891);
}

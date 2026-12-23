//! The kit's measures against pictures built by hand, each with its control: a pulse reads as one, light moving about
//! does not; a turned picture is given back by a turn; a breath is seen at its own rate.

use super::*;

const SIDE: u32 = 64;

/// A soft bright blob at (x, y) on black, its luma as a picture.
fn blob(x: f64, y: f64, gain: f64) -> Vec<f64> {
    let s = SIDE as usize;
    (0..s * s)
        .map(|i| {
            let (px, py) = ((i % s) as f64 - x, (i / s) as f64 - y);
            gain * 200.0 * (-(px * px + py * py) / 60.0).exp()
        })
        .collect()
}

#[test]
fn the_lattice_scales_mtl2s_128_px_lattice() {
    // 16 px boxes 8 px apart inside 46 px at 128 px: the 38 px reach gives 69 points.
    assert_eq!(Lattice::new(128, 46.0).len(), 69);
    assert!(Lattice::new(64, 23.0).len() > 20);
}

#[test]
fn a_pulse_reads_together_and_a_moving_blob_does_not() {
    let lattice = Lattice::new(SIDE, 28.0);
    let a = lattice.cells(&blob(28.0, 32.0, 1.0), 0.0);
    let brighter = lattice.cells(&blob(28.0, 32.0, 1.3), 0.0);
    let moved = lattice.cells(&blob(36.0, 32.0, 1.0), 0.0);
    assert!(together(&a, &brighter).unwrap() > 0.99);
    assert!(together(&a, &moved).unwrap() < 0.2);
    assert_eq!(together(&a, &a), None);
    assert!(blob_change(&a, &moved) > 1.0);
    assert_eq!(blob_change(&a, &a), 0.0);
}

#[test]
fn correlation_reads_the_same_picture_as_one_and_a_moved_one_lower() {
    let lattice = Lattice::new(SIDE, 28.0);
    let a = lattice.cells(&blob(24.0, 32.0, 1.0), 0.0);
    let b = lattice.cells(&blob(40.0, 32.0, 1.0), 0.0);
    assert!((correlation(&a, &a) - 1.0).abs() < 1e-9);
    assert!(correlation(&a, &b) < 0.5);
    let flat = vec![3.0; a.len()];
    assert_eq!(correlation(&flat, &flat), 1.0);
}

#[test]
fn a_turn_gives_back_a_pinwheel_and_not_a_slide() {
    let lattice = Lattice::new(SIDE, 28.0);
    let earlier = blob(44.0, 32.0, 1.0);
    // the blob a quarter turn round the centre: a turn of the earlier picture gives it back
    let turned = lattice.cells(&blob(32.0, 44.0, 1.0), 0.0);
    let plain = correlation(&lattice.cells(&earlier, 0.0), &turned);
    let best = best_turn(&lattice, &earlier, &turned, 30, 6.0_f64.to_radians());
    assert!(
        plain < 0.5 && best > 0.9,
        "plain {plain:.3}, best turn {best:.3}"
    );
}

#[test]
fn pixels_moved_counts_covered_pixels_only() {
    let a = [10u8, 10, 10, 255, 0, 0, 0, 0];
    let b = [40u8, 10, 10, 255, 0, 0, 0, 0];
    assert_eq!(pixels_moved(&a, &b, 8), 1.0);
    assert_eq!(pixels_moved(&a, &a, 8), 0.0);
}

#[test]
fn light_steps_and_breath_are_seen() {
    let flat: Vec<f64> = (0..400).map(|_| 100.0).collect();
    assert_eq!(light_steps(&flat), (0.0, 0.0));
    let breath: Vec<f64> = (0..400)
        .map(|i| 100.0 * (1.0 + 0.1 * (std::f64::consts::TAU * f64::from(i) / 10.0 / 5.5).sin()))
        .collect();
    let (depth, at) = deepest_period(&breath, 10.0, 0.1, 1.0);
    assert!(
        depth > 0.08 && (at - 1.0 / 5.5).abs() < 0.03,
        "{depth:.3} at {at:.3}"
    );
    let (_, wander) = light_steps(&breath);
    assert!(wander > 0.19);
}

#[test]
fn mean_light_reads_inside_the_circle() {
    let side = 8u32;
    let mut luma = vec![0.0; 64];
    luma[3 * 8 + 3] = 64.0;
    assert!(mean_light(&luma, side, 1.0) > 10.0);
    assert!(mean_light(&luma, side, 4.0) < 5.0);
    assert!((luma_grid(&[255, 255, 255, 255])[0] - 255.0).abs() < 1e-9);
}

/// A bright bar on a dark ground, `top` px down, as luma.
fn bar(top: usize, light: f64) -> Vec<f64> {
    let s = SIDE as usize;
    (0..s * s)
        .map(|i| {
            if (top..top + 16).contains(&(i / s)) {
                light
            } else {
                20.0
            }
        })
        .collect()
}

#[test]
fn a_bar_that_slides_moves_its_edges_and_one_that_only_brightens_moves_none() {
    let n = (SIDE / 4) as usize;
    let map = |l: &[f64]| edges(&box_means(l, SIDE, 4), n, 10.0);
    let inside = vec![true; n * n];
    let (a, slid, lit) = (
        map(&bar(16, 120.0)),
        map(&bar(24, 120.0)),
        map(&bar(16, 200.0)),
    );
    assert!(
        a.iter().filter(|e| **e).count() >= 2 * (n - 1),
        "a bar has two edges"
    );
    assert!(edge_travel(&a, &slid, &inside) > 0.05);
    assert_eq!(edge_travel(&a, &lit, &inside), 0.0);
    assert_eq!(edge_travel(&a, &a, &inside), 0.0);
}

#[test]
fn a_flat_plane_has_no_spread_and_a_barred_one_has_the_bars() {
    assert_eq!(
        spread(&box_means(&vec![80.0; (SIDE * SIDE) as usize], SIDE, 4)),
        0.0
    );
    assert!((spread(&box_means(&bar(16, 120.0), SIDE, 4)) - 100.0).abs() < 1e-9);
    assert_eq!(spread(&[]), 0.0);
}

#[test]
fn a_repeat_is_found_at_its_period_and_a_wander_has_none() {
    // a value that flips sides every 15 samples comes round every 30
    let flip: Vec<f64> = (0..600)
        .map(|i| if (i / 15) % 2 == 0 { 1.0 } else { -1.0 })
        .collect();
    let (peak, lag) = repeat_peak(&flip, 10, 80, 2);
    assert!(peak > 0.9 && lag == 30, "{peak} at {lag}");
    // a steady climb never comes round
    let climb: Vec<f64> = (0..600).map(f64::from).collect();
    assert_eq!(repeat_peak(&climb, 10, 80, 2), (0.0, 0));
}

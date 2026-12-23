use super::{adapt::*, bevel::*, Frost};

#[test]
fn trimmed_meter_ignores_the_pair_of_specular_highlights_but_preserves_the_range() {
    let mut samples = [[0.5; 3]; 15];
    samples[..2].fill([1.; 3]);
    samples[13..].fill([0.; 3]);
    let patch = trimmed_sample(&samples);
    assert_eq!(patch.color, [0.5; 3]);
    assert!((patch.lum - 0.21404).abs() < 0.001);
    assert_eq!(patch.texture, 1.);
}

#[test]
fn the_ink_does_not_chatter_near_a_threshold() {
    for initial in [ContrastInk::Black, ContrastInk::White] {
        let mut ink = initial;
        for n in 0..200 {
            ink = pick_ink(0.5 + 0.049 * (n as f32).sin(), Some(ink), 0.5, 0.05);
            assert_eq!(ink, initial);
        }
    }
    assert_eq!(
        pick_ink(0.56, Some(ContrastInk::White), 0.5, 0.05),
        ContrastInk::Black
    );
    assert_eq!(
        pick_ink(0.44, Some(ContrastInk::Black), 0.5, 0.05),
        ContrastInk::White
    );
}

#[test]
fn readable_at_each_extreme_in_both_linear_and_encoded_compositors() {
    let mut seed = 31_u32;
    for n in 0..1024 {
        let grid = std::array::from_fn(|_| {
            std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed >> 24) as f32 / 255. * (n % 11) as f32 / 10.
            })
        });
        let patch = trimmed_sample(&grid);
        for ink in [ContrastInk::Black, ContrastInk::White] {
            let a = tint_floor(patch, ink, 0.);
            assert!((0.0..=0.9).contains(&a));
            let tint = if ink == ContrastInk::White { 0. } else { 1. };
            for rgb in grid {
                let linear = luminance(rgb) * (1. - a) + tint * a;
                let encoded = luminance(rgb.map(|c| c * (1. - a) + tint * a));
                for l in [linear, encoded] {
                    let ratio = if ink == ContrastInk::Black {
                        (l + 0.05) / 0.05
                    } else {
                        1.05 / (l + 0.05)
                    };
                    assert!(ratio >= 4.5, "{ink:?}: {ratio}, alpha {a}");
                }
            }
        }
    }
}

#[test]
fn frosted_milk_thickens_over_a_busy_backdrop() {
    let mut samples = [[0.96; 3]; 15];
    let plain = Frost::PANEL.adapted(trimmed_sample(&samples));
    samples[..5].fill([0.; 3]);
    let busy = Frost::PANEL.adapted(trimmed_sample(&samples));
    assert!(busy.tint.a > plain.tint.a);
    assert!(busy.radius >= plain.radius);
}

#[test]
fn a_flat_lens_does_not_bend_and_more_refraction_moves_the_rim_not_the_middle() {
    let unity = snell_profile(0.8, 1.);
    let glass = snell_profile(0.8, 1.5);
    let flint = snell_profile(0.8, 1.9);
    assert!(unity.into_iter().all(|d| d.abs() < 0.0001));
    assert!(glass.iter().all(|v| v.is_finite() && *v >= 0.));
    assert!(flint[128] > glass[128] && glass[128] > 0.);
    assert_eq!(glass[512], 0.);
    assert!(!wants_dispersion(0.15, 1., 12.));
    assert!(wants_dispersion(0.15, 12., 0.));
    let taps = spiral_taps(10., 0.);
    assert_eq!(taps.len(), 12);
    assert!((taps[0][0] - 10. / 24_f32.sqrt()).abs() < 1e-5 && taps[0][1] == 0.);
    for (i, [x, y]) in taps.into_iter().enumerate() {
        assert!((x.hypot(y) - 10. * ((i as f32 + 0.5) / 12.).sqrt()).abs() < 0.001);
    }
}

//! The waving steps at 30 Hz, the layers stay in the band and vanish when it is down, and OkLab's middle is not sRGB's.

use super::*;

#[test]
fn the_tick_is_30_hz() {
    // the clock holds between ticks and moves on each
    assert_eq!(ticked(0.010), 0.0);
    assert_eq!(ticked(0.033), 0.0);
    assert!((ticked(0.034) - 0.034).abs() < 1e-6, "{}", ticked(0.034));
    assert!((ticked(1.0) - 1.0).abs() < 1e-6);
    let distinct: std::collections::BTreeSet<u32> = (0..1000)
        .map(|ms| ticked(f64::from(ms) / 1000.0).to_bits())
        .collect();
    assert_eq!(distinct.len(), 30, "30 pictures a second");
    // the wait to the next tick is never over a tick
    for ms in [0_u32, 1, 17, 33, 34, 500, 999] {
        let wait = next_tick_ms(f64::from(ms) / 1000.0);
        assert!((1..=34).contains(&wait), "{ms}: {wait}");
    }
}

#[test]
fn the_layers_stay_in_the_band_and_move() {
    for layer in &LAYERS {
        let mut moved = false;
        let first = height(layer, 120.0, 0.0, 0.0, 1.0);
        for k in 0..64 {
            let x = k as f32 * 23.0;
            for t in [0.0, 0.7, 2.5, 11.3] {
                for level in [0.0, 0.5, 1.0] {
                    let h = height(layer, x, t, level, 1.0);
                    assert!(h > 0.0 && h <= BAND_HEIGHT, "{h}");
                }
                if (height(layer, 120.0, t, 0.0, 1.0) - first).abs() > 1e-3 {
                    moved = true;
                }
            }
        }
        assert!(moved, "the waves move with time");
        // the voice stands it taller
        assert!(height(layer, 50.0, 0.3, 1.0, 1.0) > height(layer, 50.0, 0.3, 0.0, 1.0));
    }
}

#[test]
fn down_the_band_draws_nothing() {
    for layer in &LAYERS {
        for k in 0..64 {
            assert_eq!(height(layer, k as f32 * 17.0, 1.3, 1.0, 0.0), 0.0);
        }
    }
}

#[test]
fn oklabs_middle_keeps_lightness_and_srgb_falls_back() {
    let red = Rgba {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    let green = Rgba {
        r: 0.0,
        g: 1.0,
        b: 0.0,
        a: 1.0,
    };
    let mid = oklab_mix(red, green, 0.5);
    // sRGB's middle of red and green is a dull olive (0.5, 0.5, 0); OkLab's is a brighter yellow-orange
    assert!(mid.r > 0.6 && mid.g > 0.6 && mid.b < 0.2, "{mid:?}");
    let ends = (oklab_mix(red, green, 0.0), oklab_mix(red, green, 1.0));
    assert!((ends.0.r - 1.0).abs() < 1e-3 && ends.0.g.abs() < 1e-3);
    assert!((ends.1.g - 1.0).abs() < 1e-3 && ends.1.r.abs() < 1e-3);
    // the two fills differ only in where they mix
    assert_ne!(
        band_fill(red, green, 1.0, GradientSpace::Oklab),
        band_fill(red, green, 1.0, GradientSpace::Srgb)
    );
}

#[test]
fn a_scaled_band_is_the_same_picture_enlarged() {
    // Scale 1 is the toolbar's band to the bit; scale k reads the wave at x / k and stands k times as tall
    for layer in &LAYERS {
        for k in 0..48 {
            let x = k as f32 * 19.0;
            for (t, level, slide) in [(0.0, 0.0, 1.0), (1.7, 0.6, 1.0), (3.1, 1.0, 0.4)] {
                assert_eq!(
                    height_scaled(layer, x, t, level, slide, 1.0).to_bits(),
                    height(layer, x, t, level, slide).to_bits()
                );
                let tall = height_scaled(layer, x * 4.0, t, level, slide, 4.0);
                assert!((tall - 4.0 * height(layer, x, t, level, slide)).abs() < 1e-3);
                assert!(tall <= BAND_HEIGHT * 4.0);
            }
        }
        // down, a scaled band still draws nothing
        assert_eq!(height_scaled(layer, 300.0, 1.3, 1.0, 0.0, 4.0), 0.0);
    }
    // a scale of nothing or less is held just above it, never a division by zero
    assert!(height_scaled(&LAYERS[0], 10.0, 0.0, 0.0, 1.0, 0.0).is_finite());
}

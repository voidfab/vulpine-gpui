//! The dither look's CPU rules: the closed-form Bayer matrices, the void-and-cluster tile, the OKLab pick.

use super::*;

#[test]
fn the_closed_form_gives_the_textbook_bayer_matrices() {
    let two: Vec<u32> = (0..4).map(|i| bayer(1, i % 2, i / 2)).collect();
    assert_eq!(two, [0, 2, 3, 1]);
    let four: Vec<u32> = (0..16).map(|i| bayer(2, i % 4, i / 4)).collect();
    assert_eq!(four, [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5]);
    for k in 1..=3 {
        let side = 1u32 << k;
        let mut seen: Vec<u32> = (0..side * side)
            .map(|i| bayer(k, i % side, i / side))
            .collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..side * side).collect::<Vec<_>>(), "k {k}");
        // The matrix tiles: one period over is the same rank.
        assert_eq!(bayer(k, 3, 5), bayer(k, 3 + side, 5 + 2 * side));
    }
}

#[test]
fn every_threshold_is_inside_zero_to_one() {
    for p in Pattern::ALL {
        for y in 0..70 {
            for x in 0..70 {
                let t = p.threshold(x, y);
                assert!(t > 0.0 && t < 1.0, "{p:?} ({x}, {y}): {t}");
            }
        }
        assert_eq!(Pattern::parse(p.id()), Some(p));
    }
}

#[test]
fn the_blue_noise_tile_ranks_every_pixel_once_and_spreads_evenly() {
    let tile = blue_noise();
    let n = BLUE_SIDE * BLUE_SIDE;
    let mut ranks: Vec<u16> = tile.to_vec();
    ranks.sort_unstable();
    assert_eq!(ranks, (0..n as u16).collect::<Vec<_>>());
    // Thresholded at a half, every 8x8 block holds close to 32 set pixels: white noise's spread is 4 (sd), blue
    // noise's well under it.
    let mut squares = 0.0;
    let blocks = BLUE_SIDE / 8;
    for by in 0..blocks {
        for bx in 0..blocks {
            let mut set = 0;
            for y in 0..8 {
                for x in 0..8 {
                    if usize::from(tile[(by * 8 + y) * BLUE_SIDE + bx * 8 + x]) < n / 2 {
                        set += 1;
                    }
                }
            }
            squares += f64::from(set - 32).powi(2);
        }
    }
    let sd = (squares / (blocks * blocks) as f64).sqrt();
    assert!(sd < 2.0, "8x8 blocks' spread {sd:.2} (white noise: 4)");
    // No two neighbours share the lowest ranks' cluster: the first 5 % are never 4-adjacent.
    let first = n / 20;
    for (i, r) in tile.iter().enumerate() {
        if usize::from(*r) >= first {
            continue;
        }
        let (x, y) = (i % BLUE_SIDE, i / BLUE_SIDE);
        let right = tile[y * BLUE_SIDE + (x + 1) % BLUE_SIDE];
        let below = tile[((y + 1) % BLUE_SIDE) * BLUE_SIDE + x];
        assert!(
            usize::from(right) >= first && usize::from(below) >= first,
            "two early ranks touch at ({x}, {y})"
        );
    }
}

#[test]
fn a_palette_color_takes_itself_at_every_threshold() {
    for palette in InkSet::ALL {
        let lab = palette.lab();
        for (i, c) in lab.iter().enumerate() {
            for t in [0.01, 0.3, 0.5, 0.7, 0.99] {
                assert_eq!(pick(*c, t, &lab), i, "{palette:?} entry {i} at {t}");
            }
            assert_eq!(nearest(*c, &lab), i);
        }
        assert!(palette.colors().len() <= MAX_COLORS);
        assert_eq!(InkSet::parse(palette.id()), Some(palette));
    }
}

#[test]
fn a_flat_tone_mixes_its_two_nearest_in_its_share() {
    // Two colors: a tone a quarter of the way from ground to ink, over a whole 8x8 Bayer period, takes the ink in
    // about a quarter of the cells; halfway, about half.
    let d = Dither::new().pattern(Pattern::Bayer8);
    let [g, i] = [InkSet::Two.lab()[0], InkSet::Two.lab()[1]];
    for share in [0.25f32, 0.5, 0.75] {
        let c = Oklab {
            l: g.l + (i.l - g.l) * share,
            a: g.a + (i.a - g.a) * share,
            b: g.b + (i.b - g.b) * share,
        };
        let lab = InkSet::Two.lab();
        let inked = (0..64)
            .filter(|n| pick(c, d.pattern.threshold(n % 8, n / 8), &lab) == 1)
            .count();
        assert_eq!(inked as f32, (share * 64.0).round(), "share {share}");
    }
}

#[test]
fn a_ramp_through_bayer_4_climbs_in_sixteen_steps() {
    // The 16-step ramp (rune-dev's CPU twin test): step x's tone is x / 15 of the way from ground to ink, held to
    // the 4x4 matrix's sixteen thresholds; the ink count never falls and runs from 0 to 16.
    let d = Dither::new();
    let colors = InkSet::Two.colors();
    let [g, i] = [colors[0], colors[1]];
    let mut last = 0;
    let mut counts = Vec::new();
    for x in 0..16u32 {
        let share = x as f32 / 15.0;
        // Mix in OKLab so the tone sits on the palette's segment.
        let (gl, il) = (lab(g), lab(i));
        let c = Oklab {
            l: gl.l + (il.l - gl.l) * share,
            a: gl.a + (il.a - gl.a) * share,
            b: gl.b + (il.b - gl.b) * share,
        };
        let palette = InkSet::Two.lab();
        // Over one whole 4x4 period, so every threshold is met once.
        let inked = (0..16u32)
            .filter(|n| pick(c, d.pattern.threshold(n % 4, n / 4), &palette) == 1)
            .count();
        assert!(inked >= last, "column {x}: {inked} < {last}");
        last = inked;
        counts.push(inked);
    }
    assert_eq!(counts[0], 0);
    assert_eq!(counts[15], 16);
    assert!(
        counts.windows(2).filter(|w| w[1] > w[0]).count() >= 8,
        "{counts:?}"
    );
}

#[test]
fn shade_returns_palette_colors_and_vivid_reaches_past_srgb() {
    let d = Dither::new()
        .palette(InkSet::Sixteen)
        .pattern(Pattern::BlueNoise);
    let colors = InkSet::Sixteen.colors();
    for (x, rgb) in [[0.9, 0.4, 0.1], [0.1, 0.2, 0.3], [0.5, 0.5, 0.5]]
        .iter()
        .enumerate()
    {
        assert!(colors.contains(&d.shade(*rgb, x as u32, 7)));
    }
    let past = InkSet::Vivid
        .colors()
        .iter()
        .any(|c| c.iter().any(|v| !(-1e-3..=1.0 + 1e-3).contains(v)));
    assert!(past, "Vivid holds a color past sRGB");
}

#[test]
fn the_cell_is_clamped_and_whole_pixels_at_least() {
    assert_eq!(Dither::new().cell(0.1).cell_px(2.0), 2.0);
    assert_eq!(Dither::new().cell(40.0).cell_px(2.0), 24.0);
    assert_eq!(Dither::new().cell(f32::NAN).cell_px(1.0), 2.0);
    assert_eq!(Dither::new().cell(1.0).cell_px(f32::NAN), 1.0);
}

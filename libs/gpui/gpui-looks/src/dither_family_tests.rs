//! The dither family's CPU rules: the 45° halftone tile, the ordered thresholds, Atkinson's diffusion.

use super::*;
use crate::dither::{lab, InkSet};

#[test]
fn the_halftone_tile_ranks_every_cell_once() {
    let mut ranks: Vec<u8> = halftone_ranks().to_vec();
    ranks.sort_unstable();
    assert_eq!(ranks, (0..64u8).collect::<Vec<_>>());
}

/// Ink grows as two round dots on a 45° screen: the four lowest ranks hug one dot centre (between (3,3) and (4,4))
/// or the other (the tile's corners, wrapping), and the first eight are two compact clusters.
#[test]
fn the_halftone_grows_two_clustered_dots_on_a_45_degree_screen() {
    let r = halftone_ranks();
    let at = |x: usize, y: usize| r[(y % 8) * 8 + x % 8];
    // The centre dot: the four cells around (4, 4) are among the first eight ranks; so are the four around (0, 0).
    for (x, y) in [
        (3, 3),
        (4, 3),
        (3, 4),
        (4, 4),
        (7, 7),
        (0, 7),
        (7, 0),
        (0, 0),
    ] {
        assert!(at(x, y) < 8, "({x}, {y}) rank {}", at(x, y));
    }
    // The holes (the last ranks) sit half a period off, around (4, 0) and (0, 4).
    for (x, y) in [
        (3, 0),
        (4, 0),
        (3, 7),
        (4, 7),
        (0, 3),
        (0, 4),
        (7, 3),
        (7, 4),
    ] {
        assert!(at(x, y) >= 56, "({x}, {y}) rank {}", at(x, y));
    }
    // At half coverage the ink is a 45° checkerboard of diamonds: the 32 lowest ranks are the cells nearer a dot
    // centre than a hole, which on this screen is |x - y| mod 8 sorting (each row holds exactly four).
    for y in 0..8 {
        let inked = (0..8).filter(|x| at(*x, y) < 32).count();
        assert_eq!(inked, 4, "row {y}");
    }
}

#[test]
fn every_ordered_threshold_is_inside_zero_to_one_and_the_others_have_none() {
    for t in Technique::ALL {
        assert_eq!(Technique::parse(t.id()), Some(t));
        for y in 0..70 {
            for x in 0..70 {
                match (t, t.threshold(x, y)) {
                    (Technique::Source | Technique::Atkinson, None) => {}
                    (_, Some(v)) => assert!(v > 0.0 && v < 1.0, "{t:?} ({x}, {y}): {v}"),
                    (_, None) => panic!("{t:?} has no threshold"),
                }
            }
        }
    }
    let codes: Vec<u32> = Technique::ALL.iter().map(|t| t.code()).collect();
    assert_eq!(codes, (0..7).collect::<Vec<_>>());
}

/// The Bayer thresholds are the dither look's own (one rule, two looks).
#[test]
fn the_ordered_panels_hold_the_dither_looks_thresholds() {
    use crate::dither::Pattern;
    for (t, p) in [
        (Technique::Bayer2, Pattern::Bayer2),
        (Technique::Bayer4, Pattern::Bayer4),
        (Technique::Bayer8, Pattern::Bayer8),
        (Technique::BlueNoise, Pattern::BlueNoise),
    ] {
        for (x, y) in [(0, 0), (5, 3), (63, 17), (100, 200)] {
            assert_eq!(t.threshold(x, y), Some(p.threshold(x, y)), "{t:?}");
        }
    }
}

/// A flat tone dithers into its two nearest colors in about its share, under every ordered technique and Atkinson.
#[test]
fn a_flat_tone_takes_its_share_of_the_two_colors() {
    let palette = InkSet::Two.lab();
    let [g, ink] = [palette[0], palette[1]];
    let tone = Oklab {
        l: g.l + 0.3 * (ink.l - g.l),
        a: g.a + 0.3 * (ink.a - g.a),
        b: g.b + 0.3 * (ink.b - g.b),
    };
    let (w, h) = (64usize, 64usize);
    for t in Technique::ALL {
        let picks: Vec<usize> = if t == Technique::Atkinson {
            atkinson(&vec![tone; w * h], w, h, &palette)
        } else {
            (0..w * h)
                .map(|i| shade(t, tone, (i % w) as u32, (i / w) as u32, &palette))
                .collect()
        };
        let share = picks.iter().filter(|k| **k == 1).count() as f32 / (w * h) as f32;
        match t {
            Technique::Source => assert_eq!(share, 0.0, "the source takes the nearest"),
            // Atkinson drops a quarter of the error, so a dark tone darkens a little: within 0.07.
            _ => assert!((share - 0.3).abs() < 0.07, "{t:?}: ink share {share:.3}"),
        }
    }
}

/// A palette color diffuses no error: Atkinson leaves it itself everywhere.
#[test]
fn atkinson_keeps_a_palette_color_itself() {
    let palette = InkSet::Sixteen.lab();
    for (k, c) in palette.iter().enumerate() {
        let picks = atkinson(&vec![*c; 12 * 9], 12, 9, &palette);
        assert!(picks.iter().all(|p| *p == k), "entry {k}");
    }
    // And a gradient keeps its ends.
    let ramp: Vec<Oklab> = (0..32).map(|i| lab([i as f32 / 31.0; 3])).collect();
    let two = [lab([0.0; 3]), lab([1.0; 3])];
    let picks = atkinson(&ramp, 32, 1, &two);
    assert_eq!(picks[0], 0);
    assert_eq!(picks[31], 1);
}

/// Fixed cells take no part in the diffusion: whatever they hold, the free cells pick the same, and with
/// every cell free it is `atkinson` itself.
#[test]
fn atkinson_where_keeps_fixed_cells_out_of_the_diffusion() {
    let (w, h) = (16, 10);
    let lab = |l: f32| Oklab { l, a: 0.0, b: 0.0 };
    let palette = [lab(0.0), lab(0.5), lab(1.0)];
    let free = |i: usize| !(i % w + i / w).is_multiple_of(3);
    let tones: Vec<Oklab> = (0..w * h)
        .map(|i| lab(((i * 37) % 100) as f32 / 100.0))
        .collect();
    let other: Vec<Oklab> = tones
        .iter()
        .enumerate()
        .map(|(i, c)| if free(i) { *c } else { lab(1.0 - c.l * 0.3) })
        .collect();
    let a = atkinson_where(&tones, w, h, &palette, free);
    let b = atkinson_where(&other, w, h, &palette, free);
    for i in (0..w * h).filter(|i| free(*i)) {
        assert_eq!(a[i], b[i], "free cell {i} follows a fixed cell's value");
    }
    assert_eq!(
        atkinson_where(&tones, w, h, &palette, |_| true),
        atkinson(&tones, w, h, &palette)
    );
}

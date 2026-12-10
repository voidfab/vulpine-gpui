//! The glyphs the shape-fit, braille and edge modes draw: the ramp's ten ([`super::GLYPHS`], first and in order, so a
//! ramp step is a table index) and twenty-two more with a direction or a side, all 5 x 6 dots drawn here as ASCII art,
//! never from a font. Each is re-rasterized once to an 8 x 8 mask (64 bits) for the shape matcher, which compares a
//! cell's 8 x 8 samples against it (the scheme of ascii-fx's ALGORITHM.md §5-10, MIT, re-derived for this table; none
//! of its code or font profiles is used).

use super::{bits, GLYPHS};

/// The glyphs past the ramp: lines at four angles, sides, corners and curves, so an edge through a cell has a glyph
/// that follows it.
pub const SHAPES: [(char, [&str; 6]); 22] = [
    ('|', ["..#..", "..#..", "..#..", "..#..", "..#..", "..#.."]),
    ('/', ["....#", "...#.", "..#..", ".#...", "#....", "....."]),
    ('\\', ["#....", ".#...", "..#..", "...#.", "....#", "....."]),
    ('_', [".....", ".....", ".....", ".....", ".....", "#####"]),
    ('~', [".....", ".....", ".#..#", "#.##.", ".....", "....."]),
    ('\'', ["..#..", "..#..", ".....", ".....", ".....", "....."]),
    (',', [".....", ".....", ".....", "..#..", "..#..", ".#..."]),
    ('"', [".#.#.", ".#.#.", ".....", ".....", ".....", "....."]),
    ('^', ["..#..", ".#.#.", "#...#", ".....", ".....", "....."]),
    ('v', [".....", ".....", "#...#", ".#.#.", "..#..", "....."]),
    ('<', ["...#.", "..#..", ".#...", "..#..", "...#.", "....."]),
    ('>', [".#...", "..#..", "...#.", "..#..", ".#...", "....."]),
    ('(', ["...#.", "..#..", "..#..", "..#..", "...#.", "....."]),
    (')', [".#...", "..#..", "..#..", "..#..", ".#...", "....."]),
    ('[', ["###..", "#....", "#....", "#....", "###..", "....."]),
    (']', ["..###", "....#", "....#", "....#", "..###", "....."]),
    ('L', ["#....", "#....", "#....", "#....", "#####", "....."]),
    ('J', ["....#", "....#", "....#", "....#", "#####", "....."]),
    ('T', ["#####", "..#..", "..#..", "..#..", "..#..", "....."]),
    ('o', [".....", ".###.", "#...#", "#...#", ".###.", "....."]),
    ('A', ["..#..", ".#.#.", "#...#", "#####", "#...#", "....."]),
    ('M', ["#...#", "##.##", "#.#.#", "#...#", "#...#", "....."]),
];

/// Every glyph the modes draw: the ramp, then [`SHAPES`].
pub const COUNT: usize = GLYPHS.len() + SHAPES.len();
// The shape matcher scores the table with one lane a glyph, 64 lanes a cell.
const _: () = assert!(COUNT <= 64, "the shape matcher's table holds 64 glyphs");

/// The table's glyph `i` (its character and its art).
pub fn glyph(i: usize) -> (char, [&'static str; 6]) {
    if i < GLYPHS.len() {
        GLYPHS[i]
    } else {
        SHAPES[(i - GLYPHS.len()).min(SHAPES.len() - 1)]
    }
}

/// The table index of `ch`, if the table has it.
pub fn index_of(ch: char) -> Option<usize> {
    (0..COUNT).find(|&i| glyph(i).0 == ch)
}

/// A 5 x 6 glyph re-rasterized to 8 x 8: sample (i, j) at the center of the 8 x 8 grid's square reads the dot it falls
/// in (column floor((i + 0.5) * 5 / 8), row floor((j + 0.5) * 6 / 8)), bit j * 8 + i. The composite draws a dot by the
/// same floor, so a cell's mask and the dots it shows agree.
pub fn mask8(rows: &[&str; 6]) -> u64 {
    let b = bits(rows);
    let mut m = 0u64;
    for j in 0..8u32 {
        for i in 0..8u32 {
            let x = (i * 10 + 5) * 5 / 80;
            let y = (j * 10 + 5) * 6 / 80;
            if b >> (y * 5 + x) & 1 == 1 {
                m |= 1 << (j * 8 + i);
            }
        }
    }
    m
}

/// Words per glyph in the table buffer: its 5 x 6 dots, its 8 x 8 mask (low, high) and its dot count.
pub const WORDS: usize = 4;

/// The table as the shaders read it: [`WORDS`] words per glyph, in table order.
pub fn words() -> Vec<u32> {
    let mut w = Vec::with_capacity(COUNT * WORDS);
    for i in 0..COUNT {
        let rows = glyph(i).1;
        let m = mask8(&rows);
        w.extend([
            bits(&rows),
            m as u32,
            (m >> 32) as u32,
            bits(&rows).count_ones(),
        ]);
    }
    w
}

/// The ramp step of a cell's mean level (0..1): the ramp's rule ([`super::step_of`] after its level).
pub fn ramp_step(level: f32) -> usize {
    ((level.clamp(0.0, 1.0) * 9.99) as usize).min(9)
}

/// The braille modes' 2 x 4 ordered-dither thresholds (0..1), row-major: a dot lights when its sample's level is over
/// `BAYER[row * 2 + column] * 0.75` (glyphcast's rule, renderer.ts:117-157, MPL-2.0, re-derived, none of its code).
pub const BAYER: [f32; 8] = [
    0.0625, 0.5625, //
    0.8125, 0.3125, //
    0.1875, 0.6875, //
    0.9375, 0.4375,
];

/// The edge glyph for an edge at `angle` radians (0: horizontal; y down, so π/4 falls to the right, `\`), as a
/// table index: `-`, `\`, `|` or `/` (the edge mode's rule, glyphcast's renderer.ts:165-173 re-derived).
pub fn edge_glyph(angle: f32) -> usize {
    let pi = std::f32::consts::PI;
    let a = angle.rem_euclid(pi);
    let bin = ((a / (pi / 4.0)).round() as usize) % 4;
    let ch = ['-', '\\', '|', '/'][bin];
    index_of(ch).unwrap_or(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_starts_with_the_ramp_and_every_glyph_fits_its_cell() {
        for (i, ramp) in GLYPHS.iter().enumerate() {
            assert_eq!(glyph(i), *ramp);
        }
        let mut seen = std::collections::HashSet::new();
        for i in 0..COUNT {
            let (ch, rows) = glyph(i);
            assert!(rows.iter().all(|r| r.len() == 5), "{ch}");
            assert!(seen.insert(ch), "{ch} twice");
        }
        assert_eq!(words().len(), COUNT * WORDS);
    }

    #[test]
    fn a_mask_keeps_the_glyphs_shape_at_8x8() {
        let at = |m: u64, i: u32, j: u32| m >> (j * 8 + i) & 1 == 1;
        let bar = mask8(&glyph(index_of('|').unwrap()).1);
        for j in 0..8 {
            assert!(
                at(bar, 3, j) && at(bar, 4, j),
                "| is the middle columns, row {j}"
            );
            assert!(!at(bar, 0, j) && !at(bar, 7, j));
        }
        assert_eq!(mask8(&GLYPHS[0].1), 0, "the blank");
        let under = mask8(&glyph(index_of('_').unwrap()).1);
        assert_eq!(under, 0xff << 56, "_ is the last row");
        let slash = mask8(&glyph(index_of('/').unwrap()).1);
        assert!(
            at(slash, 7, 0) && at(slash, 0, 6) && !at(slash, 0, 0),
            "/ rises to the right"
        );
    }

    #[test]
    fn edges_pick_their_glyph_by_angle() {
        let pi = std::f32::consts::PI;
        let ch = |a: f32| glyph(edge_glyph(a)).0;
        assert_eq!(ch(0.0), '-');
        assert_eq!(ch(pi), '-');
        assert_eq!(ch(pi / 2.0), '|');
        assert_eq!(ch(-pi / 2.0), '|');
        assert_eq!(ch(pi / 4.0), '\\');
        assert_eq!(ch(3.0 * pi / 4.0), '/');
        assert_eq!(ch(-pi / 4.0), '/');
    }

    #[test]
    fn the_dither_spreads_over_the_range() {
        let mut t = BAYER;
        t.sort_by(f32::total_cmp);
        for (k, v) in t.iter().enumerate() {
            assert!((v - (k as f32 + 0.5) / 8.0).abs() < 1e-6);
        }
    }
}

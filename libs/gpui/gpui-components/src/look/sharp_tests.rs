//! The dither look's patterns (`DITHER_PATTERNS`) through the chart painter: each draws a different picture of one
//! curve, blue noise stays the picture it was, Atkinson keeps the area's edge and stays still, and a pattern no window
//! offers reads as blue noise. The tests that draw a chart (the window's pick on every chart, Atkinson only on a still
//! one, the cost per pattern) are libs/gpui/gpui-charts' (src/chart/dither_tests.rs).

use std::collections::BTreeSet;

use vulpine_gpui_looks::dither_family::Technique;

use super::*;
use crate::theme;

fn ink() -> Rgba {
    theme::rgb(0xff7a3d)
}

/// A rising, wavy curve over 60 samples (the Looks page's sample line shape).
fn values() -> Vec<f32> {
    (0..60)
        .map(|i| {
            let x = i as f32 / 59.0;
            (1.0 - (-x * 3.0).exp()) * 80.0 + (x * 17.0).sin() * 8.0 + 10.0
        })
        .collect()
}

/// A picture's cells: each rect's corner (in hundredths of a px) and its alpha (in hundredths).
type Picture = BTreeSet<(i64, i64, i64)>;

/// The cells `shapes` paint.
fn cells(shapes: &[Figure]) -> Picture {
    shapes
        .iter()
        .filter_map(|s| match s {
            Figure::Rect { x, y, color, .. } => Some((
                (x * 100.0).round() as i64,
                (y * 100.0).round() as i64,
                (color.a * 100.0).round() as i64,
            )),
            _ => None,
        })
        .collect()
}

/// The value at fraction `t` (0..1) along `values`, linear between samples (the charts' own `chart::at`, which left the
/// kit for libs/gpui/gpui-charts).
fn sample(values: &[f32], t: f32) -> f32 {
    let f = t.clamp(0.0, 1.0) * (values.len() - 1) as f32;
    let i = (f.floor() as usize).min(values.len() - 1);
    let j = (i + 1).min(values.len() - 1);
    values[i] * (1.0 - (f - i as f32)) + values[j] * (f - i as f32)
}

fn tuned(pattern: Technique) -> DitherTune {
    DitherTune {
        pattern,
        ..DitherTune::DEFAULT
    }
}

#[test]
fn every_offered_pattern_paints_the_chart_differently() {
    let (w, h) = (292.0, 64.0);
    let v = values();
    let pictures: Vec<(Technique, Picture)> = DITHER_PATTERNS
        .iter()
        .map(|p| {
            let shapes = dither_curve(&tuned(*p), w, h, |t| sample(&v, t) / 100.0, ink());
            (*p, cells(&shapes))
        })
        .collect();
    for (i, (a, pa)) in pictures.iter().enumerate() {
        assert!(!pa.is_empty(), "{a:?} paints nothing");
        for (b, pb) in &pictures[i + 1..] {
            assert_ne!(pa, pb, "{a:?} and {b:?} paint the same cells");
        }
    }
    // The words a picker shows: six, distinct, blue noise first.
    let words: BTreeSet<&str> = DITHER_PATTERNS
        .iter()
        .map(|p| dither_pattern_word(*p))
        .collect();
    assert_eq!(words.len(), 6);
    assert_eq!(DITHER_PATTERNS[0], Technique::BlueNoise);
}

#[test]
fn blue_noise_is_the_default_and_draws_as_before() {
    assert_eq!(DitherTune::DEFAULT.pattern, Technique::BlueNoise);
    assert_eq!(Technique::default(), Technique::BlueNoise);
    // The kit's blue noise before the change was `vulpine_gpui_looks::dither::Pattern::BlueNoise`: the same threshold
    // in every cell of its tile, so every chart drawn in the default look is the picture it was.
    for y in 0..64 {
        for x in 0..64 {
            let was = vulpine_gpui_looks::dither::Pattern::BlueNoise.threshold(x, y);
            assert_eq!(threshold(Technique::BlueNoise, x, y), was, "({x}, {y})");
        }
    }
}

#[test]
fn a_pattern_no_window_offers_reads_as_blue_noise() {
    assert_eq!(dither_pattern("halftone"), Some(Technique::Halftone));
    assert_eq!(dither_pattern("atkinson"), Some(Technique::Atkinson));
    assert_eq!(dither_pattern("source"), None);
    assert_eq!(dither_pattern("plaid"), None);
    set_dither_pattern(Technique::Source);
    assert_eq!(dither_pattern_now(), Technique::BlueNoise);
}

#[test]
fn atkinson_keeps_the_edge_solid_nothing_above_it_and_stays_still() {
    let t = tuned(Technique::Atkinson);
    let tops = [12.5, 14.0, 20.5, 30.5, 31.0, 18.0, 6.5, 6.5];
    let bottom = 60.0;
    let shapes = dither_area(&t, &tops, bottom, ink());
    // Still: the same numbers draw the same cells.
    assert_eq!(
        cells(&shapes),
        cells(&dither_area(&t, &tops, bottom, ink()))
    );
    let row = |y: f32| (y / t.cell).floor() as i64;
    let at = |c: &(i64, i64, i64)| {
        (
            (c.0 as f32 / 100.0 / t.cell).round() as usize,
            (c.1 as f32 / 100.0 / t.cell).round() as i64,
        )
    };
    let drawn = cells(&shapes);
    // Each column's own edge cell is solid (the 1-bit line).
    for (gx, top) in tops.iter().enumerate() {
        assert!(
            drawn.iter().any(|c| at(c) == (gx, row(*top)) && c.2 == 100),
            "column {gx}: no solid edge cell"
        );
    }
    // Nothing above the line: a column's highest cell is at most its neighbours' edge row (the join).
    for c in &drawn {
        let (gx, gy) = at(c);
        let highest = [gx.checked_sub(1), Some(gx), Some(gx + 1)]
            .into_iter()
            .flatten()
            .filter_map(|i| tops.get(i))
            .map(|t| row(*t))
            .min()
            .unwrap();
        assert!(gy >= highest, "a cell above the line: {c:?}");
    }
    // The body holds middle-level cells (the diffusion lit some).
    assert!(cells(&shapes).iter().any(|c| c.2 < 100), "no body");
}

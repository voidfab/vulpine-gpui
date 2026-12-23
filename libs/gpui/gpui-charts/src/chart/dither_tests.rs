//! The dither look's patterns through the charts: the window's pick reaches every chart and plays at once, a wide bar's
//! columns differ under Atkinson, Atkinson draws only on a chart marked still (a cell placed on its own takes blue
//! noise), and the cost per pattern (`dither_pattern_costs`, ignored: a release run prints it). The patterns' own tests
//! (one curve, blue noise as before, the edge kept) stay in the kit's look/sharp_tests.rs; these moved here with the
//! charts.

use std::collections::BTreeSet;

use gpui::Rgba;
use vulpine_gpui_components::look::{
    set_dither_pattern, still, DitherTune, Figure, DITHER_PATTERNS,
};
use vulpine_gpui_components::theme;
use vulpine_gpui_looks::dither_family::Technique;
use vulpine_gpui_looks::paint::PaintMode;

use super::{bars::Bars, heat::Heat, spark::Sparkline, Chart, Still};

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

#[test]
fn the_window_pick_reaches_every_chart_and_plays_at_once() {
    let spark = Still(Sparkline::new(values(), (0.0, 100.0), ink()));
    let bars = Still(Bars::new(values()[..12].to_vec(), 100.0, ink()).lit(3, ink()));
    let draw = |p: Technique| {
        set_dither_pattern(p);
        (
            cells(&spark.shapes(PaintMode::Dither, 292.0, 64.0)),
            cells(&bars.shapes(PaintMode::Dither, 292.0, 96.0)),
        )
    };
    let pictures: Vec<_> = DITHER_PATTERNS.iter().map(|p| (*p, draw(*p))).collect();
    for (i, (a, pa)) in pictures.iter().enumerate() {
        for (b, pb) in &pictures[i + 1..] {
            assert_ne!(pa.0, pb.0, "spark: {a:?} and {b:?}");
            assert_ne!(pa.1, pb.1, "bars: {a:?} and {b:?}");
        }
    }
    set_dither_pattern(Technique::BlueNoise);
    assert_eq!(DitherTune::chosen(), DitherTune::DEFAULT);
}

/// A wide bar's columns diffuse as one grid under Atkinson, so neighbouring columns differ (a grid one column
/// wide per call drew every column of a bar the same: horizontal bands).
#[test]
fn a_wide_bars_columns_differ_under_atkinson() {
    let bars = Still(Bars::new(vec![60.0, 45.0, 70.0], 100.0, ink()));
    set_dither_pattern(Technique::Atkinson);
    let shapes = bars.shapes(PaintMode::Dither, 292.0, 96.0);
    set_dither_pattern(Technique::BlueNoise);
    // Each column's lit rows and levels, by the column's x.
    let mut columns: std::collections::BTreeMap<i64, Vec<(i64, i64)>> = Default::default();
    for (x, y, a) in cells(&shapes) {
        columns.entry(x).or_default().push((y, a));
    }
    let xs: Vec<i64> = columns.keys().copied().collect();
    assert!(xs.len() > 20, "{} columns", xs.len());
    let same = xs
        .windows(2)
        .filter(|p| columns[&p[0]] == columns[&p[1]])
        .count();
    assert!(
        same * 2 < xs.len(),
        "{same} of {} neighbouring columns are the same picture",
        xs.len() - 1
    );
}

/// Atkinson draws only on a chart marked still; a live chart (its numbers change at every reading) takes blue
/// noise under it, so its grain never reshuffles.
#[test]
fn atkinson_draws_only_on_a_still_chart() {
    let spark = Sparkline::new(values(), (0.0, 100.0), ink());
    set_dither_pattern(Technique::BlueNoise);
    let blue = cells(&spark.shapes(PaintMode::Dither, 292.0, 64.0));
    set_dither_pattern(Technique::Atkinson);
    let live = cells(&spark.shapes(PaintMode::Dither, 292.0, 64.0));
    let still = cells(&Still(spark.clone()).shapes(PaintMode::Dither, 292.0, 64.0));
    assert_eq!(
        DitherTune::chosen().pattern,
        Technique::BlueNoise,
        "outside a still"
    );
    assert_eq!(still_pattern(), Technique::Atkinson, "inside a still");
    set_dither_pattern(Technique::BlueNoise);
    assert_eq!(live, blue, "a live chart under Atkinson draws blue noise");
    assert_ne!(still, blue, "a still chart draws Atkinson");
}

fn still_pattern() -> Technique {
    still(|| DitherTune::chosen().pattern)
}

#[test]
fn a_cell_placed_on_its_own_takes_blue_noise_under_atkinson() {
    // The heat map places each cell by itself (no neighbours to diffuse into): Atkinson draws it as blue noise.
    let heat = Heat::new(
        4,
        10,
        (0..40).map(|i| i as f32 / 39.0).collect(),
        theme::rgb(0x171b21),
        ink(),
    );
    set_dither_pattern(Technique::BlueNoise);
    let blue = cells(&heat.shapes(PaintMode::Dither, 240.0, 96.0));
    set_dither_pattern(Technique::Atkinson);
    let atkinson = cells(&Still(heat).shapes(PaintMode::Dither, 240.0, 96.0));
    set_dither_pattern(Technique::BlueNoise);
    assert_eq!(atkinson, blue);
}

/// The CPU cost of each pattern on the Looks page's charts (the tile's spark, the sample line, the sample bars) and on
/// a wide Overview-sized area, median of 200 draws each, in ms. Ignored: a release run prints one JSON line per
/// pattern (`cargo test --release --lib dither_pattern_costs -- --ignored --nocapture`).
#[test]
#[ignore = "prints costs; run in release"]
fn dither_pattern_costs() {
    let v = values();
    let spark = Still(Sparkline::new(v.clone(), (0.0, 100.0), ink()));
    let bars = Still(Bars::new(v[..24].to_vec(), 100.0, ink()).lit(3, ink()));
    let wide = Still(Sparkline::new(
        (0..240)
            .map(|i| ((i as f32 * 0.07).sin() * 0.4 + 0.5) * 100.0)
            .collect(),
        (0.0, 100.0),
        ink(),
    ));
    let page = || {
        let mut n = 0;
        n += spark.shapes(PaintMode::Dither, 292.0, 64.0).len();
        n += spark.shapes(PaintMode::Dither, 560.0, 120.0).len();
        n += bars.shapes(PaintMode::Dither, 560.0, 120.0).len();
        n
    };
    for p in DITHER_PATTERNS {
        set_dither_pattern(p);
        let time = |f: &dyn Fn() -> usize| {
            let mut ms: Vec<f64> = (0..200)
                .map(|_| {
                    let start = std::time::Instant::now();
                    std::hint::black_box(f());
                    start.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            ms.sort_by(f64::total_cmp);
            ms[ms.len() / 2]
        };
        let page_ms = time(&page);
        let wide_ms = time(&|| wide.shapes(PaintMode::Dither, 1200.0, 240.0).len());
        println!(
            "{{\"pattern\":\"{}\",\"looks_page_charts_ms\":{page_ms:.4},\"wide_area_1200x240_ms\":{wide_ms:.4},\"cells\":{}}}",
            p.id(),
            page()
        );
    }
    set_dither_pattern(Technique::BlueNoise);
}

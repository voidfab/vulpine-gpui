//! How every look fits its chart's box, held over a sweep of box sizes (whole numbers of cells and not). Four rules,
//! one per defect class:
//!
//! 1. a chart drawn about a centre (a ring gauge, an arc, a radar with equal values) is its own mirror about the
//!    box's vertical centre line in every cell look, within half a cell;
//! 2. a cell look's grid is centred on the box (the same margin left and right), never anchored at (0, 0);
//! 3. every look reaches the same left and right edges as Flat, within one cell;
//! 4. a ring lights nothing at 0, everything at 1, and the starting side at a half.
//!
//! `look_fit_table` writes the fit receipt on every run, to the native gate output or the local target folder.

use super::arc::ArcGauge;
use super::bars::Bars;
use super::burst::{Burst, Spoke};
use super::dial::Dial;
use super::dots::DotGrid;
use super::gauge::Gauge;
use super::heat::Heat;
use super::hex_meter::{HexMeter, MeterInk};
use super::hexbin::{Axis, HexBin};
use super::histo::Histo;
use super::orbit::{Orbit, Orbiter};
use super::pips::Pips;
use super::radar::Radar;
use super::spark::Sparkline;
use super::spike::SpikeBars;
use super::split::{Notch, Split};
use super::step_area::StepArea;
use super::swarm::{Swarm, SwarmRow};
use super::ticks::TickRing;
use super::tracks::{Lane, Swimlanes};
use super::{Chart, Plot, Series};
use gpui::Rgba;
use vulpine_gpui_components::look::{self, Figure};
use vulpine_gpui_components::theme::rgb;
use vulpine_gpui_looks::paint::PaintMode;

/// The looks drawn on a grid of cells, LEDs or glyphs.
const CELL_LOOKS: [PaintMode; 4] = [
    PaintMode::Dither,
    PaintMode::DotMatrix,
    PaintMode::Pixel,
    PaintMode::Ascii,
];

/// The look's cell across, px.
fn cell(look: PaintMode) -> f32 {
    match look {
        PaintMode::Flat => 1.0,
        PaintMode::Crt => look::SCANLINE,
        PaintMode::Dither => look::DITHER_CELL,
        PaintMode::DotMatrix => look::DOT_PITCH,
        PaintMode::Pixel => look::PIXEL,
        PaintMode::Ascii => look::AsciiTune::DEFAULT.cell.0,
    }
}

/// A shape's box and what it is painted with.
#[derive(Clone, Debug, PartialEq)]
struct Mark {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    kind: u8,
    color: [i32; 4],
    text: String,
}

fn tint(c: Rgba) -> [i32; 4] {
    [c.r, c.g, c.b, c.a].map(|v| (v * 200.0).round() as i32)
}

fn span(points: &[(f32, f32)], pad: f32) -> (f32, f32, f32, f32) {
    let xs = points.iter().map(|p| p.0);
    let ys = points.iter().map(|p| p.1);
    (
        xs.clone().fold(f32::MAX, f32::min) - pad,
        ys.clone().fold(f32::MAX, f32::min) - pad,
        xs.fold(f32::MIN, f32::max) + pad,
        ys.fold(f32::MIN, f32::max) + pad,
    )
}

fn mark(shape: &Figure) -> Mark {
    let (b, kind, color, text) = match shape {
        Figure::Line {
            points,
            width,
            color,
            ..
        } => (span(points, width / 2.0), 0, *color, String::new()),
        Figure::Area { points, color } => (span(points, 0.0), 1, *color, String::new()),
        Figure::Rect {
            x, y, w, h, color, ..
        } => ((*x, *y, x + w, y + h), 2, *color, String::new()),
        Figure::Dot { x, y, r, color } => ((x - r, y - r, x + r, y + r), 3, *color, String::new()),
        Figure::Text {
            x,
            y,
            text,
            size,
            color,
        } => {
            let w = text.chars().count() as f32 * size * look::ASCII_ADVANCE;
            (
                (*x, *y, x + w, y + size * look::ASCII_LINE),
                4,
                *color,
                text.clone(),
            )
        }
    };
    Mark {
        x0: b.0,
        y0: b.1,
        x1: b.2,
        y1: b.3,
        kind,
        color: tint(color),
        text,
    }
}

/// A row of glyphs read from the right, each glyph its own mirror image.
fn flipped(text: &str) -> String {
    text.chars()
        .rev()
        .map(|c| match c {
            '▐' => '▌',
            '▌' => '▐',
            '[' => ']',
            ']' => '[',
            '(' => ')',
            ')' => '(',
            '/' => '\\',
            '\\' => '/',
            other => other,
        })
        .collect()
}

/// The marks with no twin mirrored about the box's vertical centre line, within `tol` px.
fn unmirrored(shapes: &[Figure], w: f32, tol: f32) -> Vec<Mark> {
    let mut marks: Vec<Mark> = shapes.iter().map(mark).collect();
    marks.sort_unstable_by(|a, b| a.x0.total_cmp(&b.x0));
    marks
        .iter()
        .filter(|m| {
            let (x0, x1) = (w - m.x1, w - m.x0);
            let text = flipped(&m.text);
            let from = marks.partition_point(|t| t.x0 < x0 - tol - 0.02);
            !marks[from..]
                .iter()
                .take_while(|t| t.x0 <= x0 + tol + 0.02)
                .any(|t| {
                    t.kind == m.kind
                        && t.color == m.color
                        && t.text == text
                        && (t.x0 - x0).abs() <= tol + 0.01
                        && (t.x1 - x1).abs() <= tol + 0.01
                        && (t.y0 - m.y0).abs() <= tol + 0.01
                        && (t.y1 - m.y1).abs() <= tol + 0.01
                })
        })
        .cloned()
        .collect()
}

/// The ink's left and right edges, px: every mark but text's trailing and leading blanks and the CRT's faint raster
/// and halos (the glass, not the chart).
fn edges(shapes: &[Figure]) -> Option<(f32, f32)> {
    let mut out: Option<(f32, f32)> = None;
    for shape in shapes {
        let m = mark(shape);
        // Hex halos are translucent polygons. CRT scanlines span the glass even in a very
        // short row of data; neither belongs to the data envelope.
        if matches!(shape,Figure::Area{points,color} if points.len()==6 && color.a<=0.22)
            || matches!(shape, Figure::Rect{color,h,..} if *h<=1.0 && color.r==0.0 && color.g==0.0 && color.b==0.0)
            || m.color[3] <= 14
        {
            continue;
        }
        let (mut x0, mut x1) = (m.x0, m.x1);
        if let Figure::Text { text, size, .. } = shape {
            let advance = size * look::ASCII_ADVANCE;
            let lead = text.chars().take_while(|c| *c == ' ').count();
            let inked = text.trim_end().chars().count();
            if inked <= lead {
                continue;
            }
            (x0, x1) = (m.x0 + lead as f32 * advance, m.x0 + inked as f32 * advance);
        }
        if let Figure::Dot { x, .. } = shape {
            // A dot counts by its centre: Flat's end dot hangs half over the box's edge by design.
            (x0, x1) = (*x, *x);
        }
        if let Figure::Line { points, .. } = shape {
            let b = span(points, 0.0);
            (x0, x1) = (b.0, b.2);
        }
        out = Some(match out {
            None => (x0, x1),
            Some((a, b)) => (a.min(x0), b.max(x1)),
        });
    }
    out
}

fn fox() -> Rgba {
    rgb(0xff7a3d)
}

fn track() -> Rgba {
    rgb(0x2a3039)
}

/// Box widths: whole numbers of every look's cell (120, 96, 240), and widths that are not.
fn widths() -> Vec<f32> {
    let mut out: Vec<f32> = (44..=150).map(|w| w as f32).collect();
    out.extend([61.5, 77.25, 85.3, 96.25, 113.7, 120.5, 131.5, 240.0, 292.0]);
    out
}

/// The charts drawn about a centre, each with numbers that make its flat picture its own mirror.
fn rings(share: f32) -> Vec<(&'static str, Box<dyn Chart>)> {
    vec![
        ("ticks", Box::new(TickRing::new(share, fox(), track()))),
        (
            "dial",
            Box::new(Dial::new(vec![share; 12], fox(), fox(), track())),
        ),
        (
            "orbit",
            Box::new(Orbit::new(
                vec![
                    Orbiter {
                        ms: Some(150.0),
                        load: 0.6
                    };
                    8
                ],
                300.0,
                fox(),
                fox(),
                fox(),
                track(),
            )),
        ),
        (
            "burst",
            Box::new(Burst::new(
                (0..8)
                    .map(|i| Spoke {
                        angle: i as f32 / 8.0,
                        length: 0.9,
                        color: fox(),
                        loud: false,
                    })
                    .collect(),
                fox(),
                track(),
            )),
        ),
        (
            "hex-ring",
            Box::new(HexMeter::ring(1, 2, share).ink(MeterInk::Ramp(vec![fox()]))),
        ),
        (
            "hex-spiral",
            Box::new(HexMeter::spiral(2, share).ink(MeterInk::Ramp(vec![fox()]))),
        ),
        ("gauge", Box::new(Gauge::new(share, fox(), track()))),
        ("arc", Box::new(ArcGauge::new(share, vec![fox()], track()))),
        (
            "radar",
            Box::new(Radar::new(vec![60.0; 6], (0.0, 100.0), fox(), track())),
        ),
        (
            "radar5",
            Box::new(Radar::new(vec![80.0; 5], (0.0, 100.0), fox(), track())),
        ),
    ]
}

/// The charts drawn across a box, each with numbers that read the same from either end.
fn rows() -> Vec<(&'static str, Box<dyn Chart>)> {
    let rise: Vec<f32> = (0..20)
        .map(|i| 20.0 + 70.0 * (std::f32::consts::PI * i as f32 / 39.0).sin())
        .collect();
    let hill: Vec<f32> = rise.iter().chain(rise.iter().rev()).copied().collect();
    let steps: Vec<f32> = [
        10.0, 40.0, 70.0, 100.0, 55.0, 25.0, 25.0, 55.0, 100.0, 70.0, 40.0, 10.0,
    ]
    .to_vec();
    let heat: Vec<f32> = (0..3)
        .flat_map(|r| {
            (0..10).map(move |c| ((c as f32 - 4.5).abs() / 4.5 + r as f32 * 0.1).min(1.0))
        })
        .collect();
    vec![
        (
            "spark",
            Box::new(Sparkline::new(hill.clone(), (0.0, 100.0), fox())),
        ),
        (
            "dots",
            Box::new(DotGrid::new(
                2,
                5,
                vec![0.5, 0.25, 0.75, 0.25, 0.5, 0.25, 1.0, 0.5, 1.0, 0.25],
                track(),
                fox(),
            )),
        ),
        ("histo", Box::new(Histo::new(steps.clone(), fox(), track()))),
        (
            "spike",
            Box::new(SpikeBars::new(steps.clone(), 100.0, fox())),
        ),
        (
            "step-area",
            Box::new(StepArea::new(steps.clone(), (0.0, 100.0), fox())),
        ),
        (
            "split",
            Box::new(Split::new(
                [0.1, 0.9, 0.5]
                    .map(|at| Notch {
                        at,
                        above: true,
                        flagged: false,
                    })
                    .to_vec(),
                fox(),
                fox(),
                fox(),
                track(),
            )),
        ),
        (
            "swarm",
            Box::new(Swarm::new(
                vec![SwarmRow {
                    samples: vec![0.1, 0.3, 0.7, 0.9],
                    within: fox(),
                    over: fox(),
                }],
                (0.0, 1.0),
                track(),
            )),
        ),
        (
            "tracks",
            Box::new(Swimlanes::new(
                vec![Lane {
                    spans: vec![(0.1, 0.4), (0.6, 0.9)],
                    color: fox(),
                    muted: false,
                }],
                (0.0, 1.0),
                track(),
                track(),
            )),
        ),
        (
            "hex-bar",
            Box::new(HexMeter::bar(5, 1, 1.0).ink(MeterInk::Ramp(vec![fox()]))),
        ),
        (
            "hexbin",
            Box::new(
                HexBin::points(
                    vec![(0.25, 0.5), (0.75, 0.5)],
                    Axis::linear(0.0, 1.0),
                    Axis::linear(0.0, 1.0),
                )
                .cell(7.0),
            ),
        ),
        ("bars", Box::new(Bars::new(steps, 100.0, fox()))),
        ("heat", Box::new(Heat::new(3, 10, heat, track(), fox()))),
        (
            "plot",
            Box::new(Plot {
                x: (0.0, 39.0),
                y: (0.0, 100.0),
                series: vec![Series {
                    points: hill
                        .iter()
                        .enumerate()
                        .map(|(i, v)| (i as f32, *v))
                        .collect(),
                    color: fox(),
                    width: 1.6,
                }],
                guides: Vec::new(),
                marks: Vec::new(),
            }),
        ),
        // Eight pips: a row that fits the narrowest box of the sweep (24 pips and their gaps are wider than 44 px
        // in every look, Flat included).
        ("pips", Box::new(Pips::new(1.0, 8, fox(), track()))),
    ]
}

/// A dithered chart's outline: for each column of cells, its top cell (one rect a column, in one colour).
fn outline(shapes: &[Figure]) -> Vec<Figure> {
    let mut tops: Vec<(f32, f32, f32, f32)> = Vec::new();
    for shape in shapes {
        if let Figure::Rect { x, y, w, h, .. } = shape {
            match tops.iter_mut().find(|t| (t.0 - x).abs() < 0.01) {
                Some(top) if top.1 > *y => top.1 = *y,
                Some(_) => {}
                None => tops.push((*x, *y, *w, *h)),
            }
        }
    }
    tops.into_iter()
        .map(|(x, y, w, h)| Figure::Rect {
            x,
            y,
            w,
            h,
            color: fox(),
            radius: 0.0,
        })
        .collect()
}

/// The first few failures as one message, and how many there were.
fn said(failures: &[String]) -> String {
    format!(
        "{} failures, the first: {}",
        failures.len(),
        failures
            .iter()
            .filter({
                let mut seen = std::collections::HashSet::new();
                move |failure| seen.insert(failure.split_whitespace().take(2).collect::<Vec<_>>())
            })
            .take(100)
            .cloned()
            .collect::<Vec<_>>()
            .join(" | ")
    )
}

#[test]
fn a_chart_drawn_about_a_centre_is_its_own_mirror_in_every_cell_look() {
    let mut failures = Vec::new();
    for share in [0.0, 1.0] {
        for (name, chart) in rings(share) {
            for look in CELL_LOOKS {
                if name.starts_with("radar") && look == PaintMode::Ascii {
                    // The ASCII radar is a bar per axis, read left to right: not a picture about a centre.
                    continue;
                }
                for w in widths() {
                    for h in [w, (w * 0.8).round(), w + 7.0] {
                        let mut shapes = chart.shapes(look, w, h);
                        // An LED's bloom marks the value's end, which at 1 is the ring's right end: not part of
                        // the ring's shape.
                        if matches!(name, "gauge" | "arc") {
                            shapes.retain(|s| !matches!(s, Figure::Dot { r, .. } if *r > 3.0));
                        }
                        if shapes.is_empty() {
                            failures.push(format!("{name} {look:?} share {share} {w}x{h}: empty"));
                            continue;
                        }
                        let odd = unmirrored(&shapes, w, cell(look) / 2.0);
                        if !odd.is_empty() {
                            failures.push(format!(
                                "{name} {look:?} share {share} {w}x{h}: {} of {} marks have no mirror, e.g. {:?}",
                                odd.len(),
                                shapes.len(),
                                (odd[0].x0, odd[0].y0, odd[0].x1, odd[0].y1)
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", said(&failures));
}

#[test]
fn a_cell_looks_grid_is_centred_on_the_box() {
    // The ink's left and right margins are the same, give or take the seam a cell keeps on its right (1 px at most).
    let mut failures = Vec::new();
    let charts = rows().into_iter().chain(rings(1.0));
    for (name, chart) in charts {
        for look in CELL_LOOKS {
            for w in widths() {
                let h = if name == "gauge" || name.starts_with("radar") {
                    w
                } else {
                    64.0
                };
                let shapes = chart.shapes(look, w, h);
                let Some((left, right)) = edges(&shapes) else {
                    failures.push(format!("{name} {look:?} {w}x{h}: nothing drawn"));
                    continue;
                };
                let (l, r) = (left, w - right);
                if (l - r).abs() > 1.01 {
                    failures.push(format!(
                        "{name} {look:?} {w}x{h}: {l:.2} px left, {r:.2} px right"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", said(&failures));
}

#[test]
fn every_look_reaches_flats_left_and_right_edges_within_a_cell() {
    let mut failures = Vec::new();
    for (name, chart) in rows() {
        for w in widths() {
            let h = 64.0;
            let (fl, fr) = edges(&chart.shapes(PaintMode::Flat, w, h)).expect("flat draws");
            for look in PaintMode::ALL {
                if (name == "heat" || name == "pips") && look == PaintMode::DotMatrix {
                    // One LED a cell (a pip), in its middle: the margin is half a cell of the data, not of the look.
                    continue;
                }
                let Some((l, r)) = edges(&chart.shapes(look, w, h)) else {
                    failures.push(format!("{name} {look:?} {w}x{h}: nothing drawn"));
                    continue;
                };
                // The hex family draws one LED per hex; its centre sits up to a hex radius inside
                // Flat's edge. Check those centres against the data geometry, not a uniform LED grid.
                let c = match (look, name) {
                    (PaintMode::DotMatrix, "hex-bar") => {
                        HexMeter::bar(5, 1, 1.0).layout(w, h).size.0
                    }
                    (PaintMode::DotMatrix, "hexbin") => 7.0,
                    _ => cell(look),
                };
                if (l - fl).abs() > c + 0.01 || (r - fr).abs() > c + 0.01 {
                    failures.push(format!(
                        "{name} {look:?} {w}x{h}: {l:.2}..{r:.2}, flat {fl:.2}..{fr:.2}"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", said(&failures));
}

#[test]
fn numbers_that_read_the_same_from_either_end_draw_a_mirrored_chart() {
    // Pixel blocks, LEDs and glyphs are placed by rule alone, so the whole picture mirrors; the dither's grain is
    // free (blue noise), so the dither is held by its outline: each column's top cell. (The dithered heat map is
    // Flat's cells with a free grain in each, so there is no outline to hold.)
    let mut failures = Vec::new();
    for (name, chart) in rows() {
        for look in CELL_LOOKS {
            for w in widths() {
                let h = 64.0;
                if name == "heat" && look == PaintMode::Dither {
                    continue;
                }
                let mut shapes = chart.shapes(look, w, h);
                if look == PaintMode::Dither && name != "split" {
                    shapes = outline(&shapes);
                }
                let odd = unmirrored(&shapes, w, cell(look) / 2.0);
                if !odd.is_empty() {
                    failures.push(format!(
                        "{name} {look:?} {w}x{h}: {} of {} marks have no mirror, e.g. {:?} {:?}",
                        odd.len(),
                        shapes.len(),
                        (odd[0].x0, odd[0].y0, odd[0].x1, odd[0].y1),
                        odd[0].text
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", said(&failures));
}

/// How many marks in the full ink sit left of, on and right of the box's centre line.
fn lit_sides(shapes: &[Figure], w: f32, ink: Rgba) -> (usize, usize, usize) {
    let (mut left, mut mid, mut right) = (0, 0, 0);
    for m in shapes.iter().map(mark) {
        if m.color != tint(ink) || m.kind == 4 {
            continue;
        }
        let c = (m.x0 + m.x1) / 2.0;
        if (c - w / 2.0).abs() < 0.75 {
            mid += 1;
        } else if c < w / 2.0 {
            left += 1;
        } else {
            right += 1;
        }
    }
    (left, mid, right)
}

#[test]
fn a_rings_lit_share_is_the_values_share_on_both_sides() {
    let mut failures = Vec::new();
    for look in [PaintMode::Dither, PaintMode::DotMatrix, PaintMode::Pixel] {
        for w in widths() {
            let ticks = |share| {
                lit_sides(
                    &TickRing::new(share, fox(), track()).shapes(look, w, w),
                    w,
                    fox(),
                )
            };
            let count = ticks(1.0);
            assert_eq!(ticks(0.0), (0, 0, 0), "ticks {w} {look:?}");
            assert!(
                count.0 > 0 && count.0 == count.2,
                "ticks {w} {look:?}: {count:?}"
            );
            assert_eq!(
                ticks(0.5),
                (0, 0, count.2),
                "ticks from noon clockwise {w} {look:?}"
            );
            let at = |share: f32| {
                lit_sides(
                    &Gauge::new(share, fox(), track()).shapes(look, w, w),
                    w,
                    fox(),
                )
            };
            let (none, half, all) = (at(0.0), at(0.5), at(1.0));
            // Nothing lit at 0; at 1 the two sides hold the same count; at a half the lit cells are the left side's
            // (and the centre line's), every one of them.
            if none != (0, 0, 0) {
                failures.push(format!("gauge {look:?} {w}: lit at 0: {none:?}"));
            }
            if all.0 != all.2 || all.0 == 0 {
                failures.push(format!(
                    "gauge {look:?} {w}: at 1 the sides differ: {all:?}"
                ));
            }
            if half.0 != all.0 || half.2 != 0 {
                failures.push(format!(
                    "gauge {look:?} {w}: at a half {half:?} of {all:?} lit"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", said(&failures));
}

/// The chart x look table: for each chart and look, the worst left and right margin difference, the worst distance
/// from Flat's edges and how many box sizes drew an unmirrored picture.
#[test]
fn look_fit_table() {
    use std::{fmt::Write, fs, path::PathBuf};
    const FILE: &str = "gpui-charts-look-fit.md";
    let mut table = String::from("# Chart look fit\n\n\
Generated by `look_fit_table` in `gpui-charts/src/chart/look_fit_tests.rs`. Run the charts library tests with `VULPINE_NATIVE_GATE_OUT` set and copy this file from the output after reviewing changes.\n\n\
116 widths (44–150 px by ones, seven fractional widths, 240 and 292); rows at 64 px high, radial plots square. Worst absolute distances in logical pixels; dot and stroke centres, excluding the hex halo and CRT raster. Mirror compares marks to within half a cell (dithered rows: their top contour). The table also reports intentional asymmetry: Flat and CRT accents, endpoint blooms, free heat grain and the ASCII radar readout. ASCII ring readouts and one-LED-per-datum heat, hex and pip rows do not trace the Flat outline.\n\n\
| Chart | Look | Sizes | Margin difference (px) | Distance from Flat (px) | Sizes not mirrored |\n\
|---|---|---:|---:|---:|---:|\n");
    let all = rows()
        .into_iter()
        .map(|c| (c, false))
        .chain(rings(1.0).into_iter().map(|c| (c, true)));
    for ((name, chart), ring) in all {
        for look in PaintMode::ALL {
            let (mut diff, mut from_flat, mut odd, mut n) = (0.0f32, 0.0f32, 0, 0);
            for w in widths() {
                let h = if ring { w } else { 64.0 };
                let mut shapes = chart.shapes(look, w, h);
                let flat = edges(&chart.shapes(PaintMode::Flat, w, h));
                let (Some((l, r)), Some((fl, fr))) = (edges(&shapes), flat) else {
                    continue;
                };
                n += 1;
                diff = diff.max((l - (w - r)).abs());
                from_flat = from_flat.max((l - fl).abs()).max((r - fr).abs());
                if look == PaintMode::Dither && !ring && name != "split" {
                    shapes = outline(&shapes);
                }
                if !unmirrored(&shapes, w, cell(look) / 2.0).is_empty() {
                    odd += 1;
                }
            }
            assert_eq!(n, widths().len(), "{name} {look:?}: missing pictures");
            writeln!(
                table,
                "| {name} | {look:?} | {n} | {diff:.2} | {from_flat:.2} | {odd} |"
            )
            .unwrap();
        }
    }
    // Keep the public crate independent of the checkout layout. A native gate run can publish
    // straight to its receipts directory; a standalone test writes a local copy instead.
    #[cfg(target_os = "macos")]
    let requested = vulpine_gpui_gate::gate::capture_root();
    #[cfg(not(target_os = "macos"))]
    let requested: Option<PathBuf> = None;
    let out = requested.unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"));
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join(FILE), table).unwrap();
}

/// A ring's cells as a picture in text (`#` lit, `+` dim, `.` empty), for looking at a band without a window.
#[test]
#[ignore = "prints a ring's cells; run by name with --nocapture"]
fn ring_art() {
    for (look, c) in [
        (PaintMode::Pixel, look::PIXEL),
        (PaintMode::Dither, look::DITHER_CELL),
    ] {
        for (w, share) in [(72.0, 0.92), (78.0, 0.48), (85.0, 0.0)] {
            println!("gauge {look:?} {w} share {share}");
            let shapes = Gauge::new(share, fox(), track()).shapes(look, w, w);
            let n = (w / c).ceil() as usize + 1;
            let mut grid = vec![vec!['.'; n]; n];
            for s in &shapes {
                if let Figure::Rect { x, y, color, .. } = s {
                    let (gx, gy) = ((x / c).round() as usize, (y / c).round() as usize);
                    if gx < n && gy < n {
                        grid[gy][gx] = if *color == fox() { '#' } else { '+' };
                    }
                }
            }
            for row in grid {
                println!("{}", row.into_iter().collect::<String>());
            }
        }
    }
}

#[path = "narrow_fidelity_tests.rs"]
mod narrow_fidelity;

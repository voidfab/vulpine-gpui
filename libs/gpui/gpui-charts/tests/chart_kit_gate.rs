//! The kit charts' native gate: `vulpine_gpui_charts::chart::gallery::ChartGallery` drawn headless on Metal, one
//! capture per look in the Fox tokens (the default) and the flat look in the Slate tokens, held against the blessed set
//! `tests/visual/kit-charts/metal-darwin` (suite `native-kit-charts`). Each state is a fresh window, so no focus ring
//! rides into the pixels; the tree test presses the look buttons by role and name.
//!
//! Drawn, not blank: each capture holds far more pixels in the token file's line color than the words in that color
//! alone paint (a chart node left unsized draws nothing and the words still pass a baseline; this catches it).
//!
//! the native gate runs it with the kit's other gate tests; `VULPINE_NATIVE_GATE=update` blesses the set (refused under
//! CI). The captures land in `.t/native-gate/native-kit-charts`.

mod common;

use std::path::PathBuf;

use vulpine_gpui_charts::chart::gallery::ChartGallery;
use vulpine_gpui_components::gpui::{AnyWindowHandle, AppContext, WindowHandle};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_gate::gate::{out_dir, BaselinePolicy, BaselineSet, Headless, Outcome};
use vulpine_gpui_looks::paint::PaintMode;

const WIDTH: f32 = 1200.0;
const HEIGHT: f32 = 760.0;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn open(
    gate: &mut Headless,
    look: PaintMode,
    tokens: &'static str,
) -> (WindowHandle<Root>, AnyWindowHandle) {
    let handle = gate
        .open("vulpine · kit charts", WIDTH, HEIGHT, move |window, cx| {
            let gallery = cx.new(|_| ChartGallery::new(look, tokens));
            cx.new(|cx| Root::new(gallery, window, cx))
        })
        .expect("the chart gallery opens headless");
    (handle, handle.into())
}

/// The fewest pixels (at scale 2) in the line color a state with its charts drawn holds; the words in that color (the
/// big number and two percentages) paint about 1,500; the leanest drawn state (dot matrix) about 12,900.
const MIN_LINE_PIXELS: usize = 8_000;

/// The token file's chart line color as 8-bit RGB (its `chart.line` token).
fn line_color(tokens: &str) -> [u8; 3] {
    let theme = vulpine_gpui_components::theme::Theme::named(tokens).expect("a shipped token file");
    let c = vulpine_gpui_components::theme::hex(&theme.chart.line);
    [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8)
}

/// The states: every look in Fox, and flat in Slate (the side-by-side a Looks page keeps).
fn states() -> Vec<(String, PaintMode, &'static str)> {
    let mut states: Vec<(String, PaintMode, &'static str)> = PaintMode::ALL
        .into_iter()
        .map(|look| (format!("{}@1200", look.key()), look, "fox"))
        .collect();
    states.push(("flat-slate@1200".into(), PaintMode::Flat, "slate"));
    states
}

#[test]
fn every_look_matches_its_baseline() {
    let policy = BaselinePolicy::from_env().expect("VULPINE_NATIVE_GATE");
    let mut set = BaselineSet::open(
        crate_dir().join("tests/visual/kit-charts/metal-darwin"),
        out_dir(
            std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
            "native-kit-charts",
        ),
        "native-kit-charts",
        policy,
    )
    .expect("the set opens");
    let mut gate = common::kit_headless();
    let mut findings = Vec::new();
    for (name, look, tokens) in states() {
        let (_, window) = open(&mut gate, look, tokens);
        let shot = gate.capture(window).expect("capture");
        assert_eq!(shot.dimensions(), (2400, 1520), "{name}: scale 2");
        let line = line_color(tokens);
        let inked = shot
            .pixels()
            .filter(|p| {
                let d = |i: usize| (p.0[i] as i32 - line[i] as i32).abs();
                d(0) + d(1) + d(2) <= 60
            })
            .count();
        eprintln!("{name}: {inked} pixels in the line color");
        if inked < MIN_LINE_PIXELS {
            findings.push(format!(
                "{name}: {inked} pixels in the line color (under {MIN_LINE_PIXELS}): the charts did not draw"
            ));
        }
        match set.apply(&name, &shot) {
            Ok(Outcome::Matched(c)) => eprintln!("{name}: matched ({} pixels moved)", c.differing),
            Ok(other) => eprintln!("{name}: {other:?}"),
            Err(e) => findings.push(e),
        }
    }
    if let Err(e) = set.finish() {
        findings.push(e);
    }
    assert!(
        findings.is_empty(),
        "visual findings:\n{}",
        findings.join("\n")
    );
}

/// Every chart is a named image that says its point, every look and token button is named, and a press by role and
/// name changes the look (the words and the numbers stay).
#[test]
fn the_charts_are_named_images_and_the_look_buttons_reach_the_view() {
    let mut gate = common::kit_headless();
    let (handle, window) = open(&mut gate, PaintMode::Flat, "fox");
    let tree = gate.tree(window).expect("a tree");
    let images: Vec<_> = tree
        .preorder()
        .into_iter()
        .filter(|n| n.role == "Image")
        .collect();
    assert_eq!(
        images.len(),
        7,
        "spark, bars, heat, three gauges and the plot"
    );
    for image in &images {
        assert!(image.named(), "an unnamed chart");
        assert!(
            image.value.as_deref().is_some_and(|v| !v.is_empty()),
            "{:?} says nothing",
            image.label
        );
    }
    assert_eq!(tree.unnamed_controls(), Vec::<String>::new());
    let before = tree.names();

    gate.activate(window, "Button", "Draw in Dither")
        .expect("Draw in Dither");
    let look = gate
        .app()
        .read_window(&handle, |root, cx| {
            root.read(cx)
                .view()
                .clone()
                .downcast::<ChartGallery>()
                .ok()
                .map(|g| g.read(cx).look())
        })
        .unwrap();
    assert_eq!(look, Some(PaintMode::Dither));
    let after = gate.tree(window).unwrap();
    let image_names = |t: &vulpine_gpui_gate::gate::Tree| -> Vec<(Option<String>, Option<String>)> {
        t.preorder()
            .into_iter()
            .filter(|n| n.role == "Image")
            .map(|n| (n.label.clone(), n.value.clone()))
            .collect()
    };
    assert_eq!(
        image_names(&tree),
        image_names(&after),
        "a look changes no words"
    );
    assert_eq!(before.len(), after.names().len());
    assert!(gate.activate(window, "Button", "Draw in Sepia").is_err());
}

// ------------------------------------------------------------------------------------------------ the look sheet

/// p50 and p95 of `ms` (sorted in place).
fn p50_p95(ms: &mut [f64]) -> (f64, f64) {
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q).round() as usize];
    (at(0.50), at(0.95))
}

/// The look sheet. Not a gate (ignored; run by name): every look's gallery capture written as `<look>.png`, and
/// `look-times.jsonl`, one line per look: the CPU frame (layout, paint and the charts' shapes, `Headless::draw`) and
/// the Metal render plus readback (`Headless::capture`) over 300 frames, p50 and p95 in ms, and the charts' shapes
/// alone (the painter's own cost at the gallery's sizes) with their count by kind. The folder is the gate's out folder
/// (`VULPINE_NATIVE_GATE_OUT`, else `.t/native-gate`) `look-sheet`.
#[test]
#[ignore = "the look sheet: run by name (the before and after)"]
fn look_sheet() {
    use std::io::Write as _;
    use std::time::Instant;
    use vulpine_gpui_charts::chart::bars::Bars;
    use vulpine_gpui_charts::chart::gallery::{
        sample_events, sample_hours, sample_legs, SAMPLE_HEALTH,
    };
    use vulpine_gpui_charts::chart::gauge::Gauge;
    use vulpine_gpui_charts::chart::heat::Heat;
    use vulpine_gpui_charts::chart::spark::Sparkline;
    use vulpine_gpui_charts::chart::Chart;
    use vulpine_gpui_components::look::Figure;

    let dir = out_dir(
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
        "look-sheet",
    );
    std::fs::create_dir_all(&dir).expect("the sheet folder");
    let frames = 300;
    let fox = vulpine_gpui_components::theme::rgb(0xff7a3d);
    let (rows, cols, cells) = sample_events();
    let charts: Vec<(&str, Box<dyn Chart>, f32, f32)> = vec![
        (
            "spark",
            Box::new(Sparkline::new(sample_legs(), (0.0, 2600.0), fox).guide(1300.0, fox)),
            900.0,
            72.0,
        ),
        (
            "bars",
            Box::new(Bars::new(sample_hours(), 45.0, fox).lit(19, fox)),
            900.0,
            72.0,
        ),
        (
            "heat",
            Box::new(Heat::new(
                rows,
                cols,
                cells,
                vulpine_gpui_components::theme::rgb(0x171b21),
                fox,
            )),
            1300.0,
            108.0,
        ),
        (
            "gauge",
            Box::new(Gauge::new(
                SAMPLE_HEALTH[0].1,
                fox,
                vulpine_gpui_components::theme::rgb(0x2a3039),
            )),
            88.0,
            88.0,
        ),
    ];
    let mut lines = std::fs::File::create(dir.join("look-times.jsonl")).expect("the times file");
    let mut gate = common::kit_headless();
    for look in PaintMode::ALL {
        let (_, window) = open(&mut gate, look, "fox");
        let shot = gate.capture(window).expect("capture");
        std::fs::write(
            dir.join(format!("{}.png", look.key())),
            vulpine_gpui_gate::gate::encode_png(&shot).expect("png"),
        )
        .expect("write the capture");
        for _ in 0..20 {
            gate.draw(window).expect("warm draw");
        }
        let mut draw_ms = Vec::with_capacity(frames);
        let mut render_ms = Vec::with_capacity(frames);
        for _ in 0..frames {
            let t = Instant::now();
            gate.draw(window).expect("draw");
            draw_ms.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            let _ = gate.capture(window).expect("capture");
            render_ms.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let mut shapes_ms = Vec::with_capacity(frames);
        let mut kinds = [0usize; 5];
        for i in 0..frames {
            let t = Instant::now();
            let mut all = Vec::new();
            for (_, chart, w, h) in &charts {
                all.extend(chart.shapes(look, *w, *h));
            }
            shapes_ms.push(t.elapsed().as_secs_f64() * 1e3);
            if i == 0 {
                for s in &all {
                    kinds[match s {
                        Figure::Line { .. } => 0,
                        Figure::Area { .. } => 1,
                        Figure::Rect { .. } => 2,
                        Figure::Dot { .. } => 3,
                        Figure::Text { .. } => 4,
                    }] += 1;
                }
            }
        }
        let (d50, d95) = p50_p95(&mut draw_ms);
        let (r50, r95) = p50_p95(&mut render_ms);
        let (s50, s95) = p50_p95(&mut shapes_ms);
        let line = format!(
            "{{\"look\":\"{}\",\"frames\":{frames},\"draw_ms\":[{d50:.3},{d95:.3}],\"render_readback_ms\":[{r50:.3},{r95:.3}],\"shapes_ms\":[{s50:.4},{s95:.4}],\"shapes\":{{\"line\":{},\"area\":{},\"rect\":{},\"dot\":{},\"text\":{}}}}}",
            look.key(),
            kinds[0],
            kinds[1],
            kinds[2],
            kinds[3],
            kinds[4]
        );
        eprintln!("{line}");
        writeln!(lines, "{line}").expect("a times line");
    }
}

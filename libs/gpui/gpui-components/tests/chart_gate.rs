//! The shader charts' visual states: `vulpine_gpui_components::view3d::chart` drawn off screen, one capture per kind it
//! draws (the forecast and heatmap, and card.v1 `chart.v1` bars side by side and stacked, lines, an area, steps and a
//! 120-point sparkline), held against the blessed set `tests/visual/chart/metal-darwin` (suite `native-kit-chart`, the
//! native gate's manifest shape). A chart is a CAMetalLayer the headless GPUI gate cannot see, so its pixels are read
//! here, on a wgpu device of its own with no window ([`Gpu::headless`]), at the size the conversation window draws it
//! (a 340-point plot at 2x), drawn whole (Reduce Motion's one frame).
//!
//! Besides the baselines:
//!
//! - **one pipeline per device and format**: every chart here draws on one device, which compiles the chart program
//!   once ([`Gpu::pipelines_compiled`] is 1 after nine charts); a second format compiles a second, and only once;
//! - **at rest**: each kind wipes in (a frame asked for at its start) and then answers [`Wake::Idle`], so a view of
//!   it presents 0 frames until its window asks again;
//! - **drawn, not blank**: the lit bar is in the accent and the sparkline's line in series 0's color.
//!
//! the native gate runs it with the kit's other gate tests; `VULPINE_NATIVE_GATE=update` blesses the set (refused under
//! CI). The captures land in `.t/native-gate/native-kit-chart`.

use std::path::PathBuf;

use vulpine_gpui_components::view3d::chart::{
    self, ChartBody, ChartScene, Day, Mark, PlotColors, Tiling, UnitPlot, Unveil, INTRO_S,
};
use vulpine_gpui_gate::gate::{out_dir, BaselinePolicy, BaselineSet, Outcome};
use vulpine_gpui_surface::offscreen;
use vulpine_gpui_surface::{wgpu, Gpu, Wake, FORMAT};

/// The conversation window's plot (a 440-point window's card, its axis column taken), points, and the scale.
const PLOT_W: u32 = 340;
const PLOT_H: u32 = 132;
const SCALE: f32 = 2.0;

fn crate_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Graphite's colors (native-cards' look: well, hairline, ink, quiet, the temperature ramp, the heat ramp, mark and
/// the series).
fn graphite() -> PlotColors {
    let rgb = PlotColors::rgb;
    PlotColors {
        ground: rgb(0x16181b),
        grid: rgb(0x2a2d32),
        ink: rgb(0xeceef1),
        quiet: rgb(0x8d929b),
        cool: rgb(0x6aa8ff),
        mild: rgb(0x5ee0ac),
        warm: rgb(0xff7468),
        empty: rgb(0x24272b),
        heat: rgb(0xff9f43),
        mark: rgb(0x4a4e55),
        series: [
            rgb(0xff9f43),
            rgb(0xc4c8cf),
            rgb(0x8d929b),
            rgb(0x4a4e55),
            rgb(0x4a4e55),
            rgb(0x4a4e55),
        ],
    }
}

/// `values` on an axis from 0 to `top`, in the plot's unit.
fn unit(values: &[f32], top: f32) -> Vec<f32> {
    values.iter().map(|v| v / top).collect()
}

fn plot(mark: Mark, series: &[&[f32]], top: f32) -> UnitPlot {
    let count = series[0].len();
    UnitPlot {
        mark,
        count,
        tops: series.iter().flat_map(|s| unit(s, top)).collect(),
        floors: vec![0.0; series.len() * count],
        stacked: false,
        highlight: None,
        forecast: None,
        threshold: None,
        band: None,
        ticks: vec![0.0, 0.25, 0.5, 0.75, 1.0],
    }
}

/// Series on one another: each top is the sum so far, each floor the sum before it.
fn stacked(mark: Mark, series: &[&[f32]], top: f32) -> UnitPlot {
    let mut p = plot(mark, series, top);
    let count = p.count;
    let mut below = vec![0.0f32; count];
    let mut tops = Vec::new();
    let mut floors = Vec::new();
    for s in series {
        for (i, v) in s.iter().enumerate() {
            floors.push(below[i] / top);
            below[i] += v;
            tops.push(below[i] / top);
        }
    }
    p.tops = tops;
    p.floors = floors;
    p.stacked = true;
    p
}

/// The states: (name, chart, height in points).
fn states() -> Vec<(&'static str, ChartBody, u32)> {
    // the golden forecast
    let days = [
        (18.0, 7.0, 0.0),
        (21.0, 9.0, 0.0),
        (19.0, 8.0, 0.1),
        (15.0, 5.0, 0.4),
        (16.0, 6.0, 0.8),
    ]
    .into_iter()
    .map(|(high, low, rain)| Day { high, low, rain })
    .collect();
    // the golden steps (chart-bar.json): 0..15k, the goal at 8,000, Saturday lit
    let mut bars = plot(
        Mark::Bar,
        &[&[6100.0, 7400.0, 5200.0, 9800.0, 8800.0, 12100.0, 4300.0]],
        15000.0,
    );
    bars.highlight = Some(5);
    bars.threshold = Some(8000.0 / 15000.0);
    bars.ticks = vec![0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0];
    let mut grouped = plot(
        Mark::Bar,
        &[&[12.0, 15.0, 9.0, 14.0, 11.0], &[8.0, 10.0, 7.0, 12.0, 9.0]],
        20.0,
    );
    grouped.forecast = Some(3);
    let stack = stacked(
        Mark::Bar,
        &[
            &[3.0, 4.0, 2.0, 5.0, 4.0, 6.0],
            &[2.0, 2.0, 3.0, 2.0, 3.0, 2.0],
            &[1.0, 2.0, 1.0, 1.0, 2.0, 2.0],
        ],
        12.0,
    );
    // the golden highs and lows (chart-line.json): 0..25 °C, the forecast from Tuesday
    let mut line = plot(
        Mark::Line,
        &[&[18.0, 21.0, 19.0, 15.0, 16.0], &[7.0, 9.0, 8.0, 5.0, 6.0]],
        25.0,
    );
    line.forecast = Some(1);
    let mut area = stacked(
        Mark::Area,
        &[
            &[2.0, 3.0, 4.0, 3.5, 5.0, 6.0, 5.5, 7.0],
            &[1.0, 1.5, 1.0, 2.0, 2.5, 2.0, 3.0, 2.5],
        ],
        10.0,
    );
    area.band = Some((0.4, 0.6));
    let mut step = plot(
        Mark::Step,
        &[&[2.0, 2.0, 5.0, 5.0, 3.0, 7.0, 7.0, 6.0, 4.0, 4.0, 8.0, 6.0]],
        10.0,
    );
    step.highlight = Some(10);
    // a sparkline's 120 points (the gateway's most after LTTB), a day's load
    let wave: Vec<f32> = (0..120)
        .map(|i| {
            let t = i as f32 / 119.0;
            0.5 + 0.3 * (t * 9.0).sin() + 0.12 * (t * 37.0).sin() + 0.05 * (t * 91.0).cos()
        })
        .collect();
    let mut sparkline = plot(Mark::Line, &[&wave], 1.0);
    sparkline.ticks = vec![0.0, 0.5, 1.0];
    vec![
        ("forecast", ChartBody::Forecast(days), 124),
        (
            "heatmap",
            ChartBody::Heatmap {
                rows: 3,
                cols: 6,
                values: vec![
                    0.0, 0.33, 0.5, 0.17, 0.0, 0.33, 0.17, 0.5, 1.0, 0.67, 0.33, 0.0, 0.0, 0.17,
                    0.33, 0.5, 0.17, 0.0,
                ],
                peak: Some(8),
            },
            45,
        ),
        ("bars", ChartBody::Plot(bars), PLOT_H),
        ("bars-grouped", ChartBody::Plot(grouped), PLOT_H),
        ("bars-stacked", ChartBody::Plot(stack), PLOT_H),
        ("line", ChartBody::Plot(line), PLOT_H),
        ("area", ChartBody::Plot(area), PLOT_H),
        ("step", ChartBody::Plot(step), PLOT_H),
        ("sparkline", ChartBody::Plot(sparkline), 64),
    ]
}

/// How many pixels are within 24 of `rgb` on every channel.
fn near(rgba: &[u8], rgb: [f32; 4]) -> usize {
    let want = [rgb[0], rgb[1], rgb[2]].map(|c| (c * 255.0).round() as i32);
    rgba.as_chunks::<4>()
        .0
        .iter()
        .filter(|p| (0..3).all(|k| (i32::from(p[k]) - want[k]).abs() <= 24))
        .count()
}

/// A deliberately scoped reference check, not approval of changed Cartesian baselines.
/// Always compare; this test cannot bless an image through an environment variable.
#[test]
fn weather_and_heat_still_match_the_accepted_reference_images() {
    let mut set = BaselineSet::open(
        crate_dir().join("tests/visual/chart/metal-darwin"),
        out_dir(
            std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
            "native-kit-chart-references",
        ),
        "native-kit-chart",
        BaselinePolicy::Check {
            tolerance: vulpine_gpui_gate::gate::Tolerance::GATE,
        },
    )
    .expect("accepted reference set opens");
    let gpu = Gpu::headless().expect("a Metal device");
    for (name, chart, height) in states()
        .into_iter()
        .filter(|(name, _, _)| matches!(*name, "forecast" | "heatmap"))
    {
        let size = (
            (PLOT_W as f32 * SCALE) as u32,
            (height as f32 * SCALE) as u32,
        );
        let mut scene = ChartScene::new(
            &gpu,
            FORMAT,
            chart,
            graphite(),
            Tiling::default(),
            Unveil::Still,
        );
        let picture = offscreen::render(&gpu, &mut scene, size, SCALE, 0.0).expect("drawn");
        assert_eq!(picture.wake, Wake::Idle);
        let image = image::RgbaImage::from_raw(size.0, size.1, picture.rgba).expect("picture");
        let outcome = set
            .apply(&format!("{name}@{PLOT_W}"), &image)
            .expect("reference matches");
        assert!(
            matches!(outcome, Outcome::Matched(_)),
            "{name}: {outcome:?}"
        );
        eprintln!("{name}: {outcome:?}");
    }
    // Do not finish a nine-state suite after this explicitly two-state comparison.
}

#[test]
fn the_charts_match_their_baselines_share_one_pipeline_and_rest() {
    let policy = BaselinePolicy::from_env().expect("VULPINE_NATIVE_GATE");
    let mut set = BaselineSet::open(
        crate_dir().join("tests/visual/chart/metal-darwin"),
        out_dir(
            std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
            "native-kit-chart",
        ),
        "native-kit-chart",
        policy,
    )
    .expect("the set opens");
    let gpu = Gpu::headless().expect("a Metal device");
    let palette = graphite();
    let mut findings = Vec::new();
    for (name, chart, height) in states() {
        assert!(chart.check().is_ok(), "{name}: {:?}", chart.check());
        let size = (
            (PLOT_W as f32 * SCALE) as u32,
            (height as f32 * SCALE) as u32,
        );
        // at rest: the wipe asks for frames, then the chart answers Idle and draws no more
        let mut moving = ChartScene::new(
            &gpu,
            FORMAT,
            chart.clone(),
            palette,
            Tiling::default(),
            Unveil::Intro,
        );
        let first = offscreen::render(&gpu, &mut moving, size, SCALE, 10.0).expect("drawn");
        let rested =
            offscreen::render(&gpu, &mut moving, size, SCALE, 10.0 + INTRO_S).expect("drawn");
        if first.wake != Wake::Frame || rested.wake != Wake::Idle {
            findings.push(format!(
                "{name}: the wipe answered {:?} then {:?} (Frame, then Idle)",
                first.wake, rested.wake
            ));
        }
        // the state: drawn whole in one frame (Reduce Motion), held against its baseline
        let mut still = ChartScene::new(
            &gpu,
            FORMAT,
            chart.clone(),
            palette,
            Tiling::default(),
            Unveil::Still,
        );
        let picture = offscreen::render(&gpu, &mut still, size, SCALE, 0.0).expect("drawn");
        if picture.wake != Wake::Idle {
            findings.push(format!("{name}: a still chart answered {:?}", picture.wake));
        }
        match name {
            "bars" => {
                let lit = near(&picture.rgba, palette.series[0]);
                if lit < 400 {
                    findings.push(format!("bars: {lit} pixels of the lit bar's accent"));
                }
            }
            "sparkline" => {
                let drawn = near(&picture.rgba, palette.series[0]);
                if drawn < 300 {
                    findings.push(format!("sparkline: {drawn} pixels of its line"));
                }
            }
            _ => {}
        }
        let shot = image::RgbaImage::from_raw(size.0, size.1, picture.rgba).expect("a picture");
        let state = format!("{name}@{PLOT_W}");
        match set.apply(&state, &shot) {
            Ok(Outcome::Matched(c)) => eprintln!("{state}: matched ({} pixels moved)", c.differing),
            Ok(other) => eprintln!("{state}: {other:?}"),
            Err(e) => findings.push(e),
        }
    }
    // one pipeline for every chart on the device; a second format compiles a second, once
    let compiled = gpu.pipelines_compiled();
    eprintln!("chart pipelines compiled on one device for 18 scenes: {compiled}");
    if compiled != 1 {
        findings.push(format!(
            "{compiled} pipelines compiled for one program and format (one per device)"
        ));
    }
    let _ = chart::pipeline(&gpu, wgpu::TextureFormat::Rgba8Unorm);
    let _ = chart::pipeline(&gpu, wgpu::TextureFormat::Rgba8Unorm);
    if gpu.pipelines_compiled() != 2 {
        findings.push(format!(
            "{} pipelines after a second format asked twice (2)",
            gpu.pipelines_compiled()
        ));
    }
    if let Err(e) = set.finish() {
        findings.push(e);
    }
    assert!(
        findings.is_empty(),
        "chart findings:\n{}",
        findings.join("\n")
    );
}

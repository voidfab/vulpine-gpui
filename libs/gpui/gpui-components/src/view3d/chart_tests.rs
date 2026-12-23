//! The chart's own cases: the buffer, the uniforms, the motion and the program (moved out of `chart.rs` to keep it
//! under its line ceiling).

use super::*;

#[test]
fn cold_compile_inserts_a_unique_executable_nonce() {
    let first = cold_source(71);
    let second = cold_source(72);
    assert_ne!(first, SHADER);
    assert_ne!(first, second);
    assert!(first.contains("u.a.x < -71.0"));
    assert!(second.contains("u.a.x < -72.0"));
    assert!(!first.contains("return plot_px(p);"));
}

fn week() -> Vec<Day> {
    [(18.0, 7.0, 0.0), (21.0, 9.0, 0.0), (15.0, 5.0, 0.8)]
        .into_iter()
        .map(|(high, low, rain)| Day { high, low, rain })
        .collect()
}

fn palette() -> PlotColors {
    PlotColors {
        ground: PlotColors::rgb(0x131416),
        grid: PlotColors::rgb(0x25272b),
        ink: PlotColors::rgb(0xeceef1),
        quiet: PlotColors::rgb(0x9b9fa8),
        cool: PlotColors::rgb(0x6aa8ff),
        mild: PlotColors::rgb(0x5ee0ac),
        warm: PlotColors::rgb(0xff7468),
        empty: PlotColors::rgb(0x2d3035),
        heat: PlotColors::rgb(0x5ee0ac),
        mark: PlotColors::rgb(0x3a3d43),
        series: [
            PlotColors::rgb(0x5ee0ac),
            PlotColors::rgb(0xc4c8cf),
            PlotColors::rgb(0x9b9fa8),
            PlotColors::rgb(0x3a3d43),
            PlotColors::rgb(0x3a3d43),
            PlotColors::rgb(0x3a3d43),
        ],
    }
}

fn steps() -> UnitPlot {
    UnitPlot {
        mark: Mark::Bar,
        count: 3,
        tops: vec![0.4, 0.8, 0.2],
        floors: vec![0.0; 3],
        stacked: false,
        highlight: Some(1),
        forecast: Some(2),
        threshold: Some(0.5),
        band: None,
        ticks: vec![0.0, 0.5, 1.0],
    }
}

#[test]
fn a_plot_packs_its_tops_floors_and_ticks_and_says_its_mark() {
    let plot = steps();
    let chart = ChartBody::Plot(plot.clone());
    assert_eq!(chart.kind(), "bar");
    assert!(chart.check().is_ok());
    assert_eq!(
        pack(&chart),
        vec![0.4, 0.8, 0.2, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0]
    );
    let u = uniform_floats(&chart, &palette(), Tiling::default(), (600, 264), 2.0, 1.0);
    assert_eq!(&u[..4], &[600.0, 264.0, 1.0, 3.0]);
    assert_eq!(u[8], 2.0, "plot mode");
    // e: one series, bars, side by side, three ticks; f: lit 1, forecast from 2, a slot's 56 %, the threshold
    assert_eq!(&u[48..52], &[1.0, 0.0, 0.0, 3.0]);
    assert_eq!(&u[52..56], &[1.0, 2.0, 0.56, 0.5]);
    assert_eq!(&u[56..60], &[0.0, 0.0, 0.0, 1.0], "no band, a threshold");
    assert_eq!(&u[60..62], &[PLOT_TOP_PT * 2.0, PLOT_BOTTOM_PT * 2.0]);
    assert_eq!(&u[62..64], &[0.0, 0.0], "ordinary plots remain smooth");
    assert_eq!(&u[64..68], &palette().mark);
    assert_eq!(&u[88..92], &palette().series[5]);
    assert_eq!(u[67], 1.0, "ordinary callers retain settled focus");
    let mut spectral = u;
    assert_eq!(spectral[4], 0.);
    enable_spectrum(&mut spectral);
    assert_eq!(spectral[4], 1.);
    spectral[4] = 0.;
    assert_eq!(
        spectral, u,
        "spectrum changes only the unused plot row count"
    );
    let mut faded = u;
    set_focus_opacity(&mut faded, 0.25);
    assert_eq!(faded[67], 0.25);
    faded[67] = u[67];
    assert_eq!(
        faded, u,
        "focus setter must not alter geometry/data/other uniforms"
    );
    let dotted = Tiling {
        dots: Some(Dots::default()),
        ..Tiling::default()
    };
    let mut dotted = uniform_floats(&chart, &palette(), dotted, (600, 264), 2.0, 1.0);
    let settled = dotted;
    set_focus_opacity(&mut dotted, 0.25);
    assert_eq!(&dotted[62..64], &[8.0, 6.0]);
    assert_eq!(dotted[67], 0.25);
    dotted[67] = settled[67];
    assert_eq!(
        dotted, settled,
        "dotted plots keep their grid while fading focus"
    );
    // a forecast's rows say "no plot"
    let u = uniform_floats(
        &ChartBody::Forecast(week()),
        &palette(),
        Tiling::default(),
        (800, 260),
        2.0,
        0.5,
    );
    assert_eq!(&u[52..54], &[-1.0, -1.0]);
    let mut unchanged = u;
    enable_spectrum(&mut unchanged);
    assert_eq!(unchanged, u);
}

#[test]
fn a_plot_the_buffer_cannot_hold_is_refused() {
    let ok = steps();
    let mut wide = ok.clone();
    wide.count = MAX_VALUES + 1;
    wide.tops = vec![0.5; MAX_VALUES + 1];
    wide.floors = vec![0.0; MAX_VALUES + 1];
    assert!(ChartBody::Plot(wide).check().is_err(), "121 values");
    let mut many = ok.clone();
    many.tops = vec![0.5; 3 * (MAX_SERIES + 1)];
    many.floors = many.tops.clone();
    assert!(ChartBody::Plot(many).check().is_err(), "seven series");
    let mut short = ok.clone();
    short.floors.pop();
    assert!(ChartBody::Plot(short).check().is_err(), "a floor short");
    let mut nan = ok.clone();
    nan.threshold = Some(f32::NAN);
    assert!(ChartBody::Plot(nan).check().is_err());
    let mut outside = ok.clone();
    outside.highlight = Some(3);
    assert!(ChartBody::Plot(outside).check().is_err());
    let mut ticks = ok;
    ticks.ticks = vec![0.1; MAX_TICKS + 1];
    assert!(ChartBody::Plot(ticks).check().is_err());
}

#[test]
fn a_plots_words_line_up_with_its_picture() {
    assert_eq!(slot_x(0, 4), 0.125);
    assert_eq!(slot_x(3, 4), 0.875);
    assert_eq!(plot_y(1.0, 132.0), PLOT_TOP_PT);
    assert_eq!(plot_y(0.0, 132.0), 132.0 - PLOT_BOTTOM_PT);
    assert_eq!(bar_share(7), 0.56);
    assert_eq!(bar_share(24), 0.7);
    assert_eq!(bar_share(120), 0.8);
    assert_eq!(Mark::Step.word(), "step");
}

#[test]
fn the_axis_holds_every_day_with_a_margin() {
    let (lo, hi) = temperature_axis(&week());
    assert!(lo < 5.0 && hi > 21.0, "{lo} {hi}");
    // a flat week is still six degrees tall, centered
    let flat = vec![Day {
        high: 10.0,
        low: 10.0,
        rain: 0.0,
    }];
    let (lo, hi) = temperature_axis(&flat);
    assert!((hi - lo - 6.0 * 1.3).abs() < 1e-4);
    assert!(((lo + hi) / 2.0 - 10.0).abs() < 1e-4);
    assert!((celsius(212.0) - 100.0).abs() < 1e-9);
}

#[test]
fn the_buffer_and_the_uniforms_carry_the_chart() {
    let chart = ChartBody::Forecast(week());
    assert_eq!(
        pack(&chart),
        vec![18.0, 7.0, 0.0, 21.0, 9.0, 0.0, 15.0, 5.0, 0.8]
    );
    let u = uniform_floats(&chart, &palette(), Tiling::default(), (800, 260), 2.0, 0.5);
    assert_eq!(&u[..4], &[800.0, 260.0, 0.5, 3.0]);
    assert_eq!(u[8], 0.0, "forecast mode");
    assert_eq!(u[9], -1.0, "no peak");
    assert_eq!(u[10], 2.0, "px per point");
    assert_eq!(&u[12..16], &palette().ground);
    assert_eq!(&u[44..48], &palette().heat);
    let heat = ChartBody::Heatmap {
        rows: 2,
        cols: 3,
        values: vec![0.0, 0.5, 1.0, 0.25, 0.0, 0.75],
        peak: Some(2),
    };
    let u = uniform_floats(&heat, &palette(), Tiling::default(), (600, 120), 2.0, 1.0);
    assert_eq!(u[3], 3.0, "columns");
    assert_eq!(u[4], 2.0, "rows");
    assert_eq!(u[5], 6.0, "a 3 pt gap at 2x");
    assert_eq!((u[8], u[9], u[11]), (1.0, 2.0, 6.0));
    assert_eq!(pack(&heat).len(), 6);
}

#[test]
fn a_chart_the_buffer_cannot_hold_is_refused() {
    assert!(ChartBody::Forecast(week()).check().is_ok());
    assert!(ChartBody::Forecast(vec![]).check().is_err());
    assert!(ChartBody::Forecast(vec![week()[0]; MAX_DAYS + 1])
        .check()
        .is_err());
    let nan = vec![Day {
        high: f32::NAN,
        low: 1.0,
        rain: 0.0,
    }];
    assert!(ChartBody::Forecast(nan).check().is_err());
    let grid = |rows: usize, cols: usize, n: usize, peak| ChartBody::Heatmap {
        rows,
        cols,
        values: vec![0.5; n],
        peak,
    };
    assert!(grid(24, 25, 600, None).check().is_ok());
    assert!(grid(24, 26, 624, None).check().is_err(), "over 600 cells");
    assert!(grid(25, 2, 50, None).check().is_err(), "over 24 rows");
    assert!(grid(2, 3, 5, None).check().is_err(), "a short buffer");
    assert!(grid(2, 3, 6, Some(6)).check().is_err(), "a peak outside");
}

#[test]
fn a_chart_wipes_in_then_rests_and_the_canary_never_does() {
    let start = 10.0;
    assert_eq!(Unveil::Intro.answer(start, start), Wake::Frame);
    assert_eq!(
        Unveil::Intro.answer(start + INTRO_S / 2.0, start),
        Wake::Frame
    );
    assert_eq!(Unveil::Intro.answer(start + INTRO_S, start), Wake::Idle);
    assert_eq!(Unveil::Intro.intro(start, start), 0.0);
    assert_eq!(Unveil::Intro.intro(start + 5.0, start), 1.0);
    assert_eq!(Unveil::Still.answer(start, start), Wake::Idle);
    assert_eq!(Unveil::Still.intro(start, start), 1.0);
    assert_eq!(Unveil::Canary.answer(start + 600.0, start), Wake::Frame);
}

#[test]
fn the_shader_parses() {
    let module = naga_check(SHADER);
    assert!(module.is_ok(), "{module:?}");
}

/// The WGSL through wgpu's own front end (naga), without a device.
fn naga_check(source: &str) -> Result<(), String> {
    let module =
        wgpu::naga::front::wgsl::parse_str(source).map_err(|e| e.emit_to_string(source))?;
    wgpu::naga::valid::Validator::new(
        wgpu::naga::valid::ValidationFlags::all(),
        wgpu::naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map(|_| ())
    .map_err(|e| format!("{e:?}"))
}

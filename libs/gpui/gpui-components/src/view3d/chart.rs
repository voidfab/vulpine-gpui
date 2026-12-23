//! A chart drawn by one fragment shader from a data buffer: a design concept made the kit's, for any
//! window that shows the forecasts and heatmaps the model fills.
//!
//! - **What it draws.** A forecast of one to ten days (the band between the highs and the lows, Catmull-Rom through
//!   the days and colored cold to warm by its temperature, a ring at each day's high and low, a hairline every five
//!   degrees and the frost line when the axis crosses it, the chance of rain as a streaked bar per day) or a heatmap
//!   of up to 24 rows by 48 columns (each cell a rounded tile whose intensity runs continuously from the empty tile to
//!   the look's heat color, the peak in ink with a ring). One full-screen triangle; the data is one storage buffer.
//! - **And a card.v1 `chart.v1` plot** ([`ChartBody::Plot`]): one to six series of up to 120 values as bars (grouped or
//!   stacked, the highlighted one lit, the forecast's hatched), lines, areas or steps (the forecast dashed, series 0
//!   with a glow, an end dot, the highlighted value ringed), over the axis' dashed hairlines, a band, a threshold and
//!   the forecast's hatched zone. The window lays the block out (its view-model's unit box); the shader draws what it
//!   was handed, in the window's look.
//! - **Its words are not here.** Day names, values, axis labels and the reading order are the window's GPUI text
//!   beside the picture: the shader draws no glyph, so a screen reader and a selection see every value. Value `i`'s
//!   center is at `(i + 0.5) / n` of the picture's width ([`slot_x`]), so a row of `n` equal columns under it lines
//!   up, and a plot's value `y` sits [`plot_y`] points from the picture's top, so an axis' labels beside it do.
//! - **One pipeline per device**: the program compiles once per wgpu device and format ([`Gpu::pipeline`]) and every
//!   chart on that device draws with it; each chart's own are its two buffers and its bind group.
//! - **At rest it draws nothing.** The first draw wipes in over [`INTRO_S`] and the scene then answers [`Wake::Idle`]:
//!   a chart at rest presents 0 frames (a resize draws once). A new body moves once, on a layer
//!   ([`ChartView::refresh`]) as in frame ([`super::chart_frame::Reveal`]). [`Unveil::Still`] (Reduce Motion) draws
//!   once; [`Unveil::Canary`] never rests, for an idle test that must catch it.
//! - **In a list.** [`ChartView::element`] is the kit's clipped element ([`View3d::clipped_element`]): a card half
//!   scrolled out shows half its picture, and a window that moves its list hides with [`ChartView::hide`] a view
//!   whose element it no longer lays out.
//! - **Counted.** [`snapshot`] reads the process's charts from any thread (opened, open, frames drawn, how many have
//!   not come to rest), for a window's on-demand journal; nothing counts on a clock.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::{ElementId, Window};

use super::chart_frame::Reveal;
use super::View3d;
use crate::a11y::{Name, Node};
use vulpine_gpui_surface::{profile::Profiled, wgpu, Frame, Gpu, Options, Scene3d, Stats, Wake};

/// The most days a forecast draws (card.v1's `forecast.v1`: 1..=10).
pub const MAX_DAYS: usize = 10;
/// The most cells a heatmap draws (the `heatmap.v1` body: at most 48 x 24 and 600 cells).
pub const MAX_CELLS: usize = 600;
pub const MAX_ROWS: usize = 24;
pub const MAX_COLS: usize = 48;
/// A plot's most series and values per series (card.v1's `chart.v1`: 1..=6 series of 1..=120 values), and the most
/// axis hairlines it draws.
pub const MAX_SERIES: usize = 6;
pub const MAX_VALUES: usize = 120;
pub const MAX_TICKS: usize = 8;
/// Floats in the data buffer: a plot's tops and floors and its ticks (a heatmap's 600 cells fit in it).
pub const DATA_FLOATS: usize = 2 * MAX_SERIES * MAX_VALUES + MAX_TICKS;
/// The first draw's wipe, seconds; then the chart rests.
pub const INTRO_S: f64 = 0.9;
/// Floats in the uniform block (twenty-three vec4s).
pub const UNIFORM_FLOATS: usize = 92;
// The uniform block is whole vec4s, and a heatmap's cells fit the data buffer.
const _: () = assert!(UNIFORM_FLOATS.is_multiple_of(4) && DATA_FLOATS >= MAX_CELLS);
/// A plot's insets, points: its top value (`y` 1) sits this far under the picture's top (room for the highlighted
/// value's ring) and its floor (`y` 0) this far over its bottom.
pub const PLOT_TOP_PT: f32 = 10.0;
pub const PLOT_BOTTOM_PT: f32 = 2.0;
/// The share of its slot a bar takes, by how many values the plot holds (the view-model's widths).
pub fn bar_share(count: usize) -> f32 {
    if count <= 12 {
        0.56
    } else if count <= 40 {
        0.7
    } else {
        0.8
    }
}

/// Where value `i` of `n` is centered, as a fraction of the picture's width (every mark is slotted).
pub fn slot_x(i: usize, n: usize) -> f32 {
    (i as f32 + 0.5) / n.max(1) as f32
}

/// Where a plot's value `y` (its unit: 0 the floor, 1 the top) sits in a picture `height` points tall, points from the
/// picture's top: what an axis' labels beside it line up with.
pub fn plot_y(y: f32, height: f32) -> f32 {
    PLOT_TOP_PT + (1.0 - y) * (height - PLOT_TOP_PT - PLOT_BOTTOM_PT).max(0.0)
}

/// How a plot draws its series (card.v1's `ChartMark`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Bar,
    Line,
    Area,
    Step,
}

impl Mark {
    /// The mark in a word (the chart's kind).
    pub fn word(self) -> &'static str {
        match self {
            Mark::Bar => "bar",
            Mark::Line => "line",
            Mark::Area => "area",
            Mark::Step => "step",
        }
    }

    fn code(self) -> f32 {
        match self {
            Mark::Bar => 0.0,
            Mark::Line => 1.0,
            Mark::Area => 2.0,
            Mark::Step => 3.0,
        }
    }
}

/// A `chart.v1` block laid out in a unit box (the window's view-model does it): every `y` runs 0 (the plot's floor)
/// to 1 (its top), and value `i` sits in slot `i` of `count`.
#[derive(Clone, Debug, PartialEq)]
pub struct UnitPlot {
    pub mark: Mark,
    /// Values per series; every series is as long.
    pub count: usize,
    /// Each value's top, series after series (`series * count` of them): a bar's end, a line's point, a stack's sum.
    pub tops: Vec<f32>,
    /// Each value's floor, in the same order: a bar's or an area's other end (the axis' zero, or the series under it
    /// when stacked). Lines and steps ignore it.
    pub floors: Vec<f32>,
    /// Bars or areas on one another (else bars side by side in their slot).
    pub stacked: bool,
    /// The value drawn lit (a bar in the accent, a ring on a line).
    pub highlight: Option<usize>,
    /// The first forecast value: from it on, bars are hatched and lines dashed over a hatched zone.
    pub forecast: Option<usize>,
    pub threshold: Option<f32>,
    /// (low, high).
    pub band: Option<(f32, f32)>,
    /// The axis' ticks, each drawn as a dashed hairline (at most [`MAX_TICKS`]).
    pub ticks: Vec<f32>,
}

impl UnitPlot {
    /// How many series it draws.
    pub fn series(&self) -> usize {
        self.tops.len() / self.count.max(1)
    }

    fn check(&self) -> Result<(), String> {
        let series = self.series();
        if self.count == 0 || self.count > MAX_VALUES {
            return Err(format!("{} values (1..={MAX_VALUES})", self.count));
        }
        if series == 0
            || series > MAX_SERIES
            || self.tops.len() != series * self.count
            || self.floors.len() != self.tops.len()
        {
            return Err(format!(
                "{} tops and {} floors for {} values a series",
                self.tops.len(),
                self.floors.len(),
                self.count
            ));
        }
        let numbers = self
            .tops
            .iter()
            .chain(&self.floors)
            .chain(&self.ticks)
            .chain(&self.threshold)
            .chain(self.band.iter().flat_map(|(a, b)| [a, b]));
        if numbers.into_iter().any(|v| !v.is_finite()) {
            return Err("a value that is not a number".into());
        }
        if self.ticks.len() > MAX_TICKS {
            return Err(format!("{} ticks (at most {MAX_TICKS})", self.ticks.len()));
        }
        if self.highlight.is_some_and(|i| i >= self.count)
            || self.forecast.is_some_and(|i| i >= self.count)
        {
            return Err("a highlight or forecast outside the values".into());
        }
        Ok(())
    }
}

/// One day of a forecast, in °C; `rain` is the chance of rain, 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Day {
    pub high: f32,
    pub low: f32,
    pub rain: f32,
}

/// What a chart view draws.
#[derive(Clone, Debug, PartialEq)]
pub enum ChartBody {
    /// One to [`MAX_DAYS`] days, in order.
    Forecast(Vec<Day>),
    /// `rows` x `cols` intensities, row by row, each 0..1 of the peak (0 an empty tile); `peak` is the index of the
    /// cell drawn in ink.
    Heatmap {
        rows: usize,
        cols: usize,
        values: Vec<f32>,
        peak: Option<usize>,
    },
    /// A `chart.v1` block's bars, lines, areas or steps.
    Plot(UnitPlot),
}

impl ChartBody {
    /// The chart's kind in a word (the producer thread's name, a log line): a plot says its mark.
    pub fn kind(&self) -> &'static str {
        match self {
            ChartBody::Forecast(_) => "forecast",
            ChartBody::Heatmap { .. } => "heatmap",
            ChartBody::Plot(plot) => plot.mark.word(),
        }
    }

    /// Why the shader cannot draw it, or `Ok`: the buffer's bounds and finite numbers.
    pub fn check(&self) -> Result<(), String> {
        match self {
            ChartBody::Forecast(days) => {
                if days.is_empty() || days.len() > MAX_DAYS {
                    return Err(format!("{} days (1..={MAX_DAYS})", days.len()));
                }
                if days
                    .iter()
                    .any(|d| !(d.high.is_finite() && d.low.is_finite() && d.rain.is_finite()))
                {
                    return Err("a day that is not a number".into());
                }
                Ok(())
            }
            ChartBody::Heatmap {
                rows,
                cols,
                values,
                peak,
            } => {
                if *rows == 0 || *cols == 0 || *rows > MAX_ROWS || *cols > MAX_COLS {
                    return Err(format!("{rows} x {cols} cells"));
                }
                if rows * cols > MAX_CELLS || values.len() != rows * cols {
                    return Err(format!("{} values for {rows} x {cols}", values.len()));
                }
                if values.iter().any(|v| !v.is_finite()) {
                    return Err("a cell that is not a number".into());
                }
                if peak.is_some_and(|p| p >= values.len()) {
                    return Err("the peak is outside the grid".into());
                }
                Ok(())
            }
            ChartBody::Plot(plot) => plot.check(),
        }
    }
}

/// °F as °C (the band is colored by its temperature in °C, whatever the unit).
pub fn celsius(fahrenheit: f64) -> f64 {
    (fahrenheit - 32.0) * 5.0 / 9.0
}

/// The forecast's vertical axis, (bottom, top) in °C: the lowest low to the highest high, at least six degrees
/// tall, with a margin above and below so the rings are not cut.
pub fn temperature_axis(days: &[Day]) -> (f32, f32) {
    let lo = days
        .iter()
        .map(|d| d.low.min(d.high))
        .fold(f32::INFINITY, f32::min);
    let hi = days
        .iter()
        .map(|d| d.low.max(d.high))
        .fold(f32::NEG_INFINITY, f32::max);
    if !lo.is_finite() || !hi.is_finite() {
        return (0.0, 1.0);
    }
    let (lo, hi) = if hi - lo < 6.0 {
        let mid = (lo + hi) / 2.0;
        (mid - 3.0, mid + 3.0)
    } else {
        (lo, hi)
    };
    let pad = (hi - lo) * 0.15;
    (lo - pad, hi + pad)
}

/// The colors a chart draws with, as display bytes (0..1, alpha 1): the window's look, never the shader's choice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlotColors {
    /// The picture's ground (the card's well, so the picture sits in it).
    pub ground: [f32; 4],
    /// Hairlines, separators and rain's baseline.
    pub grid: [f32; 4],
    /// The rings' centers, the wipe's edge, the heatmap's peak.
    pub ink: [f32; 4],
    /// The corner brackets.
    pub quiet: [f32; 4],
    /// The temperature ramp: cold, mild, warm (cold is also rain and the frost line).
    pub cool: [f32; 4],
    pub mild: [f32; 4],
    pub warm: [f32; 4],
    /// A heatmap's empty tile and its full one.
    pub empty: [f32; 4],
    pub heat: [f32; 4],
    /// A plot's plain ink (a single series' bars but the lit one, a forecast's hatch, the floor, a band's edges).
    pub mark: [f32; 4],
    /// A plot's series, in order (series 0 is also the lit bar and the highlighted value's ring).
    pub series: [[f32; 4]; MAX_SERIES],
}

impl PlotColors {
    /// A color from `0xRRGGBB`.
    pub fn rgb(hex: u32) -> [f32; 4] {
        let channel = |shift: u32| ((hex >> shift) & 0xff) as f32 / 255.0;
        [channel(16), channel(8), channel(0), 1.0]
    }
}

/// The tiles' shape, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tiling {
    /// A heatmap tile's corner radius (0: square).
    pub radius: f32,
    /// The gap between tiles (the window's text rows line up with it).
    pub gap: f32,
    /// The chart drawn as a dot matrix (none: smooth).
    pub dots: Option<Dots>,
}

impl Default for Tiling {
    fn default() -> Self {
        Tiling {
            radius: 3.0,
            gap: 3.0,
            dots: None,
        }
    }
}

/// A whole-device-pixel dot grid over the chart's existing marks and colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dots {
    /// From one dot to the next, points (rounded to whole device pixels).
    pub pitch: f32,
    /// A dot's diameter, points (rounded, at least a pixel and at most the pitch).
    pub dot: f32,
}

impl Default for Dots {
    fn default() -> Self {
        Self {
            pitch: 4.0,
            dot: 3.0,
        }
    }
}

/// How a chart moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unveil {
    /// The first draw wipes in over [`INTRO_S`], then the chart rests.
    #[default]
    Intro,
    /// Drawn whole at once (Reduce Motion): one frame, then rest.
    Still,
    /// Never rests: the idle test's canary, which must be caught.
    Canary,
}

impl Unveil {
    /// How far the wipe has run at `now`, for a chart first drawn at `start` (0..1, eased).
    pub fn intro(self, now: f64, start: f64) -> f32 {
        match self {
            Unveil::Intro => {
                let x = ((now - start) / INTRO_S).clamp(0.0, 1.0) as f32;
                x * x * (3.0 - 2.0 * x)
            }
            Unveil::Still | Unveil::Canary => 1.0,
        }
    }

    /// What the scene answers after a frame at `now`: frames while the wipe runs, then rest.
    pub fn answer(self, now: f64, start: f64) -> Wake {
        match self {
            Unveil::Intro if now < start + INTRO_S => Wake::Frame,
            Unveil::Intro | Unveil::Still => Wake::Idle,
            Unveil::Canary => Wake::Frame,
        }
    }
}

/// The data buffer: a forecast's days as (high, low, rain) triples, a heatmap's intensities row by row, or a plot's
/// tops, then its floors, then its ticks.
pub fn pack(chart: &ChartBody) -> Vec<f32> {
    match chart {
        ChartBody::Forecast(days) => days.iter().flat_map(|d| [d.high, d.low, d.rain]).collect(),
        ChartBody::Heatmap { values, .. } => values.clone(),
        ChartBody::Plot(plot) => plot
            .tops
            .iter()
            .chain(&plot.floors)
            .chain(&plot.ticks)
            .copied()
            .collect(),
    }
}

/// A plot's own rows of the uniform block: (series, mark, stacked, ticks), (highlight, forecast, bar share,
/// threshold), (band low, band high, has a band, has a threshold), (the insets, px).
fn plot_rows(plot: Option<&UnitPlot>, scale: f32) -> [[f32; 4]; 4] {
    let Some(p) = plot else {
        return [[0.0; 4], [-1.0, -1.0, 0.0, 0.0], [0.0; 4], [0.0; 4]];
    };
    let index = |i: Option<usize>| i.map_or(-1.0, |i| i as f32);
    let (band, has_band) = p.band.map_or(((0.0, 0.0), 0.0), |b| (b, 1.0));
    [
        [
            p.series() as f32,
            p.mark.code(),
            if p.stacked { 1.0 } else { 0.0 },
            p.ticks.len() as f32,
        ],
        [
            index(p.highlight),
            index(p.forecast),
            bar_share(p.count),
            p.threshold.unwrap_or(0.0),
        ],
        [
            band.0,
            band.1,
            has_band,
            if p.threshold.is_some() { 1.0 } else { 0.0 },
        ],
        [PLOT_TOP_PT * scale, PLOT_BOTTOM_PT * scale, 0.0, 0.0],
    ]
}

/// The uniform block for a `size` pixel picture at `scale` pixels per point, the wipe at `intro`.
pub fn uniform_floats(
    chart: &ChartBody,
    palette: &PlotColors,
    shape: Tiling,
    size: (u32, u32),
    scale: f32,
    intro: f32,
) -> [f32; UNIFORM_FLOATS] {
    let (count, rows, axis, mode, peak) = match chart {
        ChartBody::Forecast(days) => (days.len() as f32, 0.0, temperature_axis(days), 0.0, -1.0),
        ChartBody::Heatmap {
            rows, cols, peak, ..
        } => (
            *cols as f32,
            *rows as f32,
            (0.0, 1.0),
            1.0,
            peak.map_or(-1.0, |p| p as f32),
        ),
        ChartBody::Plot(plot) => (plot.count as f32, 0.0, (0.0, 1.0), 2.0, -1.0),
    };
    let plot = match chart {
        ChartBody::Plot(plot) => Some(plot),
        _ => None,
    };
    let [e, f, g, h] = plot_rows(plot, scale);
    let [s0, s1, s2, s3, s4, s5] = palette.series;
    let mut u = [0.0f32; UNIFORM_FLOATS];
    let head = [
        [size.0 as f32, size.1 as f32, intro, count],
        [rows, shape.gap * scale, axis.0, axis.1],
        [mode, peak, scale, shape.radius * scale],
        palette.ground,
        palette.grid,
        palette.ink,
        palette.quiet,
        palette.cool,
        palette.mild,
        palette.warm,
        palette.empty,
        palette.heat,
        e,
        f,
        g,
        h,
        palette.mark,
        s0,
        s1,
        s2,
        s3,
        s4,
        s5,
    ];
    for (i, v) in head.iter().flatten().enumerate() {
        u[i] = *v;
    }
    // Whole-device-pixel dot pitch and diameter occupy h.zw; zero means smooth.
    if let Some(dots) = shape.dots {
        let pitch = (dots.pitch * scale).round().max(2.0);
        u[62] = pitch;
        u[63] = (dots.dot * scale).round().clamp(1.0, pitch);
    }
    // mark.rgb remains the palette color; its unused alpha carries focus opacity.
    u[67] = 1.0;
    u
}

/// Fade only the plot's focus treatment. Ordinary callers get fully visible focus;
/// the unused mark alpha does not change dot-grid settings, geometry or chart data.
pub fn set_focus_opacity(uniforms: &mut [f32; UNIFORM_FLOATS], opacity: f32) {
    assert!(
        (0.0..=1.0).contains(&opacity),
        "focus opacity must be finite in 0..=1"
    );
    uniforms[67] = opacity;
}

/// Opt a Cartesian plot into spectral ink. The row count is unused for plots;
/// heatmaps keep their actual row count and forecasts retain their own ramp.
pub fn enable_spectrum(uniforms: &mut [f32; UNIFORM_FLOATS]) {
    if uniforms[8] == 2.0 {
        uniforms[4] = 1.0;
    }
}

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_ne_bytes()).collect()
}

/// The process's charts, from any thread.
#[derive(Debug)]
pub struct Counts {
    opened: AtomicU64,
    open: AtomicU64,
    draws: AtomicU64,
    moving: AtomicU64,
}

static COUNTS: Counts = Counts {
    opened: AtomicU64::new(0),
    open: AtomicU64::new(0),
    draws: AtomicU64::new(0),
    moving: AtomicU64::new(0),
};

/// A reading of [`Counts`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Snapshot {
    /// Chart views opened since the process started.
    pub opened: u64,
    /// Chart views open now.
    pub open: u64,
    /// Frames the charts drew (each one presented unless the layer had no drawable).
    pub draws: u64,
    /// Charts whose last answer was a frame (0: every chart rests).
    pub moving: u64,
}

/// The process's charts now.
pub fn snapshot() -> Snapshot {
    Snapshot {
        opened: COUNTS.opened.load(Relaxed),
        open: COUNTS.open.load(Relaxed),
        draws: COUNTS.draws.load(Relaxed),
        moving: COUNTS.moving.load(Relaxed),
    }
}

/// Counts a view open for its life.
struct OpenGuard;

impl OpenGuard {
    fn new() -> OpenGuard {
        COUNTS.opened.fetch_add(1, Relaxed);
        COUNTS.open.fetch_add(1, Relaxed);
        OpenGuard
    }
}

impl Drop for OpenGuard {
    fn drop(&mut self) {
        COUNTS.open.fetch_sub(1, Relaxed);
    }
}

/// Shared material for custom point and radial passes alongside the native plot.
pub const SPECTRUM: &str = include_str!("chart_spectrum.wgsl");
pub(crate) const SHADER: &str = concat!(
    include_str!("chart_spectrum.wgsl"),
    "\n",
    include_str!("chart.wgsl")
);

/// A chart's scene: the device's one chart pipeline, its own uniform block and data buffer, drawn on the view's
/// producer thread (or once by [`vulpine_gpui_surface::offscreen::render`], for a gate).
pub struct ChartScene {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    data: wgpu::Buffer,
    chart: ChartBody,
    palette: PlotColors,
    shape: Tiling,
    /// The motion (the wipe on arrival; a refreshed body's one move, the plan) and the inbox it is fed from.
    reveal: Reveal,
    feed: ChartFeed,
    written: bool,
    moving: bool,
}

/// A chart scene's inbox for a new body: a window hands an open view a refreshed body ([`ChartView::refresh`]) and the
/// scene takes it at its next frame. One of the same shape slides from what the scene shows to it over [`INTRO_S`],
/// eased, then rests; another shape wipes in afresh; Reduce Motion swaps at once ([`super::chart_frame::Reveal`]). The
/// newest body sent wins. The feed also says when the scene took a body ([`ChartFeed::taken_at`], the frame its move
/// starts in), so a host's own motion beside the picture (its words) can run on the picture's clock and end with it.
#[derive(Clone, Debug, Default)]
pub struct ChartFeed {
    next: Arc<Mutex<Option<ChartBody>>>,
    taken: Arc<Mutex<Option<Instant>>>,
}

impl ChartFeed {
    /// `chart` replaces the body the scene ends on, at its next frame.
    pub fn send(&self, chart: ChartBody) {
        if let Ok(mut next) = self.next.lock() {
            *next = Some(chart);
        }
    }

    /// When the scene last took a body sent to it, on the monotonic clock: the frame whose time its move starts at.
    /// `None` before the first.
    pub fn taken_at(&self) -> Option<Instant> {
        *self.taken.lock().ok()?
    }

    fn take(&self) -> Option<ChartBody> {
        let chart = self.next.lock().ok()?.take()?;
        if let Ok(mut taken) = self.taken.lock() {
            *taken = Some(Instant::now());
        }
        Some(chart)
    }
}

struct Gpus {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
    uniforms: wgpu::Buffer,
    data: wgpu::Buffer,
}

/// The name the device's pipeline cache knows the chart program by.
const PIPELINE: &str = "surface3d::chart";

/// The chart program's pipeline on `gpu` for `format`: compiled by the first chart on the device, shared by the rest
/// ([`Gpu::pipeline`]).
pub fn pipeline(gpu: &Gpu, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    gpu.pipeline(PIPELINE, format, compile)
}

/// Compiles the chart program for `format` (the WGSL to Metal and the pipeline): what [`pipeline`] does once per
/// device. A receipt times it against the cached path; a window never calls it.
pub fn compile(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    compile_source(device, format, SHADER.into())
}

/// [`compile`] with `nonce` in the plot dispatch, in a test no picture passes (a width under `-nonce`):
/// the same picture, but a new Metal source, so its compiler service cannot serve the library from its cache (a
/// receipt's cold compile, as after an update; a WGSL comment would not do, naga drops it).
#[doc(hidden)]
pub fn compile_cold(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    nonce: u32,
) -> wgpu::RenderPipeline {
    compile_source(device, format, cold_source(nonce).into())
}

fn cold_source(nonce: u32) -> String {
    let last = "return plot_px(p);";
    assert_eq!(
        SHADER.matches(last).count(),
        1,
        "unique cold-compile dispatch"
    );
    SHADER.replacen(
        last,
        &format!("return plot_px(p) + select(vec3f(0.0), vec3f(1.0), u.a.x < -{nonce}.0);"),
        1,
    )
}

fn compile_source(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    source: std::borrow::Cow<'static, str>,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("chart"),
        source: wgpu::ShaderSource::Wgsl(source),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("chart"),
        layout: None,
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_chart"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// A chart's own resources on `gpu`: the device's pipeline (compiled by the first chart), its two buffers and its
/// bind group.
fn resources(gpu: &Gpu, format: wgpu::TextureFormat) -> Gpus {
    let device = &gpu.device;
    let pipeline = pipeline(gpu, format);
    let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("chart uniforms"),
        size: (UNIFORM_FLOATS * 4) as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let data = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("chart data"),
        size: (DATA_FLOATS * 4) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("chart"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: data.as_entire_binding(),
            },
        ],
    });
    Gpus {
        pipeline,
        bind,
        uniforms,
        data,
    }
}

impl ChartScene {
    /// The scene for `chart` on `gpu` (the device's chart pipeline for `format`, compiled by its first chart). A
    /// window opens it through [`ChartView::open`]; a gate draws it with [`vulpine_gpui_surface::offscreen::render`].
    pub fn new(
        gpu: &Gpu,
        format: wgpu::TextureFormat,
        chart: ChartBody,
        palette: PlotColors,
        shape: Tiling,
        motion: Unveil,
    ) -> ChartScene {
        let g = resources(gpu, format);
        let reveal = Reveal::new(motion, chart.clone());
        let mut scene = ChartScene {
            pipeline: g.pipeline,
            bind: g.bind,
            uniforms: g.uniforms,
            data: g.data,
            chart,
            palette,
            shape,
            reveal,
            feed: ChartFeed::default(),
            written: false,
            moving: false,
        };
        // it draws once its element places it: until it rests it counts as moving
        scene.set_moving(true);
        scene
    }

    /// The scene takes its new bodies from `feed` ([`ChartView::open`] keeps the other end).
    pub fn fed_by(mut self, feed: ChartFeed) -> ChartScene {
        self.feed = feed;
        self
    }

    fn set_moving(&mut self, moving: bool) {
        if self.moving != moving {
            self.moving = moving;
            if moving {
                COUNTS.moving.fetch_add(1, Relaxed);
            } else {
                COUNTS.moving.fetch_sub(1, Relaxed);
            }
        }
    }
}

impl Drop for ChartScene {
    fn drop(&mut self) {
        self.set_moving(false);
    }
}

impl Scene3d for ChartScene {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let now = f.now;
        if let Some(chart) = self.feed.take() {
            self.reveal.refresh(chart, now);
        }
        // a layer draws where it is seen: its first frame since the motion began starts it
        self.reveal.seen(now);
        let step = self.reveal.at(now);
        if step.chart != self.chart {
            self.chart = step.chart;
            self.written = false;
        }
        if !self.written {
            f.gpu
                .queue
                .write_buffer(&self.data, 0, &bytes(&pack(&self.chart)));
            self.written = true;
        }
        let u = uniform_floats(
            &self.chart,
            &self.palette,
            self.shape,
            f.size,
            f.scale,
            step.intro,
        );
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes(&u));
        let [r, g, b, _] = self.palette.ground;
        {
            let mut pass = f.encoder.profiled_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("chart"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(r),
                            g: f64::from(g),
                            b: f64::from(b),
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        COUNTS.draws.fetch_add(1, Relaxed);
        self.set_moving(step.wake != Wake::Idle);
        step.wake
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        let g = resources(gpu, format);
        self.pipeline = g.pipeline;
        self.bind = g.bind;
        self.uniforms = g.uniforms;
        self.data = g.data;
        self.written = false;
        true
    }
}

/// A chart in a window: its surface3d view (a producer thread and a layer on the window's composition) and its
/// place in [`snapshot`]'s count. Drop it, or [`ChartView::remove`] it while its window stays.
pub struct ChartView {
    surface: View3d,
    feed: ChartFeed,
    _open: OpenGuard,
}

impl ChartView {
    /// Opens a chart view in `window` on the shared `gpu` (main thread, outside a frame: a window opens it in a
    /// deferred call). Refuses a chart [`ChartBody::check`] refuses, and a window with no composition or device.
    pub fn open(
        window: &mut Window,
        gpu: Arc<Gpu>,
        chart: ChartBody,
        palette: PlotColors,
        shape: Tiling,
        motion: Unveil,
    ) -> Result<ChartView, String> {
        chart.check()?;
        let options = Options {
            name: format!("chart-{}", chart.kind()),
            ..Options::default()
        };
        let feed = ChartFeed::default();
        let fed = feed.clone();
        let surface = View3d::open_with(window, gpu, options, move |gpu, format| {
            ChartScene::new(gpu, format, chart, palette, shape, motion).fed_by(fed)
        })
        .map_err(|e| e.to_string())?;
        Ok(ChartView {
            surface,
            feed,
            _open: OpenGuard::new(),
        })
    }

    /// `chart` replaces the body the view shows, in place: one of the same shape (a plot's mark, values, series and
    /// ticks; [`super::chart_morph::between`]) moves there once over [`INTRO_S`] and rests, another wipes in afresh,
    /// and under Reduce Motion it is there at once. Refuses a chart [`ChartBody::check`] refuses (the view keeps its
    /// body).
    pub fn refresh(&self, chart: ChartBody) -> Result<(), String> {
        chart.check()?;
        self.feed.send(chart);
        self.surface.request_frame();
        Ok(())
    }

    /// When the scene last took a refreshed body (the frame its move started in; [`ChartFeed::taken_at`]).
    pub fn moved_at(&self) -> Option<Instant> {
        self.feed.taken_at()
    }

    /// The picture's element: a labeled image node, placed clipped to the window's content mask. Size it like any
    /// element; its words go beside it.
    pub fn element(&self, id: impl Into<ElementId>, name: impl Into<Name>) -> Node {
        self.surface.clipped_element(id, name)
    }

    /// How many times the element was laid out.
    pub fn laid_out(&self) -> u64 {
        self.surface.laid_out()
    }

    /// Hides the picture until its element is laid out again.
    pub fn hide(&self) {
        self.surface.hide();
    }

    pub fn shown(&self) -> bool {
        self.surface.shown()
    }

    pub fn stats(&self) -> Stats {
        self.surface.stats()
    }

    /// Stops the view and takes its surface out of the window's composition (main thread).
    pub fn remove(self, window: &mut Window) {
        let ChartView { surface, .. } = self;
        surface.remove(window);
    }
}

#[cfg(all(test, target_os = "macos"))]
#[path = "chart_cost_tests.rs"]
mod cost_tests;

#[cfg(test)]
#[path = "chart_tests.rs"]
mod tests;

// A bar or line chart's body replaced in place moves once on its layer.
#[cfg(test)]
#[path = "chart_refresh_tests.rs"]
mod refresh_tests;

// The dot-matrix chart drawn headless.
#[cfg(test)]
#[path = "chart_dots_tests.rs"]
mod dots_tests;

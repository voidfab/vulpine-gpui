//! The chart foundations' sample page: the four pieces the other charts build on, each live in one
//! panel, so the showcase shows them and the gate films them (`examples/chart-gallery.rs --foundations`,
//! `tests/chart_foundations_gate.rs`):
//!
//! - **series ink** ([`super::ink`]): the shipped series colors as they are and made safe, on a dark card and a light
//!   one, the safe lines at the boosted width;
//! - **tiles that glide** ([`super::glide`]): a treemap whose tile sizes glide to new data and retarget mid-flight;
//! - **bars that grow in** ([`super::reveal`]): a day of event counts revealed front to back;
//! - **a long series** ([`super::interact_plot`]): two 100,000-reading streams drawn at the plot's pixel width, read
//!   and zoomed by the pointer.
//!
//! Time is the page's one [`StepClock`], which both the glide and the reveal read: ticked on the wall clock in a window
//! ([`PageTime::Wall`]: a stall costs one capped step), stepped frame by frame by a gate ([`PageTime::Pinned`]). The
//! page asks a frame only while the glide or the reveal moves ([`super::settle`]); at rest it asks none, and Reduce
//! Motion lands both at once. The numbers are fixed samples, nothing is read.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{div, px, Context, Div, IntoElement, ParentElement, Render, Rgba, Styled, Window};

use super::bars::Bars;
use super::glide::{treemap_items, Approach, GLIDE};
use super::interact::InteractInk;
use super::interact_plot::{InteractivePlot, StreamLine};
use super::reveal::{GrowFront, RAMP};
use super::settle::{ask, StepClock};
use super::treemap::{Item, Treemap};
use super::{chart, ink, Chart};
use crate::plot::stream::Stream;
use crate::plot::Guide;
use vulpine_gpui_components::look::{with_alpha, Figure};
use vulpine_gpui_components::theme::{self, rgb, ChartTokens};
use vulpine_gpui_looks::color::parse;
use vulpine_gpui_looks::paint::PaintMode;

/// The page's size, px.
pub const SIZE: (f32, f32) = (960.0, 620.0);
/// The two cards a chart sits on.
pub const DARK: u32 = 0x0016_1a21;
pub const LIGHT: u32 = 0x00f7_f8fa;
/// Readings per stream on the long-series panel.
pub const READINGS: usize = 100_000;

/// How the page's [`StepClock`] moves: on the wall clock each draw, or only when the caller steps or pins it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageTime {
    Wall,
    Pinned,
}

/// The tile sets the glide moves between.
pub fn tiles(set: usize) -> Vec<Item> {
    let shares: [[f32; 6]; 3] = [
        [34.0, 22.0, 16.0, 12.0, 9.0, 7.0],
        [12.0, 30.0, 8.0, 26.0, 14.0, 10.0],
        [20.0, 10.0, 28.0, 8.0, 22.0, 12.0],
    ];
    let names = ["brain", "speech", "hearing", "tools", "home", "reach"];
    let inks = series_inks();
    names
        .iter()
        .zip(shares[set % shares.len()])
        .enumerate()
        .map(|(i, (name, v))| Item::new(*name, *name, v, inks[i % inks.len()]))
        .collect()
}

/// A day of gateway events by hour.
pub fn events() -> Vec<f32> {
    (0..24)
        .map(|h| {
            let t = h as f32;
            (6.0 + (t * 0.55).sin() * 4.0 + (t * 1.9).cos() * 2.0 + if h == 17 { 9.0 } else { 0.0 })
                .max(0.5)
        })
        .collect()
}

/// The shipped series colors (the default chart tokens), as they are.
pub fn raw_inks() -> Vec<Rgba> {
    ChartTokens::default()
        .series
        .iter()
        .filter_map(|t| parse(t))
        .collect()
}

/// The shipped series colors made safe over both cards.
pub fn series_inks() -> Vec<Rgba> {
    ink::series(&raw_inks(), &[rgb(DARK), rgb(LIGHT)])
}

/// Two long streams: a turn leg's time with slow turns, and a quieter one beneath it.
pub fn streams() -> (Arc<Stream>, Arc<Stream>) {
    let (mut a, mut b) = (
        Stream::with_capacity(READINGS),
        Stream::with_capacity(READINGS),
    );
    for i in 0..READINGS {
        let t = i as f32;
        let slow = if i % 9_973 == 41 { 1_400.0 } else { 0.0 };
        a.push(
            i as f64,
            1_150.0 + (t * 0.000_9).sin() * 260.0 + (t * 0.37).sin() * 60.0 + slow,
        );
        b.push(
            i as f64,
            420.0 + (t * 0.002_1).cos() * 90.0 + (t * 1.3).sin() * 25.0,
        );
    }
    (Arc::new(a), Arc::new(b))
}

/// The page.
pub struct Foundations {
    pub look: PaintMode,
    pub reduce: bool,
    time: PageTime,
    clock: StepClock,
    glide: Approach,
    items: Vec<Item>,
    reveal: GrowFront,
    lines: Vec<StreamLine>,
}

impl Foundations {
    /// The page in `look` on a clock that moves as `time` says, the bars about to grow in and the tiles on their
    /// first set.
    pub fn new(look: PaintMode, time: PageTime) -> Foundations {
        let (a, b) = streams();
        let inks = series_inks();
        Foundations {
            look,
            reduce: false,
            time,
            clock: StepClock::new(),
            glide: Approach::new(),
            items: tiles(0),
            reveal: GrowFront::new(0.0, RAMP, events().len()),
            lines: vec![StreamLine::new(a, inks[0]), StreamLine::new(b, inks[2])],
        }
    }

    /// Under Reduce Motion: every move lands at once.
    pub fn reduced(mut self, reduce: bool) -> Foundations {
        self.reduce = reduce;
        self.reveal = self.reveal.reduced(reduce);
        self
    }

    /// The page's clock: what the glide and the reveal read.
    pub fn clock(&self) -> &StepClock {
        &self.clock
    }

    /// Steps the clock on by a frame of `dt` (cut to its cap, as a stall is); a [`PageTime::Wall`] page also moves
    /// itself each draw.
    pub fn advance(&mut self, dt: Duration) {
        self.clock.advance(dt);
    }

    /// New tile sizes: the tiles glide to them from wherever they stand.
    pub fn set_tiles(&mut self, items: Vec<Item>) {
        self.items = items;
    }

    /// The bars grow in again from nothing.
    pub fn replay(&mut self) {
        self.reveal = GrowFront::new(0.0, RAMP, events().len()).reduced(self.reduce);
    }

    /// Whether the glide or the reveal still moves (as of the last draw).
    pub fn moving(&self) -> bool {
        self.glide.moving() || self.reveal.needs_frame()
    }
}

fn panel(title: &'static str, body: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(12.0))
        .rounded(px(8.0))
        .bg(rgb(DARK))
        .child(
            div()
                .text_size(px(theme::SIZE_SMALL))
                .text_color(rgb(0x00c9_ced8))
                .child(title),
        )
        .child(div().flex_1().child(body))
}

/// The ink panel: each series color as it is (top) and made safe (bottom, at the boosted width), on both cards.
#[derive(Clone)]
struct Swatches {
    raw: Vec<Rgba>,
    safe: Vec<Rgba>,
}

impl Chart for Swatches {
    fn shapes(&self, _look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let half = w / 2.0;
        for (k, ground) in [rgb(DARK), rgb(LIGHT)].into_iter().enumerate() {
            let x0 = k as f32 * half;
            out.push(Figure::Rect {
                x: x0 + 2.0,
                y: 0.0,
                w: half - 4.0,
                h,
                color: ground,
                radius: 6.0,
            });
            let n = self.raw.len().max(1) as f32;
            for (row, (set, width)) in [(&self.raw, 1.0), (&self.safe, ink::stroke(1.0))]
                .into_iter()
                .enumerate()
            {
                for (i, c) in set.iter().enumerate() {
                    let y = h * (0.12 + 0.4 * row as f32) + (h * 0.34) * (i as f32 + 0.5) / n;
                    let wave: Vec<(f32, f32)> = (0..=24)
                        .map(|s| {
                            let x = x0 + 14.0 + (half - 28.0) * s as f32 / 24.0;
                            (x, y + (s as f32 * 0.7 + i as f32).sin() * 2.5)
                        })
                        .collect();
                    out.push(Figure::Line {
                        points: wave,
                        width,
                        color: *c,
                        dashed: false,
                    });
                }
            }
        }
        out
    }
}

impl Render for Foundations {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if self.time == PageTime::Wall {
            self.clock.tick(Instant::now());
        }
        let tiles = treemap_items(
            &mut self.glide,
            &self.items,
            GLIDE,
            &self.clock,
            self.reduce,
        );
        let revealing = self.reveal.step(&self.clock).moving;
        ask(window, tiles.moving || revealing);
        let look = self.look;
        let inks = series_inks();
        let values = events();
        let top = values.iter().copied().fold(1.0, f32::max) * 1.1;
        let bars = Bars::new(self.reveal.grown(&values), top, inks[0]).lit(17, inks[1]);
        let plot_ink = InteractInk {
            crosshair: rgb(0x00e8_eaee),
            brush: with_alpha(inks[0], 0.18),
            tooltip_ground: rgb(0x000b_0d12),
            tooltip_text: rgb(0x00e8_eaee),
        };
        let plot = InteractivePlot::new(
            "foundations-plot",
            "Two long series",
            format!("{READINGS} readings each, every peak kept"),
            look,
            self.lines.clone(),
            (0.0, 3_000.0),
            plot_ink,
        )
        .word(|x, y| format!("#{x:.0}: {y:.0} ms"))
        .guide(Guide::Y(1_300.0, with_alpha(rgb(0x0088_8c96), 0.8)))
        .span(|(a, b)| format!("showing readings {a:.0}\u{2013}{b:.0}"));
        let cell = |el: Div| el.w(px(SIZE.0 / 2.0 - 18.0)).h(px(SIZE.1 / 2.0 - 18.0));
        let says_tiles = format!("{} tiles", tiles.now.len());
        div()
            .size_full()
            .bg(rgb(0x000b_0d12))
            .font_family(theme::SANS)
            .p(px(12.0))
            .flex()
            .flex_wrap()
            .gap(px(12.0))
            .child(cell(panel(
                "Series ink, as shipped and made safe",
                chart(
                    "foundations-ink",
                    "Series ink",
                    "each series color stands 3:1 over a dark and a light card",
                    look,
                    Swatches {
                        raw: raw_inks(),
                        safe: inks.clone(),
                    },
                )
                .size_full(),
            )))
            .child(cell(panel(
                "Tiles glide to new data",
                chart(
                    "foundations-tiles",
                    "Gliding tiles",
                    says_tiles,
                    look,
                    Treemap::new(tiles.now, rgb(0x000b_0d12)),
                )
                .size_full(),
            )))
            .child(cell(panel(
                "Bars grow in, front to back",
                chart(
                    "foundations-bars",
                    "Events by hour",
                    "24 hours of gateway events",
                    look,
                    bars,
                )
                .size_full(),
            )))
            .child(cell(panel("A long series at its pixel width", plot)))
    }
}

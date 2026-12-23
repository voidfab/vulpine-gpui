//! Latency as lanes: one bar per lane, its slow time against its millisecond ceiling, red above it. After flux's
//! DevTools perf lanes (Apache-2.0; the pattern only, re-derived here: a lane per measurement, its tail percentile
//! against a budget ceiling, red past it) and [isonomic-ui](https://github.com/isonomic-org/isonomic-ui)'s latency
//! range (GPL-3.0-or-later; technique only, clean-room: the bar runs from the typical time to the slow one, so a breach
//! reads as color past the line).
//!
//! Library-shaped: plain numbers in ([`Allowance`] is serde-plain, so a card block can carry it later), nothing about what a
//! lane means. Every lane is drawn as a share of its own ceiling on one shared axis, so one dashed line is every lane's
//! ceiling however different their budgets are (50 ms beside 5.5 s).
//!
//! - [`Allowance`]: a label, the slow time, its ceiling and an optional typical time; [`Allowance::over`] is the pure verdict,
//!   the slow time above its ceiling in milliseconds (turn-budget.v1's "above the budget": at the budget is within;
//!   a zero or broken ceiling is unbudgeted, never red), and [`Allowance::ratio`] places the bar.
//! - [`LaneBar`]: one lane's [`Chart`] on an axis of [`span`] ceilings.
//! - [`render_lanes`]: one row per lane (its label, its bar as a named image, its reading), the strip a page draws;
//!   [`render_lanes_sized`] is the same strip with every length times a scale, for a page drawn larger or smaller
//!   than the kit's point sizes.
//!
//! At rest it requests no frame: a static chart, redrawn only when its numbers change.

use gpui::{div, px, AnyElement, IntoElement, ParentElement, Rgba, SharedString, Styled};
use serde::{Deserialize, Serialize};

use super::{chart, Chart};
use crate::tile::TileInk;
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_components::theme;
use vulpine_gpui_looks::paint::PaintMode;

/// Where every lane's ceiling falls on the shared axis (its own ceiling, 1x).
pub const CEILING: f32 = 1.0;
/// The axis shows at least this many ceilings, so a lane at its limit still has room after the line.
pub const SPAN_LEAST: f32 = 1.25;
/// ... and at most this many: a lane further over runs off the right edge (its reading says how far).
pub const SPAN_MOST: f32 = 2.0;
/// The bar's height in its row (px).
pub const BAR_H: f32 = 8.0;
/// A row's height (px) and its label column (px) in [`render_lanes`].
pub const ROW_H: f32 = 22.0;
pub const LABEL_W: f32 = 168.0;
/// The reading column (px).
pub const READING_W: f32 = 132.0;
/// How far [`render_lanes_sized`] scales the strip.
pub const SCALES: (f32, f32) = (0.5, 4.0);

/// The bar's height in a box `h` px tall: [`BAR_H`] in a row of [`ROW_H`] or less (never more than the box), and the
/// same share of a taller row, so a scaled strip's bars grow with its rows.
pub fn bar_height(h: f32) -> f32 {
    (BAR_H * (h / ROW_H).max(1.0)).min(h)
}

/// The scale a strip is drawn at for an asked `scale`: kept inside [`SCALES`], 1 for a number that is none.
pub fn strip_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(SCALES.0, SCALES.1)
    } else {
        1.0
    }
}

/// One measurement against its ceiling, in milliseconds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Allowance {
    pub label: String,
    /// The slow time the ceiling is set for (a p90 or a p95).
    pub tail_ms: f32,
    /// The most `tail_ms` may be.
    pub ceiling_ms: f32,
    /// The typical time (a p50), where the bar starts; none: the bar starts at zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typical_ms: Option<f32>,
}

impl Allowance {
    pub fn new(label: impl Into<String>, tail_ms: f32, ceiling_ms: f32) -> Self {
        Allowance {
            label: label.into(),
            tail_ms,
            ceiling_ms,
            typical_ms: None,
        }
    }

    /// The bar starts at `typical_ms`.
    pub fn typical(mut self, typical_ms: f32) -> Self {
        self.typical_ms = Some(typical_ms);
        self
    }

    /// The ceiling is a positive number of ms.
    pub fn budgeted(&self) -> bool {
        self.ceiling_ms.is_finite() && self.ceiling_ms > 0.0
    }

    fn of_ceiling(&self, ms: f32) -> f32 {
        if self.budgeted() && ms.is_finite() {
            (ms / self.ceiling_ms).max(0.0)
        } else {
            0.0
        }
    }

    /// The slow time as a share of the ceiling (1.0 is at the limit); 0 for an unbudgeted lane or a time that is not
    /// a number.
    pub fn ratio(&self) -> f32 {
        self.of_ceiling(self.tail_ms)
    }

    /// The typical time as a share of the ceiling (0 when there is none).
    pub fn typical_ratio(&self) -> f32 {
        self.typical_ms
            .map_or(0.0, |ms| self.of_ceiling(ms).min(self.ratio()))
    }

    /// Above its ceiling, compared in milliseconds (no ratio, so a lane exactly at its budget is within, as the
    /// contract and the gateway's own verdict say): drawn red.
    pub fn over(&self) -> bool {
        self.budgeted() && self.tail_ms.is_finite() && self.tail_ms > self.ceiling_ms
    }

    /// The lane in words: "3.74 s against a 1.20 s budget, 311 %, over budget".
    pub fn says(&self) -> String {
        if !self.tail_ms.is_finite() {
            return "not measured".into();
        }
        if !self.budgeted() {
            return format!("{}, no budget", seconds(self.tail_ms));
        }
        let verdict = if self.over() {
            "over budget"
        } else {
            "within budget"
        };
        format!(
            "{} against a {} budget, {:.0} %, {verdict}",
            seconds(self.tail_ms),
            seconds(self.ceiling_ms),
            self.ratio() * 100.0
        )
    }
}

/// Milliseconds in words: "840 ms", or "1.42 s" from a second on; a dash for a time that is not a number.
pub fn seconds(ms: f32) -> String {
    if !ms.is_finite() {
        "\u{2013}".into()
    } else if ms < 999.5 {
        format!("{ms:.0} ms")
    } else {
        // Whole hundredths first: 3735 ms is "3.74 s" (a float's 3.735 prints as 3.73).
        let cs = (f64::from(ms) / 10.0).round() as i64;
        format!("{}.{:02} s", cs / 100, cs % 100)
    }
}

/// How many ceilings the shared axis shows for `lanes`: the furthest lane a little past, between [`SPAN_LEAST`] and
/// [`SPAN_MOST`].
pub fn span(lanes: &[Allowance]) -> f32 {
    let furthest = lanes.iter().map(Allowance::ratio).fold(0.0_f32, f32::max);
    (furthest * 1.08).clamp(SPAN_LEAST, SPAN_MOST)
}

/// The lanes' colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tones {
    /// The empty track under a bar.
    pub track: Rgba,
    /// A bar within its budget.
    pub within: Rgba,
    /// A bar above its ceiling (red).
    pub over: Rgba,
    /// The dashed ceiling line.
    pub ceiling: Rgba,
    /// The words.
    pub text: Rgba,
    pub muted: Rgba,
}

impl Tones {
    /// A tile's inks: the chart line within, the error ink over, the budget guide for the ceiling.
    pub fn of(ink: &TileInk) -> Tones {
        Tones {
            track: ink.track,
            within: ink.accent,
            over: ink.alert,
            ceiling: ink.guide,
            text: ink.value,
            muted: ink.muted,
        }
    }
}

/// One lane's bar on an axis of `span` ceilings.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneBar {
    pub lane: Allowance,
    pub span: f32,
    pub tones: Tones,
}

impl LaneBar {
    /// Where `ratio` (ceilings) falls across a `w` px box, clamped to it.
    pub fn x(&self, ratio: f32, w: f32) -> f32 {
        let span = if self.span.is_finite() && self.span > 0.0 {
            self.span
        } else {
            SPAN_LEAST
        };
        (w * ratio / span).clamp(0.0, w)
    }

    /// The bar's color: red above the ceiling.
    pub fn color(&self) -> Rgba {
        if self.lane.over() {
            self.tones.over
        } else {
            self.tones.within
        }
    }
}

impl Chart for LaneBar {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        // Square corners outside Flat: the 1-bit looks lock a square rect to the device pixels.
        let round = |r: f32| if look == PaintMode::Flat { r } else { 0.0 };
        let bh = bar_height(h);
        let y = (h - bh) / 2.0;
        let mut out = vec![Figure::Rect {
            x: 0.0,
            y,
            w,
            h: bh,
            color: self.tones.track,
            radius: round(bh / 2.0),
        }];
        if self.lane.budgeted() {
            if self.lane.tail_ms.is_finite() {
                let (from, to) = (
                    self.x(self.lane.typical_ratio(), w),
                    self.x(self.lane.ratio(), w),
                );
                // At least 2 px, kept inside the box: a typical time equal to the slow one, or both past the axis,
                // still draws.
                let bw = (to - from).max(2.0).min(w);
                let x = from.min(w - bw).max(0.0);
                out.push(Figure::Rect {
                    x,
                    y,
                    w: bw,
                    h: bh,
                    color: self.color(),
                    radius: round(bh / 2.0),
                });
            }
            let at = self.x(CEILING, w);
            out.push(Figure::Line {
                points: vec![(at, 0.0), (at, h)],
                width: 1.0,
                color: self.tones.ceiling,
                dashed: true,
            });
        }
        out
    }
}

/// The strip: one row per lane, its label, its bar (a named image that says the lane) and its reading, on one axis.
pub fn render_lanes(
    id: &str,
    lanes: &[Allowance],
    tones: &Tones,
    look: PaintMode,
) -> Vec<AnyElement> {
    render_lanes_sized(id, lanes, tones, look, 1.0)
}

/// [`render_lanes`] with every length (the rows, the columns, the words and the bars) times `scale`
/// ([`strip_scale`]); 1 is [`render_lanes`] exactly.
pub fn render_lanes_sized(
    id: &str,
    lanes: &[Allowance],
    tones: &Tones,
    look: PaintMode,
    scale: f32,
) -> Vec<AnyElement> {
    render_progress(id, lanes, tones, look, scale, |_| 1.)
}

/// The same strip filling on a caller's linear 0..1 clock per lane. The
/// denominator, accessible reading and printed values never animate.
pub fn render_progress(
    id: &str,
    lanes: &[Allowance],
    tones: &Tones,
    look: PaintMode,
    scale: f32,
    progress: impl Fn(usize) -> f32,
) -> Vec<AnyElement> {
    let k = strip_scale(scale);
    let span = span(lanes);
    lanes
        .iter()
        .enumerate()
        .map(|(i, lane)| {
            let bar = LaneBar {
                lane: lane.clone(),
                span,
                tones: *tones,
            };
            let reading_ink = if lane.over() { tones.over } else { tones.muted };
            let reading: SharedString = if lane.budgeted() {
                format!("{} / {}", seconds(lane.tail_ms), seconds(lane.ceiling_ms)).into()
            } else {
                seconds(lane.tail_ms).into()
            };
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(theme::space::S * k))
                .h(px(ROW_H * k))
                .child(
                    div()
                        .flex_none()
                        .w(px(LABEL_W * k))
                        .overflow_hidden()
                        .text_size(px(theme::SIZE_SMALL * k))
                        .text_color(tones.text)
                        .child(SharedString::from(lane.label.clone())),
                )
                .child(
                    div().flex_1().min_w_0().h(px(ROW_H * k)).child(
                        chart(
                            SharedString::from(format!("{id}-{i}")),
                            format!("{} lane", lane.label),
                            lane.says(),
                            look,
                            Filling(bar, progress(i).clamp(0., 1.)),
                        )
                        .size_full(),
                    ),
                )
                .child(
                    div()
                        .flex_none()
                        .w(px(READING_W * k))
                        .text_size(px(theme::SIZE_SMALL * k))
                        .font_family(theme::MONO)
                        .text_color(reading_ink)
                        .child(reading),
                )
                .into_any_element()
        })
        .collect()
}

struct Filling(LaneBar, f32);

impl Chart for Filling {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let Self(bar, t) = self;
        if *t >= 1. || !bar.lane.budgeted() || !bar.lane.tail_ms.is_finite() || w <= 0. || h <= 0. {
            return bar.shapes(look, w, h);
        }
        let mut current = bar.clone();
        let fill = 1. - (1. - t).powi(3);
        current.lane.tail_ms *= fill;
        current.lane.typical_ms = current.lane.typical_ms.map(|v| v * fill);
        let mut out = current.shapes(look, w, h);
        if look != PaintMode::Flat {
            return out;
        }
        let y = h * 0.5;
        let tip = current.x(current.lane.ratio(), w);
        let color = current.color();
        let energy = (t * 12.).min(1.) * ((1. - t) * 4.).min(1.);
        for (r, a) in [(10., 0.13), (6., 0.30), (2.5, 1.)] {
            if tip >= r && tip + r <= w {
                out.push(Figure::Dot {
                    x: tip,
                    y,
                    r: r.min(y),
                    color: Rgba {
                        a: energy * a,
                        ..if r < 3. { bar.tones.ceiling } else { color }
                    },
                });
            }
        }
        if current.lane.over() {
            let crossing = 1. - (1. - 1. / bar.lane.ratio()).cbrt();
            let phase = ((*t - crossing) / 0.42).clamp(0., 1.);
            let at = bar.x(CEILING, w);
            for j in 0..12 {
                let f = j as f32 / 12.;
                let x = at + (w - at) * (phase - f * 0.25);
                if x >= at && x + 2. <= w && phase < 1. {
                    out.push(Figure::Rect {
                        x,
                        y: 0.,
                        w: 2.,
                        h,
                        radius: 1.,
                        color: Rgba {
                            a: (1. - phase) * (1. - f) * energy,
                            ..color
                        },
                    });
                }
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "budget_tests.rs"]
mod tests;

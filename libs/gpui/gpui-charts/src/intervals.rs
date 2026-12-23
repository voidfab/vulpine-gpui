//! A measured path and its predecessors. Both views are seekable: the owner
//! supplies arrival and attention separately. No clock or model lives here.
use crate::chart::{
    bars::Bars,
    chart, fx,
    tracks::{span_box, Lane, Swimlanes},
    Chart,
};
use gpui::{div, px, Div, ElementId, ParentElement, Rgba, Styled};
use vulpine_gpui_components::{
    look::{with_alpha, Figure},
    theme,
};
use vulpine_gpui_looks::paint::PaintMode;

#[cfg(test)]
#[path = "intervals_tests.rs"]
mod tests;

/// Type, secondary type, background track, recorded data and the pin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimingPalette {
    pub text: Rgba,
    pub secondary: Rgba,
    pub track: Rgba,
    pub data: Rgba,
    pub pin: Rgba,
}

/// A path may overlap or contain zero waits. Never sum its stages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitTrace {
    rows: Vec<(String, u32, u32)>,
    total: u32,
    focus: Option<usize>,
}

impl WaitTrace {
    pub fn new(
        names: &[&str],
        spans: &[(u32, u32)],
        total: u32,
        focus: Option<usize>,
    ) -> Option<Self> {
        if spans.is_empty()
            || names.len() != spans.len()
            || names.iter().any(|s| s.trim().is_empty())
            || spans.iter().any(|&(a, b)| a > b || b > total)
            || focus.is_some_and(|i| i >= spans.len())
        {
            return None;
        }
        let rows = names
            .iter()
            .zip(spans)
            .map(|(name, &(a, b))| ((*name).into(), a, b))
            .collect();
        Some(Self { rows, total, focus })
    }

    pub fn reading(&self) -> String {
        let mut words = self
            .rows
            .iter()
            .map(|(name, a, b)| format!("{name}: {} ms ({a} ms → {b} ms)", b - a))
            .collect::<Vec<_>>();
        words.push(format!("Total: {} ms", self.total));
        words.join("; ")
    }

    /// Time along the highlighted span, not a fraction of the whole plot.
    pub fn head(&self, fraction: f32) -> Option<f32> {
        let (_, a, b) = self.rows[self.focus?];
        (a < b && fraction.is_finite()).then(|| a as f32 + (b - a) as f32 * fraction.clamp(0., 1.))
    }

    fn path(&self, ink: TimingPalette, arrival: f32, attention: Option<f32>) -> Path {
        let head = attention.and_then(|f| self.head(f));
        let lanes = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, (_, a, b))| {
                let selected = self.focus == Some(i);
                Lane {
                    spans: vec![(*a as f32, *b as f32)],
                    color: if selected { ink.pin } else { ink.data },
                    muted: !selected && head.is_some(),
                }
            })
            .collect();
        let full = self.total.max(1) as f32;
        let until = (full * arrival.clamp(0., 1.)).max(head.unwrap_or_default());
        Path {
            lanes: Swimlanes::new(lanes, (0., full), ink.track, ink.secondary).reveal(until),
            scan: self.focus.zip(head),
            ink,
        }
    }

    /// `attention` traces only the named detail, whereas `arrival` reveals
    /// the whole path on first sight. At rest use `1., None`.
    pub fn view(
        &self,
        id: impl Into<ElementId>,
        name: &'static str,
        style: TimingStyle,
        arrival: f32,
        attention: Option<f32>,
    ) -> Div {
        let TimingStyle { scale, ink, mode } = style;
        let row_h = px(26. * scale);
        let plot = self.path(ink, arrival, attention);
        let mut labels = div().flex().flex_col().flex_none();
        let mut readings = div().flex().flex_col().flex_none();
        for (i, (stage, a, b)) in self.rows.iter().enumerate() {
            let selected = self.focus == Some(i);
            let lit = selected && plot.scan.is_some();
            let type_ink = if lit { ink.text } else { ink.secondary };
            let row = || div().h(row_h).flex().items_center();
            labels = labels.child(row().child(style.text(stage.clone(), type_ink)));
            let mut figure = row().justify_end();
            if lit {
                figure = figure.rounded(px(4.)).bg(with_alpha(ink.pin, 0.14));
            }
            readings = readings.child(figure.px(px(3. * scale)).child(style.number(
                format!("{} ms", b - a),
                if selected { ink.text } else { type_ink },
            )));
        }
        let height = row_h * self.rows.len() as f32;
        let trace = chart(id, name, self.reading(), mode, plot)
            .flex_1()
            .min_w_0()
            .h(height);
        div()
            .flex()
            .flex_col()
            .w_full()
            .child(
                div()
                    .flex()
                    .w_full()
                    .gap(px(7. * scale))
                    .child(labels)
                    .child(trace)
                    .child(readings),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .pt(px(6. * scale))
                    .child(style.text("This reply".into(), ink.text))
                    .child(style.number(format!("{} ms", self.total), ink.text)),
            )
    }
}

struct Path {
    lanes: Swimlanes,
    scan: Option<(usize, f32)>,
    ink: TimingPalette,
}

impl Chart for Path {
    fn shapes(&self, mode: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let mut out = self.lanes.shapes(mode, w, h);
        let Some((i, head)) = self.scan else {
            return out;
        };
        let Some(&(start, span)) = self.lanes.cut(&self.lanes.lanes[i], w).first() else {
            return out;
        };
        let (top, height) = self.lanes.lane_box(i, h);
        let (left, top, width, height) = span_box(start, span, top, height);
        let head = self.lanes.x(head, w);
        if head - start < 1. || width <= 4. || height <= 4. {
            return out;
        }
        // Only light the painted span, including during its entrance. Leave
        // one point clear of the antialiased ends. A capsule fits the rounded
        // fill even where its corners curve away from a rectangular clip.
        let y = top + height * 0.5;
        let halo = (height.min(width) * 0.5 - 1.).min(8.5);
        let travel = (width - 2. * (halo + 1.)).max(0.);
        let x = left + 1. + halo + travel * ((head - start) / span).clamp(0., 1.);
        let trail = (x - 32.).max(left + 1.);
        for (size, opacity) in [(1.5, 0.18), (0.82, 0.32), (0.28, 1.)] {
            let radius = (size * halo * 0.5).min((x - trail) * 0.5);
            out.push(Figure::Rect {
                x: trail,
                y: y - radius,
                w: x - trail + radius,
                h: radius * 2.,
                radius,
                color: with_alpha(self.ink.text, opacity),
            });
        }
        out.extend(fx::bloom(x, y, halo / fx::BLOOM_EXTENT, self.ink.text, 0.9));
        out
    }
}

/// A fixed time axis, earlier to later, pinned measurement at the right.
/// Reveal by rank rather than scaling lengths through unobserved values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedHistory {
    values: Vec<u32>,
}

impl PinnedHistory {
    pub fn new(pin: u32, newest_first: &[u32]) -> Option<Self> {
        if newest_first.is_empty() {
            return None;
        }
        let values = newest_first.iter().rev().copied().chain([pin]).collect();
        Some(Self { values })
    }

    pub fn chronological(&self) -> &[u32] {
        &self.values
    }
    pub fn domain(&self) -> u32 {
        self.values.iter().copied().max().unwrap_or_default()
    }
    pub fn revealed(&self, fraction: f32) -> usize {
        // Each reading enters at the midpoint of its allotted beat. Even
        // one prior reply gets a visible hold before the animation parks.
        1 + ((self.values.len() - 1) as f32 * fraction.clamp(0., 1.)).round() as usize
    }
    pub fn reading(&self) -> String {
        let last = self.values.len() - 1;
        self.values
            .iter()
            .enumerate()
            .map(|(i, ms)| {
                if i == last {
                    format!("This reply: {ms} ms")
                } else {
                    format!("{} earlier: {ms} ms", last - i)
                }
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    pub fn view(
        &self,
        id: impl Into<ElementId>,
        name: &'static str,
        style: TimingStyle,
        arrival: f32,
    ) -> Div {
        let TimingStyle { ink, mode, scale } = style;
        let last = self.values.len() - 1;
        let hidden = self.values.len() - self.revealed(arrival);
        let bars = Bars::new(
            self.values.iter().map(|&v| v as f32).collect(),
            self.domain().max(1) as f32,
            ink.data,
        )
        .lit(last, ink.pin);
        let plot = History { bars, hidden, ink };
        let axis = |left, right| {
            div()
                .flex()
                .w_full()
                .justify_between()
                .child(style.text(left, ink.secondary))
                .child(style.number(right, ink.text))
        };
        div()
            .flex()
            .flex_col()
            .w_full()
            .gap(px(5. * scale))
            .child(axis(
                "Time to playback".into(),
                format!("{} ms", self.domain()),
            ))
            .child(
                chart(id, name, self.reading(), mode, plot)
                    .w_full()
                    .h(px(87. * scale)),
            )
            .child(axis(
                format!("{last} earlier"),
                format!("This reply · {} ms", self.values[last]),
            ))
    }
}

struct History {
    bars: Bars,
    hidden: usize,
    ink: TimingPalette,
}

impl Chart for History {
    fn shapes(&self, mode: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w < 2. || h < 2. {
            return Vec::new();
        }
        let last = self.bars.values.len() - 1;
        let (x, y, bw, _) = self.bars.bar(last, w, h);
        let mut out = vec![Figure::Line {
            points: vec![(0., h - 0.5), (w, h - 0.5)],
            width: 1.,
            dashed: false,
            color: self.ink.secondary,
        }];
        out.extend(self.bars.shapes_from(self.hidden, mode, w, h));
        for i in self.hidden..last {
            if self.bars.values[i] == 0. {
                let (left, _, width, _) = self.bars.bar(i, w, h);
                out.push(Figure::Line {
                    points: vec![(left, h - 1.), (left + width, h - 1.)],
                    width: 2.,
                    dashed: false,
                    color: self.ink.data,
                });
            }
        }
        let y = y.clamp(1., h - 1.);
        out.push(Figure::Line {
            points: vec![(0., y), (x, y)],
            width: 1.,
            dashed: true,
            color: self.ink.pin,
        });
        out.push(Figure::Line {
            points: vec![(x, y), (x + bw, y)],
            width: 2.,
            dashed: false,
            color: self.ink.text,
        });
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimingStyle {
    ink: TimingPalette,
    mode: PaintMode,
    scale: f32,
}

impl TimingStyle {
    pub fn new(ink: TimingPalette) -> Self {
        Self {
            ink,
            mode: PaintMode::Flat,
            scale: 1.,
        }
    }

    pub fn scaled(self, mode: PaintMode, scale: f32) -> Self {
        Self {
            mode,
            scale,
            ..self
        }
    }

    fn text(self, text: String, ink: Rgba) -> Div {
        div()
            .text_size(px(12. * self.scale))
            .line_height(px(16. * self.scale))
            .text_color(ink)
            .child(text)
    }

    fn number(self, text: String, ink: Rgba) -> Div {
        self.text(text, ink).font_family(theme::MONO)
    }
}

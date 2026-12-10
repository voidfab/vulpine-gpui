//! "Your week in voice": one card of rates and ranges, drawn with the kit's charts in one look. A day's pace (words a
//! minute) as a sparkline, a day's pitch range as a span on a semitone scale, the week's hours as bars with the
//! busiest lit. Numbers in, words the caller's; never a label for how anyone sounds.

use gpui::{div, px, Div, ParentElement, Rgba, Role, Styled};

use crate::chart::bars::Bars;
use crate::chart::spark::Sparkline;
use crate::chart::{chart, Chart};
use vulpine_gpui_components::a11y::{labeled, Node};
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_components::look::{led, with_alpha, DotTune};
use vulpine_gpui_components::theme::{self, hex, Theme};
use vulpine_gpui_looks::paint::PaintMode;

/// A week of aggregates.
#[derive(Clone, Debug, PartialEq)]
pub struct Week {
    /// The days' short names, oldest first.
    pub days: [&'static str; 7],
    /// Words a minute while speaking, per day (0: not heard that day).
    pub pace_wpm: [f32; 7],
    /// The pitch range per day: the 5th and 95th percentile, Hz.
    pub range_hz: [(f32, f32); 7],
    /// Speaking time per hour of the day (any unit: only the shares matter).
    pub hours: [f32; 24],
}

impl Week {
    /// A made-up week (no one's voice): seven days of pace and range, a day's hours peaking mid-morning.
    pub fn sample() -> Week {
        let mut hours = [0.0; 24];
        for (h, v) in hours.iter_mut().enumerate() {
            let h = h as f32;
            let morning = 9.0 * (-((h - 10.0) / 1.6).powi(2)).exp();
            let evening = 5.5 * (-((h - 19.5) / 1.8).powi(2)).exp();
            *v = if (7.0..=23.0).contains(&h) {
                (morning + evening + 0.6).round()
            } else {
                0.0
            };
        }
        Week {
            days: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
            pace_wpm: [148.0, 156.0, 139.0, 162.0, 151.0, 131.0, 144.0],
            range_hz: [
                (98.0, 214.0),
                (104.0, 236.0),
                (95.0, 198.0),
                (101.0, 251.0),
                (99.0, 222.0),
                (92.0, 187.0),
                (97.0, 209.0),
            ],
            hours,
        }
    }

    /// The median day's pace over the days heard.
    pub fn pace_median(&self) -> Option<f32> {
        let mut heard: Vec<f32> = self.pace_wpm.iter().copied().filter(|v| *v > 0.0).collect();
        if heard.is_empty() {
            return None;
        }
        heard.sort_by(f32::total_cmp);
        Some(heard[heard.len() / 2])
    }

    /// The week's widest day as semitones.
    pub fn widest_semitones(&self) -> f32 {
        self.range_hz
            .iter()
            .map(|(lo, hi)| semitones(*lo, *hi))
            .fold(0.0, f32::max)
    }

    /// The median day's range as semitones.
    pub fn range_median_semitones(&self) -> f32 {
        let mut st: Vec<f32> = self
            .range_hz
            .iter()
            .map(|(lo, hi)| semitones(*lo, *hi))
            .collect();
        st.sort_by(f32::total_cmp);
        st[st.len() / 2]
    }

    /// The busiest hour (the first of a tie), or `None` for a silent week.
    pub fn busiest_hour(&self) -> Option<usize> {
        let top = self.hours.iter().copied().fold(0.0, f32::max);
        (top > 0.0).then(|| self.hours.iter().position(|v| *v == top).unwrap_or(0))
    }
}

/// The distance from `lo` to `hi` Hz in semitones (0 for a broken range).
pub fn semitones(lo: f32, hi: f32) -> f32 {
    if lo > 0.0 && hi > lo && hi.is_finite() {
        12.0 * (hi / lo).log2()
    } else {
        0.0
    }
}

/// A day's pitch range as a vertical span per slot, on a semitone scale from `scale.0` to `scale.1` Hz.
#[derive(Clone, Debug, PartialEq)]
pub struct Ranges {
    pub ranges: Vec<(f32, f32)>,
    pub scale: (f32, f32),
    pub color: Rgba,
    pub track: Rgba,
}

impl Ranges {
    fn share(&self, hz: f32) -> f32 {
        let (lo, hi) = self.scale;
        let span = (hi / lo).log2();
        if !(hz > 0.0 && span > 0.0) {
            return 0.0;
        }
        ((hz / lo).log2() / span).clamp(0.0, 1.0)
    }
}

impl Chart for Ranges {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let n = self.ranges.len();
        if n == 0 || w < 1.0 || h < 1.0 {
            return Vec::new();
        }
        let slot = w / n as f32;
        let mut out = Vec::new();
        for (i, (lo, hi)) in self.ranges.iter().enumerate() {
            let cx = (i as f32 + 0.5) * slot;
            let (a, b) = (self.share(*lo), self.share(*hi));
            match look {
                PaintMode::DotMatrix => {
                    let tune = DotTune::DEFAULT;
                    let rows = (h / tune.pitch).floor() as i64;
                    let cols = ((slot * 0.5) / tune.pitch).floor().max(1.0) as i64;
                    let from = (a * (rows - 1) as f32).round() as i64;
                    let to = (b * (rows - 1) as f32).round() as i64;
                    for c in 0..cols {
                        let x = cx + (c as f32 - (cols - 1) as f32 / 2.0) * tune.pitch;
                        for r in 0..rows {
                            let y = h - (r as f32 + 0.5) * tune.pitch;
                            let on = (from..=to).contains(&r);
                            let edge = r == from || r == to;
                            let alpha = if edge {
                                1.0
                            } else if on {
                                0.55
                            } else {
                                tune.off
                            };
                            led(&tune, (x, y), self.color, alpha, false, &mut out);
                        }
                    }
                }
                _ => {
                    let bw = (slot * 0.36).max(2.0);
                    out.push(Figure::Rect {
                        x: cx - bw / 2.0,
                        y: 0.0,
                        w: bw,
                        h,
                        color: self.track,
                        radius: bw / 2.0,
                    });
                    let (top, bottom) = (h * (1.0 - b), h * (1.0 - a));
                    out.push(Figure::Rect {
                        x: cx - bw / 2.0,
                        y: top,
                        w: bw,
                        h: (bottom - top).max(bw),
                        color: self.color,
                        radius: bw / 2.0,
                    });
                }
            }
        }
        out
    }
}

/// The card's colors, from a theme.
struct Ink {
    card: Rgba,
    border: Rgba,
    text: Rgba,
    muted: Rgba,
    track: Rgba,
    accent: Rgba,
}

fn mono(text: impl Into<gpui::SharedString>, size: f32, color: Rgba) -> Div {
    div()
        .font_family(theme::MONO)
        .text_size(px(size))
        .text_color(color)
        .child(text.into())
}

/// The card: a headline row of three numbers, then the three charts, each with its words beside it.
pub fn card(week: &Week, look: PaintMode, accent: Rgba, theme: &Theme) -> Node {
    let (c, k) = (&theme.color, &theme.chart);
    let ink = Ink {
        card: hex(&c.card),
        border: hex(&c.border),
        text: hex(&c.text),
        muted: hex(&c.muted),
        track: hex(&k.track),
        accent,
    };
    let pace = week
        .pace_median()
        .map_or("not heard".to_string(), |v| format!("{v:.0}"));
    let busiest = week
        .busiest_hour()
        .map_or("none".to_string(), |h| format!("{h:02}:00"));
    let range = week.range_median_semitones();
    let stat = |big: String, unit: &'static str, small: &'static str| {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(4.0))
                    .child(div().text_size(px(26.0)).text_color(ink.text).child(big))
                    .child(mono(unit, theme::SIZE_SMALL, ink.muted)),
            )
            .child(mono(small.to_uppercase(), theme::SIZE_TINY, ink.muted))
    };
    let row = |label: &'static str, detail: String, body: Div| {
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(mono(label.to_uppercase(), theme::SIZE_TINY, ink.muted))
                    .child(mono(detail, theme::SIZE_TINY, ink.text)),
            )
            .child(body)
    };
    let top_pace = week.pace_wpm.iter().copied().fold(0.0, f32::max).max(1.0);
    let pace_chart = chart(
        "week-pace",
        "Pace by day",
        format!(
            "median {pace} words a minute, {} to {}",
            week.pace_wpm.iter().copied().fold(f32::MAX, f32::min),
            top_pace
        ),
        look,
        Sparkline::new(week.pace_wpm.to_vec(), (100.0, top_pace + 10.0), ink.accent),
    )
    .h(px(46.0))
    .w_full();
    let ranges = Ranges {
        ranges: week.range_hz.to_vec(),
        scale: (80.0, 320.0),
        color: ink.accent,
        track: ink.track,
    };
    let range_chart = chart(
        "week-range",
        "Pitch range by day",
        format!(
            "median {range:.0} semitones, widest {:.0}",
            week.widest_semitones()
        ),
        look,
        ranges,
    )
    .h(px(70.0))
    .w_full();
    let top_hour = week.hours.iter().copied().fold(0.0, f32::max).max(1.0);
    let mut bars = Bars::new(week.hours.to_vec(), top_hour, with_alpha(ink.accent, 0.55));
    if let Some(h) = week.busiest_hour() {
        bars = bars.lit(h, ink.accent);
    }
    let hours_chart = chart(
        "week-hours",
        "Speaking time by hour",
        format!("busiest hour {busiest}"),
        look,
        bars,
    )
    .h(px(46.0))
    .w_full();
    let days = || {
        div().flex().justify_between().px(px(4.0)).children(
            week.days
                .iter()
                .map(|d| mono(*d, theme::SIZE_TINY, ink.muted)),
        )
    };
    labeled("week-in-voice", Role::Region, "Your week in voice")
        .w(px(420.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .p(px(18.0))
        .rounded(px(14.0))
        .border_1()
        .border_color(ink.border)
        .bg(ink.card)
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(8.0))
                .child(
                    div()
                        .text_size(px(theme::SIZE_TITLE))
                        .child("Your week in voice"),
                )
                .child(mono(
                    look.word().to_lowercase(),
                    theme::SIZE_TINY,
                    ink.muted,
                )),
        )
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .child(stat(pace, "wpm", "median pace"))
                .child(stat(format!("{range:.0}"), "st", "median range"))
                .child(stat(busiest.clone(), "", "busiest hour")),
        )
        .child(row(
            "pace",
            "words a minute".into(),
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(pace_chart)
                .child(days()),
        ))
        .child(row(
            "range",
            "5th to 95th percentile".into(),
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(range_chart)
                .child(days()),
        ))
        .child(row("hours", "00 to 23".into(), div().child(hours_chart)))
}

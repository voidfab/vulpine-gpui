//! Two panels after design references, built from the kit's charts: a health card (an [`ArcGauge`] with its
//! score in the mouth, three [`Pips`] rows, two status rows) and a scorecard (a headline score, a [`Radar`] against a
//! dashed baseline with its axis words around it, three stat cells). One look at a time, a button per look;
//! `examples/chart-gallery.rs --panels` is its window. The numbers are fixed samples.
//!
//! Library-shaped: words and numbers in, the kit's theme tokens for color, nothing read.

use gpui::{
    div, px, Context, Div, FontWeight, IntoElement, ParentElement, Render, Rgba, Role, Styled,
    Window,
};
use gpui_component::Selectable;

use super::arc::ArcGauge;
use super::chart;
use super::pips::Pips;
use super::radar::Radar;
use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_components::elements::{button, toolbar};
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_components::theme::{self, hex, rgb, Theme};
use vulpine_gpui_looks::paint::PaintMode;

/// The health card's sample: a score out of 100, its word, and three rows (label, reading, share, warn share).
pub const SAMPLE_SCORE: f32 = 93.0;
pub const SAMPLE_ROWS: [(&str, &str, f32, f32); 3] = [
    ("CPU", "62%", 0.62, 0.8),
    ("MEMORY", "88%", 0.88, 0.8),
    ("QUEUE DEPTH", "1,204", 0.35, 0.8),
];
/// The scorecard's sample: six axes on a 50..100 scale, this run and the baseline.
pub const SAMPLE_AXES: [(&str, f32, f32); 6] = [
    ("Reasoning", 88.0, 85.0),
    ("Coding", 83.0, 80.0),
    ("Retrieval", 93.0, 90.0),
    ("Safety", 95.0, 94.0),
    ("Latency", 71.0, 68.0),
    ("Cost", 78.0, 76.0),
];

/// The red-amber-green sweep of the health arc.
pub fn health_stops() -> Vec<Rgba> {
    vec![
        rgb(0xef4444),
        rgb(0xf59e0b),
        rgb(0xeab308),
        rgb(0x4ade80),
        rgb(0x2dd4bf),
    ]
}

/// The panels in one look.
pub struct InspoPanels {
    look: PaintMode,
    theme: Theme,
}

impl InspoPanels {
    pub fn new(look: PaintMode) -> Self {
        InspoPanels {
            look,
            theme: Theme::named(theme::DEFAULT_TOKENS).unwrap_or_else(Theme::fox),
        }
    }

    pub fn look(&self) -> PaintMode {
        self.look
    }
}

impl Default for InspoPanels {
    fn default() -> Self {
        InspoPanels::new(PaintMode::Flat)
    }
}

struct Ink {
    page: Rgba,
    card: Rgba,
    well: Rgba,
    border: Rgba,
    text: Rgba,
    muted: Rgba,
    track: Rgba,
    warn: Rgba,
    accent: Rgba,
}

impl Ink {
    fn of(theme: &Theme) -> Self {
        let (c, k) = (&theme.color, &theme.chart);
        Ink {
            page: hex(&c.page),
            card: hex(&c.card),
            well: with_alpha(hex(&c.page), 0.55),
            border: hex(&c.border),
            text: hex(&c.text),
            muted: hex(&c.muted),
            track: hex(&k.track),
            warn: hex(&k.warn),
            accent: rgb(0xa3e635),
        }
    }
}

fn mono(text: impl Into<gpui::SharedString>, size: f32, color: Rgba) -> Div {
    div()
        .font_family(theme::MONO)
        .text_size(px(size))
        .text_color(color)
        .child(text.into())
}

fn caps(text: &str, ink: &Ink) -> Div {
    mono(text.to_uppercase(), theme::SIZE_TINY, ink.muted)
}

fn card(
    id: &'static str,
    title: &'static str,
    sub: &'static str,
    ink: &Ink,
) -> vulpine_gpui_components::a11y::Node {
    labeled(id, Role::Region, title)
        .w(px(430.0))
        .flex()
        .flex_col()
        .rounded(px(14.0))
        .border_1()
        .border_color(ink.border)
        .bg(ink.card)
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(8.0))
                .px(px(18.0))
                .py(px(14.0))
                .border_b_1()
                .border_color(ink.border)
                .child(div().text_size(px(theme::SIZE_TITLE)).child(title))
                .child(div().text_color(ink.muted).child(format!("/ {sub}"))),
        )
}

fn section(ink: &Ink) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .px(px(18.0))
        .py(px(16.0))
        .border_b_1()
        .border_color(ink.border)
}

/// The health card: the arc and its score, the pip rows, two status rows.
fn health(look: PaintMode, ink: &Ink) -> vulpine_gpui_components::a11y::Node {
    let score = SAMPLE_SCORE;
    let arc = ArcGauge::new(score / 100.0, health_stops(), ink.track);
    let gauge = div()
        .relative()
        .w(px(240.0))
        .h(px(150.0))
        .child(
            chart(
                "health-arc",
                "Composite health score",
                format!("{score:.0} of 100, healthy"),
                look,
                arc,
            )
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(52.0))
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .text_size(px(44.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{score:.0}")),
                )
                .child(div().text_size(px(theme::SIZE_HEADING)).child("Healthy")),
        );
    let mut rows = section(ink);
    for (i, (label, reading, share, warn)) in SAMPLE_ROWS.iter().enumerate() {
        let pips = Pips::new(*share, 40, ink.text, ink.track).warn(*warn, ink.warn);
        rows = rows.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(caps(label, ink))
                        .child(mono(*reading, theme::SIZE_SMALL, ink.text)),
                )
                .child(div().h(px(9.0)).w_full().child(
                    chart(("pips", i), format!("{label} meter"), *reading, look, pips).size_full(),
                )),
        );
    }
    let status = |name: &'static str, detail: &'static str, word: &'static str, color: Rgba| {
        div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .px(px(14.0))
            .py(px(10.0))
            .rounded(px(10.0))
            .bg(ink.well)
            .child(div().size(px(8.0)).rounded(px(4.0)).bg(color))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(mono(name, theme::SIZE_BODY, ink.text))
                    .child(mono(detail, theme::SIZE_SMALL, ink.muted)),
            )
            .child(mono(word, theme::SIZE_SMALL, color))
    };
    card("health-card", "Fleet health", "12 agents", ink)
        .child(section(ink).items_center().child(gauge).child(mono(
            "Composite score · last 24h",
            theme::SIZE_SMALL,
            ink.muted,
        )))
        .child(rows)
        .child(
            section(ink)
                .gap(px(8.0))
                .child(status("support-agent", "p95 240 ms", "ok", rgb(0x3b82f6)))
                .child(status("ops-agent-04", "p95 1,840 ms", "slow", ink.warn)),
        )
        .child(
            div()
                .px(px(18.0))
                .py(px(12.0))
                .child(caps("updated 12 s ago", ink)),
        )
}

/// The scorecard: the headline, the radar with its axis words, three stat cells.
fn scorecard(look: PaintMode, ink: &Ink) -> vulpine_gpui_components::a11y::Node {
    let values: Vec<f32> = SAMPLE_AXES.iter().map(|a| a.1).collect();
    let base: Vec<f32> = SAMPLE_AXES.iter().map(|a| a.2).collect();
    let overall = values.iter().sum::<f32>() / values.len() as f32;
    let baseline = base.iter().sum::<f32>() / base.len() as f32;
    let (w, h) = (300.0, 220.0);
    let radar =
        Radar::new(values.clone(), (50.0, 100.0), ink.accent, ink.muted).baseline(base.clone());
    let mut plot = div().relative().w(px(w)).h(px(h)).child(
        div()
            .absolute()
            .left(px(60.0))
            .top(px(30.0))
            .size(px(160.0))
            .child(
                chart(
                    "scorecard-radar",
                    "Scores by suite against the baseline",
                    format!("overall {overall:.1}, baseline {baseline:.1}"),
                    look,
                    radar.clone(),
                )
                .size_full(),
            ),
    );
    for (i, (name, v, _)) in SAMPLE_AXES.iter().enumerate() {
        // the label points around the 160 px radar box, offset into the 300 x 220 plot
        // anchored away from the radar: left of a left axis, right of a right one, centred on the vertical ones
        let (x, y) = radar.label_at(i, 160.0, 160.0);
        let (left, row) = if x > 82.0 {
            (60.0 + x + 2.0, div().justify_start())
        } else if x < 78.0 {
            (60.0 + x - 2.0 - 110.0, div().justify_end())
        } else {
            (60.0 + x - 55.0, div().justify_center())
        };
        plot = plot.child(
            row.absolute()
                .left(px(left))
                .top(px(30.0 + y - 8.0))
                .w(px(110.0))
                .flex()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(theme::SIZE_SMALL))
                        .text_color(ink.muted)
                        .child(*name),
                )
                .child(
                    div()
                        .text_size(px(theme::SIZE_SMALL))
                        .child(format!("{v:.0}")),
                ),
        );
    }
    let improved = values.iter().zip(&base).filter(|(v, b)| v > b).count();
    let stat = |big: String, small: &'static str, color: Rgba| {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .px(px(18.0))
            .py(px(14.0))
            .child(div().text_size(px(22.0)).text_color(color).child(big))
            .child(
                div()
                    .text_size(px(theme::SIZE_SMALL))
                    .text_color(ink.muted)
                    .child(small),
            )
    };
    card("scorecard-card", "Eval scorecard", "run 4182", ink)
        .child(
            section(ink)
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(caps("overall score", ink))
                        .child(
                            div()
                                .flex()
                                .gap(px(10.0))
                                .child(caps(&format!("baseline {baseline:.1}"), ink))
                                .child(mono(
                                    format!("{:+.1}", overall - baseline),
                                    theme::SIZE_TINY,
                                    ink.accent,
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(6.0))
                        .child(div().text_size(px(34.0)).child(format!("{overall:.1}")))
                        .child(mono("/100", 26.0, ink.muted)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .rounded(px(12.0))
                        .bg(ink.well)
                        .py(px(8.0))
                        .child(plot)
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .justify_between()
                                .px(px(14.0))
                                .child(mono(
                                    "— run 4182   - - baseline",
                                    theme::SIZE_TINY,
                                    ink.muted,
                                ))
                                .child(caps("scale 50-100", ink)),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .child(stat(
                    format!("{:+.1}", overall - baseline),
                    "vs baseline",
                    ink.accent,
                ))
                .child(stat(
                    format!("{improved} of {}", values.len()),
                    "axes improved",
                    ink.text,
                ))
                .child(stat("0".to_string(), "safety regressions", ink.text)),
        )
}

impl Render for InspoPanels {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = Ink::of(&self.theme);
        let look = self.look;
        let mut looks = toolbar("inspo-looks", "Looks");
        for each in PaintMode::ALL {
            looks = looks.child(
                button(
                    ("inspo-look", each as usize),
                    format!("Draw in {}", each.word()),
                    each.word(),
                )
                .outline()
                .selected(each == look)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.look = each;
                    cx.notify();
                })),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .p(px(theme::PAD))
            .bg(ink.page)
            .font_family(theme::SANS)
            .text_size(px(theme::SIZE_BODY))
            .text_color(ink.text)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_end()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(div().text_size(px(theme::SIZE_TITLE)).child("Panels"))
                            .child(mono(
                                format!("{} look · after design references", look.word()),
                                11.0,
                                ink.muted,
                            )),
                    )
                    .child(looks),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(20.0))
                    .child(health(look, &ink))
                    .child(scorecard(look, &ink)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_samples_sit_in_their_scales() {
        assert!((0.0..=100.0).contains(&SAMPLE_SCORE));
        assert!(SAMPLE_ROWS
            .iter()
            .all(|(_, _, s, w)| (0.0..=1.0).contains(s) && (0.0..=1.0).contains(w)));
        assert!(SAMPLE_AXES
            .iter()
            .all(|(_, v, b)| (50.0..=100.0).contains(v) && (50.0..=100.0).contains(b)));
        assert_eq!(health_stops().len(), 5);
        assert_eq!(InspoPanels::default().look(), PaintMode::Flat);
    }
}

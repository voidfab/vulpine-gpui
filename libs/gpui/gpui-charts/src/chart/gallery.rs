//! The chart gallery: every chart of [`crate::chart`] in one look and one token file, with a button per look and per
//! token file. The native gate (`tests/chart_kit_gate.rs`) draws it headless and captures a state per look;
//! `examples/chart-gallery.rs` is its window. The numbers are fixed samples, nothing is read.

use gpui::{
    div, px, Context, Div, FontWeight, IntoElement, ParentElement, Render, Rgba, Role, Styled,
    Window,
};
use gpui_component::Selectable;

use super::bars::Bars;
use super::gauge::Gauge;
use super::heat::Heat;
use super::spark::Sparkline;
use super::{chart, plot, Guide, Mark, Plot, Series};
use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_components::elements::{button, toolbar};
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_components::theme::{self, hex, Theme, TOKEN_FILES};
use vulpine_gpui_looks::paint::PaintMode;

/// The gallery: one look, one token file.
pub struct ChartGallery {
    look: PaintMode,
    tokens: &'static str,
    theme: Theme,
}

impl ChartGallery {
    /// The gallery in `look` with the token file `tokens` (a name in [`TOKEN_FILES`]; another name draws Fox).
    pub fn new(look: PaintMode, tokens: &str) -> Self {
        let tokens = TOKEN_FILES
            .iter()
            .map(|(name, _)| *name)
            .find(|name| *name == tokens)
            .unwrap_or(theme::DEFAULT_TOKENS);
        ChartGallery {
            look,
            tokens,
            theme: Theme::named(tokens).unwrap_or_else(Theme::fox),
        }
    }

    pub fn look(&self) -> PaintMode {
        self.look
    }

    pub fn tokens(&self) -> &'static str {
        self.tokens
    }
}

impl Default for ChartGallery {
    fn default() -> Self {
        ChartGallery::new(PaintMode::Flat, theme::DEFAULT_TOKENS)
    }
}

/// Sixty turns' commit-to-first-text, in ms (about the 1.3 s budget).
pub fn sample_legs() -> Vec<f32> {
    (0..60)
        .map(|i| {
            let i = i as f32;
            1180.0
                + 260.0 * (i * 0.37).sin()
                + 140.0 * (i * 0.11 + 1.0).sin()
                + 90.0 * (i * 1.7).cos()
        })
        .collect()
}

/// Turns per hour across a day, quiet at night, busiest in the evening.
pub fn sample_hours() -> Vec<f32> {
    (0..24)
        .map(|h| {
            let h = h as f32;
            let evening = (-((h - 19.0) / 3.0).powi(2)).exp();
            let morning = 0.55 * (-((h - 8.0) / 2.0).powi(2)).exp();
            2.0 + 40.0 * (evening + morning)
        })
        .collect()
}

/// Six kinds by 24 hours of event intensity, 0..1, row after row.
pub fn sample_events() -> (usize, usize, Vec<f32>) {
    let (rows, cols) = (6, 24);
    let cells = (0..rows * cols)
        .map(|k| {
            let (r, c) = ((k / cols) as f32, (k % cols) as f32);
            let wave = ((r * 1.7 + c * 0.45).sin() + 1.0) / 2.0;
            let day = (-((c - 18.0) / 5.0).powi(2)).exp();
            (wave * wave * (0.35 + 0.65 * day) * (1.0 - r * 0.09)).clamp(0.0, 1.0)
        })
        .collect();
    (rows, cols, cells)
}

/// Three readiness shares (speech in, speech out, the model).
pub const SAMPLE_HEALTH: [(&str, f32); 3] = [("STT", 0.92), ("TTS", 0.74), ("Brain", 0.48)];

struct Ink {
    page: Rgba,
    card: Rgba,
    border: Rgba,
    text: Rgba,
    muted: Rgba,
    line: Rgba,
    guide: Rgba,
    track: Rgba,
    warn: Rgba,
    heat_low: Rgba,
    heat_high: Rgba,
}

impl Ink {
    fn of(theme: &Theme) -> Self {
        let (c, k) = (&theme.color, &theme.chart);
        Ink {
            page: hex(&c.page),
            card: hex(&c.card),
            border: hex(&c.border),
            text: hex(&c.text),
            muted: hex(&c.muted),
            line: hex(&k.line),
            guide: hex(&k.guide),
            track: hex(&k.track),
            warn: hex(&k.warn),
            heat_low: hex(&k.heat_low),
            heat_high: hex(&k.heat_high),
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

fn panel(id: &'static str, title: &'static str, ink: &Ink) -> vulpine_gpui_components::a11y::Node {
    labeled(id, Role::Region, title)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .p(px(14.0))
        .rounded(px(theme::RADIUS))
        .border_1()
        .border_color(ink.border)
        .bg(ink.card)
        .child(
            div()
                .text_size(px(theme::SIZE_SMALL))
                .text_color(ink.muted)
                .child(title.to_uppercase()),
        )
}

impl Render for ChartGallery {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ink = Ink::of(&self.theme);
        let look = self.look;

        let mut looks = toolbar("looks", "Looks");
        for each in PaintMode::ALL {
            looks = looks.child(
                button(
                    ("look", each as usize),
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
        let mut tokens = toolbar("tokens", "Token files");
        for (i, (name, _)) in TOKEN_FILES.iter().enumerate() {
            let name: &'static str = name;
            let word = if name == "fox" { "Fox" } else { "Slate" };
            tokens = tokens.child(
                button(("tokens", i), format!("{word} tokens"), word)
                    .outline()
                    .selected(name == self.tokens)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        *this = ChartGallery::new(this.look, name);
                        cx.notify();
                    })),
            );
        }

        let legs = sample_legs();
        let last = legs.last().copied().unwrap_or(0.0);
        let spark =
            Sparkline::new(legs, (0.0, 2600.0), ink.line).guide(1300.0, with_alpha(ink.guide, 0.8));
        let legs_card = panel("legs-card", "Commit to first text", &ink)
            .flex_1()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_end()
                    .child(mono("last 60 turns · budget 1.30 s", 11.0, ink.muted))
                    .child(
                        mono(format!("{:.2} s", last / 1000.0), 18.0, ink.line)
                            .font_weight(FontWeight::BOLD),
                    ),
            )
            .child(
                div().h(px(72.0)).w_full().child(
                    chart(
                        "legs",
                        "Commit to first text, last 60 turns",
                        format!("last {:.2} s against a 1.30 s budget", last / 1000.0),
                        look,
                        spark,
                    )
                    .size_full(),
                ),
            );

        let hours = sample_hours();
        let busiest = hours
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
            .unwrap_or(0);
        let bars = Bars::new(hours, 45.0, with_alpha(ink.line, 0.45)).lit(busiest, ink.line);
        let hours_card = panel("hours-card", "Turns by hour", &ink)
            .flex_1()
            .child(mono(format!("busiest {busiest}:00"), 11.0, ink.muted))
            .child(
                div().h(px(72.0)).w_full().child(
                    chart(
                        "hours",
                        "Turns by hour",
                        format!("busiest at {busiest}:00"),
                        look,
                        bars,
                    )
                    .size_full(),
                ),
            );

        let (rows, cols, cells) = sample_events();
        let heat = Heat::new(rows, cols, cells, ink.heat_low, ink.heat_high);
        let events_card = panel("events-card", "Events, last 24 h", &ink)
            .flex_1()
            .child(mono("hour by kind", 11.0, ink.muted))
            .child(
                div().h(px(108.0)).w_full().child(
                    chart(
                        "events",
                        "Events by hour and kind",
                        "busiest in the evening",
                        look,
                        heat,
                    )
                    .size_full(),
                ),
            );

        let mut gauges = div().flex().gap(px(12.0));
        for (i, (name, share)) in SAMPLE_HEALTH.iter().enumerate() {
            let color = if *share < 0.6 { ink.warn } else { ink.line };
            let gauge = Gauge::new(*share, color, ink.track);
            let percent = format!("{:.0} %", share * 100.0);
            gauges = gauges.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div().size(px(88.0)).child(
                            chart(
                                ("gauge", i),
                                format!("{name} readiness"),
                                percent.clone(),
                                look,
                                gauge,
                            )
                            .size_full(),
                        ),
                    )
                    .child(mono(*name, 11.0, ink.muted))
                    .child(mono(percent, 13.0, color)),
            );
        }
        let health_card = panel("health-card", "Health", &ink).child(gauges);

        let curve: Vec<(f32, f32)> = (0..=40)
            .map(|i| {
                let x = i as f32 / 40.0;
                (x, 1.0 - (-x * 4.5).exp())
            })
            .collect();
        let marked = curve[14];
        let plot_card = panel(
            "plot-card",
            "Operating curve (Plot, flat in every look)",
            &ink,
        )
        .flex_1()
        .child(
            div().h(px(108.0)).w_full().child(
                plot(
                    "curve",
                    "Operating curve",
                    "recall 0.86 at the 0.90 floor",
                    Plot {
                        x: (0.0, 1.0),
                        y: (0.0, 1.0),
                        series: vec![Series {
                            points: curve,
                            color: ink.line,
                            width: 1.6,
                        }],
                        guides: vec![Guide::Y(0.9, with_alpha(ink.guide, 0.8))],
                        marks: vec![Mark {
                            at: marked,
                            color: ink.text,
                            radius: 3.0,
                        }],
                    },
                )
                .size_full(),
            ),
        );

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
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
                            .child(div().text_size(px(theme::SIZE_TITLE)).child("Charts"))
                            .child(mono(
                                format!(
                                    "{} look · {} tokens · numbers and colors in",
                                    look.word(),
                                    self.tokens
                                ),
                                11.0,
                                ink.muted,
                            )),
                    )
                    .child(div().flex().gap(px(16.0)).child(looks).child(tokens)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(14.0))
                    .child(legs_card)
                    .child(hours_card),
            )
            .child(
                div()
                    .flex()
                    .gap(px(14.0))
                    .child(events_card)
                    .child(health_card),
            )
            .child(div().flex().gap(px(14.0)).child(plot_card))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gallery_falls_back_to_fox_for_a_name_the_kit_does_not_ship() {
        let g = ChartGallery::new(PaintMode::Crt, "sepia");
        assert_eq!((g.look(), g.tokens()), (PaintMode::Crt, "fox"));
        assert_eq!(
            ChartGallery::new(PaintMode::Flat, "slate").tokens(),
            "slate"
        );
        assert_eq!(ChartGallery::default().tokens(), theme::DEFAULT_TOKENS);
    }

    #[test]
    fn the_samples_sit_in_their_charts_ranges() {
        assert!(sample_legs().iter().all(|v| (0.0..=2600.0).contains(v)));
        assert!(sample_hours().iter().all(|v| (0.0..=45.0).contains(v)));
        let (rows, cols, cells) = sample_events();
        assert_eq!(cells.len(), rows * cols);
        assert!(cells.iter().all(|v| (0.0..=1.0).contains(v)));
    }
}

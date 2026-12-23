//! The view's small drawn parts: the caption box, the card, the end card and a film's pointer ring.

use gpui::{div, prelude::FluentBuilder, px, rgb, rgba, ParentElement, Styled};

use crate::EpisodeCard;

/// A film's pointer: a pale ring (filled orange while pressed) centered on `at`, points.
pub(super) fn pointer_ring(at: [f32; 2], pressed: bool) -> gpui::Div {
    let r = if pressed { 9.0 } else { 11.0 };
    div()
        .absolute()
        .left(px(at[0] - r))
        .top(px(at[1] - r))
        .w(px(r * 2.0))
        .h(px(r * 2.0))
        .rounded(px(r))
        .border_2()
        .border_color(rgba(0xff_f4_e4_f0))
        .bg(if pressed {
            rgba(0xff_7a_2a_d0)
        } else {
            rgba(0x0b_0e_16_40)
        })
}

pub(super) fn caption_box(speaker: Option<&str>, text: &str, alpha: f64) -> gpui::Div {
    let a = (alpha.clamp(0.0, 1.0) * 255.0) as u32;
    div()
        .max_w(px(680.0))
        .px(px(22.0))
        .py(px(14.0))
        .rounded(px(10.0))
        .bg(rgba(0x0b_0e_16_00 | (a * 0xc8 / 255)))
        .border_1()
        .border_color(rgba(0xff_ff_ff_00 | (a * 0x1c / 255)))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .when_some(speaker, |d, who| {
            d.child(
                div()
                    .text_size(px(13.0))
                    .text_color(rgba(0xff_9a_4a_00 | a))
                    .child(who.to_uppercase()),
            )
        })
        .child(
            div()
                .text_size(px(21.0))
                .line_height(px(29.0))
                .text_color(rgba(0xf4_ee_e4_00 | a))
                .child(text.to_string()),
        )
}

/// The card's first `shown` items side by side: each its words, and in a `forecast` a glyph over them. The card says
/// nothing of days, so none are drawn.
pub(super) fn card_box(card: &EpisodeCard, shown: usize) -> gpui::Div {
    let forecast = card.kind == "forecast";
    div()
        .flex()
        .gap(px(10.0))
        .p(px(14.0))
        .rounded(px(12.0))
        .bg(rgba(0x0b_0e_16_d0))
        .border_1()
        .border_color(rgba(0xff_ff_ff_24))
        .children(card.items.iter().take(shown).map(|item| {
            div()
                .w(px(88.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.0))
                .when(forecast, |d| {
                    d.child(div().text_size(px(30.0)).child(weather_glyph(item)))
                })
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(0xf4_ee_e4))
                        .child(item.clone()),
                )
        }))
}

/// The end of the episode: its title.
pub(super) fn end_card(title: &str) -> gpui::Div {
    div()
        .text_size(px(44.0))
        .text_color(rgb(0xf4_ee_e4))
        .child(title.to_string())
}

/// A forecast word as one glyph the default font has.
fn weather_glyph(word: &str) -> &'static str {
    match word {
        "sun" => "\u{2600}",
        "clouds" => "\u{2601}",
        "rain" => "\u{2602}",
        "snow" => "\u{2744}",
        _ => "\u{00b7}",
    }
}

/// The pointing hand over the whole window while it paints. A hitbox's cursor cannot do this over the stage: the
/// stage's native surface blocks GPUI hover behind it (gpui-fast's composition hit test), so the backdrop's own
/// `cursor_pointer` never wins there. Painted only while the pointer is over a row, so window-wide is the row.
pub(super) fn window_hand() -> gpui::Canvas<()> {
    gpui::canvas(
        |_, _, _| (),
        |_, _, window, _| window.set_window_cursor_style(gpui::CursorStyle::PointingHand),
    )
    .absolute()
}

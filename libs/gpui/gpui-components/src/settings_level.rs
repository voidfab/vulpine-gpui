//! A settings row's level (split out of `settings_group.rs` under the file cap): a row of cells with a Less and a More
//! button beside it, one `Role::Slider` track. The track answers the keys a slider's role promises: Left and Down step
//! it down, Right and Up step it up, Home and End go to its ends (the gate's walk found the focusable slider answering
//! none of them).

use gpui::{
    div, px, App, ElementId, InteractiveElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use crate::a11y::{labeled, Name};
use crate::focus_ring::Ringed;
use crate::settings_group::{OnSet, Set, SettingsInk};
use crate::theme;

/// The cells a level draws and how many are lit: one cell per step from `min` to `max`, lit up to `value`.
pub fn level_cells(value: f32, min: f32, max: f32, step: f32) -> (usize, usize) {
    let valid = step > 0.0 && max > min;
    if !valid {
        return (1, 1);
    }
    let cells = ((max - min) / step).round() as usize + 1;
    let lit = (((value.clamp(min, max) - min) / step).round() as usize + 1).min(cells);
    (cells, lit)
}

pub(crate) fn level(
    row_id: &SharedString,
    row_key: &SharedString,
    name: Name,
    (value, min, max, step): (f32, f32, f32, f32),
    words: SharedString,
    ink: SettingsInk,
    on_set: OnSet,
) -> gpui::Div {
    let (cells, lit) = level_cells(value, min, max, step);
    let set = |to: f32| {
        let (row_key, on_set) = (row_key.clone(), on_set.clone());
        let to = to.clamp(min, max);
        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            on_set(&row_key, Set::Level(to), window, cx)
        }
    };
    let button = |what: &str, glyph: &'static str, to: f32| {
        labeled(
            ElementId::Name(format!("{row_id}-{what}").into()),
            Role::Button,
            Name::from(format!("{what} {}", name.as_str().to_lowercase())),
        )
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(22.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(ink.line)
        .text_size(px(theme::SIZE_BODY))
        .text_color(ink.plain)
        .cursor_pointer()
        .hover(move |s| s.border_color(ink.edge))
        .ringed(ink.ring)
        .on_click(set(to))
        .child(glyph)
    };
    let mut track = labeled(
        ElementId::Name(format!("{row_id}-level").into()),
        Role::Slider,
        name.clone(),
    )
    .value(words.clone())
    .flex()
    .flex_row()
    .flex_1()
    .items_center()
    .gap(px(2.0))
    .h(px(22.0))
    .ringed(ink.ring)
    .on_key_down({
        let (row_key, on_set) = (row_key.clone(), on_set.clone());
        move |event, window, cx| {
            let to = match event.keystroke.key.as_str() {
                "left" | "down" => value - step,
                "right" | "up" => value + step,
                "home" => min,
                "end" => max,
                _ => return,
            };
            on_set(&row_key, Set::Level(to.clamp(min, max)), window, cx);
            cx.stop_propagation();
        }
    });
    for cell in 0..cells {
        let at = min + cell as f32 * step;
        track = track.child(
            div()
                .id(ElementId::Name(format!("{row_id}-cell-{cell}").into()))
                .flex_1()
                .h(px(if cell < lit { 14.0 } else { 10.0 }))
                .rounded(px(2.0))
                .bg(if cell < lit { ink.accent } else { ink.line })
                .cursor_pointer()
                .on_click(set(at)),
        );
    }
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(button("Less", "\u{2212}", value - step))
        .child(track)
        .child(button("More", "+", value + step))
        .child(
            div()
                .w(px(40.0))
                .flex_none()
                .font_family(theme::MONO)
                .text_size(px(theme::SIZE_SMALL))
                .text_color(ink.plain)
                .child(words),
        )
}

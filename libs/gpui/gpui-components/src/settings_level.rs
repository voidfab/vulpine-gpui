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
    let accent = ink.accent;
    let glint = accent.blend(gpui::rgba(0xffffff88));
    let dim = accent.blend(gpui::rgba(0x0000004d));
    for cell in 0..cells {
        let at = min + cell as f32 * step;
        let crest = cell + 1 == lit;
        let mut bar = div()
            .id(ElementId::Name(format!("{row_id}-cell-{cell}").into()))
            .flex_1()
            .rounded(px(2.0))
            .cursor_pointer()
            .on_click(set(at));
        if cell < lit {
            bar = bar.h(px(14.0)).bg(gpui::linear_gradient(
                180.0,
                gpui::linear_color_stop(if crest { glint } else { accent }, 0.0),
                gpui::linear_color_stop(if crest { accent } else { dim }, 1.0),
            ));
        } else {
            bar = bar.h(px(10.0)).bg(ink.line);
        }
        // Only the current step casts light. Its taller silhouette survives monochrome looks.
        if crest {
            bar = bar.h(px(18.0)).shadow(vec![gpui::BoxShadow {
                color: gpui::Rgba { a: 0.45, ..accent }.into(),
                offset: gpui::point(px(0.0), px(0.0)),
                blur_radius: px(5.0),
                spread_radius: px(0.0),
                inset: false,
            }]);
        }
        track = track.child(
            bar.hover(move |s| s.bg(if cell < lit { glint } else { ink.edge }))
                .active(move |s| s.bg(accent.blend(gpui::rgba(0xffffffbb)))),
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

//! A searchable one-of-N choice, for a list too long to tile (the models a host offers). A one-line [`crate::field`]
//! above the choices filters them, as typed, by name and by key; the chosen one is marked, a press picks one, and a
//! filter that matches nothing says so and how to get the list back.
//!
//! - [`matches`] and [`filtered`]: which choices a query keeps (every word of it, in any case, in the choice's name or
//!   its key; an empty query keeps them all, in the caller's order). Pure, so a test filters without a window.
//! - [`SearchKey`] and [`search_key`]: what Enter (pick the first match) and Escape (clear the query) do in the field.
//! - [`count_words`] and [`empty_words`]: the line under the field ("3 of 24") and the empty state.
//! - [`search_choice`]: the element: a `Role::Group` named by the caller holding the field (`Role::TextInput`, a tab
//!   stop), the matches as a `Role::RadioGroup` (each a `Role::RadioButton`, the chosen one's value "chosen") in a box
//!   that scrolls past [`LIST_MAX_HEIGHT`], and the count or the empty state as a `Role::Status`.
//!
//! Library-shaped: the settings group's [`Choice`]s and [`OnSet`] in, the
//! caller's [`Field`] for the query (an `Entity` it keeps, so the query outlives a redraw); no vulpine type, no read,
//! no write. Nothing here animates: 0 frames at rest.

use gpui::{
    div, px, App, ElementId, Entity, FontWeight, InteractiveElement, KeyDownEvent, ParentElement,
    Role, SharedString, StatefulInteractiveElement, Styled,
};

use crate::a11y::{labeled, Name, Node};
use crate::field::{text_field, Field};
use crate::focus_ring::Ringed;
use crate::settings_group::{Choice, OnSet, Set, SettingsInk};
use crate::theme;

/// A choice list this long or longer is drawn searchable rather than as tiles.
pub const SEARCH_FROM: usize = 8;

/// The tallest the list of matches is drawn before it scrolls (points).
pub const LIST_MAX_HEIGHT: f32 = 220.0;

/// Whether `count` choices want a search field.
pub fn wants_search(count: usize) -> bool {
    count >= SEARCH_FROM
}

/// Whether `choice` is kept by `query`: every whitespace-separated word of it, in any case, in its name or its key.
pub fn matches(choice: &Choice, query: &str) -> bool {
    let label = choice.label.to_lowercase();
    let key = choice.key.to_lowercase();
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .all(|word| label.contains(&word) || key.contains(&word))
}

/// The choices `query` keeps, in the caller's order (all of them for an empty query).
pub fn filtered<'c>(choices: &'c [Choice], query: &str) -> Vec<&'c Choice> {
    choices.iter().filter(|c| matches(c, query)).collect()
}

/// What a key in the field does to the choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchKey {
    /// Enter: the first match is picked.
    PickFirst,
    /// Escape: the query is cleared (only while there is one, so Escape still closes what holds the field).
    Clear,
}

/// The field's reading of a key (`key` its name, `shortcut` whether Command or Control is held, `typed` whether the
/// query holds anything); `None` leaves it to the field (typing) or the window.
pub fn search_key(key: &str, shortcut: bool, typed: bool) -> Option<SearchKey> {
    if shortcut {
        return None;
    }
    match key {
        "enter" => Some(SearchKey::PickFirst),
        "escape" if typed => Some(SearchKey::Clear),
        _ => None,
    }
}

/// The line under the field: how many of the choices the query keeps.
pub fn count_words(kept: usize, of: usize, query: &str) -> SharedString {
    if query.trim().is_empty() {
        format!("{of} to choose from; type to filter by name or id").into()
    } else {
        format!("{kept} of {of}").into()
    }
}

/// The empty state: the query matched nothing.
pub fn empty_words(query: &str) -> SharedString {
    format!(
        "Nothing matches \u{201c}{}\u{201d}. Press Escape to see them all.",
        query.trim()
    )
    .into()
}

/// The searchable choice: the field, the matches and the count (or the empty state). A press, or Enter in the field
/// on the first match, calls `on_set(row_key, Set::Pick(key))`.
#[allow(clippy::too_many_arguments)]
pub fn search_choice(
    id: impl Into<SharedString>,
    row_key: &SharedString,
    name: impl Into<SharedString>,
    placeholder: impl Into<SharedString>,
    field: &Entity<Field>,
    choices: &[Choice],
    chosen: Option<&SharedString>,
    ink: SettingsInk,
    on_set: OnSet,
    app: &App,
) -> Node {
    let id: SharedString = id.into();
    let name: SharedString = name.into();
    let query = field.read(app).text.text().to_string();
    let kept = filtered(choices, &query);
    let first = kept.first().map(|c| c.key.clone());
    let says = chosen
        .and_then(|k| choices.iter().find(|c| &c.key == k))
        .map(|c| c.label.clone())
        .unwrap_or_else(|| "none".into());
    let mut list = labeled(
        ElementId::Name(format!("{id}-choices").into()),
        Role::RadioGroup,
        Name::from(name.clone()),
    )
    .value(says.clone())
    .flex()
    .flex_col()
    .gap(px(2.0));
    for (i, choice) in kept.iter().enumerate() {
        list = list.child(choice_line(
            ElementId::Name(format!("{id}-choice-{i}").into()),
            row_key,
            choice,
            chosen == Some(&choice.key),
            ink,
            on_set.clone(),
        ));
    }
    let footer: SharedString = if kept.is_empty() {
        empty_words(&query)
    } else {
        count_words(kept.len(), choices.len(), &query)
    };
    let (keys, row_key) = (field.clone(), row_key.clone());
    labeled(
        ElementId::Name(id.clone()),
        Role::Group,
        Name::from(name.clone()),
    )
    .value(says)
    .flex()
    .flex_col()
    .gap(px(6.0))
    .on_key_down(move |event: &KeyDownEvent, window, cx| {
        let held = &event.keystroke.modifiers;
        let focused = keys.read(cx).focus.is_focused(window);
        let typed = !keys.read(cx).text.text().is_empty();
        if !focused {
            return;
        }
        match search_key(&event.keystroke.key, held.platform || held.control, typed) {
            Some(SearchKey::PickFirst) => {
                if let Some(key) = first.clone() {
                    on_set(&row_key, Set::Pick(key), window, cx);
                    cx.stop_propagation();
                }
            }
            Some(SearchKey::Clear) => {
                keys.update(cx, |f, cx| {
                    f.text.clear();
                    cx.notify();
                });
                cx.stop_propagation();
            }
            None => {}
        }
    })
    .child(
        text_field(
            ElementId::Name(format!("{id}-field").into()),
            format!("Search {name}"),
            placeholder,
            field,
            app,
        )
        .ringed(ink.ring),
    )
    .child(
        div()
            .id(ElementId::Name(format!("{id}-scroll").into()))
            .max_h(px(LIST_MAX_HEIGHT))
            .overflow_y_scroll()
            .child(list),
    )
    .child(
        labeled(
            ElementId::Name(format!("{id}-count").into()),
            Role::Status,
            Name::from("Matches"),
        )
        .value(footer.clone())
        .text_size(px(theme::SIZE_TINY))
        .text_color(ink.hint)
        .child(footer),
    )
}

/// One match: its name, its key under it when the two differ, the chosen one marked.
fn choice_line(
    id: ElementId,
    row_key: &SharedString,
    choice: &Choice,
    is_chosen: bool,
    ink: SettingsInk,
    on_set: OnSet,
) -> Node {
    let (row_key, key) = (row_key.clone(), choice.key.clone());
    let edge = ink.edge;
    let mut node = labeled(id, Role::RadioButton, Name::from(choice.label.clone()))
        .flex()
        .flex_col()
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(theme::RADIUS))
        .border_1()
        .border_color(if is_chosen { ink.accent } else { ink.line })
        .bg(if is_chosen { ink.active } else { ink.raised })
        .cursor_pointer()
        .hover(move |s| s.border_color(edge))
        .ringed(ink.ring)
        .on_click(move |_, window, cx| on_set(&row_key, Set::Pick(key.clone()), window, cx))
        .child(
            div()
                .text_size(px(theme::SIZE_SMALL))
                .font_weight(if is_chosen {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if is_chosen { ink.accent } else { ink.plain })
                .truncate()
                .child(choice.label.clone()),
        );
    if is_chosen {
        node = node.value("chosen");
    }
    if choice.key != choice.label {
        node = node.description(choice.key.clone()).child(
            div()
                .font_family(theme::MONO)
                .text_size(px(theme::SIZE_TINY))
                .text_color(ink.hint)
                .truncate()
                .child(choice.key.clone()),
        );
    }
    node
}

#[cfg(test)]
#[path = "search_choice_tests.rs"]
mod tests;

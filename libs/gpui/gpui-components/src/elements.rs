//! The kit's elements, each labeled by construction: a constructor takes the id and the name, and the ones whose
//! role is a choice (a card row) return a [`Node`] that is no element until it has one.

use gpui::{px, ElementId, IntoElement, ParentElement, Role, SharedString, Styled};
use gpui_component::button::Button;

use crate::a11y::{labeled, node, Name, NoName, NoRole, Node};
use crate::theme::{self, rgb, Tone};

/// A gpui-kit button: the text it shows and the name it is announced by (a toggle's name says what it does, its
/// state is its `toggled`). gpui-kit's Button already announces `Role::Button` and is a tab stop.
pub fn button(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    text: impl Into<SharedString>,
) -> Button {
    let name: Name = name.into();
    Button::new(id)
        .label(text)
        .accessibility_label(SharedString::from(name.as_str().to_string()))
}

/// A row of controls (`Role::Toolbar`).
pub fn toolbar(id: impl Into<ElementId>, name: impl Into<Name>) -> Node {
    labeled(id, Role::Toolbar, name)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
}

/// A list (`Role::List`): its rows are `Role::ListItem` nodes ([`card_row`] with that role, or [`list_row`]).
pub fn list(id: impl Into<ElementId>, name: impl Into<Name>) -> Node {
    labeled(id, Role::List, name).flex().flex_col().gap(px(2.0))
}

/// A list row with its name and what it currently shows (the description, never the name).
pub fn list_row(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    shows: impl Into<SharedString>,
) -> Node {
    let name: Name = name.into();
    let shows: SharedString = shows.into();
    let title = SharedString::from(name.as_str().to_string());
    labeled(id, Role::ListItem, name)
        .description(shows.clone())
        .flex()
        .flex_row()
        .justify_between()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(theme::RADIUS - 2.0))
        .bg(rgb(theme::SLATE_850))
        .text_size(px(theme::SIZE_BODY))
        .child(gpui::div().text_color(theme::ink(Tone::Plain)).child(title))
        .child(
            gpui::div()
                .font_family(theme::MONO)
                .text_size(px(theme::SIZE_SMALL))
                .text_color(theme::ink(Tone::Muted))
                .child(shows),
        )
}

/// A card's row: styled, with an id and nothing else. It is an element only after `.role(..)` and `.name(..)`
/// (`Role::ListItem` in a card's list, `Role::Button` when it acts, `Role::Row` in a table).
pub fn card_row(id: impl Into<ElementId>) -> Node<NoRole, NoName> {
    node(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(theme::GAP / 2.0))
        .py(px(4.0))
        .text_size(px(theme::SIZE_BODY))
        .text_color(theme::ink(Tone::Plain))
}

/// A card (`Role::Region`): the panel shell every card.v1 drawer fills. `title` is its heading.
pub fn card(id: impl Into<ElementId>, name: impl Into<Name>) -> Node {
    let name: Name = name.into();
    let title = SharedString::from(name.as_str().to_string());
    labeled(id, Role::Region, name)
        .flex()
        .flex_col()
        .gap(px(theme::GAP / 2.0))
        .p(px(theme::GAP))
        .rounded(px(theme::RADIUS))
        .border_1()
        .border_color(rgb(theme::SLATE_700))
        .bg(rgb(theme::SLATE_900))
        .child(
            gpui::div()
                .text_size(px(theme::SIZE_HEADING))
                .text_color(theme::ink(Tone::Strong))
                .child(title),
        )
}

/// A status (`Role::Status`): a stable name, the reading as its value, drawn as "name  value".
pub fn status(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    reading: impl Into<SharedString>,
    tone: Tone,
) -> impl IntoElement {
    let name: Name = name.into();
    let reading: SharedString = reading.into();
    let title = SharedString::from(name.as_str().to_string());
    labeled(id, Role::Status, name)
        .value(reading.clone())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(theme::RADIUS))
        .bg(theme::chip_ground(tone))
        .text_size(px(theme::SIZE_SMALL))
        .child(gpui::div().text_color(theme::ink(Tone::Soft)).child(title))
        .child(
            gpui::div()
                .font_family(theme::MONO)
                .text_color(theme::ink(tone))
                .child(reading),
        )
}

/// A sidebar (`Role::Navigation`): a column [`theme::SIDEBAR_WIDTH`] wide on slate-950 with an edge on its right, the
/// home of a window's section list (the shadow Admin's). Its entries are [`sidebar_item`]s; a header and a footer are
/// the caller's children around them.
pub fn sidebar(id: impl Into<ElementId>, name: impl Into<Name>) -> Node {
    labeled(id, Role::Navigation, name)
        .flex()
        .flex_col()
        .flex_none()
        .w(px(theme::SIDEBAR_WIDTH))
        .h_full()
        .bg(rgb(theme::SLATE_950))
        .border_r_1()
        .border_color(rgb(theme::SLATE_800))
}

/// How a [`sidebar_item`] is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemState {
    /// The open entry: indigo ground and edge, accent ink; its value is "current".
    Current,
    /// An entry a press opens.
    Open,
    /// An entry that cannot be opened yet: dimmed (the caller wires no press).
    Unavailable,
}

/// One sidebar entry (`Role::Button`, so a tab stop): its name on the first line, `detail` under it in the small muted
/// size, cut to one line. Every entry keeps a 1 px edge, transparent unless current, so choosing one never moves the
/// others under the pointer. The caller wires `on_click`. The name is the entry's stable label; `detail` is its
/// description.
pub fn sidebar_item(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    detail: impl Into<SharedString>,
    state: ItemState,
) -> Node {
    sidebar_item_counted(id, name, detail, state, None)
}

/// A [`sidebar_item`] with a count beside its name ([`count_badge`]: what waits there, e.g. turns to label). `None` or
/// 0 draws it exactly as [`sidebar_item`]; a count also goes in the entry's value, so a screen reader says it.
pub fn sidebar_item_counted(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    detail: impl Into<SharedString>,
    state: ItemState,
    count: Option<u32>,
) -> Node {
    let count = count.filter(|n| *n > 0);
    let name: Name = name.into();
    let title = SharedString::from(name.as_str().to_string());
    let detail: SharedString = detail.into();
    let (ground, edge, title_ink) = match state {
        ItemState::Current => (
            rgb(theme::INDIGO_ACTIVE),
            rgb(theme::INDIGO_BORDER),
            theme::ink(Tone::Accent),
        ),
        ItemState::Open | ItemState::Unavailable => (
            rgb(theme::SLATE_950),
            rgb(theme::SLATE_950),
            rgb(theme::SLATE_400),
        ),
    };
    let item = labeled(id, Role::Button, name)
        .description(detail.clone())
        .flex()
        .flex_col()
        .gap(px(2.0))
        .w_full()
        .px(px(12.0))
        .py(px(7.0))
        .rounded(px(theme::RADIUS - 2.0))
        .border_1()
        .border_color(edge)
        .bg(ground)
        .child(match count {
            None => gpui::div()
                .text_size(px(theme::SIZE_SMALL))
                .text_color(title_ink)
                .child(title),
            Some(n) => gpui::div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    gpui::div()
                        .text_size(px(theme::SIZE_SMALL))
                        .text_color(title_ink)
                        .child(title),
                )
                .child(badge_pill(n)),
        })
        .child(
            gpui::div()
                .text_size(px(theme::SIZE_TINY))
                .text_color(theme::ink(Tone::Muted))
                .truncate()
                .child(detail),
        );
    let item = match (state, count) {
        (ItemState::Current, None) => item.value("current"),
        (ItemState::Current, Some(n)) => item.value(format!("current, {n} waiting")),
        (_, Some(n)) => item.value(format!("{n} waiting")),
        (_, None) => item,
    };
    match state {
        ItemState::Unavailable => item.opacity(0.4),
        ItemState::Current | ItemState::Open => item,
    }
}

/// The pill a count is drawn in: mono tiny digits in warn ink on its chip ground, fully rounded.
fn badge_pill(count: u32) -> gpui::Div {
    gpui::div()
        .flex_none()
        .px(px(6.0))
        .rounded(px(999.0))
        .bg(theme::chip_ground(Tone::Warn))
        .font_family(theme::MONO)
        .text_size(px(theme::SIZE_TINY))
        .text_color(theme::ink(Tone::Warn))
        .child(SharedString::from(count.to_string()))
}

/// A count on its own (`Role::Status`, named `name`, the count its value): the [`sidebar_item_counted`] pill, for a
/// heading or a toolbar ("12" beside "Label queue").
pub fn count_badge(id: impl Into<ElementId>, name: impl Into<Name>, count: u32) -> Node {
    labeled(id, Role::Status, name)
        .value(count.to_string())
        .flex()
        .child(badge_pill(count))
}

/// Facts as label / value rows (`Role::List` named `name`, each row a `Role::ListItem` named by its label with its
/// value as the description): a narrow muted label column and the value in plain ink, wrapping. Rows with an empty
/// value are left out.
pub fn fact_rows(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    rows: impl IntoIterator<Item = (SharedString, SharedString)>,
) -> Node {
    let mut out = labeled(id, Role::List, name).flex().flex_col().gap(px(4.0));
    for (i, (label, value)) in rows
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .enumerate()
    {
        out = out.child(
            labeled(("fact", i), Role::ListItem, Name::from(label.to_string()))
                .description(value.clone())
                .flex()
                .flex_row()
                .gap(px(12.0))
                .text_size(px(theme::SIZE_SMALL))
                .child(
                    gpui::div()
                        .flex_none()
                        .w(px(110.0))
                        .text_color(theme::ink(Tone::Muted))
                        .child(label),
                )
                .child(
                    gpui::div()
                        .flex_1()
                        .min_w_0()
                        .text_color(theme::ink(Tone::Plain))
                        .child(value),
                ),
        );
    }
    out
}

/// A control drawn but not offered here (another app makes the change, the shadow Admin's writes, "use the TS Admin"):
/// a small bordered chip at half strength, `Role::Button` with the value "unavailable" and `why` as its description, so
/// a screen reader says what it would do and where to do it. The caller wires no press.
pub fn disabled_control(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    text: impl Into<SharedString>,
    why: impl Into<SharedString>,
) -> Node {
    let text: SharedString = text.into();
    labeled(id, Role::Button, name)
        .value("unavailable")
        .description(why)
        .px(px(4.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(rgb(theme::SLATE_700))
        .text_size(px(theme::SIZE_TINY))
        .text_color(theme::ink(Tone::Soft))
        .opacity(0.5)
        .child(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    #[test]
    fn a_sidebar_is_named_navigation_and_its_items_are_buttons_with_their_detail() {
        let s = read_back(sidebar("nav", "Admin sections")).expect("a node");
        assert_eq!(
            (s.role(), s.label()),
            (Role::Navigation, Some("Admin sections"))
        );
        let open = read_back(sidebar_item(
            "o",
            "Overview",
            "System state",
            ItemState::Open,
        ))
        .unwrap();
        assert_eq!(
            (open.role(), open.label()),
            (Role::Button, Some("Overview"))
        );
        assert_eq!(open.description(), Some("System state"));
        assert_eq!(open.value(), None);
        let current = read_back(sidebar_item(
            "c",
            "Jobs",
            "Background workers",
            ItemState::Current,
        ))
        .unwrap();
        assert_eq!(current.value(), Some("current"));
    }

    #[test]
    fn every_kit_element_publishes_a_named_node() {
        let cases = [
            (read_back(toolbar("t", "Actions")), Role::Toolbar, "Actions"),
            (
                read_back(list("l", "Recent turns")),
                Role::List,
                "Recent turns",
            ),
            (
                read_back(list_row("r", "Turn 1", "3 tools")),
                Role::ListItem,
                "Turn 1",
            ),
            (read_back(card("c", "Panel")), Role::Region, "Panel"),
            (
                read_back(card_row("cr").role(Role::ListItem).name("Steps")),
                Role::ListItem,
                "Steps",
            ),
            (
                read_back(status("s", "Gateway", "offline", Tone::Muted)),
                Role::Status,
                "Gateway",
            ),
        ];
        for (node, role, name) in cases {
            let node = node.expect("a node");
            assert_eq!(node.role(), role);
            assert_eq!(node.label(), Some(name));
        }
    }

    #[test]
    fn a_disabled_control_says_it_is_unavailable_and_where_to_act() {
        let c = read_back(disabled_control(
            "d",
            "Switch pi_home off",
            "off",
            "use the TS Admin",
        ))
        .unwrap();
        assert_eq!(
            (c.role(), c.label()),
            (Role::Button, Some("Switch pi_home off"))
        );
        assert_eq!(c.value(), Some("unavailable"));
        assert_eq!(c.description(), Some("use the TS Admin"));
    }

    #[test]
    fn a_status_reading_is_its_value_and_a_row_shows_in_its_description() {
        let s = read_back(status("s", "Gateway", "bound", Tone::Ok)).unwrap();
        assert_eq!(s.value(), Some("bound"));
        let r = read_back(list_row("r", "Turn 1", "3 tools")).unwrap();
        assert_eq!(r.description(), Some("3 tools"));
    }
}

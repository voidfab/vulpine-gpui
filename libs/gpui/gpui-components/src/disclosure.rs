//! An explanation folded away. Policy paragraphs, how a number is computed and env switches go under a disclosure ("How
//! this works") closed by default, so a page's first screen shows state, not policy.
//!
//! A `Role::Group` named by its title, holding a `Role::Button` (the title, a chevron, the value "expanded" or
//! "collapsed") and, only while open, the body. The body closure runs only while open, so a closed disclosure lays out
//! one line. The open state lives in the window under the disclosure's id ([`gpui::Window::use_keyed_state`]),
//! closed at first. The arbitrary-body controls are instant; with `presence`, `unfold_rows` animates read-only details.

use gpui::{
    div, px, AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::a11y::{labeled, Name, Node};
use crate::theme::{self, ink, Tone};

#[cfg(feature = "presence")]
#[path = "disclosure_unfold.rs"]
mod unfold;
#[cfg(feature = "presence")]
pub use unfold::unfold_rows;

/// The chevron and the button's value for an open or closed disclosure.
pub fn marks(open: bool) -> (&'static str, &'static str) {
    if open {
        ("\u{25be}", "expanded")
    } else {
        ("\u{25b8}", "collapsed")
    }
}

/// The disclosure with an explicit state: `on_toggle` runs on a press of the title; `body` is drawn only when `open`.
pub fn disclosure_with(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    open: bool,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    body: impl FnOnce() -> AnyElement,
) -> Node {
    disclosure_summary_with(id, title, None, open, on_toggle, body)
}

/// What a folded part says of itself, for the button's value: "collapsed, 4 of 5 running".
pub fn says(open: bool, summary: Option<&str>) -> String {
    let (_, value) = marks(open);
    match summary {
        Some(words) if !words.is_empty() => format!("{value}, {words}"),
        _ => value.to_string(),
    }
}

/// [`disclosure_with`] with a `summary`: one muted line after the title, drawn open or closed, that says what the
/// body holds in a few words ("4 of 5 running"), so a part folded away still answers at a glance. The summary is in
/// the button's value after the state word.
pub fn disclosure_summary_with(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    summary: Option<SharedString>,
    open: bool,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    body: impl FnOnce() -> AnyElement,
) -> Node {
    disclosure_header_with(id, title, summary, open, on_toggle, None, body)
}

/// [`disclosure_summary_with`] with a `trailing` control at the right end of the header's line (a page's own button
/// over the body, such as "Rearrange", that costs the page no line of its own). The title's button keeps the rest of
/// the line; with no `trailing` the header is drawn exactly as [`disclosure_summary_with`] draws it.
pub fn disclosure_header_with(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    summary: Option<SharedString>,
    open: bool,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
    trailing: Option<AnyElement>,
    body: impl FnOnce() -> AnyElement,
) -> Node {
    let id: SharedString = id.into();
    let title: SharedString = title.into();
    let (chevron, _) = marks(open);
    let value = says(open, summary.as_deref());
    let button = toggle(&id, &title, value, on_toggle).child(div().w(px(10.0)).child(chevron));
    // With a summary the title is the stronger of the two; alone it stays as it was (muted, plain on hover).
    let button = match summary.filter(|words| !words.is_empty()) {
        None => button.child(title.clone()),
        Some(words) => button
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ink(Tone::Plain))
                    .child(title.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(ink(Tone::Muted))
                    .child(words),
            ),
    };
    let header: AnyElement = match trailing {
        None => button.into_any_element(),
        Some(control) => div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme::space::S))
            .child(button.flex_1().min_w_0())
            .child(div().flex_none().child(control))
            .into_any_element(),
    };
    let mut group = labeled(ElementId::Name(id), Role::Group, Name::from(title))
        .flex()
        .flex_col()
        .gap(px(theme::space::S))
        .child(header);
    if open {
        group = group.child(
            div()
                .pl(px(theme::space::L))
                .text_size(px(theme::SIZE_SMALL))
                .text_color(ink(Tone::Soft))
                .child(body()),
        );
    }
    group
}

fn toggle(
    id: &str,
    title: &SharedString,
    value: String,
    on_toggle: impl Fn(&mut Window, &mut App) + 'static,
) -> Node {
    labeled(
        ElementId::Name(format!("{id}-toggle").into()),
        Role::Button,
        Name::from(title.clone()),
    )
    .value(value)
    .flex()
    .flex_row()
    .items_center()
    .gap(px(theme::space::S - 2.0))
    .cursor_pointer()
    .text_size(px(theme::SIZE_SMALL))
    .text_color(ink(Tone::Muted))
    .hover(|s| s.text_color(ink(Tone::Plain)))
    .on_click(move |_, window, cx| on_toggle(window, cx))
}

/// The disclosure, its open state kept by the window under `id` (closed at first).
pub fn disclosure(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
    body: impl FnOnce() -> AnyElement,
) -> Node {
    let id: SharedString = id.into();
    let state = window.use_keyed_state(ElementId::Name(format!("{id}-open").into()), cx, |_, _| {
        false
    });
    let open = *state.read(cx);
    disclosure_with(
        id,
        title,
        open,
        move |_, cx| {
            state.update(cx, |open, cx| {
                *open = !*open;
                cx.notify();
            })
        },
        body,
    )
}

/// A body of plain sentences, one paragraph each.
pub fn paragraphs<I, S>(lines: I) -> AnyElement
where
    I: IntoIterator<Item = S>,
    S: Into<SharedString>,
{
    div()
        .flex()
        .flex_col()
        .gap(px(theme::space::S - 2.0))
        .children(lines.into_iter().map(|l| div().child(l.into())))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    #[test]
    fn a_closed_disclosure_draws_no_body_and_says_collapsed() {
        let mut drawn = false;
        let node = read_back(disclosure_with(
            "d",
            "How this works",
            false,
            |_, _| {},
            || {
                drawn = true;
                div().into_any_element()
            },
        ))
        .expect("a node");
        assert!(!drawn, "the body is laid out only while open");
        assert_eq!(
            (node.role(), node.label()),
            (Role::Group, Some("How this works"))
        );
        assert_eq!(marks(false).1, "collapsed");
        assert_eq!(marks(true).1, "expanded");
        let mut drawn = false;
        let _ = disclosure_with(
            "d",
            "How this works",
            true,
            |_, _| {},
            || {
                drawn = true;
                div().into_any_element()
            },
        );
        assert!(drawn);
    }

    #[test]
    fn a_summary_rides_on_the_button_open_or_closed() {
        assert_eq!(says(false, None), "collapsed");
        assert_eq!(says(false, Some("")), "collapsed");
        assert_eq!(
            says(false, Some("4 of 5 running")),
            "collapsed, 4 of 5 running"
        );
        assert_eq!(
            says(true, Some("4 of 5 running")),
            "expanded, 4 of 5 running"
        );
        let node = read_back(disclosure_summary_with(
            "d",
            "Parts",
            Some("4 of 5 running".into()),
            false,
            |_, _| {},
            || div().into_any_element(),
        ))
        .expect("a node");
        assert_eq!((node.role(), node.label()), (Role::Group, Some("Parts")));
    }

    #[test]
    fn a_trailing_control_shares_the_header_and_the_body_stays_lazy() {
        let mut drawn = false;
        let node = read_back(disclosure_header_with(
            "d",
            "Speed",
            Some("4 cards".into()),
            false,
            |_, _| {},
            Some(div().child("Rearrange").into_any_element()),
            || {
                drawn = true;
                div().into_any_element()
            },
        ))
        .expect("a node");
        assert!(!drawn, "closed: no body, whatever the header carries");
        assert_eq!((node.role(), node.label()), (Role::Group, Some("Speed")));
    }
}

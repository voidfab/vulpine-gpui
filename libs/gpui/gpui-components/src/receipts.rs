//! A receipt list (an admin-panel component): what was pressed and what came of it, newest first, each row
//! marked done, refused or noted. Library-shaped: rows are the caller's words and a mark; nothing here knows where a
//! receipt was kept.
//!
//! - [`Mark`]: done, refused or noted, its tone and word;
//! - [`ReceiptLine`]: one row (its words, when, the mark, an optional reference such as a plan id);
//! - [`receipt_list`]: `Role::List` named by the caller, each row a `Role::ListItem` named by its words with the mark
//!   as its value and "when · reference" as its description; an empty list says the caller's empty words.
//!
//! At rest it draws nothing that moves (0 frames at rest).

use gpui::{div, px, ElementId, ParentElement, Role, SharedString, Styled};

use crate::a11y::{labeled, Name, Node};
use crate::theme::{self, ink, rgb, Tone};

/// What came of a press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Done,
    Refused,
    /// A result reported later or beside the press (a background run's outcome).
    Noted,
}

impl Mark {
    pub const fn word(self) -> &'static str {
        match self {
            Mark::Done => "done",
            Mark::Refused => "refused",
            Mark::Noted => "noted",
        }
    }

    pub const fn tone(self) -> Tone {
        match self {
            Mark::Done => Tone::Ok,
            Mark::Refused => Tone::Warn,
            Mark::Noted => Tone::Info,
        }
    }

    /// The mark's glyph in the row's gutter.
    pub const fn glyph(self) -> &'static str {
        match self {
            Mark::Done => "\u{2713}",
            Mark::Refused => "\u{2715}",
            Mark::Noted => "\u{2022}",
        }
    }
}

/// One receipt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptLine {
    pub words: SharedString,
    /// When, in the caller's words ("14:02:11", "2 min ago").
    pub when: SharedString,
    pub mark: Mark,
    /// A reference the row carries (a plan id), or empty.
    pub reference: SharedString,
}

impl ReceiptLine {
    /// The row's description: when, then the reference when there is one.
    pub fn described(&self) -> String {
        if self.reference.is_empty() {
            self.when.to_string()
        } else {
            format!("{} \u{b7} {}", self.when, self.reference)
        }
    }
}

/// The list: newest first as given; `empty` when there are no rows.
pub fn receipt_list(
    id: impl Into<SharedString>,
    name: impl Into<Name>,
    lines: &[ReceiptLine],
    empty: impl Into<SharedString>,
) -> Node {
    let id: SharedString = id.into();
    let mut list = labeled(ElementId::Name(id.clone()), Role::List, name)
        .flex()
        .flex_col()
        .gap(px(2.0));
    if lines.is_empty() {
        return list.child(
            div()
                .py(px(4.0))
                .text_size(px(theme::SIZE_SMALL))
                .text_color(ink(Tone::Muted))
                .child(empty.into()),
        );
    }
    for (i, line) in lines.iter().enumerate() {
        list = list.child(
            labeled(
                ElementId::Name(format!("{id}-{i}").into()),
                Role::ListItem,
                Name::from(line.words.to_string()),
            )
            .value(line.mark.word())
            .description(line.described())
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(4.0))
            .rounded(px(theme::RADIUS - 2.0))
            .bg(rgb(theme::SLATE_850))
            .text_size(px(theme::SIZE_SMALL))
            .child(
                div()
                    .flex_none()
                    .w(px(14.0))
                    .text_color(ink(line.mark.tone()))
                    .child(line.mark.glyph()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(ink(Tone::Plain))
                    .child(line.words.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(theme::MONO)
                    .text_size(px(theme::SIZE_TINY))
                    .text_color(ink(Tone::Muted))
                    .child(line.described()),
            ),
        );
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    #[test]
    fn marks_have_their_own_words_and_tones() {
        let marks = [Mark::Done, Mark::Refused, Mark::Noted];
        let words: std::collections::BTreeSet<_> = marks.iter().map(|m| m.word()).collect();
        assert_eq!(words.len(), 3);
        assert_ne!(Mark::Done.tone(), Mark::Refused.tone());
    }

    #[test]
    fn a_line_says_when_and_its_reference_and_the_list_is_named() {
        let line = ReceiptLine {
            words: "gateway_restart applied".into(),
            when: "14:02:11".into(),
            mark: Mark::Done,
            reference: "plan-7".into(),
        };
        assert_eq!(line.described(), "14:02:11 \u{b7} plan-7");
        let bare = ReceiptLine {
            reference: SharedString::default(),
            ..line.clone()
        };
        assert_eq!(bare.described(), "14:02:11");
        let list = read_back(receipt_list("r", "Receipts", &[line], "None yet.")).expect("a node");
        assert_eq!((list.role(), list.label()), (Role::List, Some("Receipts")));
    }
}

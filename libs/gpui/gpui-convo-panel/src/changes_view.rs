//! The Changes list drawn: a row per file the model changed (its name, its folder, its added and removed counts) and a
//! file's diff, unified (one column, a mark and both line numbers) or split (the old side beside the new). Drawn from
//! [`crate::changes`]'s plain data and a [`Tokens`]: added lines in the look's ok colours, removed lines in its error
//! colours, so a host's theme carries over. The list is static; [`line_flow`] takes a host-supplied phase.

use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, AnyElement, Div, ElementId, IntoElement, ParentElement, Rgba, Role, SharedString,
    Stateful, StatefulInteractiveElement, Styled,
};

use crate::a11y::labeled;
use crate::changes::{split_rows_within, ChangeKind, DiffKind, DiffLine, FileChange, Hunk};
use crate::look::Tokens;

#[path = "change_flow.rs"]
mod flow;
pub use flow::line_flow;

/// The most lines a diff draws for one file; the rest are counted under it (a whole generated file stays cheap).
pub const DRAWN_LINES: usize = 800;
/// The most characters one drawn line shapes (a minified file's one long line stays cheap); the rest is cut.
pub const DRAWN_CHARS: usize = 400;

/// What a line draws: tabs as four spaces, at most [`DRAWN_CHARS`] characters, a lone space for an empty line.
pub fn drawn_text(text: &str) -> String {
    if text.is_empty() {
        return " ".to_string();
    }
    let mut out = String::with_capacity(text.len().min(DRAWN_CHARS * 4));
    for (n, c) in text.chars().enumerate() {
        if n == DRAWN_CHARS {
            out.push('\u{2026}');
            break;
        }
        if c == '\t' {
            out.push_str("    ");
        } else {
            out.push(c);
        }
    }
    out
}

/// How a diff is laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DiffMode {
    /// One column: each line once, a removed line above the line that replaced it.
    #[default]
    Unified,
    /// Two columns: the old file on the left, the new on the right, a removal beside its replacement.
    Split,
}

impl DiffMode {
    /// The mode's key and its word ("unified", "split").
    pub fn key(self) -> &'static str {
        match self {
            DiffMode::Unified => "unified",
            DiffMode::Split => "split",
        }
    }

    pub fn parse(word: &str) -> Option<DiffMode> {
        match word {
            "unified" => Some(DiffMode::Unified),
            "split" => Some(DiffMode::Split),
            _ => None,
        }
    }
}

/// "+3 −1" in the look's ok and error colours.
pub fn stat(added: usize, removed: usize, look: &Tokens) -> Div {
    let k = &look.colors;
    div()
        .flex()
        .flex_row()
        .gap(px(6.0))
        .flex_none()
        .text_size(px(look.fonts.size_small))
        .font_family(look.fonts.mono.clone())
        .child(div().text_color(k.action_ok).child(format!("+{added}")))
        .child(
            div()
                .text_color(k.action_error)
                .child(format!("\u{2212}{removed}")),
        )
}

/// The words a file's row reads as: "a.rs in src, edited twice, 3 added, 1 removed".
pub fn row_words(file: &FileChange) -> String {
    let did = match (file.last, file.edits) {
        (ChangeKind::Written, 1) => "written".to_string(),
        (ChangeKind::Edited, 1) => "edited".to_string(),
        (_, 2) => "changed twice".to_string(),
        (_, n) => format!("changed {n} times"),
    };
    let place = if file.folder().is_empty() {
        String::new()
    } else {
        format!(" in {}", file.folder())
    };
    format!(
        "{}{place}, {did}, {} added, {} removed",
        file.name(),
        file.added,
        file.removed
    )
}

/// One file's row: its name, its folder under it and its counts; `selected` draws it on the card ground with a rule
/// at its leading edge. A button: the caller gives it its click.
pub fn file_row(
    id: impl Into<ElementId>,
    file: &FileChange,
    selected: bool,
    look: &Tokens,
) -> Stateful<Div> {
    let k = &look.colors;
    let mark = if file.last == ChangeKind::Written {
        "new"
    } else {
        "edit"
    };
    labeled(id, Role::Button, format!("Changed file {}", file.path))
        .aria_description(row_words(file))
        .when(selected, |el| el.aria_value("shown"))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .border_l_2()
        .border_color(if selected { k.user_echo } else { k.page })
        .when(selected, |el| el.bg(k.card))
        .cursor_pointer()
        .child(
            div()
                .flex_none()
                .w(px(34.0))
                .text_size(px(look.fonts.size_small - 1.0))
                .font_family(look.fonts.mono.clone())
                .text_color(k.user_echo)
                .child(mark),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_size(px(look.fonts.size_body))
                        .text_color(k.text)
                        .child(file.name().to_string()),
                )
                .when(!file.folder().is_empty(), |el| {
                    el.child(
                        div()
                            .truncate()
                            .text_size(px(look.fonts.size_small))
                            .font_family(look.fonts.mono.clone())
                            .text_color(k.user_echo)
                            .child(file.folder().to_string()),
                    )
                }),
        )
        .child(stat(file.added, file.removed, look))
}

/// The colours a line is drawn in: its words and its ground.
fn line_colours(kind: DiffKind, look: &Tokens) -> (Rgba, Option<Rgba>) {
    let k = &look.colors;
    match kind {
        DiffKind::Added => (k.action_ok, Some(k.action_ok_bg)),
        DiffKind::Removed => (k.action_error, Some(k.action_error_bg)),
        DiffKind::Context => (k.assistant_text, None),
    }
}

fn mark(kind: DiffKind) -> &'static str {
    match kind {
        DiffKind::Added => "+",
        DiffKind::Removed => "\u{2212}",
        DiffKind::Context => " ",
    }
}

/// A line number in the gutter (blank on the side the line is absent from).
fn gutter(number: Option<u32>, look: &Tokens) -> Div {
    div()
        .flex_none()
        .w(px(34.0))
        .pr(px(6.0))
        .flex()
        .justify_end()
        .text_color(look.colors.user_echo)
        .child(number.map(|n| n.to_string()).unwrap_or_default())
}

/// The code of one line: one line high, cut at the column's edge (never wrapped, so the two sides stay aligned).
fn code(text: &str, color: Rgba) -> Div {
    div()
        .flex_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_color(color)
        .child(drawn_text(text))
}

/// A unified line: both numbers, the mark, the code.
fn unified_line(line: &DiffLine, look: &Tokens) -> Div {
    let (color, ground) = line_colours(line.kind, look);
    div()
        .flex()
        .flex_row()
        .w_full()
        .when_some(ground, |el, g| el.bg(g))
        .child(gutter(line.old, look))
        .child(gutter(line.new, look))
        .child(
            div()
                .flex_none()
                .w(px(14.0))
                .text_color(color)
                .child(mark(line.kind)),
        )
        .child(code(&line.text, color))
}

/// One side of a split row: its number and its code, or an empty cell of the same height.
fn split_cell(line: Option<&DiffLine>, old_side: bool, look: &Tokens) -> Div {
    let cell = div().flex_1().min_w(px(0.0)).flex().flex_row();
    match line {
        Some(line) => {
            let (color, ground) = line_colours(line.kind, look);
            let number = if old_side { line.old } else { line.new };
            cell.when_some(ground, |el, g| el.bg(g))
                .child(gutter(number, look))
                .child(code(&line.text, color))
        }
        None => cell.bg(look.colors.card).child(" "),
    }
}

/// A hunk's head: its ranges in the small mono face on the card ground.
fn hunk_head(hunk: &Hunk, look: &Tokens) -> Div {
    div()
        .w_full()
        .px(px(8.0))
        .py(px(2.0))
        .bg(look.colors.card)
        .text_color(look.colors.user_echo)
        .child(hunk.header())
}

/// A file's diff: every hunk's head and its lines, in `mode`; at most [`DRAWN_LINES`] lines, the rest counted.
pub fn diff(
    id: impl Into<ElementId>,
    file: &FileChange,
    mode: DiffMode,
    look: &Tokens,
) -> AnyElement {
    let mut budget = DRAWN_LINES;
    let mut body: Vec<AnyElement> = Vec::new();
    // Lines, in both layouts: the lines a file keeps but does not draw, and those it no longer keeps.
    let mut left_out = file.cut;
    for hunk in &file.hunks {
        if budget == 0 {
            left_out += hunk.lines.len();
            continue;
        }
        body.push(hunk_head(hunk, look).into_any_element());
        match mode {
            DiffMode::Unified => {
                for line in &hunk.lines {
                    if budget == 0 {
                        left_out += 1;
                        continue;
                    }
                    budget -= 1;
                    body.push(unified_line(line, look).into_any_element());
                }
            }
            DiffMode::Split => {
                let (rows, held) = split_rows_within(hunk, budget);
                left_out += hunk.lines.len() - held;
                budget -= rows.len();
                for row in rows {
                    body.push(
                        div()
                            .flex()
                            .flex_row()
                            .w_full()
                            .gap(px(2.0))
                            .child(split_cell(row.old.as_ref(), true, look))
                            .child(split_cell(row.new.as_ref(), false, look))
                            .into_any_element(),
                    );
                }
            }
        }
    }
    let name: SharedString = format!("Diff of {}", file.path).into();
    labeled(id, Role::Group, name)
        .aria_description(format!(
            "{}, {} hunks, {} view",
            row_words(file),
            file.hunks.len(),
            mode.key()
        ))
        .flex()
        .flex_col()
        .w_full()
        .rounded(px(8.0))
        .border_1()
        .border_color(look.colors.border)
        .overflow_hidden()
        .text_size(px(look.fonts.size_small))
        .font_family(look.fonts.mono.clone())
        .children(body)
        .when(left_out > 0, |el| {
            el.child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .text_color(look.colors.user_echo)
                    .child(format!("{left_out} more lines not shown")),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::changes::{added_hunks, split_rows, ChangeList};

    #[test]
    fn a_long_line_draws_cut_and_tabs_draw_as_spaces() {
        let long = "x".repeat(1 << 20);
        let drawn = drawn_text(&long);
        assert_eq!(
            drawn.chars().count(),
            DRAWN_CHARS + 1,
            "the cut and its ellipsis"
        );
        assert_eq!(drawn_text("\ta"), "    a");
        assert_eq!(drawn_text(""), " ");
    }

    #[test]
    fn split_rows_stop_at_the_budget_and_say_how_many_lines_they_hold() {
        let hunk = &added_hunks(&"a\n".repeat(3_000))[0];
        let (rows, held) = split_rows_within(hunk, 800);
        assert_eq!((rows.len(), held), (800, 800));
        let mut list = ChangeList::new();
        list.record_patch("--- a/x\n+++ b/x\n@@ -1,3 +1,3 @@\n c\n-a\n+b\n c\n");
        let hunk = &list.files()[0].hunks[0];
        let (rows, held) = split_rows_within(hunk, 2);
        assert_eq!(
            (rows.len(), held),
            (2, 3),
            "a context row holds one line, a paired row two"
        );
        assert_eq!(split_rows_within(hunk, usize::MAX).0, split_rows(hunk));
    }
}

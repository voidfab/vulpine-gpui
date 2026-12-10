//! row_list (the L6): a list of hairline rows, lighter than a [`crate::card::Card`] or a [`crate::table::Table`], and
//! the toned lines of a few sentences.
//!
//! - [`RowList`]: a `Role::List` named by the caller, each [`RowItem`] a `Role::ListItem`. A row's pieces stack in
//!   the order given: a line at the small size in a tone's ink ([`RowItem::line`]), the same after a lead in the mono
//!   face in a column of its own ([`RowItem::lead_line`]: a host, an id, a time), a tool's own word as a line in the
//!   mono face ([`RowItem::mono_line`]), smaller note lines ([`RowItem::note`], [`RowItem::note_mono`]) and the
//!   caller's own elements ([`RowItem::child`]: a line of chips, a control). [`RowRule`] says where the hairlines go:
//!   over every row (a list under a card's header or a note), between rows, or nowhere.
//! - [`ToneLines`]: sentences one under another at the small size, each in a tone's ink, the first in one ink and the
//!   rest in another ([`ToneLines::first_then`]: what a card says first, then what qualifies it), a tool's own word in
//!   the mono face among them ([`ToneLines::mono`]).
//!
//! Library-shaped: words, tones and elements in, no app types, no words of its own (the caller names the list and
//! each row, and says what a row shows).

use gpui::{
    div, px, AnyElement, Div, ElementId, IntoElement, ParentElement, Role, SharedString, Stateful,
    Styled,
};

use crate::a11y::{labeled, Name, Node};
use crate::theme::{self, ink, rgb, Tone};

/// The lead column's default width in points (fits a host's name or a clock time in the mono face).
pub const LEAD_WIDTH: f32 = 120.0;

/// The room between a row's lead column and its line, in points.
const LEAD_GAP: f32 = theme::space::M;

/// The room between two of [`ToneLines`]' lines, in points.
const LINE_GAP: f32 = 2.0;

/// Where a list's hairlines go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowRule {
    /// Over every row, the first too: a list under a card's header or a note.
    Every,
    /// Over every row but the first: a list that starts its box.
    Between,
    /// No hairlines: the rows' own room parts them.
    Off,
}

impl RowRule {
    /// Whether row `i` (from 0) has a hairline over it.
    pub fn over(self, i: usize) -> bool {
        match self {
            RowRule::Every => true,
            RowRule::Between => i > 0,
            RowRule::Off => false,
        }
    }
}

/// One piece of a row, top to bottom.
enum Piece {
    /// A line at the small size in a tone's ink, after its lead (in the mono face, in the lead column) when it has one.
    Line {
        lead: Option<SharedString>,
        words: SharedString,
        tone: Tone,
        mono: bool,
    },
    /// A smaller line.
    Note {
        words: SharedString,
        tone: Tone,
        mono: bool,
    },
    Element(AnyElement),
}

/// One row: its name and what it says to a screen reader, and its pieces.
pub struct RowItem {
    name: SharedString,
    says: Option<SharedString>,
    pieces: Vec<Piece>,
}

impl RowItem {
    /// A row called `name`, nothing drawn in it yet.
    pub fn named(name: impl Into<SharedString>) -> RowItem {
        RowItem {
            name: name.into(),
            says: None,
            pieces: Vec::new(),
        }
    }

    /// A row of one line, after its lead when it has one: named by the lead, else by the line, and saying the line.
    pub fn of(
        lead: Option<impl Into<SharedString>>,
        words: impl Into<SharedString>,
        tone: Tone,
    ) -> RowItem {
        let words: SharedString = words.into();
        match lead {
            Some(lead) => {
                let lead: SharedString = lead.into();
                RowItem::named(lead.clone())
                    .says(words.clone())
                    .lead_line(lead, words, tone)
            }
            None => RowItem::named(words.clone())
                .says(words.clone())
                .line(words, tone),
        }
    }

    /// What the row shows now, read after its name.
    pub fn says(mut self, words: impl Into<SharedString>) -> RowItem {
        self.says = Some(words.into());
        self
    }

    /// A line at the small size in `tone`'s ink.
    pub fn line(mut self, words: impl Into<SharedString>, tone: Tone) -> RowItem {
        self.pieces.push(Piece::Line {
            lead: None,
            words: words.into(),
            tone,
            mono: false,
        });
        self
    }

    /// A line in the mono face at the small size: a tool's or the gateway's own word (an id, a path, a reason).
    pub fn mono_line(mut self, words: impl Into<SharedString>, tone: Tone) -> RowItem {
        self.pieces.push(Piece::Line {
            lead: None,
            words: words.into(),
            tone,
            mono: true,
        });
        self
    }

    /// A line after its lead: the lead in the mono face in the list's lead column, then the line in `tone`'s ink.
    pub fn lead_line(
        mut self,
        lead: impl Into<SharedString>,
        words: impl Into<SharedString>,
        tone: Tone,
    ) -> RowItem {
        self.pieces.push(Piece::Line {
            lead: Some(lead.into()),
            words: words.into(),
            tone,
            mono: false,
        });
        self
    }

    /// A smaller line in `tone`'s ink (what qualifies the line over it).
    pub fn note(mut self, words: impl Into<SharedString>, tone: Tone) -> RowItem {
        self.pieces.push(Piece::Note {
            words: words.into(),
            tone,
            mono: false,
        });
        self
    }

    /// A smaller line in the mono face (a command to run, a tool's own word).
    pub fn note_mono(mut self, words: impl Into<SharedString>, tone: Tone) -> RowItem {
        self.pieces.push(Piece::Note {
            words: words.into(),
            tone,
            mono: true,
        });
        self
    }

    /// The caller's own element, here in the row's order.
    pub fn child(mut self, element: impl IntoElement) -> RowItem {
        self.pieces.push(Piece::Element(element.into_any_element()));
        self
    }

    /// The row's name and what it says, as a screen reader gets them.
    pub fn words(&self) -> (&str, Option<&str>) {
        (self.name.as_ref(), self.says.as_deref())
    }

    /// How many pieces the row draws.
    pub fn len(&self) -> usize {
        self.pieces.len()
    }

    /// Whether the row draws nothing yet.
    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }
}

/// A line of words at `size` in `tone`'s ink, in the mono face when it is a tool's own word.
fn words_line(words: SharedString, tone: Tone, size: f32, mono: bool) -> Div {
    let line = div().text_size(px(size)).text_color(ink(tone)).child(words);
    if mono {
        line.font_family(theme::MONO)
    } else {
        line
    }
}

/// The list. Its rows' ids are `(row id, i)`, the row id the list's own unless [`RowList::row_id`] gives another.
pub struct RowList {
    id: &'static str,
    row_id: &'static str,
    name: Name,
    says: Option<SharedString>,
    rule: RowRule,
    pad: (f32, f32),
    gap: f32,
    lead_width: f32,
    rows: Vec<RowItem>,
}

impl RowList {
    /// An empty list called `name`: a hairline between rows, each row inset [`theme::space::L`] at its sides and
    /// [`theme::space::S`] over and under, its pieces touching.
    pub fn new(id: &'static str, name: impl Into<Name>) -> RowList {
        RowList {
            id,
            row_id: id,
            name: name.into(),
            says: None,
            rule: RowRule::Between,
            pad: (theme::space::L, theme::space::S),
            gap: 0.0,
            lead_width: LEAD_WIDTH,
            rows: Vec::new(),
        }
    }

    /// The id the rows are numbered under, when it is not the list's own.
    pub fn row_id(mut self, id: &'static str) -> RowList {
        self.row_id = id;
        self
    }

    /// What the list shows now, read after its name (how many rows, in the caller's words).
    pub fn says(mut self, words: impl Into<SharedString>) -> RowList {
        self.says = Some(words.into());
        self
    }

    /// Where the hairlines go.
    pub fn rule(mut self, rule: RowRule) -> RowList {
        self.rule = rule;
        self
    }

    /// Each row's inset in points: `x` at its sides, `y` over and under.
    pub fn pad(mut self, x: f32, y: f32) -> RowList {
        self.pad = (x.max(0.0), y.max(0.0));
        self
    }

    /// The room between a row's pieces, in points.
    pub fn gap(mut self, gap: f32) -> RowList {
        self.gap = gap.max(0.0);
        self
    }

    /// The lead column's width in points.
    pub fn lead_width(mut self, width: f32) -> RowList {
        self.lead_width = width.max(0.0);
        self
    }

    /// One more row.
    pub fn row(mut self, row: RowItem) -> RowList {
        self.rows.push(row);
        self
    }

    /// More rows, in order.
    pub fn rows(mut self, rows: impl IntoIterator<Item = RowItem>) -> RowList {
        self.rows.extend(rows);
        self
    }

    /// How many rows the list has.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the list has no row.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Row `i` as its node: a `Role::ListItem` named by the row, its pieces stacked.
    fn row_node(&self, i: usize, row: RowItem) -> Node {
        let id = ElementId::NamedInteger(SharedString::new_static(self.row_id), i as u64);
        let mut node = labeled(id, Role::ListItem, Name::from(row.name))
            .flex()
            .flex_col()
            .px(px(self.pad.0))
            .py(px(self.pad.1));
        if let Some(says) = row.says {
            node = node.description(says);
        }
        if self.gap > 0.0 {
            node = node.gap(px(self.gap));
        }
        if self.rule.over(i) {
            node = node.border_t_1().border_color(rgb(theme::role::LINE));
        }
        for piece in row.pieces {
            node = match piece {
                Piece::Line {
                    lead: Some(lead),
                    words,
                    tone,
                    mono,
                } => node.child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(LEAD_GAP))
                        .text_size(px(theme::SIZE_SMALL))
                        .child(
                            div()
                                .w(px(self.lead_width))
                                .flex_none()
                                .font_family(theme::MONO)
                                .text_color(rgb(theme::role::HINT))
                                .child(lead),
                        )
                        .child(
                            words_line(words, tone, theme::SIZE_SMALL, mono)
                                .flex_1()
                                .min_w_0(),
                        ),
                ),
                Piece::Line {
                    lead: None,
                    words,
                    tone,
                    mono,
                } => node.child(words_line(words, tone, theme::SIZE_SMALL, mono)),
                Piece::Note { words, tone, mono } => {
                    node.child(words_line(words, tone, theme::SIZE_TINY, mono))
                }
                Piece::Element(element) => node.child(element),
            };
        }
        node
    }

    /// The list as its node (a `Role::List`), for a caller that goes on styling it.
    pub fn node(mut self) -> Node {
        let mut list = labeled(self.id, Role::List, self.name.clone())
            .flex()
            .flex_col();
        if let Some(says) = self.says.take() {
            list = list.description(says);
        }
        for (i, row) in std::mem::take(&mut self.rows).into_iter().enumerate() {
            list = list.child(self.row_node(i, row));
        }
        list
    }
}

impl IntoElement for RowList {
    type Element = Stateful<Div>;

    fn into_element(self) -> Stateful<Div> {
        self.node().into_element()
    }
}

/// Sentences one under another at the small size, each in a tone's ink.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToneLines {
    lines: Vec<(SharedString, Tone, bool)>,
}

impl ToneLines {
    /// No lines yet.
    pub fn new() -> ToneLines {
        ToneLines::default()
    }

    /// One more line in `tone`'s ink.
    pub fn line(mut self, words: impl Into<SharedString>, tone: Tone) -> ToneLines {
        self.lines.push((words.into(), tone, false));
        self
    }

    /// One more line in the mono face: a tool's or the gateway's own word.
    pub fn mono(mut self, words: impl Into<SharedString>, tone: Tone) -> ToneLines {
        self.lines.push((words.into(), tone, true));
        self
    }

    /// More lines: the first of them in `first`'s ink, the rest in `rest`'s (what is said first, then what
    /// qualifies it).
    pub fn first_then<W: Into<SharedString>>(
        mut self,
        lines: impl IntoIterator<Item = W>,
        first: Tone,
        rest: Tone,
    ) -> ToneLines {
        for (i, words) in lines.into_iter().enumerate() {
            let tone = if i == 0 { first } else { rest };
            self.lines.push((words.into(), tone, false));
        }
        self
    }

    /// Each line's tone, in order.
    pub fn tones(&self) -> Vec<Tone> {
        self.lines.iter().map(|(_, tone, _)| *tone).collect()
    }

    /// How many lines there are.
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    /// Whether there is no line.
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// The lines as their box, for a caller that goes on styling it (an inset, more children under them).
    pub fn stack(self) -> Div {
        let mut out = div().flex().flex_col().gap(px(LINE_GAP));
        for (words, tone, mono) in self.lines {
            out = out.child(words_line(words, tone, theme::SIZE_SMALL, mono));
        }
        out
    }
}

impl IntoElement for ToneLines {
    type Element = Div;

    fn into_element(self) -> Div {
        self.stack()
    }
}

#[cfg(test)]
#[path = "row_list_tests.rs"]
mod tests;

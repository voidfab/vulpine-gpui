//! A row table (`Role::Table`), labeled by construction: one header row of column titles, then one `Role::Row` per data
//! row, each cell sharing its column's width (the shadow Admin's catalog tables; the Admin's `RowTable.tsx` look).
//! Library-shaped: no app types, only text, shares and elements.
//!
//! Widths are flex shares, so every row of one table lines its cells up without measuring text: a column's cell in
//! each row gets `share / sum(shares)` of the row (`flex-basis: 0`, `flex-grow: share`). A cell's text wraps inside
//! its column; nothing is cut. The table's description says its shape ("4 columns, 6 rows"); each row is named by
//! the caller (a stable name, its first column as a rule) and says its cells in its description, so a screen reader
//! reads a row as a sentence.
//!
//! A row may take a click ([`Table::clickable_row`]): the caller's handler runs on a press anywhere in the row, and a
//! [`RowMark::Chosen`] row is drawn on a lighter ground with the value "chosen" (the Admin's picked tool row).
//!
//! A column of single tokens (ids, hosts, kinds, codes) is [`Column::token`]: one line, cut with an ellipsis, never
//! broken mid-word (say the full text in the row's description); [`Column::numeric`] right-aligns a number on one line;
//! [`Column::actions`] is the row's last column for its buttons (right-aligned, never cut); [`Column::min`] keeps a
//! column at least so wide; and [`Table::dense`] draws 26-point rows for long lists.
//!
//! A row may open its detail in place ([`Table::detail_row`]): a press on the row toggles it (its value "expanded" or
//! "collapsed"), and while open a `Role::Group` "<row> details" is drawn right under it across the whole table on a
//! sunken ground. Which row is open is the caller's ([`OpenRow`] keeps one per table in the window); the detail is
//! built only while open, and nothing animates.
//!
//! A clickable or detail row that is not already on its lighter ground takes a ground in over 150 ms under the pointer
//! and out again ([`crate::presence::HoverFade`]; at rest no frame is asked).

/// The table's text budget, per cell and per frame.
#[path = "table_budget.rs"]
pub mod budget;

use std::rc::Rc;

use gpui::{
    div, px, AnyElement, App, ClickEvent, Div, ElementId, Entity, IntoElement, ParentElement, Role,
    SharedString, Stateful, StatefulInteractiveElement, Styled, Window,
};

use crate::a11y::{labeled, Name, Node};
use crate::live_list::RowFx;
use crate::presence::HoverFade;
use crate::theme::{self, rgb, Tone};

#[path = "table_sieve.rs"]
mod sieve;
pub use sieve::{Particle, Sieve};

/// How a column lays its cells out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColumnFit {
    /// Words wrap inside the column (a sentence).
    #[default]
    Wrap,
    /// One line, cut with an ellipsis (an id, a host, a kind, a code).
    Token,
    /// One line, right-aligned (a number, with tabular figures where the font has them).
    Numeric,
    /// The row's buttons: one line, right-aligned, never cut.
    Actions,
}

/// One column: its title in the header row and its share of the table's width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    pub title: &'static str,
    /// The column's width relative to the others (any positive number; `1.0` each for equal columns).
    pub share: f32,
    /// How its cells lay out.
    pub fit: ColumnFit,
    /// Its least width in points (0: none).
    pub min: f32,
}

impl Column {
    /// A column of words that wrap.
    pub const fn new(title: &'static str, share: f32) -> Column {
        Column {
            title,
            share,
            fit: ColumnFit::Wrap,
            min: 0.0,
        }
    }

    /// A column of single tokens: one line, an ellipsis, never broken mid-word.
    pub const fn token(title: &'static str, share: f32) -> Column {
        Column::new(title, share).fit(ColumnFit::Token)
    }

    /// A column of numbers, right-aligned on one line.
    pub const fn numeric(title: &'static str, share: f32) -> Column {
        Column::new(title, share).fit(ColumnFit::Numeric)
    }

    /// The row's buttons, right-aligned, never cut.
    pub const fn actions(title: &'static str, share: f32) -> Column {
        Column::new(title, share).fit(ColumnFit::Actions)
    }

    /// The same column laid out as `fit`.
    pub const fn fit(self, fit: ColumnFit) -> Column {
        Column { fit, ..self }
    }

    /// The same column at least `points` wide.
    pub const fn min(self, points: f32) -> Column {
        Column {
            min: points,
            ..self
        }
    }
}

/// The horizontal padding of a cell (the Admin's `px-4`).
pub const CELL_PAD_X: f32 = 16.0;
/// The vertical padding of a cell (the Admin's `py-1.5`).
pub const CELL_PAD_Y: f32 = 6.0;
/// A dense row's vertical padding (26-point rows at the body size).
pub const DENSE_PAD_Y: f32 = 3.0;

/// Whether a clickable row is the one picked now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowMark {
    #[default]
    Plain,
    /// Drawn on a lighter ground, its value "chosen".
    Chosen,
}

/// A table on its way to an element: [`Table::new`] draws the header, [`Table::row`] adds a row.
pub struct Table {
    /// The table's id in words: its rows' hover fades are keyed under it.
    key: SharedString,
    node: Node,
    layout: Vec<Column>,
    columns: usize,
    rows: usize,
    pad_y: f32,
    /// The next row's wash and dimming ([`Table::fx`]).
    fx: RowFx,
}

/// One cell: its column's share of the row, the caller's content inside the Admin's cell padding, laid out as the
/// column's [`ColumnFit`] says.
fn cell(column: &Column, pad_y: f32, content: AnyElement) -> Div {
    let cell = div()
        .flex_basis(px(0.0))
        .flex_grow(column.share.max(0.01))
        .min_w(px(column.min))
        .px(px(CELL_PAD_X))
        .py(px(pad_y));
    match column.fit {
        ColumnFit::Wrap => cell.child(content),
        ColumnFit::Token => cell
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(content),
        ColumnFit::Numeric => cell
            .flex()
            .flex_row()
            .justify_end()
            .whitespace_nowrap()
            .child(content),
        ColumnFit::Actions => cell
            .flex()
            .flex_row()
            .flex_none()
            .justify_end()
            .gap(px(theme::space::S - 2.0))
            .whitespace_nowrap()
            .child(content),
    }
}

impl Table {
    /// A table named `name` with these columns (the header row is `Role::Row` "Columns", its titles in its
    /// description).
    pub fn new(id: impl Into<ElementId>, name: impl Into<Name>, columns: &[Column]) -> Table {
        let id: ElementId = id.into();
        let key = SharedString::from(format!("{id:?}"));
        let titles: Vec<&str> = columns.iter().map(|c| c.title).collect();
        let mut header = labeled("columns", Role::Row, "Columns")
            .description(titles.join(", "))
            .flex()
            .flex_row()
            .w_full()
            .text_size(px(theme::SIZE_SMALL))
            .text_color(theme::ink(Tone::Muted));
        for column in columns {
            header = header.child(cell(column, CELL_PAD_Y, column.title.into_any_element()));
        }
        Table {
            key,
            node: labeled(id, Role::Table, name)
                .flex()
                .flex_col()
                .w_full()
                .text_size(px(theme::SIZE_BODY))
                .child(header),
            layout: columns.to_vec(),
            columns: columns.len(),
            rows: 0,
            pad_y: CELL_PAD_Y,
            fx: RowFx::NONE,
        }
    }

    /// The next [`Table::row`] or [`Table::clickable_row`] takes this wash and opacity (a row just written, or one
    /// fading out: [`crate::live_list`]); the rows after it are plain again.
    pub fn fx(mut self, fx: RowFx) -> Table {
        self.fx = fx;
        self
    }

    /// The rows added after this are dense (26 points at the body size), for long lists.
    pub fn dense(mut self) -> Table {
        self.pad_y = DENSE_PAD_Y;
        self
    }

    /// The row's node: named `name`, saying `says`, one cell per column (a missing cell drawn empty, a cell past the
    /// last column dropped).
    fn line(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<Name>,
        says: impl Into<SharedString>,
        cells: impl IntoIterator<Item = AnyElement>,
    ) -> Node {
        let mut cells = cells.into_iter();
        let mut line = labeled(id, Role::Row, name)
            .description(says)
            .flex()
            .flex_row()
            .items_start()
            .w_full()
            .border_t_1()
            .border_color(rgb(theme::SLATE_800));
        for column in &self.layout {
            let content = cells.next().unwrap_or_else(|| div().into_any_element());
            line = line.child(cell(column, self.pad_y, content));
        }
        line
    }

    /// The key a row's hover fade lives under: the table's, then the row's.
    fn fade_key(&self, row: &ElementId) -> SharedString {
        format!("{}/{row:?}", self.key).into()
    }

    /// Adds a row named `name` that says `says` (its cells as a sentence) and draws `cells`, one per column in
    /// order: a missing cell is drawn empty, a cell past the last column is dropped.
    pub fn row(
        mut self,
        id: impl Into<ElementId>,
        name: impl Into<Name>,
        says: impl Into<SharedString>,
        cells: impl IntoIterator<Item = AnyElement>,
    ) -> Table {
        let line = self.line(id, name, says, cells);
        let line = std::mem::replace(&mut self.fx, RowFx::NONE).apply(line);
        self.node = self.node.child(line);
        self.rows += 1;
        self
    }

    /// Adds a row as [`Table::row`] does that runs `on_click` on a press anywhere in it; `mark` says whether it is
    /// the one picked now.
    pub fn clickable_row(
        mut self,
        id: impl Into<ElementId>,
        name: impl Into<Name>,
        says: impl Into<SharedString>,
        cells: impl IntoIterator<Item = AnyElement>,
        mark: RowMark,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Table {
        let id: ElementId = id.into();
        let fade = self.fade_key(&id);
        let fx = std::mem::replace(&mut self.fx, RowFx::NONE);
        let line = marked(self.line(id, name, says, cells), mark).on_click(on_click);
        // A plain row's ground fades in under the pointer; a chosen one is already on its lighter ground.
        self.node = match mark {
            // The hover tint owns a plain row's ground, so the wash goes under it.
            RowMark::Plain => self
                .node
                .child(HoverFade::new(fade, fx.dim(line), rgb(theme::role::RAISED)).over(fx.wash)),
            // A chosen row wears a lighter ground: the wash lies over it, as the hover tint does a plain row.
            RowMark::Chosen => {
                let line = fx.dim(line);
                self.node.child(match fx.wash {
                    Some(wash) => line.bg(crate::presence::composite(
                        wash,
                        rgb(theme::SLATE_800_QUIET),
                    )),
                    None => line,
                })
            }
        };
        self.rows += 1;
        self
    }

    /// Adds a row as [`Table::row`] does that opens `detail` in place under it (see the module notes).
    pub fn detail_row(
        mut self,
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        says: impl Into<SharedString>,
        cells: impl IntoIterator<Item = AnyElement>,
        detail: RowDetail,
    ) -> Table {
        let name: SharedString = name.into();
        let toggle = detail.on_toggle.clone();
        let id: ElementId = id.into();
        let fade = self.fade_key(&id);
        let line = self
            .detail_line(id, name.clone(), says, cells, detail.is_open())
            .on_click(move |_, window, cx| toggle(window, cx));
        self.node = if detail.is_open() {
            self.node.child(line)
        } else {
            self.node
                .child(HoverFade::new(fade, line, rgb(theme::role::RAISED)))
        };
        if let Some(body) = detail.body {
            self.node = self.node.child(detail_group(&name, body));
        }
        self.rows += 1;
        self
    }

    /// A detail row's own line: its value says open or closed, an open one on a lighter ground.
    fn detail_line(
        &self,
        id: impl Into<ElementId>,
        name: SharedString,
        says: impl Into<SharedString>,
        cells: impl IntoIterator<Item = AnyElement>,
        open: bool,
    ) -> Node {
        let line = self
            .line(id, Name::from(name), says, cells)
            .value(if open { "expanded" } else { "collapsed" })
            .cursor_pointer();
        if open {
            line.bg(rgb(theme::SLATE_800_QUIET))
        } else {
            line
        }
    }

    /// Data rows so far.
    pub fn len(&self) -> usize {
        self.rows
    }

    pub fn is_empty(&self) -> bool {
        self.rows == 0
    }
}

/// What a press on a detail row runs.
type OnToggle = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a [`Table::detail_row`] opens: the press handler, and the detail while open (`None`: closed).
pub struct RowDetail {
    on_toggle: OnToggle,
    body: Option<AnyElement>,
}

impl RowDetail {
    /// A closed row: a press runs `on_toggle`.
    pub fn closed(on_toggle: impl Fn(&mut Window, &mut App) + 'static) -> RowDetail {
        RowDetail {
            on_toggle: Rc::new(on_toggle),
            body: None,
        }
    }

    /// An open row showing `body`: a press runs `on_toggle`.
    pub fn open(
        on_toggle: impl Fn(&mut Window, &mut App) + 'static,
        body: AnyElement,
    ) -> RowDetail {
        RowDetail {
            on_toggle: Rc::new(on_toggle),
            body: Some(body),
        }
    }

    pub fn is_open(&self) -> bool {
        self.body.is_some()
    }
}

/// The one open row of a table, kept by the window under the table's id (none open at first).
#[derive(Clone)]
pub struct OpenRow(Entity<Option<SharedString>>);

impl OpenRow {
    /// The open row of the table `id` in this window.
    pub fn keep(id: impl Into<SharedString>, window: &mut Window, cx: &mut App) -> OpenRow {
        let id: SharedString = id.into();
        OpenRow(window.use_keyed_state(
            ElementId::Name(format!("{id}-open-row").into()),
            cx,
            |_, _| None,
        ))
    }

    /// Whether the row keyed `key` is the open one.
    pub fn is(&self, key: &str, cx: &App) -> bool {
        self.0.read(cx).as_deref() == Some(key)
    }

    /// The row's detail: open with `body()` when it is the open row (built only then), else closed; a press opens
    /// it (closing any other) or closes it.
    pub fn detail(
        &self,
        key: impl Into<SharedString>,
        cx: &App,
        body: impl FnOnce() -> AnyElement,
    ) -> RowDetail {
        let key: SharedString = key.into();
        let open = self.is(&key, cx);
        let state = self.0.clone();
        let toggle = move |_: &mut Window, cx: &mut App| {
            let key = key.clone();
            state.update(cx, |open, cx| {
                *open = if open.as_ref() == Some(&key) {
                    None
                } else {
                    Some(key)
                };
                cx.notify();
            });
        };
        if open {
            RowDetail::open(toggle, body())
        } else {
            RowDetail::closed(toggle)
        }
    }

    /// Opens the row keyed `key` (a gate state, or a caller that opens one from elsewhere).
    pub fn set(&self, key: Option<SharedString>, cx: &mut App) {
        self.0.update(cx, |open, cx| {
            *open = key;
            cx.notify();
        });
    }
}

/// An open row's detail: a group "<row> details" across the table on a sunken ground.
fn detail_group(name: &str, body: AnyElement) -> Node {
    labeled(
        ElementId::Name(format!("{name}-detail").into()),
        Role::Group,
        Name::from(format!("{name} details")),
    )
    .w_full()
    .px(px(CELL_PAD_X * 2.0))
    .py(px(theme::space::M))
    .bg(rgb(theme::role::SUNKEN))
    .text_size(px(theme::SIZE_SMALL))
    .text_color(theme::ink(Tone::Soft))
    .child(body)
}

/// A clickable row's look: the pointer, and a chosen row's ground and value.
fn marked(line: Node, mark: RowMark) -> Node {
    let line = line.cursor_pointer();
    match mark {
        RowMark::Plain => line,
        RowMark::Chosen => line.bg(rgb(theme::SLATE_800_QUIET)).value("chosen"),
    }
}

impl IntoElement for Table {
    type Element = Stateful<Div>;

    fn into_element(self) -> Self::Element {
        let shape = format!(
            "{} column{}, {} row{}",
            self.columns,
            if self.columns == 1 { "" } else { "s" },
            self.rows,
            if self.rows == 1 { "" } else { "s" }
        );
        self.node.description(shape).into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    const COLUMNS: [Column; 3] = [
        Column::new("verb", 1.0),
        Column::new("what it does", 3.0),
        Column::new("used", 1.0),
    ];

    #[test]
    fn a_table_is_named_and_says_its_shape() {
        let empty = Table::new("t", "Direct verbs", &COLUMNS);
        assert!(empty.is_empty());
        let node = read_back(empty).expect("a node");
        assert_eq!(
            (node.role(), node.label()),
            (Role::Table, Some("Direct verbs"))
        );
        assert_eq!(node.description(), Some("3 columns, 0 rows"));

        let table = Table::new("t", "Direct verbs", &COLUMNS)
            .row(
                ("verb", 0usize),
                "sitrep",
                "verb sitrep, used 6 in 30 days",
                ["sitrep".into_any_element()],
            )
            .row(
                ("verb", 1usize),
                "cancel",
                "verb cancel",
                ["cancel".into_any_element()],
            );
        assert_eq!(table.len(), 2);
        let node = read_back(table).unwrap();
        assert_eq!(node.description(), Some("3 columns, 2 rows"));
    }

    /// A token column never wraps, a numeric one right-aligns, the actions column is never cut.
    #[test]
    fn a_column_says_how_its_cells_fit() {
        assert_eq!(Column::new("what", 2.0).fit, ColumnFit::Wrap);
        let id = Column::token("id", 1.0).min(96.0);
        assert_eq!((id.fit, id.min, id.share), (ColumnFit::Token, 96.0, 1.0));
        assert_eq!(Column::numeric("calls", 1.0).fit, ColumnFit::Numeric);
        assert_eq!(Column::actions("", 1.0).fit, ColumnFit::Actions);
        let table = Table::new("t", "Hosts", &[id, Column::numeric("calls", 1.0)]).dense();
        assert_eq!(table.pad_y, DENSE_PAD_Y);
        let table = table.row(
            ("row", 0usize),
            "host 1",
            "host 1, 3 calls",
            ["internet_search".into_any_element(), "3".into_any_element()],
        );
        assert_eq!(table.len(), 1);
    }

    /// A detail row says whether it is open, an open one draws its detail group, and the detail is no row.
    #[test]
    fn a_detail_row_opens_its_detail_in_place() {
        let table = Table::new("t", "Sessions", &COLUMNS);
        for (open, value) in [(false, "collapsed"), (true, "expanded")] {
            let line =
                table.detail_line(("row", 0usize), "s-codec".into(), "s-codec, idle", [], open);
            let node = read_back(line).expect("a node");
            assert_eq!(
                (node.role(), node.label(), node.value()),
                (Role::Row, Some("s-codec"), Some(value))
            );
        }
        let group =
            read_back(detail_group("s-codec", "id s-codec".into_any_element())).expect("a node");
        assert_eq!(
            (group.role(), group.label()),
            (Role::Group, Some("s-codec details"))
        );
        let open = RowDetail::open(|_, _| {}, "id s-codec".into_any_element());
        assert!(open.is_open() && !RowDetail::closed(|_, _| {}).is_open());
        let table = table
            .detail_row(("row", 0usize), "s-codec", "s-codec, idle", [], open)
            .detail_row(
                ("row", 1usize),
                "s-tts",
                "s-tts",
                [],
                RowDetail::closed(|_, _| {}),
            );
        assert_eq!(table.len(), 2, "the detail is not a row");
        assert_eq!(
            read_back(table).unwrap().description(),
            Some("3 columns, 2 rows")
        );
    }

    #[test]
    fn a_clickable_row_counts_and_a_chosen_one_says_so() {
        let table = Table::new("t", "Per tool", &COLUMNS);
        let chosen = marked(
            table.line(("row", 0usize), "per tool fetch", "fetch: 3 calls", []),
            RowMark::Chosen,
        );
        let node = read_back(chosen).expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (Role::Row, Some("per tool fetch"), Some("chosen"))
        );
        let plain = marked(
            table.line(("row", 1usize), "per tool read", "read: 1 call", []),
            RowMark::Plain,
        );
        assert_eq!(read_back(plain).unwrap().value(), None);
        let table = table
            .clickable_row(
                ("row", 0usize),
                "per tool fetch",
                "fetch",
                [],
                RowMark::Chosen,
                |_, _, _| {},
            )
            .row(("row", 1usize), "per tool read", "read", []);
        assert_eq!(table.len(), 2);
        assert_eq!(
            read_back(table).unwrap().description(),
            Some("3 columns, 2 rows")
        );
    }
}

//! An action row, the buttons that start a piece of work drawn with the line that says how it went and the slot where
//! an asked-first write's confirm card shows.
//!
//! - the row: words before the buttons ([`ActionRow::before`]), the buttons and the fields among them
//!   ([`ActionRow::action`]), then words or a line after them ([`ActionRow::after`], [`ActionRow::inline`]: the
//!   "installing…" beside an install button);
//! - lines over the row ([`ActionRow::above`], [`ActionRow::status_above`]: a sign-in's "Finish in your browser")
//!   and under it ([`ActionRow::below`]: a plan's words, an argument read's answer);
//! - the confirm slot ([`ActionRow::confirm`]: the card [`super::write_card`] draws, its plan and then its receipt);
//! - the lines about the work, last ([`ActionRow::status`]: "installed 0.1.15", a refusal; [`ActionRow::result`]: an
//!   element in their place).
//!
//! Each line is an [`ActionLine`]: the caller's words in a state ([`ActionState`]: idle, working, done, failed) that
//! picks its ink unless told. The row's own state ([`ActionRow::state`]) is asked-first while its slot holds a card,
//! else its last line that is not idle. Library-shaped: no app type and no words of its own; the row adds no
//! accessibility node (its buttons, fields and the confirm card carry theirs).

use gpui::{div, px, AnyElement, Div, IntoElement, ParentElement, SharedString, Styled};

use crate::theme::{self, ink, Tone};

/// Where a row's work is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActionState {
    /// Nothing started, or a line that only says something (a caption, a hint).
    #[default]
    Idle,
    /// Started and not answered.
    Working,
    /// Answered: it was done.
    Done,
    /// Answered: it was not done, or it could not start.
    Failed,
    /// Asked first: the write's confirm card shows in the row's slot.
    Asked,
}

impl ActionState {
    /// The ink a line in this state takes unless its caller says otherwise.
    pub fn tone(self) -> Tone {
        match self {
            ActionState::Idle => Tone::Soft,
            ActionState::Working => Tone::Info,
            ActionState::Done => Tone::Ok,
            ActionState::Failed => Tone::Bad,
            ActionState::Asked => Tone::Warn,
        }
    }
}

/// One line about a row's work, in the caller's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionLine {
    state: ActionState,
    words: SharedString,
    tone: Tone,
}

impl ActionLine {
    /// `words` in `state`, in that state's ink. Private: the four constructors below are the only ways in, so no line
    /// is ever asked-first (only a row whose slot holds a confirm card is).
    fn new(state: ActionState, words: impl Into<SharedString>) -> ActionLine {
        ActionLine {
            state,
            words: words.into(),
            tone: state.tone(),
        }
    }

    /// Words that say something and report nothing (a caption, a hint).
    pub fn idle(words: impl Into<SharedString>) -> ActionLine {
        ActionLine::new(ActionState::Idle, words)
    }

    /// The work is under way.
    pub fn working(words: impl Into<SharedString>) -> ActionLine {
        ActionLine::new(ActionState::Working, words)
    }

    /// The work was done.
    pub fn done(words: impl Into<SharedString>) -> ActionLine {
        ActionLine::new(ActionState::Done, words)
    }

    /// The work was not done, or could not start: why.
    pub fn failed(words: impl Into<SharedString>) -> ActionLine {
        ActionLine::new(ActionState::Failed, words)
    }

    /// The line in `tone` in place of its state's ink.
    pub fn tone(mut self, tone: Tone) -> ActionLine {
        self.tone = tone;
        self
    }

    pub fn state(&self) -> ActionState {
        self.state
    }

    pub fn words(&self) -> &SharedString {
        &self.words
    }

    /// The ink it is drawn in.
    pub fn ink(&self) -> Tone {
        self.tone
    }

    fn draw(self, size: f32) -> AnyElement {
        div()
            .text_size(px(size))
            .text_color(ink(self.tone))
            .child(self.words)
            .into_any_element()
    }
}

/// An element or a line, in the place the caller put it.
enum Piece {
    Element(AnyElement),
    Line(ActionLine),
}

impl Piece {
    fn line(&self) -> Option<&ActionLine> {
        match self {
            Piece::Line(line) => Some(line),
            Piece::Element(_) => None,
        }
    }

    fn draw(self, size: f32) -> AnyElement {
        match self {
            Piece::Element(element) => element,
            Piece::Line(line) => line.draw(size),
        }
    }
}

/// What the row draws, top to bottom (its plan, read by the tests).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    Above(Option<ActionState>),
    Row {
        before: usize,
        actions: usize,
        after: usize,
    },
    Below(Option<ActionState>),
    Confirm,
    Line(Option<ActionState>),
}

/// A styling of the row's own element (its padding, its text), applied before its children.
type RowStyle = Box<dyn FnOnce(Div) -> Div>;

/// Buttons that start work, the line that says how it went and the confirm slot, on their way to an element.
pub struct ActionRow {
    above: Vec<Piece>,
    before: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    after: Vec<Piece>,
    below: Vec<Piece>,
    confirm: Option<AnyElement>,
    lines: Vec<Piece>,
    gap: f32,
    row_gap: f32,
    line_size: f32,
    wrap: bool,
    center: bool,
    start: bool,
    hold: bool,
    row_style: Option<RowStyle>,
}

impl Default for ActionRow {
    fn default() -> Self {
        Self::new()
    }
}

impl ActionRow {
    /// An empty row: 4 points between its lines, 8 between its buttons, its lines in the small size.
    pub fn new() -> ActionRow {
        ActionRow {
            above: Vec::new(),
            before: Vec::new(),
            actions: Vec::new(),
            after: Vec::new(),
            below: Vec::new(),
            confirm: None,
            lines: Vec::new(),
            gap: 4.0,
            row_gap: 8.0,
            line_size: theme::SIZE_SMALL,
            wrap: false,
            center: false,
            start: false,
            hold: false,
            row_style: None,
        }
    }

    /// Points between the lines, the row and the slot.
    pub fn gap(mut self, points: f32) -> ActionRow {
        self.gap = points;
        self
    }

    /// Points between the row's buttons.
    pub fn row_gap(mut self, points: f32) -> ActionRow {
        self.row_gap = points;
        self
    }

    /// The lines' text size (the small size unless told).
    pub fn line_size(mut self, points: f32) -> ActionRow {
        self.line_size = points;
        self
    }

    /// The buttons wrap onto a second line when the row is narrow.
    pub fn wrap(mut self) -> ActionRow {
        self.wrap = true;
        self
    }

    /// The row's items centred on one line (a large code beside its buttons).
    pub fn center(mut self) -> ActionRow {
        self.center = true;
        self
    }

    /// The lines and the row keep their own width, at the start, instead of the row's full width.
    pub fn align_start(mut self) -> ActionRow {
        self.start = true;
        self
    }

    /// The row keeps its place (and its gap) while it holds nothing, so the lines under it do not move when a button
    /// comes and goes.
    pub fn hold_row(mut self) -> ActionRow {
        self.hold = true;
        self
    }

    /// Styles the row's own element (its padding, the size and ink its words inherit).
    pub fn style_row(mut self, style: impl FnOnce(Div) -> Div + 'static) -> ActionRow {
        self.row_style = Some(Box::new(style));
        self
    }

    /// An element over the row; several follow in order.
    pub fn above(mut self, element: impl IntoElement) -> ActionRow {
        self.above.push(Piece::Element(element.into_any_element()));
        self
    }

    /// A line over the row (a sign-in's "finish in the browser", the refusal before "Try again").
    pub fn status_above(mut self, line: ActionLine) -> ActionRow {
        self.above.push(Piece::Line(line));
        self
    }

    /// Words in the row, before the buttons.
    pub fn before(mut self, element: impl IntoElement) -> ActionRow {
        self.before.push(element.into_any_element());
        self
    }

    /// A button (or a field, a choice) in the row; several follow in order.
    pub fn action(mut self, element: impl IntoElement) -> ActionRow {
        self.actions.push(element.into_any_element());
        self
    }

    /// Buttons in the row, in order.
    pub fn actions<E: IntoElement>(mut self, elements: impl IntoIterator<Item = E>) -> ActionRow {
        self.actions
            .extend(elements.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// An element in the row, after the buttons.
    pub fn after(mut self, element: impl IntoElement) -> ActionRow {
        self.after.push(Piece::Element(element.into_any_element()));
        self
    }

    /// A line in the row, after the buttons (the "installing…" beside Install).
    pub fn inline(mut self, line: ActionLine) -> ActionRow {
        self.after.push(Piece::Line(line));
        self
    }

    /// An element under the row (a plan's words, a second confirm, an argument read's answer); several follow in order.
    pub fn below(mut self, element: impl IntoElement) -> ActionRow {
        self.below.push(Piece::Element(element.into_any_element()));
        self
    }

    /// A line under the row, before the confirm slot.
    pub fn status_below(mut self, line: ActionLine) -> ActionRow {
        self.below.push(Piece::Line(line));
        self
    }

    /// The asked-first write's card in the row's slot (its plan, then its receipt), or nothing.
    pub fn confirm(mut self, card: impl Into<Option<AnyElement>>) -> ActionRow {
        self.confirm = card.into();
        self
    }

    /// A line about the work, after the slot (a result, a refusal); several follow in order.
    pub fn status(mut self, line: ActionLine) -> ActionRow {
        self.lines.push(Piece::Line(line));
        self
    }

    /// An element about the work, after the slot, among its lines (a pending answer, a result the caller draws).
    pub fn result(mut self, element: impl IntoElement) -> ActionRow {
        self.lines.push(Piece::Element(element.into_any_element()));
        self
    }

    /// Asked-first while the slot holds a card, else the last line in reading order that is not idle, else idle.
    pub fn state(&self) -> ActionState {
        if self.confirm.is_some() {
            return ActionState::Asked;
        }
        self.above
            .iter()
            .chain(&self.after)
            .chain(&self.below)
            .chain(&self.lines)
            .filter_map(Piece::line)
            .map(ActionLine::state)
            .rfind(|s| *s != ActionState::Idle)
            .unwrap_or_default()
    }

    fn row_shown(&self) -> bool {
        self.hold || !(self.before.is_empty() && self.actions.is_empty() && self.after.is_empty())
    }

    /// What it draws, top to bottom.
    #[cfg(test)]
    fn plan(&self) -> Vec<Slot> {
        let piece = |p: &Piece| p.line().map(ActionLine::state);
        let mut plan: Vec<Slot> = self.above.iter().map(|p| Slot::Above(piece(p))).collect();
        if self.row_shown() {
            plan.push(Slot::Row {
                before: self.before.len(),
                actions: self.actions.len(),
                after: self.after.len(),
            });
        }
        plan.extend(self.below.iter().map(|p| Slot::Below(piece(p))));
        if self.confirm.is_some() {
            plan.push(Slot::Confirm);
        }
        plan.extend(self.lines.iter().map(|p| Slot::Line(piece(p))));
        plan
    }

    /// The row drawn into `outer` (a plain element, a named node), which becomes a column.
    pub fn build_in<E: ParentElement + Styled>(self, outer: E) -> E {
        let size = self.line_size;
        let show_row = self.row_shown();
        let mut column = outer.flex().flex_col().gap(px(self.gap));
        if self.start {
            column = column.items_start();
        }
        column = column.children(self.above.into_iter().map(|p| p.draw(size)));
        if show_row {
            let mut row = div().flex().flex_row().gap(px(self.row_gap));
            if self.wrap {
                row = row.flex_wrap();
            }
            if self.center {
                row = row.items_center();
            }
            if let Some(style) = self.row_style {
                row = style(row);
            }
            column = column.child(
                row.children(self.before)
                    .children(self.actions)
                    .children(self.after.into_iter().map(|p| p.draw(size))),
            );
        }
        column
            .children(self.below.into_iter().map(|p| p.draw(size)))
            .children(self.confirm)
            .children(self.lines.into_iter().map(|p| p.draw(size)))
    }
}

impl IntoElement for ActionRow {
    type Element = Div;

    fn into_element(self) -> Self::Element {
        self.build_in(div())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;
    use gpui::{AbsoluteLength, DefiniteLength, FlexDirection};

    fn button() -> Div {
        div().child("a button")
    }

    #[test]
    fn an_idle_row_is_its_buttons_and_nothing_else() {
        let row = ActionRow::new().action(button()).action(button());
        assert_eq!(row.state(), ActionState::Idle);
        assert_eq!(
            row.plan(),
            vec![Slot::Row {
                before: 0,
                actions: 2,
                after: 0
            }]
        );
        // a caption is idle too
        let row = ActionRow::new()
            .status_above(ActionLine::idle("Uses an unofficial client."))
            .action(button());
        assert_eq!(row.state(), ActionState::Idle);
    }

    #[test]
    fn a_working_row_says_so_beside_its_buttons() {
        let row = ActionRow::new()
            .action(button())
            .inline(ActionLine::working("installing"));
        assert_eq!(row.state(), ActionState::Working);
        assert_eq!(
            row.plan(),
            vec![Slot::Row {
                before: 0,
                actions: 1,
                after: 1
            }]
        );
    }

    #[test]
    fn a_done_row_and_a_failed_row_say_so_after_the_slot() {
        let done = ActionRow::new()
            .action(button())
            .status(ActionLine::done("installed 0.1.15"));
        assert_eq!(done.state(), ActionState::Done);
        let failed = ActionRow::new()
            .action(button())
            .inline(ActionLine::working("installing"))
            .status(ActionLine::failed("the host did not answer"));
        assert_eq!(failed.state(), ActionState::Failed, "the last line wins");
        assert_eq!(
            failed.plan().last(),
            Some(&Slot::Line(Some(ActionState::Failed)))
        );
        // a refusal over a "Try again" reads as failed too
        let again = ActionRow::new()
            .status_above(ActionLine::failed("Sign-in expired."))
            .action(button());
        assert_eq!(again.state(), ActionState::Failed);
        assert_eq!(again.plan()[0], Slot::Above(Some(ActionState::Failed)));
    }

    #[test]
    fn an_asked_first_row_shows_its_card_between_its_lines_and_its_result() {
        let row = ActionRow::new()
            .action(button())
            .below(div().child("the plan's words"))
            .confirm(Some(div().child("a confirm card").into_any_element()))
            .status(ActionLine::done("installed"))
            .result(div().child("a pending answer"));
        assert_eq!(
            row.state(),
            ActionState::Asked,
            "the card outranks the line"
        );
        assert_eq!(
            row.plan(),
            vec![
                Slot::Row {
                    before: 0,
                    actions: 1,
                    after: 0
                },
                Slot::Below(None),
                Slot::Confirm,
                Slot::Line(Some(ActionState::Done)),
                Slot::Line(None),
            ]
        );
        let none = ActionRow::new().action(button()).confirm(None);
        assert_eq!(none.state(), ActionState::Idle);
    }

    #[test]
    fn each_line_takes_its_states_ink_unless_told() {
        let inks: Vec<Tone> = [
            ActionLine::idle("a"),
            ActionLine::working("b"),
            ActionLine::done("c"),
            ActionLine::failed("d"),
        ]
        .iter()
        .map(ActionLine::ink)
        .collect();
        assert_eq!(inks, vec![Tone::Soft, Tone::Info, Tone::Ok, Tone::Bad]);
        let told = ActionLine::working("loading").tone(Tone::Muted);
        assert_eq!(
            (told.state(), told.ink(), told.words().as_ref()),
            (ActionState::Working, Tone::Muted, "loading")
        );
        assert_eq!(ActionState::Asked.tone(), Tone::Warn);
    }

    #[test]
    fn an_empty_row_is_left_out_unless_held() {
        let row = ActionRow::new().status_above(ActionLine::done("Connected."));
        assert_eq!(row.plan(), vec![Slot::Above(Some(ActionState::Done))]);
        let held = ActionRow::new()
            .hold_row()
            .status(ActionLine::done("installed"));
        assert_eq!(
            held.plan(),
            vec![
                Slot::Row {
                    before: 0,
                    actions: 0,
                    after: 0
                },
                Slot::Line(Some(ActionState::Done))
            ]
        );
    }

    #[test]
    fn the_row_is_a_column_with_its_gap_and_adds_no_node() {
        let mut column = ActionRow::new().gap(6.0).action(button()).build_in(div());
        let style = column.style();
        assert_eq!(
            style.gap.height,
            Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(px(6.0))))
        );
        assert_eq!(style.flex_direction, Some(FlexDirection::Column));
        assert!(
            read_back(ActionRow::new().action(button())).is_none(),
            "no node of its own"
        );
    }
}

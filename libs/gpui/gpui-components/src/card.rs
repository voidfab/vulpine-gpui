//! The Admin's one card: a ground panel with an eyebrow title, an optional count chip and a muted aside, the caller's
//! actions on the right of its header row, then its body, or one of the two states every card draws the same way:
//!
//! - empty: one muted sentence saying what would appear and why it has not;
//! - loading (before the first answer): a muted "Reading…" line, no spinner; a soft band of light crosses it while the
//!   wait is young and it rests (0 frames) once the wait stalls ([`reading_line`]);
//! - stale (a read failed, the last answer kept): the count chip turns amber and the header says "as of …".
//!
//! A `Role::Region` named by the caller. Lifted from the shadow Admin's two `section_card` copies (`panels/words.rs`
//! and `panels/event_feed.rs`). Library-shaped: words, counts and elements in, no app types.
//!
//! The frames the Admin's pages drew by hand are the card's tones ([`CardTone`]: the page's ground, an inset card
//! inside another, a sunken well, an asked-first confirm), at the values the pages drew. A card's header is the
//! upper-case eyebrow over a rule, or ([`Card::summary`]) its title over a summary line; a box with no header row takes
//! a tone's frame through [`framed`].

use gpui::{
    div, px, AnyElement, ElementId, FontWeight, IntoElement, ParentElement, Rgba, Role,
    SharedString, Styled,
};

use crate::a11y::{labeled, Name, Node};
use crate::pending_line::PendingLine;
use crate::status;
use crate::theme::{self, ink, rgb, Tone};

#[cfg(feature = "presence")]
#[path = "card_finish.rs"]
mod finish;
#[cfg(feature = "presence")]
pub use finish::CardBevel;

#[path = "card_imprint.rs"]
mod imprint;
pub use imprint::Imprint;

/// What the card's body holds.
pub enum Body {
    /// The caller's content.
    Content(Vec<AnyElement>),
    /// Nothing to show: the sentence that says so.
    Empty(SharedString),
    /// No answer yet.
    Loading,
}

/// The loading line's words.
pub const READING: &str = "Reading\u{2026}";

/// The corner of an inset card and of a well: smaller than a page card's ([`theme::RADIUS`]).
pub const INSET_RADIUS: f32 = 4.0;

/// How a card's frame is drawn: its edge, its ground and its corner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CardTone {
    /// A card on the page: the line edge on the ground, the kit's corner.
    #[default]
    Ground,
    /// A card inside another card: the line edge, the small corner and no ground of its own (its parent's shows).
    Inset,
    /// A well: the line edge on the sunken ground, the small corner (steps to follow, a reading's cell).
    Sunken,
    /// Asked first: the confirm edge on the confirm ground (a change that waits for a yes).
    Confirm,
}

impl CardTone {
    /// Every tone, in the order the showcase draws them.
    pub const ALL: [CardTone; 4] = [
        CardTone::Ground,
        CardTone::Inset,
        CardTone::Sunken,
        CardTone::Confirm,
    ];

    /// The tone's edge.
    pub fn edge(self) -> Rgba {
        match self {
            CardTone::Ground | CardTone::Inset | CardTone::Sunken => rgb(theme::role::LINE),
            CardTone::Confirm => rgb(theme::CONFIRM_EDGE),
        }
    }

    /// The tone's ground, or none for a card that shows its parent's.
    pub fn ground(self) -> Option<Rgba> {
        match self {
            CardTone::Ground => Some(rgb(theme::role::GROUND)),
            CardTone::Inset => None,
            CardTone::Sunken => Some(rgb(theme::role::SUNKEN)),
            CardTone::Confirm => Some(rgb(theme::CONFIRM_GROUND)),
        }
    }

    /// The tone's corner, in points.
    pub fn corner(self) -> f32 {
        match self {
            CardTone::Ground | CardTone::Confirm => theme::RADIUS,
            CardTone::Inset | CardTone::Sunken => INSET_RADIUS,
        }
    }
}

/// Puts `tone`'s frame on any element: its corner, a 1-point edge and its ground. For a box with no header row (a
/// notice, a well, a confirm); a card with a header is a [`Card`].
pub fn framed<E: Styled>(element: E, tone: CardTone) -> E {
    let element = element
        .rounded(px(tone.corner()))
        .border_1()
        .border_color(tone.edge());
    match tone.ground() {
        Some(ground) => element.bg(ground),
        None => element,
    }
}

/// What a card's header row shows.
enum Head {
    /// The upper-case eyebrow over a rule.
    Eyebrow,
    /// The title in the heading size over a muted summary line, no rule.
    Summary(SharedString),
}

/// A card on its way to an element.
pub struct Card {
    id: ElementId,
    name: Name,
    title: SharedString,
    count: Option<(SharedString, Tone)>,
    aside: Option<SharedString>,
    stale: Option<SharedString>,
    notes: Vec<(SharedString, Tone)>,
    actions: Vec<AnyElement>,
    body: Body,
    edge: Option<Tone>,
    tone: CardTone,
    head: Head,
}

impl Card {
    /// A card named `name` whose eyebrow says `title`.
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<Name>,
        title: impl Into<SharedString>,
    ) -> Card {
        Card {
            id: id.into(),
            name: name.into(),
            title: title.into(),
            count: None,
            aside: None,
            stale: None,
            notes: Vec::new(),
            actions: Vec::new(),
            body: Body::Content(Vec::new()),
            edge: None,
            tone: CardTone::Ground,
            head: Head::Eyebrow,
        }
    }

    /// A count chip after the title (`Warn` for a count that needs the operator, `Muted` for a plain count).
    pub fn count(mut self, words: impl Into<SharedString>, tone: Tone) -> Card {
        self.count = Some((words.into(), tone));
        self
    }

    /// A muted line after the title (a source, a time).
    pub fn aside(mut self, words: impl Into<SharedString>) -> Card {
        self.aside = Some(words.into());
        self
    }

    /// A short line after the title in `tone` (a switch that is off, a read that failed); several follow in order.
    pub fn note(mut self, words: impl Into<SharedString>, tone: Tone) -> Card {
        self.notes.push((words.into(), tone));
        self
    }

    /// The card's frame in `frame` (a [`CardTone::Ground`] card unless told).
    pub fn frame(mut self, frame: CardTone) -> Card {
        self.tone = frame;
        self
    }

    /// The header shows the title in the heading size over `words`, a muted summary line, in place of the eyebrow.
    pub fn summary(mut self, words: impl Into<SharedString>) -> Card {
        self.head = Head::Summary(words.into());
        self
    }

    /// The last read failed and the card shows its last answer: the count turns amber and the header says `as_of`.
    pub fn stale(mut self, as_of: impl Into<SharedString>) -> Card {
        self.stale = Some(as_of.into());
        self
    }

    /// An action on the right of the header row.
    pub fn action(mut self, action: impl IntoElement) -> Card {
        self.actions.push(action.into_any_element());
        self
    }

    /// A 1-point edge in `tone` (a card over budget or with rows that wait).
    pub fn edge(mut self, tone: Tone) -> Card {
        self.edge = Some(tone);
        self
    }

    /// Adds content to the body (a card that was empty or loading takes the content instead).
    pub fn child(mut self, child: impl IntoElement) -> Card {
        match &mut self.body {
            Body::Content(children) => children.push(child.into_any_element()),
            _ => self.body = Body::Content(vec![child.into_any_element()]),
        }
        self
    }

    /// The body says `words` and nothing else.
    pub fn empty(mut self, words: impl Into<SharedString>) -> Card {
        self.body = Body::Empty(words.into());
        self
    }

    /// The body says it is reading.
    pub fn loading(mut self) -> Card {
        self.body = Body::Loading;
        self
    }

    /// What the body holds now.
    pub fn body(&self) -> &Body {
        &self.body
    }

    /// The card as a node.
    pub fn into_node(self) -> Node {
        let words = match &self.head {
            Head::Eyebrow => div()
                .text_size(px(theme::SIZE_SMALL))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme::role::HINT))
                .child(SharedString::from(self.title.to_uppercase())),
            Head::Summary(_) => div()
                .text_size(px(theme::SIZE_HEADING + 2.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink(Tone::Strong))
                .child(self.title.clone()),
        };
        let mut title = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(theme::space::S - 2.0))
            .flex_1()
            .min_w_0()
            .child(words);
        if let Some((words, tone)) = self.count {
            let tone = if self.stale.is_some() {
                Tone::Warn
            } else {
                tone
            };
            title = title.child(status::pill(words, tone));
        }
        if let Some(aside) = &self.aside {
            title = title.child(
                div()
                    .text_size(px(theme::SIZE_SMALL))
                    .text_color(ink(Tone::Muted))
                    .child(aside.clone()),
            );
        }
        for (words, tone) in self.notes {
            title = title.child(
                div()
                    .text_size(px(theme::SIZE_SMALL))
                    .text_color(ink(tone))
                    .child(words),
            );
        }
        if let Some(as_of) = &self.stale {
            title = title.child(
                div()
                    .text_size(px(theme::SIZE_SMALL))
                    .text_color(ink(Tone::Warn))
                    .child(as_of.clone()),
            );
        }
        let head = match self.head {
            Head::Eyebrow => div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(theme::space::S))
                .px(px(theme::space::L))
                .py(px(theme::space::S))
                .border_b_1()
                .border_color(rgb(theme::role::LINE))
                .child(title),
            Head::Summary(summary) => div()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(theme::space::S))
                .px(px(theme::space::L))
                .pt(px(theme::space::M))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .flex_1()
                        .min_w_0()
                        .child(title)
                        .child(
                            div()
                                .text_size(px(theme::SIZE_SMALL))
                                .text_color(ink(Tone::Muted))
                                .child(summary),
                        ),
                ),
        }
        .children(self.actions);
        let reading_id = format!("{:?}-reading", self.id);
        let tone = self.tone;
        let mut node = framed(labeled(self.id, Role::Region, self.name), tone)
            .flex()
            .flex_col()
            .text_size(px(theme::SIZE_BODY))
            .child(head);
        if let Some(edge) = self.edge {
            node = node.border_color(ink(edge));
        }
        if let Some(as_of) = self.stale {
            node = node.description(as_of);
        }
        match self.body {
            Body::Content(children) => node.children(children),
            Body::Empty(words) => node.child(state_line(words)),
            Body::Loading => node.child(reading_line(reading_id)),
        }
    }
}

/// The empty or loading line (`px-4 py-3`, muted).
pub fn state_line(words: impl Into<SharedString>) -> AnyElement {
    div()
        .px(px(theme::space::L))
        .py(px(theme::space::M))
        .text_size(px(theme::SIZE_BODY))
        .text_color(ink(Tone::Muted))
        .child(words.into())
        .into_any_element()
}

/// The loading line: [`state_line`]'s box and muted ink, with the pending shimmer crossing "Reading…" while the wait is
/// young ([`crate::pending_line`]). At rest, under Reduce Motion and in a gate it is `state_line(READING)`.
pub fn reading_line(id: impl Into<SharedString>) -> AnyElement {
    let id = id.into();
    let line = PendingLine::new(id.clone(), READING, ink(Tone::Muted), ink(Tone::Soft));
    let row = div()
        .px(px(theme::space::L))
        .py(px(theme::space::M))
        .text_size(px(theme::SIZE_BODY));
    // The host's mark beside the words, when one is installed; without one, the line as before.
    #[cfg(feature = "vector-mark")]
    if crate::reading_mark::has_reading_mark() {
        return row.child(ReadingRow { id, line }).into_any_element();
    }
    row.child(line).into_any_element()
}

/// The reading line with the installed mark before its words (the mark needs the window for its wait's first draw).
#[cfg(feature = "vector-mark")]
#[derive(IntoElement)]
struct ReadingRow {
    id: SharedString,
    line: PendingLine,
}

#[cfg(feature = "vector-mark")]
impl gpui::RenderOnce for ReadingRow {
    fn render(self, window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let mark = crate::reading_mark::reading_mark(&self.id, window, cx);
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme::space::S - 2.0))
            .children(mark)
            .child(self.line)
    }
}

impl IntoElement for Card {
    type Element = <Node as IntoElement>::Element;

    fn into_element(self) -> Self::Element {
        self.into_node().into_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;
    use gpui::AbsoluteLength;

    #[test]
    fn a_card_is_a_named_region_and_its_states_replace_the_body() {
        let card = Card::new("c", "Receipts", "Receipts").count("3", Tone::Muted);
        assert!(matches!(card.body(), Body::Content(c) if c.is_empty()));
        let card = card.empty("No receipts since the gateway started.");
        assert!(matches!(card.body(), Body::Empty(_)));
        let card = card.loading();
        assert!(matches!(card.body(), Body::Loading));
        let card = card.child("a row");
        assert!(matches!(card.body(), Body::Content(c) if c.len() == 1));
        let node = read_back(card).expect("a node");
        assert_eq!(
            (node.role(), node.label()),
            (Role::Region, Some("Receipts"))
        );
        let stale = read_back(
            Card::new("c", "Receipts", "Receipts")
                .count("3", Tone::Muted)
                .stale("as of 2 min ago"),
        )
        .expect("a node");
        assert_eq!(stale.description(), Some("as of 2 min ago"));
    }

    #[test]
    fn each_tone_draws_the_frame_the_pages_drew() {
        let frames: Vec<_> = CardTone::ALL
            .iter()
            .map(|t| (t.edge(), t.ground(), t.corner()))
            .collect();
        assert_eq!(
            frames,
            vec![
                (
                    rgb(theme::SLATE_800),
                    Some(rgb(theme::SLATE_900)),
                    theme::RADIUS
                ),
                (rgb(theme::SLATE_800), None, 4.0),
                (rgb(theme::SLATE_800), Some(rgb(theme::SLATE_950)), 4.0),
                (
                    rgb(theme::CONFIRM_EDGE),
                    Some(rgb(theme::CONFIRM_GROUND)),
                    theme::RADIUS
                ),
            ]
        );
        assert_eq!(CardTone::default(), CardTone::Ground);
    }

    #[test]
    fn framed_puts_each_tones_frame_on_a_box() {
        for tone in CardTone::ALL {
            let mut el = framed(div(), tone);
            let style = el.style();
            assert_eq!(style.border_color, Some(tone.edge().into()), "{tone:?}");
            assert_eq!(
                style.corner_radii.top_left,
                Some(AbsoluteLength::Pixels(px(tone.corner()))),
                "{tone:?}"
            );
            assert_eq!(
                style.border_widths.top,
                Some(AbsoluteLength::Pixels(px(1.0))),
                "{tone:?}"
            );
            assert_eq!(
                style.background.is_some(),
                tone.ground().is_some(),
                "{tone:?}"
            );
        }
    }

    #[test]
    fn a_card_wears_its_tone_and_an_edge_tone_still_wins() {
        for tone in CardTone::ALL {
            let mut node = Card::new("c", "Rows", "Rows").frame(tone).into_node();
            assert_eq!(
                node.style().border_color,
                Some(tone.edge().into()),
                "{tone:?}"
            );
        }
        let mut node = Card::new("c", "Rows", "Rows")
            .frame(CardTone::Inset)
            .edge(Tone::Warn)
            .into_node();
        assert_eq!(node.style().border_color, Some(ink(Tone::Warn).into()));
    }

    #[test]
    fn a_summary_card_and_its_notes_stay_one_named_region() {
        let card = Card::new("c", "Direct verbs", "Direct verbs")
            .summary("3 verbs, 1 off")
            .note("Off", Tone::Warn)
            .note("Unreadable", Tone::Bad)
            .child("a row");
        assert!(matches!(card.body(), Body::Content(c) if c.len() == 1));
        let node = read_back(card).expect("a node");
        assert_eq!(
            (node.role(), node.label()),
            (Role::Region, Some("Direct verbs"))
        );
    }
}

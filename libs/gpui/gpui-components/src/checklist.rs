//! A checklist, the progress spine of a setup window: rows that turn green one by one, each saying its state, what it
//! is and, in plain words, what is wrong; one optional fix button; the long explanation folded under a disclosure; a
//! summary line ("9 of 12 ready") over the list.
//!
//! - [`State`]: ready, note, waiting, needed, failed. Ready and note are settled (a note never holds setup back);
//!   the tone of each is the kit's ([`crate::status`]: a note is cyan, never red).
//! - [`Item`]: one row's words: a stable key, a name, a plain line, its state and chip words ("MISSING"), an optional
//!   action ("Start the gateway"), an optional detail and an optional group ("Runtime").
//! - [`row`]: `Role::ListItem` named by the item's name, its chip words the value, its line (and the action it
//!   offers) the description; the chip a `Role::Status`, the action a `Role::Button`, the detail a closed
//!   [`crate::disclosure`].
//! - [`checklist`] / [`checklist_keyed`]: `Role::List` named by the caller, the summary as its value, a summary block
//!   (the count, a meter, a chip per state) and the rows under their group eyebrows.
//!
//! Nothing moves: a row changes with the next draw and asks no frame, so a checklist at rest draws 0 frames (the
//! summary's meter is drawn at its value; [`crate::steps::ProgressMotion`] is for a bar whose value streams).
//! Library-shaped: words, states and callbacks in, labeled nodes out; it knows nothing of what a row checks.

pub mod gallery;

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{
    div, px, AnyElement, App, ElementId, FontWeight, IntoElement, ParentElement, Role,
    SharedString, Styled, Window,
};

use gpui_component::Sizable;

use crate::a11y::{labeled, Name, Node};
use crate::disclosure::{disclosure_with, paragraphs};
use crate::elements::button;
use crate::status;
use crate::steps;
use crate::theme::{self, ink, rgb, Tone};

/// A row's state, in the order a summary lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum State {
    /// Done; nothing to do.
    Ready,
    /// Worth knowing; never holds setup back.
    Note,
    /// Follows another row, or is being worked on (a download, a start).
    Waiting,
    /// Missing: something to do (often the row's action).
    Needed,
    /// Present but wrong.
    Failed,
}

impl State {
    /// Every state, in summary order.
    pub const ALL: [State; 5] = [
        State::Ready,
        State::Note,
        State::Waiting,
        State::Needed,
        State::Failed,
    ];

    /// The chip's tone.
    pub const fn tone(self) -> Tone {
        match self {
            State::Ready => Tone::Ok,
            State::Note => Tone::Info,
            State::Waiting => Tone::Muted,
            State::Needed => Tone::Warn,
            State::Failed => Tone::Bad,
        }
    }

    /// The state's own word (a chip's words when the caller gives none).
    pub const fn word(self) -> &'static str {
        match self {
            State::Ready => "ready",
            State::Note => "note",
            State::Waiting => "waiting",
            State::Needed => "needed",
            State::Failed => "failed",
        }
    }

    /// Whether the row counts as ready in the summary (a note does: it never fails setup).
    pub const fn settled(self) -> bool {
        matches!(self, State::Ready | State::Note)
    }
}

/// One checklist row's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Stable across draws ("launchd:gateway"); the row's element id and the key an action reports.
    pub key: SharedString,
    /// What the row is, the node's name.
    pub name: SharedString,
    /// One plain line: what is true now.
    pub words: SharedString,
    pub state: State,
    /// The chip's words ("MISSING"); the state's word by default.
    pub chip: SharedString,
    /// The one fix a press runs ("Start the gateway"), or none (the line says what to do).
    pub action: Option<SharedString>,
    /// The longer explanation, folded under a disclosure.
    pub detail: Option<SharedString>,
    /// The eyebrow the row sits under ("Runtime"); rows of one group are expected to be adjacent.
    pub group: Option<SharedString>,
}

impl Item {
    /// A row keyed and named `key`, saying `words`, in `state`.
    pub fn new(key: impl Into<SharedString>, words: impl Into<SharedString>, state: State) -> Self {
        let key: SharedString = key.into();
        Item {
            name: key.clone(),
            key,
            words: words.into(),
            state,
            chip: state.word().into(),
            action: None,
            detail: None,
            group: None,
        }
    }

    /// A name other than the key.
    pub fn name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = name.into();
        self
    }

    /// The chip's words ("OK", "MISSING", "NOTE").
    pub fn chip(mut self, words: impl Into<SharedString>) -> Self {
        self.chip = words.into();
        self
    }

    /// The one fix a press runs.
    pub fn action(mut self, words: impl Into<SharedString>) -> Self {
        self.action = Some(words.into());
        self
    }

    /// The explanation under the row's disclosure.
    pub fn detail(mut self, words: impl Into<SharedString>) -> Self {
        self.detail = Some(words.into());
        self
    }

    /// The group eyebrow the row sits under.
    pub fn group(mut self, words: impl Into<SharedString>) -> Self {
        self.group = Some(words.into());
        self
    }

    /// The action button's name: the action and the row, so two rows' "Retry" are told apart.
    pub fn action_name(&self) -> Option<String> {
        self.action.as_ref().map(|a| format!("{a}, {}", self.name))
    }

    /// The disclosure's name for this row's detail.
    pub fn detail_name(&self) -> String {
        format!("Details for {}", self.name)
    }

    /// What a screen reader is told after the name: the line, then the fix on offer.
    pub fn described(&self) -> String {
        match &self.action {
            Some(action) => format!("{} Fix: {action}.", self.words),
            None => self.words.to_string(),
        }
    }
}

/// A press of a row's action or its disclosure, with the row's key.
pub type OnRow = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The chip column's width, so names line up down the list.
pub const CHIP_WIDTH: f32 = 84.0;
/// The name column's width.
pub const NAME_WIDTH: f32 = 220.0;

/// One row: the chip, the name, the line, the action; the detail's disclosure under them (`open` draws its body).
pub fn row(
    id: impl Into<SharedString>,
    item: &Item,
    open: bool,
    on_action: OnRow,
    on_toggle: OnRow,
) -> Node {
    sized_row(id, item, open, on_action, on_toggle, NAME_WIDTH)
}

fn sized_row(
    id: impl Into<SharedString>,
    item: &Item,
    open: bool,
    on_action: OnRow,
    on_toggle: OnRow,
    name_width: f32,
) -> Node {
    let id: SharedString = id.into();
    let tone = item.state.tone();
    let mut line = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme::space::M))
        .child(
            div()
                .w(px(CHIP_WIDTH))
                .flex_none()
                .flex()
                .child(status::chip(
                    ElementId::Name(format!("{id}-state").into()),
                    "State",
                    item.chip.clone(),
                    tone,
                )),
        )
        .child(
            div()
                .w(px(name_width))
                .flex_none()
                .min_w_0()
                .font_family(theme::MONO)
                .text_size(px(theme::SIZE_BODY))
                .text_color(ink(Tone::Strong))
                .child(item.name.clone()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(theme::SIZE_BODY))
                .text_color(ink(if item.state.settled() {
                    Tone::Soft
                } else {
                    Tone::Plain
                }))
                .child(item.words.clone()),
        );
    if let (Some(words), Some(name)) = (&item.action, item.action_name()) {
        let key = item.key.clone();
        line = line.child(
            button(
                ElementId::Name(format!("{id}-action").into()),
                Name::from(name),
                words.clone(),
            )
            .outline()
            .small()
            .on_click(move |_, window, cx| on_action(&key, window, cx)),
        );
    }
    let mut node = labeled(
        ElementId::Name(id.clone()),
        Role::ListItem,
        Name::from(item.name.clone()),
    )
    .value(item.chip.clone())
    .description(item.described())
    .flex()
    .flex_col()
    .gap(px(theme::space::XS))
    .py(px(theme::space::S))
    .border_b_1()
    .border_color(rgb(theme::role::LINE))
    .child(line);
    if let Some(detail) = &item.detail {
        let key = item.key.clone();
        let detail = detail.clone();
        node = node.child(
            div()
                .pl(px(CHIP_WIDTH + theme::space::M))
                .child(disclosure_with(
                    format!("{id}-detail"),
                    item.detail_name(),
                    open,
                    move |window, cx| on_toggle(&key, window, cx),
                    move || paragraphs([detail]),
                )),
        );
    }
    node
}

/// How many rows are in each state, and how many are settled.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub ready: usize,
    pub total: usize,
    /// Per state present: the count and the chip words of the first row in it ("2 MISSING").
    pub counts: Vec<(State, usize, SharedString)>,
}

impl Summary {
    pub fn of(items: &[Item]) -> Self {
        let mut counts: Vec<(State, usize, SharedString)> = Vec::new();
        for state in State::ALL {
            let mut rows = items.iter().filter(|i| i.state == state);
            if let Some(first) = rows.next() {
                counts.push((state, 1 + rows.count(), first.chip.clone()));
            }
        }
        Summary {
            ready: items.iter().filter(|i| i.state.settled()).count(),
            total: items.len(),
            counts,
        }
    }

    /// "9 of 12 ready".
    pub fn words(&self) -> String {
        format!("{} of {} ready", self.ready, self.total)
    }

    /// Whether every row is settled (and there is at least one).
    pub fn done(&self) -> bool {
        self.total > 0 && self.ready == self.total
    }

    /// The settled share, 0 to 1 (0 for an empty list).
    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            self.ready as f32 / self.total as f32
        }
    }

    /// A group's line ("1 missing · 1 waiting"): the unsettled states' counts, in the chips' words lowered.
    pub fn group_words(&self) -> String {
        let parts: Vec<String> = self
            .counts
            .iter()
            .filter(|(state, ..)| !state.settled() || *state == State::Note)
            .map(|(_, n, chip)| format!("{n} {}", chip.to_lowercase()))
            .collect();
        if parts.is_empty() {
            "all ready".into()
        } else {
            parts.join(" \u{b7} ")
        }
    }
}

/// The summary block: the count large, a meter of the settled share, a chip per state present.
pub fn summary_block(id: impl Into<SharedString>, summary: &Summary) -> AnyElement {
    let id: SharedString = id.into();
    let mut chips = div().flex().flex_row().flex_wrap().gap(px(theme::space::S));
    for (state, n, chip) in &summary.counts {
        chips = chips.child(status::pill(format!("{n} {chip}"), state.tone()));
    }
    labeled(ElementId::Name(id), Role::Status, "Checklist summary")
        .value(summary.words())
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme::space::XL))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .child(
                    div()
                        .font_family(theme::MONO)
                        .text_size(px(28.0))
                        .font_weight(FontWeight::BOLD)
                        .text_color(ink(Tone::Strong))
                        .child(format!("{} / {}", summary.ready, summary.total)),
                )
                .child(theme::eyebrow("ready")),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .gap(px(theme::space::S))
                .child(steps::meter(summary.fraction(), Tone::Ok))
                .child(chips),
        )
        .into_any_element()
}

/// The list: `Role::List` named `name`, the summary its value; the summary block, then the rows under their group
/// eyebrows. `open` says which rows' details are open.
pub fn checklist(
    id: impl Into<SharedString>,
    name: impl Into<Name>,
    items: &[Item],
    open: &dyn Fn(&SharedString) -> bool,
    on_action: OnRow,
    on_toggle: OnRow,
) -> Node {
    sized_checklist(id, name, items, open, on_action, on_toggle, NAME_WIDTH)
}

fn sized_checklist(
    id: impl Into<SharedString>,
    name: impl Into<Name>,
    items: &[Item],
    open: &dyn Fn(&SharedString) -> bool,
    on_action: OnRow,
    on_toggle: OnRow,
    name_width: f32,
) -> Node {
    let id: SharedString = id.into();
    let summary = Summary::of(items);
    let mut list = labeled(ElementId::Name(id.clone()), Role::List, name)
        .value(summary.words())
        .flex()
        .flex_col()
        .gap(px(theme::space::S))
        .child(summary_block(format!("{id}-summary"), &summary));
    let mut group: Option<&SharedString> = None;
    for item in items {
        if item.group.is_some() && item.group.as_ref() != group {
            group = item.group.as_ref();
            let members: Vec<Item> = items
                .iter()
                .filter(|i| i.group.as_ref() == group)
                .cloned()
                .collect();
            list = list.child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .pt(px(theme::space::M))
                    .child(theme::eyebrow(group.map_or("", |g| g.as_ref())))
                    .child(
                        div()
                            .text_size(px(theme::SIZE_TINY))
                            .text_color(ink(Tone::Muted))
                            .child(Summary::of(&members).group_words()),
                    ),
            );
        }
        list = list.child(sized_row(
            format!("{id}-row-{}", item.key),
            item,
            open(&item.key),
            on_action.clone(),
            on_toggle.clone(),
            name_width,
        ));
    }
    list
}

/// [`checklist`] with the open details kept by the window under `id` (all closed at first).
pub fn checklist_keyed(
    id: impl Into<SharedString>,
    name: impl Into<Name>,
    items: &[Item],
    window: &mut Window,
    cx: &mut App,
    on_action: OnRow,
) -> Node {
    checklist_keyed_sized(id, name, items, window, cx, on_action, NAME_WIDTH)
}

/// Like [`checklist_keyed`], reserving `name_width` points for names in a narrower pane.
pub fn checklist_keyed_sized(
    id: impl Into<SharedString>,
    name: impl Into<Name>,
    items: &[Item],
    window: &mut Window,
    cx: &mut App,
    on_action: OnRow,
    name_width: f32,
) -> Node {
    let id: SharedString = id.into();
    let state = window.use_keyed_state(ElementId::Name(format!("{id}-open").into()), cx, |_, _| {
        BTreeSet::<SharedString>::new()
    });
    let opened = state.read(cx).clone();
    let on_toggle: OnRow = Rc::new(move |key, _, cx| {
        state.update(cx, |open, cx| {
            if !open.remove(key) {
                open.insert(key.clone());
            }
            cx.notify();
        })
    });
    sized_checklist(
        id,
        name,
        items,
        &|key| opened.contains(key),
        on_action,
        on_toggle,
        name_width,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    fn launchd() -> Item {
        Item::new(
            "launchd:gateway",
            "the agent is registered but not running",
            State::Needed,
        )
        .chip("MISSING")
        .action("Start the gateway")
        .group("Runtime")
    }

    fn noop() -> OnRow {
        Rc::new(|_, _, _| {})
    }

    #[test]
    fn checklist_row_reads_back_status_name_and_action_and_draws_zero_frames_at_rest() {
        let item = launchd();
        let node = read_back(row("r", &item, false, noop(), noop())).expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (Role::ListItem, Some("launchd:gateway"), Some("MISSING"))
        );
        assert_eq!(
            node.description(),
            Some("the agent is registered but not running Fix: Start the gateway.")
        );
        assert_eq!(
            item.action_name().as_deref(),
            Some("Start the gateway, launchd:gateway")
        );
        // A row without an action says only its line.
        let ok = Item::new(
            "gateway:signature",
            "Developer ID, the pinned team",
            State::Ready,
        );
        let node = read_back(row("s", &ok, false, noop(), noop())).expect("a node");
        assert_eq!(node.value(), Some("ready"));
        assert_eq!(node.description(), Some("Developer ID, the pinned team"));
        assert!(ok.action_name().is_none());
        // 0 frames at rest: a drawn checklist asks GPUI for no next frame (the headless half runs under the gate).
        #[cfg(target_os = "macos")]
        {
            use gpui::{AppContext, Render};
            struct One(Item);
            impl Render for One {
                fn render(
                    &mut self,
                    window: &mut Window,
                    cx: &mut gpui::Context<Self>,
                ) -> impl IntoElement {
                    checklist_keyed(
                        "c",
                        "Checks",
                        std::slice::from_ref(&self.0),
                        window,
                        cx,
                        Rc::new(|_, _, _| {}),
                    )
                }
            }
            let mut gate = crate::test_gate::headless();
            let handle = gate
                .open("checklist", 900.0, 300.0, move |_, cx| {
                    cx.new(|_| One(launchd()))
                })
                .expect("opens headless");
            let window: gpui::AnyWindowHandle = handle.into();
            let tree = gate.tree(window).expect("a tree");
            assert_eq!(
                tree.one("Button", "Start the gateway, launchd:gateway")
                    .map(|_| ()),
                Ok(())
            );
            for _ in 0..3 {
                gate.draw(window).expect("draw");
                let asked = gate
                    .app()
                    .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
                    .expect("frames");
                assert_eq!(asked, 0, "a checklist at rest asks no frame");
            }
        }
    }

    #[test]
    fn the_summary_counts_settled_rows_and_names_each_state_in_the_rows_own_words() {
        let items = vec![
            Item::new("a", "fine", State::Ready).chip("OK"),
            Item::new("b", "fine", State::Ready).chip("OK"),
            Item::new("c", "worth knowing", State::Note).chip("NOTE"),
            Item::new("d", "follows a", State::Waiting).chip("WAIT"),
            launchd(),
        ];
        let s = Summary::of(&items);
        assert_eq!(s.words(), "3 of 5 ready");
        assert!(!s.done());
        assert_eq!(
            s.counts
                .iter()
                .map(|(st, n, chip)| (*st, *n, chip.to_string()))
                .collect::<Vec<_>>(),
            vec![
                (State::Ready, 2, "OK".to_string()),
                (State::Note, 1, "NOTE".to_string()),
                (State::Waiting, 1, "WAIT".to_string()),
                (State::Needed, 1, "MISSING".to_string()),
            ]
        );
        assert_eq!(s.group_words(), "1 note \u{b7} 1 wait \u{b7} 1 missing");
        assert!(Summary::of(&items[..3]).done());
        assert!(!Summary::default().done());
        assert_eq!(Summary::default().fraction(), 0.0);
        let list = read_back(checklist(
            "l",
            "The doctor",
            &items,
            &|_| false,
            noop(),
            noop(),
        ))
        .expect("a node");
        assert_eq!(
            (list.role(), list.label(), list.value()),
            (Role::List, Some("The doctor"), Some("3 of 5 ready"))
        );
    }

    #[test]
    fn a_note_is_settled_and_cyan_and_only_ready_and_note_are_settled() {
        assert_eq!(State::Note.tone(), Tone::Info);
        for state in State::ALL {
            assert_eq!(
                state.settled(),
                matches!(state, State::Ready | State::Note),
                "{state:?}"
            );
        }
    }

    #[test]
    fn a_detail_is_laid_out_only_while_open() {
        let item = launchd().detail("launchd runs it at login; Start asks it to start now.");
        assert_eq!(item.detail_name(), "Details for launchd:gateway");
        // The body closure is the disclosure's; a closed row builds without it (the disclosure's own test holds the
        // laziness), and an open one still reads back as the same row.
        let closed = read_back(row("r", &item, false, noop(), noop())).expect("a node");
        let open = read_back(row("r", &item, true, noop(), noop())).expect("a node");
        assert_eq!(closed, open, "opening changes no name or value");
    }
}

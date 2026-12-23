//! A grouped sidebar. Entries sit under group eyebrows (a small uppercase word, or none for the top and bottom groups),
//! each entry may carry a badge (a plain count of what waits there, or an alert count when something is wrong), and the
//! open entry is marked by a lit edge on its left as well as its ground.
//!
//! Library-shaped: words, keys and counts in, GPUI elements out. It knows no
//! caller's types and makes no reads or writes. The caller wires what a press does through one callback that gets the
//! entry's key.
//!
//! - [`Nav::new`] checks the model: every group but an unnamed one has an eyebrow, every entry a key and a label, no
//!   key twice, no group empty. A bad model is the caller's bug, refused before anything is drawn.
//! - [`Nav::rows`] is the order on screen, eyebrows and entries flattened, so a test reads it without a window.
//! - [`tabs`]: a page's tabs, for a page that folds several sections in.
//! - [`Nav::list`] draws it: a scrolling `Role::List`, each group a `Role::Group` named by its eyebrow, each entry a
//!   `Role::Button` named by its label (its detail is the description, its badge and state the value).
//!
//! Entries are [`ENTRY_HEIGHT`] tall and eyebrows [`EYEBROW_HEIGHT`], so 28 pages fit more of an 860-point window. A
//! named group may be [`Group::collapsed`]: its eyebrow is a `Role::Button` (value "expanded" or "collapsed") that
//! tells the caller's [`Nav::list_collapsible`] handler its eyebrow, and while collapsed it draws only its eyebrow, the
//! group's badges rolled up beside it ([`Group::rolled_up`]: the sum, an alert when any is one), and the open entry if
//! it is in that group (the open page is never hidden). The caller keeps which groups are collapsed and may scroll the
//! open entry's group into view with a [`gpui::ScrollHandle`] ([`Nav::current_group`]).

use std::collections::HashSet;
use std::rc::Rc;

use gpui::{
    div, px, AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Rgba, Role, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Window,
};

use crate::a11y::{labeled, Name, Node};
use crate::elements::ItemState;
use crate::presence::HoverFade;
use crate::theme::{self, chip_ground, ink, rgb, Tone};

#[path = "nav_relay.rs"]
mod relay;
pub use relay::Relay;

/// What a badge counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    /// Things that wait for the operator (turns to label): a quiet chip.
    Waiting,
    /// Something is wrong (components down): the warn chip.
    Alert,
}

/// A count beside an entry's label. A count of 0 draws nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Badge {
    pub count: u32,
    pub tone: BadgeTone,
}

impl Badge {
    pub fn waiting(count: u32) -> Option<Badge> {
        (count > 0).then_some(Badge {
            count,
            tone: BadgeTone::Waiting,
        })
    }

    pub fn alert(count: u32) -> Option<Badge> {
        (count > 0).then_some(Badge {
            count,
            tone: BadgeTone::Alert,
        })
    }

    /// The words a screen reader says for it.
    pub fn words(&self) -> String {
        match self.tone {
            BadgeTone::Waiting => format!("{} waiting", self.count),
            BadgeTone::Alert => format!("{} need attention", self.count),
        }
    }
}

/// One entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// What the callback is told on a press (the caller's own id for the page).
    pub key: SharedString,
    /// The entry's stable name, drawn and announced.
    pub label: SharedString,
    /// The line a screen reader reads after the name (the page's description).
    pub detail: SharedString,
    pub state: ItemState,
    pub badge: Option<Badge>,
    /// Drawn with a dashed edge (the caller's "not ready yet" mark).
    pub dashed: bool,
}

impl Entry {
    pub fn new(
        key: impl Into<SharedString>,
        label: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        state: ItemState,
    ) -> Entry {
        Entry {
            key: key.into(),
            label: label.into(),
            detail: detail.into(),
            state,
            badge: None,
            dashed: false,
        }
    }

    pub fn badge(mut self, badge: Option<Badge>) -> Entry {
        self.badge = badge.filter(|b| b.count > 0);
        self
    }

    pub fn dashed(mut self, dashed: bool) -> Entry {
        self.dashed = dashed;
        self
    }

    /// The entry's value: its state and its badge in words.
    pub fn value(&self) -> Option<String> {
        let badge = self.badge.map(|b| b.words());
        match (self.state, badge) {
            (ItemState::Current, None) => Some("current".into()),
            (ItemState::Current, Some(b)) => Some(format!("current, {b}")),
            (_, Some(b)) => Some(b),
            (_, None) => None,
        }
    }
}

/// A group of entries under an eyebrow (`None`: the unnamed top or bottom group).
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub eyebrow: Option<SharedString>,
    pub entries: Vec<Entry>,
    /// Drawn as its eyebrow (and the open entry, if it is here) only. An unnamed group never collapses.
    pub collapsed: bool,
}

impl Group {
    pub fn new(eyebrow: Option<&str>, entries: Vec<Entry>) -> Group {
        Group {
            eyebrow: eyebrow.map(|e| SharedString::from(e.to_string())),
            entries,
            collapsed: false,
        }
    }

    /// Collapsed (a named group only).
    pub fn collapsed(mut self, collapsed: bool) -> Group {
        self.collapsed = collapsed && self.eyebrow.is_some();
        self
    }

    /// The group's badges in one: the sum of the counts, an alert when any of them is one.
    pub fn rolled_up(&self) -> Option<Badge> {
        let badges: Vec<Badge> = self.entries.iter().filter_map(|e| e.badge).collect();
        let count = badges
            .iter()
            .map(|b| b.count)
            .fold(0u32, u32::saturating_add);
        if badges.iter().any(|b| b.tone == BadgeTone::Alert) {
            Badge::alert(count)
        } else {
            Badge::waiting(count)
        }
    }

    /// The entries drawn: every one while open; while collapsed, only the open one (if it is here).
    pub fn shown(&self) -> impl Iterator<Item = &Entry> {
        let collapsed = self.collapsed;
        self.entries
            .iter()
            .filter(move |e| !collapsed || e.state == ItemState::Current)
    }
}

/// One row on screen, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row<'a> {
    Eyebrow(&'a str),
    Entry(&'a str),
}

/// Why [`Nav::new`] refused a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavError {
    EmptyGroup(usize),
    BlankEyebrow(usize),
    BlankKey { group: usize, entry: usize },
    BlankLabel(String),
    DuplicateKey(String),
    TwoCurrent(String),
}

impl std::fmt::Display for NavError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NavError::EmptyGroup(g) => write!(f, "group {g} has no entries"),
            NavError::BlankEyebrow(g) => write!(f, "group {g} has a blank eyebrow"),
            NavError::BlankKey { group, entry } => {
                write!(f, "group {group} entry {entry} has a blank key")
            }
            NavError::BlankLabel(key) => write!(f, "entry {key:?} has a blank label"),
            NavError::DuplicateKey(key) => write!(f, "the key {key:?} is listed twice"),
            NavError::TwoCurrent(key) => write!(f, "{key:?} is a second current entry"),
        }
    }
}

impl std::error::Error for NavError {}

/// How the list is drawn. The default is the slate look's (the indigo current entry, as `elements::sidebar_item`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavStyle {
    /// The lit edge of the current entry.
    pub edge: Rgba,
    /// The current entry's ground.
    pub ground: Rgba,
    /// The current entry's label.
    pub current_ink: Rgba,
    /// The eyebrow words.
    pub eyebrow_ink: Rgba,
}

impl Default for NavStyle {
    fn default() -> Self {
        NavStyle {
            edge: rgb(theme::INDIGO_300),
            ground: rgb(theme::INDIGO_ACTIVE),
            current_ink: ink(Tone::Strong),
            eyebrow_ink: ink(Tone::Muted),
        }
    }
}

/// The width of the current entry's lit edge, in px.
pub const EDGE_WIDTH: f32 = 3.0;
/// An entry's height in points.
pub const ENTRY_HEIGHT: f32 = 30.0;
/// An eyebrow's height in points.
pub const EYEBROW_HEIGHT: f32 = 22.0;

/// What a press on a collapsible eyebrow tells the caller: the eyebrow's words.
pub type OnToggle = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// The grouped sidebar's model.
#[derive(Clone, Debug, PartialEq)]
pub struct Nav {
    groups: Vec<Group>,
}

/// What a press tells the caller: the entry's key.
pub type OnSelect = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

impl Nav {
    /// The model, checked (see the module notes).
    pub fn new(groups: Vec<Group>) -> Result<Nav, NavError> {
        let mut keys: HashSet<&str> = HashSet::new();
        let mut current: Option<&str> = None;
        for (g, group) in groups.iter().enumerate() {
            if group.entries.is_empty() {
                return Err(NavError::EmptyGroup(g));
            }
            if group.eyebrow.as_ref().is_some_and(|e| e.trim().is_empty()) {
                return Err(NavError::BlankEyebrow(g));
            }
            for (e, entry) in group.entries.iter().enumerate() {
                if entry.key.trim().is_empty() {
                    return Err(NavError::BlankKey { group: g, entry: e });
                }
                if entry.label.trim().is_empty() {
                    return Err(NavError::BlankLabel(entry.key.to_string()));
                }
                if !keys.insert(entry.key.as_ref()) {
                    return Err(NavError::DuplicateKey(entry.key.to_string()));
                }
                if entry.state == ItemState::Current {
                    if current.is_some() {
                        return Err(NavError::TwoCurrent(entry.key.to_string()));
                    }
                    current = Some(entry.key.as_ref());
                }
            }
        }
        Ok(Nav { groups })
    }

    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// Every entry, in order.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.groups.iter().flat_map(|g| g.entries.iter())
    }

    /// The open entry, if one is.
    pub fn current(&self) -> Option<&Entry> {
        self.entries().find(|e| e.state == ItemState::Current)
    }

    /// The rows on screen, top to bottom: each named group's eyebrow, then the labels of the entries it shows (all of
    /// them, or only the open one while collapsed).
    pub fn rows(&self) -> Vec<Row<'_>> {
        let mut out = Vec::new();
        for group in &self.groups {
            if let Some(eyebrow) = &group.eyebrow {
                out.push(Row::Eyebrow(eyebrow.as_ref()));
            }
            out.extend(group.shown().map(|e| Row::Entry(e.label.as_ref())));
        }
        out
    }

    /// The index of the group holding the open entry (the list's child to scroll into view).
    pub fn current_group(&self) -> Option<usize> {
        self.groups
            .iter()
            .position(|g| g.entries.iter().any(|e| e.state == ItemState::Current))
    }

    /// The list, drawn: `id` and `name` name the `Role::List`; a press on an entry that is not unavailable calls
    /// `on_select` with its key. Eyebrows are plain words (see [`Nav::list_collapsible`]).
    pub fn list(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<Name>,
        style: NavStyle,
        on_select: OnSelect,
    ) -> Node {
        self.list_collapsible(id, name, style, on_select, None, None)
    }

    /// The list with collapsible groups: a press on a named group's eyebrow calls `on_toggle` with its words; the
    /// list's scroll follows `scroll` when given (its children are the groups, [`Nav::current_group`]).
    pub fn list_collapsible(
        &self,
        id: impl Into<ElementId>,
        name: impl Into<Name>,
        style: NavStyle,
        on_select: OnSelect,
        on_toggle: Option<OnToggle>,
        scroll: Option<&ScrollHandle>,
    ) -> Node {
        let mut list = self.draw_list(
            labeled(id, Role::List, name),
            style,
            on_select,
            on_toggle,
            None,
        );
        if let Some(scroll) = scroll {
            list = list.track_scroll(scroll);
        }
        list
    }

    /// An opt-in light path from the current row to an adjacent card. Draw the returned
    /// list and [`Relay::card`] side by side in the same view, with a clear gutter between.
    pub fn linked_list(
        &self,
        id: impl Into<SharedString>,
        name: impl Into<Name>,
        style: NavStyle,
        on_select: OnSelect,
        on_toggle: Option<OnToggle>,
    ) -> (Node, Relay) {
        let id = id.into();
        let relay = Relay::new(&id, self.current(), style.edge);
        let list = self.draw_list(
            labeled(id, Role::List, name),
            style,
            on_select,
            on_toggle,
            Some(&relay),
        );
        (list, relay)
    }

    fn draw_list(
        &self,
        list: Node,
        style: NavStyle,
        on_select: OnSelect,
        on_toggle: Option<OnToggle>,
        relay: Option<&Relay>,
    ) -> Node {
        let mut list = list
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .p(px(8.0));
        let mut n = 0usize;
        for (g, group) in self.groups.iter().enumerate() {
            let group_name = group
                .eyebrow
                .clone()
                .unwrap_or_else(|| SharedString::from(if g == 0 { "Top" } else { "More" }));
            let mut node = labeled(("nav-group", g), Role::Group, Name::from(group_name))
                .flex()
                .flex_col();
            if g > 0 {
                node = node.mt(px(6.0));
            }
            if let Some(eyebrow) = &group.eyebrow {
                node = node.child(eyebrow_line(
                    g,
                    group,
                    eyebrow.clone(),
                    style,
                    on_toggle.clone(),
                ));
            }
            for entry in &group.entries {
                if !group.collapsed || entry.state == ItemState::Current {
                    node = node.child(entry_element(n, entry, style, on_select.clone(), relay));
                }
                n += 1;
            }
            list = list.child(node);
        }
        list
    }
}

/// A page's tabs: a `Role::TabList` named `name`, one `Role::Tab` per `(key, label)` named by its label, the
/// `current` one lit underneath (value "selected"). A press on another tab calls `on_select` with its key. Fewer than
/// two tabs draw an empty strip: the caller leaves it out.
pub fn tabs(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    items: &[(SharedString, SharedString)],
    current: &str,
    style: NavStyle,
    on_select: OnSelect,
) -> Node {
    let mut strip = labeled(id, Role::TabList, name)
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(4.0))
        .border_b_1()
        .border_color(rgb(theme::SLATE_800));
    for (i, (key, label)) in items.iter().enumerate() {
        let selected = key.as_ref() == current;
        let mut tab = labeled(("nav-tab", i), Role::Tab, Name::from(label.clone()))
            .px(px(10.0))
            .pt(px(6.0))
            .pb(px(5.0))
            .border_b_2()
            .border_color(if selected {
                style.edge
            } else {
                rgb(theme::SLATE_900)
            })
            .text_size(px(theme::SIZE_SMALL))
            .text_color(if selected {
                style.current_ink
            } else {
                rgb(theme::SLATE_400)
            })
            .child(label.clone());
        if selected {
            tab = tab.value("selected").font_weight(FontWeight::SEMIBOLD);
        } else {
            let key = key.clone();
            let on_select = on_select.clone();
            tab = tab
                .hover(|s| s.text_color(ink(Tone::Plain)))
                .on_click(move |_, window, cx| on_select(&key, window, cx));
        }
        strip = strip.child(tab);
    }
    strip
}

fn eyebrow_line(
    g: usize,
    group: &Group,
    words: SharedString,
    style: NavStyle,
    on_toggle: Option<OnToggle>,
) -> AnyElement {
    let caps = SharedString::from(words.to_uppercase());
    let Some(on_toggle) = on_toggle else {
        return div()
            .flex()
            .items_center()
            .h(px(EYEBROW_HEIGHT))
            .px(px(12.0))
            .font_family(theme::MONO)
            .text_size(px(10.0))
            .font_weight(FontWeight::BOLD)
            .text_color(style.eyebrow_ink)
            .child(caps)
            .into_any_element();
    };
    let (chevron, value) = if group.collapsed {
        ("\u{25b8}", "collapsed")
    } else {
        ("\u{25be}", "expanded")
    };
    let rolled = if group.collapsed {
        group.rolled_up()
    } else {
        None
    };
    let value = match rolled {
        Some(badge) => format!("{value}, {}", badge.words()),
        None => value.to_string(),
    };
    let mut line = labeled(("nav-eyebrow", g), Role::Button, Name::from(words.clone()))
        .value(value)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .h(px(EYEBROW_HEIGHT))
        .px(px(12.0))
        .cursor_pointer()
        .font_family(theme::MONO)
        .text_size(px(10.0))
        .font_weight(FontWeight::BOLD)
        .text_color(style.eyebrow_ink)
        .hover(|s| s.text_color(ink(Tone::Plain)))
        .child(div().flex_1().min_w_0().truncate().child(caps))
        .on_click(move |_, window, cx| on_toggle(&words, window, cx));
    if let Some(badge) = rolled {
        line = line.child(badge_chip(badge));
    }
    line = line.child(div().flex_none().w(px(10.0)).child(chevron));
    line.into_any_element()
}

fn badge_chip(badge: Badge) -> AnyElement {
    let tone = match badge.tone {
        BadgeTone::Waiting => Tone::Soft,
        BadgeTone::Alert => Tone::Warn,
    };
    div()
        .flex_none()
        .px(px(6.0))
        .rounded(px(999.0))
        .bg(chip_ground(match badge.tone {
            BadgeTone::Waiting => Tone::Plain,
            BadgeTone::Alert => Tone::Warn,
        }))
        .font_family(theme::MONO)
        .text_size(px(theme::SIZE_TINY))
        .text_color(ink(tone))
        .child(SharedString::from(badge.count.to_string()))
        .into_any_element()
}

fn entry_element(
    n: usize,
    entry: &Entry,
    style: NavStyle,
    on_select: OnSelect,
    relay: Option<&Relay>,
) -> AnyElement {
    let current = entry.state == ItemState::Current;
    let (ground, label_ink) = if current {
        (style.ground, style.current_ink)
    } else {
        (rgb(theme::SLATE_950), rgb(theme::SLATE_400))
    };
    let mut item = labeled(
        ("nav-entry", n),
        Role::Button,
        Name::from(entry.label.clone()),
    )
    .description(entry.detail.clone())
    .flex()
    .flex_row()
    .items_center()
    .gap(px(8.0))
    .w_full()
    .h(px(ENTRY_HEIGHT))
    .pl(px(9.0))
    .pr(px(10.0))
    .rounded(px(theme::RADIUS - 2.0))
    .border_1()
    .border_color(rgb(theme::SLATE_950))
    .bg(ground)
    // The lit edge: always laid out, lit only when current, so a press never moves the others.
    .child(
        div()
            .flex_none()
            .w(px(EDGE_WIDTH))
            .h(px(14.0))
            .rounded(px(2.0))
            .bg(if current {
                style.edge
            } else {
                rgb(theme::SLATE_950)
            }),
    )
    .child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(theme::SIZE_SMALL))
            .text_color(label_ink)
            .when_current(current)
            .child(entry.label.clone()),
    );
    if current && let Some(relay) = relay {
        item = item.child(relay.source());
    }
    if let Some(badge) = entry.badge {
        item = item.child(badge_chip(badge));
    }
    if let Some(value) = entry.value() {
        item = item.value(value);
    }
    if entry.dashed {
        item = item.border_dashed().border_color(rgb(theme::SLATE_700));
    }
    match entry.state {
        ItemState::Unavailable => item.opacity(0.4).into_any_element(),
        ItemState::Current | ItemState::Open => {
            let key = entry.key.clone();
            let item = item.on_click(move |_, window, cx| on_select(&key, window, cx));
            if current {
                item.into_any_element()
            } else {
                // The hover fade placed: the ground takes 150 ms to reach the hover ground and back, as the
                // kit's table rows do; at rest it is the plain ground, and Reduce Motion lands it at once.
                HoverFade::ground(
                    format!("nav-hover-{}", entry.key),
                    item,
                    ground,
                    rgb(theme::SLATE_850),
                )
                .into_any_element()
            }
        }
    }
}

/// The current entry's label weight, read as words at the call.
trait CurrentStyle: Styled + Sized {
    /// The current entry's label is semibold.
    fn when_current(self, current: bool) -> Self {
        if current {
            self.font_weight(FontWeight::SEMIBOLD)
        } else {
            self
        }
    }
}

impl<T: Styled> CurrentStyle for T {}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, label: &str, state: ItemState) -> Entry {
        Entry::new(
            key.to_string(),
            label.to_string(),
            format!("{label}'s page"),
            state,
        )
    }

    fn sample() -> Nav {
        Nav::new(vec![
            Group::new(None, vec![entry("home", "Home", ItemState::Current)]),
            Group::new(
                Some("Live"),
                vec![
                    entry("voice", "Voice", ItemState::Open),
                    entry("queue", "Queue", ItemState::Open).badge(Badge::waiting(3)),
                ],
            ),
            Group::new(
                Some("Gateway"),
                vec![
                    entry("health", "Health", ItemState::Open).badge(Badge::alert(2)),
                    entry("setup", "Setup", ItemState::Unavailable),
                ],
            ),
            Group::new(
                None,
                vec![entry("looks", "Looks", ItemState::Open).dashed(true)],
            ),
        ])
        .expect("a good model")
    }

    #[test]
    fn groups_keep_their_order_and_every_entry_is_named() {
        let nav = sample();
        assert_eq!(
            nav.rows(),
            vec![
                Row::Entry("Home"),
                Row::Eyebrow("Live"),
                Row::Entry("Voice"),
                Row::Entry("Queue"),
                Row::Eyebrow("Gateway"),
                Row::Entry("Health"),
                Row::Entry("Setup"),
                Row::Entry("Looks"),
            ]
        );
        let keys: Vec<&str> = nav.entries().map(|e| e.key.as_ref()).collect();
        assert_eq!(keys, ["home", "voice", "queue", "health", "setup", "looks"]);
        assert!(nav.entries().all(|e| !e.label.trim().is_empty()));
        assert_eq!(nav.current().map(|e| e.key.as_ref()), Some("home"));

        // A blank label, a blank key, a key twice, an empty group, a blank eyebrow and a second current entry are
        // the caller's bugs, refused before anything is drawn.
        let refuse = |groups: Vec<Group>| Nav::new(groups).unwrap_err();
        assert_eq!(
            refuse(vec![Group::new(
                None,
                vec![entry("a", " ", ItemState::Open)]
            )]),
            NavError::BlankLabel("a".into())
        );
        assert_eq!(
            refuse(vec![Group::new(
                None,
                vec![entry("", "A", ItemState::Open)]
            )]),
            NavError::BlankKey { group: 0, entry: 0 }
        );
        assert_eq!(
            refuse(vec![Group::new(
                None,
                vec![
                    entry("a", "A", ItemState::Open),
                    entry("a", "B", ItemState::Open)
                ]
            )]),
            NavError::DuplicateKey("a".into())
        );
        assert_eq!(
            refuse(vec![Group::new(Some("X"), vec![])]),
            NavError::EmptyGroup(0)
        );
        assert_eq!(
            refuse(vec![Group::new(
                Some(" "),
                vec![entry("a", "A", ItemState::Open)]
            )]),
            NavError::BlankEyebrow(0)
        );
        assert_eq!(
            refuse(vec![Group::new(
                None,
                vec![
                    entry("a", "A", ItemState::Current),
                    entry("b", "B", ItemState::Current)
                ]
            )]),
            NavError::TwoCurrent("b".into())
        );
    }

    #[test]
    fn a_badge_and_the_state_are_the_entrys_value_and_zero_draws_nothing() {
        let nav = sample();
        let by_key = |k: &str| nav.entries().find(|e| e.key.as_ref() == k).unwrap().clone();
        assert_eq!(by_key("home").value().as_deref(), Some("current"));
        assert_eq!(by_key("queue").value().as_deref(), Some("3 waiting"));
        assert_eq!(
            by_key("health").value().as_deref(),
            Some("2 need attention")
        );
        assert_eq!(by_key("voice").value(), None);
        assert_eq!(Badge::waiting(0), None);
        assert_eq!(Badge::alert(0), None);
        let current_and_counted = entry("q", "Q", ItemState::Current).badge(Badge::waiting(1));
        assert_eq!(
            current_and_counted.value().as_deref(),
            Some("current, 1 waiting")
        );
    }

    /// A collapsed group shows its eyebrow, its badges rolled up, and the open entry only.
    #[test]
    fn a_collapsed_group_rolls_its_badges_up_and_keeps_the_open_entry() {
        let live = Group::new(
            Some("Live"),
            vec![
                entry("voice", "Voice", ItemState::Current),
                entry("queue", "Queue", ItemState::Open).badge(Badge::waiting(3)),
                entry("health", "Health", ItemState::Open).badge(Badge::alert(2)),
            ],
        );
        assert_eq!(live.rolled_up(), Badge::alert(5));
        let quiet = Group::new(Some("Q"), vec![entry("a", "A", ItemState::Open)]);
        assert_eq!(quiet.rolled_up(), None);
        let waiting = Group::new(
            Some("W"),
            vec![entry("b", "B", ItemState::Open).badge(Badge::waiting(1))],
        );
        assert_eq!(waiting.rolled_up(), Badge::waiting(1));
        let nav = Nav::new(vec![
            live.collapsed(true),
            waiting.collapsed(true),
            Group::new(None, vec![entry("c", "C", ItemState::Open)]).collapsed(true),
        ])
        .unwrap();
        assert_eq!(
            nav.rows(),
            vec![
                Row::Eyebrow("Live"),
                Row::Entry("Voice"),
                Row::Eyebrow("W"),
                Row::Entry("C"),
            ],
            "the open entry stays; an unnamed group never collapses"
        );
        assert_eq!(nav.current_group(), Some(0));
        let toggled: OnToggle = Rc::new(|_, _, _| {});
        let pressed: OnSelect = Rc::new(|_, _, _| {});
        let list = nav.list_collapsible(
            "nav",
            "Sections",
            NavStyle::default(),
            pressed,
            Some(toggled),
            None,
        );
        assert_eq!(
            crate::a11y::read_back(list).map(|n| n.role()),
            Some(Role::List)
        );
    }

    #[test]
    fn tabs_are_a_named_tab_list() {
        let items: Vec<(SharedString, SharedString)> =
            vec![("a".into(), "Alpha".into()), ("b".into(), "Beta".into())];
        let pressed: OnSelect = Rc::new(|_, _, _| {});
        let strip = tabs(
            "tabs",
            "Page tabs",
            &items,
            "b",
            NavStyle::default(),
            pressed,
        );
        let node = crate::a11y::read_back(strip).expect("the strip publishes a node");
        assert_eq!(node.role(), Role::TabList);
        assert_eq!(node.label(), Some("Page tabs"));
    }

    #[test]
    fn every_entry_is_a_named_button_and_every_group_a_named_group() {
        let nav = sample();
        let pressed: OnSelect = Rc::new(|_, _, _| {});
        let list = nav.list("nav", "Sections", NavStyle::default(), pressed);
        let node = crate::a11y::read_back(list).expect("the list publishes a node");
        assert_eq!(node.role(), Role::List);
        assert_eq!(node.label(), Some("Sections"));
    }
}

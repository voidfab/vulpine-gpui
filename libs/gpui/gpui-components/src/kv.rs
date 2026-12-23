//! A key/value grid, in place of a stack of one-sentence cards each holding one fact (Home's seven, Fleet's three).
//! Each row: a key in a fixed column wide enough not to wrap, an optional LED in the row's tone, and the value.
//!
//! A row's value takes options, so no page draws them by hand: the mono face for a tool's or the gateway's own word
//! ([`KvRow::mono`]), a tone's ink ([`KvRow::ink`]), smaller lines under it ([`KvRow::under`], a [`KvLine`] each) and
//! the fox glow of something that just changed ([`KvRow::lit`], a small light beside the value, inside padding
//! reserved at every strength so the row never moves). [`KvWords`] is a row in words only, as a page's model
//! keeps it; `KvRow::from(&words)` draws it. [`KvRow::says`] gives a row's words when the caller says them its own way
//! (its lines added nothing then), and [`kv_small`] sets facts that sit under a line of their own at the small size, a
//! long key wrapping in its column.
//!
//! A `Role::List` named by the caller, each row a `Role::ListItem` named by its key with the value's words (and its
//! lines') as its description. Library-shaped: words, tones and elements in, no app types, no words of its own.

use gpui::{
    div, px, AnyElement, ElementId, IntoElement, ParentElement, Role, SharedString, Styled,
};

use crate::a11y::{labeled, Name, Node};
use crate::changed;
use crate::status;
use crate::theme::{self, ink, rgb, Tone};

/// The key column's default width in points (fits "Front app to the model" at the body size).
pub const KEY_WIDTH: f32 = 184.0;

/// What joins a row's value and the lines under it in what the row says.
const JOIN: &str = " \u{b7} ";

/// One row.
pub struct KvRow {
    pub key: SharedString,
    /// The value in words, for the accessibility tree (the drawn value may be richer).
    pub says: SharedString,
    pub value: AnyElement,
    /// A LED before the value, in this tone.
    pub led: Option<Tone>,
    /// The value's words in this tone's ink (unset: the grid's plain ink, or the soft ink for a mono value).
    pub ink: Option<Tone>,
    /// The value in the mono face at the small size: a tool's or the gateway's own word (an id, a path, a reason).
    pub mono: bool,
    /// Smaller lines under the value, top to bottom.
    pub under: Vec<KvLine>,
    /// How strongly the value glows now (0 to 100) on a row that can glow; `None` for a row that never does.
    pub lit: Option<u8>,
    /// The caller gave the row's words itself ([`KvRow::says`]): a line under the value adds none to them.
    says_given: bool,
}

/// A line under a row's value: smaller than the value, in its own ink, in the mono face when it is a tool's own word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvLine {
    pub words: SharedString,
    pub tone: Tone,
    pub mono: bool,
}

impl KvLine {
    /// A line in the window's own words.
    pub fn new(words: impl Into<SharedString>, tone: Tone) -> KvLine {
        KvLine {
            words: words.into(),
            tone,
            mono: false,
        }
    }

    /// A line in the mono face (the gateway's or a tool's own word).
    pub fn mono(words: impl Into<SharedString>, tone: Tone) -> KvLine {
        KvLine {
            mono: true,
            ..KvLine::new(words, tone)
        }
    }

    fn drawn(self) -> AnyElement {
        let line = div()
            .text_size(px(theme::SIZE_SMALL))
            .text_color(ink(self.tone))
            .child(self.words);
        if self.mono {
            line.font_family(theme::MONO).into_any_element()
        } else {
            line.into_any_element()
        }
    }
}

/// A row in words only, as a page's model keeps it (cloned, compared, tested): its key, its value, a LED and whether
/// the value is a tool's or the gateway's own word. `KvRow::from(&words)` draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KvWords {
    pub key: String,
    pub value: String,
    pub led: Option<Tone>,
    pub mono: bool,
}

impl KvWords {
    /// A row in the window's own words.
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> KvWords {
        KvWords {
            key: key.into(),
            value: value.into(),
            led: None,
            mono: false,
        }
    }

    /// The value is a tool's or the gateway's own word (drawn in the mono face).
    pub fn mono(mut self) -> KvWords {
        self.mono = true;
        self
    }

    /// A LED in `tone` before the value.
    pub fn led(mut self, tone: Tone) -> KvWords {
        self.led = Some(tone);
        self
    }
}

impl From<&KvWords> for KvRow {
    fn from(words: &KvWords) -> KvRow {
        let mut row = KvRow::text(words.key.clone(), words.value.clone());
        row.led = words.led;
        row.mono = words.mono;
        row
    }
}

impl KvRow {
    /// A row whose value is its words.
    pub fn text(key: impl Into<SharedString>, value: impl Into<SharedString>) -> KvRow {
        let says: SharedString = value.into();
        // The words in a box that takes the row's width and may shrink, so a long value wraps inside its
        // row (bare words in the row's flex box keep their whole width and run past the card's edge).
        let words = gpui::div().flex_1().min_w_0().child(says.clone());
        KvRow::element(key, says, words.into_any_element())
    }

    /// A row drawing `value`, saying `says`.
    pub fn element(
        key: impl Into<SharedString>,
        says: impl Into<SharedString>,
        value: AnyElement,
    ) -> KvRow {
        KvRow {
            key: key.into(),
            says: says.into(),
            value,
            led: None,
            ink: None,
            mono: false,
            under: Vec::new(),
            lit: None,
            says_given: false,
        }
    }

    /// A LED in `tone` before the value.
    pub fn led(mut self, tone: Tone) -> KvRow {
        self.led = Some(tone);
        self
    }

    /// The value's words in `tone`'s ink.
    pub fn ink(mut self, tone: Tone) -> KvRow {
        self.ink = Some(tone);
        self
    }

    /// The value in the mono face at the small size, in the soft ink unless [`KvRow::ink`] says otherwise: a tool's
    /// or the gateway's own word rather than the window's.
    pub fn mono(mut self) -> KvRow {
        self.mono = true;
        self
    }

    /// A smaller line under the value (several stack in order); the row says it after its value, unless the caller
    /// gave the row's words ([`KvRow::says`]).
    pub fn under(mut self, line: KvLine) -> KvRow {
        if !self.says_given {
            self.says = format!("{}{JOIN}{}", self.says, line.words).into();
        }
        self.under.push(line);
        self
    }

    /// What the row says to a screen reader, in the caller's words, whatever lines it draws under its value (before
    /// or after this call): a row whose lines repeat its value, or that says its value and line its own way.
    pub fn says(mut self, words: impl Into<SharedString>) -> KvRow {
        self.says = words.into();
        self.says_given = true;
        self
    }

    /// A row that glows fox when something in it just changed, `strength` 0 to 100 now (the caller fades it:
    /// [`crate::changed::GlowMemory`] steps it with a poll, [`crate::changed::ClockedGlow`] on the motion clock). The
    /// value sits in a padded box at any strength, so the row never moves as it lights or goes out.
    pub fn lit(mut self, strength: u8) -> KvRow {
        self.lit = Some(strength.min(100));
        self
    }

    /// How the value is drawn: what its options make of it.
    fn plan(&self) -> Plan {
        Plan {
            styled: self.mono || self.ink.is_some() || !self.under.is_empty() || self.lit.is_some(),
            mono: self.mono,
            ink: self.ink.or(self.mono.then_some(Tone::Soft)),
            lines: self.under.len(),
            glow_box: self.lit.is_some(),
            glow: self.lit.unwrap_or(0),
        }
    }

    /// The value as its options draw it; a row with none draws its value as given.
    fn drawn_value(self) -> AnyElement {
        let plan = self.plan();
        if !plan.styled {
            return self.value;
        }
        let mut words = div().child(self.value);
        if plan.mono {
            words = words
                .font_family(theme::MONO)
                .text_size(px(theme::SIZE_SMALL));
        }
        if let Some(tone) = plan.ink {
            words = words.text_color(ink(tone));
        }
        if plan.lines == 0 && !plan.glow_box {
            return words.flex_1().min_w_0().into_any_element();
        }
        let mut stack = div().flex().flex_col().gap(px(1.0)).min_w_0().child(words);
        for line in self.under {
            stack = stack.child(line.drawn());
        }
        if !plan.glow_box {
            return stack.flex_1().into_any_element();
        }
        let lit = stack.px(px(theme::space::S)).py(px(2.0)).rounded(px(4.0));
        // GPUI shadows fill transparent boxes. Light only the leading inset, never the text.
        if plan.glow == 0 {
            return lit.into_any_element();
        }
        let rail = div()
            .absolute()
            .left_0()
            .top(px(2.))
            .bottom(px(2.))
            .w(px(3.))
            .rounded(px(1.5))
            .bg(gpui::Rgba {
                a: f32::from(plan.glow) / 100.,
                ..gpui::rgb(changed::FOX)
            });
        lit.relative()
            .child(changed::glowing(rail, plan.glow / 3))
            .into_any_element()
    }
}

/// What a row's options make of its value: drawn as given (not styled), or in a box with its face and ink, its lines
/// under it and, on a row that can glow, a padded box with the glow's strength.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Plan {
    styled: bool,
    mono: bool,
    ink: Option<Tone>,
    lines: usize,
    glow_box: bool,
    glow: u8,
}

/// How a grid sets its rows: the words' size, and whether a key too long for its column wraps (else it is cut).
#[derive(Clone, Copy)]
struct Fit {
    size: f32,
    keys_wrap: bool,
}

/// The grid at the body size, each key on one line in its column.
const BODY: Fit = Fit {
    size: theme::SIZE_BODY,
    keys_wrap: false,
};

/// The grid at the small size, a long key wrapping in its column.
const SMALL: Fit = Fit {
    size: theme::SIZE_SMALL,
    keys_wrap: true,
};

/// The grid, its key column `key_width` points wide.
pub fn kv(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    key_width: f32,
    rows: impl IntoIterator<Item = KvRow>,
) -> Node {
    grid(id, name, key_width, rows, BODY)
}

/// The grid at the small size, for facts under a line of their own (a report's say, a card's lead): keys and values
/// at the small size, and a key longer than its column wraps there instead of being cut.
pub fn kv_small(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    key_width: f32,
    rows: impl IntoIterator<Item = KvRow>,
) -> Node {
    grid(id, name, key_width, rows, SMALL)
}

fn grid(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    key_width: f32,
    rows: impl IntoIterator<Item = KvRow>,
    fit: Fit,
) -> Node {
    let mut list = labeled(id, Role::List, name).flex().flex_col();
    for (i, row) in rows.into_iter().enumerate() {
        let mut line = fitted_row(i, row, key_width, fit);
        if i > 0 {
            line = line.border_t_1().border_color(rgb(theme::role::LINE));
        }
        list = list.child(line);
    }
    list
}

/// Row `i` of a body-size grid.
#[cfg(test)]
fn row_node(i: usize, row: KvRow, key_width: f32) -> Node {
    fitted_row(i, row, key_width, BODY)
}

/// Row `i`: its key in a column `key_width` points wide, its LED and its value; a `Role::ListItem` named by its key,
/// saying its value.
fn fitted_row(i: usize, row: KvRow, key_width: f32, fit: Fit) -> Node {
    let mut value = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme::space::S))
        .flex_1()
        .min_w_0()
        .text_color(ink(Tone::Plain));
    if let Some(tone) = row.led {
        value = value.child(status::dot(tone));
    }
    let key = row.key.clone();
    let says = row.says.clone();
    value = value.child(row.drawn_value());
    let column = div().flex_none().w(px(key_width));
    let column = if fit.keys_wrap {
        column.min_w_0()
    } else {
        column.whitespace_nowrap().overflow_hidden().text_ellipsis()
    };
    labeled(("kv-row", i), Role::ListItem, Name::from(key.clone()))
        .description(says)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme::space::M))
        .py(px(theme::space::S - 2.0))
        .text_size(px(fit.size))
        .child(column.text_color(rgb(theme::role::HINT)).child(key))
        .child(value)
}

#[cfg(test)]
#[path = "kv_tests.rs"]
mod tests;

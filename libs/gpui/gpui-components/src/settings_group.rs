//! A settings group, the rows of one settings page in the order the caller gives, every row labelled. Built for the
//! Glyph's Look group drawn natively (a body, a face, a style with pictures, a mood color, a level and a switch),
//! shaped for any settings page.
//!
//! - [`Group`], [`Row`], [`Control`]: the page as data (keys, words, colors and pictures in);
//! - [`check`] refuses a row without a label or a key used twice; [`outline`] is what the group publishes, row by row
//!   (pure, so a test reads it without a window);
//! - [`settings_group`]: the element, a `Role::Group` named by the caller, each row a `Role::Group` named by its label
//!   (its note the description) holding its control: tiles and swatches a `Role::RadioGroup` (each choice a
//!   `Role::RadioButton`, the chosen one's value "chosen"), a level a `Role::Slider` with its words as the value and a
//!   Less and a More button, a switch a `Role::Switch` ("on" / "off"), a strip [`crate::segmented`]'s; adds a reading
//!   (`Role::Label`, its words the value) and a row of buttons (`Role::Toolbar`, each a `Role::Button`; one not offered
//!   says "unavailable" and why).
//!
//! A Labs choice carries a small tag ([`Choice::tag`]); one drawn only because it is worn (a saved pick the offer no
//! longer holds) is drawn with a dashed edge ([`Choice::worn`], [`crate::dashed`]) so it can be seen and left.
//!
//! Library-shaped: keys, words, colors and pictures in, one callback out
//! ([`OnSet`]); it knows no caller's types and makes no reads or writes. Pictures are the caller's `RenderImage`s, made
//! once and shared (never a new `gpui::Image` per change). Nothing here animates: 0 frames at rest.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    canvas, div, img, px, AnyElement, App, Bounds, ElementId, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Pixels, RenderImage, Rgba, Role, SharedString,
    StatefulInteractiveElement, Styled, Window,
};

use crate::a11y::{labeled, Name, Node};
use crate::dashed::{self, Dash};
use crate::focus_ring::Ringed;
use crate::segmented;
use crate::settings_level::level;
pub use crate::settings_level::level_cells;
use crate::theme::{self, hex, Theme};
use gpui_component::tooltip::Tooltip;

/// What a press asks: the row's key and what it is set to.
pub type OnSet = Rc<dyn Fn(&SharedString, Set, &mut Window, &mut App)>;

/// What a row is set to.
#[derive(Clone, Debug, PartialEq)]
pub enum Set {
    /// A choice, by its key (tiles, swatches, a strip).
    Pick(SharedString),
    /// A level's new value.
    Level(f32),
    /// A switch's new state.
    Toggle(bool),
}

/// One choice of a tile row or a swatch row.
#[derive(Clone)]
pub struct Choice {
    pub key: SharedString,
    /// The choice's name (drawn on a tile, said for a swatch).
    pub label: SharedString,
    /// A tile's picture (a still of what the choice looks like).
    pub picture: Option<Arc<RenderImage>>,
    /// A swatch's color.
    pub swatch: Option<Rgba>,
    /// A small tag after the name ("LABS").
    pub tag: Option<SharedString>,
    /// Drawn only because it is worn (the offer does not hold it): a dashed edge.
    pub worn: bool,
}

impl Choice {
    /// A plain choice: a key and its name.
    pub fn new(key: impl Into<SharedString>, label: impl Into<SharedString>) -> Choice {
        Choice {
            key: key.into(),
            label: label.into(),
            picture: None,
            swatch: None,
            tag: None,
            worn: false,
        }
    }

    pub fn picture(mut self, picture: Arc<RenderImage>) -> Choice {
        self.picture = Some(picture);
        self
    }

    pub fn swatch(mut self, color: Rgba) -> Choice {
        self.swatch = Some(color);
        self
    }

    pub fn tag(mut self, tag: impl Into<SharedString>) -> Choice {
        self.tag = Some(tag.into());
        self
    }

    pub fn worn(mut self, worn: bool) -> Choice {
        self.worn = worn;
        self
    }
}

/// A row's control.
#[derive(Clone)]
pub enum Control {
    /// One of N tiles; a tile with a picture draws it `side` points square.
    Tiles {
        choices: Vec<Choice>,
        chosen: Option<SharedString>,
        side: f32,
    },
    /// One of N colors (a choice without a color draws its name, as "Auto").
    Swatches {
        choices: Vec<Choice>,
        chosen: Option<SharedString>,
    },
    /// One of a few words, as one joined strip.
    Strip {
        items: Vec<(SharedString, SharedString)>,
        chosen: SharedString,
    },
    /// A stepped level from `min` to `max` by `step`, drawn as a row of lit cells; `words` is what it says.
    Level {
        value: f32,
        min: f32,
        max: f32,
        step: f32,
        words: SharedString,
    },
    /// One of N as the kit's dropdown (a button saying the chosen one, the options in a menu laid over the page), for a
    /// list that can run long (a Mac's microphones) and whose names must be whole. A host with a window draws it by
    /// [`dropdown_control`]; [`control_element`] alone (no window) draws the chosen name as a reading.
    Dropdown {
        choices: Vec<Choice>,
        chosen: Option<SharedString>,
    },
    /// On or off.
    Switch { on: bool },
    /// A reading, not a control (a version, a state, where something is), plain or a warning.
    Words { words: SharedString, warn: bool },
    /// A row of buttons, each a [`Press`]; a press sets the row to the button's key (`Set::Pick`). A button not offered
    /// is drawn quiet, says why, and takes no press.
    Buttons { presses: Vec<Press> },
}

/// One button of a [`Control::Buttons`] row.
#[derive(Clone, Debug, PartialEq)]
pub struct Press {
    pub key: SharedString,
    pub label: SharedString,
    /// Why it cannot be pressed now; `None` when it can.
    pub not_now: Option<SharedString>,
}

impl Press {
    /// A button that can be pressed.
    pub fn new(key: impl Into<SharedString>, label: impl Into<SharedString>) -> Press {
        Press {
            key: key.into(),
            label: label.into(),
            not_now: None,
        }
    }

    /// Not offered now, and why (`None` keeps it offered).
    pub fn not_now(mut self, why: Option<impl Into<SharedString>>) -> Press {
        self.not_now = why.map(Into::into);
        self
    }
}

impl Control {
    /// The role the control publishes.
    pub fn role(&self) -> Role {
        match self {
            Control::Tiles { .. } | Control::Swatches { .. } | Control::Strip { .. } => {
                Role::RadioGroup
            }
            Control::Dropdown { .. } => Role::ComboBox,
            Control::Level { .. } => Role::Slider,
            Control::Switch { .. } => Role::Switch,
            Control::Words { .. } => Role::Label,
            Control::Buttons { .. } => Role::Toolbar,
        }
    }

    /// What the control holds, in words (its value).
    pub fn says(&self) -> SharedString {
        let picked = |choices: &[Choice], chosen: &Option<SharedString>| {
            chosen
                .as_ref()
                .and_then(|k| choices.iter().find(|c| &c.key == k))
                .map(|c| c.label.clone())
                .unwrap_or_else(|| "none".into())
        };
        match self {
            Control::Tiles {
                choices, chosen, ..
            }
            | Control::Swatches { choices, chosen }
            | Control::Dropdown { choices, chosen } => picked(choices, chosen),
            Control::Strip { items, chosen } => segmented::chosen_label(items, chosen.as_ref())
                .cloned()
                .unwrap_or_else(|| "none".into()),
            Control::Level { words, .. } => words.clone(),
            Control::Switch { on } => if *on { "on" } else { "off" }.into(),
            Control::Words { words, .. } => words.clone(),
            Control::Buttons { presses } => presses
                .iter()
                .map(|p| p.label.as_ref())
                .collect::<Vec<_>>()
                .join(", ")
                .into(),
        }
    }
}

/// One row of a group.
#[derive(Clone)]
pub struct Row {
    /// The row's stable key (what [`OnSet`] names).
    pub key: SharedString,
    /// The row's name, drawn and published (stable; the reading is the control's value).
    pub label: SharedString,
    pub control: Control,
    /// A line under the control (the row's description).
    pub note: Option<SharedString>,
    /// A small tag after the row's name ("LABS").
    pub tag: Option<SharedString>,
    /// The row was refused (a write failed, a press found no road): a small warn mark before its name.
    pub warned: bool,
}

impl Row {
    pub fn new(
        key: impl Into<SharedString>,
        label: impl Into<SharedString>,
        control: Control,
    ) -> Row {
        Row {
            key: key.into(),
            label: label.into(),
            control,
            note: None,
            tag: None,
            warned: false,
        }
    }

    /// A warn mark before the name (a refused row).
    pub fn warned(mut self, warned: bool) -> Row {
        self.warned = warned;
        self
    }

    pub fn note(mut self, note: impl Into<SharedString>) -> Row {
        self.note = Some(note.into());
        self
    }

    pub fn tag(mut self, tag: impl Into<SharedString>) -> Row {
        self.tag = Some(tag.into());
        self
    }
}

/// A group: its name and its rows, in order.
#[derive(Clone)]
pub struct Group {
    pub name: SharedString,
    pub rows: Vec<Row>,
}

impl Group {
    /// Sets or clears the warn mark of the row on `key`; false when no row has that key.
    pub fn warn_row(&mut self, key: &str, warned: bool) -> bool {
        match self.rows.iter_mut().find(|r| r.key == key) {
            Some(row) => {
                row.warned = warned;
                true
            }
            None => false,
        }
    }
}

/// What a group publishes for one row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    pub key: SharedString,
    pub label: SharedString,
    pub role: Role,
    pub value: SharedString,
}

/// A group that cannot be drawn as given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Malformed {
    /// A row whose label is blank (its key).
    Unlabelled(SharedString),
    /// Two rows on one key.
    Repeated(SharedString),
}

/// The rows as the group publishes them, in order.
pub fn outline(group: &Group) -> Vec<Outline> {
    group
        .rows
        .iter()
        .map(|row| Outline {
            key: row.key.clone(),
            label: row.label.clone(),
            role: row.control.role(),
            value: row.control.says(),
        })
        .collect()
}

/// Refuses a group with an unlabelled row or a key used twice.
pub fn check(group: &Group) -> Result<(), Malformed> {
    for (i, row) in group.rows.iter().enumerate() {
        if row.label.trim().is_empty() {
            return Err(Malformed::Unlabelled(row.key.clone()));
        }
        if group.rows[..i].iter().any(|r| r.key == row.key) {
            return Err(Malformed::Repeated(row.key.clone()));
        }
    }
    Ok(())
}

/// The most lines a note takes at rest.
pub const NOTE_LINES: usize = 2;

/// A reading longer than this many characters needs more than one line in its box.
pub const LONG_READING: usize = 32;

/// Where a [`Layout::Split`] row draws its value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValuePlace {
    /// At the row's right edge, in the control's box.
    Beside,
    /// Left-aligned under the name, the row's full width (a value that needs more than one line).
    Below,
}

/// Where `row`'s value is drawn: a reading that is long or has a line break goes below its name.
pub fn value_place(row: &Row) -> ValuePlace {
    match &row.control {
        Control::Words { words, .. }
            if words.chars().count() > LONG_READING || words.contains('\n') =>
        {
            ValuePlace::Below
        }
        _ => ValuePlace::Beside,
    }
}

/// How far a [`Layout::Split`] row's note runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteSpan {
    /// In the name's column, up to the control's box (a wide control takes the right of the row).
    Column,
    /// The row's full width under it (a switch, a button or a short reading leaves the right empty).
    Full,
}

/// How far `row`'s note runs: full width unless its control is a wide one.
pub fn note_span(row: &Row) -> NoteSpan {
    match row.control {
        Control::Tiles { .. }
        | Control::Swatches { .. }
        | Control::Strip { .. }
        | Control::Level { .. } => NoteSpan::Column,
        _ => NoteSpan::Full,
    }
}

/// The note a row draws: its own, else (a row of buttons) why its buttons are not offered, each reason once.
pub fn drawn_note(row: &Row) -> Option<SharedString> {
    if let Some(note) = &row.note {
        return Some(note.clone());
    }
    let Control::Buttons { presses } = &row.control else {
        return None;
    };
    let mut why: Vec<&str> = Vec::new();
    for reason in presses.iter().filter_map(|p| p.not_now.as_deref()) {
        if !why.contains(&reason) {
            why.push(reason);
        }
    }
    (!why.is_empty()).then(|| why.join(". ").into())
}

/// The tooltip of a button: why it is not offered.
pub fn press_tip(press: &Press) -> Option<SharedString> {
    press.not_now.clone()
}

/// How a row places its name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Layout {
    /// The name above the control (a narrow column: a popover, a sheet).
    Stacked,
    /// The name in a left column this many points wide, the control beside it (a window's page).
    Aside(f32),
    /// The name and its note at the left, taking what the control leaves; the control in a box [`SPLIT_CONTROL`] of the
    /// row wide at its right edge, against the box's end (one column of rows: a settings page; a level's cells fill the
    /// box).
    Split,
}

/// The share of a [`Layout::Split`] row its control's box takes.
pub const SPLIT_CONTROL: f32 = 0.6;

/// The group's colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SettingsInk {
    /// A control's ground (an unchosen tile, the level's dark cells).
    pub raised: Rgba,
    /// Quiet edges.
    pub line: Rgba,
    /// A tile's edge.
    pub edge: Rgba,
    /// A row's name.
    pub label: Rgba,
    /// A choice's name.
    pub plain: Rgba,
    /// A note.
    pub hint: Rgba,
    /// The chosen edge, a lit cell, a switch that is on.
    pub accent: Rgba,
    /// A chosen tile's ground.
    pub active: Rgba,
    /// The Labs tag and a worn choice's dashed edge.
    pub labs: Rgba,
    /// A switch's knob on either track (`UiTokens::knob`); none draws it in `plain` when on, `hint` when off.
    pub knob: Option<Rgba>,
    /// The keyboard focus ring's color: none draws no ring, the default, so a window opts in by setting it.
    pub ring: Option<Rgba>,
}

impl SettingsInk {
    /// A token file's colors (the Gateway app's look is `Theme::fox()`).
    pub fn of(theme: &Theme) -> SettingsInk {
        let u = &theme.ui;
        SettingsInk {
            raised: hex(&u.raised),
            line: hex(&u.line),
            edge: hex(&u.edge),
            label: hex(&u.soft),
            plain: hex(&u.plain),
            hint: hex(&u.hint),
            accent: hex(&u.accent),
            active: hex(&u.active),
            labs: hex(&u.warn),
            knob: u.knob.as_deref().map(hex),
            ring: None,
        }
    }
}

/// The group: `group`'s rows in order under one `Role::Group` named by the group, each as [`row_element`] draws it.
pub fn settings_group(
    id: impl Into<SharedString>,
    group: &Group,
    layout: Layout,
    ink: SettingsInk,
    on_set: OnSet,
) -> Node {
    let id: SharedString = id.into();
    let mut node = labeled(
        ElementId::Name(id.clone()),
        Role::Group,
        Name::from(group.name.clone()),
    )
    .flex()
    .flex_col()
    .gap(px(match layout {
        Layout::Stacked => 14.0,
        Layout::Aside(_) | Layout::Split => 18.0,
    }));
    for row in &group.rows {
        node = node.child(row_element(&id, row, layout, ink, on_set.clone()));
    }
    node
}

/// A part of a row a [`OnMeasure`] is told about as it is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The row's name (its words; the tag after it is [`Part::Tag`]).
    Name,
    /// The small tag after the name ("LABS").
    Tag,
    /// The box the name is drawn in: the key column ([`Layout::Aside`]) or the whole row ([`Layout::Stacked`]).
    Column,
    /// The control's box.
    Control,
}

/// Told each row part's bounds (window points) as laid out, by the row's id (`<group id>-<row key>`): what a layout
/// test reads to prove a name is neither cut by its column nor drawn under its control. `None` in a shipped window.
pub type OnMeasure = std::rc::Rc<dyn Fn(&SharedString, Part, Bounds<Pixels>)>;

/// `element` with a probe telling `measure` its bounds as `part` of row `row_id` (nothing drawn).
pub fn measured<E: ParentElement + Styled>(
    element: E,
    measure: Option<&OnMeasure>,
    row_id: &SharedString,
    part: Part,
) -> E {
    let Some(measure) = measure.cloned() else {
        return element;
    };
    let row_id = row_id.clone();
    element.relative().child(
        canvas(
            move |bounds, _, _| measure(&row_id, part, bounds),
            |_, (), _, _| (),
        )
        .absolute()
        .size_full(),
    )
}

/// One row: a `Role::Group` named by its label (its note the description, the control's words the value), the name,
/// the control and the note placed by `layout`.
pub fn row_element(
    group_id: &SharedString,
    row: &Row,
    layout: Layout,
    ink: SettingsInk,
    on_set: OnSet,
) -> Node {
    row_element_measured(group_id, row, layout, ink, on_set, None)
}

/// [`row_element`], telling `measure` where its name, tag, column and control lie (a layout test's seam).
pub fn row_element_measured(
    group_id: &SharedString,
    row: &Row,
    layout: Layout,
    ink: SettingsInk,
    on_set: OnSet,
    measure: Option<&OnMeasure>,
) -> Node {
    let row_id: SharedString = format!("{group_id}-{}", row.key).into();
    // The name wraps inside its box and its tag sits under it (a long name, or a name and its tag side by side, ran
    // past the key column, under the switch; a wrapping row still let a 2 pt overrun through).
    let mut name = div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(3.0))
        .text_size(px(theme::SIZE_SMALL))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(ink.label)
        .child(measured(
            div().min_w_0().max_w_full().child(row.label.clone()),
            measure,
            &row_id,
            Part::Name,
        ));
    if let Some(tag) = &row.tag {
        name = name.child(measured(
            tag_chip(tag.clone(), ink),
            measure,
            &row_id,
            Part::Tag,
        ));
    }
    let span = note_span(row);
    // At most two lines at rest, in the same hint ink wherever it is placed.
    let note_div = || {
        drawn_note(row).map(|n| {
            div()
                .min_w_0()
                .max_w_full()
                .line_clamp(NOTE_LINES)
                .text_size(px(theme::SIZE_TINY))
                .text_color(ink.hint)
                .child(n)
        })
    };
    let note = note_div();
    let control = control_element(&row_id, row, ink, on_set);
    let name = if row.warned {
        div()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(6.0))
            .child(warn_mark(ink))
            .child(name)
    } else {
        name
    };
    let mut node = labeled(
        ElementId::Name(row_id.clone()),
        Role::Group,
        Name::from(row.label.clone()),
    )
    .value(row.control.says());
    let described = match (&row.note, row.warned) {
        (Some(n), true) => Some(format!("{n} (needs attention)").into()),
        (Some(n), false) => Some(n.clone()),
        (None, true) => Some("needs attention".into()),
        (None, false) => None,
    };
    if let Some(d) = described {
        node = node.description(d);
    }
    match layout {
        Layout::Stacked => measured(
            node.flex()
                .flex_col()
                .gap(px(7.0))
                .child(name)
                .child(match measure {
                    // Measured, the control gets a box of its own to be told about; shipped, it is drawn as it is.
                    Some(_) => measured(div().child(control), measure, &row_id, Part::Control)
                        .into_any_element(),
                    None => control,
                })
                .children(note),
            measure,
            &row_id,
            Part::Column,
        ),
        Layout::Aside(width) => node
            .flex()
            .flex_row()
            .items_start()
            .gap(px(16.0))
            .child(measured(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(width))
                    .pt(px(4.0))
                    .gap(px(3.0))
                    .child(name)
                    .children(note),
                measure,
                &row_id,
                Part::Column,
            ))
            .child(measured(
                div().flex_1().min_w_0().child(control),
                measure,
                &row_id,
                Part::Control,
            )),
        Layout::Split => split_row(node, name, note, span, control, row, measure, &row_id),
    }
}

/// A [`Layout::Split`] row. A long reading goes left-aligned under its name, full width (S7); a small control takes
/// only its own width and its note runs the row's full width under both; a wide control keeps the 0.6 box at the
/// right and the note stays in the name's column.
#[allow(clippy::too_many_arguments)]
fn split_row(
    node: Node,
    name: gpui::Div,
    note: Option<gpui::Div>,
    span: NoteSpan,
    control: AnyElement,
    row: &Row,
    measure: Option<&OnMeasure>,
    row_id: &SharedString,
) -> Node {
    let column = |content: gpui::Div| {
        measured(
            content
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .pt(px(4.0))
                .gap(px(3.0)),
            measure,
            row_id,
            Part::Column,
        )
    };
    if value_place(row) == ValuePlace::Below {
        let reading = measured(
            div().w_full().min_w_0().text_left().child(control),
            measure,
            row_id,
            Part::Control,
        );
        return node
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(column(div().child(name)))
            .child(reading)
            .children(note);
    }
    let box_div = match row.control {
        // A reading wraps in its box, set against its end; a level's cells fill the box.
        Control::Words { .. } => div()
            .flex_none()
            .w(gpui::relative(SPLIT_CONTROL))
            .text_right(),
        Control::Level { .. } => div().flex_none().w(gpui::relative(SPLIT_CONTROL)),
        // Tiles, swatches and a strip: the 0.6 box, set against its end.
        Control::Tiles { .. } | Control::Swatches { .. } | Control::Strip { .. } => div()
            .flex()
            .flex_none()
            .justify_end()
            .w(gpui::relative(SPLIT_CONTROL)),
        // A switch or buttons take only their own width.
        _ => div()
            .flex()
            .flex_none()
            .justify_end()
            .max_w(gpui::relative(SPLIT_CONTROL)),
    };
    let (beside, below) = match span {
        NoteSpan::Column => (column(div().child(name).children(note)), None),
        NoteSpan::Full => (column(div().child(name)), note),
    };
    let top = div()
        .flex()
        .flex_row()
        .items_start()
        .justify_between()
        .gap(px(16.0))
        .child(beside)
        .child(measured(
            box_div.child(control),
            measure,
            row_id,
            Part::Control,
        ));
    node.flex()
        .flex_col()
        .gap(px(3.0))
        .child(top)
        .children(below)
}

/// The small warn mark before a refused row's name.
fn warn_mark(ink: SettingsInk) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .mt(px(1.0))
        .size(px(14.0))
        .rounded(px(999.0))
        .border_1()
        .border_color(ink.labs)
        .font_family(theme::MONO)
        .text_size(px(9.0))
        .font_weight(FontWeight::BOLD)
        .text_color(ink.labs)
        .child("!")
}

#[path = "settings_group_controls.rs"]
mod controls;
pub use controls::{control_element, dropdown_control, strip_node, tag_chip, PICTURE_MARGIN};
#[cfg(test)]
use controls::{press_button, tile};

#[cfg(test)]
#[path = "settings_group_tests.rs"]
mod tests;

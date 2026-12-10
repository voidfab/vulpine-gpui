//! A control row (an admin-panel component): what a press does, a severity chip and the button, or the
//! button grayed with the reason it cannot be pressed here. Library-shaped: the severity is the kit's own four steps of
//! tone and the caller's chip words ("R2"); nothing here knows what the button sends, and the press is the caller's (it
//! asks first, through [`crate::confirm`]).
//!
//! - [`Severity`]: calm, notice, serious, grave: the chip's tone, and whether it reads as a warning;
//! - [`Control`]: the row's words and whether it is offered ([`Control::offered`]);
//! - [`control_row`]: `Role::Group` named by the title (its detail the description), the chip a `Role::Status` named
//!   "Severity", and the button (`Role::Button`) named by its action; a grayed button says "unavailable" and why.
//!
//! The chip carries words ("Drops sessions"), not a code; a caller's code ("R2") goes to [`control_row_coded`], which
//! puts it in the chip's value and the row's description for a screen reader and receipts. A grayed row's reason is
//! short ("Off in this Admin."); the one long explanation of why is a single [`page_notice`] at the top of the page,
//! never repeated per row.

use gpui::{div, px, App, ElementId, ParentElement, Role, SharedString, Styled, Window};
use gpui_component::Disableable;

use crate::a11y::{labeled, Name, Node};
use crate::elements::button;
use crate::status;
use crate::theme::{self, ink, rgb, Tone};

/// How much a press can disturb, in the kit's own steps (the caller maps its classes onto them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Reversible, disturbs nothing.
    Calm,
    /// Takes effect later; disturbs nothing now.
    Notice,
    /// Interrupts something live.
    Serious,
    /// Leaves something down until it is started again.
    Grave,
}

impl Severity {
    /// The chip's tone.
    pub const fn tone(self) -> Tone {
        match self {
            Severity::Calm => Tone::Ok,
            Severity::Notice => Tone::Info,
            Severity::Serious => Tone::Warn,
            Severity::Grave => Tone::Bad,
        }
    }

    /// The step's word, the chip's value for a screen reader.
    pub const fn word(self) -> &'static str {
        match self {
            Severity::Calm => "calm",
            Severity::Notice => "notice",
            Severity::Serious => "serious",
            Severity::Grave => "grave",
        }
    }
}

/// One control row's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Control {
    /// The row's name ("Restart the gateway").
    pub title: SharedString,
    /// What a press does, in one line.
    pub detail: SharedString,
    pub severity: Severity,
    /// The chip's words ("R2").
    pub chip: SharedString,
    /// The button's words ("Restart…").
    pub action: SharedString,
    /// Why it cannot be pressed here, or None when it can.
    pub grayed: Option<SharedString>,
}

impl Control {
    /// Whether the button takes a press.
    pub fn offered(&self) -> bool {
        self.grayed.is_none()
    }
}

/// The severity chip: a small pill in the step's tone, `Role::Status` named "Severity" with the words and step as its
/// value.
pub fn severity_chip(id: impl Into<ElementId>, words: &SharedString, severity: Severity) -> Node {
    coded_chip(id, words, None, severity)
}

/// The severity chip with the caller's code ("R2") after the words in its value.
fn coded_chip(
    id: impl Into<ElementId>,
    words: &SharedString,
    code: Option<&SharedString>,
    severity: Severity,
) -> Node {
    let value = match code {
        Some(code) => format!("{words} {} ({code})", severity.word()),
        None => format!("{words} {}", severity.word()),
    };
    labeled(id, Role::Status, "Severity")
        .value(value)
        .flex_none()
        .child(status::pill(words.clone(), severity.tone()))
}

/// The page's one explanation of why its grayed controls are grayed (an info line on the raised ground), in place
/// of the same paragraph under every row. `Role::Note` named `name`, its words the description.
pub fn page_notice(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    words: impl Into<SharedString>,
) -> Node {
    let words: SharedString = words.into();
    labeled(id, Role::Note, name)
        .description(words.clone())
        .px(px(theme::space::M))
        .py(px(theme::space::S))
        .rounded(px(theme::RADIUS - 2.0))
        .border_1()
        .border_color(rgb(theme::role::LINE))
        .bg(rgb(theme::role::RAISED))
        .text_size(px(theme::SIZE_SMALL))
        .text_color(ink(Tone::Soft))
        .child(words)
}

/// The row: title and detail on the left, the chip and the button on the right. `on_press` runs only when the control
/// is offered; a grayed one draws its button disabled, its reason under the detail.
pub fn control_row(
    id: impl Into<SharedString>,
    control: &Control,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
) -> Node {
    control_row_coded(id, control, None, on_press)
}

/// [`control_row`] with the caller's severity code ("R2"), said in the chip's value and the row's description, never
/// drawn.
pub fn control_row_coded(
    id: impl Into<SharedString>,
    control: &Control,
    code: Option<SharedString>,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
) -> Node {
    let id: SharedString = id.into();
    let offered = control.offered();
    let press = button(
        ElementId::Name(format!("{id}-press").into()),
        control.action.to_string(),
        control.action.clone(),
    )
    .disabled(!offered)
    .on_click(move |_, window, cx| {
        if offered {
            on_press(window, cx);
        }
    });
    let mut words = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(px(2.0))
        .child(
            div()
                .text_size(px(theme::SIZE_BODY))
                .text_color(ink(Tone::Plain))
                .child(control.title.clone()),
        )
        .child(
            div()
                .text_size(px(theme::SIZE_SMALL))
                .text_color(ink(Tone::Muted))
                .child(control.detail.clone()),
        );
    if let Some(why) = &control.grayed {
        words = words.child(
            div()
                .text_size(px(theme::SIZE_TINY))
                .text_color(ink(Tone::Soft))
                .child(why.clone()),
        );
    }
    let mut described = match &control.grayed {
        Some(why) => format!("{} {why}", control.detail),
        None => control.detail.to_string(),
    };
    if let Some(code) = &code {
        described = format!("{described} Severity {code}: {}.", control.chip);
    }
    labeled(
        ElementId::Name(id.clone()),
        Role::Group,
        Name::from(control.title.to_string()),
    )
    .description(described)
    .value(if offered { "offered" } else { "unavailable" })
    .flex()
    .flex_row()
    .items_center()
    .gap(px(theme::GAP / 2.0))
    .px(px(10.0))
    .py(px(8.0))
    .rounded(px(theme::RADIUS - 2.0))
    .bg(rgb(theme::SLATE_850))
    .opacity(if offered { 1.0 } else { 0.6 })
    .child(words)
    .child(coded_chip(
        ElementId::Name(format!("{id}-severity").into()),
        &control.chip,
        code.as_ref(),
        control.severity,
    ))
    .child(press)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    fn control(grayed: Option<&str>) -> Control {
        Control {
            title: "Restart the gateway".into(),
            detail: "Drains the sessions, then launchd starts it again.".into(),
            severity: Severity::Serious,
            chip: "R2".into(),
            action: "Restart\u{2026}".into(),
            grayed: grayed.map(|w| w.to_string().into()),
        }
    }

    #[test]
    fn severity_steps_rise_in_tone_and_only_the_upper_two_warn() {
        assert!(Severity::Calm < Severity::Notice && Severity::Serious < Severity::Grave);
        assert_eq!(Severity::Calm.tone(), Tone::Ok);
        assert_eq!(Severity::Grave.tone(), Tone::Bad);
        let tones: std::collections::BTreeSet<_> = [
            Severity::Calm,
            Severity::Notice,
            Severity::Serious,
            Severity::Grave,
        ]
        .iter()
        .map(|s| s.word())
        .collect();
        assert_eq!(tones.len(), 4);
    }

    #[test]
    fn the_row_is_a_group_named_by_its_title_and_a_grayed_one_says_why() {
        let row = read_back(control_row("r", &control(None), |_, _| {})).expect("a node");
        assert_eq!(
            (row.role(), row.label(), row.value()),
            (Role::Group, Some("Restart the gateway"), Some("offered"))
        );
        let grayed = control(Some("Off in this Admin."));
        assert!(!grayed.offered());
        let row = read_back(control_row("r", &grayed, |_, _| {})).expect("a node");
        assert_eq!(row.value(), Some("unavailable"));
        assert!(row
            .description()
            .is_some_and(|d| d.ends_with("Off in this Admin.")));
        // Words on the chip, the code only in what a screen reader is told.
        let coded = control(None);
        let row = read_back(control_row_coded("r", &coded, Some("R2".into()), |_, _| {}))
            .expect("a node");
        assert!(row
            .description()
            .is_some_and(|d| d.ends_with("Severity R2: R2.")));
        let notice =
            read_back(page_notice("n", "Why some are off", "Writes are off.")).expect("a node");
        assert_eq!(
            (notice.role(), notice.label(), notice.description()),
            (
                Role::Note,
                Some("Why some are off"),
                Some("Writes are off.")
            )
        );
        let chip = read_back(severity_chip("c", &"R2".into(), Severity::Serious)).expect("a node");
        assert_eq!(
            (chip.role(), chip.label(), chip.value()),
            (Role::Status, Some("Severity"), Some("R2 serious"))
        );
    }
}

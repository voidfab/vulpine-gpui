//! Touch-sized controls for a phone window, each labeled by construction and at least [`MIN_TARGET`] points on its
//! short side (Apple's 44 pt hit target), drawn with the kit's tokens so a light or dark token file restyles them.
//!
//! - [`tab_bar`]: the bottom tab strip (`Role::TabList`), equal tabs, the current one lit; it pads itself by the
//!   bottom safe-area inset the caller passes.
//! - [`button`]: a full-width touch button, primary, quiet or unavailable.
//! - [`switch_row`]: a setting's row with a switch (`Role::Switch`, value "on" / "off"); the whole row takes the tap.
//! - [`hold_button`]: press and hold (`Role::Button`): [`Hold::Down`] when the finger lands, [`Hold::Up`] when it lifts
//!   on the button, [`Hold::Cancel`] when it lifts off it. On a touch screen it claims GPUI's touch drag at its start
//!   (a tap would only arrive at the lift); with a mouse it reads the button's down and up.
//!
//! No animation anywhere: a state shows on the next draw, so 0 frames at rest and nothing to snap under reduced motion.
//! `scale` is the text-size factor (Dynamic Type); targets grow with it and never shrink below [`MIN_TARGET`].
//! Library-shaped: words, keys and callbacks in, no app types.

use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, px, App, Bounds, DispatchPhase, ElementId, FontWeight, InteractiveElement,
    MouseButton, ParentElement, Pixels, Role, SharedString, StatefulInteractiveElement, Styled,
    TouchDragEvent, TouchPhase, Window,
};

use crate::a11y::{labeled, Name, Node};
use crate::segmented::OnPick;
use crate::theme::{self, ink, rgb, Tone};

/// The smallest hit target on a touch screen, in points.
pub const MIN_TARGET: f32 = 44.0;

/// A target's side for a text scale: `base` grown by the scale, never under [`MIN_TARGET`].
pub fn target(base: f32, scale: f32) -> f32 {
    (base * scale.max(1.0)).max(MIN_TARGET)
}

/// The bottom tab strip: `items` as `(key, label)`, `current` the lit key, `bottom_inset` the safe area under it.
pub fn tab_bar(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    items: &[(SharedString, SharedString)],
    current: &str,
    scale: f32,
    bottom_inset: f32,
    on_pick: OnPick,
) -> Node {
    let mut bar = labeled(id, Role::TabList, name)
        .flex()
        .flex_row()
        .flex_none()
        .w_full()
        .pb(px(bottom_inset))
        .border_t_1()
        .border_color(rgb(theme::role::LINE))
        .bg(rgb(theme::role::SUNKEN));
    for (i, (key, label)) in items.iter().enumerate() {
        let lit = key.as_ref() == current;
        let mut tab = labeled(("touch-tab", i), Role::Tab, Name::from(label.clone()))
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.0))
            .min_h(px(target(MIN_TARGET + 6.0, scale)))
            .text_size(px(theme::SIZE_SMALL * scale))
            .child(
                // The lit tab's bar on top: a shape as well as a color says which one holds.
                div()
                    .w(px(24.0))
                    .h(px(3.0))
                    .rounded(px(2.0))
                    .when(lit, |d| d.bg(ink(Tone::Accent))),
            )
            .child(label.clone());
        if lit {
            tab = tab
                .value("selected")
                .text_color(ink(Tone::Strong))
                .font_weight(FontWeight::SEMIBOLD);
        } else {
            let (key, on_pick) = (key.clone(), on_pick.clone());
            tab = tab
                .text_color(rgb(theme::role::HINT))
                .on_click(move |_, window, cx| on_pick(&key, window, cx));
        }
        bar = bar.child(tab);
    }
    bar
}

/// How much a touch button stands out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prominence {
    /// The screen's one main step: filled in the accent.
    Primary,
    /// A second step: an edge, no fill.
    Quiet,
    /// Not available now: muted, takes no press (its words say why).
    Unavailable,
}

/// What a touch button's press tells the caller.
pub type OnPress = Rc<dyn Fn(&mut Window, &mut App)>;

/// A touch button: `words` on a plate at least [`MIN_TARGET`] tall, full width of its row.
pub fn button(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    words: impl Into<SharedString>,
    emphasis: Prominence,
    scale: f32,
    on_press: OnPress,
) -> Node {
    let plate = labeled(id, Role::Button, name)
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .min_h(px(target(MIN_TARGET + 6.0, scale)))
        .px(px(theme::space::L))
        .rounded(px(theme::RADIUS + 4.0))
        .border_1()
        .text_size(px(theme::SIZE_BODY * 1.25 * scale))
        .font_weight(FontWeight::SEMIBOLD)
        .child(words.into());
    match emphasis {
        Prominence::Primary => plate
            .border_color(ink(Tone::Accent))
            .bg(ink(Tone::Accent))
            .text_color(rgb(theme::role::SUNKEN))
            .on_click(move |_, window, cx| on_press(window, cx)),
        Prominence::Quiet => plate
            .border_color(rgb(theme::role::EDGE))
            .text_color(ink(Tone::Strong))
            .on_click(move |_, window, cx| on_press(window, cx)),
        Prominence::Unavailable => plate
            .value("unavailable")
            .border_color(rgb(theme::role::LINE))
            .text_color(rgb(theme::role::MUTED)),
    }
}

/// What a switch row tells the caller: the new state.
pub type OnSwitch = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// A setting's row: its name, an optional line under it, and a switch; a tap anywhere on the row flips it.
pub fn switch_row(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    detail: Option<SharedString>,
    on: bool,
    scale: f32,
    on_switch: OnSwitch,
) -> Node {
    let name: Name = name.into();
    let title = SharedString::from(name.as_str().to_string());
    let mut words = div()
        .flex()
        .flex_col()
        .flex_1()
        // The words wrap; the switch never leaves the row at a large text size.
        .min_w(px(0.0))
        .gap(px(2.0))
        .child(
            div()
                .text_size(px(theme::SIZE_BODY * 1.2 * scale))
                .text_color(ink(Tone::Strong))
                .child(title),
        );
    if let Some(detail) = detail {
        words = words.child(
            div()
                .text_size(px(theme::SIZE_SMALL * scale))
                .text_color(rgb(theme::role::HINT))
                .child(detail),
        );
    }
    let track = div()
        .flex()
        .flex_none()
        .items_center()
        .w(px(51.0))
        .h(px(31.0))
        .p(px(2.0))
        .rounded(px(16.0))
        .bg(if on {
            ink(Tone::Ok)
        } else {
            rgb(theme::role::EDGE)
        })
        .when(on, |d| d.justify_end())
        .child(
            div()
                .w(px(27.0))
                .h(px(27.0))
                .rounded(px(14.0))
                // The knob is white in light and dark alike (not a palette role).
                .bg(gpui::rgb(0xffffff))
                .shadow_sm(),
        );
    labeled(id, Role::Switch, name)
        .value(if on { "on" } else { "off" })
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme::space::M))
        .w_full()
        .min_h(px(target(MIN_TARGET + 12.0, scale)))
        .px(px(theme::space::L))
        .py(px(theme::space::S))
        .child(words)
        .child(track)
        .on_click(move |_, window, cx| on_switch(!on, window, cx))
}

/// A press-and-hold's moments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The finger (or the mouse button) went down on the button.
    Down,
    /// It came up on the button.
    Up,
    /// It came up off the button (slid away), or the system took the touch.
    Cancel,
}

/// What a hold button tells the caller.
pub type OnHold = Rc<dyn Fn(Hold, &mut Window, &mut App)>;

/// Where a touch that started on the button now is, as a hold's moment (`None`: nothing to tell).
pub fn hold_moment(
    phase: TouchPhase,
    bounds: Bounds<Pixels>,
    start: gpui::Point<Pixels>,
    now: gpui::Point<Pixels>,
) -> Option<Hold> {
    if !bounds.contains(&start) {
        return None;
    }
    match phase {
        TouchPhase::Started => Some(Hold::Down),
        TouchPhase::Moved => None,
        TouchPhase::Ended if bounds.contains(&now) => Some(Hold::Up),
        TouchPhase::Ended | TouchPhase::Cancelled => Some(Hold::Cancel),
    }
}

/// The hold button: `words` on a round-ended plate `size` points tall (never under [`MIN_TARGET`]), filled in the
/// accent while `held`, quiet while `enabled` is false (it then takes no press).
pub fn hold_button(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    words: impl Into<SharedString>,
    held: bool,
    enabled: bool,
    size: f32,
    on_hold: OnHold,
) -> Node {
    let size = size.max(MIN_TARGET);
    let mut plate = labeled(id, Role::Button, name)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .h(px(size))
        .rounded(px(size / 2.0))
        .border_2()
        .text_size(px((size * 0.3).clamp(15.0, 28.0)))
        .font_weight(FontWeight::SEMIBOLD)
        .child(words.into());
    plate = match (enabled, held) {
        (false, _) => plate
            .value("unavailable")
            .border_color(rgb(theme::role::LINE))
            .text_color(rgb(theme::role::MUTED)),
        (true, true) => plate
            .value("held")
            .border_color(ink(Tone::Accent))
            .bg(ink(Tone::Accent))
            .text_color(rgb(theme::role::SUNKEN)),
        (true, false) => plate
            .border_color(ink(Tone::Accent))
            .bg(rgb(theme::role::RAISED))
            .text_color(ink(Tone::Strong)),
    };
    if !enabled {
        return plate;
    }
    let (down, up, out) = (on_hold.clone(), on_hold.clone(), on_hold.clone());
    let touch = on_hold;
    plate
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            down(Hold::Down, window, cx)
        })
        .on_mouse_up(MouseButton::Left, move |_, window, cx| {
            up(Hold::Up, window, cx)
        })
        .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
            out(Hold::Cancel, window, cx)
        })
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, (), window, _| {
                    let touch = touch.clone();
                    window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let Some(moment) =
                            hold_moment(event.phase, bounds, event.start_position, event.position)
                        else {
                            return;
                        };
                        if moment == Hold::Down {
                            // Claim the touch: it stays a drag to its end instead of turning into a tap.
                            window.prevent_default();
                        }
                        cx.stop_propagation();
                        touch(moment, window, cx);
                    });
                },
            )
            .absolute()
            .size_full(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;
    use gpui::{point, size};

    fn noop_pick() -> OnPick {
        Rc::new(|_, _, _| {})
    }

    #[test]
    fn an_unavailable_button_says_so() {
        let n = read_back(button(
            "b",
            "Scan a QR code",
            "Scan (soon)",
            Prominence::Unavailable,
            1.0,
            Rc::new(|_, _| {}),
        ))
        .expect("a node");
        assert_eq!(n.role(), Role::Button);
        assert_eq!(n.value(), Some("unavailable"));
    }

    #[test]
    fn targets_never_shrink_under_44_points() {
        assert_eq!(target(20.0, 0.8), MIN_TARGET);
        assert_eq!(target(50.0, 0.8), 50.0);
        assert!(target(50.0, 1.5) > 70.0);
    }

    #[test]
    fn the_tab_bar_and_its_tabs_are_labeled() {
        let items = [
            (SharedString::from("talk"), SharedString::from("Talk")),
            (
                SharedString::from("settings"),
                SharedString::from("Settings"),
            ),
        ];
        let n = read_back(tab_bar(
            "tabs",
            "Screens",
            &items,
            "talk",
            1.0,
            34.0,
            noop_pick(),
        ))
        .expect("a node");
        assert_eq!(n.role(), Role::TabList);
        assert_eq!(n.label(), Some("Screens"));
    }

    #[test]
    fn a_switch_says_on_or_off() {
        let on = read_back(switch_row(
            "s",
            "Voice",
            None,
            true,
            1.0,
            Rc::new(|_, _, _| {}),
        ))
        .expect("a node");
        assert_eq!(on.role(), Role::Switch);
        assert_eq!(on.value(), Some("on"));
        let off = read_back(switch_row(
            "s",
            "Voice",
            None,
            false,
            1.0,
            Rc::new(|_, _, _| {}),
        ))
        .expect("a node");
        assert_eq!(off.value(), Some("off"));
    }

    #[test]
    fn a_hold_is_down_on_landing_up_on_lifting_inside_and_cancel_outside() {
        let bounds = Bounds::new(point(px(0.0), px(0.0)), size(px(100.0), px(60.0)));
        let inside = point(px(50.0), px(30.0));
        let outside = point(px(50.0), px(200.0));
        assert_eq!(
            hold_moment(TouchPhase::Started, bounds, inside, inside),
            Some(Hold::Down)
        );
        assert_eq!(
            hold_moment(TouchPhase::Moved, bounds, inside, outside),
            None
        );
        assert_eq!(
            hold_moment(TouchPhase::Ended, bounds, inside, inside),
            Some(Hold::Up)
        );
        assert_eq!(
            hold_moment(TouchPhase::Ended, bounds, inside, outside),
            Some(Hold::Cancel)
        );
        assert_eq!(
            hold_moment(TouchPhase::Cancelled, bounds, inside, inside),
            Some(Hold::Cancel)
        );
        assert_eq!(
            hold_moment(TouchPhase::Started, bounds, outside, outside),
            None,
            "a touch that started elsewhere is not the button's"
        );
    }

    #[test]
    fn a_held_button_says_so_and_a_disabled_one_is_unavailable() {
        let held = read_back(hold_button(
            "h",
            "Hold to talk",
            "Talk",
            true,
            true,
            72.0,
            Rc::new(|_, _, _| {}),
        ))
        .expect("a node");
        assert_eq!(held.role(), Role::Button);
        assert_eq!(held.value(), Some("held"));
        let off = read_back(hold_button(
            "h",
            "Hold to talk",
            "Talk",
            false,
            false,
            72.0,
            Rc::new(|_, _, _| {}),
        ))
        .expect("a node");
        assert_eq!(off.value(), Some("unavailable"));
    }
}

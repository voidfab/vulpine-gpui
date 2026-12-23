//! A one-of-N choice with counts folded into one button ("Component: all · 42 ▾"), for a choice too long for a
//! [`crate::segmented`] strip (Events' components and voice traces, a tool family). A press opens the options in a menu
//! laid over the page (it moves nothing under it), each with its count right-aligned; a pick or a press outside closes
//! it.
//!
//! `Role::ComboBox` named by the caller, its value the chosen option's words; the menu a `Role::MenuListPopup` of the
//! same name, each option a `Role::MenuItem` named by its words ("Tools (42)"), the chosen one with the value
//! "selected". The open state lives in the window under the dropdown's id, closed at first; the menu fades in and out
//! on [`crate::presence`] (an exit stays drawn, unpressable, until its fade ends; 0 frames at rest). Library-shaped: keys, labels and counts in, no app types.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    anchored, deferred, div, px, AnyElement, App, ElementId, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};

use crate::a11y::{labeled, Name, Node};
use crate::focus_ring::Ringed;
use crate::presence::presence;
use crate::theme::{self, ink, rgb, Tone};

thread_local! {
    /// Whether a menu is frosted glass (the app's, set before the panels draw; plain by default, so a window that never
    /// asks draws the raised plate it always did).
    static MENU_FROST: Cell<bool> = const { Cell::new(false) };
}

/// The app says whether menus are frosted glass, before they draw. Only a build with the `frost` feature draws the
/// glass; without it the menu stays the raised plate whatever is asked.
pub fn set_menu_frost(on: bool) {
    MENU_FROST.with(|f| f.set(on));
}

/// Whether menus are asked to be frosted glass now.
pub fn menu_frost() -> bool {
    MENU_FROST.with(Cell::get)
}

#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "system-look"))]
thread_local! {
    /// The system's look the frosted plate is tinted under (the app's, set before the panels draw; the default look
    /// leaves the plate as it was).
    static MENU_LOOK: Cell<vulpine_gpui_surface::system_look::SystemLook> =
        Cell::new(vulpine_gpui_surface::system_look::SystemLook::default());
}

/// The app says which system look a frosted menu's plate follows (the tinted style's accent, the clear style's lighter
/// milk), before the menus draw. Reduce Transparency is the app's to honour by turning [`set_menu_frost`] off.
#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "system-look"))]
pub fn set_menu_look(look: vulpine_gpui_surface::system_look::SystemLook) {
    MENU_LOOK.with(|l| l.set(look));
}

/// The system look a frosted menu follows now.
#[cfg(all(any(target_os = "macos", target_os = "ios"), feature = "system-look"))]
pub fn menu_look() -> vulpine_gpui_surface::system_look::SystemLook {
    MENU_LOOK.with(Cell::get)
}

/// How much of the raised plate's color the frost keeps over the blur, so the options stay legible on a dark page
/// and a light one (the same glass tint `vulpine_gpui_surface::glass::Frost::PANEL`'s white milk gave on neither).
pub const FROST_PLATE_ALPHA: f32 = 0.55;
const _: () = assert!(FROST_PLATE_ALPHA > 0.0 && FROST_PLATE_ALPHA < 1.0);

#[cfg(all(feature = "frost", any(target_os = "macos", target_os = "ios")))]
fn plate_alpha(raised: gpui::Hsla) -> f32 {
    // Table ink beneath a light menu otherwise turns the entire plate grey.
    if raised.l > 0.5 {
        0.84
    } else {
        FROST_PLATE_ALPHA
    }
}

/// What a pick tells the caller: the option's key.
pub type OnPick = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// One option: its key, its label and (when known) how many things it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub key: SharedString,
    pub label: SharedString,
    pub count: Option<usize>,
}

impl Choice {
    pub fn new(key: impl Into<SharedString>, label: impl Into<SharedString>) -> Choice {
        Choice {
            key: key.into(),
            label: label.into(),
            count: None,
        }
    }

    /// The same option holding `count` things.
    pub fn count(self, count: usize) -> Choice {
        Choice {
            count: Some(count),
            ..self
        }
    }

    /// The option's words: "Tools (42)", or the label alone without a count.
    pub fn words(&self) -> String {
        match self.count {
            Some(n) => format!("{} ({n})", self.label),
            None => self.label.to_string(),
        }
    }
}

/// What the closed button says: `title: <chosen label>`, or `title: none` when `current` names no option.
pub fn button_words(title: &str, items: &[Choice], current: &str) -> String {
    let chosen = items
        .iter()
        .find(|c| c.key.as_ref() == current)
        .map_or("none".to_string(), |c| c.label.to_string());
    format!("{title}: {chosen}")
}

/// The menu's option `i`: its words, the count at the right, the chosen one filled.
fn option(id: &SharedString, i: usize, choice: &Choice, chosen: bool, live: bool) -> Node {
    let mut row = labeled(
        ElementId::Name(format!("{id}-option-{i}").into()),
        Role::MenuItem,
        Name::from(choice.words()),
    )
    .flex()
    .flex_row()
    .items_center()
    .gap(px(theme::space::M))
    .px(px(theme::space::M))
    .py(px(theme::space::XS + 1.0))
    .rounded(px(theme::RADIUS - 4.0))
    .text_size(px(theme::SIZE_SMALL))
    .whitespace_nowrap()
    .child(div().flex_1().child(choice.label.clone()))
    .child(
        div()
            .text_color(if chosen {
                ink(Tone::Strong)
            } else {
                ink(Tone::Soft)
            })
            .child(choice.count.map_or(String::new(), |n| n.to_string())),
    );
    if live {
        row = row.cursor_pointer();
    }
    if chosen {
        row = row
            .value("selected")
            .relative()
            .bg(rgb(theme::role::QUIET))
            .text_color(ink(Tone::Strong))
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .absolute()
                    .left(px(3.))
                    .top(px(5.))
                    .bottom(px(5.))
                    .w(px(2.))
                    .rounded(px(1.))
                    .bg(ink(Tone::Accent)),
            );
    } else {
        row = row.text_color(ink(Tone::Plain));
        if live {
            row = row.hover(|s| s.bg(rgb(theme::role::RAISED)));
        }
    }
    row
}

/// The dropdown titled `title` (its name; the button says `title: <chosen>`): `items`, `current` the chosen key, and
/// `on_pick` run with the picked key (the chosen one too, so a caller may treat it as "let go").
pub fn dropdown(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    items: &[Choice],
    current: &str,
    window: &mut Window,
    cx: &mut App,
    on_pick: OnPick,
) -> AnyElement {
    dropdown_ringed(id, title, items, current, window, cx, on_pick, None, false)
}

/// [`dropdown`] whose button wears the keyboard focus ring in `ring` (a window that draws rings asks), and with `bare`
/// says only the chosen label (a settings row already names it), the title staying its accessible name.
#[allow(clippy::too_many_arguments)]
pub fn dropdown_ringed(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    items: &[Choice],
    current: &str,
    window: &mut Window,
    cx: &mut App,
    on_pick: OnPick,
    ring: Option<gpui::Rgba>,
    bare: bool,
) -> AnyElement {
    let id: SharedString = id.into();
    let title: SharedString = title.into();
    let state = window.use_keyed_state(ElementId::Name(format!("{id}-open").into()), cx, |_, _| {
        false
    });
    let open = *state.read(cx);
    let words = if bare {
        button_words("", items, current)
            .trim_start_matches(": ")
            .to_string()
    } else {
        button_words(&title, items, current)
    };
    let chosen_words = items
        .iter()
        .find(|c| c.key.as_ref() == current)
        .map_or("none".to_string(), Choice::words);
    let toggle = state.clone();
    let button = labeled(
        ElementId::Name(format!("{id}-button").into()),
        Role::ComboBox,
        Name::from(title.clone()),
    )
    .value(chosen_words)
    .flex()
    .flex_row()
    .flex_none()
    .items_center()
    .gap(px(theme::space::S))
    .px(px(theme::space::M - 2.0))
    .py(px(3.0))
    .rounded(px(theme::RADIUS - 2.0))
    .border_1()
    .border_color(rgb(theme::role::LINE))
    .bg(rgb(theme::role::SUNKEN))
    .text_size(px(theme::SIZE_SMALL))
    .text_color(ink(Tone::Plain))
    .whitespace_nowrap()
    .cursor_pointer()
    .hover(|s| s.border_color(rgb(theme::role::EDGE)))
    .ringed(ring)
    .on_click(move |_, _, cx| {
        toggle.update(cx, |open, cx| {
            *open = !*open;
            cx.notify();
        })
    })
    .child(words)
    .child(div().text_color(rgb(theme::role::HINT)).child(if open {
        "\u{25b4}"
    } else {
        "\u{25be}"
    }));
    let mut root = div().relative().flex_none().child(button);
    // The menu fades in and, once closed, out; it stays drawn (and out of the way of the page) until the exit ends.
    let shown = presence(&format!("{id}-menu"), open, window, cx);
    if shown.mounted {
        let mut menu = labeled(
            ElementId::Name(format!("{id}-menu").into()),
            Role::MenuListPopup,
            Name::from(title),
        )
        .flex()
        .flex_col()
        .min_w(px(180.0))
        .max_h(px(320.0))
        .overflow_y_scroll()
        .mt(px(4.0 - shown.rise()))
        .opacity(shown.amount)
        .p(px(4.0))
        .gap(px(1.0))
        .rounded(px(theme::RADIUS - 2.0))
        .border_1()
        .border_color(rgb(theme::role::EDGE))
        .shadow_md();
        menu = plate(menu, window);
        if open {
            let close = state.clone();
            menu = menu.occlude().on_mouse_down_out(move |_, _, cx| {
                close.update(cx, |open, cx| {
                    *open = false;
                    cx.notify();
                })
            });
        }
        for (i, choice) in items.iter().enumerate() {
            let row = option(&id, i, choice, choice.key.as_ref() == current, open);
            if !open {
                // Fading out: drawn, not pressable.
                menu = menu.child(row);
                continue;
            }
            let (key, pick, close) = (choice.key.clone(), on_pick.clone(), state.clone());
            menu = menu.child(row.on_click(move |_, window, cx| {
                close.update(cx, |open, cx| {
                    *open = false;
                    cx.notify();
                });
                pick(&key, window, cx);
            }));
        }
        // Anchoring fits the content box, not its rise margin or shadow.
        // Keep the bottom corner visible even on the last row of a scroller.
        root = root.child(
            deferred(anchored().snap_to_window_with_margin(px(12.)).child(menu)).with_priority(1),
        );
    }
    root.into_any_element()
}

/// The menu's plate: the raised color, or (with the `frost` feature and [`set_menu_frost`]) that color over the page's
/// blur: `Frost::PANEL`'s radius, the plate at [`plate_alpha`] where the renderer blurs and the denser
/// `Frost::FALLBACK_ALPHA` where it does not.
#[cfg(all(feature = "frost", any(target_os = "macos", target_os = "ios")))]
fn plate(menu: Node, window: &Window) -> Node {
    use vulpine_gpui_surface::glass::{backdrop_supported, Frost};
    if !menu_frost() {
        return menu.bg(rgb(theme::role::RAISED));
    }
    let raised: gpui::Hsla = rgb(theme::role::RAISED).into();
    let tint = gpui::Hsla {
        a: plate_alpha(raised),
        ..raised
    };
    // The system's look tints the plate (the accent under the tinted style); the default look keeps it.
    #[cfg(feature = "system-look")]
    let tint = menu_look().panel_tint(tint);
    let frost = Frost {
        tint,
        ..Frost::PANEL
    };
    menu.border_color(crate::presence::blend(
        rgb(theme::role::EDGE),
        ink(Tone::Plain),
        0.12,
    ))
    .backdrop_blur(frost.radius)
    .bg(frost.tint_for(backdrop_supported(window)))
}

#[cfg(not(all(feature = "frost", any(target_os = "macos", target_os = "ios"))))]
fn plate(menu: Node, _window: &Window) -> Node {
    menu.bg(rgb(theme::role::RAISED))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::read_back;

    #[test]
    #[cfg(all(feature = "frost", any(target_os = "macos", target_os = "ios")))]
    fn menu_words_read_over_a_dark_row_under_light_frost() {
        for set in theme::TokenSet::ALL {
            for dark in [true, false] {
                let _palette = theme::scoped_active(Some(&set.theme(dark)));
                let raised = rgb(theme::role::RAISED);
                let a = plate_alpha(raised.into());
                if dark {
                    assert_eq!(a, FROST_PLATE_ALPHA);
                    continue;
                }
                let plate = crate::presence::blend(ink(Tone::Strong), raised, a);
                assert!(
                    theme::contrast(ink(Tone::Plain), plate) >= 4.5,
                    "{set:?} {plate:?}"
                );
                assert!(a < 1.);
            }
        }
    }

    #[test]
    fn menus_are_plain_until_an_app_asks_for_frost() {
        assert!(!menu_frost(), "the kit's default is the raised plate");
        set_menu_frost(true);
        assert!(menu_frost());
        set_menu_frost(false);
        assert!(!menu_frost());
    }

    fn items() -> Vec<Choice> {
        vec![
            Choice::new("", "All").count(42),
            Choice::new("tts", "tts").count(30),
            Choice::new("stt", "stt").count(12),
            Choice::new("brain", "brain"),
        ]
    }

    #[test]
    fn an_option_says_its_count_and_the_button_its_choice() {
        let items = items();
        assert_eq!(items[0].words(), "All (42)");
        assert_eq!(items[3].words(), "brain");
        assert_eq!(button_words("Component", &items, "tts"), "Component: tts");
        assert_eq!(button_words("Component", &items, "nope"), "Component: none");
        let id: SharedString = "d".into();
        let node = read_back(option(&id, 1, &items[1], true, true)).expect("a node");
        assert_eq!(
            (node.role(), node.label(), node.value()),
            (Role::MenuItem, Some("tts (30)"), Some("selected"))
        );
        let node = read_back(option(&id, 2, &items[2], false, true)).expect("a node");
        assert_eq!(node.value(), None);
    }
}

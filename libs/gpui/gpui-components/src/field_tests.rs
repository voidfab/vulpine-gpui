//! The one-line field takes the Mac's edit keys while it has the focus, pressed in a headless window (the native gate's
//! app, `crate::init` run as a window's `main` runs it) against the test platform's pasteboard, never the real one:
//!
//! - Command-V pastes the pasteboard's text as one line, cut at the field's bound;
//! - Command-A selects the text, Command-C copies it, Command-X cuts it, and a key typed over the selection replaces it;
//! - Command-Z takes back the last edit (a run of typed characters is one) and Shift-Command-Z puts it back;
//! - Tab reaches the field (it was no tab stop: the gate's Tab walk in the orb window's sheet never landed on it);
//! - with the focus elsewhere, the window's own Command-V binding (in the window's key context) still hears the key;
//! - every edit key is bound in the field's key context: GPUI ranks a binding without a context as matching at the
//!   deepest context, so one would beat every window's binding of the same key.

use gpui::{
    actions, div, AnyWindowHandle, AppContext, ClipboardItem, Context, Entity, FocusHandle,
    InteractiveElement, IntoElement, KeyBinding, ParentElement, Render, Styled, Window,
    WindowHandle,
};

use crate::field::{text_field, Field, KEY_CONTEXT};
use vulpine_gpui_gate::gate::Headless;

actions!(native_kit_field_tests, [WindowPaste]);

/// The window's own key context, where it binds its Command-V.
const FORM: &str = "FieldForm";

/// A field and a second focusable beside it, in a view that counts the window's own Command-V.
struct Form {
    field: Entity<Field>,
    other: FocusHandle,
    window_pastes: usize,
}

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .key_context(FORM)
            .on_action(cx.listener(|form, _: &WindowPaste, _, _| form.window_pastes += 1))
            .child(text_field(
                "invitation",
                "Invitation",
                "paste the invitation",
                &self.field,
                cx,
            ))
            .child(div().id("other").track_focus(&self.other).child("other"))
    }
}

struct Open {
    gate: Headless,
    window: WindowHandle<Form>,
}

impl Open {
    /// A form whose field holds at most `max` characters, the window's Command-V bound in its own key context (bound
    /// after the field's, so it would win any tie), the field focused.
    fn new(max: usize) -> Open {
        let mut gate = crate::test_gate::headless();
        gate.app()
            .update(|cx| cx.bind_keys([KeyBinding::new("cmd-v", WindowPaste, Some(FORM))]));
        let window = gate
            .open("field keys", 320.0, 120.0, |_, cx| {
                cx.new(|cx| Form {
                    field: cx.new(|cx| Field::new(max, cx.focus_handle())),
                    other: cx.focus_handle(),
                    window_pastes: 0,
                })
            })
            .expect("the window");
        let mut open = Open { gate, window };
        open.focus(true);
        open
    }

    fn any(&self) -> AnyWindowHandle {
        self.window.into()
    }

    /// Focuses the field (`true`) or the other focusable.
    fn focus(&mut self, field: bool) {
        let window = self.window;
        self.gate
            .app()
            .update(|cx| {
                window.update(cx, |form, window, cx| {
                    let handle = if field {
                        form.field.read(cx).focus.clone()
                    } else {
                        form.other.clone()
                    };
                    window.focus(&handle, cx);
                })
            })
            .expect("focus");
        self.gate.draw(self.any()).expect("draw");
    }

    /// Presses each space-separated keystroke (`cmd-v`, `h`, `shift-cmd-z`) as the platform sends it.
    fn press(&mut self, keys: &'static str) {
        let window = self.any();
        self.gate.press(window, keys).expect(keys);
    }

    fn text(&mut self) -> String {
        let window = self.window;
        self.gate
            .app()
            .update(|cx| {
                window.read_with(cx, |form, cx| form.field.read(cx).text.text().to_string())
            })
            .expect("text")
    }

    fn window_pastes(&mut self) -> usize {
        let window = self.window;
        self.gate
            .app()
            .update(|cx| window.read_with(cx, |form, _| form.window_pastes))
            .expect("count")
    }

    fn put(&mut self, text: &str) {
        self.gate
            .app()
            .update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text.to_string())));
    }

    fn pasteboard(&mut self) -> Option<String> {
        self.gate
            .app()
            .update(|cx| cx.read_from_clipboard().and_then(|item| item.text()))
    }
}

#[test]
fn command_v_pastes_the_pasteboard_as_one_line_cut_at_the_bound() {
    let mut open = Open::new(24);
    open.put("vulpine-reach:2:\nb2xk\r\n");
    open.press("cmd-v");
    assert_eq!(open.text(), "vulpine-reach:2:b2xk", "line breaks dropped");
    assert_eq!(open.window_pastes(), 0, "the field took the key");
    open.put("LONGER-THAN-THE-ROOM");
    open.press("cmd-v");
    assert_eq!(open.text(), "vulpine-reach:2:b2xkLONG", "cut at the bound");
    assert_eq!(
        open.pasteboard().as_deref(),
        Some("LONGER-THAN-THE-ROOM"),
        "a paste leaves the pasteboard as it was"
    );
}

#[test]
fn command_a_selects_command_c_copies_command_x_cuts_and_typing_replaces() {
    let mut open = Open::new(40);
    open.put("before");
    open.press("h i");
    open.press("cmd-c");
    assert_eq!(
        open.pasteboard().as_deref(),
        Some("before"),
        "nothing selected: Command-C copies nothing"
    );
    open.press("cmd-a cmd-c");
    assert_eq!(open.pasteboard().as_deref(), Some("hi"));
    assert_eq!(open.text(), "hi", "a copy keeps the text");
    open.press("o");
    assert_eq!(open.text(), "o", "typed over the selection");
    open.press("k cmd-a cmd-x");
    assert_eq!(open.pasteboard().as_deref(), Some("ok"));
    assert_eq!(open.text(), "", "cut");
    open.press("y e s cmd-a backspace");
    assert_eq!(open.text(), "", "Backspace takes the selection");
    open.put("pasted");
    open.press("n o cmd-a cmd-v");
    assert_eq!(
        open.text(),
        "pasted",
        "a paste over the selection replaces it"
    );
}

#[test]
fn command_z_takes_back_the_last_edit_and_shift_command_z_puts_it_back() {
    let mut open = Open::new(40);
    open.press("a b");
    open.put("cd");
    open.press("cmd-v");
    assert_eq!(open.text(), "abcd");
    open.press("cmd-z");
    assert_eq!(open.text(), "ab", "the paste taken back");
    open.press("cmd-z");
    assert_eq!(open.text(), "", "the typed run is one edit");
    open.press("cmd-z");
    assert_eq!(open.text(), "", "nothing left to take back");
    open.press("shift-cmd-z");
    assert_eq!(open.text(), "ab");
    open.press("shift-cmd-z");
    assert_eq!(open.text(), "abcd");
    open.press("cmd-z x");
    assert_eq!(open.text(), "abx");
    open.press("shift-cmd-z");
    assert_eq!(open.text(), "abx", "a new edit ends the redo");
}

#[test]
fn the_window_keeps_its_command_v_while_the_field_is_not_focused() {
    let mut open = Open::new(40);
    open.put("not for the field");
    open.focus(false);
    open.press("cmd-v");
    assert_eq!(open.text(), "", "the field heard nothing");
    assert_eq!(open.window_pastes(), 1, "the window's own binding did");
    open.focus(true);
    open.press("cmd-v");
    assert_eq!(open.text(), "not for the field");
    assert_eq!(
        open.window_pastes(),
        1,
        "the focused field's binding came first"
    );
}

#[test]
fn tab_reaches_the_field_and_it_takes_what_is_typed() {
    let mut open = Open::new(40);
    open.focus(false);
    let window = open.any();
    open.gate
        .reach(window, "TextInput", "Invitation")
        .expect("Tab reaches the field, as it reaches a Mac's text field");
    open.put("pasted");
    open.press("o k cmd-v");
    assert_eq!(open.text(), "okpasted");
}

#[test]
fn every_edit_key_is_bound_in_the_fields_key_context_alone() {
    let mut gate = crate::test_gate::headless();
    let bound: Vec<(String, Option<String>)> = gate.app().update(|cx| {
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        keymap
            .bindings()
            .filter(|b| b.action().name().starts_with("native_kit_field::"))
            .map(|b| {
                (
                    b.action().name().to_string(),
                    b.predicate().map(|p| p.to_string()),
                )
            })
            .collect()
    });
    let names: Vec<&str> = bound.iter().map(|(n, _)| n.as_str()).collect();
    for action in ["Paste", "Copy", "Cut", "SelectAll", "Undo", "Redo"] {
        assert!(
            names.contains(&format!("native_kit_field::{action}").as_str()),
            "{action} is bound by `crate::init`: {names:?}"
        );
    }
    for (name, context) in &bound {
        assert_eq!(context.as_deref(), Some(KEY_CONTEXT), "{name}");
    }
}

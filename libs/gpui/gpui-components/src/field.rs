//! A one-line text field: a write's form fields (a pipeline's close reason, a clip's new label) without an editor.
//! Library-shaped: the text is the caller's to read; nothing here knows what it is for.
//!
//! - [`FieldText`]: the text and its bound, and what one key press does to it (a printable character appends while
//!   the bound allows, Backspace removes the last character; a key with Command or Control held is left to the edit
//!   keys below or to the window). Pure, so a test types into it without a window.
//! - The edit keys, as a Mac's text field takes them: Command-V pastes the pasteboard's text as one line (line breaks
//!   and other control characters dropped, cut at the bound), Command-A selects the text, Command-C copies the
//!   selection, Command-X cuts it, a key typed or pasted over it replaces it, Command-Z takes back the last edit (a run
//!   of typed characters, or of Backspaces, is one) and Shift-Command-Z puts it back. They are GPUI actions bound in
//!   the field's own key context ([`KEY_CONTEXT`], [`bind_keys`], which `crate::init` runs), so they reach the field
//!   only while it has the focus and the window's own bindings hear the same keys everywhere else.
//! - A secret field ([`FieldText::secret`]) draws a dot for each character, never copies or cuts, and its `Debug`
//!   says how many characters it holds, never which.
//! - [`Field`]: the text with its focus handle (an `Entity` the caller keeps, `Window::use_keyed_state` in a view).
//! - [`text_field`]: the field (`Role::TextInput` named by the caller, its value the text, its description the
//!   placeholder); a click focuses it and the keys it gets while focused edit it.

use gpui::{
    actions, div, px, App, ClipboardItem, Entity, FocusHandle, InteractiveElement, KeyBinding,
    KeyDownEvent, MouseButton, ParentElement, Role, SharedString, Styled,
};

use crate::a11y::{labeled, Node};
use crate::theme::{self, ink, rgb, Tone};

actions!(
    native_kit_field,
    [
        /// Command-V: the pasteboard's text, as one line.
        Paste,
        /// Command-C: the selection to the pasteboard.
        Copy,
        /// Command-X: the selection to the pasteboard, taken out.
        Cut,
        /// Command-A: the whole text selected.
        SelectAll,
        /// Command-Z: the last edit taken back.
        Undo,
        /// Shift-Command-Z: the last edit taken back, put back.
        Redo,
    ]
);

/// The key context every field's element sets: the edit keys are bound in it alone.
pub const KEY_CONTEXT: &str = "NativeKitField";

/// Binds the edit keys in [`KEY_CONTEXT`] (never without a context, so a window's own Command-V, Command-Z or
/// Command-A still hears its keys while no field has the focus). `crate::init` runs it; call it yourself only in an app
/// that skips `init`.
pub fn bind_keys(cx: &mut App) {
    let at = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("cmd-v", Paste, at),
        KeyBinding::new("cmd-c", Copy, at),
        KeyBinding::new("cmd-x", Cut, at),
        KeyBinding::new("cmd-a", SelectAll, at),
        KeyBinding::new("cmd-z", Undo, at),
        KeyBinding::new("shift-cmd-z", Redo, at),
    ]);
}

/// How many edits Command-Z can take back.
pub const UNDO_DEPTH: usize = 64;

/// The edit a run of keys makes, so a run of typed characters (or of Backspaces) is taken back as one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Run {
    #[default]
    None,
    Typing,
    Deleting,
}

/// The text of a one-line field and its bound, in characters, with its selection (all of it or none: the field has no
/// caret) and the edits Command-Z can take back.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct FieldText {
    text: String,
    max: usize,
    selected: bool,
    secret: bool,
    undo: Vec<String>,
    redo: Vec<String>,
    run: Run,
}

impl std::fmt::Debug for FieldText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = f.debug_struct("FieldText");
        if self.secret {
            s.field("text", &format_args!("<{} characters hidden>", self.len()));
        } else {
            s.field("text", &self.text);
        }
        s.field("max", &self.max)
            .field("selected", &self.selected)
            .field("secret", &self.secret)
            .field("undo", &self.undo.len())
            .field("redo", &self.redo.len())
            .finish()
    }
}

/// `text` as one line: line breaks, tabs and other control characters left out.
fn one_line(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().filter(|c| !c.is_control())
}

impl FieldText {
    /// An empty field that holds at most `max` characters.
    pub const fn new(max: usize) -> Self {
        Self {
            text: String::new(),
            max,
            selected: false,
            secret: false,
            undo: Vec::new(),
            redo: Vec::new(),
            run: Run::None,
        }
    }

    /// An empty secret field: drawn as dots, never copied or cut, hidden from `Debug`.
    pub const fn secret(max: usize) -> Self {
        let mut f = Self::new(max);
        f.secret = true;
        f
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_secret(&self) -> bool {
        self.secret
    }

    /// Whether the text is selected (Command-A).
    pub fn selected(&self) -> bool {
        self.selected && !self.text.is_empty()
    }

    /// What the field draws and reads out: the text, or a dot for each of a secret field's characters.
    pub fn shown(&self) -> String {
        if self.secret {
            "\u{2022}".repeat(self.len())
        } else {
            self.text.clone()
        }
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    /// Replaces the text, cut to the bound and with line breaks and other control characters left out. The caller's
    /// write (a prefill, a clear), not an edit: the selection and what Command-Z could take back go with it.
    pub fn set(&mut self, text: &str) {
        self.text = one_line(text).take(self.max).collect();
        self.forget();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.forget();
    }

    fn forget(&mut self) {
        self.selected = false;
        self.undo.clear();
        self.redo.clear();
        self.run = Run::None;
    }

    /// Keeps the text as it is now for Command-Z, unless this edit continues a run of the same kind.
    fn remember(&mut self, run: Run) {
        if run == Run::None || run != self.run {
            if self.undo.len() == UNDO_DEPTH {
                self.undo.remove(0);
            }
            self.undo.push(self.text.clone());
        }
        self.redo.clear();
        self.run = run;
    }

    /// Takes the selection out (an edit over it replaces it). Whether there was one.
    fn take_selection(&mut self) -> bool {
        let had = self.selected();
        self.selected = false;
        if had {
            self.text.clear();
        }
        had
    }

    /// Adds `chars` at the end, up to the bound.
    fn insert(&mut self, chars: impl Iterator<Item = char>) {
        let room = self.max.saturating_sub(self.len());
        self.text.extend(chars.take(room));
    }

    /// One key press (`key` is the key's name, `typed` the character it types): whether the text changed (the key was
    /// the field's). A key with Command or Control held (`shortcut`) changes nothing here: the edit keys are actions
    /// ([`bind_keys`]), the rest the window's. A key that types nothing (an arrow, Escape) lets go of the selection, as
    /// a Mac's field does, and is still the window's.
    pub fn key(&mut self, key: &str, typed: Option<&str>, shortcut: bool) -> bool {
        if shortcut {
            return false;
        }
        if key == "backspace" {
            if self.selected() {
                self.remember(Run::None);
                return self.take_selection();
            }
            if self.text.is_empty() {
                return false;
            }
            self.remember(Run::Deleting);
            return self.text.pop().is_some();
        }
        let Some(typed) = typed.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
        else {
            self.selected = false;
            return false;
        };
        let over = self.selected();
        if !over && self.len() >= self.max {
            return false;
        }
        self.remember(if over { Run::None } else { Run::Typing });
        self.take_selection();
        self.insert(typed.chars());
        true
    }

    /// Command-V: `pasted` as one line, over the selection or at the end, cut at the bound. Whether the text changed.
    pub fn paste(&mut self, pasted: &str) -> bool {
        let over = self.selected();
        if one_line(pasted).next().is_none() || (!over && self.len() >= self.max) {
            return false;
        }
        self.remember(Run::None);
        self.take_selection();
        self.insert(one_line(pasted));
        true
    }

    /// Command-A: the whole text selected. Whether that changed anything.
    pub fn select_all(&mut self) -> bool {
        let was = self.selected();
        self.selected = true;
        self.run = Run::None;
        self.selected() != was
    }

    /// Lets go of the selection (a click in the field; the next typed run is its own edit). Whether there was one.
    pub fn deselect(&mut self) -> bool {
        let had = self.selected();
        self.selected = false;
        self.run = Run::None;
        had
    }

    /// Command-C: the selected text, for the pasteboard (none without a selection, and never a secret field's).
    pub fn copy(&self) -> Option<String> {
        (self.selected() && !self.secret).then(|| self.text.clone())
    }

    /// Command-X: the selected text taken out, for the pasteboard (none without a selection, and never a secret
    /// field's, which keeps its text).
    pub fn cut(&mut self) -> Option<String> {
        let cut = self.copy()?;
        self.remember(Run::None);
        self.take_selection();
        Some(cut)
    }

    /// Command-Z: the text before the last edit. Whether there was one to take back.
    pub fn undo(&mut self) -> bool {
        let Some(before) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(&mut self.text, before));
        self.selected = false;
        self.run = Run::None;
        true
    }

    /// Shift-Command-Z: the edit Command-Z took back, put back. Whether there was one.
    pub fn redo(&mut self) -> bool {
        let Some(after) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(&mut self.text, after));
        self.selected = false;
        self.run = Run::None;
        true
    }
}

/// A field's text and the focus it takes keys through.
pub struct Field {
    pub text: FieldText,
    pub focus: FocusHandle,
}

impl Field {
    pub fn new(max: usize, focus: FocusHandle) -> Self {
        Self {
            text: FieldText::new(max),
            focus,
        }
    }

    /// A secret field ([`FieldText::secret`]).
    pub fn secret(max: usize, focus: FocusHandle) -> Self {
        Self {
            text: FieldText::secret(max),
            focus,
        }
    }
}

/// Runs `edit` on the field's text and redraws it when it says the field changed.
fn edit(state: &Entity<Field>, cx: &mut App, edit: impl FnOnce(&mut FieldText) -> bool) {
    state.update(cx, |f, cx| {
        if edit(&mut f.text) {
            cx.notify();
        }
    });
}

/// The field: the text (or the placeholder, muted, while empty), a click to focus it, the keys while focused.
pub fn text_field(
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    placeholder: impl Into<SharedString>,
    state: &Entity<Field>,
    app: &App,
) -> Node {
    let field = state.read(app);
    let shown = field.text.shown();
    let selected = field.text.selected();
    let placeholder: SharedString = placeholder.into();
    let focus = field.focus.clone();
    let name: SharedString = name.into();
    let empty = shown.is_empty();
    let words: SharedString = if empty {
        placeholder.clone()
    } else {
        shown.clone().into()
    };
    // The selection (Command-A) is drawn behind the words alone; a field without one draws as it always has.
    let words = if selected {
        div()
            .flex()
            .child(div().bg(rgb(theme::INDIGO_BORDER)).child(words))
    } else {
        div().child(words)
    };
    let (click, paste, copy, cut, all, undo, redo, keys) = (
        state.clone(),
        state.clone(),
        state.clone(),
        state.clone(),
        state.clone(),
        state.clone(),
        state.clone(),
        state.clone(),
    );
    labeled(id, Role::TextInput, name.to_string())
        .value(shown)
        .description(placeholder)
        // A tab stop, as a Mac's field is: a handle from `cx.focus_handle()` is not one, and `track_focus` keeps the
        // caller's handle as it is (the role's own tab stop is set on the handle it replaces).
        .track_focus(&field.focus.clone().tab_stop(true))
        .key_context(KEY_CONTEXT)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            edit(&click, cx, FieldText::deselect);
            window.focus(&focus, cx);
        })
        .on_action(move |_: &Paste, _, cx| {
            // The pasteboard's text goes into the field and nowhere else: never logged, never said.
            if let Some(pasted) = cx.read_from_clipboard().and_then(|item| item.text()) {
                edit(&paste, cx, |f| f.paste(&pasted));
            }
        })
        .on_action(move |_: &Copy, _, cx| {
            if let Some(copied) = copy.read(cx).text.copy() {
                cx.write_to_clipboard(ClipboardItem::new_string(copied));
            }
        })
        .on_action(move |_: &Cut, _, cx| {
            let taken = cut.update(cx, |f, cx| {
                let taken = f.text.cut();
                if taken.is_some() {
                    cx.notify();
                }
                taken
            });
            if let Some(taken) = taken {
                cx.write_to_clipboard(ClipboardItem::new_string(taken));
            }
        })
        .on_action(move |_: &SelectAll, _, cx| edit(&all, cx, FieldText::select_all))
        .on_action(move |_: &Undo, _, cx| edit(&undo, cx, FieldText::undo))
        .on_action(move |_: &Redo, _, cx| edit(&redo, cx, FieldText::redo))
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let held = &event.keystroke.modifiers;
            let changed = keys.update(cx, |f, cx| {
                let selected = f.text.selected();
                let changed = f.text.key(
                    &event.keystroke.key,
                    event.keystroke.key_char.as_deref(),
                    held.platform || held.control,
                );
                if changed || f.text.selected() != selected {
                    cx.notify();
                }
                changed
            });
            if changed {
                cx.stop_propagation();
            }
        })
        .min_w(px(160.0))
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(rgb(theme::SLATE_700))
        .bg(rgb(theme::SLATE_900))
        .text_size(px(theme::SIZE_SMALL))
        .text_color(ink(if empty { Tone::Muted } else { Tone::Plain }))
        .child(words)
}

// The edit keys pressed in a headless window (the native gate's app and test pasteboard).
#[cfg(all(test, target_os = "macos"))]
#[path = "field_tests.rs"]
mod window_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_type_up_to_the_bound_and_backspace_takes_the_last() {
        let mut f = FieldText::new(5);
        assert!(f.key("h", Some("h"), false));
        assert!(
            f.key("i", Some("I"), false),
            "the typed character, shifted or not"
        );
        assert!(f.key("space", Some(" "), false));
        assert_eq!(f.text(), "hI ");
        assert!(f.key("x", Some("xyz"), false));
        assert_eq!(f.text(), "hI xy", "cut at the bound");
        assert!(!f.key("q", Some("q"), false), "full");
        assert!(f.key("backspace", None, false));
        assert_eq!(f.text(), "hI x");
    }

    #[test]
    fn shortcuts_control_keys_and_bare_keys_type_nothing() {
        let mut f = FieldText::new(10);
        assert!(
            !f.key("v", Some("v"), true),
            "Command-V is an action, never a typed v"
        );
        assert!(!f.key("enter", Some("\n"), false));
        assert!(!f.key("left", None, false));
        assert!(!f.key("backspace", None, false), "nothing to take");
        assert_eq!(f.text(), "");
    }

    #[test]
    fn set_keeps_one_line_within_the_bound() {
        let mut f = FieldText::new(4);
        f.set("a\nbcdef");
        assert_eq!(f.text(), "abcd");
        f.clear();
        assert_eq!(f.text(), "");
    }

    #[test]
    fn a_paste_is_one_line_over_the_selection_or_at_the_end_within_the_bound() {
        let mut f = FieldText::new(12);
        assert!(!f.paste("\r\n\t"), "nothing but line breaks pastes nothing");
        assert!(f.paste("ab\r\ncd\te"));
        assert_eq!(f.text(), "abcde", "line breaks, tabs and returns dropped");
        assert!(f.paste("0123456789"));
        assert_eq!(f.text(), "abcde0123456", "cut at the bound");
        assert!(!f.paste("x"), "full");
        assert!(f.select_all());
        assert!(f.paste("new"));
        assert_eq!(f.text(), "new", "over the selection");
        assert!(!f.selected(), "the selection goes with the paste");
    }

    #[test]
    fn copy_and_cut_take_the_selection_only() {
        let mut f = FieldText::new(10);
        f.set("hello");
        assert_eq!(f.copy(), None, "nothing selected");
        assert_eq!(f.cut(), None);
        assert_eq!(f.text(), "hello");
        assert!(f.select_all());
        assert!(!f.select_all(), "already selected");
        assert_eq!(f.copy().as_deref(), Some("hello"));
        assert_eq!(f.text(), "hello", "a copy keeps the text");
        assert_eq!(f.cut().as_deref(), Some("hello"));
        assert_eq!(f.text(), "");
        assert!(!f.selected());
        f.set("again");
        f.select_all();
        assert!(
            !f.key("escape", None, false),
            "a key that types nothing stays the window's"
        );
        assert!(!f.selected(), "and lets go of the selection");
        f.select_all();
        assert!(f.deselect(), "a click lets go of it");
        assert_eq!(f.copy(), None);
    }

    #[test]
    fn undo_takes_back_runs_and_redo_puts_them_back_until_a_new_edit() {
        let mut f = FieldText::new(20);
        for c in ["a", "b", "c"] {
            f.key(c, Some(c), false);
        }
        f.key("backspace", None, false);
        f.key("backspace", None, false);
        f.paste("xy");
        assert_eq!(f.text(), "axy");
        assert!(f.undo());
        assert_eq!(f.text(), "a", "the paste");
        assert!(f.undo());
        assert_eq!(f.text(), "abc", "the run of Backspaces");
        assert!(f.undo());
        assert_eq!(f.text(), "", "the run of typed characters");
        assert!(!f.undo());
        assert!(f.redo());
        assert!(f.redo());
        assert_eq!(f.text(), "a");
        f.key("z", Some("z"), false);
        assert!(!f.redo(), "a new edit ends the redo");
        assert_eq!(f.text(), "az");
        f.set("caller's");
        assert!(!f.undo(), "the caller's write is not the person's edit");
    }

    #[test]
    fn undo_keeps_the_last_edits_within_its_depth() {
        let mut f = FieldText::new(UNDO_DEPTH * 2);
        for _ in 0..UNDO_DEPTH + 10 {
            f.paste("p");
        }
        let mut back = 0;
        while f.undo() {
            back += 1;
        }
        assert_eq!(back, UNDO_DEPTH);
        assert_eq!(f.text().len(), 10, "the oldest edits are forgotten");
    }

    #[test]
    fn a_secret_field_shows_dots_never_copies_or_cuts_and_hides_from_debug() {
        let mut f = FieldText::secret(32);
        assert!(f.is_secret());
        assert!(f.paste("hunter2\n"));
        assert_eq!(f.text(), "hunter2", "the caller reads the text");
        assert_eq!(f.shown(), "\u{2022}".repeat(7));
        assert!(f.select_all());
        assert_eq!(f.copy(), None);
        assert_eq!(f.cut(), None);
        assert_eq!(f.text(), "hunter2", "a refused cut keeps the text");
        let printed = format!("{f:?}");
        assert!(!printed.contains("hunter"), "{printed}");
        assert!(printed.contains("7 characters hidden"), "{printed}");
        assert!(
            format!("{:?}", FieldText::new(8)).contains("text: \"\""),
            "a plain field prints its text"
        );
    }
}

//! The OS's text input for a panel in the scene. The OS keyboard and its IME belong to the host's window (the panel's
//! window never reaches the screen), so composition (Japanese input's marked text, then its commit), dictation and
//! the character viewer reach the host's input handler, never the panel's. While the panel holds the keyboard the host
//! registers [`PanelIme`] as its own window's input handler (`Window::handle_input` from a canvas it paints, with a
//! focus handle of its own focused); each call is handed to the panel window's focused text input with that window at
//! hand (gpui-fast's `Window::with_input_handler`), and a call that changes the text draws the panel's frame for the
//! scene at once. So the composition shows in place, underlined, inside the panel on the mesh.

use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

use gpui::{App, Bounds, ClipboardItem, InputHandler, Pixels, Point, UTF16Selection, Window};

use super::PanelHost;

/// The host window's input handler that hands the OS's text input to the panel's focused text input (see the module
/// doc). Main thread only. With no text input focused in the panel, every call is a no-op.
pub struct PanelIme {
    host: Rc<PanelHost>,
}

impl PanelIme {
    pub fn new(host: Rc<PanelHost>) -> PanelIme {
        PanelIme { host }
    }

    /// Runs `f` on the panel's focused text input with the panel's window; `None` when there is none, or the window
    /// is gone. `draw`: the call changed the text, so the panel's frame goes to the scene now.
    fn with<R>(
        &self,
        cx: &mut App,
        draw: bool,
        f: impl FnOnce(&mut dyn InputHandler, &mut Window, &mut App) -> R,
    ) -> Option<R> {
        self.host
            .window()
            .update(cx, |_, window, cx| {
                let start = Instant::now();
                let out = window.with_input_handler(cx, f);
                if draw && out.is_some() {
                    // a failed read-back leaves the scene's last frame; the next change draws again
                    let _ = self
                        .host
                        .frame(window, cx, start.elapsed().as_nanos() as u64);
                }
                out
            })
            .ok()
            .flatten()
    }
}

impl InputHandler for PanelIme {
    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection> {
        self.with(cx, false, |h, w, cx| {
            h.selected_text_range(ignore_disabled_input, w, cx)
        })
        .flatten()
    }

    fn marked_text_range(&mut self, _: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        self.with(cx, false, |h, w, cx| h.marked_text_range(w, cx))
            .flatten()
    }

    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<String> {
        self.with(cx, false, |h, w, cx| {
            h.text_for_range(range_utf16, adjusted_range, w, cx)
        })
        .flatten()
    }

    fn replace_text_in_range(
        &mut self,
        replacement_range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut App,
    ) {
        self.with(cx, true, |h, w, cx| {
            h.replace_text_in_range(replacement_range, text, w, cx)
        });
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut App,
    ) {
        self.with(cx, true, |h, w, cx| {
            h.replace_and_mark_text_in_range(range_utf16, new_text, new_selected_range, w, cx)
        });
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut App) {
        self.with(cx, true, |h, w, cx| h.unmark_text(w, cx));
    }

    fn paste(&mut self, item: ClipboardItem, _: &mut Window, cx: &mut App) {
        self.with(cx, true, |h, w, cx| h.paste(item, w, cx));
    }

    /// The panel's points are not the host's: the IME's candidate window is placed by the OS's default (the
    /// panel-to-canvas projection is the scene's; a later slice maps it).
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<Bounds<Pixels>> {
        None
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<usize> {
        None
    }
}

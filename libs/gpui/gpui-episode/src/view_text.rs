//! The episode view as the window's text input while a face holds the keyboard. The value lives in the face (on the
//! stage's thread), so the view knows only the composition in progress: the input method reads that as the text, its
//! caret at the end. Its candidate window opens at the face's caret on the board in the world
//! ([`EpisodeView::face_caret_bounds`]), or at the view's bounds while the stage has told no caret yet. Inside a
//! composition the input method asks about a range of the marked text (the clause it is converting): the view answers
//! with that range's characters' boxes on the board ([`EpisodeView::face_range_bounds`]), so the candidate window
//! follows the clause; on a click inside the marked text it asks which character is under the pointer
//! ([`EpisodeView::face_index_for_point`]) and moves its selection to that clause. Both answer only from a run the
//! stage measured for the composition the view holds ([`crate::FaceRun`]).

use std::ops::Range;

use gpui::{
    point, px, size, Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window,
};

use super::face::BoardText;
use super::{Backdrop, EpisodeView};
use crate::{EpisodeHooks, FaceCaret, FaceRun};

impl<H: EpisodeHooks + 'static> EpisodeView<H> {
    /// Where the live stage's canvas is drawn in the window, window points `[x, y, width, height]`; `None` without a
    /// live surface (a film draws the canvas over the whole view).
    pub(super) fn canvas_points(&self) -> Option<[f32; 4]> {
        match &self.backdrop {
            Backdrop::Live(surface) => surface.element_bounds().map(|(element, _)| element),
            _ => None,
        }
    }

    /// The stage's canvas in window points: the live surface's own place when the view has one, else `canvas` (a
    /// film draws the canvas over the whole view).
    pub(super) fn canvas_or(&self, canvas: Bounds<Pixels>) -> [f32; 4] {
        self.canvas_points().unwrap_or([
            f32::from(canvas.origin.x),
            f32::from(canvas.origin.y),
            f32::from(canvas.size.width),
            f32::from(canvas.size.height),
        ])
    }

    /// Where the face's composed run is on the stage's canvas now, one box per character of the composition (the
    /// stage's thread measured it), and which composition it measures: the input method's range answers come from it
    /// while it is the view's own composition's.
    pub fn face_run(&mut self, run: FaceRun) {
        if let Some(face) = self.face.as_mut() {
            face.run = run;
        }
    }

    /// The input method's `range` (UTF-16 units of the marked text) in window points, the stage's canvas drawn at
    /// `canvas`: the box round that range's characters on the board, or for an empty range a caret-wide box at its
    /// place. `None` without a composition, or while the stage has not measured this composition (the run it last
    /// told is of an earlier text, [`crate::FaceRun::generation`]): the caret answers then
    /// ([`EpisodeView::face_caret_bounds`]).
    pub fn face_range_bounds(
        &self,
        range: Range<usize>,
        canvas: Bounds<Pixels>,
    ) -> Option<Bounds<Pixels>> {
        let face = self.face.as_ref().filter(|f| f.holds_keys)?;
        let text = face.composing.as_deref()?;
        let rect = range_rect(face.run_now()?, text, range)?;
        let [x, y, w, h] = rect.window_rect(self.canvas_or(canvas));
        Some(Bounds {
            origin: point(px(x), px(y)),
            size: size(px(w.max(1.0)), px(h.max(1.0))),
        })
    }

    /// The UTF-16 index in the marked text of the composed character whose box on the board holds window point `at`,
    /// the stage's canvas drawn at `canvas`: what an input method asks on a click inside the marked text (AppKit's
    /// `characterIndexForPoint:`) to move its selection to the clause under the pointer. `None` off the run's boxes,
    /// without a composition, or before the stage has measured this composition.
    pub fn face_index_for_point(&self, at: Point<Pixels>, canvas: Bounds<Pixels>) -> Option<usize> {
        let face = self.face.as_ref().filter(|f| f.holds_keys)?;
        let text = face.composing.as_deref()?;
        run_index(
            face.run_now()?,
            text,
            [f32::from(at.x), f32::from(at.y)],
            self.canvas_or(canvas),
        )
    }
}

/// The UTF-16 index in `text` of the character whose box in `run` (one per character of `text`) holds window point
/// `at`, the canvas drawn at `canvas` (window points); a zero-wide box holds nothing. `None` when no box holds it or
/// the run is not `text`'s.
fn run_index(run: &[FaceCaret], text: &str, at: [f32; 2], canvas: [f32; 4]) -> Option<usize> {
    if run.len() != text.chars().count() {
        return None;
    }
    let i = run.iter().position(|b| {
        let [x, y, w, h] = b.window_rect(canvas);
        w > 0.0 && (x..x + w).contains(&at[0]) && (y..=y + h).contains(&at[1])
    })?;
    Some(text.chars().take(i).map(char::len_utf16).sum())
}

/// Characters in `text` before UTF-16 offset `at` (clamped to its end).
fn utf16_to_char(text: &str, at: usize) -> usize {
    let mut units = 0;
    for (i, c) in text.chars().enumerate() {
        if units >= at {
            return i;
        }
        units += c.len_utf16();
    }
    text.chars().count()
}

/// The canvas box of `range` (UTF-16 units of `text`) over `run`, one box per character of `text`: the box round the
/// range's characters, or a zero-wide box at an empty range's place (the left of the character after it, the right
/// of the last at the end). `None` when the run is not `text`'s (another count of characters).
fn range_rect(run: &[FaceCaret], text: &str, range: Range<usize>) -> Option<FaceCaret> {
    let n = text.chars().count();
    if run.len() != n || n == 0 {
        return None;
    }
    let start = utf16_to_char(text, range.start).min(n);
    let end = utf16_to_char(text, range.end).clamp(start, n);
    if start == end {
        let (edge, at) = if start < n {
            (run[start].rect[0], run[start])
        } else {
            (run[n - 1].rect[0] + run[n - 1].rect[2], run[n - 1])
        };
        return Some(FaceCaret {
            rect: [edge, at.rect[1], 0.0, at.rect[3]],
            canvas: at.canvas,
        });
    }
    let boxes = &run[start..end];
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for b in boxes {
        let [x, y, w, h] = b.rect;
        lo = [lo[0].min(x), lo[1].min(y)];
        hi = [hi[0].max(x + w), hi[1].max(y + h)];
    }
    Some(FaceCaret {
        rect: [lo[0], lo[1], hi[0] - lo[0], hi[1] - lo[1]],
        canvas: boxes[0].canvas,
    })
}

/// UTF-16 length of `text` (GPUI's text input counts in UTF-16 units).
fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Byte offset of UTF-16 offset `at` in `text` (clamped to its end).
fn utf16_to_byte(text: &str, at: usize) -> usize {
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        if units >= at {
            return byte;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// The view as the window's text input while a face holds the keyboard.
impl<H: EpisodeHooks + 'static> EntityInputHandler for EpisodeView<H> {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.face_composing().unwrap_or_default();
        let (start, end) = (
            utf16_to_byte(text, range.start),
            utf16_to_byte(text, range.end),
        );
        *adjusted_range = Some(utf16_len(&text[..start])..utf16_len(&text[..end]));
        Some(text[start..end].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = utf16_len(self.face_composing().unwrap_or_default());
        Some(UTF16Selection {
            range: end..end,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.face_composing().map(|text| 0..utf16_len(text))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        // the input method keeps the composition as typed: it becomes the value
        if let Some(text) = self.face_composing().map(str::to_string) {
            self.type_text(BoardText::Commit(text), cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.type_text(BoardText::Commit(text.to_string()), cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cursor = new_selected_range.map(|r| {
            (
                utf16_to_byte(new_text, r.start),
                utf16_to_byte(new_text, r.end),
            )
        });
        self.type_text(
            BoardText::Compose {
                text: new_text.to_string(),
                cursor,
            },
            cx,
        );
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        // the asked range of the composed run on the board in the world; else the caret there; the view's bounds
        // until the stage has told one
        Some(
            self.face_range_bounds(range, element_bounds)
                .or_else(|| self.face_caret_bounds(element_bounds))
                .unwrap_or(element_bounds),
        )
    }

    fn character_index_for_point(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        // no element bounds come with this call: a film's canvas fills the window
        let whole = Bounds {
            origin: point(px(0.0), px(0.0)),
            size: window.viewport_size(),
        };
        self.face_index_for_point(at, whole)
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.face_holds_keys()
    }
}

#[cfg(test)]
mod tests {
    use super::{range_rect, run_index, utf16_to_char};
    use crate::FaceCaret;

    fn boxed(x: f64, w: f64) -> FaceCaret {
        FaceCaret {
            rect: [x, 100.0, w, 20.0],
            canvas: [960.0, 600.0],
        }
    }

    #[test]
    fn a_range_of_the_marked_text_answers_its_characters_boxes() {
        // 狐が好き: four characters, one UTF-16 unit each, 18 px apart
        let run: Vec<FaceCaret> = (0..4)
            .map(|i| boxed(200.0 + 18.0 * f64::from(i), 17.0))
            .collect();
        let text = "狐が好き";
        let first = range_rect(&run, text, 0..2).unwrap();
        let second = range_rect(&run, text, 2..4).unwrap();
        assert_eq!(first.rect, [200.0, 100.0, 35.0, 20.0]);
        assert_eq!(second.rect, [236.0, 100.0, 35.0, 20.0]);
        assert_eq!(
            range_rect(&run, text, 0..4).unwrap().rect,
            [200.0, 100.0, 71.0, 20.0]
        );
        // an empty range is a caret at its place; past the end, at the last character's right
        assert_eq!(
            range_rect(&run, text, 2..2).unwrap().rect,
            [236.0, 100.0, 0.0, 20.0]
        );
        assert_eq!(
            range_rect(&run, text, 4..4).unwrap().rect,
            [271.0, 100.0, 0.0, 20.0]
        );
        assert_eq!(
            range_rect(&run, text, 9..12).unwrap().rect[0],
            271.0,
            "clamped to the end"
        );
        // a run of another composition answers nothing (the caret does)
        assert_eq!(range_rect(&run, "きつね", 0..1), None);
        assert_eq!(range_rect(&[], "", 0..0), None);
    }

    #[test]
    fn a_point_on_the_run_answers_the_utf16_index_of_the_character_under_it() {
        // the canvas drawn at twice its pixels, 100 points in: a box at canvas x 10 is at window x 120
        let canvas = [100.0, 50.0, 1920.0, 1200.0];
        let run: Vec<FaceCaret> = (0..3)
            .map(|i| boxed(10.0 + 10.0 * f64::from(i), 9.0))
            .collect();
        // a🦊b: 🦊 is two UTF-16 units, so b is index 3
        let y = 50.0 + 2.0 * 110.0;
        assert_eq!(run_index(&run, "a🦊b", [121.0, y], canvas), Some(0));
        assert_eq!(run_index(&run, "a🦊b", [145.0, y], canvas), Some(1));
        assert_eq!(run_index(&run, "a🦊b", [165.0, y], canvas), Some(3));
        // the gap between two boxes, before the first, past the last, above the line: none
        assert_eq!(run_index(&run, "a🦊b", [139.0, y], canvas), None);
        assert_eq!(run_index(&run, "a🦊b", [110.0, y], canvas), None);
        assert_eq!(run_index(&run, "a🦊b", [180.0, y], canvas), None);
        assert_eq!(run_index(&run, "a🦊b", [121.0, 50.0], canvas), None);
        // a zero-wide box holds nothing; a run of another composition answers nothing
        assert_eq!(
            run_index(&[boxed(10.0, 0.0)], "a", [120.0, y], canvas),
            None
        );
        assert_eq!(run_index(&run, "ab", [121.0, y], canvas), None);
    }

    #[test]
    fn utf16_offsets_count_characters_beyond_the_basic_plane_as_two() {
        // 🦊 is two UTF-16 units and one character
        assert_eq!(utf16_to_char("a🦊b", 1), 1);
        assert_eq!(utf16_to_char("a🦊b", 3), 2);
        assert_eq!(utf16_to_char("a🦊b", 9), 3);
        let run: Vec<FaceCaret> = (0..3).map(|i| boxed(10.0 * f64::from(i), 9.0)).collect();
        assert_eq!(range_rect(&run, "a🦊b", 1..3).unwrap().rect[0], 10.0);
        assert_eq!(range_rect(&run, "a🦊b", 3..4).unwrap().rect[0], 20.0);
    }
}

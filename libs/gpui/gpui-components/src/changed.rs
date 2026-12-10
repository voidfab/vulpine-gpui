//! changed: the glow on something that just changed, and the rows that lead with an age. Lifted unchanged from the
//! Admin's `components::glow` and `components::timed_list` (first drawn on its Home page's cameras).
//!
//! - [`GlowMemory`]: per subject, the newest event a window has seen and when it first saw it. A newer event glows
//!   from the poll that brought it; an event the window meets on its first look glows only for what is left of
//!   [`GLOW_MS`] since the event itself, so opening a window does not light everything. The glow steps with the poll:
//!   no animation frames are asked for.
//! - [`ClockedGlow`]: the same glow on the window's motion clock, for a read that may not change again for hours (the
//!   page asks a frame while it fades and none after).
//! - [`strength`] and [`shadow`]: the glow's fade (full, then linear to nothing at [`GLOW_MS`]) and its look, a fox
//!   shadow whose spread and opacity fall with it, so a layout never moves when it lights or goes out.
//! - [`glowing`]: the glow on any element at a strength, nothing at 0 (the L9): a picture, a bar, a frame; the one call
//!   every glow is drawn by, the kit's own rows included.
//! - [`glowing_on`]: the same glow on an element with no ground of its own (a dashed "loading…" box): GPUI paints a
//!   shadow under the whole box, so lit it is filled with the ground it sits on and the glow shows only around it.
//! - [`timed_list`] and [`timed_list_lit`]: rows that lead with an age ("6m ago"), then the row's parts each in its
//!   ink, then a reading in the mono face; one row may carry the glow on its first words.
//! - [`LitRow`]: one timed line on its own: its words in a row at the small size in the order given, one of them its
//!   age, which glows while the line is new; elements beside them (a pill); a reading in the mono face at its end. The
//!   caller names it for a screen reader and gives every word.
//!
//! Not [`crate::live_list`]'s wash: that is a fill in four kinds over about a second, keyed by the host's store; this is
//! one colour, a shadow around the box, over eight seconds.

use std::collections::HashMap;

use gpui::{
    div, point, px, AnyElement, BoxShadow, IntoElement, ParentElement, Rgba, Role, SharedString,
    Styled,
};

use crate::a11y::labeled;
use crate::theme::{self, ink, rgb, Tone};

/// How long a glow lasts after the window first sees the event.
pub const GLOW_MS: u64 = 8_000;

/// The house fox (`#ff7a3d`, the fox token file's accent), drawn as itself under every token file.
pub const FOX: u32 = 0xff7a3d;

/// Per subject, the newest event the window has seen and when it first saw it.
#[derive(Debug, Default)]
pub struct GlowMemory {
    seen: HashMap<String, (u64, u64)>,
}

impl GlowMemory {
    /// How strongly `subject` glows now, 0 to 100 (0: not at all).
    pub fn observe(&mut self, subject: &str, event_at: Option<u64>, now_ms: u64) -> u8 {
        let Some(event_at) = event_at else {
            return 0;
        };
        let seen_at = match self.seen.get(subject) {
            Some(&(known, seen_at)) if event_at <= known => seen_at,
            // A newer event than the window knew: it glows from this poll.
            Some(_) => now_ms,
            // The window's first look: what is left since the event itself.
            None => event_at,
        };
        self.seen.insert(subject.to_string(), (event_at, seen_at));
        strength(now_ms.saturating_sub(seen_at))
    }
}

/// The glow `elapsed` ms after it started: full, then fading to nothing at [`GLOW_MS`].
pub fn strength(elapsed: u64) -> u8 {
    if elapsed >= GLOW_MS {
        return 0;
    }
    (100 - elapsed * 100 / GLOW_MS).clamp(1, 100) as u8
}

/// The glow at `strength` (1 to 100) as a shadow: the house fox, its spread and opacity falling with it.
pub fn shadow(strength: u8) -> BoxShadow {
    let k = f32::from(strength.min(100)) / 100.0;
    BoxShadow {
        color: Rgba {
            a: 0.85 * k,
            ..gpui::rgb(FOX)
        }
        .into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(4.0 + 10.0 * k),
        spread_radius: px(1.0 + 2.0 * k),
        inset: false,
    }
}

/// `el` with the glow at `strength` (0 to 100) around its box, a [`shadow`]; at 0 `el` as it was. A shadow only, so a
/// layout never moves as it lights or goes out; the caller fades it ([`GlowMemory`] with a poll, [`ClockedGlow`] on the
/// motion clock) and keeps the element's own corners.
pub fn glowing<E: Styled>(el: E, strength: u8) -> E {
    if strength == 0 {
        el
    } else {
        el.shadow(vec![shadow(strength)])
    }
}

/// [`glowing`] for an element with no ground of its own (an outline, a dashed placeholder, a picture still loading):
/// GPUI paints a shadow under the whole box, so the glow alone would fill it fox. While it glows the box is filled with
/// `ground`, the colour it sits on, made opaque (a see-through fill would let the shadow under it show through), and the
/// glow shows only around it; at 0 `el` as it was, no fill added.
pub fn glowing_on<E: Styled>(el: E, strength: u8, ground: Rgba) -> E {
    if strength == 0 {
        el
    } else {
        glowing(el.bg(Rgba { a: 1.0, ..ground }), strength)
    }
}

/// The glow on the window's motion clock (the Admin's `Lit`, the Glyph still, lifted when the Speech text page's newest
/// line became its second user): lit on the poll that brings a change newer than the window has seen (or on the first
/// look at one made under [`GLOW_MS`] ago), fading over its length with a frame asked while it fades (the page calls
/// `request_animation_frame` while [`ClockedGlow::observe`] says more than 0) and none after; the page asks no glow
/// while motion is reduced. [`GlowMemory`]'s glow steps with the poll and fades with the next answers; a read that may
/// not change again for hours has nothing else to redraw the page and let it fade.
#[derive(Debug, Default)]
pub struct ClockedGlow {
    /// The newest change the window has seen, and when it lit (seconds on the motion clock).
    seen: Option<(u64, Option<f64>)>,
}

impl ClockedGlow {
    /// How strongly the glow shows now, 0 to 100. `changed_at` is the record's last change and `poll_ms` the poll's
    /// clock (both ms since the epoch); `now` the motion clock (seconds).
    pub fn observe(&mut self, changed_at: Option<u64>, poll_ms: u64, now: f64) -> u8 {
        let Some(changed_at) = changed_at else {
            return 0;
        };
        let lit_at = match self.seen {
            Some((known, lit_at)) if changed_at <= known => lit_at,
            // A newer change than the window knew lights from this poll, unless the window meets it late (a hidden
            // page, reduced motion): one older than the glow does not light.
            Some(_) => {
                let age = poll_ms.saturating_sub(changed_at);
                (age < GLOW_MS).then_some(now)
            }
            // The first look: a change younger than the glow lights for what is left of it.
            None => {
                let age = poll_ms.saturating_sub(changed_at);
                (age < GLOW_MS).then(|| now - age as f64 / 1_000.0)
            }
        };
        self.seen = Some((changed_at, lit_at));
        lit_at.map_or(0, |at| strength(((now - at).max(0.0) * 1_000.0) as u64))
    }
}

/// A row's parts: its words and their ink.
pub type Parts = Vec<(String, Tone)>;

/// The list: one row an (age, parts, reading). An empty part and an empty reading are not drawn. A `Role::List` named
/// by the caller, each row a `Role::ListItem` named by its parts with its age as the description.
pub fn timed_list(
    id: &'static str,
    name: &str,
    rows: Vec<(String, Parts, Option<String>)>,
) -> AnyElement {
    timed_list_lit(id, name, rows, None)
}

/// [`timed_list`] with one row lit: `lit` is the row and how strongly it glows (1 to 100, [`shadow`]). The glow is a
/// shadow on the row's first words, so no row moves when it lights or goes out.
pub fn timed_list_lit(
    id: &'static str,
    name: &str,
    rows: Vec<(String, Parts, Option<String>)>,
    lit: Option<(usize, u8)>,
) -> AnyElement {
    let mut list = labeled(id, Role::List, name.to_string())
        .description(format!("{} rows", rows.len()))
        .flex()
        .flex_col();
    for (i, (age, parts, reading)) in rows.into_iter().enumerate() {
        let said = said(&parts);
        let mut row = labeled((id, i), Role::ListItem, said)
            .description(age.clone())
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap(px(12.0))
            .px(px(16.0))
            .py(px(6.0))
            .border_t_1()
            .border_color(rgb(theme::SLATE_800))
            .text_size(px(theme::SIZE_BODY))
            .child(
                div()
                    .w(px(64.0))
                    .flex_none()
                    .text_size(px(theme::SIZE_SMALL))
                    .text_color(ink(Tone::Muted))
                    .child(age),
            );
        let glow = lit.filter(|(at, strength)| *at == i && *strength > 0);
        for (n, (text, tone)) in parts.into_iter().filter(|(w, _)| !w.is_empty()).enumerate() {
            let mut part = div().min_w_0().text_color(ink(tone)).child(text);
            if let (0, Some((_, strength))) = (n, glow) {
                part = glowing(part.rounded(px(4.0)), strength);
            }
            row = row.child(part);
        }
        if let Some(reading) = reading.filter(|r| !r.is_empty()) {
            row = row.child(
                div()
                    .text_size(px(theme::SIZE_SMALL))
                    .text_color(ink(Tone::Muted))
                    .font_family(theme::MONO)
                    .child(reading),
            );
        }
        list = list.child(row);
    }
    list.into_any_element()
}

/// One piece of a [`LitRow`], in the order the caller gave it.
enum Piece {
    /// When it happened, in the muted ink; the piece that glows.
    Age(SharedString),
    Words(SharedString, Tone),
    Element(AnyElement),
}

/// One timed line (the L9): its pieces in a row at the small size, wrapping, in the order given (its age, words each in
/// a tone's ink, elements such as a pill), then a reading in the mono face at the line's end. Lit, its age glows
/// ([`glowing`] on the age's box, which is there at any strength, so the line never moves as it lights or goes out). No
/// role of its own: the caller's list item names it. Library-shaped: every word from the caller.
pub struct LitRow {
    pieces: Vec<Piece>,
    reading: Option<SharedString>,
    glow: u8,
    gap: f32,
}

impl Default for LitRow {
    fn default() -> LitRow {
        LitRow::new()
    }
}

impl LitRow {
    /// An empty line, its pieces [`theme::space::M`] apart.
    pub fn new() -> LitRow {
        LitRow {
            pieces: Vec::new(),
            reading: None,
            glow: 0,
            gap: theme::space::M,
        }
    }

    /// The line's age ("6m ago"), in the muted ink, here in its order; the piece the glow lights.
    pub fn age(mut self, words: impl Into<SharedString>) -> LitRow {
        self.pieces.push(Piece::Age(words.into()));
        self
    }

    /// Words in `tone`'s ink.
    pub fn words(mut self, words: impl Into<SharedString>, tone: Tone) -> LitRow {
        self.pieces.push(Piece::Words(words.into(), tone));
        self
    }

    /// An element as it is (a pill, a chip).
    pub fn child(mut self, element: impl IntoElement) -> LitRow {
        self.pieces.push(Piece::Element(element.into_any_element()));
        self
    }

    /// A tool's or the gateway's own word for the line, in the mono face and the muted ink at the line's end.
    pub fn reading(mut self, words: impl Into<SharedString>) -> LitRow {
        self.reading = Some(words.into());
        self
    }

    /// How strongly the age glows now, 0 to 100 (the caller fades it).
    pub fn lit(mut self, strength: u8) -> LitRow {
        self.glow = strength.min(100);
        self
    }

    /// The room between pieces, in points.
    pub fn gap(mut self, points: f32) -> LitRow {
        self.gap = points;
        self
    }

    /// The line's words in its order, the reading last, joined (what a caller may name it by).
    pub fn says(&self) -> String {
        let words = self.pieces.iter().filter_map(|p| match p {
            Piece::Age(w) | Piece::Words(w, _) => Some(w.as_ref()),
            Piece::Element(_) => None,
        });
        words
            .chain(self.reading.as_deref())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" \u{b7} ")
    }
}

impl IntoElement for LitRow {
    type Element = AnyElement;

    fn into_element(self) -> AnyElement {
        let mut line = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(self.gap))
            .text_size(px(theme::SIZE_SMALL));
        for piece in self.pieces {
            line = match piece {
                Piece::Age(words) => line.child(glowing(
                    div()
                        .rounded(px(4.0))
                        .text_color(ink(Tone::Muted))
                        .child(words),
                    self.glow,
                )),
                Piece::Words(words, tone) => line.child(div().text_color(ink(tone)).child(words)),
                Piece::Element(element) => line.child(element),
            };
        }
        if let Some(reading) = self.reading {
            line = line.child(
                div()
                    .ml_auto()
                    .font_family(theme::MONO)
                    .text_color(ink(Tone::Muted))
                    .child(reading),
            );
        }
        line.into_any_element()
    }
}

/// A row's name: its parts that have words, joined.
pub fn said(parts: &[(String, Tone)]) -> String {
    parts
        .iter()
        .map(|(w, _)| w.as_str())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" \u{b7} ")
}

#[cfg(test)]
#[path = "changed_tests.rs"]
mod tests;

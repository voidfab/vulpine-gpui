//! Dot columns, a tally by kind. Columns side by side (an hour each, say), each a stack of round dots from the bottom:
//! one dot for about [`Tally::per_dot`] of the column's count, the dots in their kind's color in the kinds' order (the
//! first kind at the bottom), the column's other rows as dim empty dots. A column with no record (`None`) draws no dot
//! at all, so "nothing was kept" never reads as "nothing happened".
//!
//! - **Pure.** [`Tally::stacks`] is what each column shows ([`stack`]: the dots split among the kinds by largest
//!   remainder, a kind with any count keeping at least one dot while the column has room); [`nice_per_dot`] picks a
//!   unit a reader can say ("each dot is about 4"); [`Tally::dot`] places a dot; [`lens_gain`] and [`grown`] are the two
//!   motions' shapes. A test checks every number without a window.
//! - **Grow.** [`Tally::grown_from`] draws a change part way: dots new since the stacks it names grow in (a small
//!   overshoot), left to right across the columns that changed and bottom up within each, and dots that left shrink
//!   away first. [`tally`] keeps the stacks it last showed in the window and plays a change over [`RUN_SECS`] on the
//!   kit's motion clock (`vulpine_gpui_components::presence::motion_secs`, a step clock: a stall costs the grow-in one
//!   50 ms step), so a gate's held clock steps it; the first draw grows every dot in. Reduce Motion (macOS's, or a gate's land-at-once) lands it at once. The window is asked for frames only while a
//!   change is under way: 0 at rest.
//! - **Lens.** [`Tally::lens`] swells the dots near the pointer (up to [`LENS_GAIN`] more, reaching [`LENS_PITCHES`]
//!   pitches), in place: no dot moves and no two swollen neighbours touch. [`tally`] follows the pointer over its box and
//!   redraws only on a move; leaving the box puts the lens away.
//! - **Looks.** Flat dots, repainted in every look ([`fx::relook`]); ASCII as a glyph per dot, each kind its own glyph
//!   ([`GLYPHS`]) in its own ink and each column at the middle of its share of the box. The top dot of the last column
//!   that has one may carry a soft light ([`Tally::lit_last_column`], Flat only): a mark for the newest slot, not for
//!   any one event, since that dot is whichever kind stacks last. The lens shows only where it swells a dot
//!   ([`lens_shows`]); elsewhere [`tally`] does not follow the pointer at all.
//! - **Motion needs `presence`.** The grow-in runs on `vulpine_gpui_components::presence`'s clock, which this crate's
//!   `tally` feature turns on; without it every change lands at once (as under Reduce Motion).
//!
//! Library-shaped: counts and colors in, nothing about what a kind means, no words of its own; the caller names the
//! chart, says its point and draws its legend.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    div, App, Bounds, ElementId, InteractiveElement, IntoElement, MouseMoveEvent, ParentElement,
    Pixels, Rgba, SharedString, StatefulInteractiveElement, Styled, Window,
};

use super::fx::{self, glow};
use super::{chart, Chart};
use vulpine_gpui_components::look::{self, Figure};
use vulpine_gpui_components::presence;
use vulpine_gpui_looks::paint::PaintMode;

/// A column as it shows: each dot's kind (an index into [`Tally::kinds`]), bottom up; `None`, a column with no record.
pub type Stack = Option<Vec<u8>>;

/// The units a dot may stand for, smallest first ([`nice_per_dot`] takes the first that fits).
pub const UNITS: [f32; 12] = [
    1.0, 2.0, 4.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 250.0, 500.0,
];
/// A dot's radius as a share of the smaller pitch (a filled dot; an empty one is [`EMPTY_SCALE`] of it).
pub const DOT: f32 = 0.3;
/// An empty dot's size beside a filled one.
pub const EMPTY_SCALE: f32 = 0.78;
/// How much bigger the dot under the pointer draws (0.5: half again). Two swollen neighbours never touch:
/// (1 + gain) x [`DOT`] is under half a pitch.
pub const LENS_GAIN: f32 = 0.5;
/// How far the lens reaches, in the smaller pitch.
pub const LENS_PITCHES: f32 = 4.0;
/// How long a change takes to grow in, in seconds.
pub const RUN_SECS: f64 = 1.1;
/// ASCII's glyph for each kind in turn (a fifth kind takes the first again, in its own ink), and an empty dot's.
pub const GLYPHS: [char; 4] = ['o', '+', 'x', '#'];
pub const EMPTY_GLYPH: char = '.';
/// Of a run: the share over which the changed columns start (left to right), the share over which a column's rows
/// start (bottom up), and the share one dot takes to grow. Together, the whole run.
pub const ACROSS: f32 = 0.55;
pub const UP: f32 = 0.15;
pub const POP: f32 = 0.3;

/// Columns of counts by kind, as stacks of dots.
#[derive(Clone, Debug, PartialEq)]
pub struct Tally {
    /// Each column's count of each kind, in [`Tally::kinds`] order; `None` for a column with no record.
    pub columns: Vec<Option<Vec<f32>>>,
    /// Each kind's color, the first drawn at the bottom of a column.
    pub kinds: Vec<Rgba>,
    /// An empty dot's color.
    pub empty: Rgba,
    /// Dots in a column (at least 1).
    pub rows: usize,
    /// What one dot stands for (above 0).
    pub per_dot: f32,
    /// A change drawn part way: the stacks before it and how far it has grown (0..1).
    pub from: Option<(Vec<Stack>, f32)>,
    /// The pointer, in px from the box's top-left.
    pub pointer: Option<(f32, f32)>,
    /// The last column's top dot carries a soft light (Flat): see [`Tally::lit_last_column`].
    pub lit_last: bool,
}

/// The smallest of [`UNITS`] for which `most` (the busiest column's count) fills at most `rows` dots; the largest
/// unit when none does, 1 for nothing.
pub fn nice_per_dot(most: f32, rows: usize) -> f32 {
    let rows = rows.max(1) as f32;
    if !(most.is_finite() && most > 0.0) {
        return 1.0;
    }
    UNITS
        .into_iter()
        .find(|u| (most / u).round() <= rows)
        .unwrap_or(UNITS[UNITS.len() - 1])
}

/// One column's dots: about `total / per_dot` of them (at least one for any count, at most `rows`), split among the
/// kinds by their share (largest remainder; a tie goes to the earlier kind), each kind with a count keeping at least
/// one dot while there is a dot for every such kind. Bottom up, in the kinds' order.
pub fn stack(counts: &[f32], per_dot: f32, rows: usize) -> Vec<u8> {
    let counts: Vec<f32> = counts
        .iter()
        .map(|c| if c.is_finite() { c.max(0.0) } else { 0.0 })
        .collect();
    let total: f32 = counts.iter().sum();
    if total <= 0.0 || rows == 0 {
        return Vec::new();
    }
    let unit = if per_dot.is_finite() && per_dot > 0.0 {
        per_dot
    } else {
        1.0
    };
    let n = ((total / unit).round() as usize).clamp(1, rows);
    let exact: Vec<f32> = counts.iter().map(|c| c / total * n as f32).collect();
    let mut given: Vec<usize> = exact.iter().map(|e| e.floor() as usize).collect();
    let mut left = n.saturating_sub(given.iter().sum::<usize>());
    let mut order: Vec<usize> = (0..counts.len()).filter(|&k| counts[k] > 0.0).collect();
    order.sort_by(|&a, &b| {
        let (ra, rb) = (exact[a] - exact[a].floor(), exact[b] - exact[b].floor());
        rb.total_cmp(&ra).then(a.cmp(&b))
    });
    for &k in order.iter().cycle() {
        if left == 0 {
            break;
        }
        given[k] += 1;
        left -= 1;
    }
    // A kind with a count and no dot takes one from the kind with the most (while that one keeps one).
    if n >= order.len() {
        for k in 0..counts.len() {
            if counts[k] > 0.0 && given[k] == 0 {
                let richest = (0..given.len())
                    .max_by(|&a, &b| given[a].cmp(&given[b]).then(b.cmp(&a)))
                    .unwrap_or(0);
                if given[richest] > 1 {
                    given[richest] -= 1;
                    given[k] += 1;
                }
            }
        }
    }
    given
        .iter()
        .enumerate()
        .flat_map(|(k, n)| std::iter::repeat_n(k as u8, *n))
        .collect()
}

/// The lens's swell at `d` px from the pointer, reaching `reach` px: [`LENS_GAIN`] under it, falling smoothly to 0 at
/// the reach and beyond.
pub fn lens_gain(d: f32, reach: f32) -> f32 {
    if !(d.is_finite() && reach > 0.0) || d >= reach {
        return 0.0;
    }
    let k = 1.0 - (d / reach).powi(2);
    LENS_GAIN * k * k
}

/// How far a new dot has grown (0 to about 1.1, a small overshoot that settles at 1) at `t` of the run, its column the
/// `rank`th of `ranks` that changed and the dot `row` of `rows`.
pub fn grown(t: f32, rank: usize, ranks: usize, row: usize, rows: usize) -> f32 {
    let across = ACROSS * rank as f32 / ranks.max(1) as f32;
    let up = UP * row as f32 / rows.max(1) as f32;
    let p = ((t - across - up) / POP).clamp(0.0, 1.0);
    if p <= 0.0 {
        return 0.0;
    }
    // Out-back: a pop that settles.
    let (c1, c3) = (1.70158_f32, 2.70158_f32);
    let q = p - 1.0;
    1.0 + c3 * q * q * q + c1 * q * q
}

/// Whether the lens shows in `look`: it swells dots in Flat, Dither and CRT; the dot matrix, pixel and ASCII looks
/// redraw a dot on their own grid at one size, so the pointer would change nothing there.
pub fn lens_shows(look: PaintMode) -> bool {
    matches!(look, PaintMode::Flat | PaintMode::Dither | PaintMode::Crt)
}

/// A run's progress at `now` from `since` (both seconds on one clock), or whole at once (Reduce Motion, a gate's
/// land-at-once, a broken clock).
pub fn progress(now: f64, since: f64, at_once: bool) -> f32 {
    if at_once || !(now - since).is_finite() {
        return 1.0;
    }
    ((now - since) / RUN_SECS).clamp(0.0, 1.0) as f32
}

impl Tally {
    /// `columns` of counts by kind in `kinds`' colors, `rows` dots tall, each dot the [`nice_per_dot`] of the busiest
    /// column; empty dots in `empty`.
    pub fn new(columns: Vec<Option<Vec<f32>>>, kinds: Vec<Rgba>, empty: Rgba, rows: usize) -> Self {
        let most = columns
            .iter()
            .flatten()
            .map(|c| c.iter().filter(|v| v.is_finite()).sum::<f32>())
            .fold(0.0_f32, f32::max);
        let rows = rows.max(1);
        Tally {
            per_dot: nice_per_dot(most, rows),
            columns,
            kinds,
            empty,
            rows,
            from: None,
            pointer: None,
            lit_last: false,
        }
    }

    /// Another unit than [`nice_per_dot`]'s.
    #[must_use]
    pub fn with_unit(mut self, per_dot: f32) -> Self {
        self.per_dot = per_dot;
        self
    }

    /// What each dot stands for (a legend says it: "each dot is about 4").
    pub fn unit(&self) -> f32 {
        self.per_dot
    }

    /// The change from `before` drawn at `t` (0..1) of its run.
    #[must_use]
    pub fn grown_from(mut self, before: Vec<Stack>, t: f32) -> Self {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.from = Some((before, t));
        self
    }

    /// The lens at `pointer` (px in the box), or none.
    #[must_use]
    pub fn lens(mut self, pointer: Option<(f32, f32)>) -> Self {
        self.pointer = pointer;
        self
    }

    /// The top dot of the last column that has one carries a soft light: a mark for the newest slot (the current
    /// hour, say). Not the newest event: that dot is whichever kind stacks last in the column.
    #[must_use]
    pub fn lit_last_column(mut self) -> Self {
        self.lit_last = true;
        self
    }

    /// What each column shows.
    pub fn stacks(&self) -> Vec<Stack> {
        self.columns
            .iter()
            .map(|c| c.as_ref().map(|c| stack(c, self.per_dot, self.rows)))
            .collect()
    }

    /// Every recorded column empty: what [`tally`] grows from on its first draw.
    pub fn bare(&self) -> Vec<Stack> {
        self.columns
            .iter()
            .map(|c| c.as_ref().map(|_| Vec::new()))
            .collect()
    }

    /// The pitches across and up in a `w` x `h` box.
    pub fn pitch(&self, w: f32, h: f32) -> (f32, f32) {
        (
            w / self.columns.len().max(1) as f32,
            h / self.rows.max(1) as f32,
        )
    }

    /// Dot (`col`, `row` from the bottom)'s centre and its full radius in a `w` x `h` box.
    pub fn dot(&self, col: usize, row: usize, w: f32, h: f32) -> (f32, f32, f32) {
        let (across, up) = self.pitch(w, h);
        (
            (col as f32 + 0.5) * across,
            h - (row as f32 + 0.5) * up,
            DOT * across.min(up),
        )
    }

    /// The top dot of the last column that has one (what [`Tally::lit_last_column`] lights).
    pub fn last_column_top(&self) -> Option<(usize, usize)> {
        self.stacks().iter().enumerate().rev().find_map(|(c, s)| {
            s.as_ref()
                .filter(|s| !s.is_empty())
                .map(|s| (c, s.len() - 1))
        })
    }

    /// Every dot as drawn: its column, row, kind (`None`: empty) and scale (its growth or shrink and the lens).
    pub fn drawn(&self, w: f32, h: f32) -> Vec<(usize, usize, Option<u8>, f32)> {
        let now = self.stacks();
        let before = match &self.from {
            Some((b, t)) if *t < 1.0 => Some((b, *t)),
            _ => None,
        };
        let at = |stacks: &[Stack], c: usize, r: usize| -> Option<u8> {
            stacks.get(c)?.as_ref()?.get(r).copied()
        };
        let changed: Vec<usize> = (0..now.len())
            .filter(|&c| before.is_some_and(|(b, _)| b.get(c) != now.get(c)))
            .collect();
        let (across, up) = self.pitch(w, h);
        let reach = LENS_PITCHES * across.min(up);
        let mut out = Vec::new();
        for (c, column) in now.iter().enumerate() {
            let Some(column) = column else { continue };
            let rank = changed.iter().position(|&k| k == c).unwrap_or(0);
            for r in 0..self.rows {
                let kind = column.get(r).copied();
                let (mut kind_drawn, mut scale) = match (kind, before) {
                    (Some(k), Some((b, t))) if at(b, c, r) != Some(k) => {
                        (Some(k), grown(t, rank, changed.len(), r, self.rows))
                    }
                    (None, Some((b, t))) if at(b, c, r).is_some() && t < POP => {
                        // A dot that left shrinks away over the first pop, then the empty dot is back.
                        (at(b, c, r), 1.0 - t / POP)
                    }
                    (Some(k), _) => (Some(k), 1.0),
                    (None, _) => (None, EMPTY_SCALE),
                };
                if scale <= 0.0 && kind_drawn.is_some() {
                    // Not grown yet: its empty dot holds the place.
                    (kind_drawn, scale) = (None, EMPTY_SCALE);
                }
                if let Some((x, y)) = self.pointer {
                    let (dx, dy, _) = self.dot(c, r, w, h);
                    scale *= 1.0 + lens_gain((dx - x).hypot(dy - y), reach);
                }
                out.push((c, r, kind_drawn, scale));
            }
        }
        out
    }
}

impl Chart for Tally {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 || self.columns.is_empty() {
            return Vec::new();
        }
        if look == PaintMode::Ascii {
            let (cols, rows, _, _) = look::ascii_grid(w, h, look::ASCII_SIZE);
            if cols < self.columns.len() || rows == 0 {
                return Vec::new();
            }
            let stacks = self.stacks();
            let (n, shown) = (stacks.len(), self.rows.min(rows));
            // One layer an ink: the empty dots, then each kind, each line the grid's width with the other cells blank.
            let layer = |pick: &dyn Fn(Option<u8>) -> Option<char>| -> Vec<String> {
                (0..rows)
                    .map(|line| {
                        let mut cells = vec![' '; cols];
                        if line + shown >= rows {
                            let r = rows - 1 - line;
                            for (c, s) in stacks.iter().enumerate() {
                                let Some(s) = s else { continue };
                                if let Some(ch) = pick(s.get(r).copied()) {
                                    cells[((c as f32 + 0.5) * cols as f32 / n as f32) as usize] =
                                        ch;
                                }
                            }
                        }
                        cells.into_iter().collect()
                    })
                    .collect()
            };
            let mut out = fx::ascii_at(
                layer(&|k| k.is_none().then_some(EMPTY_GLYPH)),
                0.0,
                0.0,
                self.empty,
            );
            for (k, ink) in self.kinds.iter().enumerate() {
                let glyph = GLYPHS[k % GLYPHS.len()];
                out.extend(fx::ascii_at(
                    layer(&|d| (d == Some(k as u8)).then_some(glyph)),
                    0.0,
                    0.0,
                    *ink,
                ));
            }
            return out;
        }
        let newest = if self.lit_last {
            self.last_column_top()
        } else {
            None
        };
        let (mut dots, mut lit) = (Vec::new(), Vec::new());
        let mut glass = Vec::new();
        for (c, r, kind, scale) in self.drawn(w, h) {
            let (x, y, full) = self.dot(c, r, w, h);
            let radius = full * scale;
            if radius <= 0.05 {
                continue;
            }
            let mut color = kind
                .and_then(|k| self.kinds.get(usize::from(k)).copied())
                .unwrap_or(self.empty);
            if kind.is_some() && look == PaintMode::Flat {
                let shine = (scale - 1.).clamp(0., 0.5);
                let white = Rgba {
                    r: 1.,
                    g: 1.,
                    b: 1.,
                    a: color.a,
                };
                color = fx::mix(color, white, shine);
                // The glint sits inside its own bead and follows the lens.
                // On a micro chart there is no room for a separate glint.
                if full >= 3.6 && radius > 1.5 {
                    glass.push(Figure::Dot {
                        x: x - radius * 0.23,
                        y: y - radius * 0.32,
                        r: radius * 0.40,
                        color: fx::mix(color, white, 0.64),
                    });
                    glass.push(Figure::Dot {
                        x,
                        y: y + radius * 0.46,
                        r: radius * 0.28,
                        color: fx::mix(color, self.empty, 0.28),
                    });
                }
                if shine > 0. && full >= 3.6 {
                    dots.push(Figure::Dot {
                        x,
                        y,
                        r: full * 1.6,
                        color: Rgba {
                            a: shine * 0.54,
                            ..color
                        },
                    });
                }
            }
            let dot = Figure::Dot {
                x,
                y,
                r: radius,
                color,
            };
            if kind.is_some() && newest == Some((c, r)) {
                lit.push(dot.clone());
            }
            dots.push(dot);
        }
        let mut out = Vec::new();
        if look == PaintMode::Flat && !lit.is_empty() {
            let (across, up) = self.pitch(w, h);
            out.extend(glow(&lit, across.min(up) * 0.35, 0.45, w, h));
        }
        out.extend(fx::relook(dots, look, w, h));
        out.extend(glass);
        out
    }
}

/// What [`tally`] keeps in the window: the stacks it last showed and those before them, when that change began, the
/// pointer and where the chart was laid out.
#[derive(Default)]
struct Held {
    shown: Option<Vec<Stack>>,
    before: Vec<Stack>,
    since: f64,
    pointer: Option<(f32, f32)>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// `tally` as an element that keeps itself: `Role::Image` named `name`, its value `says`, painted in `look`. A change of
/// its stacks grows in over [`RUN_SECS`] (its first draw grows every dot in), Reduce Motion lands it at once, and the
/// window is asked for its next frame only while a change is under way. The pointer over it is its lens. `id` keeps
/// its state in the window (one id per chart). Size it like any element.
pub fn tally(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    says: impl Into<String>,
    look: PaintMode,
    tally: Tally,
    window: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    let id: SharedString = id.into();
    let held = window.use_keyed_state(ElementId::Name(format!("{id}-tally").into()), cx, |_, _| {
        Held::default()
    });
    // The motion clock: a stall costs the grow-in one 50 ms step, not its end.
    let now = presence::motion_secs();
    let stacks = tally.stacks();
    let (before, since, pointer, bounds) = held.update(cx, |h, _| {
        if h.shown.as_ref() != Some(&stacks) {
            h.before = h.shown.take().unwrap_or_else(|| tally.bare());
            h.shown = Some(stacks);
            h.since = now;
        }
        (h.before.clone(), h.since, h.pointer, h.bounds.clone())
    });
    let t = progress(now, since, presence::lands_at_once(cx));
    if t < 1.0 {
        window.request_animation_frame();
    }
    let drawn = tally.grown_from(before, t).lens(pointer);
    let keep = bounds;
    let (on_move, on_leave) = (held.clone(), held);
    let name: SharedString = name.into();
    let host = div()
        .id(ElementId::Name(format!("{id}-pointer").into()))
        .relative()
        .size_full()
        .child(
            chart(id, name, says, look, drawn).size_full().child(
                gpui::canvas(move |b, _, _| keep.set(Some(b)), |_, (), _, _| ())
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            ),
        );
    if !lens_shows(look) {
        // The pointer would change no dot here: no lens, and no redraw on a move.
        return host.into_any_element();
    }
    host.on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
        on_move.update(cx, |h, cx| {
            let at = h.bounds.get().filter(|b| b.contains(&e.position)).map(|b| {
                (
                    f32::from(e.position.x - b.origin.x),
                    f32::from(e.position.y - b.origin.y),
                )
            });
            if at != h.pointer {
                h.pointer = at;
                cx.notify();
            }
        })
    })
    .on_hover(move |inside, _, cx| {
        if !*inside {
            on_leave.update(cx, |h, cx| {
                if h.pointer.take().is_some() {
                    cx.notify();
                }
            })
        }
    })
    .into_any_element()
}

#[cfg(test)]
#[path = "tally_tests.rs"]
mod tests;

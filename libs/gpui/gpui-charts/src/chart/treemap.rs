//! A squarified treemap with a keyed 0.5 s reflow.
//!
//! The layout is the published squarified-treemap algorithm (Bruls, Huizing and van Wijk, "Squarified Treemaps",
//! Data Visualization 2000, Springer, 2000): values sorted large to small are laid in rows along the shorter side of the
//! box that is left, and the next value joins the row only while the row's worst aspect ratio does not get worse.
//! Written from the paper alone; no other treemap's code was read or copied.
//!
//! - [`squarify`]: values and a box in, one rectangle per value out, areas in proportion to the values;
//! - [`layout`]: the same for keyed [`Item`]s, so a rectangle depends on the set of (key, value) pairs and never on
//!   the order they arrive in (ties go to the key); this is what makes a reflow keep each tile's identity;
//! - [`Treemap`]: the chart, paintable in every [`PaintMode`]. `Treemap::from(before, progress)` draws the reflow from an
//!   earlier set of items to this one: a key in both moves, a new key grows from its own centre, a key that left shrinks
//!   into its own centre. `progress` is eased by the caller (0..1; a card's cue runs it over [`REFLOW_S`]), and at 1,
//!   or with no earlier items, the chart is the plain layout, which asks for no frame.
//!
//! Library-shaped: numbers, words and colors in, nothing about what they mean. A tile's words are the chart's own
//! (drawn small in the mono face when the tile has room for them); the caller still names the chart and says its point
//! ([`Treemap::says`] gives the tiles in words for the accessible node's value).

use std::collections::{HashMap, HashSet};

use gpui::Rgba;

use super::Chart;
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

#[path = "treemap_tide.rs"]
mod tide;
pub use tide::{Tide, TideFrame};

/// How long a reflow runs, in seconds (a card's cue; a chart takes the eased progress).
pub const REFLOW_S: f64 = 0.5;
/// The space between two tiles, in px.
pub const GUTTER: f32 = 2.0;
/// The size of a tile's words, in px.
pub const LABEL_SIZE: f32 = 11.0;

fn unit(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

/// A rectangle in px, from the box's top-left corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn area(&self) -> f32 {
        self.w * self.h
    }

    /// The longer side over the shorter; infinite for a rectangle with no area.
    pub fn aspect(&self) -> f32 {
        let (lo, hi) = (self.w.min(self.h), self.w.max(self.h));
        if lo > 0.0 {
            hi / lo
        } else {
            f32::INFINITY
        }
    }

    pub fn centre(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    /// Each corner moved a share `t` of the way from `a`'s to `b`'s.
    pub fn lerp(a: Rect, b: Rect, t: f32) -> Rect {
        let m = |p: f32, q: f32| p + (q - p) * t;
        Rect {
            x: m(a.x, b.x),
            y: m(a.y, b.y),
            w: m(a.w, b.w),
            h: m(a.h, b.h),
        }
    }

    /// The rectangle scaled by `s` about its own centre.
    pub fn scaled(&self, s: f32) -> Rect {
        // Written as an offset from the corner so a scale of 1 is the rectangle itself, to the last bit.
        let (w, h) = (self.w * s, self.h * s);
        Rect {
            x: self.x + (self.w - w) / 2.0,
            y: self.y + (self.h - h) / 2.0,
            w,
            h,
        }
    }

    /// Every side moved in by `by` px (never past the middle).
    pub fn inset(&self, by: f32) -> Rect {
        let by = by.min(self.w / 2.0).min(self.h / 2.0).max(0.0);
        Rect {
            x: self.x + by,
            y: self.y + by,
            w: self.w - 2.0 * by,
            h: self.h - 2.0 * by,
        }
    }

    /// Every edge on the pixel look's grid and inside the `w` x `h` box; a rectangle thinner than a block is nothing.
    fn snapped(&self, w: f32, h: f32) -> Rect {
        let (x0, x1) = (look::snap(self.x), look::snap(self.x + self.w).min(w));
        let (y0, y1) = (look::snap(self.y), look::snap(self.y + self.h).min(h));
        Rect {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0.0),
            h: (y1 - y0).max(0.0),
        }
    }
}

/// One row of the squarified layout: the value indices in it and its worst aspect ratio, and the worst ratio the row's
/// first value had alone (the paper's rule: a row never ends up worse than that).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub items: Vec<usize>,
    pub worst: f32,
    pub first_worst: f32,
}

/// The paper's `worst(R, w)`: the worst aspect ratio of a row of areas summing to `sum` (largest `max`, smallest
/// `min`) laid along a side of length `side`.
fn worst_ratio(sum: f32, max: f32, min: f32, side: f32) -> f32 {
    if !(sum > 0.0 && min > 0.0 && side > 0.0) {
        return f32::INFINITY;
    }
    let (s2, w2) = (sum * sum, side * side);
    (w2 * max / s2).max(s2 / (w2 * min))
}

fn usable(v: f32) -> bool {
    v.is_finite() && v > 0.0
}

/// `values` squarified into a `w` x `h` box: a rectangle for each value (areas in proportion to the values), in the
/// values' own order. A value that is not a positive number gets no area (an empty rectangle at the origin). Equal
/// values are laid in the order they come.
pub fn squarify(values: &[f32], w: f32, h: f32) -> Vec<Rect> {
    squarify_rows(values, w, h).0
}

/// [`squarify`] and its rows, for a test of the paper's rule.
pub fn squarify_rows(values: &[f32], w: f32, h: f32) -> (Vec<Rect>, Vec<Row>) {
    let mut order: Vec<usize> = (0..values.len()).filter(|&i| usable(values[i])).collect();
    order.sort_by(|&a, &b| values[b].total_cmp(&values[a]).then(a.cmp(&b)));
    lay(values, &order, w, h)
}

/// Lays `values[order[0]]`, `values[order[1]]`, ... (already large to small) into the box.
fn lay(values: &[f32], order: &[usize], w: f32, h: f32) -> (Vec<Rect>, Vec<Row>) {
    let mut rects = vec![Rect::default(); values.len()];
    let mut rows = Vec::new();
    if order.is_empty() || !(w > 0.0 && h > 0.0) {
        return (rects, rows);
    }
    let total: f32 = order.iter().map(|&i| values[i]).sum();
    if !(total > 0.0 && total.is_finite()) {
        return (rects, rows);
    }
    let scale = w * h / total;
    let (mut x, mut y, mut rw, mut rh) = (0.0_f32, 0.0_f32, w, h);
    let mut i = 0;
    while i < order.len() {
        // The paper's rule: lay the row along the shorter side of what is left, and take the next value into it
        // only while the row's worst aspect ratio does not get worse.
        let side = rw.min(rh);
        let (mut sum, mut max, mut min) = (0.0_f32, 0.0_f32, f32::INFINITY);
        let (mut current, mut first_worst) = (f32::INFINITY, f32::INFINITY);
        let mut j = i;
        while j < order.len() {
            let area = values[order[j]] * scale;
            let (s, hi, lo) = (sum + area, max.max(area), min.min(area));
            let next = worst_ratio(s, hi, lo, side);
            if j > i && next > current {
                break;
            }
            if j == i {
                first_worst = next;
            }
            (sum, max, min, current) = (s, hi, lo, next);
            j += 1;
        }
        if rw >= rh {
            // A column down the left side, as wide as its areas need.
            let cw = (sum / rh).min(rw);
            let mut cy = y;
            for &k in &order[i..j] {
                let ch = values[k] * scale / cw;
                rects[k] = Rect {
                    x,
                    y: cy,
                    w: cw,
                    h: ch,
                };
                cy += ch;
            }
            x += cw;
            rw = (rw - cw).max(0.0);
        } else {
            // A row along the top.
            let rowh = (sum / rw).min(rh);
            let mut cx = x;
            for &k in &order[i..j] {
                let cw = values[k] * scale / rowh;
                rects[k] = Rect {
                    x: cx,
                    y,
                    w: cw,
                    h: rowh,
                };
                cx += cw;
            }
            y += rowh;
            rh = (rh - rowh).max(0.0);
        }
        rows.push(Row {
            items: order[i..j].to_vec(),
            worst: current,
            first_worst,
        });
        i = j;
    }
    (rects, rows)
}

/// One thing the chart shows: a key (what makes it the same tile after a reflow), its words, its size and how hot it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Identity across reflows; unique in a set: a repeated key keeps the first item with a usable value, in input
    /// order, and leaves the later ones out.
    pub key: String,
    /// The tile's name, drawn when the tile has room.
    pub label: String,
    /// A second line: its size in words ("4.1 GB").
    pub detail: String,
    /// The area it takes, in any one unit; not a positive number takes none.
    pub value: f32,
    /// How strongly it is drawn, 0..1 (a dither's density, an LED's brightness, a fill's alpha).
    pub level: f32,
    pub color: Rgba,
}

impl Item {
    pub fn new(key: impl Into<String>, label: impl Into<String>, value: f32, color: Rgba) -> Item {
        Item {
            key: key.into(),
            label: label.into(),
            detail: String::new(),
            value,
            level: 1.0,
            color,
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Item {
        self.detail = detail.into();
        self
    }

    pub fn level(mut self, level: f32) -> Item {
        self.level = level;
        self
    }
}

/// `items` squarified into a `w` x `h` box: (the item's index, its rectangle), largest first. The same set of
/// (key, value) pairs gives each key the same rectangle in whatever order it arrives (ties go to the key), and an item
/// with no usable value or a key already seen is left out (the first usable item of a key, by input order, is kept).
pub fn layout(items: &[Item], w: f32, h: f32) -> Vec<(usize, Rect)> {
    let mut seen = HashSet::new();
    let mut idx: Vec<usize> = (0..items.len())
        .filter(|&i| usable(items[i].value) && seen.insert(items[i].key.as_str()))
        .collect();
    idx.sort_by(|&a, &b| {
        items[b]
            .value
            .total_cmp(&items[a].value)
            .then_with(|| items[a].key.cmp(&items[b].key))
    });
    let values: Vec<f32> = idx.iter().map(|&i| items[i].value).collect();
    let order: Vec<usize> = (0..idx.len()).collect();
    let (rects, _) = lay(&values, &order, w, h);
    idx.into_iter().zip(rects).collect()
}

/// How a tile stands in a reflow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// In both sets (or no reflow): the tile moves from where it was.
    Staying,
    /// Only in the new set: it grows from its own centre.
    Entering,
    /// Only in the old set: it shrinks into its own centre.
    Leaving,
}

/// One tile as it is drawn at the reflow's progress.
#[derive(Clone, Debug, PartialEq)]
pub struct Parcel {
    pub item: Item,
    pub rect: Rect,
    pub alpha: f32,
    pub phase: Phase,
}

/// A treemap of [`Item`]s.
#[derive(Clone, Debug, PartialEq)]
pub struct Treemap {
    items: Vec<Item>,
    before: Option<Vec<Item>>,
    progress: f32,
    ink: Rgba,
    labels: bool,
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let m = |p: f32, q: f32| p + (q - p) * t;
    Rgba {
        r: m(a.r, b.r),
        g: m(a.g, b.g),
        b: m(a.b, b.b),
        a: m(a.a, b.a),
    }
}

/// `text` cut to `max` characters, with an ellipsis when it was longer.
fn fit(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut cut: String = text.chars().take(max.saturating_sub(1)).collect();
    cut.push('\u{2026}');
    cut
}

/// The rows of words a tile's cells hold in the ASCII look: its name, then its size when there is a row for it.
fn ascii_words(item: &Item, cols: usize, rows: usize, labels: bool) -> Vec<String> {
    if !labels || cols < 6 || rows < 2 {
        return Vec::new();
    }
    let room = cols - 2;
    let mut out = vec![fit(&item.label, room)];
    if rows >= 3 && !item.detail.is_empty() {
        out.push(fit(&item.detail, room));
    }
    out
}

impl Treemap {
    /// `items` at rest, their words in `ink`.
    pub fn new(items: Vec<Item>, ink: Rgba) -> Treemap {
        Treemap {
            items,
            before: None,
            progress: 1.0,
            ink,
            labels: true,
        }
    }

    /// The reflow from `before` to these items, `progress` of the way (0..1, eased by the caller). Done at 1.
    pub fn from(mut self, before: Vec<Item>, progress: f32) -> Treemap {
        self.before = Some(before);
        self.progress = progress;
        self
    }

    /// Draws no words in the tiles (the caller says them itself).
    pub fn labels(mut self, on: bool) -> Treemap {
        self.labels = on;
        self
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Whether a reflow is still part way (the chart then wants a frame).
    pub fn moving(&self) -> bool {
        self.before.is_some() && self.progress < 1.0
    }

    /// The tiles as drawn at the reflow's progress in a `w` x `h` box: the ones leaving first (underneath), then the
    /// ones staying, then the ones entering.
    pub fn tiles(&self, w: f32, h: f32) -> Vec<Parcel> {
        let now = layout(&self.items, w, h);
        let rest = |now: Vec<(usize, Rect)>| -> Vec<Parcel> {
            now.into_iter()
                .map(|(i, rect)| Parcel {
                    item: self.items[i].clone(),
                    rect,
                    alpha: 1.0,
                    phase: Phase::Staying,
                })
                .collect()
        };
        let Some(before) = self.before.as_ref().filter(|_| self.progress < 1.0) else {
            return rest(now);
        };
        let e = if self.progress.is_nan() {
            0.0
        } else {
            self.progress.clamp(0.0, 1.0)
        };
        let old = layout(before, w, h);
        let old_by_key: HashMap<&str, (usize, Rect)> = old
            .iter()
            .map(|&(i, r)| (before[i].key.as_str(), (i, r)))
            .collect();
        let new_keys: HashSet<&str> = now
            .iter()
            .map(|&(i, _)| self.items[i].key.as_str())
            .collect();
        let mut out = Vec::with_capacity(old.len() + now.len());
        // What leaves shrinks into its own centre underneath, what stays moves, what enters grows on top.
        for &(i, rect) in &old {
            if !new_keys.contains(before[i].key.as_str()) {
                out.push(Parcel {
                    item: before[i].clone(),
                    rect: rect.scaled(1.0 - e),
                    alpha: 1.0 - e,
                    phase: Phase::Leaving,
                });
            }
        }
        for &(i, rect) in &now {
            let item = &self.items[i];
            match old_by_key.get(item.key.as_str()) {
                Some(&(oi, from)) => {
                    let was = &before[oi];
                    let mut item = item.clone();
                    item.color = mix(was.color, item.color, e);
                    item.level = was.level + (item.level - was.level) * e;
                    out.push(Parcel {
                        item,
                        rect: Rect::lerp(from, rect, e),
                        alpha: 1.0,
                        phase: Phase::Staying,
                    });
                }
                None => out.push(Parcel {
                    item: item.clone(),
                    rect: rect.scaled(e),
                    alpha: e,
                    phase: Phase::Entering,
                }),
            }
        }
        out
    }

    /// The items in words, largest first: "name size, name size": the accessible node's value.
    pub fn says(&self) -> String {
        let mut shown: Vec<&Item> = self.items.iter().filter(|i| usable(i.value)).collect();
        shown.sort_by(|a, b| b.value.total_cmp(&a.value).then_with(|| a.key.cmp(&b.key)));
        shown
            .iter()
            .map(|i| {
                if i.detail.is_empty() {
                    i.label.clone()
                } else {
                    format!("{} {}", i.label, i.detail)
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// A tile's words on its rectangle (every look but ASCII, which draws them on its grid).
    fn words(&self, tile: &Parcel, r: Rect, out: &mut Vec<Figure>) {
        if !self.labels || r.w < 44.0 || r.h < 20.0 {
            return;
        }
        let max = ((r.w - 12.0) / (LABEL_SIZE * look::ASCII_ADVANCE)).floor() as usize;
        if max < 3 {
            return;
        }
        let line = LABEL_SIZE * look::ASCII_LINE;
        out.push(Figure::Text {
            x: r.x + 6.0,
            y: r.y + 4.0,
            text: fit(&tile.item.label, max),
            size: LABEL_SIZE,
            color: with_alpha(self.ink, self.ink.a * tile.alpha),
        });
        if r.h >= 4.0 + 2.0 * line + 4.0 && !tile.item.detail.is_empty() {
            out.push(Figure::Text {
                x: r.x + 6.0,
                y: r.y + 4.0 + line + 1.0,
                text: fit(&tile.item.detail, max),
                size: LABEL_SIZE,
                color: with_alpha(self.ink, self.ink.a * 0.7 * tile.alpha),
            });
        }
    }
}

impl Chart for Treemap {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let tiles = self.tiles(w, h);
        let mut out = Vec::new();
        match look {
            PaintMode::Flat | PaintMode::Crt | PaintMode::Pixel => {
                for t in &tiles {
                    let mut r = t.rect.inset(GUTTER / 2.0);
                    if look == PaintMode::Pixel {
                        r = r.snapped(w, h);
                    }
                    if r.w <= 0.0 || r.h <= 0.0 {
                        continue;
                    }
                    out.push(Figure::Rect {
                        x: r.x,
                        y: r.y,
                        w: r.w,
                        h: r.h,
                        color: with_alpha(
                            t.item.color,
                            t.item.color.a * (0.28 + 0.62 * unit(t.item.level)) * t.alpha,
                        ),
                        radius: if look == PaintMode::Pixel { 0.0 } else { 3.0 },
                    });
                    self.words(t, r, &mut out);
                }
                if look == PaintMode::Crt {
                    out = look::crt(out, w, h);
                }
            }
            PaintMode::Dither => {
                let tune = look::DitherTune::chosen();
                let cells = look::Cells::square(tune.cell, w, h);
                for t in &tiles {
                    let r = t.rect.inset(GUTTER / 2.0);
                    if r.w <= 0.0 || r.h <= 0.0 {
                        continue;
                    }
                    let ink = with_alpha(t.item.color, t.item.color.a * t.alpha);
                    out.push(Figure::Rect {
                        x: r.x,
                        y: r.y,
                        w: r.w,
                        h: r.h,
                        color: with_alpha(ink, ink.a * 0.10),
                        radius: 0.0,
                    });
                    let (gx_lo, gx_hi) = cells.columns_inside(r.x, r.x + r.w);
                    let (gy0, gy1) = cells.rows_inside(r.y, r.y + r.h);
                    for gy in gy0..gy1 {
                        for gx in gx_lo..gx_hi {
                            let level =
                                look::dither_level(&tune, t.item.level, gx as u32, gy as u32);
                            out.extend(look::dither_cell_at(
                                &tune,
                                (cells.x(gx), cells.y(gy)),
                                level,
                                ink,
                            ));
                        }
                    }
                    self.words(t, r, &mut out);
                }
            }
            PaintMode::DotMatrix => {
                let tune = look::DotTune::DEFAULT;
                let cells = look::Cells::square(tune.pitch, w, h);
                for t in &tiles {
                    let r = t.rect.inset(GUTTER / 2.0);
                    if r.w <= 0.0 || r.h <= 0.0 {
                        continue;
                    }
                    let ink = with_alpha(t.item.color, t.item.color.a * t.alpha);
                    let (gx_lo, gx_hi) = cells.columns_inside(r.x, r.x + r.w);
                    let (gy0, gy1) = cells.rows_inside(r.y, r.y + r.h);
                    let lit = tune.off + (1.0 - tune.off) * unit(t.item.level);
                    for gy in gy0..gy1 {
                        for gx in gx_lo..gx_hi {
                            look::led(&tune, cells.centre(gx, gy), ink, lit, false, &mut out);
                        }
                    }
                    self.words(t, r, &mut out);
                }
            }
            PaintMode::Ascii => {
                let tune = look::AsciiTune::DEFAULT;
                let cells = look::Cells::floor(tune.cell, w, h);
                for t in &tiles {
                    let r = t.rect.inset(GUTTER / 2.0);
                    let (c0, c1) = cells.columns_inside(r.x, r.x + r.w);
                    let (r0, r1) = cells.rows_inside(r.y, r.y + r.h);
                    if c1 <= c0 || r1 <= r0 {
                        continue;
                    }
                    let ink = with_alpha(t.item.color, t.item.color.a * t.alpha);
                    let cols = c1 - c0;
                    let glyph = look::ramp(0.18 + 0.62 * unit(t.item.level));
                    let name = ascii_words(&t.item, cols, r1 - r0, self.labels);
                    for (n, row) in (r0..r1).enumerate() {
                        // A blank last column and row keep neighbouring tiles apart on the grid.
                        let mut line: Vec<char> = if cols >= 3 && (row + 1 < r1 || r1 - r0 < 3) {
                            let mut v = vec![glyph; cols - 1];
                            v.push(' ');
                            v
                        } else {
                            vec![' '; cols]
                        };
                        if let Some(text) = name.get(n) {
                            for (k, ch) in text.chars().enumerate() {
                                if 1 + k < cols.saturating_sub(1) {
                                    line[1 + k] = ch;
                                }
                            }
                        }
                        let text: String = line.into_iter().collect();
                        if text.trim().is_empty() {
                            continue;
                        }
                        out.push(Figure::Text {
                            x: cells.x(c0),
                            y: cells.y(row),
                            text,
                            size: tune.text_size(),
                            color: ink,
                        });
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "treemap_tests.rs"]
mod tests;

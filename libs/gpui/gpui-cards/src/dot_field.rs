//! A dot field: a share drawn as a grid of dots, one per item (or per few items, past a cap), the marked ones spread
//! evenly through the plain ones and the flagged ones spread evenly between them, so the field reads as a share and
//! never as an order in time. Still: it paints once and asks for no frame. Plain numbers and the host's colors in, a
//! canvas out; no card format and no host type. For instance, a dot a line of a
//! script: said as written, reworded, held back.

use crate::gpui::{
    canvas, fill, point, px, size, App, Bounds, IntoElement, Pixels, Rgba, Styled, Window,
};

/// What one dot of the field stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldDot {
    /// One of the main items, unmarked.
    Plain,
    /// One of the main items that carries the mark the field is about.
    Marked,
    /// An item beside the main ones, set apart (spread between them).
    Flagged,
}

/// The colors a dot field is drawn in: the host's, so it follows the host's look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldInk {
    pub plain: Rgba,
    pub marked: Rgba,
    pub flagged: Rgba,
}

impl FieldInk {
    /// Distinct levels for plain, marked and flagged dots, from a palette-pass id.
    pub fn from_colormap(id: &str) -> Option<Self> {
        let [plain, _, marked, flagged] = vulpine_gpui_components::look::InkScale::parse(id)?
            .stops()
            .map(crate::look::color);
        Some(Self {
            plain,
            marked,
            flagged,
        })
    }

    /// The color of `dot`.
    pub fn of(&self, dot: FieldDot) -> Rgba {
        match dot {
            FieldDot::Plain => self.plain,
            FieldDot::Marked => self.marked,
            FieldDot::Flagged => self.flagged,
        }
    }
}

/// The field's grid: dots a row, a dot's side and the gap between dots, points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldGrid {
    pub cols: usize,
    pub dot: f32,
    pub gap: f32,
}

impl FieldGrid {
    /// The rows `dots` dots take (one at least, so an empty field keeps its place).
    pub fn rows(&self, dots: usize) -> usize {
        dots.div_ceil(self.cols.max(1)).max(1)
    }

    /// The field's height for `dots` dots, points: a dot and a gap a row.
    pub fn height(&self, dots: usize) -> f32 {
        self.rows(dots) as f32 * (self.dot + self.gap)
    }
}

/// The field's dots and how many items each stands for, for `main` items of which `marked` carry the mark, and
/// `flagged` items beside them, at most `max_dots` dots (past it each dot stands for several items, rounded up so
/// that a mark is never lost to rounding; a field of both kinds keeps a dot for each, so it never has fewer than two).
pub fn spread(main: u64, marked: u64, flagged: u64, max_dots: u64) -> (Vec<FieldDot>, u64) {
    let marked = marked.min(main);
    let (all, max) = (main.saturating_add(flagged), max_dots.max(1));
    let fits = |per: u64| main.div_ceil(per) + flagged.div_ceil(per) <= max;
    let mut per = all.div_ceil(max).max(1);
    if !fits(per) {
        // each kind rounded up on its own came to a dot too many: share the items out over one dot fewer
        per = all.div_ceil((max - 1).max(1)).max(1);
    }
    let (main, marked, flagged) = (
        main.div_ceil(per),
        marked.div_ceil(per),
        flagged.div_ceil(per),
    );
    let mut out: Vec<FieldDot> = (0..main)
        .map(|i| {
            if (i + 1) * marked / main.max(1) > i * marked / main.max(1) {
                FieldDot::Marked
            } else {
                FieldDot::Plain
            }
        })
        .collect();
    for j in 0..flagged {
        let len = out.len() as u64 + 1;
        let at = ((2 * j + 1) * len / (2 * flagged)).min(out.len() as u64) as usize;
        out.insert(at, FieldDot::Flagged);
    }
    (out, per)
}

/// The dots laid out on `grid` from the canvas's origin, row by row, as a canvas that fills its parent (give the
/// parent the field's width and [`FieldGrid::height`], and the accessible name a reader should hear).
pub fn dot_field(dots: Vec<FieldDot>, grid: FieldGrid, ink: FieldInk) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let o = bounds.origin;
            let cols = grid.cols.max(1);
            let step = grid.dot + grid.gap;
            for (i, d) in dots.iter().enumerate() {
                let (r, c) = (i / cols, i % cols);
                window.paint_quad(
                    fill(
                        Bounds::new(
                            point(o.x + px(c as f32 * step), o.y + px(r as f32 * step)),
                            size(px(grid.dot), px(grid.dot)),
                        ),
                        ink.of(*d),
                    )
                    .corner_radii(px(grid.dot / 2.0)),
                );
            }
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(dots: &[FieldDot], kind: FieldDot) -> usize {
        dots.iter().filter(|d| **d == kind).count()
    }

    #[test]
    fn a_dot_a_line_under_the_cap_the_marks_spread_and_the_flags_between() {
        let (dots, per) = spread(10, 5, 2, 240);
        assert_eq!(per, 1);
        assert_eq!(dots.len(), 12);
        assert_eq!(count(&dots, FieldDot::Marked), 5);
        assert_eq!(count(&dots, FieldDot::Flagged), 2);
        assert!(
            dots.windows(2)
                .all(|w| !(w[0] == FieldDot::Marked && w[1] == FieldDot::Marked)),
            "half marked alternates: {dots:?}"
        );
        assert_ne!(dots[0], FieldDot::Flagged, "a flag is spread, never first");
        assert_ne!(*dots.last().unwrap(), FieldDot::Flagged, "nor last");
    }

    #[test]
    fn past_the_cap_a_dot_stands_for_several_and_no_mark_is_lost() {
        let (dots, per) = spread(1000, 1, 1, 240);
        assert_eq!(per, 5);
        assert!(dots.len() <= 240 + 2, "{}", dots.len());
        assert_eq!(count(&dots, FieldDot::Marked), 1);
        assert_eq!(count(&dots, FieldDot::Flagged), 1);
        let (none, _) = spread(0, 3, 0, 240);
        assert!(none.is_empty(), "marks without items draw nothing");
    }

    #[test]
    fn the_grid_keeps_a_row_for_an_empty_field_and_grows_a_row_at_a_time() {
        let g = FieldGrid {
            cols: 30,
            dot: 8.0,
            gap: 5.0,
        };
        assert_eq!(g.rows(0), 1);
        assert_eq!(g.rows(30), 1);
        assert_eq!(g.rows(31), 2);
        assert_eq!(g.height(61), 3.0 * 13.0);
        let ink = FieldInk {
            plain: crate::gpui::rgba(0x111111ff),
            marked: crate::gpui::rgba(0x222222ff),
            flagged: crate::gpui::rgba(0x333333ff),
        };
        assert_eq!(ink.of(FieldDot::Flagged), ink.flagged);
    }

    #[test]
    fn the_field_never_has_more_dots_than_its_most() {
        assert_eq!(spread(5, 0, 5, 5).0.len(), 4);
        for main in 0..40 {
            for flagged in 0..40 {
                for most in 2..12 {
                    let (dots, per) = spread(main, main / 3, flagged, most);
                    assert!(
                        dots.len() as u64 <= most,
                        "{main} + {flagged} in {most}: {}",
                        dots.len()
                    );
                    assert!(dots.len() as u64 * per >= main + flagged);
                }
            }
        }
        // one dot cannot be both kinds: each keeps one
        assert_eq!(spread(5, 0, 5, 1).0.len(), 2);
    }
}

use std::collections::{BTreeMap, BTreeSet};

use super::*;

/// A cell a fractional number of px wide and tall, at a fractional origin, as a terminal's grid lands.
const CELL: (f32, f32) = (7.3, 15.1);
const ORIGIN: (f32, f32) = (3.4, 2.6);

/// Every device pixel `rows` paints at `scale`, with how many rectangles cover it.
fn raster(rows: &[&str], scale: f32) -> BTreeMap<(i32, i32), u32> {
    let mut px = BTreeMap::new();
    for (r, row) in rows.iter().enumerate() {
        for (c, ch) in row.chars().enumerate() {
            let cell = (
                ORIGIN.0 + c as f32 * CELL.0,
                ORIGIN.1 + r as f32 * CELL.1,
                CELL.0,
                CELL.1,
            );
            for (x0, x1, y0, y1) in box_rects(ch, cell, scale).unwrap_or_default() {
                for x in x0..x1 {
                    for y in y0..y1 {
                        *px.entry((x, y)).or_insert(0) += 1;
                    }
                }
            }
        }
    }
    px
}

/// How many 4-connected pieces the painted pixels make.
fn pieces(px: &BTreeMap<(i32, i32), u32>) -> usize {
    let mut left: BTreeSet<(i32, i32)> = px.keys().copied().collect();
    let mut n = 0;
    while let Some(&start) = left.iter().next() {
        n += 1;
        let mut stack = vec![start];
        left.remove(&start);
        while let Some((x, y)) = stack.pop() {
            for next in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if left.remove(&next) {
                    stack.push(next);
                }
            }
        }
    }
    n
}

fn overlaps(px: &BTreeMap<(i32, i32), u32>) -> usize {
    px.values().filter(|n| **n > 1).count()
}

const LIGHT: [&str; 4] = ["┌──┬──┐", "│  │  │", "├──┼──┤", "└──┴──┘"];
const HEAVY: [&str; 4] = ["┏━━┳━━┓", "┃  ┃  ┃", "┣━━╋━━┫", "┗━━┻━━┛"];
const DOUBLE: [&str; 3] = ["╔══╗", "║  ║", "╚══╝"];

#[test]
fn adjacent_box_glyphs_share_edges_with_no_gap_and_no_overlap_at_1x_and_2x() {
    for scale in [1.0, 2.0] {
        for frame in [&LIGHT[..], &HEAVY[..]] {
            let px = raster(frame, scale);
            assert!(!px.is_empty());
            assert_eq!(
                overlaps(&px),
                0,
                "{frame:?} at {scale}x paints a pixel twice"
            );
            assert_eq!(pieces(&px), 1, "{frame:?} at {scale}x has a seam");
        }
        // A double frame is two closed rings, the outer and the inner, neither broken nor touching.
        let px = raster(&DOUBLE, scale);
        assert_eq!(
            overlaps(&px),
            0,
            "the double frame at {scale}x paints a pixel twice"
        );
        assert_eq!(pieces(&px), 2, "the double frame at {scale}x");
    }
}

#[test]
fn a_line_across_cells_is_one_unbroken_run_on_one_device_row() {
    for scale in [1.0, 2.0] {
        let px = raster(&["──────"], scale);
        let rows: BTreeSet<i32> = px.keys().map(|(_, y)| *y).collect();
        let l = box_light_px(scale);
        assert_eq!(rows.len() as i32, l, "light is {l} device px at {scale}x");
        let xs: Vec<i32> = px
            .keys()
            .map(|(x, _)| *x)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let first = (ORIGIN.0 * scale).round() as i32;
        let last = ((ORIGIN.0 + 6.0 * CELL.0) * scale).round() as i32;
        assert_eq!(
            xs,
            (first..last).collect::<Vec<_>>(),
            "edge to edge with no gap at {scale}x"
        );
    }
}

#[test]
fn heavy_is_twice_light_and_a_double_two_light_strokes_a_light_stroke_apart() {
    let cell = (0.0, 0.0, 8.0, 16.0);
    for scale in [1.0, 2.0] {
        let l = box_light_px(scale);
        let heavy = box_rects('━', cell, scale).unwrap();
        assert_eq!(heavy.len(), 1);
        assert_eq!(heavy[0].3 - heavy[0].2, 2 * l);
        let double = box_rects('═', cell, scale).unwrap();
        assert_eq!(double.len(), 2);
        assert!(double.iter().all(|r| r.3 - r.2 == l));
        assert_eq!(double[1].2 - double[0].3, l, "the gap between them");
    }
}

#[test]
fn a_character_not_drawn_here_is_left_to_the_font() {
    let cell = (0.0, 0.0, 8.0, 16.0);
    assert!(box_lines('a', cell, 2.0, gpui::rgba(0xffffffff)).is_none());
    assert!(box_lines('╬', cell, 2.0, gpui::rgba(0xffffffff)).is_none());
    assert!(box_lines(' ', cell, 2.0, gpui::rgba(0xffffffff)).is_none());
}

#[test]
fn the_figures_are_square_rects_on_device_pixels() {
    let scale = 2.0;
    let figures = box_lines('┼', (3.4, 2.6, 7.3, 15.1), scale, gpui::rgba(0xffffffff)).unwrap();
    assert!(!figures.is_empty());
    for figure in figures {
        let Figure::Rect {
            x, y, w, h, radius, ..
        } = figure
        else {
            panic!("a box line is a rect");
        };
        assert_eq!(radius, 0.0);
        for v in [x, y, w, h] {
            assert_eq!(
                (v * scale).fract(),
                0.0,
                "{v} px is not on a device pixel at {scale}x"
            );
        }
    }
}

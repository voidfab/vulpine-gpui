//! The dot columns' numbers and pictures, exact.

use super::*;
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_components::theme::rgb;

const A: u32 = 0x6ee7b7;
const B: u32 = 0x7dd3fc;
const C: u32 = 0xfda4af;
const E: u32 = 0x1e293b;

fn kinds() -> Vec<Rgba> {
    vec![rgb(A), rgb(B), rgb(C)]
}

fn dot(x: f32, y: f32, r: f32, color: Rgba) -> Figure {
    Figure::Dot { x, y, r, color }
}

/// Two columns two dots tall in a 20 x 20 box: one kind-A count, then a column with no record.
fn small() -> Tally {
    Tally::new(vec![Some(vec![1.0, 0.0, 0.0]), None], kinds(), rgb(E), 2)
}

#[test]
fn spark56_lens_catches_a_reflection_only_on_occupied_cells() {
    let shapes = small()
        .lens(Some((5., 15.)))
        .shapes(PaintMode::Flat, 20., 20.);
    assert_eq!(shapes.len(), 2);
    assert!(matches!(shapes[0],Figure::Dot{color,..} if color.r > rgb(A).r));
    assert!(matches!(shapes[1],Figure::Dot{color,..} if color == rgb(E)));
}

#[test]
fn the_unit_is_the_first_nice_one_that_fits_the_busiest_column() {
    assert_eq!(nice_per_dot(0.0, 6), 1.0);
    assert_eq!(nice_per_dot(f32::NAN, 6), 1.0);
    assert_eq!(nice_per_dot(6.0, 6), 1.0);
    assert_eq!(nice_per_dot(7.0, 6), 2.0);
    // 24 is six fours; 25 rounds to six fours too; 27 needs fives.
    assert_eq!(nice_per_dot(24.0, 6), 4.0);
    assert_eq!(nice_per_dot(25.0, 6), 4.0);
    assert_eq!(nice_per_dot(27.0, 6), 5.0);
    assert_eq!(nice_per_dot(1.0e9, 6), 500.0);
    let t = Tally::new(
        vec![Some(vec![20.0, 4.0, 0.0]), None, Some(vec![3.0, 0.0, 0.0])],
        kinds(),
        rgb(E),
        6,
    );
    assert_eq!(t.per_dot, 4.0, "24 in the busiest column, six rows");
}

#[test]
fn a_column_splits_its_dots_among_the_kinds_bottom_up() {
    assert_eq!(stack(&[3.0, 1.0, 1.0], 1.0, 6), vec![0, 0, 0, 1, 2]);
    // Eleven at four a dot is three dots; the one wrong call keeps a dot of its own.
    assert_eq!(stack(&[10.0, 0.0, 1.0], 4.0, 6), vec![0, 0, 2]);
    assert_eq!(stack(&[0.0, 0.0, 0.0], 1.0, 6), Vec::<u8>::new());
    assert_eq!(
        stack(&[100.0, 0.0, 0.0], 1.0, 6),
        vec![0; 6],
        "at most the rows"
    );
    assert_eq!(stack(&[0.4], 4.0, 6), vec![0], "any count shows one dot");
    assert_eq!(stack(&[f32::NAN, 2.0, -3.0], 1.0, 6), vec![1, 1]);
    // One dot for three kinds: it goes to the biggest share (a tie to the earlier kind).
    assert_eq!(stack(&[1.0, 1.0, 1.0], 10.0, 6), vec![0]);
    assert_eq!(stack(&[1.0, 2.0], 1.0, 0), Vec::<u8>::new());
}

#[test]
fn the_lens_swells_under_the_pointer_and_fades_to_its_reach() {
    assert_eq!(lens_gain(0.0, 10.0), 0.5);
    assert_eq!(lens_gain(5.0, 10.0), 0.28125);
    assert_eq!(lens_gain(10.0, 10.0), 0.0);
    assert_eq!(lens_gain(12.0, 10.0), 0.0);
    assert_eq!(lens_gain(f32::NAN, 10.0), 0.0);
    assert_eq!(lens_gain(1.0, 0.0), 0.0);
}

#[test]
fn a_new_dot_pops_in_with_a_small_overshoot_and_settles() {
    assert_eq!(grown(0.0, 0, 1, 0, 6), 0.0);
    assert_eq!(grown(1.0, 0, 1, 0, 6), 1.0);
    // At 70 % of its own pop: past full, then back.
    assert!(
        (grown(0.21, 0, 1, 0, 6) - 1.080_2).abs() < 1e-4,
        "{}",
        grown(0.21, 0, 1, 0, 6)
    );
    // The last changed column's top dot starts last and is whole by the end of the run.
    assert_eq!(grown(0.65, 23, 24, 5, 6), 0.0);
    assert_eq!(grown(1.0, 23, 24, 5, 6), 1.0);
    assert_eq!(progress(10.0, 10.0, false), 0.0);
    assert_eq!(progress(10.55, 10.0, false), 0.5);
    assert_eq!(progress(12.0, 10.0, false), 1.0);
    assert_eq!(
        progress(10.0, 10.0, true),
        1.0,
        "Reduce Motion lands at once"
    );
    assert_eq!(progress(f64::NAN, 10.0, false), 1.0);
}

#[test]
fn dots_sit_in_their_cells_from_the_bottom() {
    let t = Tally::new(vec![Some(vec![1.0]); 4], vec![rgb(A)], rgb(E), 6);
    assert_eq!(t.pitch(80.0, 60.0), (20.0, 10.0));
    assert_eq!(t.dot(0, 0, 80.0, 60.0), (10.0, 55.0, 3.0));
    assert_eq!(t.dot(3, 5, 80.0, 60.0), (70.0, 5.0, 3.0));
}

#[test]
fn the_picture_is_filled_dots_then_empty_ones_and_nothing_for_no_record() {
    let shapes = small().shapes(PaintMode::Flat, 20.0, 20.0);
    assert_eq!(
        shapes,
        vec![
            dot(5.0, 15.0, 3.0, rgb(A)),
            dot(5.0, 5.0, 3.0 * EMPTY_SCALE, rgb(E))
        ]
    );
}

#[test]
fn the_last_columns_top_dot_carries_its_light_under_it() {
    let lit = small().lit_last_column();
    assert_eq!(lit.last_column_top(), Some((0, 0)));
    let shapes = lit.shapes(PaintMode::Flat, 20.0, 20.0);
    assert_eq!(
        shapes,
        vec![
            dot(5.0, 15.0, 6.5, with_alpha(rgb(A), 0.225)),
            dot(5.0, 15.0, 4.75, with_alpha(rgb(A), 0.45)),
            dot(5.0, 15.0, 3.0, rgb(A)),
            dot(5.0, 5.0, 3.0 * EMPTY_SCALE, rgb(E)),
        ]
    );
    // Not in another look: the dot matrix repaints the dots without the halo.
    let led = lit.shapes(PaintMode::DotMatrix, 20.0, 20.0);
    assert_eq!(led, small().shapes(PaintMode::DotMatrix, 20.0, 20.0));
}

#[test]
fn a_change_grows_in_left_to_right_and_a_dot_that_left_shrinks_first() {
    let t = small();
    // Before anything grew: the new dot holds its place as an empty one.
    assert_eq!(
        t.clone().grown_from(t.bare(), 0.0).drawn(20.0, 20.0),
        vec![(0, 0, None, EMPTY_SCALE), (0, 1, None, EMPTY_SCALE)]
    );
    // Part way: past full.
    let mid = t.clone().grown_from(t.bare(), 0.21).drawn(20.0, 20.0);
    assert_eq!(mid[0].2, Some(0));
    assert!((mid[0].3 - 1.080_2).abs() < 1e-4, "{mid:?}");
    // Whole: the same picture as no change at all.
    assert_eq!(
        t.clone()
            .grown_from(t.bare(), 1.0)
            .shapes(PaintMode::Flat, 20.0, 20.0),
        t.shapes(PaintMode::Flat, 20.0, 20.0)
    );
    // Two dots down to one: the top one shrinks over the first pop, then is an empty dot again.
    let before = vec![Some(vec![0, 0]), None];
    assert_eq!(
        t.clone().grown_from(before.clone(), 0.15).drawn(20.0, 20.0),
        vec![(0, 0, Some(0), 1.0), (0, 1, Some(0), 0.5)]
    );
    assert_eq!(
        t.clone().grown_from(before, 0.3).drawn(20.0, 20.0),
        vec![(0, 0, Some(0), 1.0), (0, 1, None, EMPTY_SCALE)]
    );
    // Columns that changed start left to right: the second changed column waits for the first.
    let two = Tally::new(
        vec![Some(vec![1.0]), Some(vec![1.0])],
        vec![rgb(A)],
        rgb(E),
        1,
    );
    let early = two.clone().grown_from(two.bare(), 0.25).drawn(20.0, 10.0);
    assert!(early[0].3 > 1.0 && early[1].2.is_none(), "{early:?}");
}

#[test]
fn the_lens_swells_the_dots_near_the_pointer_without_moving_or_touching_them() {
    let t = Tally::new(vec![Some(vec![2.0]); 5], vec![rgb(A)], rgb(E), 3).lens(Some((30.0, 25.0)));
    // 5 columns x 3 rows in 100 x 30: pitch 20 x 10; the pointer is on dot (1, 0).
    let drawn = t.drawn(100.0, 30.0);
    let at = |c: usize, r: usize| drawn.iter().find(|d| d.0 == c && d.1 == r).unwrap().3;
    assert_eq!(at(1, 0), 1.5);
    // One row up (10 px) of a 40 px reach: 0.5 x (1 - 1/16)^2 more.
    assert_eq!(at(1, 1), 1.0 + 0.5 * (15.0_f32 / 16.0).powi(2));
    assert_eq!(at(4, 2), EMPTY_SCALE, "an empty dot out of reach");
    // The dots stay where they were.
    let still = t.clone().lens(None);
    let centres = |t: &Tally| -> Vec<(f32, f32)> {
        t.shapes(PaintMode::Flat, 100.0, 30.0)
            .iter()
            .map(|s| match s {
                Figure::Dot { x, y, .. } => (*x, *y),
                other => panic!("{other:?}"),
            })
            .collect()
    };
    assert_eq!(centres(&t), centres(&still));
    // Swollen and mid-pop together, no dot reaches half the smaller pitch.
    let worst = t.clone().grown_from(t.bare(), 0.21).drawn(100.0, 30.0);
    for (c, r, _, scale) in worst {
        let (_, _, full) = t.dot(c, r, 100.0, 30.0);
        assert!(full * scale < 5.0, "({c}, {r}) at {scale}");
    }
}

#[test]
fn every_look_paints_inside_the_box_and_only_ascii_writes() {
    let t = Tally::new(
        (0..24)
            .map(|h| {
                (h > 3).then(|| vec![h as f32 % 7.0, (h % 3) as f32, (h % 11 == 0) as u8 as f32])
            })
            .collect(),
        kinds(),
        rgb(E),
        6,
    )
    .lit_last_column()
    .lens(Some((200.0, 40.0)));
    for look in PaintMode::ALL {
        let shapes = t.shapes(look, 480.0, 96.0);
        assert!(!shapes.is_empty(), "{look:?}");
        fx::inside(&shapes, 480.0, 96.0).unwrap_or_else(|e| panic!("{look:?}: {e}"));
        let text = shapes.iter().any(|s| matches!(s, Figure::Text { .. }));
        assert_eq!(text, look == PaintMode::Ascii, "{look:?}");
    }
    assert!(t.shapes(PaintMode::Flat, 0.0, 40.0).is_empty());
}

/// A colour as 0xRRGGBB, to sort and compare.
fn hex(c: Rgba) -> u32 {
    ((c.r * 255.0).round() as u32) << 16
        | ((c.g * 255.0).round() as u32) << 8
        | (c.b * 255.0).round() as u32
}

#[test]
fn ascii_writes_each_kind_in_its_own_glyph_and_ink_spread_across_the_box() {
    let t = Tally::new(
        vec![Some(vec![2.0, 0.0]), None, Some(vec![0.0, 1.0])],
        vec![rgb(A), rgb(B)],
        rgb(E),
        3,
    );
    let (cols, rows, _, line) = look::ascii_grid(400.0, 200.0, look::ASCII_SIZE);
    // Each column at the middle of its share of the grid's columns; its dots bottom up from the grid's last line.
    let col = |c: usize| ((c as f32 + 0.5) * cols as f32 / 3.0) as usize;
    let y = |r: usize| ((rows - 1 - r) as f32 * line).round() as i32;
    let mut cells: Vec<(usize, i32, char, u32)> = Vec::new();
    for figure in t.shapes(PaintMode::Ascii, 400.0, 200.0) {
        let Figure::Text {
            x, y, text, color, ..
        } = figure
        else {
            panic!("ASCII writes only text: {figure:?}")
        };
        assert_eq!(x, 0.0);
        for (i, ch) in text.chars().enumerate().filter(|(_, ch)| *ch != ' ') {
            cells.push((i, y.round() as i32, ch, hex(color)));
        }
    }
    cells.sort();
    let mut want = vec![
        (col(0), y(0), GLYPHS[0], A),
        (col(0), y(1), GLYPHS[0], A),
        (col(0), y(2), EMPTY_GLYPH, E),
        (col(2), y(0), GLYPHS[1], B),
        (col(2), y(1), EMPTY_GLYPH, E),
        (col(2), y(2), EMPTY_GLYPH, E),
    ];
    want.sort();
    assert_eq!(cells, want);
    assert_eq!(GLYPHS, ['o', '+', 'x', '#']);
    assert_eq!(EMPTY_GLYPH, '.');
}

#[test]
fn ascii_gives_a_fifth_kind_the_first_glyph_again_in_its_own_ink() {
    let t = Tally::new(
        vec![Some(vec![0.0, 0.0, 0.0, 0.0, 1.0])],
        vec![rgb(A), rgb(A), rgb(A), rgb(A), rgb(C)],
        rgb(E),
        1,
    );
    let texts: Vec<(String, u32)> = t
        .shapes(PaintMode::Ascii, 100.0, 40.0)
        .into_iter()
        .filter_map(|f| match f {
            Figure::Text { text, color, .. } => Some((text.trim().to_string(), hex(color))),
            _ => None,
        })
        .collect();
    assert_eq!(texts, vec![("o".to_string(), C)]);
}

#[test]
fn the_lens_follows_the_pointer_only_in_the_looks_whose_dots_it_swells() {
    let t = Tally::new(vec![Some(vec![2.0]); 5], vec![rgb(A)], rgb(E), 3);
    let swollen = t.clone().lens(Some((30.0, 25.0)));
    let shows: Vec<PaintMode> = PaintMode::ALL
        .into_iter()
        .filter(|&look| swollen.shapes(look, 100.0, 30.0) != t.shapes(look, 100.0, 30.0))
        .collect();
    let said: Vec<PaintMode> = PaintMode::ALL
        .into_iter()
        .filter(|&look| lens_shows(look))
        .collect();
    assert_eq!(said, shows);
    assert_eq!(
        said,
        vec![PaintMode::Flat, PaintMode::Dither, PaintMode::Crt]
    );
}

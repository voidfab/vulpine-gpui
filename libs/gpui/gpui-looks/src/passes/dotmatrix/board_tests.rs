//! The boards' builders and the grid's snap, on the CPU.

use super::*;

#[test]
fn a_board_clamps_and_ignores_cells_off_it() {
    let mut b = Board::new(3, 2);
    b.set(1, 1, 2.0);
    b.set(5, 0, 1.0);
    b.set(-1, 0, 1.0);
    assert_eq!(b.get(1, 1), 1.0);
    assert_eq!(b.get(9, 9), 0.0);
    assert_eq!(b.lit(), 1);
    let mut big = Board::new(4, 3);
    big.blit(&b, 2, 1);
    assert_eq!(big.get(3, 2), 1.0, "the blitted cell");
    assert_eq!(big.lit(), 1, "the board's edge drops the rest");
}

#[test]
fn quantize_rounds_to_its_steps() {
    assert_eq!(quantize(0.49, 1), 0.0);
    assert_eq!(quantize(0.51, 1), 1.0);
    assert_eq!(quantize(0.3, 5), 0.25);
    assert_eq!(quantize(0.9, 5), 1.0);
    assert_eq!(quantize(-1.0, 5), 0.0);
}

#[test]
fn a_sparkline_fills_from_the_bottom_with_a_part_lit_tip() {
    let b = sparkline(&[0.0, 0.5, 1.0, 0.25], 4);
    assert_eq!(b.cols(), 4);
    assert_eq!(b.get(0, 3), 0.0, "silence is dark");
    assert_eq!((b.get(1, 3), b.get(1, 2), b.get(1, 1)), (1.0, 1.0, 0.0));
    assert!(
        (0..4).all(|r| b.get(2, r) == 1.0),
        "full is the whole column"
    );
    assert_eq!(b.get(3, 3), 1.0);
    let tip = sparkline(&[0.6], 4).get(0, 1);
    assert!(
        tip > 0.3 && tip < 0.5,
        "the tip is lit by the remainder: {tip}"
    );
}

#[test]
fn bars_take_their_width_and_gap() {
    let b = bars(&[1.0, 0.5], 4, 3, 2);
    assert_eq!(b.cols(), 3 + 2 + 3);
    assert!((0..3).all(|c| b.get(c, 0) == 1.0));
    assert!(
        (3..5).all(|c| (0..4).all(|r| b.get(c, r) == 0.0)),
        "the gap is dark"
    );
    assert_eq!((b.get(5, 3), b.get(5, 0)), (1.0, 0.0));
}

#[test]
fn heat_cells_land_on_five_levels() {
    let values: Vec<f32> = (0..12).map(|i| i as f32 / 11.0).collect();
    let b = heat(&values, 4, 3, 5);
    for v in b.levels() {
        assert!(
            (v * 4.0 - (v * 4.0).round()).abs() < 1e-6,
            "{v} is one of five"
        );
    }
    assert_eq!((b.get(0, 0), b.get(3, 2)), (0.0, 1.0));
}

#[test]
fn a_history_keeps_the_newest_right_aligned_and_mirrored() {
    let levels: Vec<f32> = (0..80).map(|i| if i == 79 { 1.0 } else { 0.0 }).collect();
    let b = history(&levels, 64, 16);
    assert!(
        (0..16).all(|r| b.get(63, r) > 0.9),
        "the newest, full, on the right"
    );
    assert!(
        (0..63).all(|c| (0..16).all(|r| b.get(c, r) == 0.0)),
        "the older silence is dark"
    );
    let half = history(&[0.5], 8, 16);
    assert_eq!(half.get(7, 7), half.get(7, 8), "mirrored about the middle");
    assert!(half.get(7, 7) > 0.9 && half.get(7, 0) == 0.0);
    assert!(
        (0..7).all(|c| half.get(c, 7) == 0.0),
        "a short history starts at the right"
    );
}

#[test]
fn a_gauge_only_adds_dots_as_it_rises() {
    let (cols, rows, seed) = (22, 20, 7);
    let mut before = gauge(0.0, cols, rows, seed);
    assert_eq!(before.lit(), 0);
    for step in 1..=20 {
        let now = gauge(step as f32 / 20.0, cols, rows, seed);
        assert_eq!(now.lit(), (440 * step) / 20, "{step}");
        for (a, b) in before.levels().iter().zip(now.levels()) {
            assert!(*b >= *a, "a lit dot stays lit as the gauge rises");
        }
        before = now;
    }
    assert_ne!(
        gauge(0.5, cols, rows, 1),
        gauge(0.5, cols, rows, 2),
        "the seed shuffles"
    );
    let order = gauge_order(440, seed);
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..440).collect::<Vec<u32>>(), "every dot once");
}

#[test]
fn text_is_seven_rows_with_a_column_between_letters() {
    let b = text("idle");
    assert_eq!((b.cols(), b.rows()), (4 * 6 - 1, 7));
    assert!((0..7).all(|r| b.get(5, r) == 0.0), "the gap column");
    assert!(b.get(2, 0) == 1.0 && b.get(2, 3) == 1.0, "the I's stem");
}

#[test]
fn identity_glyphs_are_stable_and_distinct_per_session() {
    let ids: Vec<String> = (1..=12)
        .map(|i| format!("fixture-session-{i:02}"))
        .collect();
    let glyphs: Vec<Board> = ids.iter().map(|id| identity(id)).collect();
    for (i, g) in glyphs.iter().enumerate() {
        assert_eq!(g, &identity(&ids[i]), "the same id, the same glyph");
        assert_eq!((g.cols(), g.rows()), IDENTITY);
        assert!(
            g.lit() >= 8,
            "{}: a walk worth seeing ({} cells)",
            ids[i],
            g.lit()
        );
        for (j, h) in glyphs.iter().enumerate().skip(i + 1) {
            let differ = g
                .levels()
                .iter()
                .zip(h.levels())
                .filter(|(a, b)| (*a > &0.0) != (*b > &0.0))
                .count();
            assert!(
                differ >= 6,
                "{} and {} differ in {differ} cells",
                ids[i],
                ids[j]
            );
        }
    }
}

#[test]
fn a_snapped_grid_has_one_phase_at_every_zoom_and_a_loose_one_shimmers() {
    let mut loose_phases = 0;
    for percent in 70..=160 {
        let zoom = percent as f32 / 100.0;
        let snapped = Grid::new([13.3, 7.7], 14.0 * zoom, 2.0 * zoom, 2.0, Snap::Device);
        assert_eq!(snapped.pitch, snapped.pitch.round(), "{percent}%");
        assert!(snapped.dot >= 1.0 && snapped.dot <= snapped.pitch);
        let first = snapped.phase(0);
        assert!(
            (0..40).all(|i| snapped.phase(i) == first),
            "{percent}%: one phase"
        );
        let loose = Grid::new([13.3, 7.7], 14.0 * zoom, 2.0 * zoom, 2.0, Snap::Loose);
        let mut phases: Vec<u32> = (0..40).map(|i| (loose.phase(i) * 64.0) as u32).collect();
        phases.sort_unstable();
        phases.dedup();
        if phases.len() > 1 {
            loose_phases += 1;
        }
    }
    assert!(
        loose_phases > 60,
        "a loose grid's dots fall on many phases ({loose_phases} zooms)"
    );
}

#[test]
fn a_shape_ordered_reveal_lights_the_board_in_its_order() {
    use vulpine_gpui_motion::cellfx::{Fx, Spread};
    let mut full = Board::new(64, 16);
    for c in 0..64 {
        for r in 0..16 {
            full.set(c, r, 1.0);
        }
    }
    for shape in [Spread::radial(), Spread::spiral(), Spread::diamond()] {
        let fx = Fx::reveal(1.0, shape);
        assert_eq!(
            full.revealed(&fx, 0.0).lit(),
            0,
            "{shape:?}: dark at the start"
        );
        assert_eq!(
            full.revealed(&fx, fx.settles_at()),
            full,
            "{shape:?}: the board at its settle"
        );
        let half = full.revealed(&fx, 0.5);
        assert!(
            half.lit() > 0 && half.lit() < 64 * 16,
            "{shape:?}: part lit half way"
        );
    }
    // the radial reveal reaches the middle before a corner
    let mid = full.revealed(&Fx::reveal(1.0, Spread::radial()), 0.4);
    assert!(mid.get(32, 8) > mid.get(0, 0));
    // a board revealed keeps its own levels: a dim cell stays dim
    let mut dim = Board::new(4, 4);
    dim.set(1, 1, 0.3);
    let fx = Fx::reveal(1.0, Spread::diamond());
    assert_eq!(dim.revealed(&fx, 1.0).get(1, 1), 0.3);
}

#[test]
fn a_scaled_board_is_blocks_of_its_cells() {
    let word = text("HI");
    let big = word.scaled(2);
    assert_eq!((big.cols(), big.rows()), (word.cols() * 2, word.rows() * 2));
    assert_eq!(big.lit(), word.lit() * 4);
    assert_eq!(big.get(1, 1), word.get(0, 0));
}

#[test]
fn a_marquee_centres_its_word_on_a_glowing_ground() {
    let m = marquee("VULPINE", 2, 96, 20, 0.1);
    assert_eq!((m.cols(), m.rows()), (96, 20));
    let word = text("VULPINE").scaled(2);
    assert_eq!(
        m.lit(),
        word.lit(),
        "the letters, and nothing of the ground, at half or more"
    );
    assert_eq!(m.get(0, 0), 0.1, "the ground glows");
    // centred: the same dark margin left and right, to a cell
    let lit_cols: Vec<i32> = (0..96)
        .filter(|c| (0..20).any(|r| m.get(*c, r) >= 0.5))
        .collect();
    let (l, r) = (lit_cols[0], 95 - lit_cols[lit_cols.len() - 1]);
    assert!((l - r).abs() <= 1, "{l} vs {r}");
}

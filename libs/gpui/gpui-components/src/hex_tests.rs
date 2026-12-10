use super::*;
use vulpine_gpui_surface::hex::Orientation;

fn rgba(r: f32, g: f32, b: f32, a: f32) -> Rgba {
    Rgba { r, g, b, a }
}

const WHITE: Rgba = Rgba {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

fn layout() -> Layout {
    Layout::new(Orientation::Pointy, 10.0, (0.0, 0.0))
}

#[test]
fn every_paint_mode_has_a_word_and_a_key_that_reads_back() {
    for p in Paint::ALL {
        assert!(!p.word().is_empty());
        assert_eq!(Paint::from_key(p.key()), Some(p));
    }
    assert_eq!(Paint::from_key("nope"), None);
}

#[test]
fn flat_cells_of_one_color_share_one_batch_and_empty_cells_drop() {
    let cells: Vec<Cell> = Hex::ORIGIN
        .spiral(3)
        .into_iter()
        .map(|h| Cell::new(h, 0.9, WHITE))
        .collect();
    let m = marks(&cells, &layout(), Paint::Flat);
    assert_eq!(m.fills.len(), 1, "one color, one batch");
    assert_eq!(m.hexagons(), cells.len());
    assert_eq!(m.draws(), 1);
    let gone = [
        Cell::new(Hex::ORIGIN, 0.0, WHITE),
        Cell::new(Hex::new(1, 0), 1.0, rgba(1.0, 0.0, 0.0, 0.0)),
    ];
    assert_eq!(marks(&gone, &layout(), Paint::Flat).hexagons(), 0);
}

#[test]
fn colors_a_gradient_cannot_tell_apart_share_a_batch() {
    let a = Cell::new(Hex::ORIGIN, 1.0, rgba(0.5, 0.5, 0.5, 1.0));
    let b = Cell::new(Hex::new(1, 0), 1.0, rgba(0.501, 0.5, 0.5, 1.0));
    let c = Cell::new(Hex::new(2, 0), 1.0, rgba(0.6, 0.5, 0.5, 1.0));
    assert_eq!(marks(&[a, b, c], &layout(), Paint::Flat).fills.len(), 2);
}

#[test]
fn a_hexagon_s_corners_sit_at_its_scale() {
    let m = marks(
        &[Cell::new(Hex::ORIGIN, 0.5, WHITE)],
        &layout(),
        Paint::Flat,
    );
    for (x, y) in &m.fills[0].1 {
        assert!(((x * x + y * y).sqrt() - 5.0).abs() < 1e-3);
    }
}

#[test]
fn dither_lights_more_cells_as_coverage_rises_and_none_at_zero() {
    let cells = |v: f32| -> Vec<Cell> {
        Hex::ORIGIN
            .spiral(6)
            .into_iter()
            .map(|h| Cell::new(h, 1.0, rgba(v, v, v, 1.0)))
            .collect()
    };
    let lit = |v: f32| marks(&cells(v), &layout(), Paint::Dither).hexagons();
    assert_eq!(lit(0.0), 0);
    let (low, mid, high) = (lit(0.2), lit(0.5), lit(0.95));
    assert!(low < mid && mid < high, "{low} {mid} {high}");
    assert_eq!(lit(1.0), cells(1.0).len());
}

#[test]
fn bayer_thresholds_are_sixteen_distinct_steps_tiling_the_grid() {
    // A 4 x 4 block of rows and columns (offset coordinates) holds every step once.
    let at = |col: i32, row: i32| Hex::new(col - (row - (row & 1)) / 2, row);
    let mut seen: Vec<f32> = (0..4)
        .flat_map(|col| (0..4).map(move |row| threshold(at(col, row))))
        .collect();
    seen.sort_by(f32::total_cmp);
    seen.dedup();
    assert_eq!(seen.len(), 16);
    // The block tiles the plane: four columns along a row, four rows down a column.
    for (col, row) in [(0, 0), (1, 3), (-5, -2), (2, -7)] {
        assert_eq!(threshold(at(col, row)), threshold(at(col + 4, row)));
        assert_eq!(threshold(at(col, row)), threshold(at(col, row + 4)));
    }
}

#[test]
fn dots_draw_every_cell_dark_ones_too_in_four_steps() {
    let cells = [
        Cell::new(Hex::ORIGIN, 1.0, rgba(0.0, 0.0, 0.0, 1.0)),
        Cell::new(Hex::new(1, 0), 1.0, WHITE),
    ];
    let m = marks(&cells, &layout(), Paint::Dots);
    assert_eq!(m.dots.len(), 2);
    assert_eq!(m.hexagons(), 0);
    assert_eq!(m.dots[0].2, LED_OFF);
    assert!(m.dots[1].2.r > 0.9);
}

#[test]
fn stagger_moves_early_cells_first_and_ends_with_every_cell_done() {
    assert_eq!(stagger(0.0, 0.0, 0.6), 0.0);
    assert!(stagger(0.0, 0.3, 0.6) > stagger(1.0, 0.3, 0.6));
    assert_eq!(stagger(1.0, 1.0, 0.6), 1.0);
    assert_eq!(stagger(0.5, 1.0, 0.99), 1.0);
    for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
        assert_eq!(stagger(0.3, t, 0.0), t, "no spread: all together");
    }
}

#[test]
fn eases_start_at_zero_end_at_one_and_rise() {
    for f in [ease_out, ease_in_out] {
        assert_eq!(f(0.0), 0.0);
        assert!((f(1.0) - 1.0).abs() < 1e-6);
        let mut last = 0.0;
        for i in 1..=20 {
            let v = f(i as f32 / 20.0);
            assert!(v >= last);
            last = v;
        }
    }
}

#[test]
fn a_ripple_peaks_at_its_front_and_fades_with_age() {
    let at_front = ripple(3.0, 1.0, 3.0, 1.0);
    assert!(at_front > ripple(0.0, 1.0, 3.0, 1.0));
    assert!(at_front > ripple(6.0, 1.0, 3.0, 1.0));
    assert!(ripple(6.0, 2.0, 3.0, 1.0) < at_front, "older is fainter");
    assert_eq!(ripple(0.0, -0.1, 3.0, 1.0), 0.0);
}

#[test]
fn ramps_hit_their_stops_and_mixes_their_ends() {
    let (a, b) = (rgba(0.0, 0.0, 0.0, 1.0), WHITE);
    let close = |x: Rgba, y: Rgba| (x.r - y.r).abs() + (x.g - y.g).abs() + (x.b - y.b).abs() < 0.01;
    assert!(close(mix(a, b, 0.0), a));
    assert!(close(mix(a, b, 1.0), b));
    let stops = [a, rgba(0.9, 0.2, 0.1, 1.0), b];
    assert!(close(ramp(&stops, 0.5), stops[1]));
    assert!(close(ramp(&stops, 1.0), b));
    assert_eq!(ramp(&[], 0.5).a, 0.0);
    assert!(close(ramp(&[b], 0.2), b));
}

#[test]
fn a_meter_fills_cells_in_order_with_one_partial() {
    assert_eq!(meter(4, 0.0), vec![0.0; 4]);
    assert_eq!(meter(4, 1.0), vec![1.0; 4]);
    let m = meter(4, 0.6);
    assert_eq!(m[0], 1.0);
    assert_eq!(m[1], 1.0);
    assert!((m[2] - 0.4).abs() < 1e-5);
    assert_eq!(m[3], 0.0);
}

#[test]
fn a_badge_outline_has_pointed_ends_and_flat_sides_inside_its_box() {
    let o = badge_outline((10.0, 20.0, 100.0, 30.0), 1.0);
    assert_eq!(o[0].0, 11.0);
    assert_eq!(o[3].0, 109.0);
    assert_eq!(o[1].1, o[2].1);
    assert_eq!(o[4].1, o[5].1);
    for (x, y) in o {
        assert!((11.0..=109.0).contains(&x) && (21.0..=49.0).contains(&y));
    }
}

use super::*;

fn grid(orientation: Orientation) -> Layout {
    Layout::new(orientation, 10.0, (100.0, 50.0))
}

#[test]
fn cube_coordinates_sum_to_zero_and_length_is_half_the_abs_sum() {
    for hex in Hex::ORIGIN.spiral(4) {
        assert_eq!(hex.q + hex.r + hex.s(), 0, "{hex:?}");
    }
    assert_eq!(Hex::new(3, -1).length(), 3);
    assert_eq!(Hex::new(-2, -2).length(), 4);
    assert_eq!(Hex::new(1, -3).distance(Hex::new(-2, 1)), 4);
}

#[test]
fn neighbors_are_one_step_away_and_distinct() {
    let c = Hex::new(2, -5);
    let n = c.neighbors();
    for (i, h) in n.iter().enumerate() {
        assert_eq!(c.distance(*h), 1);
        assert_eq!(c.neighbor(i), *h);
        assert_eq!(c.neighbor(i + 6), *h, "direction wraps modulo six");
    }
    let mut sorted = n.to_vec();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 6);
}

#[test]
fn six_turns_come_back_and_left_undoes_right() {
    let h = Hex::new(3, -1);
    let mut turned = h;
    for _ in 0..6 {
        turned = turned.rotate_left();
        assert_eq!(turned.length(), h.length(), "a turn keeps the distance");
    }
    assert_eq!(turned, h);
    assert_eq!(h.rotate_left().rotate_right(), h);
}

#[test]
fn rings_hold_six_r_cells_all_at_r_and_spirals_count_one_plus_three_r_r1() {
    let c = Hex::new(-1, 2);
    assert_eq!(c.ring(0), vec![c]);
    for r in 1..6u32 {
        let ring = c.ring(r);
        assert_eq!(ring.len(), 6 * r as usize);
        assert!(ring.iter().all(|h| h.distance(c) == r as i32));
        for pair in ring.windows(2) {
            assert_eq!(pair[0].distance(pair[1]), 1, "a ring walks cell to cell");
        }
    }
    for r in 0..6u32 {
        let spiral = c.spiral(r);
        assert_eq!(spiral.len(), (1 + 3 * r * (r + 1)) as usize);
        let mut sorted = spiral.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), spiral.len(), "no cell twice");
        for pair in spiral.windows(2) {
            assert!(pair[0].distance(c) <= pair[1].distance(c), "center outward");
        }
    }
}

#[test]
fn a_line_is_distance_plus_one_contiguous_cells_with_both_ends() {
    let (a, b) = (Hex::new(-3, 1), Hex::new(4, -2));
    let line = a.line_to(b);
    assert_eq!(line.len() as i32, a.distance(b) + 1);
    assert_eq!(line.first(), Some(&a));
    assert_eq!(line.last(), Some(&b));
    for pair in line.windows(2) {
        assert_eq!(pair[0].distance(pair[1]), 1);
    }
    assert_eq!(a.line_to(a), vec![a]);
}

#[test]
fn rounding_keeps_the_cube_constraint_and_picks_the_nearest_cell() {
    assert_eq!(FracHex::new(0.1, 0.1).round(), Hex::ORIGIN);
    assert_eq!(FracHex::new(0.9, -0.1).round(), Hex::new(1, 0));
    // A point near a three-cell corner still lands in a real cell.
    let h = FracHex::new(0.34, 0.33).round();
    assert_eq!(h.q + h.r + h.s(), 0);
    assert!(h.length() <= 1);
}

#[test]
fn centers_round_trip_through_pixels_for_both_orientations() {
    for o in [Orientation::Pointy, Orientation::Flat] {
        let layout = grid(o);
        for hex in Hex::new(2, -1).spiral(5) {
            let (x, y) = layout.center(hex);
            assert_eq!(layout.cell_at(x, y), hex, "{o:?} {hex:?}");
            // Anywhere well inside the cell maps back to it too.
            let (dx, dy) = layout.corner_offset(2, 0.8);
            assert_eq!(layout.cell_at(x + dx, y + dy), hex, "{o:?} near a corner");
        }
    }
}

#[test]
fn corners_sit_at_the_size_and_neighbors_share_an_edge() {
    let layout = grid(Orientation::Pointy);
    let c = layout.corners(Hex::ORIGIN, 1.0);
    let (cx, cy) = layout.center(Hex::ORIGIN);
    for (x, y) in c {
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        assert!((d - 10.0).abs() < 1e-3, "corner at {d}");
    }
    // Pointy tops: corner 4 is straight up (-y) ... and the east neighbor shares two corners with the origin.
    let east = layout.corners(Hex::new(1, 0), 1.0);
    let shared = c
        .iter()
        .filter(|p| {
            east.iter()
                .any(|q| (p.0 - q.0).abs() < 1e-3 && (p.1 - q.1).abs() < 1e-3)
        })
        .count();
    assert_eq!(shared, 2);
    let (px, py) = layout.pitch();
    assert!((px - 10.0 * SQRT3).abs() < 1e-3 && (py - 15.0).abs() < 1e-3);
}

#[test]
fn covering_tiles_a_rectangle_with_no_gap_and_nothing_far_outside() {
    for o in [Orientation::Pointy, Orientation::Flat] {
        let layout = Layout::new(o, 12.0, (0.0, 0.0));
        let rect = (-50.0, 20.0, 300.0, 180.0);
        let cells = layout.covering(rect);
        assert!(!cells.is_empty());
        // Every sample point in the rectangle is inside a covered cell.
        for i in 0..=30 {
            for j in 0..=18 {
                let (x, y) = (
                    rect.0 + rect.2 * i as f32 / 30.0,
                    rect.1 + rect.3 * j as f32 / 18.0,
                );
                assert!(
                    cells.contains(&layout.cell_at(x, y)),
                    "{o:?} gap at {x},{y}"
                );
            }
        }
        for c in &cells {
            let (x, y) = layout.center(*c);
            assert!(
                x > rect.0 - 13.0
                    && x < rect.0 + rect.2 + 13.0
                    && y > rect.1 - 13.0
                    && y < rect.1 + rect.3 + 13.0
            );
        }
    }
    assert!(Layout::new(Orientation::Pointy, 5.0, (0.0, 0.0))
        .covering((0.0, 0.0, 0.0, 10.0))
        .is_empty());
}

#[test]
fn binning_counts_every_finite_point_once_in_the_cell_under_it() {
    let layout = grid(Orientation::Pointy);
    let (x, y) = layout.center(Hex::new(1, 1));
    let points = vec![(x, y), (x + 1.0, y - 1.0), (100.0, 50.0), (f32::NAN, 0.0)];
    let bins = bin(&layout, points);
    assert_eq!(bins.get(&Hex::new(1, 1)), Some(&2));
    assert_eq!(bins.get(&Hex::ORIGIN), Some(&1));
    assert_eq!(bins.values().sum::<u32>(), 3, "the NaN point is dropped");
}

#[test]
fn reveal_orders_span_zero_to_one_and_mean_what_they_say() {
    let layout = grid(Orientation::Pointy);
    let cells = Hex::ORIGIN.spiral(4);
    let d = reveal::by_distance(&cells, Hex::ORIGIN);
    assert_eq!(d[0], 0.0);
    assert!(d.iter().all(|v| (0.0..=1.0).contains(v)));
    assert_eq!(d.iter().copied().fold(0.0, f32::max), 1.0);

    let s = reveal::sweep(&cells, &layout, 0.0);
    let west = cells.iter().position(|c| *c == Hex::new(-4, 0)).unwrap();
    let east = cells.iter().position(|c| *c == Hex::new(4, 0)).unwrap();
    assert!(s[west] < s[east], "left to right");
    assert!(s.iter().all(|v| (0.0..=1.0).contains(v)));

    let n1 = reveal::noise(&cells, 7);
    assert_eq!(n1, reveal::noise(&cells, 7), "stable");
    assert_ne!(n1, reveal::noise(&cells, 8), "the seed matters");
    assert!(n1.iter().all(|v| (0.0..1.0).contains(v)));

    let c = reveal::clockwise(&cells, &layout, Hex::ORIGIN);
    let up = cells.iter().position(|h| *h == Hex::new(2, -4)).unwrap();
    let right = cells.iter().position(|h| *h == Hex::new(4, 0)).unwrap();
    assert!(c[up] < c[right], "twelve o'clock before three");
}

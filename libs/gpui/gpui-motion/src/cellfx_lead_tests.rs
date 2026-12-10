//! The eyes-first reveal's properties. A lead mask (the eyes) is lit whole before any other cell begins; the rest
//! follow in rings out from the lead's centroid; every cell is off at the start, on at the end and never dims; an empty
//! mask is the plain radial order; and the reveal settles at a closed-form time, so a host asks for no frame after it.

use super::*;

/// Two eyes, each a short run of cells, a third of the way down: the ASCII face's lead.
fn eyes(grid: Grid) -> Vec<bool> {
    let (cols, rows) = (f32::from(grid.cols), f32::from(grid.rows));
    (0..grid.cells())
        .map(|i| {
            let (x, y) = (
                (i % usize::from(grid.cols)) as f32 + 0.5,
                (i / usize::from(grid.cols)) as f32 + 0.5,
            );
            let row = (y - 0.4 * rows).abs() < 0.6_f32.max(rows * 0.04);
            let left = (x - 0.33 * cols).abs() < (0.07 * cols).max(0.6);
            let right = (x - 0.67 * cols).abs() < (0.07 * cols).max(0.6);
            row && (left || right)
        })
        .collect()
}

fn grids() -> Vec<Grid> {
    [(32, 16), (30, 15), (24, 24), (7, 3), (64, 16), (3, 3)]
        .iter()
        .flat_map(|&(c, r)| [Grid::terminal(c, r), Grid::square(c, r)])
        .collect()
}

const SHARES: [f32; 4] = [0.0, 0.12, 0.3, 0.9];
const BANDS: [f32; 4] = [0.0, 0.05, BAND, 0.6];

fn steps() -> impl Iterator<Item = f32> {
    (0..=2000).map(|k| k as f32 / 2000.0)
}

#[test]
fn every_lead_cell_is_lit_before_any_other_cell() {
    for grid in grids() {
        let mask = eyes(grid);
        assert!(mask.iter().any(|m| *m), "{grid:?} has eyes");
        assert!(mask.iter().any(|m| !*m), "{grid:?} has a rest");
        for share in SHARES {
            for band in BANDS {
                let order = Order::lead(&mask, grid, share, band);
                let mut eyes_alone = false;
                // The sampled steps, and the closed-form moment the lead is lit alone (a window narrower than a step).
                for t in steps().chain([order.lead_lit()]) {
                    let lead_lit = (0..grid.cells())
                        .filter(|i| mask[*i])
                        .all(|i| order.alpha(i, t) == 1.0);
                    let rest_dark = (0..grid.cells())
                        .filter(|i| !mask[*i])
                        .all(|i| order.alpha(i, t) == 0.0);
                    assert!(
                        rest_dark || lead_lit,
                        "{grid:?} share {share} band {band} t {t}: a cell outside the lead began before the lead was lit"
                    );
                    eyes_alone |= lead_lit && rest_dark;
                }
                assert!(
                    eyes_alone,
                    "{grid:?} share {share} band {band}: no moment shows the lead alone"
                );
            }
        }
    }
}

#[test]
fn the_rest_follows_rings_out_from_the_leads_centroid() {
    for grid in grids() {
        let mask = eyes(grid);
        let cols = usize::from(grid.cols);
        let centre = |i: usize| center_of(grid, (i % cols) as u16, (i / cols) as u16);
        let lead: Vec<usize> = (0..grid.cells()).filter(|i| mask[*i]).collect();
        let n = lead.len() as f32;
        let c = lead.iter().fold((0.0, 0.0), |(sx, sy), i| {
            let p = centre(*i);
            (sx + p.0 / n, sy + p.1 / n)
        });
        let dist = |i: usize| {
            let p = centre(i);
            euclid(p.0 - c.0, p.1 - c.1)
        };
        let order = Order::lead(&mask, grid, 0.12, BAND);
        for group in [true, false] {
            let cells: Vec<usize> = (0..grid.cells()).filter(|i| mask[*i] == group).collect();
            for a in &cells {
                for b in &cells {
                    if dist(*a) + 1e-4 < dist(*b) {
                        assert!(
                            order.places()[*a] <= order.places()[*b],
                            "{grid:?}: cell {a} is nearer the centroid than {b} but comes later"
                        );
                    }
                }
            }
        }
        let lead_last = lead.iter().map(|i| order.places()[*i]).fold(0.0, f32::max);
        assert!(
            lead_last <= 0.12 + 1e-6,
            "{grid:?}: the lead spans its share"
        );
    }
}

#[test]
fn a_lead_order_is_off_at_the_start_on_at_the_end_and_never_dims() {
    for grid in grids() {
        let mask = eyes(grid);
        for share in SHARES {
            for band in BANDS {
                let order = Order::lead(&mask, grid, share, band);
                assert_eq!(order.places().len(), grid.cells());
                for i in 0..grid.cells() {
                    assert_eq!(order.alpha(i, 0.0), 0.0);
                    assert_eq!(order.alpha(i, 1.0), 1.0);
                    let mut last = 0.0;
                    for t in steps() {
                        let a = order.alpha(i, t);
                        assert!(a >= last, "{grid:?} cell {i} dimmed at t {t}");
                        last = a;
                    }
                }
            }
        }
    }
}

#[test]
fn the_lead_is_lit_at_a_closed_form_progress() {
    for grid in grids() {
        let mask = eyes(grid);
        for share in SHARES {
            for band in BANDS {
                let order = Order::lead(&mask, grid, share, band);
                let t = order.lead_lit();
                assert!((0.0..1.0).contains(&t), "{t}");
                for (i, lead) in mask.iter().enumerate() {
                    if *lead {
                        assert_eq!(order.alpha(i, t), 1.0, "{grid:?} lead cell {i} at {t}");
                    } else {
                        assert_eq!(order.alpha(i, t), 0.0, "{grid:?} cell {i} at {t}");
                    }
                }
            }
        }
    }
}

#[test]
fn an_empty_mask_is_the_radial_order_from_the_middle() {
    for grid in grids() {
        let order = Order::lead(&[], grid, 0.2, BAND);
        let radial = Order::of(&Spread::radial(), grid);
        assert_eq!(order.places(), radial.places(), "{grid:?}");
        assert_eq!(order.lead_lit(), 0.0);
        let none = vec![false; grid.cells()];
        assert_eq!(
            Order::lead(&none, grid, 0.2, BAND).places(),
            radial.places()
        );
    }
}

#[test]
fn a_mask_shorter_or_longer_than_the_grid_is_padded_or_cut() {
    let grid = Grid::terminal(8, 4);
    let mut mask = eyes(grid);
    let whole = Order::lead(&mask, grid, 0.1, BAND);
    mask.extend([true; 40]);
    assert_eq!(Order::lead(&mask, grid, 0.1, BAND), whole);
    let short: Vec<bool> = eyes(grid).into_iter().take(12).collect();
    assert_eq!(
        Order::lead(&short, grid, 0.1, BAND).places().len(),
        grid.cells()
    );
}

#[test]
fn a_shapes_order_is_its_cell_alpha() {
    for grid in grids() {
        for shape in [
            Spread::radial(),
            Spread::spiral(),
            Spread::sweep(Edge::Top),
            Spread::shuffle(9),
        ] {
            let order = Order::of(&shape, grid);
            let cols = usize::from(grid.cols);
            for i in 0..grid.cells() {
                for t in [0.0, 0.2, 0.5, 0.77, 1.0] {
                    assert_eq!(
                        order.alpha(i, t),
                        cell_alpha(&shape, t, grid, (i % cols) as u16, (i / cols) as u16)
                    );
                }
            }
        }
    }
}

#[test]
fn the_eyes_first_reveal_settles_in_closed_form() {
    let grid = Grid::terminal(32, 16);
    let mask = eyes(grid);
    let order = Order::lead(&mask, grid, 0.1, BAND);
    let fx = Fx::ordered(0.9, order.clone(), Op::Reveal);
    assert_eq!(fx.settles_at(), 0.9);
    assert_eq!(
        Fx::Seq(vec![fx.clone(), Fx::reveal(0.5, Spread::radial())]).settles_at(),
        1.4
    );
    assert_eq!(Fx::Delay(0.25, Box::new(fx.clone())).settles_at(), 1.15);
    assert_eq!(Fx::PingPong(Box::new(fx.clone())).settles_at(), 1.8);
    assert_eq!(fx.wake(0.0), Wake::Frame);
    assert_eq!(fx.wake(0.899), Wake::Frame);
    assert_eq!(fx.wake(0.9), Wake::Idle);
    assert_eq!(fx.wake(60.0), Wake::Idle);

    let start = vec![0.8; grid.cells()];
    let mut levels = start.clone();
    fx.apply(0.0, &mut levels, grid);
    assert!(levels.iter().all(|l| *l == 0.0), "dark at the start");
    let mut levels = start.clone();
    fx.apply(0.9, &mut levels, grid);
    assert_eq!(levels, start, "the board as it is once settled");

    // Part-way, on the effect's own curve: the eyes are lit at the time the easing reaches lead_lit, the rest dark.
    let eased = Fx::Ordered {
        secs: 1.0,
        easing: Easing::Linear,
        order: std::sync::Arc::new(order.clone()),
        op: Op::Reveal,
    };
    let mut levels = vec![1.0; grid.cells()];
    eased.apply(f64::from(order.lead_lit()), &mut levels, grid);
    for (i, l) in levels.iter().enumerate() {
        assert_eq!(*l, if mask[i] { 1.0 } else { 0.0 }, "cell {i}");
    }
    assert_eq!(
        fx.clone().eased(Easing::Linear),
        Fx::ordered(0.9, order, Op::Reveal).eased(Easing::Linear)
    );
}

/// (Finding 2): with a large share or a wide band the rest must still come in rings, never all at once. At every share
/// and band (a band of 1 too) the rest's places span at least a fifth of the order, and a cell nearer the lead's
/// centroid always comes strictly earlier than one farther out.
#[test]
fn the_rings_keep_their_order_at_the_extremes() {
    for grid in grids() {
        let mask = eyes(grid);
        let cols = usize::from(grid.cols);
        let lead: Vec<usize> = (0..grid.cells()).filter(|i| mask[*i]).collect();
        let n = lead.len() as f32;
        let at = |i: usize| center_of(grid, (i % cols) as u16, (i / cols) as u16);
        let c = lead.iter().fold((0.0, 0.0), |(sx, sy), i| {
            let p = at(*i);
            (sx + p.0 / n, sy + p.1 / n)
        });
        let dist = |i: usize| {
            let p = at(i);
            euclid(p.0 - c.0, p.1 - c.1)
        };
        let rest: Vec<usize> = (0..grid.cells()).filter(|i| !mask[*i]).collect();
        for share in SHARES {
            for band in BANDS.into_iter().chain([1.0]) {
                let order = Order::lead(&mask, grid, share, band);
                let places: Vec<f32> = rest.iter().map(|i| order.places()[*i]).collect();
                let span = places.iter().copied().fold(f32::MIN, f32::max)
                    - places.iter().copied().fold(f32::MAX, f32::min);
                let far = rest.iter().map(|i| dist(*i)).fold(0.0, f32::max);
                let near = rest.iter().map(|i| dist(*i)).fold(f32::MAX, f32::min);
                if far - near > 1e-3 {
                    assert!(
                        span >= 0.2,
                        "{grid:?} share {share} band {band}: the rings collapse (span {span})"
                    );
                }
                for a in &rest {
                    for b in &rest {
                        if dist(*a) + 1e-3 < dist(*b) {
                            assert!(
                                order.places()[*a] < order.places()[*b],
                                "{grid:?} share {share} band {band}: cell {a} is nearer but not earlier than {b}"
                            );
                        }
                    }
                }
            }
        }
    }
}

//! Cellfx's properties. Every shape on every size and both aspects: each cell off at t = 0, on at t = 1, never dimmer
//! for a later t; the shuffle is the hand-over's Feistel order, every cell once; the combinators' closed-form settle;
//! the same seed draws the same frames; 0 frames once settled.

use super::*;

const SIZES: [(u16, u16); 7] = [(1, 1), (1, 7), (7, 1), (2, 2), (5, 3), (64, 16), (160, 48)];

fn shapes() -> Vec<Spread> {
    vec![
        Spread::radial(),
        Spread::Radial {
            center: (0.0, 1.0),
            band: 0.05,
        },
        Spread::spiral(),
        Spread::Spiral {
            center: (0.3, 0.7),
            arms: 5,
            band: 0.4,
        },
        Spread::diamond(),
        Spread::diagonal(Corner::TopLeft),
        Spread::diagonal(Corner::BottomRight),
        Spread::checker(1),
        Spread::checker(4),
        Spread::wave(),
        Spread::Wave {
            freq: 3.0,
            amp: 1.0,
            band: 0.0,
        },
        Spread::sweep(Edge::Left),
        Spread::sweep(Edge::Right),
        Spread::sweep(Edge::Top),
        Spread::sweep(Edge::Bottom),
        Spread::shuffle(7),
        Spread::shuffle(0x5f0c_0de5).with_band(0.3),
    ]
}

fn grids() -> Vec<Grid> {
    SIZES
        .iter()
        .flat_map(|&(c, r)| [Grid::square(c, r), Grid::terminal(c, r)])
        .collect()
}

fn cells(grid: Grid) -> impl Iterator<Item = (u16, u16)> {
    (0..grid.rows).flat_map(move |y| (0..grid.cols).map(move |x| (x, y)))
}

#[test]
fn every_cell_is_off_at_the_start_and_on_at_the_end() {
    for shape in shapes() {
        for grid in grids() {
            for (x, y) in cells(grid) {
                assert_eq!(
                    cell_alpha(&shape, 0.0, grid, x, y),
                    0.0,
                    "{shape:?} {grid:?} ({x}, {y}) at 0"
                );
                assert_eq!(
                    cell_alpha(&shape, 1.0, grid, x, y),
                    1.0,
                    "{shape:?} {grid:?} ({x}, {y}) at 1"
                );
                let p = place(&shape, grid, x, y);
                assert!((0.0..=1.0).contains(&p), "{shape:?} {grid:?} place {p}");
            }
        }
    }
}

#[test]
fn no_cell_dims_as_the_progress_rises() {
    for shape in shapes() {
        for grid in grids() {
            for (x, y) in cells(grid) {
                let mut last = 0.0;
                for k in 0..=64 {
                    let a = cell_alpha(&shape, k as f32 / 64.0, grid, x, y);
                    assert!(
                        a >= last,
                        "{shape:?} {grid:?} ({x}, {y}): {a} after {last} at step {k}"
                    );
                    assert!((0.0..=1.0).contains(&a));
                    last = a;
                }
            }
        }
    }
}

#[test]
fn a_progress_outside_the_range_is_held_at_its_end() {
    let grid = Grid::square(8, 4);
    for shape in shapes() {
        assert_eq!(cell_alpha(&shape, -3.0, grid, 3, 2), 0.0);
        assert_eq!(cell_alpha(&shape, f32::NAN, grid, 3, 2), 0.0);
        assert_eq!(cell_alpha(&shape, 7.0, grid, 3, 2), 1.0);
    }
    assert_eq!(
        place(&Spread::radial(), grid, 8, 0),
        1.0,
        "past the grid: last"
    );
}

#[test]
fn the_shuffle_is_the_feistel_order_every_cell_once() {
    for &(c, r) in &SIZES {
        let grid = Grid::square(c, r);
        let n = grid.cells() as u32;
        let ranks = ranks(&Spread::shuffle(0x5f0c_0de5), grid);
        let feistel_order: Vec<u32> = (0..n).map(|i| feistel(i, n, 0x5f0c_0de5)).collect();
        assert_eq!(ranks, feistel_order, "{c} x {r}");
        let mut seen = ranks.clone();
        seen.sort_unstable();
        assert_eq!(seen, (0..n).collect::<Vec<_>>(), "a permutation: {c} x {r}");
        // a hard edge: no two cells share a place, so no two turn at once
        let mut places: Vec<f32> = cells(grid)
            .map(|(x, y)| place(&Spread::shuffle(0x5f0c_0de5), grid, x, y))
            .collect();
        places.sort_by(f32::total_cmp);
        assert!(places.windows(2).all(|w| w[0] < w[1]), "{c} x {r}");
    }
}

#[test]
fn every_order_ranks_each_cell_once() {
    for shape in shapes() {
        for grid in grids() {
            let mut r = ranks(&shape, grid);
            r.sort_unstable();
            assert_eq!(
                r,
                (0..grid.cells() as u32).collect::<Vec<_>>(),
                "{shape:?} {grid:?}"
            );
        }
    }
}

#[test]
fn rings_are_round_on_the_grids_own_aspect() {
    // four columns across and two terminal rows down are the same distance from the middle
    let terminal = Grid::terminal(41, 21);
    let across = place(&Spread::radial(), terminal, 24, 10);
    let down = place(&Spread::radial(), terminal, 20, 12);
    assert!((across - down).abs() < 1e-5, "{across} vs {down}");
    let square = Grid::square(41, 21);
    assert!(place(&Spread::radial(), square, 20, 12) < place(&Spread::radial(), square, 24, 10));
    // the middle first, a corner last
    assert!(place(&Spread::radial(), square, 20, 10) < 0.05);
    assert!(place(&Spread::radial(), square, 0, 0) > 0.95);
    assert!(place(&Spread::diamond(), square, 40, 20) > 0.95);
    assert!(place(&Spread::sweep(Edge::Left), square, 0, 5) == 0.0);
    assert!(place(&Spread::sweep(Edge::Left), square, 40, 5) == 1.0);
}

#[test]
fn the_combinators_settle_in_closed_form() {
    let a = Fx::reveal(1.25, Spread::radial());
    let b = Fx::hide(0.5, Spread::spiral());
    let c = Fx::reveal(2.0, Spread::diamond());
    assert_eq!(a.settles_at(), 1.25);
    assert_eq!(
        Fx::Seq(vec![a.clone(), b.clone(), c.clone()]).settles_at(),
        3.75
    );
    assert_eq!(
        Fx::Par(vec![a.clone(), b.clone(), c.clone()]).settles_at(),
        2.0
    );
    assert_eq!(a.clone().ping_pong().settles_at(), 2.5);
    assert_eq!(b.clone().delayed(0.75).settles_at(), 1.25);
    let nested = Fx::Seq(vec![
        Fx::Par(vec![a.clone(), b.clone().delayed(1.0)]),
        c.clone().ping_pong(),
    ]);
    assert_eq!(nested.settles_at(), 1.5 + 4.0);
    assert_eq!(Fx::Seq(vec![]).settles_at(), 0.0);
    assert_eq!(Fx::Par(vec![]).settles_at(), 0.0);
    assert_eq!(Fx::reveal(-1.0, Spread::radial()).settles_at(), 0.0);
}

fn run(fx: &Fx, now: f64, grid: Grid) -> Vec<f32> {
    let mut levels = vec![1.0; grid.cells()];
    fx.apply(now, &mut levels, grid);
    levels
}

#[test]
fn a_sequence_runs_one_effect_at_a_time_and_ends_on_the_last() {
    let grid = Grid::square(64, 16);
    let seq = Fx::Seq(vec![
        Fx::reveal(1.0, Spread::radial()),
        Fx::hide(1.0, Spread::spiral()),
        Fx::reveal(1.0, Spread::diamond()),
    ]);
    assert!(
        run(&seq, 0.0, grid).iter().all(|v| *v == 0.0),
        "dark at the start"
    );
    assert!(
        run(&seq, 1.0, grid).iter().all(|v| *v == 1.0),
        "revealed: the hide at its start"
    );
    assert!(run(&seq, 1.99999, grid).iter().all(|v| *v < 0.01), "hidden");
    let mid = run(&seq, 2.5, grid);
    assert!(
        mid.contains(&0.0) && mid.contains(&1.0),
        "the diamond half way"
    );
    assert!(
        run(&seq, 3.0, grid).iter().all(|v| *v == 1.0),
        "on at its settle"
    );
    assert!(
        run(&seq, 99.0, grid).iter().all(|v| *v == 1.0),
        "held at the last one's end"
    );
}

#[test]
fn a_ping_pong_ends_where_it_started_and_a_delay_holds_its_start() {
    let grid = Grid::terminal(32, 9);
    let there = Fx::hide(0.8, Spread::wave()).ping_pong();
    assert!(run(&there, 0.0, grid).iter().all(|v| *v == 1.0));
    assert!(
        run(&there, 0.8, grid).iter().all(|v| *v == 0.0),
        "hidden at the turn"
    );
    assert_eq!(
        run(&there, 0.4, grid),
        run(&there, 1.2, grid),
        "the way back mirrors the way there"
    );
    assert!(
        run(&there, 1.6, grid).iter().all(|v| *v == 1.0),
        "back where it started"
    );
    let later = Fx::reveal(1.0, Spread::radial()).delayed(0.5);
    assert!(
        run(&later, 0.3, grid).iter().all(|v| *v == 0.0),
        "held at its start"
    );
    assert_eq!(
        run(&later, 1.0, grid),
        run(&Fx::reveal(1.0, Spread::radial()), 0.5, grid)
    );
    // in parallel both apply over the same cells: a reveal under a hide that has finished is dark
    let both = Fx::Par(vec![
        Fx::reveal(1.0, Spread::radial()),
        Fx::hide(0.5, Spread::sweep(Edge::Top)),
    ]);
    assert!(run(&both, 1.0, grid).iter().all(|v| *v == 0.0));
}

#[test]
fn the_same_seed_draws_the_same_frames() {
    let grid = Grid::square(160, 48);
    let fx = |seed| {
        Fx::Seq(vec![
            Fx::reveal(1.0, Spread::shuffle(seed).with_band(0.1)),
            Fx::hide(1.0, Spread::spiral()),
        ])
    };
    for now in [0.1, 0.37, 0.5, 0.9, 1.4] {
        assert_eq!(run(&fx(42), now, grid), run(&fx(42), now, grid), "at {now}");
    }
    assert_ne!(
        run(&fx(42), 0.5, grid),
        run(&fx(43), 0.5, grid),
        "another seed, another order"
    );
}

#[test]
fn a_glint_lights_its_front_and_settles_on_the_level() {
    let grid = Grid::square(40, 10);
    let glint = Fx::timed(1.0, Spread::sweep(Edge::Left), Op::Glint { peak: 0.9 });
    let mut dark = vec![0.0; grid.cells()];
    glint.apply(0.5, &mut dark, grid);
    assert!(
        dark.iter().any(|v| *v > 0.5),
        "the front lights a dark board"
    );
    assert!(run(&glint, 0.0, grid).iter().all(|v| *v == 0.0));
    assert!(run(&glint, 1.0, grid).iter().all(|v| *v == 1.0));
    let mut dark = vec![0.0; grid.cells()];
    glint.apply(1.0, &mut dark, grid);
    assert!(dark.iter().all(|v| *v == 0.0), "and leaves it dark");
}

#[test]
fn nothing_is_asked_after_it_settles() {
    let fx = Fx::Seq(vec![
        Fx::reveal(1.1, Spread::radial()),
        Fx::reveal(1.4, Spread::spiral()).delayed(0.3),
        Fx::hide(0.9, Spread::checker(3)).ping_pong(),
    ]);
    let settle = fx.settles_at();
    assert_eq!(fx.wake(0.0), Wake::Frame);
    assert_eq!(fx.wake(settle - 1e-6), Wake::Frame);
    // a 60 Hz host for two seconds past the settle
    let (mut before, mut after) = (0, 0);
    for k in 0..((settle + 2.0) * 60.0) as u32 {
        let now = f64::from(k) / 60.0;
        if fx.wake(now) == Wake::Frame {
            if now < settle {
                before += 1;
            } else {
                after += 1;
            }
        }
    }
    assert!(before > 0);
    assert_eq!(after, 0, "0 frames at rest");
}

#[test]
fn the_ramps_run_from_blank_to_full() {
    for ramp in Ramp::ALL {
        let s = ramp.symbols();
        assert_eq!(ramp.at(0.0), ' ');
        assert_eq!(ramp.at(1.0), *s.last().unwrap());
        assert_eq!(ramp.at(f32::NAN), ' ');
        let mut last = 0;
        for k in 0..=20 {
            let at = s
                .iter()
                .position(|c| *c == ramp.at(k as f32 / 20.0))
                .unwrap();
            assert!(at >= last, "{ramp:?}");
            last = at;
        }
        assert_eq!(last, s.len() - 1);
    }
    assert_eq!(Ramp::Shaded.at(0.5), '▒');
}

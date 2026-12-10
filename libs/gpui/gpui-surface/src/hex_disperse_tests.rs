use super::*;
use crate::hex::Orientation;

/// A pane-sized honeycomb: about 600 cells.
fn pane() -> (Layout, Vec<Hex>) {
    let layout = Layout::new(Orientation::Pointy, 16.0, (0.0, 0.0));
    let cells = layout.covering((0.0, 0.0, 800.0, 480.0));
    (layout, cells)
}

fn params(ignition: Hex) -> Params {
    Params {
        seed: 7,
        ignitions: vec![ignition],
        angle: 0.35,
    }
}

#[test]
fn every_algorithm_has_a_word_and_a_key_that_reads_back() {
    for a in Algorithm::ALL {
        assert!(!a.word().is_empty());
        assert_eq!(Algorithm::from_key(a.key()), Some(a));
    }
    assert_eq!(Algorithm::from_key("nope"), None);
    assert!(Algorithm::Swarm.flickers() && !Algorithm::Eikonal.flickers());
}

#[test]
fn every_algorithm_gives_one_delay_per_cell_in_range_and_spans_it() {
    let (layout, cells) = pane();
    let start = middle(&cells);
    for a in Algorithm::ALL {
        let d = order(a, &cells, &layout, &params(start));
        assert_eq!(d.len(), cells.len(), "{a:?}");
        assert!(
            d.iter().all(|v| (0.0..=1.0).contains(v)),
            "{a:?} out of range"
        );
        let lo = d.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = d.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(lo < 0.02 && hi > 0.98, "{a:?} spans {lo}..{hi}");
    }
    assert!(order(Algorithm::Eikonal, &[], &layout, &Params::default()).is_empty());
}

#[test]
fn every_algorithm_is_the_same_for_a_seed_and_moves_with_another() {
    let (layout, cells) = pane();
    let start = middle(&cells);
    for a in Algorithm::ALL {
        let one = order(a, &cells, &layout, &params(start));
        let two = order(a, &cells, &layout, &params(start));
        assert_eq!(one, two, "{a:?} is not deterministic");
        if a == Algorithm::Ripple {
            continue;
        }
        let other = order(
            a,
            &cells,
            &layout,
            &Params {
                seed: 99,
                ..params(start)
            },
        );
        assert_ne!(one, other, "{a:?} ignores its seed");
    }
}

#[test]
fn the_ignition_moves_first_where_an_algorithm_starts_from_one() {
    let (layout, cells) = pane();
    let start = cells[cells.len() / 3];
    let i = cells.iter().position(|c| *c == start).expect("in the pane");
    for a in [
        Algorithm::Ripple,
        Algorithm::Eikonal,
        Algorithm::Infection,
        Algorithm::Percolation,
    ] {
        let d = order(a, &cells, &layout, &params(start));
        assert_eq!(d[i], 0.0, "{a:?}");
    }
}

#[test]
fn the_ripple_is_uniform_and_the_organic_fronts_are_not() {
    let (layout, cells) = pane();
    let start = middle(&cells);
    let spread = |a| ring_spread(&cells, &order(a, &cells, &layout, &params(start)), start);
    assert!(
        spread(Algorithm::Ripple) < 1e-6,
        "the ripple is a perfect ring"
    );
    for a in [
        Algorithm::Eikonal,
        Algorithm::Infection,
        Algorithm::Percolation,
        Algorithm::Shatter,
        Algorithm::Swarm,
    ] {
        assert!(
            spread(a) > 0.04,
            "{a:?} reads {} around its start",
            spread(a)
        );
    }
}

#[test]
fn the_wavefront_reaches_cheap_cells_before_dear_ones_at_the_same_distance() {
    // A ring of cells around the origin, one cheap spoke: the cheap spoke's tip arrives first.
    let cells = Hex::ORIGIN.spiral(6);
    let tip = Hex::new(6, 0);
    let spoke = Hex::ORIGIN.line_to(tip);
    let cost: Vec<f32> = cells
        .iter()
        .map(|c| if spoke.contains(c) { 0.2 } else { 3.0 })
        .collect();
    let d = eikonal(&cells, &[Hex::ORIGIN], &cost);
    let at = |h: Hex| d[cells.iter().position(|c| *c == h).expect("cell")];
    for other in Hex::ORIGIN.ring(6).into_iter().filter(|c| *c != tip) {
        assert!(at(tip) < at(other), "{other:?} beat the cheap spoke");
    }
}

#[test]
fn infection_starts_at_every_ignition_and_leaves_a_few_stragglers() {
    let (layout, cells) = pane();
    let seeds = vec![cells[40], cells[300], cells[520]];
    let d = order(
        Algorithm::Infection,
        &cells,
        &layout,
        &Params {
            ignitions: seeds.clone(),
            ..Params::default()
        },
    );
    for s in &seeds {
        let i = cells.iter().position(|c| c == s).expect("cell");
        assert_eq!(d[i], 0.0);
    }
    let late = d.iter().filter(|v| **v >= 0.75).count();
    assert!(late > 0, "no stragglers");
    // Three colonies give no cell a later arrival than one colony from the first seed alone.
    let one = infection(&cells, &seeds[..1], 7);
    let worse = d.iter().zip(&one).filter(|(a, b)| a > b).count();
    assert!(worse < cells.len() / 2);
}

#[test]
fn shatter_moves_in_shards() {
    let (layout, cells) = pane();
    let d = order(Algorithm::Shatter, &cells, &layout, &params(middle(&cells)));
    // Neighbours mostly share a shard, so most neighbouring pairs are within a shard's tenth of each other.
    let index = index_of(&cells);
    let (mut close, mut pairs) = (0, 0);
    for (i, c) in cells.iter().enumerate() {
        for nb in c.neighbors() {
            if let Some(&j) = index.get(&nb) {
                pairs += 1;
                if (d[i] - d[j]).abs() < 0.13 {
                    close += 1;
                }
            }
        }
    }
    assert!(
        close * 10 > pairs * 7,
        "{close} of {pairs} neighbour pairs move together"
    );
}

#[test]
fn percolation_grows_one_connected_cluster_at_an_even_pace() {
    let (layout, cells) = pane();
    let start = middle(&cells);
    let d = order(Algorithm::Percolation, &cells, &layout, &params(start));
    let index = index_of(&cells);
    // Every cell but the start was taken next to one taken before it.
    for (i, c) in cells.iter().enumerate() {
        if *c == start {
            continue;
        }
        let earlier = c
            .neighbors()
            .iter()
            .filter_map(|nb| index.get(nb))
            .any(|&j| d[j] < d[i]);
        assert!(earlier, "{c:?} joined from nowhere");
    }
    let mut sorted = d.clone();
    sorted.sort_by(f32::total_cmp);
    assert!(
        (sorted[sorted.len() / 2] - 0.5).abs() < 0.01,
        "ranks are even"
    );
}

#[test]
fn scan_sweeps_with_dropouts_at_the_end() {
    let (layout, cells) = pane();
    let d = order(Algorithm::Scan, &cells, &layout, &Params::default());
    let left = cells
        .iter()
        .zip(&d)
        .filter(|(c, _)| layout.center(**c).0 < 120.0)
        .map(|(_, v)| *v);
    let mean_left = left.clone().sum::<f32>() / left.count().max(1) as f32;
    assert!(
        mean_left < 0.3,
        "the sweep starts at the left ({mean_left})"
    );
    let dropped = cells
        .iter()
        .zip(&d)
        .filter(|(c, v)| layout.center(**c).0 < 200.0 && **v > 0.85)
        .count();
    assert!(dropped > 0, "some cells on the left drop out to the end");
}

#[test]
fn noise_is_smooth_bounded_and_seeded() {
    for i in 0..200 {
        let (x, y) = (i as f32 * 0.137, i as f32 * 0.071);
        let v = fbm(x, y, 3, 3);
        assert!((0.0..=1.0).contains(&v));
        let near = fbm(x + 0.01, y, 3, 3);
        assert!((v - near).abs() < 0.05, "value noise is continuous");
    }
    assert_ne!(value_noise(0.5, 0.5, 1), value_noise(0.5, 0.5, 2));
}

#[test]
fn rank_and_normalize_cover_the_edges() {
    assert_eq!(rank(&[3.0, 1.0, 2.0]), vec![1.0, 0.0, 0.5]);
    assert_eq!(normalize(&[2.0, 2.0]), vec![0.0, 0.0]);
    assert_eq!(normalize(&[f32::INFINITY, 1.0, 3.0]), vec![1.0, 0.0, 1.0]);
}

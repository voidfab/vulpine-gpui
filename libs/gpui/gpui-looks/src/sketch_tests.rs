//! The sketch look's geometry: a held seed draws the same card, another seed another, the bars follow their values, and
//! every part stays inside the card.

use super::*;
use crate::rough::FillStyle;

const VALUES: [f32; 5] = [0.4, 0.7, 0.3, 0.9, 0.55];

fn points(sketch: &Sketch) -> Vec<V2> {
    sketch
        .iter()
        .flat_map(|(_, sets)| sets.iter())
        .flat_map(|s| s.ops.iter())
        .flat_map(|op| match *op {
            DrawOp::Move(p) | DrawOp::Line(p) => vec![p],
            DrawOp::Bez(a, b, p) => vec![a, b, p],
        })
        .collect()
}

#[test]
fn a_held_seed_draws_the_same_card_and_another_seed_does_not() {
    let rough = Rough::new(7).filled(FillStyle::Hachure).gap(5.0);
    let a = card(320.0, 200.0, &VALUES, &rough);
    assert_eq!(a, card(320.0, 200.0, &VALUES, &rough));
    assert_ne!(a, card(320.0, 200.0, &VALUES, &Rough { seed: 8, ..rough }));
    let parts: Vec<Part> = a.iter().map(|(p, _)| *p).collect();
    assert_eq!(parts[0], Part::Frame);
    assert_eq!(parts[1], Part::Dot);
    assert_eq!(
        parts.iter().filter(|p| **p == Part::Bar).count(),
        VALUES.len()
    );
    assert_eq!(parts.last(), Some(&Part::Axis));
}

#[test]
fn the_bars_follow_their_values() {
    let rough = Rough::new(3).roughness(0.0).filled(FillStyle::Solid);
    let sketch = bars(200.0, 100.0, &VALUES, &rough);
    for ((_, sets), v) in sketch.iter().zip(VALUES) {
        let top = sets
            .iter()
            .flat_map(|s| s.ops.iter())
            .map(|op| match *op {
                DrawOp::Move(p) | DrawOp::Line(p) | DrawOp::Bez(_, _, p) => p.y,
            })
            .fold(f64::MAX, f64::min);
        assert!(
            (top - (100.0 - f64::from(v) * 100.0)).abs() < 1e-6,
            "{v}: top {top}"
        );
    }
}

#[test]
fn every_part_stays_near_the_card() {
    for seed in 1..20 {
        let rough = Rough::new(seed)
            .roughness(2.0)
            .filled(FillStyle::CrossHatch);
        for p in points(&card(320.0, 200.0, &VALUES, &rough)) {
            assert!(
                (-12.0..332.0).contains(&p.x) && (-12.0..212.0).contains(&p.y),
                "seed {seed}: {p:?}"
            );
        }
    }
}

//! The plexus's layout, its sweep from the hub and its projection, without a window. The first three are
//! sinapsi's own tests (layout.compute.test.ts, activation-order.compute.test.ts), ported.

use super::*;
use gpui::Rgba;
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_looks::paint::PaintMode;

fn nodes(n: usize) -> Vec<PlexusNode> {
    (0..n)
        .map(|i| PlexusNode::new(format!("n{i}"), if i == 0 { 1.0 } else { 0.3 }))
        .collect()
}

fn length(p: [f32; 3]) -> f32 {
    (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()
}

#[test]
fn places_every_node_in_a_finite_3d_cloud() {
    let mut p = Plexus::new(nodes(8), vec![(0, 1), (1, 2), (2, 0)], 7);
    p.layout(20);
    let points = p.points();
    assert_eq!(points.len(), 8);
    assert!(points.iter().all(|q| q.iter().all(|v| v.is_finite())));
    assert!(points.iter().any(|q| q[2].abs() > 0.05), "a 3D cloud");
    // Scaled so the farthest node sits on the radius.
    let far = points.iter().map(|&q| length(q)).fold(0.0, f32::max);
    assert!((far - p.radius).abs() < 1e-4, "{far}");
}

#[test]
fn the_activation_order_starts_at_the_hub_and_spreads_along_edges() {
    let p = Plexus::new(nodes(5), vec![(0, 1), (0, 2), (0, 3), (1, 4)], 1);
    let order = p.activation_order();
    assert_eq!(order[0], 0);
    assert_eq!(*order.last().unwrap(), 4);
}

#[test]
fn a_disconnected_part_follows_by_its_own_degree_and_every_node_comes_once() {
    // 0-1 and 2-3-4 (3 the hub of its part), 5 alone.
    let p = Plexus::new(nodes(6), vec![(0, 1), (2, 3), (3, 4)], 1);
    let order = p.activation_order();
    assert_eq!(order[0], 3, "the most connected node first");
    let mut seen = order.clone();
    seen.sort_unstable();
    assert_eq!(seen, vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(p.degrees(), vec![1, 1, 1, 2, 1, 0]);
}

#[test]
fn a_seed_makes_the_same_cloud_every_time() {
    let edges = vec![(0, 1), (1, 2), (2, 3), (3, 0), (0, 4)];
    let mut a = Plexus::new(nodes(12), edges.clone(), 42);
    let mut b = Plexus::new(nodes(12), edges.clone(), 42);
    let mut c = Plexus::new(nodes(12), edges, 43);
    a.layout(55);
    b.layout(55);
    c.layout(55);
    assert_eq!(a.points(), b.points(), "the same seed, the same cloud");
    assert_ne!(a.points(), c.points(), "another seed, another cloud");
}

#[test]
fn edges_past_the_nodes_are_dropped() {
    let p = Plexus::new(nodes(3), vec![(0, 1), (1, 9), (2, 2)], 1);
    assert_eq!(
        p.edges,
        vec![(0, 1)],
        "an edge to a missing node or to itself is dropped"
    );
}

#[test]
fn one_node_sits_at_the_centre_and_none_draws_nothing() {
    let mut one = Plexus::new(nodes(1), vec![], 1);
    one.layout(10);
    assert_eq!(one.points(), &[[0.0, 0.0, 0.0]]);
    let none = Plexus::new(vec![], vec![], 1);
    assert!(none.project(0.0, 200.0, 200.0).is_empty());
}

#[test]
fn lighting_a_path_lights_its_nodes_and_clears_the_last_one() {
    let mut p = Plexus::new(nodes(5), vec![(0, 1), (1, 2), (2, 3), (3, 4)], 1);
    p.light(&[0, 1, 2]);
    assert_eq!(
        (0..5).map(|i| p.lit(i)).collect::<Vec<_>>(),
        vec![1.0, 1.0, 1.0, 0.0, 0.0]
    );
    p.light(&[3, 9]);
    assert_eq!(
        (0..5).map(|i| p.lit(i)).collect::<Vec<_>>(),
        vec![0.0, 0.0, 0.0, 1.0, 0.0]
    );
}

#[test]
fn a_turn_brings_the_far_side_near() {
    // One node in front of the center (towards the eye), one behind.
    let p = Plexus::from_points(
        nodes(2),
        vec![(0, 1)],
        vec![[0.0, 0.0, 1.0], [0.0, 0.0, -1.0]],
    );
    let front = p.project(0.0, 300.0, 300.0);
    assert!(front[0].depth < front[1].depth, "{front:?}");
    assert!(front[0].depth < 0.5 && front[1].depth > 0.5);
    // Half a turn swaps them.
    let turned = p.project(std::f32::consts::PI, 300.0, 300.0);
    assert!(turned[0].depth > turned[1].depth, "{turned:?}");
    // A quarter turn puts them side by side, both at the middle depth.
    let side = p.project(std::f32::consts::FRAC_PI_2, 300.0, 300.0);
    assert!((side[0].x - side[1].x).abs() > 100.0);
    assert!((side[0].depth - 0.5).abs() < 1e-3);
}

fn colors() -> PlexusColors {
    PlexusColors {
        muted: Rgba {
            r: 0.4,
            g: 0.4,
            b: 0.4,
            a: 1.0,
        },
        text: Rgba {
            r: 0.9,
            g: 0.9,
            b: 0.9,
            a: 1.0,
        },
        primary: Rgba {
            r: 1.0,
            g: 0.5,
            b: 0.1,
            a: 1.0,
        },
    }
}

#[test]
fn projected_captions_clear_the_other_hub_and_each_other() {
    let chart = PlexusChart {
        plexus: Plexus::from_points(
            vec![PlexusNode::new("Gateway", 1.), PlexusNode::new("H2", 0.7)],
            vec![(0, 1)],
            vec![[0., 0., 0.], [0.115, 0., 0.]],
        ),
        yaw: 0.,
        colors: colors(),
    };
    let shapes = chart.shapes(PaintMode::Flat, 480., 360.);
    let mut labels = Vec::new();
    for shape in &shapes {
        if let Figure::Text {
            x, y, size, text, ..
        } = shape
        {
            let right = x + size * text.len() as f32 * 0.6;
            let bottom = y + size;
            for other in &shapes {
                if let Figure::Dot {
                    x: cx, y: cy, r, ..
                } = other
                {
                    assert!(cx + r <= *x || cx - r >= right || cy + r <= *y || cy - r >= bottom);
                }
            }
            for &(left, top, r, b) in &labels {
                assert!(r <= *x || left >= right || b <= *y || top >= bottom);
            }
            labels.push((*x, *y, right, bottom));
        }
    }
    assert_eq!(labels.len(), 2);
}

#[test]
fn edges_paint_under_the_nodes_and_fade_with_depth() {
    // Two edges: one in front, one behind; nodes 0..4 on the z axis' two sides.
    let points = vec![
        [-0.5, 0.0, 1.0],
        [0.5, 0.0, 1.0],
        [-0.5, 0.0, -1.0],
        [0.5, 0.0, -1.0],
    ];
    let mut p = Plexus::from_points(nodes(4), vec![(2, 3), (0, 1)], points);
    let chart = PlexusChart {
        plexus: p.clone(),
        yaw: 0.0,
        colors: colors(),
    };
    let shapes = chart.shapes(PaintMode::Flat, 300.0, 300.0);
    let lines: Vec<&Figure> = shapes
        .iter()
        .filter(|s| matches!(s, Figure::Line { .. }))
        .collect();
    let dots: Vec<&Figure> = shapes
        .iter()
        .filter(|s| matches!(s, Figure::Dot { .. }))
        .collect();
    assert_eq!((lines.len(), dots.len()), (2, 4));
    let first_dot = shapes
        .iter()
        .position(|s| matches!(s, Figure::Dot { .. }))
        .unwrap();
    let last_line = shapes
        .iter()
        .rposition(|s| matches!(s, Figure::Line { .. }))
        .unwrap();
    assert!(last_line < first_dot, "every edge under every node");
    // Far to near: the far edge first, fainter.
    let alpha = |s: &Figure| match s {
        Figure::Line { color, .. } => color.a,
        _ => unreachable!(),
    };
    assert!(alpha(lines[0]) < alpha(lines[1]), "the far edge is fainter");
    // A lit path's edge wears the primary color, wider.
    p.light(&[0, 1]);
    let lit = PlexusChart {
        plexus: p,
        yaw: 0.0,
        colors: colors(),
    }
    .shapes(PaintMode::Flat, 300.0, 300.0);
    let lit_edge = lit
        .iter()
        .filter_map(|s| match s {
            Figure::Line { color, width, .. } => Some((*color, *width)),
            _ => None,
        })
        .next_back()
        .unwrap();
    assert_eq!((lit_edge.0.r, lit_edge.0.g, lit_edge.0.b), (1.0, 0.5, 0.1));
    assert!(lit_edge.1 > 1.0);
}

#[test]
fn a_near_node_draws_larger_than_the_same_node_far_away() {
    let p = Plexus::from_points(nodes(2), vec![], vec![[0.0, 0.0, 1.0], [0.3, 0.0, -1.0]]);
    let shapes = PlexusChart {
        plexus: Plexus {
            nodes: vec![PlexusNode::new("a", 0.5), PlexusNode::new("b", 0.5)],
            ..p
        },
        yaw: 0.0,
        colors: colors(),
    }
    .shapes(PaintMode::Flat, 256.0, 256.0);
    let radii: Vec<f32> = shapes
        .iter()
        .filter_map(|s| match s {
            Figure::Dot { r, .. } => Some(*r),
            _ => None,
        })
        .collect();
    // Far to near: the far node first.
    assert_eq!(radii.len(), 2);
    assert!(radii[0] < radii[1], "{radii:?}");
}

/// `edges` is public: one pushed to a node that is not there is skipped, not a panic.
#[test]
fn an_edge_to_a_missing_node_is_skipped() {
    let mut p = Plexus::new(nodes(3), vec![(0, 1), (0, 2)], 7);
    p.edges.push((0, 9));
    p.edges.push((9, 1));
    assert_eq!(p.degrees(), [2, 1, 1]);
    assert_eq!(p.activation_order(), [0, 1, 2]);
    p.layout(5);
    assert!(p.points().iter().flatten().all(|v| v.is_finite()));
}

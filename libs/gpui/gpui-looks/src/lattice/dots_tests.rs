//! The lattice as dots: the CPU hash is the WGSL's, every dot sits in its box, the still lattice at
//! rest is dim and has no moving heads, the work lights it, a tool call rings from the hub, the wait sweeps amber, and
//! the same drive draws the same dots.

use super::super::{states, Drive, LatticeColors};
use super::*;

/// Talk's band on a phone, points.
const BAND: [f32; 2] = [390.0, 44.0];
const CELL: f32 = 18.0;

fn colors() -> LatticeColors {
    LatticeColors::signal()
}

fn drive(name: &str) -> Drive {
    states().into_iter().find(|(n, _)| *n == name).unwrap().1
}

fn near(c: [f32; 4], target: [f32; 4]) -> bool {
    (0..3).all(|i| (c[i] - target[i]).abs() < 0.02)
}

#[test]
fn the_hash_is_the_shaders_pcg() {
    // vulpine-gpui-motion's noise.wgsl and vulpine-gpui-orb-styles' CPU twin agree on these words
    assert_eq!(pcg(0), 129_708_002);
    assert_eq!(pcg(1), 2_831_084_092);
    for word in ["747796405u", "2891336453u", "277803737u"] {
        assert!(vulpine_gpui_motion::wgsl::NOISE.contains(word), "{word}");
    }
    assert_eq!(hash_unit(u32::MAX), 16_777_215.0 / 16_777_216.0);
    let n = node_at([3, 1], cell_hash([3, 1]));
    assert!(
        (3.0..4.0).contains(&n[0]) && (1.0..2.0).contains(&n[1]),
        "{n:?}"
    );
}

#[test]
fn every_dot_sits_in_its_box() {
    for (_, d) in states() {
        for dot in dots(&d, &colors(), BAND, CELL) {
            let [x, y] = dot.center;
            assert!(
                (0.0..=BAND[0]).contains(&x) && (0.0..=BAND[1]).contains(&y),
                "{dot:?}"
            );
            assert!(dot.radius > 0.0 && dot.radius < CELL * 0.2, "{dot:?}");
            assert!(dot.color[3] > 0.0 && dot.color[3] <= 1.0, "{dot:?}");
        }
    }
    assert!(dots(&Drive::REST, &colors(), [0.0, 44.0], CELL).is_empty());
}

#[test]
fn the_still_lattice_at_rest_is_dim_and_carries_no_heads() {
    let rest = dots(&Drive::REST, &colors(), BAND, CELL);
    assert!(
        rest.len() > 100,
        "a lattice of nodes and edges: {}",
        rest.len()
    );
    let biggest = rest.iter().map(|d| d.radius).fold(0.0, f32::max);
    assert!(
        biggest <= NODE * CELL + 1e-4,
        "no pulse, token or ring head at rest"
    );
    let reply = dots(&drive("reply"), &colors(), BAND, CELL);
    let alpha = |ds: &[Dot]| ds.iter().map(|d| d.color[3]).sum::<f32>() / ds.len() as f32;
    assert!(
        alpha(&reply) > alpha(&rest) + 0.1,
        "the work lights the lattice"
    );
    assert!(
        reply.iter().any(|d| near(d.color, colors().token)),
        "the reply's tokens run white"
    );
}

#[test]
fn a_tool_call_rings_from_the_hub_and_the_wait_sweeps_amber() {
    let tool = dots(&drive("tool"), &colors(), BAND, CELL);
    assert!(
        tool.iter().filter(|d| near(d.color, colors().tool)).count() > 8,
        "the rings are the tool's color"
    );
    let wait = dots(&drive("wait"), &colors(), BAND, CELL);
    let amber = |ds: &[Dot]| {
        ds.iter()
            .filter(|d| d.color[0] > 0.5 && d.color[2] < 0.5)
            .count()
    };
    assert!(
        amber(&wait) > 3,
        "the sweep lights some of the lattice amber"
    );
    assert_eq!(amber(&dots(&Drive::REST, &colors(), BAND, CELL)), 0);
}

#[test]
fn the_same_drive_draws_the_same_dots() {
    let d = drive("reply");
    let mut buf = Vec::new();
    dots_into(&d, &colors(), BAND, CELL, &mut buf);
    assert_eq!(buf, dots(&d, &colors(), BAND, CELL));
    let later = Drive {
        time: d.time + 0.25,
        ..d
    };
    assert_ne!(
        buf,
        dots(&later, &colors(), BAND, CELL),
        "the pulses move with the clock"
    );
}

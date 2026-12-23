//! A filled triangle keeps its light; the mesh bake holds the point bake's light and is far smoother; it is the same
//! sprite every run; the iris's blades cut the opening and a stopped-down iris passes less.

use super::super::{bake_with, f16_to_f32, BakeOptions, LENSES};
use super::*;

fn sonnar() -> Lens {
    Lens::parse(LENSES[1].1).expect("the catalog's Sonnar")
}

fn sum(acc: &[[f32; 3]], channel: usize) -> f32 {
    acc.iter().map(|c| c[channel]).sum()
}

#[test]
fn a_filled_triangle_keeps_its_light() {
    let px = 32;
    let blank = || vec![[0.0_f32; 3]; (px * px) as usize];
    // a large triangle inside the sprite: every covered pixel the same level, the light kept to the edge's sampling
    let mut acc = blank();
    fill(
        &mut acc,
        px,
        [[4.0, 4.0], [26.0, 6.0], [10.0, 27.0]],
        1,
        100.0,
    );
    let total = sum(&acc, 1);
    assert!((total - 100.0).abs() < 8.0, "{total}");
    assert_eq!(sum(&acc, 0), 0.0, "one channel only");
    let lit: Vec<f32> = acc.iter().map(|c| c[1]).filter(|v| *v > 0.0).collect();
    assert!(lit.len() > 150);
    assert!(lit.iter().all(|v| (*v - lit[0]).abs() < 1e-6), "evenly");
    // wound the other way: the same picture
    let mut other = blank();
    fill(
        &mut other,
        px,
        [[4.0, 4.0], [10.0, 27.0], [26.0, 6.0]],
        1,
        100.0,
    );
    assert_eq!(acc, other);
    // a triangle under half a pixel, and a sliver thinner than a pixel: one splat, all the light
    for tiny in [
        [[10.2, 10.2], [10.6, 10.3], [10.3, 10.7]],
        [[5.0, 5.2], [20.0, 5.4], [12.0, 5.9]],
    ] {
        let mut acc = blank();
        fill(&mut acc, px, tiny, 2, 7.0);
        assert!((sum(&acc, 2) - 7.0).abs() < 1e-4, "{tiny:?}");
    }
    // off the sprite, without light, or not a number: nothing
    let mut acc = blank();
    fill(
        &mut acc,
        px,
        [[40.0, 40.0], [60.0, 41.0], [50.0, 70.0]],
        0,
        5.0,
    );
    fill(
        &mut acc,
        px,
        [[4.0, 4.0], [26.0, 6.0], [10.0, 27.0]],
        0,
        0.0,
    );
    fill(
        &mut acc,
        px,
        [[f32::NAN, 4.0], [26.0, 6.0], [10.0, 27.0]],
        0,
        5.0,
    );
    assert_eq!(sum(&acc, 0), 0.0);
    // a triangle half off the sprite lights only the pixels the sprite has
    fill(
        &mut acc,
        px,
        [[-20.0, 4.0], [20.0, 4.0], [0.0, 60.0]],
        0,
        50.0,
    );
    let kept = sum(&acc, 0);
    assert!(kept > 5.0 && kept < 45.0, "{kept}");
}

/// How rough a sprite is: the mean step between neighboring pixels over the mean level (grain is high).
fn roughness(sprite: &FlareSprite) -> f32 {
    let (mut steps, mut level, side) = (0.0_f32, 0.0_f32, sprite.size);
    for y in 0..side {
        for x in 0..side - 1 {
            let (a, b) = (sprite.at(x, y)[3], sprite.at(x + 1, y)[3]);
            steps += (a - b).abs();
            level += a;
        }
    }
    steps / level.max(f32::MIN_POSITIVE)
}

#[test]
fn the_mesh_bake_holds_the_point_bakes_light_and_is_far_smoother() {
    let lens = sonnar();
    let dir = [5_f32.to_radians(), 3_f32.to_radians()];
    let px = 128;
    let mesh = bake_mesh(
        &lens,
        dir,
        px,
        MeshOptions {
            grid: 32,
            soften: 0,
            ..MeshOptions::default()
        },
    )
    .expect("baked");
    let points = bake_with(
        &lens,
        dir,
        px,
        BakeOptions {
            pupil: 32,
            soften: 0,
            ..BakeOptions::default()
        },
    )
    .expect("baked");
    assert_eq!(mesh.size, px);
    let (m, p) = (mesh.energy(), points.energy());
    assert!(p > 0.0);
    assert!(
        (m / p - 1.0).abs() < 0.3,
        "the same light on the sensor: mesh {m}, points {p}"
    );
    let (rough_mesh, rough_points) = (roughness(&mesh), roughness(&points));
    assert!(
        rough_mesh < 0.35 * rough_points,
        "mesh {rough_mesh}, points {rough_points}"
    );
    // the same sprite every run
    let again = bake_mesh(
        &lens,
        dir,
        px,
        MeshOptions {
            grid: 32,
            soften: 0,
            ..MeshOptions::default()
        },
    )
    .expect("baked");
    assert_eq!(mesh, again);
    // nothing is ever not a number or under zero
    assert!(mesh
        .rgba
        .iter()
        .all(|v| f16_to_f32(*v).is_finite() && f16_to_f32(*v) >= 0.0));
    assert!(bake_mesh(
        &Lens {
            name: String::new(),
            focal_length: 0.0,
            surfaces: Vec::new()
        },
        dir,
        px,
        MeshOptions::default()
    )
    .is_err());
}

#[test]
fn the_iris_cuts_the_opening_to_its_blades() {
    let round = Iris::ROUND;
    assert!(round.passes(0.0, 9.99, 10.0) && !round.passes(7.2, 7.2, 10.0));
    let six = Iris {
        blades: 6,
        open: 1.0,
        turn: 0.0,
    };
    // a hexagon inside the round stop: its corners reach the rim, its sides sit at cos 30° of it
    let side = (30_f32).to_radians();
    assert!(six.passes(9.9, 0.0, 10.0), "toward a corner");
    assert!(!six.passes(10.1, 0.0, 10.0));
    let (x, y) = (side.cos(), side.sin());
    assert!(six.passes(8.5 * x, 8.5 * y, 10.0), "inside a side");
    assert!(
        !six.passes(8.8 * x, 8.8 * y, 10.0),
        "past a side (the apothem is 8.66)"
    );
    // turned by half a sector the corner and the side change places
    let turned = Iris { turn: side, ..six };
    assert!(turned.passes(9.9 * x, 9.9 * y, 10.0) && !turned.passes(8.8, 0.0, 10.0));
    // stopped down
    let half = Iris { open: 0.5, ..six };
    assert!(half.passes(4.9, 0.0, 10.0) && !half.passes(5.1, 0.0, 10.0));
    // fewer than three blades is the round opening
    let two = Iris { blades: 2, ..six };
    assert!(two.passes(8.8 * x, 8.8 * y, 10.0));
}

#[test]
fn a_stopped_down_iris_passes_less_light() {
    let lens = sonnar();
    let dir = [4_f32.to_radians(), -2_f32.to_radians()];
    let bake = |iris: Iris| {
        bake_mesh(
            &lens,
            dir,
            96,
            MeshOptions {
                grid: 40,
                iris,
                ..MeshOptions::default()
            },
        )
        .expect("baked")
        .energy()
    };
    let open = bake(Iris::ROUND);
    let six = bake(Iris {
        blades: 6,
        open: 1.0,
        turn: 0.0,
    });
    let stopped = bake(Iris {
        blades: 6,
        open: 0.4,
        turn: 0.0,
    });
    assert!(open > 0.0);
    assert!(
        six <= open,
        "a hexagon is inside its circle: {six} of {open}"
    );
    assert!(
        stopped < 0.8 * open && stopped > 0.0,
        "stopped down: {stopped} of {open}"
    );
}

#[test]
fn the_widest_ghosts_can_be_left_out_and_the_ghosts_with_a_shape_stay() {
    // the fourteen-surface Nikkor: seventy-eight ghosts, a few of them with a shape
    let (_, text) = LENSES
        .iter()
        .find(|(id, _)| id.starts_with("nikkor"))
        .expect("the catalog's Nikkor");
    let lens = Lens::parse(text).expect("reads");
    let dir = lens.aim([8.5, 4.0]);
    let bake = |widest: f32| {
        bake_mesh(
            &lens,
            dir,
            96,
            MeshOptions {
                grid: 24,
                widest,
                ..MeshOptions::default()
            },
        )
        .expect("baked")
    };
    let (all, shaped) = (bake(f32::INFINITY), bake(0.3));
    assert_eq!(all, bake(1e9), "a share no ghost reaches keeps them all");
    // the veil is most of the lens's light and covers the frame; without it most of the frame is dark
    let lit = |sprite: &FlareSprite| {
        let peak = (0..96 * 96)
            .map(|i| sprite.at(i % 96, i / 96)[3])
            .fold(0.0, f32::max);
        (0..96 * 96)
            .filter(|i| sprite.at(i % 96, i / 96)[3] > peak * 0.002)
            .count()
    };
    assert!(shaped.energy() > 0.0, "the compact ghosts stay");
    assert!(shaped.energy() < all.energy());
    assert!(lit(&all) * 100 >= 96 * 96 * 98, "the veil covers the frame");
    assert!(
        lit(&shaped) * 4 < lit(&all) * 3,
        "{} of {} pixels lit",
        lit(&shaped),
        lit(&all)
    );
    // a ghost fades out as it widens: no step between kept and gone
    let spread = |side: f32, strays: usize| -> Vec<Corner> {
        let mut corners: Vec<Corner> = (0..121)
            .map(|k| {
                Some((
                    [(k % 11) as f32 * side / 10.0, (k / 11) as f32 * side / 10.0],
                    1.0,
                ))
            })
            .collect();
        // a few rays thrown far by a fold, and a clipped corner
        corners.extend((0..strays).map(|k| Some(([9e3 + k as f32, -7e3], 1.0))));
        corners.push(None);
        corners
    };
    assert_eq!(keep(&spread(10.0, 0), 100, 0.5), 1.0);
    assert_eq!(keep(&spread(80.0, 0), 100, 0.5), 0.0);
    let between = keep(&spread(63.0, 0), 100, 0.5);
    assert!(between > 0.0 && between < 1.0, "{between}");
    assert_eq!(keep(&spread(500.0, 0), 100, f32::INFINITY), 1.0);
    assert_eq!(keep(&[None, None], 100, 0.5), 0.0, "nothing landed");
    // a compact ghost with a few strays is still compact
    assert_eq!(keep(&spread(10.0, 4), 100, 0.5), 1.0);
}

#[test]
fn a_wide_triangle_fills_the_pixels_a_walk_over_its_box_finds() {
    let px = 48_u32;
    // a fixed run of corners from well outside the sprite to well inside it
    let mut state = 0x2545_f491_u32;
    let mut next = |lo: f32, hi: f32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        lo + (hi - lo) * (state as f32 / u32::MAX as f32)
    };
    let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut wide = 0;
    for round in 0..2000 {
        // whole numbers every third time, so edges run through pixels' middles
        let mut corner = || {
            let p = [next(-40.0, 90.0), next(-40.0, 90.0)];
            if round % 3 == 0 {
                p.map(f32::round)
            } else {
                p
            }
        };
        let p = [corner(), corner(), corner()];
        let doubled = cross(p[0], p[1], p[2]);
        if doubled.abs() < 40.0 {
            continue;
        }
        let mut acc = vec![[0.0_f32; 3]; (px * px) as usize];
        fill(&mut acc, px, p, 1, doubled.abs() * 0.5);
        for (i, pixel) in acc.iter().enumerate() {
            let at = [(i as u32 % px) as f32, (i as u32 / px) as f32];
            let turn = doubled.signum();
            let covered = cross(p[1], p[2], at) * turn >= 0.0
                && cross(p[2], p[0], at) * turn >= 0.0
                && cross(p[0], p[1], at) * turn >= 0.0;
            let expected = if covered { 1.0 } else { 0.0 };
            assert_eq!(pixel[1], expected, "{p:?} at {at:?}");
            wide += u32::from(covered);
        }
    }
    assert!(wide > 10_000, "the triangles covered {wide} pixels");
}

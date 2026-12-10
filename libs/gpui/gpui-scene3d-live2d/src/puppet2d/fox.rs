//! The fox head: a rig invented here for the puppet scene (CC0, no Live2D sample, no artist's model). Five parameters:
//! `angle_x` turns the face (a warp), `angle_z` tilts the head (a rotation about the neck), `eye_open`, `mouth_open`
//! and `ear` (drooped to perked) move their meshes. Flat colours, no textures.

use super::rig::{lattice, ArtMesh, Deformer, Keyed, Param, Rig, Rotation};

const ORANGE: [f32; 4] = [0.93, 0.47, 0.16, 1.0];
const CREAM: [f32; 4] = [0.98, 0.92, 0.82, 1.0];
const DARK: [f32; 4] = [0.13, 0.09, 0.08, 1.0];
const INNER: [f32; 4] = [0.35, 0.17, 0.10, 1.0];
const MOUTH: [f32; 4] = [0.45, 0.10, 0.10, 1.0];

/// The face warp's span in the head's units: x across, y from below the chin to above the ear tips.
const FACE_X: [f32; 2] = [-0.9, 0.9];
const FACE_Y: [f32; 2] = [-0.15, 1.75];
/// The face warp's cells.
const COLS: usize = 4;
const ROWS: usize = 4;
/// How far the middle of the face moves at a full turn (head units).
const TURN_SHIFT: f32 = 0.2;

pub const ANGLE_X: usize = 0;
pub const ANGLE_Z: usize = 1;
pub const EYE_OPEN: usize = 2;
pub const MOUTH_OPEN: usize = 3;
pub const EAR: usize = 4;

/// A point in the head's units, placed in the face warp's unit square.
fn uv(p: [f32; 2]) -> [f32; 2] {
    [
        (p[0] - FACE_X[0]) / (FACE_X[1] - FACE_X[0]),
        (p[1] - FACE_Y[0]) / (FACE_Y[1] - FACE_Y[0]),
    ]
}

fn uvs(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    points.iter().map(|&p| uv(p)).collect()
}

fn mirror(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    points.iter().map(|p| [-p[0], p[1]]).collect()
}

/// Triangles fanned from point 0 over the ring 1..n.
fn fan(n: u16) -> Vec<[u16; 3]> {
    (1..n)
        .map(|i| [0, i, if i + 1 < n { i + 1 } else { 1 }])
        .collect()
}

/// The face lattice turned by `side` (-1 left, 0 ahead, 1 right): the middle columns shift most, the edges hold.
fn turned(side: f32) -> Vec<[f32; 2]> {
    lattice(COLS, ROWS, FACE_X, FACE_Y)
        .into_iter()
        .map(|[x, y]| {
            let across = (x - FACE_X[0]) / (FACE_X[1] - FACE_X[0]) * 2.0 - 1.0;
            [
                x + side * TURN_SHIFT * (across * std::f32::consts::FRAC_PI_2).cos(),
                y,
            ]
        })
        .collect()
}

fn mesh(
    name: &'static str,
    points: Keyed<Vec<[f32; 2]>>,
    triangles: Vec<[u16; 3]>,
    color: [f32; 4],
    order: i32,
) -> ArtMesh {
    ArtMesh {
        name,
        parent: Some(1),
        points,
        triangles,
        color,
        opacity: Keyed::fixed(1.0),
        order,
    }
}

/// An ear and its inside, drooped (`ear` 0) to perked (1); the right is the left mirrored.
fn ears(right: bool) -> [ArtMesh; 2] {
    let side = |p: Vec<[f32; 2]>| if right { mirror(&p) } else { p };
    let outer_up = side(vec![[-0.68, 0.88], [-0.2, 1.1], [-0.6, 1.65]]);
    let outer_down = side(vec![[-0.68, 0.88], [-0.2, 1.1], [-0.98, 1.32]]);
    let inner_up = side(vec![[-0.56, 0.97], [-0.3, 1.08], [-0.57, 1.5]]);
    let inner_down = side(vec![[-0.56, 0.97], [-0.3, 1.08], [-0.84, 1.3]]);
    let key = |down: &[[f32; 2]], up: &[[f32; 2]]| {
        Keyed::on(EAR, vec![0.0, 1.0], vec![uvs(down), uvs(up)])
    };
    let (outer, inner) = if right {
        ("ear right", "ear right inside")
    } else {
        ("ear left", "ear left inside")
    };
    [
        mesh(
            outer,
            key(&outer_down, &outer_up),
            vec![[0, 1, 2]],
            ORANGE,
            0,
        ),
        mesh(
            inner,
            key(&inner_down, &inner_up),
            vec![[0, 1, 2]],
            INNER,
            1,
        ),
    ]
}

/// An eye: a lens open (`eye_open` 1) to a closed line (0).
fn eye(right: bool) -> ArtMesh {
    let side = |p: Vec<[f32; 2]>| if right { mirror(&p) } else { p };
    let open = side(vec![
        [-0.48, 0.68],
        [-0.33, 0.77],
        [-0.18, 0.70],
        [-0.33, 0.61],
    ]);
    let shut = side(vec![
        [-0.48, 0.68],
        [-0.33, 0.692],
        [-0.18, 0.70],
        [-0.33, 0.688],
    ]);
    mesh(
        if right { "eye right" } else { "eye left" },
        Keyed::on(EYE_OPEN, vec![0.0, 1.0], vec![uvs(&shut), uvs(&open)]),
        vec![[0, 1, 2], [0, 2, 3]],
        DARK,
        4,
    )
}

/// The fox head rig, whole (`Rig::validate` holds).
pub fn fox() -> Rig {
    let params = vec![
        Param {
            id: "angle_x",
            min: -30.0,
            max: 30.0,
            default: 0.0,
        },
        Param {
            id: "angle_z",
            min: -15.0,
            max: 15.0,
            default: 0.0,
        },
        Param {
            id: "eye_open",
            min: 0.0,
            max: 1.0,
            default: 1.0,
        },
        Param {
            id: "mouth_open",
            min: 0.0,
            max: 1.0,
            default: 0.0,
        },
        Param {
            id: "ear",
            min: 0.0,
            max: 1.0,
            default: 1.0,
        },
    ];
    let head = Deformer::Rotation {
        name: "head",
        parent: None,
        turn: Keyed::on(
            ANGLE_Z,
            vec![-15.0, 0.0, 15.0],
            [-15.0, 0.0, 15.0]
                .map(|angle| Rotation {
                    origin: [0.0, -0.55],
                    angle,
                    scale: 1.0,
                })
                .to_vec(),
        ),
    };
    let face = Deformer::Warp {
        name: "face",
        parent: Some(0),
        cols: COLS,
        rows: ROWS,
        grid: Keyed::on(
            ANGLE_X,
            vec![-30.0, 0.0, 30.0],
            vec![turned(-1.0), turned(0.0), turned(1.0)],
        ),
    };
    let head_ring = [
        [0.0, 0.6],
        [0.0, 0.0],
        [0.35, 0.12],
        [0.75, 0.45],
        [0.7, 0.85],
        [0.45, 1.1],
        [0.0, 1.15],
        [-0.45, 1.1],
        [-0.7, 0.85],
        [-0.75, 0.45],
        [-0.35, 0.12],
    ];
    let muzzle_ring = [
        [0.0, 0.3],
        [0.0, 0.0],
        [0.35, 0.12],
        [0.62, 0.4],
        [0.3, 0.5],
        [0.0, 0.55],
        [-0.3, 0.5],
        [-0.62, 0.4],
        [-0.35, 0.12],
    ];
    let mouth = |bottom: f32| uvs(&[[-0.12, 0.1], [0.12, 0.1], [0.08, bottom], [-0.08, bottom]]);
    let [ear_l, ear_l_in] = ears(false);
    let [ear_r, ear_r_in] = ears(true);
    let meshes = vec![
        ear_l,
        ear_l_in,
        ear_r,
        ear_r_in,
        mesh(
            "head",
            Keyed::fixed(uvs(&head_ring)),
            fan(head_ring.len() as u16),
            ORANGE,
            2,
        ),
        mesh(
            "muzzle",
            Keyed::fixed(uvs(&muzzle_ring)),
            fan(muzzle_ring.len() as u16),
            CREAM,
            3,
        ),
        eye(false),
        eye(true),
        mesh(
            "nose",
            Keyed::fixed(uvs(&[[-0.07, 0.22], [0.07, 0.22], [0.0, 0.14]])),
            vec![[0, 1, 2]],
            DARK,
            5,
        ),
        mesh(
            "mouth",
            Keyed::on(MOUTH_OPEN, vec![0.0, 1.0], vec![mouth(0.095), mouth(-0.02)]),
            vec![[0, 1, 2], [0, 2, 3]],
            MOUTH,
            5,
        ),
    ];
    Rig {
        params,
        deformers: vec![head, face],
        meshes,
    }
}

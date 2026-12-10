//! Rigged models for the clip tests and the showcase: a tail authored in code (CC0, written for this kit) whose clips
//! use every glTF interpolation, and the Khronos sample fox (CC0 model, CC-BY 4.0 rig and clips;
//! `tests/fixtures/fox/LICENSE.md`).

use serde_json::json;

use super::Builder;

/// The Khronos sample fox: one skin of 24 joints, clips Survey, Walk and Run (`tests/fixtures/fox/LICENSE.md`).
pub const FOX: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/fox/Fox.glb"
));

/// The tail's height.
pub const TAIL_HEIGHT: f32 = 2.0;
/// Its three joints' heights (root, mid, tip), each the child of the one before.
pub const TAIL_JOINTS: [f32; 3] = [0.0, 0.7, 1.4];
const RINGS: u32 = 16;
const SEGMENTS: u32 = 12;

fn radius(y: f32) -> f32 {
    0.32 * (1.0 - 0.75 * y / TAIL_HEIGHT) + 0.04
}

/// Rotation about z by `a` radians, as `[x, y, z, w]`.
pub fn about_z(a: f32) -> [f32; 4] {
    [0.0, 0.0, (a / 2.0).sin(), (a / 2.0).cos()]
}

/// A SCALAR float accessor with its bounds (an animation's key times must carry them).
fn scalars(b: &mut Builder, v: &[f32]) -> usize {
    let v: Vec<[f32; 1]> = v.iter().map(|x| [*x]).collect();
    b.floats(&v, "SCALAR", true)
}

/// A tapered tube up +y on three joints, with one morph target (`puff`: the tube swells toward its tip) and two
/// clips: `wag` (LINEAR rotations of the root and mid joints) and `curves` (a CUBICSPLINE root translation on
/// uneven keys, a STEP tip scale, CUBICSPLINE puff weights and a CUBICSPLINE mid rotation).
pub fn tail() -> Vec<u8> {
    let mut b = Builder::default();
    let (mut p, mut n, mut uv, mut ix) = (vec![], vec![], vec![], vec![]);
    let (mut joints, mut weights, mut puff) = (vec![], vec![], vec![]);
    for r in 0..=RINGS {
        let y = TAIL_HEIGHT * r as f32 / RINGS as f32;
        // the two joints the height falls between, and the blend
        let (a, w) = if y <= TAIL_JOINTS[1] {
            (0u8, y / TAIL_JOINTS[1])
        } else if y <= TAIL_JOINTS[2] {
            (
                1u8,
                (y - TAIL_JOINTS[1]) / (TAIL_JOINTS[2] - TAIL_JOINTS[1]),
            )
        } else {
            (1u8, 1.0)
        };
        for s in 0..=SEGMENTS {
            let th = std::f32::consts::TAU * s as f32 / SEGMENTS as f32;
            let dir = [th.cos(), 0.0, th.sin()];
            p.push([radius(y) * dir[0], y, radius(y) * dir[2]]);
            n.push(dir);
            uv.push([s as f32 / SEGMENTS as f32, r as f32 / RINGS as f32]);
            joints.push([a, a + 1, 0, 0]);
            weights.push([1.0 - w, w, 0.0, 0.0]);
            let k = 0.12 * y / TAIL_HEIGHT;
            puff.push([k * dir[0], 0.0, k * dir[2]]);
        }
    }
    for r in 0..RINGS {
        for s in 0..SEGMENTS {
            let a = r * (SEGMENTS + 1) + s;
            let c = a + SEGMENTS + 1;
            ix.extend([a, c, a + 1, a + 1, c, c + 1]);
        }
    }
    let position = b.floats(&p, "VEC3", true);
    let normal = b.floats(&n, "VEC3", false);
    let texcoord = b.floats(&uv, "VEC2", false);
    let indices = b.indices(&ix);
    let joints_view = b.view(&joints.concat());
    b.accessors.push(json!({"bufferView": joints_view, "componentType": 5121, "count": joints.len(), "type": "VEC4"}));
    let joints_acc = b.accessors.len() - 1;
    let weights_acc = b.floats(&weights, "VEC4", false);
    let puff_acc = b.floats(&puff, "VEC3", true);
    let ibm: Vec<[f32; 16]> = TAIL_JOINTS
        .iter()
        .map(|y| {
            let mut m = vulpine_gpui_scene3d::anim::math::IDENTITY;
            m[13] = -y;
            m
        })
        .collect();
    let ibm_acc = b.floats(&ibm, "MAT4", false);
    // wag: LINEAR rotations
    let wag_t = scalars(&mut b, &[0.0, 0.4, 0.8, 1.2, 1.6]);
    let swing = |amp: f32| -> Vec<[f32; 4]> {
        [0.0, amp, 0.0, -amp, 0.0]
            .iter()
            .map(|a| about_z(*a))
            .collect()
    };
    let wag_root = b.floats(&swing(0.35), "VEC4", false);
    let wag_mid = b.floats(&swing(0.5), "VEC4", false);
    // curves: CUBICSPLINE translation on uneven keys (in-tangent, value, out-tangent per key)
    let lift_t = scalars(&mut b, &[0.0, 0.5, 1.5]);
    let lift = b.floats(
        &[
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.6, 0.8, 0.0],
            [0.2, -0.4, 0.0],
            [0.3, 0.5, 0.0],
            [-0.2, 0.6, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ],
        "VEC3",
        false,
    );
    let step_t = scalars(&mut b, &[0.0, 0.75]);
    let step = b.floats(&[[1.0; 3], [1.6; 3]], "VEC3", false);
    let puff_t = scalars(&mut b, &[0.0, 1.0]);
    let puff_w = scalars(&mut b, &[0.0, 0.0, 2.0, -1.0, 1.0, 0.0]);
    let bend_t = scalars(&mut b, &[0.0, 1.5]);
    let (q0, q1) = (about_z(0.0), about_z(1.1));
    let bend = b.floats(
        &[
            [0.0; 4],
            q0,
            [0.0, 0.0, 0.4, 0.0],
            [0.0, 0.0, 0.3, 0.0],
            q1,
            [0.0; 4],
        ],
        "VEC4",
        false,
    );
    let doc = json!({
        "scene": 0,
        "scenes": [{"nodes": [0, 1]}],
        "nodes": [
            {"name": "tail", "mesh": 0, "skin": 0},
            {"name": "root", "children": [2]},
            {"name": "mid", "translation": [0.0, TAIL_JOINTS[1], 0.0], "children": [3]},
            {"name": "tip", "translation": [0.0, TAIL_JOINTS[2] - TAIL_JOINTS[1], 0.0]},
        ],
        "skins": [{"joints": [1, 2, 3], "inverseBindMatrices": ibm_acc}],
        "meshes": [{
            "primitives": [{
                "attributes": {
                    "POSITION": position, "NORMAL": normal, "TEXCOORD_0": texcoord,
                    "JOINTS_0": joints_acc, "WEIGHTS_0": weights_acc,
                },
                "indices": indices,
                "material": 0,
                "targets": [{"POSITION": puff_acc}],
            }],
            "weights": [0.0],
        }],
        "materials": [{
            "name": "tail",
            "pbrMetallicRoughness": {"baseColorFactor": [0.95, 0.42, 0.12, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.55},
        }],
        "animations": [
            {
                "name": "wag",
                "samplers": [
                    {"input": wag_t, "output": wag_root, "interpolation": "LINEAR"},
                    {"input": wag_t, "output": wag_mid},
                ],
                "channels": [
                    {"sampler": 0, "target": {"node": 1, "path": "rotation"}},
                    {"sampler": 1, "target": {"node": 2, "path": "rotation"}},
                ],
            },
            {
                "name": "curves",
                "samplers": [
                    {"input": lift_t, "output": lift, "interpolation": "CUBICSPLINE"},
                    {"input": step_t, "output": step, "interpolation": "STEP"},
                    {"input": puff_t, "output": puff_w, "interpolation": "CUBICSPLINE"},
                    {"input": bend_t, "output": bend, "interpolation": "CUBICSPLINE"},
                ],
                "channels": [
                    {"sampler": 0, "target": {"node": 1, "path": "translation"}},
                    {"sampler": 1, "target": {"node": 3, "path": "scale"}},
                    {"sampler": 2, "target": {"node": 0, "path": "weights"}},
                    {"sampler": 3, "target": {"node": 2, "path": "rotation"}},
                ],
            },
        ],
    });
    b.finish(doc)
}

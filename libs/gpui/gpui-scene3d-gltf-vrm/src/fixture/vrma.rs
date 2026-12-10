//! A VRM animation authored in code (CC0, written for this kit): a four-second idle loop on a small VRMA humanoid, so
//! the clip reader, the retarget and a VRM scene's clip player have a redistributable clip. A user's own `.vrma` is
//! read by path, never here.
//!
//! The loop: the arms hang (about 69 degrees below the T-pose) and sway a little, the elbows bend forward, the chest
//! breathes, the head turns slowly from side to side, the hips bob 4 mm, and the eyes blink once at 2 s. The left
//! upper arm rests twisted (0.4 rad about X, as some exporters leave a bone), so its keys are written as the motion
//! times that rest: a reader that skips the retarget reads the twist into the pose.

use serde_json::json;

use super::Builder;

/// The loop's length, seconds.
pub const IDLE_S: f32 = 4.0;
/// How far the arms hang below the T-pose, radians (before the sway).
pub const ARM_DOWN: f32 = 1.2;
/// The left upper arm's rest twist about X, radians.
pub const ARM_TWIST: f32 = 0.4;
/// The rest hips' height, metres.
pub const HIPS_Y: f32 = 0.95;
/// When the blink peaks, seconds.
pub const BLINK_AT: f32 = 2.0;

/// The keys' times: every half second over the loop.
const KEYS: usize = 9;

fn about(axis: [f32; 3], a: f32) -> [f32; 4] {
    let (s, c) = (a / 2.0).sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}

/// `a * b` (apply `b`, then `a`).
fn mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// The phase of key `k`, `0..TAU` over the loop.
fn phase(k: usize) -> f32 {
    std::f32::consts::TAU * k as f32 / (KEYS - 1) as f32
}

/// The left upper arm's motion in the normalized space at `t` seconds (what a correct retarget reads back at a key).
pub fn left_arm_motion(t: f32) -> [f32; 4] {
    let sway = 0.03 * (std::f32::consts::TAU * t / IDLE_S).sin();
    about([0.0, 0.0, 1.0], -ARM_DOWN + sway)
}

/// The idle loop as a `.vrma` GLB.
pub fn idle_vrma() -> Vec<u8> {
    let mut b = Builder::default();
    let times: Vec<[f32; 1]> = (0..KEYS)
        .map(|k| [IDLE_S * k as f32 / (KEYS - 1) as f32])
        .collect();
    let t = b.floats(&times, "SCALAR", true);
    let twist = about([1.0, 0.0, 0.0], ARM_TWIST);
    let rot = |b: &mut Builder, f: &dyn Fn(usize) -> [f32; 4]| {
        let v: Vec<[f32; 4]> = (0..KEYS).map(f).collect();
        b.floats(&v, "VEC4", false)
    };
    let hips: Vec<[f32; 3]> = (0..KEYS)
        .map(|k| [0.0, HIPS_Y + 0.002 * (1.0 - phase(k).cos()), 0.0])
        .collect();
    let hips = b.floats(&hips, "VEC3", false);
    let chest = rot(&mut b, &|k| {
        about([1.0, 0.0, 0.0], -0.01 * (1.0 - phase(k).cos()))
    });
    let head = rot(&mut b, &|k| about([0.0, 1.0, 0.0], 0.06 * phase(k).sin()));
    let left_upper = rot(&mut b, &|k| {
        mul(
            left_arm_motion(IDLE_S * k as f32 / (KEYS - 1) as f32),
            twist,
        )
    });
    let right_upper = rot(&mut b, &|k| {
        about([0.0, 0.0, 1.0], ARM_DOWN - 0.03 * phase(k).sin())
    });
    let left_lower = rot(&mut b, &|_| about([0.0, 1.0, 0.0], -0.25));
    let right_lower = rot(&mut b, &|_| about([0.0, 1.0, 0.0], 0.25));
    let blink_t = b.floats(
        &[
            [0.0],
            [BLINK_AT - 0.08],
            [BLINK_AT],
            [BLINK_AT + 0.1],
            [IDLE_S],
        ],
        "SCALAR",
        true,
    );
    let blink = b.floats(
        &[
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
        ],
        "VEC3",
        false,
    );
    let sampler = |input: usize, output: usize| json!({"input": input, "output": output, "interpolation": "LINEAR"});
    let doc = json!({
        "extensionsUsed": ["VRMC_vrm_animation"],
        "extensions": {"VRMC_vrm_animation": {
            "specVersion": "1.0",
            "humanoid": {"humanBones": {
                "hips": {"node": 0}, "spine": {"node": 1}, "chest": {"node": 2}, "neck": {"node": 3},
                "head": {"node": 4}, "leftUpperArm": {"node": 5}, "leftLowerArm": {"node": 6},
                "rightUpperArm": {"node": 7}, "rightLowerArm": {"node": 8}, "leftUpperLeg": {"node": 9},
                "leftLowerLeg": {"node": 10}, "rightUpperLeg": {"node": 11}, "rightLowerLeg": {"node": 12},
            }},
            "expressions": {"preset": {"blink": {"node": 13}}},
        }},
        "scene": 0,
        "scenes": [{"nodes": [0, 13]}],
        "nodes": [
            {"name": "hips", "translation": [0.0, HIPS_Y, 0.0], "children": [1, 9, 11]},
            {"name": "spine", "translation": [0.0, 0.10, 0.0], "children": [2]},
            {"name": "chest", "translation": [0.0, 0.15, 0.0], "children": [3, 5, 7]},
            {"name": "neck", "translation": [0.0, 0.25, 0.0], "children": [4]},
            {"name": "head", "translation": [0.0, 0.10, 0.0]},
            {"name": "leftUpperArm", "translation": [0.18, 0.20, 0.0], "rotation": twist, "children": [6]},
            {"name": "leftLowerArm", "translation": [0.28, 0.0, 0.0]},
            {"name": "rightUpperArm", "translation": [-0.18, 0.20, 0.0], "children": [8]},
            {"name": "rightLowerArm", "translation": [-0.28, 0.0, 0.0]},
            {"name": "leftUpperLeg", "translation": [0.09, -0.05, 0.0], "children": [10]},
            {"name": "leftLowerLeg", "translation": [0.0, -0.42, 0.0]},
            {"name": "rightUpperLeg", "translation": [-0.09, -0.05, 0.0], "children": [12]},
            {"name": "rightLowerLeg", "translation": [0.0, -0.42, 0.0]},
            {"name": "expression blink"},
        ],
        "animations": [{
            "name": "idle",
            "samplers": [
                sampler(t, hips), sampler(t, chest), sampler(t, head), sampler(t, left_upper),
                sampler(t, right_upper), sampler(t, left_lower), sampler(t, right_lower), sampler(blink_t, blink),
            ],
            "channels": [
                {"sampler": 0, "target": {"node": 0, "path": "translation"}},
                {"sampler": 1, "target": {"node": 2, "path": "rotation"}},
                {"sampler": 2, "target": {"node": 4, "path": "rotation"}},
                {"sampler": 3, "target": {"node": 5, "path": "rotation"}},
                {"sampler": 4, "target": {"node": 7, "path": "rotation"}},
                {"sampler": 5, "target": {"node": 6, "path": "rotation"}},
                {"sampler": 6, "target": {"node": 8, "path": "rotation"}},
                {"sampler": 7, "target": {"node": 13, "path": "translation"}},
            ],
        }],
    });
    b.finish(doc)
}

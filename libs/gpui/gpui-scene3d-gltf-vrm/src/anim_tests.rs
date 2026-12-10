//! The sampler held to the oracle, the rig read from the files and posed, and the bounds. No GPU.

use serde_json::Value;

use vulpine_gpui_scene3d::anim::keys::{Interpolation, Keys, Space};
use vulpine_gpui_scene3d::anim::{Pose, Property, Rig};

use crate::fixture::{self, about_z, TAIL_HEIGHT};
use crate::glb;

// ------------------------------------------------------------------------------------------------- the oracle

/// [caixa-bevy-animation](https://github.com/pleme-io/caixa-bevy-animation)'s `cubic_spline_interpolation`
/// (gltf_curves.rs), term for term, in f64.
fn oracle_cubic(v0: f64, out0: f64, in1: f64, v1: f64, s: f64, dt: f64) -> f64 {
    let c = [
        (2.0 * s - 3.0) * s,
        (s - 2.0) * s,
        (-2.0 * s + 3.0) * s,
        (s - 1.0) * s,
    ];
    v0 * (c[0] * s + 1.0) + out0 * dt * s * (c[1] + 1.0) + v1 * s * c[2] + in1 * dt * s * c[3]
}

/// glam's `Quat::slerp` (the oracle's LINEAR rotation), in f64.
fn oracle_slerp(a: &[f64], b: &[f64], s: f64) -> Vec<f64> {
    let mut dot: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let mut b = b.to_vec();
    if dot < 0.0 {
        b.iter_mut().for_each(|v| *v = -*v);
        dot = -dot;
    }
    if dot > 1.0 - f64::from(f32::EPSILON) {
        let v: Vec<f64> = a.iter().zip(&b).map(|(x, y)| x + (y - x) * s).collect();
        return unit(v);
    }
    let theta = dot.acos();
    let (s1, s2, st) = ((theta * (1.0 - s)).sin(), (theta * s).sin(), theta.sin());
    a.iter()
        .zip(&b)
        .map(|(x, y)| (x * s1 + y * s2) / st)
        .collect()
}

fn unit(v: Vec<f64>) -> Vec<f64> {
    let l = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    v.into_iter().map(|x| x / l).collect()
}

/// The oracle's sample: the curve's tails clamp to the end keys, an exact key is its value, STEP holds the left
/// key until `s >= 1`, LINEAR lerps (slerps a rotation), CUBICSPLINE is `oracle_cubic` (a rotation normalized).
fn oracle(
    interpolation: Interpolation,
    space: Space,
    width: usize,
    times: &[f64],
    values: &[f64],
    t: f64,
) -> Vec<f64> {
    let per = interpolation.per_key();
    let value = |k: usize, slot: usize| -> Vec<f64> {
        let at = (k * per + if per == 3 { slot } else { 0 }) * width;
        values[at..at + width].to_vec()
    };
    let n = times.len();
    let quat = |v: Vec<f64>| {
        if space == Space::Quaternion {
            unit(v)
        } else {
            v
        }
    };
    if t <= times[0] {
        return quat(value(0, 1));
    }
    if t >= times[n - 1] {
        return quat(value(n - 1, 1));
    }
    let i = times
        .iter()
        .rposition(|&k| k <= t)
        .expect("inside the keys");
    let (t0, t1) = (times[i], times[i + 1]);
    let s = (t - t0) / (t1 - t0);
    let (a, b) = (value(i, 1), value(i + 1, 1));
    match interpolation {
        Interpolation::Step => quat(if s >= 1.0 { b } else { a }),
        Interpolation::Linear if space == Space::Quaternion => oracle_slerp(&unit(a), &unit(b), s),
        Interpolation::Linear => a.iter().zip(&b).map(|(x, y)| x + (y - x) * s).collect(),
        Interpolation::CubicSpline => {
            let (out0, in1) = (value(i, 2), value(i + 1, 0));
            quat(
                (0..width)
                    .map(|c| oracle_cubic(a[c], out0[c], in1[c], b[c], s, t1 - t0))
                    .collect(),
            )
        }
    }
}

/// A small deterministic generator (no new package).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

/// Random keys for one sampler: uneven intervals, unit quaternions of random sign for rotations.
fn random_keys(
    rng: &mut Lcg,
    interpolation: Interpolation,
    space: Space,
    width: usize,
) -> (Vec<f32>, Vec<f32>) {
    let n = 2 + (rng.next() * 6.0) as usize;
    let mut t = rng.range(-0.2, 0.5);
    let times: Vec<f32> = (0..n)
        .map(|_| {
            let now = t as f32;
            t += rng.range(0.05, 1.0);
            now
        })
        .collect();
    let mut values = Vec::new();
    for _ in 0..n {
        for slot in 0..interpolation.per_key() {
            let tangent = interpolation == Interpolation::CubicSpline && slot != 1;
            let v: Vec<f64> = (0..width).map(|_| rng.range(-1.0, 1.0)).collect();
            let v = if space == Space::Quaternion && !tangent {
                let sign = if rng.next() < 0.5 { -1.0 } else { 1.0 };
                unit(v).into_iter().map(|x| x * sign).collect()
            } else if tangent {
                v.into_iter().map(|x| x * 0.6).collect()
            } else {
                v
            };
            values.extend(v.into_iter().map(|x| x as f32));
        }
    }
    (times, values)
}

#[test]
fn every_interpolation_matches_the_oracle_at_every_time() {
    let mut rng = Lcg(0x05EE_DDE4);
    let mut worst = 0.0f64;
    let mut samples = 0usize;
    for interpolation in [
        Interpolation::Step,
        Interpolation::Linear,
        Interpolation::CubicSpline,
    ] {
        for (space, width) in [
            (Space::Vector, 3),
            (Space::Vector, 5),
            (Space::Quaternion, 4),
        ] {
            for _ in 0..40 {
                let (times, values) = random_keys(&mut rng, interpolation, space, width);
                let keys = Keys::new(interpolation, space, width, times.clone(), values.clone())
                    .expect("valid keys");
                // the oracle reads what the sampler keeps (rotation keys normalized on load)
                let kept: Vec<f64> =
                    if space == Space::Quaternion && interpolation != Interpolation::CubicSpline {
                        values
                            .chunks(4)
                            .flat_map(|q| unit(q.iter().map(|v| f64::from(*v)).collect()))
                            .collect()
                    } else {
                        values.iter().map(|v| f64::from(*v)).collect()
                    };
                let times64: Vec<f64> = times.iter().map(|t| f64::from(*t)).collect();
                let (lo, hi) = (times64[0] - 0.5, times64[times64.len() - 1] + 0.5);
                let at: Vec<f64> = (0..=400)
                    .map(|k| lo + (hi - lo) * f64::from(k) / 400.0)
                    .chain(times64.iter().copied())
                    .collect();
                let mut out = vec![0.0f32; width];
                for t in at {
                    keys.sample(t as f32, &mut out);
                    let want = oracle(
                        interpolation,
                        space,
                        width,
                        &times64,
                        &kept,
                        f64::from(t as f32),
                    );
                    let mut err = out
                        .iter()
                        .zip(&want)
                        .map(|(g, w)| (f64::from(*g) - w).abs())
                        .fold(0.0, f64::max);
                    if space == Space::Quaternion {
                        // q and -q are one rotation
                        let flipped = out
                            .iter()
                            .zip(&want)
                            .map(|(g, w)| (f64::from(*g) + w).abs())
                            .fold(0.0, f64::max);
                        err = err.min(flipped);
                        let len: f32 = out.iter().map(|v| v * v).sum::<f32>().sqrt();
                        assert!((len - 1.0).abs() < 1e-5, "a rotation of length {len}");
                    }
                    assert!(
                        err < 2e-5,
                        "{interpolation:?} {space:?} at {t}: {out:?} against the oracle's {want:?}"
                    );
                    worst = worst.max(err);
                    samples += 1;
                }
            }
        }
    }
    println!("ANIM_ORACLE samples={samples} max_abs_err={worst:.3e}");
}

#[test]
fn cubic_tangents_are_scaled_by_the_key_interval() {
    // one value 0 -> 0 over 4 s, an out-tangent of 1: at the middle Hermite's h10 (0.125) times dt (4) = 0.5
    let keys = Keys::new(
        Interpolation::CubicSpline,
        Space::Vector,
        1,
        vec![0.0, 4.0],
        vec![0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
    )
    .unwrap();
    let mut out = [0.0];
    keys.sample(2.0, &mut out);
    assert!(
        (out[0] - 0.5).abs() < 1e-6,
        "{out:?}: unscaled would be 0.125"
    );
    assert!((f64::from(out[0]) - oracle_cubic(0.0, 1.0, 0.0, 0.0, 0.5, 4.0)).abs() < 1e-6);
}

#[test]
fn rotations_take_the_short_way_and_stay_unit() {
    // the second key is the first's negation turned a little: the short way is the small turn
    let (a, b) = (about_z(0.2), about_z(0.4).map(|v| -v));
    let keys = Keys::new(
        Interpolation::Linear,
        Space::Quaternion,
        4,
        vec![0.0, 1.0],
        [a, b].concat(),
    )
    .unwrap();
    let mut out = [0.0; 4];
    keys.sample(0.5, &mut out);
    let angle = 2.0 * out[2].atan2(out[3]);
    let angle = if angle.abs() > std::f32::consts::PI {
        angle - std::f32::consts::TAU * angle.signum()
    } else {
        angle
    };
    assert!((angle.abs() - 0.3).abs() < 1e-4, "half way turned {angle}");
    // keys that are not unit are normalized on load; a cubic's result is normalized after the spline
    let keys = Keys::new(
        Interpolation::Step,
        Space::Quaternion,
        4,
        vec![0.0],
        vec![0.0, 0.0, 0.0, 2.0],
    )
    .unwrap();
    keys.sample(0.0, &mut out);
    assert_eq!(out, [0.0, 0.0, 0.0, 1.0]);
}

#[test]
fn keys_that_break_the_rules_are_refused() {
    let k = |i, s, w, t: Vec<f32>, v: Vec<f32>| Keys::new(i, s, w, t, v).map(|_| ());
    use Interpolation::*;
    use Space::*;
    assert!(k(Linear, Vector, 1, vec![], vec![]).is_err());
    assert!(k(Linear, Vector, 1, vec![0.0, 0.0], vec![1.0, 2.0]).is_err());
    assert!(k(Linear, Vector, 1, vec![1.0, 0.5], vec![1.0, 2.0]).is_err());
    assert!(k(Linear, Vector, 1, vec![0.0, f32::NAN], vec![1.0, 2.0]).is_err());
    assert!(k(Linear, Vector, 1, vec![0.0, 1.0], vec![1.0, f32::INFINITY]).is_err());
    assert!(k(CubicSpline, Vector, 1, vec![0.0, 1.0], vec![1.0, 2.0]).is_err());
    assert!(k(Linear, Quaternion, 3, vec![0.0], vec![0.0; 3]).is_err());
    assert!(k(Linear, Quaternion, 4, vec![0.0], vec![0.0; 4]).is_err());
    assert!(k(Step, Vector, 2, vec![0.0, 1.0], vec![0.0; 4]).is_ok());
}

// ------------------------------------------------------------------------------------------------- the rig

fn rig_of(bytes: &[u8]) -> (Rig, glb::Glb<'_>) {
    let model = glb::read(bytes).expect("the model reads");
    let rig = model.rig.clone().expect("a rig");
    (rig, model)
}

fn posed(rig: &Rig, clip: Option<(usize, f32)>) -> Vec<Vec<[f32; 3]>> {
    let mut pose = Pose::default();
    rig.pose(clip, &mut pose);
    (0..rig.deforms.len())
        .map(|i| {
            let (mut p, mut n) = (Vec::new(), Vec::new());
            rig.deform(&pose, i, &mut p, &mut n);
            assert!(n.iter().all(|v| {
                let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                (l - 1.0).abs() < 1e-4
            }));
            p
        })
        .collect()
}

fn max_gap(a: &[[f32; 3]], b: &[[f32; 3]]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(p, q)| (0..3).map(|d| (p[d] - q[d]).abs()).fold(0.0, f32::max))
        .fold(0.0, f32::max)
}

#[test]
fn the_tail_keeps_its_rig_and_its_bind_pose_round_trips() {
    let bytes = fixture::tail();
    let (rig, model) = rig_of(&bytes);
    assert_eq!(rig.joint_count(), 3);
    let clips: Vec<(&str, f32)> = rig
        .clips
        .iter()
        .map(|c| (c.name.as_str(), c.duration))
        .collect();
    assert_eq!(clips, [("wag", 1.6), ("curves", 1.5)]);
    assert_eq!(rig.deforms[0].morphs.len(), 1);
    assert!(model.findings.is_empty(), "{:?}", model.findings);
    // the rest pose is the bind pose: every vertex where the file put it
    let rest = posed(&rig, None);
    assert!(max_gap(&rest[0], &rig.deforms[0].positions) < 1e-5);
    // and the wag's first key is the rest pose too
    assert!(max_gap(&posed(&rig, Some((0, 0.0)))[0], &rest[0]) < 1e-5);
}

/// The ring of vertices at height index `ring` (the tail's rings are 13 vertices each).
fn ring(p: &[[f32; 3]], ring: usize) -> &[[f32; 3]] {
    &p[ring * 13..ring * 13 + 13]
}

fn mean(p: &[[f32; 3]]) -> [f32; 3] {
    let n = p.len() as f32;
    let s = p
        .iter()
        .fold([0.0; 3], |a, v| [a[0] + v[0], a[1] + v[1], a[2] + v[2]]);
    [s[0] / n, s[1] / n, s[2] / n]
}

fn z_half_extent(p: &[[f32; 3]]) -> f32 {
    let (lo, hi) = p.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| {
        (lo.min(v[2]), hi.max(v[2]))
    });
    (hi - lo) / 2.0
}

#[test]
fn the_tail_wags_steps_and_puffs() {
    let bytes = fixture::tail();
    let (rig, _) = rig_of(&bytes);
    // wag at 0.4 s: both joints turned +z, so the tip swings toward -x
    let wag = posed(&rig, Some((0, 0.4)));
    assert!(
        mean(ring(&wag[0], 16))[0] < -0.5,
        "{:?}",
        mean(ring(&wag[0], 16))
    );
    let back = posed(&rig, Some((0, 1.2)));
    assert!(mean(ring(&back[0], 16))[0] > 0.5);
    // curves: the tip's STEP scale holds 1 until 0.75 s, then 1.6
    let before = z_half_extent(ring(&posed(&rig, Some((1, 0.74)))[0], 16));
    let after = z_half_extent(ring(&posed(&rig, Some((1, 0.76)))[0], 16));
    assert!((after / before - 1.6).abs() < 0.02, "{before} -> {after}");
    // the puff weight's CUBICSPLINE runs 0 -> 1 over the first second; z is untouched by the root's lift and the
    // mid joint's turn about z, so ring 1's z extent is its radius plus the delta times the weight
    let y = TAIL_HEIGHT / 16.0;
    let base = 0.32 * (1.0 - 0.75 * y / TAIL_HEIGHT) + 0.04;
    let delta = 0.12 * y / TAIL_HEIGHT;
    let at = |t: f32| z_half_extent(ring(&posed(&rig, Some((1, t)))[0], 1));
    assert!((at(0.0) - base).abs() < 1e-4);
    assert!(
        (at(1.0) - (base + delta)).abs() < 1e-4,
        "{} vs {}",
        at(1.0),
        base + delta
    );
    // the root's CUBICSPLINE lift: the clip's start is its first value, the base ring moves with it in between
    assert!(mean(ring(&posed(&rig, Some((1, 0.5)))[0], 0))[0] > 0.15);
    // past the end the clip holds its last pose
    assert!(
        max_gap(
            &posed(&rig, Some((1, 9.0)))[0],
            &posed(&rig, Some((1, 1.5)))[0]
        ) < 1e-6
    );
    assert!(rig.clips[1]
        .channels
        .iter()
        .any(|c| c.property == Property::Weights
            && c.keys.interpolation() == Interpolation::CubicSpline));
}

#[test]
fn the_khronos_fox_keeps_24_joints_three_clips_and_its_bind_pose() {
    let (rig, model) = rig_of(fixture::FOX);
    assert_eq!(rig.joint_count(), 24);
    let names: Vec<&str> = rig.clips.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Survey", "Walk", "Run"]);
    assert!((rig.clips[0].duration - 3.416_666_7).abs() < 1e-5);
    assert!(model.findings.is_empty(), "{:?}", model.findings);
    let (lo, hi) = model.bounds;
    let size = (0..3).map(|d| hi[d] - lo[d]).fold(0.0, f32::max);
    // the joints at rest put every vertex back where the static reader draws it (its mesh node's transform)
    let rest = posed(&rig, None);
    let gap = max_gap(&rest[0], &model.primitives[0].positions);
    println!("ANIM_FOX_BIND max_gap={gap:.3e} size={size:.1}");
    assert!(
        gap < size * 1e-4,
        "bind pose off by {gap} on a model {size} across"
    );
    // Survey moves the fox: a second in, some vertex has moved a twentieth of the fox
    let moved = max_gap(&posed(&rig, Some((0, 1.0)))[0], &rest[0]);
    assert!(moved > size * 0.05, "moved {moved}");
}

// ------------------------------------------------------------------------------------------------- the bounds

/// One edit of a fixture's JSON.
type Edit = Box<dyn FnOnce(&mut Value)>;

/// The GLB with its JSON edited.
fn edited(bytes: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut doc: Value = serde_json::from_slice(&bytes[20..20 + len]).unwrap();
    let bin_len = u32::from_le_bytes(bytes[20 + len..24 + len].try_into().unwrap()) as usize;
    let bin = &bytes[28 + len..28 + len + bin_len];
    edit(&mut doc);
    fixture::glb(&doc, bin)
}

/// The tail with `edit` applied: what the reader kept and said.
fn read_edited(edit: impl FnOnce(&mut Value)) -> (Option<Rig>, Vec<String>, usize) {
    let bytes = edited(&fixture::tail(), edit);
    let model = glb::read(&bytes).expect("the model still reads");
    (model.rig, model.findings, model.primitives.len())
}

#[test]
fn a_broken_clip_is_dropped_with_a_finding_and_the_others_play() {
    let cases: Vec<(&str, Edit)> = vec![
        (
            "a channel on a matrix node",
            Box::new(|d: &mut Value| {
                d["nodes"][1]["matrix"] =
                    serde_json::json!([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]);
            }),
        ),
        (
            "a target path it does not read",
            Box::new(|d: &mut Value| {
                d["animations"][0]["channels"][0]["target"]["path"] = "pointer".into()
            }),
        ),
        (
            "a sampler that does not exist",
            Box::new(|d: &mut Value| d["animations"][0]["channels"][0]["sampler"] = 9.into()),
        ),
        (
            "a property driven twice",
            Box::new(|d: &mut Value| {
                d["animations"][0]["channels"][1]["target"]["node"] = 1.into()
            }),
        ),
        (
            "an unknown interpolation",
            Box::new(|d: &mut Value| {
                d["animations"][0]["samplers"][0]["interpolation"] = "BEZIER".into()
            }),
        ),
        (
            "values that do not match the keys",
            Box::new(|d: &mut Value| {
                // the wag's rotations read as the curves' translations
                let lift = d["animations"][1]["samplers"][0]["output"].clone();
                d["animations"][0]["samplers"][0]["output"] = lift;
            }),
        ),
        (
            "times that do not match the values",
            Box::new(|d: &mut Value| {
                // the bend's two times against the wag's five rotations
                let times = d["animations"][1]["samplers"][3]["input"].clone();
                d["animations"][0]["samplers"][0]["input"] = times;
            }),
        ),
        (
            "times that do not increase",
            Box::new(|d: &mut Value| {
                // the puff's six weights (0, 0, 2, -1, 1, 0) read as key times
                let times = d["animations"][1]["samplers"][2]["output"].clone();
                d["animations"][0]["samplers"][0]["input"] = times;
            }),
        ),
    ];
    for (what, edit) in cases {
        let (rig, findings, primitives) = read_edited(edit);
        let rig = rig.unwrap_or_else(|| panic!("{what}: the rig is kept"));
        assert_eq!(primitives, 1);
        assert_eq!(
            rig.clips
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            if what == "a channel on a matrix node" {
                // both clips drive node 1
                vec![]
            } else {
                vec!["curves"]
            },
            "{what}: {findings:?}"
        );
        assert!(
            findings
                .iter()
                .any(|f| f.starts_with("clip 1 is not played")),
            "{what}: {findings:?}"
        );
    }
}

#[test]
fn a_rig_past_its_bounds_is_a_finding_and_the_model_draws_flattened() {
    let cases: Vec<(&str, Edit)> = vec![
        (
            "a skin of 300 joints",
            Box::new(|d: &mut Value| d["skins"][0]["joints"] = serde_json::json!(vec![1; 300])),
        ),
        (
            "a joint named twice",
            Box::new(|d: &mut Value| d["skins"][0]["joints"] = serde_json::json!([1, 1, 3])),
        ),
        (
            "a joint past the skin",
            Box::new(|d: &mut Value| d["skins"][0]["joints"] = serde_json::json!([1])),
        ),
        (
            "a skin that does not exist",
            Box::new(|d: &mut Value| d["nodes"][0]["skin"] = 4.into()),
        ),
        (
            "a skinned mesh without weights",
            Box::new(|d: &mut Value| {
                d["meshes"][0]["primitives"][0]["attributes"]
                    .as_object_mut()
                    .unwrap()
                    .remove("WEIGHTS_0");
            }),
        ),
        (
            "a node with two parents",
            // the mesh node also names the tip: no cycle, which the static reader refuses on its own
            Box::new(|d: &mut Value| d["nodes"][0]["children"] = serde_json::json!([3])),
        ),
        (
            "a malformed skin",
            Box::new(|d: &mut Value| d["skins"][0] = serde_json::json!({"joints": "all"})),
        ),
    ];
    for (what, edit) in cases {
        let (rig, findings, primitives) = read_edited(edit);
        assert!(rig.is_none(), "{what}: kept");
        assert_eq!(primitives, 1, "{what}: still drawn");
        assert!(
            findings
                .iter()
                .any(|f| f.starts_with("the rig is not kept")),
            "{what}: {findings:?}"
        );
    }
}

#[test]
fn clips_past_the_limit_keep_the_first_and_say_so() {
    let (rig, findings, _) = read_edited(|d| {
        let one = d["animations"][0].clone();
        d["animations"] = Value::Array(vec![one; vulpine_gpui_scene3d::anim::MAX_CLIPS + 1]);
    });
    assert_eq!(
        rig.unwrap().clips.len(),
        vulpine_gpui_scene3d::anim::MAX_CLIPS
    );
    assert!(findings
        .iter()
        .any(|f| f.contains("clips: the first 64 are kept")));
}

#[test]
fn a_static_model_has_no_rig_and_no_finding() {
    let bytes = fixture::showcase();
    let model = glb::read(&bytes).unwrap();
    assert!(model.rig.is_none());
    assert!(model.findings.is_empty(), "{:?}", model.findings);
}

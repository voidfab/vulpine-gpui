//! The rig reader: a GLB's skins, morph targets and animation clips kept as an [`anim::Rig`], every count bounded
//! ([`anim`]'s limits). A rig that cannot be kept is one finding and the model draws flattened; a clip that cannot be
//! kept is one finding and the others play.

use std::collections::{BTreeMap, HashSet};

use serde_json::Value;

use super::json::{AnimationJ, SkinJ};
use super::{malformed, smooth_normals, GlbError, Primitive, Reader, MAX_DEPTH};
use vulpine_gpui_scene3d::anim::math::IDENTITY;
use vulpine_gpui_scene3d::anim::{
    self, Channel, Clip, Deform, Interpolation, Keys, Local, Morph, Node, Property, Rig, Skin,
    Space,
};

/// Where a drawn primitive came from: its node, its mesh and its index in the mesh.
pub(super) struct Source {
    pub(super) node: usize,
    pub(super) mesh: usize,
    pub(super) primitive: usize,
}

/// The rig of a model with skins, clips or morph targets (`None` for a static model, or with a finding).
pub(super) fn read(
    reader: &Reader<'_, '_>,
    sources: &[Source],
    primitives: &[Primitive],
    findings: &mut Vec<String>,
) -> Option<Rig> {
    let doc = reader.doc;
    let morphs = sources.iter().any(|s| {
        doc.meshes
            .get(s.mesh)
            .and_then(|m| m.primitives.get(s.primitive))
            .is_some_and(|p| !p.targets.is_empty())
    });
    if doc.skins.is_empty() && doc.animations.is_empty() && !morphs {
        return None;
    }
    match build(reader, sources, primitives, findings) {
        Ok(rig) => Some(rig),
        Err(why) => {
            findings.push(format!(
                "the rig is not kept ({why}): {} skin(s) and {} clip(s) not played, the model is drawn as flattened",
                doc.skins.len(),
                doc.animations.len()
            ));
            None
        }
    }
}

fn build(
    reader: &Reader<'_, '_>,
    sources: &[Source],
    primitives: &[Primitive],
    findings: &mut Vec<String>,
) -> Result<Rig, GlbError> {
    let doc = reader.doc;
    let (nodes, order) = hierarchy(reader)?;
    let skins = doc
        .skins
        .iter()
        .enumerate()
        .map(|(i, v)| skin(reader, i, v, nodes.len()))
        .collect::<Result<Vec<_>, _>>()?;
    if skins.iter().map(|s| s.joints.len()).sum::<usize>() > anim::MAX_JOINTS * 4 {
        return Err(GlbError::Limit {
            what: "the joints over every skin",
            limit: (anim::MAX_JOINTS * 4) as u64,
            got: skins.iter().map(|s| s.joints.len()).sum::<usize>() as u64,
        });
    }
    let mut deforms = Vec::with_capacity(sources.len());
    for (source, drawn) in sources.iter().zip(primitives) {
        deforms.push(deform(reader, source, drawn, &skins, findings)?);
    }
    let mut rig = Rig {
        nodes,
        order,
        skins,
        clips: Vec::new(),
        deforms,
    };
    let work = rig.work();
    if work > anim::MAX_FRAME_WORK {
        findings.push(format!(
            "posing costs {work} vertex steps, over the CPU's {}: the model is posed once at rest and its {} clip(s) \
             are not played",
            anim::MAX_FRAME_WORK,
            doc.animations.len()
        ));
        return Ok(rig);
    }
    rig.clips = clips(reader, &rig, findings);
    Ok(rig)
}

/// Every node's parent, rest transform and default weights, and an order with each node after its parent.
fn hierarchy(reader: &Reader<'_, '_>) -> Result<(Vec<Node>, Vec<usize>), GlbError> {
    let doc = reader.doc;
    let count = doc.nodes.len();
    let mut parent = vec![None; count];
    for (p, n) in doc.nodes.iter().enumerate() {
        for &c in &n.children {
            let slot = parent.get_mut(c).ok_or_else(|| {
                malformed(format!("node {p} names child {c}, which does not exist"))
            })?;
            if slot.replace(p).is_some() {
                return Err(malformed(format!("node {c} has two parents")));
            }
        }
    }
    let mut nodes = Vec::with_capacity(count);
    for (i, n) in doc.nodes.iter().enumerate() {
        let rest = match n.matrix {
            Some(m) => Local::Matrix(m),
            None => {
                let mut r = n.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]);
                let len = r.iter().map(|v| v * v).sum::<f32>().sqrt();
                if !len.is_finite() || len < 1e-6 {
                    return Err(malformed(format!("node {i}'s rotation has zero length")));
                }
                r.iter_mut().for_each(|v| *v /= len);
                Local::Trs(
                    n.translation.unwrap_or([0.0; 3]),
                    r,
                    n.scale.unwrap_or([1.0; 3]),
                )
            }
        };
        let targets = n
            .mesh
            .and_then(|m| doc.meshes.get(m))
            .and_then(|m| m.primitives.first())
            .map_or(0, |p| p.targets.len());
        let mesh_weights = n
            .mesh
            .and_then(|m| doc.meshes.get(m))
            .and_then(|m| m.weights.clone());
        let mut weights = n.weights.clone().or(mesh_weights).unwrap_or_default();
        weights.resize(targets, 0.0);
        let finite = match rest {
            Local::Trs(t, _, s) => t.iter().chain(&s).all(|v| v.is_finite()),
            Local::Matrix(m) => m.iter().all(|v| v.is_finite()),
        };
        if !finite || !weights.iter().all(|w| w.is_finite()) {
            return Err(malformed(format!(
                "node {i}'s transform or weights are not finite"
            )));
        }
        nodes.push(Node {
            parent: parent[i],
            rest,
            weights,
        });
    }
    let mut order = Vec::with_capacity(count);
    let mut stack: Vec<(usize, usize)> = (0..count)
        .rev()
        .filter(|i| parent[*i].is_none())
        .map(|i| (i, 0))
        .collect();
    while let Some((n, depth)) = stack.pop() {
        if depth > MAX_DEPTH {
            return Err(malformed("the node graph is too deep"));
        }
        order.push(n);
        stack.extend(doc.nodes[n].children.iter().rev().map(|&c| (c, depth + 1)));
    }
    if order.len() != count {
        return Err(malformed("the node graph has a cycle"));
    }
    Ok((nodes, order))
}

fn skin(reader: &Reader<'_, '_>, i: usize, value: &Value, nodes: usize) -> Result<Skin, GlbError> {
    let s: SkinJ =
        serde_json::from_value(value.clone()).map_err(|e| malformed(format!("skin {i}: {e}")))?;
    if s.joints.is_empty() || s.joints.len() > anim::MAX_JOINTS {
        return Err(GlbError::Limit {
            what: "a skin's joints",
            limit: anim::MAX_JOINTS as u64,
            got: s.joints.len() as u64,
        });
    }
    let mut seen = HashSet::new();
    if let Some(bad) = s.joints.iter().find(|&&j| j >= nodes || !seen.insert(j)) {
        return Err(malformed(format!(
            "skin {i} names joint {bad} twice or out of range"
        )));
    }
    let inverse_bind = match s.inverse_bind_matrices {
        Some(ix) => {
            let kind = reader
                .doc
                .accessors
                .get(ix)
                .map(|a| (a.kind.as_str(), a.component_type));
            if kind != Some(("MAT4", 5126)) {
                return Err(malformed(format!(
                    "skin {i}'s inverse bind matrices are not float MAT4"
                )));
            }
            let m = reader.floats::<16>(ix, "inverseBindMatrices")?;
            if m.len() < s.joints.len() || !m.iter().flatten().all(|v| v.is_finite()) {
                return Err(malformed(format!(
                    "skin {i} has too few or non-finite inverse bind matrices"
                )));
            }
            m[..s.joints.len()].to_vec()
        }
        None => vec![IDENTITY; s.joints.len()],
    };
    Ok(Skin {
        joints: s.joints,
        inverse_bind,
    })
}

impl Reader<'_, '_> {
    /// A JOINTS accessor: unsigned byte or short VEC4, not normalized.
    fn joints(&self, ix: usize) -> Result<Vec<[u16; 4]>, GlbError> {
        let acc = self
            .doc
            .accessors
            .get(ix)
            .ok_or_else(|| malformed(format!("accessor {ix} does not exist")))?;
        let size = match (acc.kind.as_str(), acc.component_type, acc.normalized) {
            ("VEC4", 5121, false) => 1,
            ("VEC4", 5123, false) => 2,
            _ => {
                return Err(malformed(format!(
                    "JOINTS_0 accessor {ix} is not unsigned byte or short VEC4"
                )))
            }
        };
        Ok(self
            .elements(ix, acc, 4 * size, "JOINTS_0")?
            .map(|b| {
                std::array::from_fn(|k| match size {
                    1 => u16::from(b[k]),
                    _ => u16::from_le_bytes([b[2 * k], b[2 * k + 1]]),
                })
            })
            .collect())
    }
}

fn deform(
    reader: &Reader<'_, '_>,
    source: &Source,
    drawn: &Primitive,
    skins: &[Skin],
    findings: &mut Vec<String>,
) -> Result<Deform, GlbError> {
    let doc = reader.doc;
    let node = &doc.nodes[source.node];
    let prim = &doc.meshes[source.mesh].primitives[source.primitive];
    let at = format!("mesh {} primitive {}", source.mesh, source.primitive);
    let positions = reader.floats::<3>(prim.attributes["POSITION"], "POSITION")?;
    let n = positions.len();
    let normals = match prim.attributes.get("NORMAL") {
        Some(&ix) => reader.floats::<3>(ix, "NORMAL")?,
        None => smooth_normals(&positions, &drawn.indices),
    };
    let skin = match node.skin {
        Some(s) if s < skins.len() => Some(s),
        Some(s) => return Err(malformed(format!("node {} names skin {s}", source.node))),
        None => None,
    };
    let (mut joints, mut weights) = (Vec::new(), Vec::new());
    if let Some(s) = skin {
        let (Some(&j), Some(&w)) = (
            prim.attributes.get("JOINTS_0"),
            prim.attributes.get("WEIGHTS_0"),
        ) else {
            return Err(malformed(format!(
                "{at} is skinned without JOINTS_0 and WEIGHTS_0"
            )));
        };
        if prim.attributes.contains_key("JOINTS_1") {
            findings.push(format!(
                "{at}: joint influences past the first four are not drawn"
            ));
        }
        joints = reader.joints(j)?;
        weights = reader.floats::<4>(w, "WEIGHTS_0")?;
        if joints.len() != n || weights.len() != n {
            return Err(malformed(format!(
                "{at}: joints or weights do not match its positions"
            )));
        }
        let limit = skins[s].joints.len();
        for (v, (js, ws)) in joints.iter().zip(weights.iter_mut()).enumerate() {
            let sum: f32 = ws.iter().sum();
            if !sum.is_finite() || sum < 1e-6 || ws.iter().any(|w| *w < 0.0) {
                return Err(malformed(format!(
                    "{at}: vertex {v}'s weights do not sum to one"
                )));
            }
            ws.iter_mut().for_each(|w| *w /= sum);
            if js
                .iter()
                .zip(ws.iter())
                .any(|(j, w)| *w > 0.0 && usize::from(*j) >= limit)
            {
                return Err(malformed(format!(
                    "{at}: vertex {v} names a joint past its skin's {limit}"
                )));
            }
        }
    }
    if prim.targets.len() > anim::MAX_MORPH_TARGETS {
        return Err(GlbError::Limit {
            what: "a primitive's morph targets",
            limit: anim::MAX_MORPH_TARGETS as u64,
            got: prim.targets.len() as u64,
        });
    }
    let mut morphs = Vec::with_capacity(prim.targets.len());
    for (k, target) in prim.targets.iter().enumerate() {
        let target: BTreeMap<String, usize> = serde_json::from_value(target.clone())
            .map_err(|e| malformed(format!("{at} morph target {k}: {e}")))?;
        let read = |name: &str| -> Result<Vec<[f32; 3]>, GlbError> {
            match target.get(name) {
                Some(&ix) => {
                    let v = reader.floats::<3>(ix, name)?;
                    if v.len() == n && v.iter().flatten().all(|x| x.is_finite()) {
                        Ok(v)
                    } else {
                        Err(malformed(format!(
                            "{at} morph target {k}'s {name} does not match its positions"
                        )))
                    }
                }
                None => Ok(Vec::new()),
            }
        };
        let mut positions = read("POSITION")?;
        if positions.is_empty() {
            positions = vec![[0.0; 3]; n];
        }
        morphs.push(Morph {
            positions,
            normals: read("NORMAL")?,
        });
    }
    Ok(Deform {
        node: source.node,
        skin,
        positions,
        normals,
        joints,
        weights,
        morphs,
    })
}

/// The file's clips, each kept or dropped with a finding.
fn clips(reader: &Reader<'_, '_>, rig: &Rig, findings: &mut Vec<String>) -> Vec<Clip> {
    let all = &reader.doc.animations;
    if all.len() > anim::MAX_CLIPS {
        findings.push(format!(
            "{} clips: the first {} are kept",
            all.len(),
            anim::MAX_CLIPS
        ));
    }
    let mut budget = (0usize, 0usize);
    let mut out = Vec::new();
    for (i, value) in all.iter().take(anim::MAX_CLIPS).enumerate() {
        match clip(reader, rig, i, value, &mut budget) {
            Ok(c) => out.push(c),
            Err(why) => findings.push(format!("clip {} is not played: {why}", i + 1)),
        }
    }
    out
}

/// A clip's name for a report: no control characters, at most 64 characters, `clip N` when it has none.
fn clip_name(name: Option<&str>, i: usize) -> String {
    let name: String = name
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(64)
        .collect();
    if name.trim().is_empty() {
        format!("clip {}", i + 1)
    } else {
        name
    }
}

fn clip(
    reader: &Reader<'_, '_>,
    rig: &Rig,
    i: usize,
    value: &Value,
    budget: &mut (usize, usize),
) -> Result<Clip, String> {
    let doc = reader.doc;
    let a: AnimationJ =
        serde_json::from_value(value.clone()).map_err(|e| format!("malformed: {e}"))?;
    if a.channels.len() > anim::MAX_CHANNELS || a.samplers.len() > anim::MAX_CHANNELS {
        return Err(format!("over {} channels", anim::MAX_CHANNELS));
    }
    let mut seen = HashSet::new();
    let mut channels = Vec::with_capacity(a.channels.len());
    for ch in &a.channels {
        // glTF: a channel without a target node is ignored
        let Some(node) = ch.target.node else { continue };
        let target = rig
            .nodes
            .get(node)
            .ok_or_else(|| format!("node {node} does not exist"))?;
        if matches!(target.rest, Local::Matrix(_)) {
            return Err(format!(
                "node {node} has a matrix, which a clip may not animate"
            ));
        }
        let (property, space, width, kind) = match ch.target.path.as_str() {
            "translation" => (Property::Translation, Space::Vector, 3, "VEC3"),
            "rotation" => (Property::Rotation, Space::Quaternion, 4, "VEC4"),
            "scale" => (Property::Scale, Space::Vector, 3, "VEC3"),
            "weights" if !target.weights.is_empty() => (
                Property::Weights,
                Space::Vector,
                target.weights.len(),
                "SCALAR",
            ),
            "weights" => return Err(format!("node {node}'s weights have no morph targets")),
            // KHR_animation_pointer and the like: not this reader's
            other => return Err(format!("target path {other:?} is not read")),
        };
        if !seen.insert((node, property)) {
            return Err(format!("node {node}'s {} is driven twice", ch.target.path));
        }
        let sampler = a
            .samplers
            .get(ch.sampler)
            .ok_or_else(|| format!("sampler {} does not exist", ch.sampler))?;
        let interpolation = Interpolation::parse(sampler.interpolation.as_deref())
            .ok_or_else(|| format!("interpolation {:?} is not glTF's", sampler.interpolation))?;
        let accessor = |ix: usize| doc.accessors.get(ix);
        let input_ok = accessor(sampler.input)
            .is_some_and(|a| a.kind == "SCALAR" && a.component_type == 5126 && !a.normalized);
        if !input_ok {
            return Err("key times are not float SCALAR".into());
        }
        // core glTF: float values, or normalized integers for rotations and weights
        let integers = matches!(property, Property::Rotation | Property::Weights);
        let output_ok = accessor(sampler.output).is_some_and(|a| {
            a.kind == kind
                && match a.component_type {
                    5126 => !a.normalized,
                    5120..=5123 => a.normalized && integers,
                    _ => false,
                }
        });
        if !output_ok {
            return Err(format!("{}'s values are not {kind}", ch.target.path));
        }
        let times: Vec<f32> = reader
            .floats::<1>(sampler.input, "key times")
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|[t]| t)
            .collect();
        budget.0 += times.len();
        let values: Vec<f32> = match property {
            Property::Weights => reader
                .floats::<1>(sampler.output, "weights")
                .map(|v| v.into_iter().flatten().collect()),
            Property::Rotation => reader
                .floats::<4>(sampler.output, "rotation")
                .map(|v| v.into_iter().flatten().collect()),
            _ => reader
                .floats::<3>(sampler.output, &ch.target.path)
                .map(|v| v.into_iter().flatten().collect()),
        }
        .map_err(|e| e.to_string())?;
        budget.1 += values.len();
        if budget.0 > anim::MAX_KEYS || budget.1 > anim::MAX_ANIM_FLOATS {
            return Err(format!(
                "the clips pass {} keys or {} key values",
                anim::MAX_KEYS,
                anim::MAX_ANIM_FLOATS
            ));
        }
        let keys =
            Keys::new(interpolation, space, width, times, values).map_err(|e| e.to_string())?;
        if keys.end() > anim::MAX_SECONDS {
            return Err(format!("it runs past {} s", anim::MAX_SECONDS));
        }
        channels.push(Channel {
            node,
            property,
            keys,
        });
    }
    if channels.is_empty() {
        return Err("it has no channels".into());
    }
    let duration = channels.iter().map(|c| c.keys.end()).fold(0.0f32, f32::max);
    Ok(Clip {
        name: clip_name(a.name.as_deref(), i),
        duration,
        channels,
    })
}

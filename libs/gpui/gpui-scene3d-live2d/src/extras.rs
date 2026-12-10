//! What a Live2D model's files add beyond its moc3: its physics (A.R.I.A's physics3 solver, `aria_core::physics`), its
//! idle motion (`aria_core::motion`, a motion3: linear, Bezier, stepped and inverse-stepped segments with fades,
//! looped), its expressions ([`Exp3`]: add, multiply and overwrite), its pose ([`Pose3`]: one part of a group shown,
//! cross-faded on a switch), the blink and lip-sync parameter groups and its hit areas.
//!
//! - **Where they are named.** A `.model3.json`'s `FileReferences` (`Physics`, `Motions`, `Expressions`, `Pose`), its
//!   `Groups` and `HitAreas`. A VTube Studio model often names only its moc3 and pages there and keeps the rest in
//!   `<name>.vtube.json` beside it (`FileReferences.IdleAnimation`, expression hotkeys), and its physics as
//!   `<name>.physics3.json` beside it ([`super::moc::physics_path`]); both are read.
//! - **Never fatal.** A file that is missing or does not read leaves that extra out and says why in
//!   [`Extras::notes`]; the model still draws.
//! - Written from the public file formats (Live2D's CubismSpecs) and A.R.I.A's MIT readers; no Cubism Framework
//!   code is used or consulted.

use std::path::{Path, PathBuf};

use aria_core::motion::Motion;
use aria_core::physics::Physics;
use aria_core::rig::RigParameter;
use serde_json::Value;

use super::model::Param;

/// How an expression's value meets the value under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpBlend {
    /// `value` is added (scaled by the weight).
    Add,
    /// The value under it is multiplied by `value` (blended from 1 by the weight).
    Multiply,
    /// The value under it is replaced by `value` (blended by the weight).
    Overwrite,
}

/// An exp3 expression: the parameters it sets and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Exp3 {
    pub name: String,
    pub fade_in: f32,
    pub fade_out: f32,
    /// (parameter index, value, blend); parameters the model lacks are left out.
    pub params: Vec<(usize, f32, ExpBlend)>,
}

impl Exp3 {
    /// An exp3 file's JSON on a model with `params`.
    pub fn parse(name: &str, json: &Value, params: &[Param]) -> Result<Exp3, String> {
        if json.get("Type").and_then(Value::as_str) != Some("Live2D Expression") {
            return Err(format!("{name}: not a Live2D Expression"));
        }
        let fade = |key: &str| {
            json.get(key)
                .and_then(Value::as_f64)
                .map_or(1.0, |v| v as f32)
                .clamp(0.0, 60.0)
        };
        let mut out = Vec::new();
        for p in json
            .get("Parameters")
            .and_then(Value::as_array)
            .ok_or(format!("{name}: no Parameters"))?
        {
            let (Some(id), Some(value)) = (
                p.get("Id").and_then(Value::as_str),
                p.get("Value").and_then(Value::as_f64),
            ) else {
                continue;
            };
            let blend = match p.get("Blend").and_then(Value::as_str).unwrap_or("Add") {
                "Add" => ExpBlend::Add,
                "Multiply" => ExpBlend::Multiply,
                "Overwrite" => ExpBlend::Overwrite,
                other => return Err(format!("{name}: no blend {other}")),
            };
            if let Some(i) = params.iter().position(|q| q.id == id)
                && value.is_finite()
            {
                out.push((i, value as f32, blend));
            }
        }
        Ok(Exp3 {
            name: name.into(),
            fade_in: fade("FadeInTime"),
            fade_out: fade("FadeOutTime"),
            params: out,
        })
    }

    /// Lays the expression over `values` at `weight` (0..=1), each result clamped to its range.
    pub fn apply(&self, params: &[Param], values: &mut [f32], weight: f32) {
        let w = weight.clamp(0.0, 1.0);
        for &(i, value, blend) in &self.params {
            let (Some(p), Some(v)) = (params.get(i), values.get_mut(i)) else {
                continue;
            };
            let next = match blend {
                ExpBlend::Add => *v + value * w,
                ExpBlend::Multiply => *v * (1.0 + (value - 1.0) * w),
                ExpBlend::Overwrite => *v + (value - *v) * w,
            };
            *v = next.clamp(p.min.min(p.max), p.max.max(p.min));
        }
    }
}

/// One part of a pose3 group: the part, the parts that follow its opacity, and the parameter named as it (the switch
/// the format's models use: the first part of a group whose parameter is above zero is the one shown).
#[derive(Clone, Debug, PartialEq)]
pub struct PosePart {
    pub part: usize,
    pub links: Vec<usize>,
    pub switch: Option<usize>,
}

/// A pose3: groups of parts of which one shows at a time, cross-faded over `fade` seconds on a switch.
#[derive(Clone, Debug, PartialEq)]
pub struct Pose3 {
    pub fade: f32,
    pub groups: Vec<Vec<PosePart>>,
}

/// A switch parameter counts as on above this.
const SWITCH_ON: f32 = 0.001;

impl Pose3 {
    /// A pose3 file's JSON on a model with `parts` and `params`; parts the model lacks are left out.
    pub fn parse(json: &Value, parts: &[String], params: &[Param]) -> Result<Pose3, String> {
        if json.get("Type").and_then(Value::as_str) != Some("Live2D Pose") {
            return Err("pose3: not a Live2D Pose".into());
        }
        let part = |id: &str| parts.iter().position(|p| p == id);
        let mut groups = Vec::new();
        for g in json
            .get("Groups")
            .and_then(Value::as_array)
            .ok_or("pose3: no Groups")?
        {
            let group: Vec<PosePart> = g
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter_map(|e| {
                    let id = e.get("Id")?.as_str()?;
                    Some(PosePart {
                        part: part(id)?,
                        links: e
                            .get("Link")
                            .and_then(Value::as_array)
                            .map(Vec::as_slice)
                            .unwrap_or_default()
                            .iter()
                            .filter_map(|l| part(l.as_str()?))
                            .collect(),
                        switch: params.iter().position(|p| p.id == id),
                    })
                })
                .collect();
            if !group.is_empty() {
                groups.push(group);
            }
        }
        Ok(Pose3 {
            fade: json
                .get("FadeInTime")
                .and_then(Value::as_f64)
                .map_or(0.5, |v| v as f32)
                .clamp(0.0, 60.0),
            groups,
        })
    }

    /// Which entry of each group shows at `values`: the first whose switch is on, else `shown` (the first at start).
    fn chosen(&self, values: &[f32], shown: &[usize]) -> Vec<usize> {
        self.groups
            .iter()
            .enumerate()
            .map(|(g, group)| {
                group
                    .iter()
                    .position(|e| {
                        e.switch
                            .and_then(|s| values.get(s))
                            .is_some_and(|&v| v > SWITCH_ON)
                    })
                    .unwrap_or_else(|| shown.get(g).copied().unwrap_or(0))
            })
            .collect()
    }

    /// The opacities at start: each group's chosen entry full, the rest hidden. Returns what shows.
    pub fn start(&self, values: &[f32], opacities: &mut [f32]) -> Vec<usize> {
        let shown = self.chosen(values, &vec![0; self.groups.len()]);
        for (group, &at) in self.groups.iter().zip(&shown) {
            for (k, e) in group.iter().enumerate() {
                let o = if k == at { 1.0 } else { 0.0 };
                for &p in std::iter::once(&e.part).chain(&e.links) {
                    if let Some(slot) = opacities.get_mut(p) {
                        *slot = o;
                    }
                }
            }
        }
        shown
    }

    /// One step of `dt` seconds: the shown entry of each group fades in, the others fade out and never show more
    /// than the shown one leaves (so a switch never shows both whole, nor a gap). True while anything fades.
    pub fn step(
        &self,
        shown: &mut Vec<usize>,
        values: &[f32],
        opacities: &mut [f32],
        dt: f32,
    ) -> bool {
        *shown = self.chosen(values, shown);
        let rate = if self.fade > 0.0 { dt / self.fade } else { 1.0 };
        let mut moving = false;
        for (group, &at) in self.groups.iter().zip(shown.iter()) {
            let get = |p: usize, o: &[f32]| o.get(p).copied().unwrap_or(0.0);
            let lead = (get(group[at].part, opacities) + rate).min(1.0);
            for (k, e) in group.iter().enumerate() {
                let before = get(e.part, opacities);
                let o = if k == at {
                    lead
                } else {
                    (before - rate).max(0.0).min(1.0 - lead)
                };
                moving |= (o - before).abs() > 1e-6;
                for &p in std::iter::once(&e.part).chain(&e.links) {
                    if let Some(slot) = opacities.get_mut(p) {
                        *slot = o;
                    }
                }
            }
        }
        moving
    }
}

/// What a model's files add, handed to the scene once ([`super::model::Model::extras`]).
#[derive(Default)]
pub struct Extras {
    /// The physics3 solver, loaded on the model's parameters.
    pub physics: Option<Physics>,
    /// The idle motion (the `Idle` group's first, else the VTube Studio idle animation).
    pub idle: Option<Motion>,
    pub expressions: Vec<Exp3>,
    pub pose: Option<Pose3>,
    /// The `EyeBlink` and `LipSync` groups' parameters.
    pub eye_blink: Vec<usize>,
    pub lip_sync: Vec<usize>,
    /// (name, mesh) for each hit area whose mesh the model has.
    pub hit_areas: Vec<(String, usize)>,
    /// What did not read, in words (the model draws without it).
    pub notes: Vec<String>,
}

impl std::fmt::Debug for Extras {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Extras")
            .field("physics", &self.physics.as_ref().map(Physics::output_count))
            .field("idle", &self.idle.as_ref().map(|m| m.duration))
            .field("expressions", &self.expressions.len())
            .field("pose", &self.pose.as_ref().map(|p| p.groups.len()))
            .field("eye_blink", &self.eye_blink)
            .field("lip_sync", &self.lip_sync)
            .field("hit_areas", &self.hit_areas.len())
            .field("notes", &self.notes)
            .finish()
    }
}

impl Extras {
    /// The physics3 file's bytes loaded on `params` (a note when it does not read).
    pub fn load_physics(&mut self, bytes: &[u8], params: &[Param]) {
        match Physics::load(bytes, &rig_of(params)) {
            Ok(p) => self.physics = Some(p),
            Err(e) => self.notes.push(format!("physics3: {e:#}")),
        }
    }

    /// A motion3 file's bytes as the idle motion (a note when it does not read).
    pub fn load_idle(&mut self, bytes: &[u8]) {
        match Motion::load(bytes) {
            Ok(m) => self.idle = Some(m),
            Err(e) => self.notes.push(format!("idle motion3: {e:#}")),
        }
    }
}

/// The parameters as A.R.I.A's solver and player hold them, each at its default.
pub fn rig_of(params: &[Param]) -> Vec<RigParameter> {
    params
        .iter()
        .map(|p| RigParameter {
            id: p.id.clone(),
            min: p.min.min(p.max),
            max: p.max.max(p.min),
            default: p.default,
            value: p.default,
        })
        .collect()
}

/// The names a model's files are read from.
pub struct Sources<'a> {
    /// The `.model3.json`'s JSON, its path and its folder.
    pub model3: &'a Value,
    pub path: &'a Path,
    pub dir: &'a Path,
    /// The physics file's bytes, when there is one ([`super::moc::physics_path`]).
    pub physics: Option<&'a [u8]>,
}

fn read_json(path: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// `<name>.vtube.json` beside the model3.json, when there is one.
/// `file` in `dir`, else (a VTube Studio hotkey names a bare file it keeps in a subfolder, `expression/` and
/// the like) the first subfolder of `dir` that holds it, else `dir/file` (whose read then fails with its path).
fn locate(dir: &Path, file: &str) -> PathBuf {
    let direct = dir.join(file);
    if direct.exists() {
        return direct;
    }
    let mut folders: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    folders.sort();
    folders
        .into_iter()
        .map(|f| f.join(file))
        .find(|p| p.is_file())
        .unwrap_or(direct)
}

fn vtube_of(path: &Path, dir: &Path) -> Option<Value> {
    let stem = path.file_name()?.to_str()?.strip_suffix(".model3.json")?;
    let file = dir.join(format!("{stem}.vtube.json"));
    file.is_file().then(|| read_json(&file).ok()).flatten()
}

/// The idle motion's file: the model3's `Idle` motion group's first entry, else the vtube.json's idle animation.
fn idle_path(src: &Sources<'_>, vtube: Option<&Value>) -> Option<PathBuf> {
    let groups = src
        .model3
        .pointer("/FileReferences/Motions")
        .and_then(Value::as_object);
    let named = groups.and_then(|g| {
        g.iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("idle"))
            .and_then(|(_, list)| list.as_array()?.first()?.get("File")?.as_str())
    });
    named
        .or_else(|| {
            vtube?
                .pointer("/FileReferences/IdleAnimation")?
                .as_str()
                .filter(|s| !s.is_empty())
        })
        .map(|f| locate(src.dir, f))
}

/// The expressions' (name, file): the model3's `Expressions`, else the vtube.json's expression hotkeys.
fn expression_paths(src: &Sources<'_>, vtube: Option<&Value>) -> Vec<(String, PathBuf)> {
    let listed: Vec<(String, PathBuf)> = src
        .model3
        .pointer("/FileReferences/Expressions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|e| {
            let file = e.get("File")?.as_str()?;
            let name = e.get("Name").and_then(Value::as_str).unwrap_or(file);
            Some((name.to_string(), src.dir.join(file)))
        })
        .collect();
    if !listed.is_empty() {
        return listed;
    }
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for h in vtube
        .and_then(|v| v.get("Hotkeys"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        if h.get("Action").and_then(Value::as_str) != Some("ToggleExpression") {
            continue;
        }
        let Some(file) = h
            .get("File")
            .and_then(Value::as_str)
            .filter(|f| f.ends_with(".exp3.json"))
        else {
            continue;
        };
        let path = locate(src.dir, file);
        if out.iter().any(|(_, p)| *p == path) {
            continue;
        }
        let stem = Path::new(file)
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".exp3.json"))
            .unwrap_or(file);
        out.push((stem.to_string(), path));
    }
    out
}

/// The parameters a model3 `Groups` entry named `name` lists.
fn group(model3: &Value, name: &str, params: &[Param]) -> Vec<usize> {
    model3
        .get("Groups")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|g| g.get("Name").and_then(Value::as_str) == Some(name))
        .flat_map(|g| {
            g.get("Ids")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|id| {
            params
                .iter()
                .position(|p| Some(p.id.as_str()) == id.as_str())
        })
        .collect()
}

/// Everything `src` names, on a model with `params`, `parts` and meshes named `meshes`.
pub fn read(src: &Sources<'_>, params: &[Param], parts: &[String], meshes: &[String]) -> Extras {
    let mut extras = Extras::default();
    let vtube = vtube_of(src.path, src.dir);
    if let Some(bytes) = src.physics {
        extras.load_physics(bytes, params);
    }
    if let Some(path) = idle_path(src, vtube.as_ref()) {
        match std::fs::read(&path) {
            Ok(bytes) => extras.load_idle(&bytes),
            Err(e) => extras.notes.push(format!("{}: {e}", path.display())),
        }
    }
    for (name, path) in expression_paths(src, vtube.as_ref()) {
        match read_json(&path).and_then(|j| Exp3::parse(&name, &j, params)) {
            Ok(e) => extras.expressions.push(e),
            Err(e) => extras.notes.push(e),
        }
    }
    if let Some(file) = src
        .model3
        .pointer("/FileReferences/Pose")
        .and_then(Value::as_str)
    {
        match read_json(&src.dir.join(file)).and_then(|j| Pose3::parse(&j, parts, params)) {
            Ok(p) => extras.pose = Some(p),
            Err(e) => extras.notes.push(e),
        }
    }
    extras.eye_blink = group(src.model3, "EyeBlink", params);
    extras.lip_sync = group(src.model3, "LipSync", params);
    extras.hit_areas = src
        .model3
        .get("HitAreas")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|h| {
            let id = h.get("Id")?.as_str()?;
            let mesh = meshes.iter().position(|m| m == id)?;
            let name = h
                .get("Name")
                .and_then(Value::as_str)
                .filter(|n| !n.is_empty())
                .unwrap_or(id);
            Some((name.to_string(), mesh))
        })
        .collect();
    extras
}

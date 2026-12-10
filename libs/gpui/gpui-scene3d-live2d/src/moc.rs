//! A Live2D model read through A.R.I.A's MIT model core (`aria-model-core`, vendored at
//! `libs/gpui/vendor/aria`): a `.model3.json`, its `.moc3`, its texture pages and (when it names one) its
//! physics file. No Cubism Core and no Cubism Framework code: the moc3 is parsed and posed by A.R.I.A's own Rust
//! evaluator (deformers, keyforms, blend shapes, glue, part opacity, multiply/screen colours, the draw-group order).
//!
//! - **Pages** are decoded on up to four threads, premultiplied and halved until their longer edge is at most
//!   [`LoadOptions::max_edge`] (a 4096 page is 64 MiB as RGBA; 27 of them would not fit a tile's budget).
//! - **Followers**: a parameter no mesh or deformer is keyed on, which the physics file names as the main input of a
//!   setting, carries that setting's bound outputs with it ([`Follow`]): a model can turn its head on `ParamAngleXAug`,
//!   a physics output of `ParamAngleX`. A steady-state stand-in read from the file's inputs and outputs; the scene
//!   steps the physics file itself ([`super::life`]) and keeps a follower only for a parameter the solver does not
//!   write (or with physics switched off).
//! - **Extras**: the physics solver, the idle motion, the expressions, the pose, the groups and the hit areas the
//!   model's files name ([`super::extras::read`]), handed to the scene once.
//! - **Parts**: each part's opacity is the caller's ([`Model::pose_with_parts`]: pose3 and a motion's part curves), the
//!   moc3's own visibility at rest.
//! - The mesh flags are Cubism's published constant flags: bit 0 additive, bit 1 multiplicative, bit 2 double
//!   sided, bit 3 an inverted mask.

use std::path::{Path, PathBuf};

use aria_model_core::draw_order::RenderOrderEvaluator;
use aria_model_core::geometry::GeometryEvaluator;
use aria_model_core::moc::Moc;
use serde_json::Value;

use super::extras::{self, Extras, Sources};
use super::model::{BlendMode, Drawable, Follow, MeshPose, Model, Page, Param, Pose};

/// How a model is read.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoadOptions {
    /// A page's longer edge at most (halved to fit).
    pub max_edge: u32,
    /// Threads that decode pages.
    pub threads: usize,
}

impl Default for LoadOptions {
    fn default() -> Self {
        LoadOptions {
            max_edge: 1024,
            threads: 4,
        }
    }
}

/// What was read, in counts (a receipt or the tile's note never names a model's parts).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MocInfo {
    pub file: String,
    pub version: u8,
    pub meshes: usize,
    pub params: usize,
    pub bound_params: usize,
    pub pages: usize,
    pub page_edge: u32,
    pub masked: usize,
    pub mask_sets: usize,
    pub follows: usize,
    pub load_ms: f64,
    /// The parts, and what the extras hold.
    pub parts: usize,
    pub physics_outputs: usize,
    pub idle: bool,
    pub expressions: usize,
    pub pose_groups: usize,
    pub hit_areas: usize,
    pub one_sided: usize,
}

/// A Live2D model posed by A.R.I.A's evaluator.
pub struct MocModel {
    eval: GeometryEvaluator,
    order: RenderOrderEvaluator,
    params: Vec<Param>,
    meshes: Vec<Drawable>,
    pages: Vec<Page>,
    follows: Vec<Follow>,
    /// The parts' names and their opacity at rest, each mesh's name, the extras until the scene takes them.
    parts: Vec<String>,
    part_rest: Vec<f32>,
    mesh_ids: Vec<String>,
    extras: Option<Extras>,
    pub info: MocInfo,
}

impl std::fmt::Debug for MocModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MocModel")
            .field("info", &self.info)
            .finish()
    }
}

fn blend_of(flags: u8) -> BlendMode {
    if flags & 1 != 0 {
        BlendMode::Additive
    } else if flags & 2 != 0 {
        BlendMode::Multiplicative
    } else {
        BlendMode::Normal
    }
}

/// The moc3 and the page files a `.model3.json` names, relative to its folder.
fn references(json: &Value, dir: &Path) -> Result<(PathBuf, Vec<PathBuf>), String> {
    let refs = json
        .get("FileReferences")
        .ok_or("the model3.json has no FileReferences")?;
    let moc = refs
        .get("Moc")
        .and_then(Value::as_str)
        .ok_or("the model3.json names no Moc")?;
    let textures = refs
        .get("Textures")
        .and_then(Value::as_array)
        .ok_or("the model3.json names no Textures")?
        .iter()
        .map(|t| t.as_str().map(|t| dir.join(t)))
        .collect::<Option<Vec<_>>>()
        .ok_or("a texture entry is not a path")?;
    Ok((dir.join(moc), textures))
}

/// The physics file of the `.model3.json` at `model3` (`json`, in `dir`): the one it names, else `<name>.physics3.json`
/// beside it when that file exists. VTube Studio models often name none and keep it beside the model by that name.
pub fn physics_path(json: &Value, dir: &Path, model3: &Path) -> Option<PathBuf> {
    if let Some(named) = json
        .pointer("/FileReferences/Physics")
        .and_then(Value::as_str)
    {
        return Some(dir.join(named));
    }
    let name = model3.file_name()?.to_str()?;
    let stem = name.strip_suffix(".model3.json")?;
    let beside = dir.join(format!("{stem}.physics3.json"));
    beside.is_file().then_some(beside)
}

fn decode(path: &Path, edge: u32) -> Result<Page, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .to_rgba8();
    let (w, h) = image.dimensions();
    Ok(Page::from_straight(w, h, image.into_raw()).fit(edge))
}

/// Every page decoded and fit, on up to `threads` threads, in order.
fn decode_all(paths: &[PathBuf], options: LoadOptions) -> Result<Vec<Page>, String> {
    let threads = options.threads.clamp(1, 8);
    let mut out: Vec<Option<Result<Page, String>>> = (0..paths.len()).map(|_| None).collect();
    std::thread::scope(|s| {
        let chunk = paths.len().div_ceil(threads).max(1);
        for (paths, slots) in paths.chunks(chunk).zip(out.chunks_mut(chunk)) {
            s.spawn(move || {
                for (p, slot) in paths.iter().zip(slots) {
                    *slot = Some(decode(p, options.max_edge));
                }
            });
        }
    });
    out.into_iter()
        .map(|p| p.unwrap_or_else(|| Err("a page was not decoded".into())))
        .collect()
}

/// The followers a physics file gives: for each setting whose heaviest input is an unbound parameter, that parameter
/// carries each bound output the setting names.
pub fn follows_from_physics(physics: &Value, params: &[Param]) -> Vec<Follow> {
    let index = |id: &str| params.iter().position(|p| p.id == id);
    let mut out: Vec<Follow> = Vec::new();
    let Some(settings) = physics.get("PhysicsSettings").and_then(Value::as_array) else {
        return out;
    };
    for setting in settings {
        let inputs = setting
            .get("Input")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let heaviest = inputs
            .iter()
            .filter_map(|i| {
                let id = i.pointer("/Source/Id")?.as_str()?;
                let weight = i.get("Weight")?.as_f64()?;
                Some((id, weight))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let Some(from) = heaviest.and_then(|(id, _)| index(id)) else {
            continue;
        };
        if params[from].bound {
            continue;
        }
        for output in setting
            .get("Output")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let Some(to) = output
                .pointer("/Destination/Id")
                .and_then(Value::as_str)
                .and_then(index)
            else {
                continue;
            };
            let follow = Follow { from, to };
            if params[to].bound && to != from && !out.contains(&follow) {
                out.push(follow);
            }
        }
    }
    out
}

/// A model-core error in words, its causes after colons.
fn err(e: impl std::fmt::Display) -> String {
    format!("moc3: {e:#}")
}

impl MocModel {
    /// Reads the model a `.model3.json` describes.
    pub fn load(model3: &Path, options: LoadOptions) -> Result<MocModel, String> {
        let start = std::time::Instant::now();
        let json: Value = serde_json::from_slice(
            &std::fs::read(model3).map_err(|e| format!("{}: {e}", model3.display()))?,
        )
        .map_err(|e| format!("{}: {e}", model3.display()))?;
        let dir = model3.parent().unwrap_or(Path::new("."));
        let (moc_path, textures) = references(&json, dir)?;
        let physics = physics_path(&json, dir, model3);
        let bytes = std::fs::read(&moc_path).map_err(|e| format!("{}: {e}", moc_path.display()))?;
        let pages = decode_all(&textures, options)?;
        let physics_bytes = match physics {
            Some(p) => Some(std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?),
            None => None,
        };
        let physics = match &physics_bytes {
            Some(b) => {
                Some(serde_json::from_slice::<Value>(b).map_err(|e| format!("physics3: {e}"))?)
            }
            None => None,
        };
        let file = model3
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut model = MocModel::from_moc(&bytes, pages, physics.as_ref(), &file)?;
        let found = extras::read(
            &Sources {
                model3: &json,
                path: model3,
                dir,
                physics: physics_bytes.as_deref(),
            },
            &model.params,
            &model.parts,
            &model.mesh_ids,
        );
        model.take_info(&found);
        model.extras = Some(found);
        model.info.load_ms = start.elapsed().as_secs_f64() * 1e3;
        Ok(model)
    }

    /// The extras' counts into [`MocInfo`].
    fn take_info(&mut self, found: &Extras) {
        let outputs = (0..self.params.len())
            .filter(|&i| {
                found
                    .physics
                    .as_ref()
                    .is_some_and(|p| p.controls_parameter(i))
            })
            .count();
        self.info.physics_outputs = outputs;
        self.info.idle = found.idle.is_some();
        self.info.expressions = found.expressions.len();
        self.info.pose_groups = found.pose.as_ref().map_or(0, |p| p.groups.len());
        self.info.hit_areas = found.hit_areas.len();
    }

    /// A model from moc3 bytes and its decoded pages (and its physics file's JSON, for the followers).
    pub fn from_moc(
        bytes: &[u8],
        pages: Vec<Page>,
        physics: Option<&Value>,
        file: &str,
    ) -> Result<MocModel, String> {
        let moc = Moc::parse(bytes).map_err(err)?;
        let graph = moc.binding_graph().map_err(err)?;
        let blend = moc.blend_graph().map_err(err)?;
        let params: Vec<Param> = moc
            .parameters()
            .map_err(err)?
            .into_iter()
            .enumerate()
            .map(|(i, p)| Param {
                bound: graph.tables.iter().any(|t| t.parameter == i)
                    || blend.tables.iter().any(|t| t.parameter == i),
                id: p.id,
                min: p.minimum,
                max: p.maximum,
                default: p.default,
            })
            .collect();
        let layouts = moc.mesh_layouts().map_err(err)?;
        let mesh_ids: Vec<String> = layouts.iter().map(|l| l.id.clone()).collect();
        let part_layouts = moc.part_layouts().map_err(err)?;
        let parts: Vec<String> = part_layouts.iter().map(|p| p.id.clone()).collect();
        let part_rest: Vec<f32> = part_layouts
            .iter()
            .map(|p| if p.visible { 1.0 } else { 0.0 })
            .collect();
        let mut sets = std::collections::BTreeSet::new();
        let meshes: Vec<Drawable> = layouts
            .into_iter()
            .map(|l| {
                if !l.masks.is_empty() {
                    let mut s = l.masks.clone();
                    s.sort_unstable();
                    sets.insert(s);
                }
                Drawable {
                    page: u32::from(l.texture),
                    // A.R.I.A hands V from the bottom; a page's rows run from the top
                    uvs: l.uvs.iter().map(|uv| [uv[0], 1.0 - uv[1]]).collect(),
                    triangles: l.triangles,
                    blend: blend_of(l.constant_flags),
                    masks: l.masks,
                    inverted: l.constant_flags & 8 != 0,
                    double_sided: l.constant_flags & 4 != 0,
                }
            })
            .collect();
        if let Some(bad) = meshes.iter().find(|m| m.page as usize >= pages.len()) {
            return Err(format!(
                "a mesh draws from page {} but the model3.json names {} pages",
                bad.page,
                pages.len()
            ));
        }
        let eval = GeometryEvaluator::new(&moc).map_err(err)?;
        let order = RenderOrderEvaluator::new(&moc).map_err(err)?;
        let follows = physics
            .map(|p| follows_from_physics(p, &params))
            .unwrap_or_default();
        let info = MocInfo {
            file: file.into(),
            version: moc.version(),
            meshes: meshes.len(),
            params: params.len(),
            bound_params: params.iter().filter(|p| p.bound).count(),
            pages: pages.len(),
            page_edge: pages
                .iter()
                .map(|p| p.width.max(p.height))
                .max()
                .unwrap_or(0),
            masked: meshes.iter().filter(|m| !m.masks.is_empty()).count(),
            mask_sets: sets.len(),
            follows: follows.len(),
            load_ms: 0.0,
            parts: parts.len(),
            one_sided: meshes.iter().filter(|m| !m.double_sided).count(),
            ..MocInfo::default()
        };
        Ok(MocModel {
            eval,
            order,
            params,
            meshes,
            pages,
            follows,
            parts,
            part_rest,
            mesh_ids,
            extras: None,
            info,
        })
    }
}

impl Model for MocModel {
    fn params(&self) -> &[Param] {
        &self.params
    }

    fn meshes(&self) -> &[Drawable] {
        &self.meshes
    }

    fn pages(&self) -> &[Page] {
        &self.pages
    }

    fn follows(&self) -> &[Follow] {
        &self.follows
    }

    fn y_down(&self) -> bool {
        true
    }

    fn parts(&self) -> &[String] {
        &self.parts
    }

    fn part_defaults(&self) -> Vec<f32> {
        self.part_rest.clone()
    }

    fn extras(&mut self) -> Extras {
        self.extras.take().unwrap_or_default()
    }

    fn pose(&mut self, values: &[f32]) -> Result<Pose, String> {
        let rest = self.part_rest.clone();
        self.pose_with_parts(values, &rest)
    }

    fn pose_with_parts(&mut self, values: &[f32], parts: &[f32]) -> Result<Pose, String> {
        let frames = if parts.len() == self.parts.len() {
            self.eval.frame_with_parts(values, parts)
        } else {
            self.eval.frame(values)
        }
        .map_err(|e| format!("pose: {e:#}"))?;
        let ranks = self
            .order
            .frame(values, &frames)
            .map_err(|e| format!("draw order: {e:#}"))?;
        let meshes = frames
            .into_iter()
            .map(|f| {
                f.map(|f| MeshPose {
                    points: f.positions,
                    opacity: f.opacity.clamp(0.0, 1.0),
                    multiply: [f.multiply[0], f.multiply[1], f.multiply[2]],
                    screen: [f.screen[0], f.screen[1], f.screen[2]],
                })
            })
            .collect();
        Ok(Pose { meshes, ranks })
    }
}

//! A static glTF model as a surface3d scene (feature `meshy`): Meshy exports (static GLB files of 14-136 MB with
//! three or four textures, KHR_materials_ior and KHR_materials_specular) drawn lit on the view's own device.
//!
//! - **The intake** ([`glb::read`]): a bounded GLB reader, the default scene's nodes flattened into world-space
//!   triangles, metallic-roughness materials with KHR_materials_ior / KHR_materials_specular (absent: the
//!   extensions' defaults, core glTF's look; out of range: the default and a finding; never a crash).
//! - **Texture residency** ([`residency`]): each texture's bill from its header (RGBA8 with mips), held to a
//!   [`TextureBudget`]: downscaled or refused, the report says which. The device's ASTC 4x4 path waits on an encoder
//!   ([`wish`] asks for the feature; [`astc_granted`] says whether a device has it).
//! - **The lit path** (`meshy/lit.wgsl`): GGX with the ior/specular F0/F90 mapping (after nanoraster's shader.wgsl,
//!   Apache-2.0; its three.js r184 routines MIT), a key light, a sky/ground ambient, PBR Neutral, 4x MSAA. The
//!   [`Control`] can draw core glTF instead (ior 1.5, specular 1) to compare.
//! - **Loaded on the producer**: [`MeshyScene::new`] makes only its pipelines; its first frame reads, plans, decodes
//!   and uploads the model on the view's producer thread, so a 136 MB file never blocks the window. The report
//!   ([`Info`]) lands in the [`Control`].
//! - **The asset's own clips** ([`anim`], [`play`]): a model with skins, morph targets or clips is posed on the
//!   producer thread from its own rig: the first clip plays once when it loads ([`Playback`]), loops or pauses on the
//!   [`Control`]'s word, and each frame that moves writes the posed vertices into the vertex buffer. Nothing is
//!   authored or edited; a rig the reader cannot keep draws the model as flattened, with a finding.
//! - **0 frames at rest**: the scene draws once and answers `Wake::Idle`; [`Control::spin`] plays one turntable turn
//!   ([`SPIN_S`]) and rests again; a clip asks for frames only while it plays.
//! - **A user's files stay out of git**: a model is read in place by path ([`Source::Path`]; the app names the path, and
//!   the ignored measurement reads it from its own variable); the tests draw a model authored in code
//!   ([`crate::fixture`], CC0).

// The rig and clips are the renderers layer's core (libs/gpui/gpui-scene3d), the GLB reader and the code-authored
// fixtures its glTF/VRM loader (libs/gpui/gpui-scene3d-gltf-vrm); callers name those crates (retired the old paths).
use crate::glb;
use crate::registry::GlbNormalizer;
use vulpine_gpui_scene3d::anim;
use vulpine_gpui_scene3d::registry::FormatRegistry;
#[cfg(test)]
mod emissive_tests;
mod gpu;
#[cfg(test)]
mod ground_tests;
pub mod play;
#[cfg(test)]
mod play_tests;
pub mod residency;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::atomic::{
    AtomicBool, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::Relaxed,
};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub use gpu::MeshyScene;
pub use play::{Animator, Playback};
pub use residency::{Policy, Residency, TextureBudget};

use vulpine_gpui_surface::{wgpu, DeviceWish, Gpu};

/// Seconds one turntable turn takes.
pub const SPIN_S: f64 = 4.0;
/// The first clip's poses the camera frames, besides its start.
const FRAME_SAMPLES: usize = 4;

/// Where a model comes from: a file read in place, or bytes (a fixture).
#[derive(Clone, Debug)]
pub enum Source {
    Path(PathBuf),
    Bytes(Arc<[u8]>),
    /// Explicitly named bytes and consumer-supplied converters. The filename is not passed as a filesystem path;
    /// in-process converters are not sandboxed.
    Registered {
        name: String,
        bytes: Arc<[u8]>,
        loaders: Arc<FormatRegistry<GlbNormalizer>>,
    },
}

impl Source {
    /// The model's name for a report (a file's name, never its folder).
    pub fn name(&self) -> String {
        match self {
            Source::Path(p) => p
                .file_name()
                .map_or_else(|| "model".into(), |n| n.to_string_lossy().into_owned()),
            Source::Bytes(_) => "fixture".into(),
            Source::Registered { name, .. } => std::path::Path::new(name)
                .file_name()
                .map_or_else(|| "model".into(), |n| n.to_string_lossy().into_owned()),
        }
    }

    fn read(&self) -> Result<Arc<[u8]>, String> {
        match self {
            Source::Bytes(b) => Ok(b.clone()),
            Source::Registered { bytes, .. } => {
                if bytes.len() as u64 > glb::MAX_INPUT_BYTES {
                    return Err(glb::GlbError::Limit {
                        what: "the file's size in bytes",
                        limit: glb::MAX_INPUT_BYTES,
                        got: bytes.len() as u64,
                    }
                    .to_string());
                }
                Ok(bytes.clone())
            }
            Source::Path(p) => {
                let len = std::fs::metadata(p)
                    .map_err(|e| format!("{}: {e}", self.name()))?
                    .len();
                if len > glb::MAX_INPUT_BYTES {
                    return Err(glb::GlbError::Limit {
                        what: "the file's size in bytes",
                        limit: glb::MAX_INPUT_BYTES,
                        got: len,
                    }
                    .to_string());
                }
                std::fs::read(p)
                    .map(Arc::from)
                    .map_err(|e| format!("{}: {e}", self.name()))
            }
        }
    }
}

/// One material as the report says it.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialLine {
    pub name: String,
    pub ior: f32,
    pub specular: f32,
    pub specular_color: [f32; 3],
    /// Whether the file carried KHR_materials_ior / KHR_materials_specular for it (false: the default).
    pub has_ior: bool,
    pub has_specular: bool,
}

/// A rig as the report says it.
#[derive(Clone, Debug, PartialEq)]
pub struct RigLine {
    pub joints: usize,
    pub skins: usize,
    /// Morph targets over every primitive.
    pub morph_targets: usize,
    /// Each clip's name and length in seconds, in the file's order.
    pub clips: Vec<(String, f32)>,
    /// Vertices posed each moving frame.
    pub vertices: usize,
}

impl RigLine {
    fn from_rig(rig: &anim::Rig) -> RigLine {
        RigLine {
            joints: rig.joint_count(),
            skins: rig.skins.len(),
            morph_targets: rig.deforms.iter().map(|d| d.morphs.len()).sum(),
            clips: rig
                .clips
                .iter()
                .map(|c| (c.name.clone(), c.duration))
                .collect(),
            vertices: rig.deforms.iter().map(|d| d.positions.len()).sum(),
        }
    }

    /// The report's line.
    pub fn line(&self) -> String {
        let clips: Vec<String> = self
            .clips
            .iter()
            .map(|(name, s)| format!("{name} {s:.2} s"))
            .collect();
        format!(
            "rig: {} joint(s) in {} skin(s), {} morph target(s), {} clip(s) [{}], {} vertices posed on the CPU",
            self.joints,
            self.skins,
            self.morph_targets,
            self.clips.len(),
            clips.join(", "),
            self.vertices
        )
    }
}

/// What a load read, planned and drew.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub name: String,
    pub generator: Option<String>,
    pub vertices: usize,
    pub triangles: usize,
    pub draws: usize,
    pub materials: Vec<MaterialLine>,
    pub residency: Residency,
    pub findings: Vec<String>,
    /// The model's own rig (`None`: static).
    pub rig: Option<RigLine>,
    /// Read, plan and decode on the CPU, ms.
    pub load_ms: f64,
    /// Upload to the device, ms.
    pub upload_ms: f64,
}

impl Info {
    /// The report as plain lines (the tile's side panel, the measurement's JSON).
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "{}: {} vertices, {} triangles, {} draws, read in {:.0} ms, uploaded in {:.0} ms",
            self.name, self.vertices, self.triangles, self.draws, self.load_ms, self.upload_ms
        )];
        for m in &self.materials {
            let from = |has: bool| if has { "file" } else { "default" };
            out.push(format!(
                "{}: ior {:.2} ({}), specular {:.2} color [{:.2}, {:.2}, {:.2}] ({})",
                m.name,
                m.ior,
                from(m.has_ior),
                m.specular,
                m.specular_color[0],
                m.specular_color[1],
                m.specular_color[2],
                from(m.has_specular)
            ));
        }
        out.extend(self.rig.as_ref().map(RigLine::line));
        out.extend(self.residency.lines());
        out.extend(self.findings.iter().cloned());
        out
    }
}

/// Which materials a scene draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Materials {
    /// The file's KHR_materials_ior and KHR_materials_specular (absent: their defaults).
    #[default]
    File,
    /// Core glTF: ior 1.5, specular 1, white, whatever the file says (to compare).
    Core,
}

/// The window's handle on a scene (any thread): its commands and its counters.
#[derive(Debug, Default)]
pub struct Control {
    spin: AtomicBool,
    core_only: AtomicBool,
    playback: AtomicU8,
    restart: AtomicBool,
    clip: AtomicUsize,
    swap: Mutex<Option<Source>>,
    /// The clip time last posed, `f32` bits.
    clip_time: AtomicU32,
    /// The emissive's scale over the file's strength, `f32` bits (0 bits: 1, the file's own).
    emissive: AtomicU32,
    /// Linear light out with the emissive past the tone map (for an EDR pass).
    light: AtomicBool,
    /// Clear to transparent instead of the ground (for a post that reads coverage from alpha).
    transparent_ground: AtomicBool,
    /// The framing's zoom, `f32` bits (0 bits: 1, the bounding sphere fills the view's height).
    zoom: AtomicU32,
    /// A turn of the turntable past the starting yaw, radians, `f32` bits.
    turn: AtomicU32,
    /// The last posing frame's CPU time (sample, skin, pack and queue the upload), microseconds.
    pub pose_us: AtomicU64,
    /// Frames that posed the model.
    pub posed: AtomicU64,
    /// Frames drawn.
    pub frames: AtomicU64,
    /// Times it came to rest.
    pub rests: AtomicU64,
    pub at_rest: AtomicBool,
    report: Mutex<Option<Result<Info, String>>>,
}

impl Control {
    /// Plays one turntable turn (the caller wakes the view).
    pub fn spin(&self) {
        self.spin.store(true, Relaxed);
    }

    /// Which materials the next frame draws: the file's ior/specular, or core glTF's (the caller wakes the view).
    pub fn set_look(&self, look: Materials) {
        self.core_only.store(look == Materials::Core, Relaxed);
    }

    pub fn look(&self) -> Materials {
        if self.core_only.load(Relaxed) {
            Materials::Core
        } else {
            Materials::File
        }
    }

    /// The last load's report, or why it failed (`None` before the first frame).
    pub fn report(&self) -> Option<Result<Info, String>> {
        self.report
            .lock()
            .expect("the report lock is not poisoned")
            .clone()
    }

    fn set_report(&self, report: Result<Info, String>) {
        *self.report.lock().expect("the report lock is not poisoned") = Some(report);
    }

    fn take_spin(&self) -> bool {
        self.spin.swap(false, Relaxed)
    }

    /// Scales every material's emissive over the file's KHR_materials_emissive_strength (1: the file's own; clamped
    /// to 1/16..64; the caller wakes the view).
    pub fn set_emissive_scale(&self, scale: f32) {
        self.emissive
            .store(scale.clamp(1.0 / 16.0, 64.0).to_bits(), Relaxed);
    }

    pub fn emissive_scale(&self) -> f32 {
        match f32::from_bits(self.emissive.load(Relaxed)) {
            0.0 => 1.0,
            s => s,
        }
    }

    /// Linear light out (set before the first frame, for a scene inside an EDR pass): the emissive is added after the
    /// tone map, so a strength over 1 glows past SDR white; off, it is tone-mapped with the rest, as core glTF shows.
    pub fn set_light(&self, on: bool) {
        self.light.store(on, Relaxed);
    }

    pub fn light(&self) -> bool {
        self.light.load(Relaxed)
    }

    /// Clear to transparent (alpha 0; the model's own pixels stay premultiplied) instead of the opaque ground, so a
    /// post can read the model's coverage from alpha. Off by default (the caller wakes the view).
    pub fn set_transparent_ground(&self, on: bool) {
        self.transparent_ground.store(on, Relaxed);
    }

    pub fn transparent_ground(&self) -> bool {
        self.transparent_ground.load(Relaxed)
    }

    /// Frames the model larger (over 1) or smaller about the view's center (1: its bounding sphere fills the view's
    /// height; clamped to 0.5..4; the caller wakes the view).
    pub fn set_zoom(&self, zoom: f32) {
        let zoom = if zoom.is_finite() {
            zoom.clamp(0.5, 4.0)
        } else {
            1.0
        };
        self.zoom.store(zoom.to_bits(), Relaxed);
    }

    pub fn zoom(&self) -> f32 {
        match f32::from_bits(self.zoom.load(Relaxed)) {
            0.0 => 1.0,
            z => z,
        }
    }

    /// Turns the model on its turntable by `radians` past the starting yaw (0 by default; a spin turns on from there;
    /// not finite: 0; the caller wakes the view). A window sways or follows the pointer with it.
    pub fn set_turn(&self, radians: f32) {
        let radians = if radians.is_finite() { radians } else { 0.0 };
        self.turn.store(radians.to_bits(), Relaxed);
    }

    pub fn turn(&self) -> f32 {
        f32::from_bits(self.turn.load(Relaxed))
    }

    /// Plays the selected clip (from where it is, or from its start once it has ended; the caller wakes the view).
    pub fn play(&self, playback: Playback) {
        self.playback.store(playback.to_u8(), Relaxed);
        self.restart.store(true, Relaxed);
    }

    /// Holds the clip where it is: the scene draws once and rests (the caller wakes the view).
    pub fn pause(&self) {
        self.playback.store(Playback::Paused.to_u8(), Relaxed);
    }

    pub fn playback(&self) -> Playback {
        Playback::from_u8(self.playback.load(Relaxed))
    }

    /// Selects the model's clip `index` (clamped to its clips), from its start (the caller wakes the view).
    pub fn set_clip(&self, index: usize) {
        self.clip.store(index, Relaxed);
        self.restart.store(true, Relaxed);
    }

    pub fn clip(&self) -> usize {
        self.clip.load(Relaxed)
    }

    /// The clip time last posed, seconds.
    pub fn clip_time(&self) -> f32 {
        f32::from_bits(self.clip_time.load(Relaxed))
    }

    /// Draws another model in place of this one, read on the producer like the first (the caller wakes the view).
    pub fn load(&self, source: Source) {
        *self.swap.lock().expect("the swap lock is not poisoned") = Some(source);
    }

    fn take_swap(&self) -> Option<Source> {
        self.swap
            .lock()
            .expect("the swap lock is not poisoned")
            .take()
    }

    fn take_restart(&self) -> bool {
        self.restart.swap(false, Relaxed)
    }

    fn set_clip_time(&self, t: f32) {
        self.clip_time.store(t.to_bits(), Relaxed);
    }
}

/// A model read and planned on the CPU, ready to upload.
pub struct Prepared {
    /// Position, normal and UV.
    pub vertices: Vec<[f32; 8]>,
    pub indices: Vec<u32>,
    /// Each draw's first index, index count and material (opaque materials first).
    pub draws: Vec<(u32, u32, usize)>,
    pub materials: Vec<glb::Material>,
    /// Each image's mip chain (None: not resident), by image index.
    pub textures: Vec<Option<Vec<residency::Level>>>,
    /// The sphere the camera frames: its center (moved so the model sits on the starting view's center) and the radius
    /// around the model.
    pub frame: ([f32; 3], f32),
    pub info: Info,
    /// The model's rig and where its deforms sit in [`Prepared::vertices`] (`None`: static).
    pub animator: Option<Animator>,
}

/// Reads, plans and decodes a model (the CPU half of a load, on the producer thread).
pub fn prepare(source: &Source, budget: TextureBudget) -> Result<Prepared, String> {
    let start = Instant::now();
    let bytes = source.read()?;
    let normalized = if let Source::Registered { loaders, .. } = source {
        let name = source.name();
        let loader = loaders
            .for_filename(&name)
            .ok_or_else(|| format!("{name}: no registered model loader"))?;
        Some(
            loader
                .normalize(&bytes)
                .map_err(|error| format!("{name}: {error}"))?,
        )
    } else {
        None
    };
    let model_bytes = normalized
        .as_ref()
        .map_or(bytes.as_ref(), |asset| asset.bytes.as_ref());
    let model =
        crate::registry::read_glb(model_bytes).map_err(|e| format!("{}: {e}", source.name()))?;
    let mut referenced: Vec<usize> = model
        .materials
        .iter()
        .flat_map(|m| m.textures.each().into_iter().filter_map(|(s, _, _)| s))
        .collect();
    referenced.sort_unstable();
    referenced.dedup();
    let planned = referenced
        .iter()
        .map(|&i| {
            let image = model.images.get(i).and_then(Option::as_ref);
            let name = image.map_or_else(|| format!("image {i}"), |im| im.name.clone());
            let size = image
                .ok_or_else(|| "not embedded".to_string())
                .and_then(|im| residency::image_size(im.bytes));
            residency::Asked {
                image: i,
                name,
                size,
            }
        })
        .collect();
    let mut plan = residency::plan(planned, budget);
    let mut textures: Vec<Option<Vec<residency::Level>>> = vec![None; model.images.len()];
    for t in &mut plan.textures {
        let (Some(size), Some(Some(image))) = (t.size, model.images.get(t.image)) else {
            continue;
        };
        match residency::decode(image.bytes, size) {
            Ok(levels) => textures[t.image] = Some(levels),
            Err(why) => {
                t.fate = residency::Fate::Unreadable(why);
                t.size = None;
                t.bytes = 0;
            }
        }
    }
    plan.resident = plan.textures.iter().map(|t| t.bytes).sum();
    let mut materials = model.materials.clone();
    // a primitive with no material draws glTF's default material, appended last
    let default_ix = materials.len();
    if model.primitives.iter().any(|p| p.material.is_none()) {
        materials.push(glb::Material::default());
    }
    let mut order: Vec<(usize, &glb::Primitive)> = model.primitives.iter().enumerate().collect();
    let key = |p: &(usize, &glb::Primitive)| {
        let m = p.1.material.unwrap_or(default_ix);
        (matches!(materials[m].alpha, glb::Alpha::Blend), m)
    };
    order.sort_by_key(key);
    let (mut vertices, mut indices, mut draws) =
        (Vec::new(), Vec::new(), Vec::<(u32, u32, usize)>::new());
    // each primitive's place in the vertex array, for the rig's deforms (parallel to the primitives)
    let mut ranges = Vec::new();
    for (source_ix, p) in order {
        ranges.push((source_ix, vertices.len()));
        let base = vertices.len() as u32;
        let first = indices.len() as u32;
        for k in 0..p.positions.len() {
            let (pos, n, uv) = (p.positions[k], p.normals[k], p.uvs[k]);
            vertices.push([pos[0], pos[1], pos[2], n[0], n[1], n[2], uv[0], uv[1]]);
        }
        indices.extend(p.indices.iter().map(|i| i + base));
        let material = p.material.unwrap_or(default_ix);
        let count = p.indices.len() as u32;
        match draws.last_mut() {
            Some(last) if last.2 == material && last.0 + last.1 == first => last.1 += count,
            _ => draws.push((first, count, material)),
        }
    }
    let mut animator = model.rig.clone().map(|rig| Animator::new(rig, ranges));
    let (frame, points) = match &mut animator {
        Some(a) => posed_frame(a, &mut vertices),
        None => {
            let (lo, hi) = model.bounds;
            let center = [
                (lo[0] + hi[0]) / 2.0,
                (lo[1] + hi[1]) / 2.0,
                (lo[2] + hi[2]) / 2.0,
            ];
            let points: Vec<[f32; 3]> = vertices.iter().map(|v| [v[0], v[1], v[2]]).collect();
            ((center, radius(points.iter().copied(), center)), points)
        }
    };
    let frame = gpu::centered(frame, &points);
    let info = Info {
        name: source.name(),
        generator: model.generator.clone(),
        vertices: vertices.len(),
        triangles: indices.len() / 3,
        draws: draws.len(),
        materials: materials
            .iter()
            .map(|m| MaterialLine {
                name: m.name.clone(),
                ior: m.ior,
                specular: m.specular,
                specular_color: m.specular_color,
                has_ior: m.has_ior,
                has_specular: m.has_specular,
            })
            .collect(),
        residency: plan,
        findings: model
            .findings
            .iter()
            .cloned()
            .chain(
                normalized
                    .iter()
                    .flat_map(|asset| asset.findings.iter().cloned()),
            )
            .collect(),
        rig: animator.as_ref().map(|a| RigLine::from_rig(a.rig())),
        load_ms: start.elapsed().as_secs_f64() * 1e3,
        upload_ms: 0.0,
    };
    Ok(Prepared {
        vertices,
        indices,
        draws,
        materials,
        textures,
        frame,
        info,
        animator,
    })
}

/// The radius around `center` that holds every point.
fn radius(points: impl Iterator<Item = [f32; 3]>, center: [f32; 3]) -> f32 {
    points
        .map(|p| {
            ((p[0] - center[0]).powi(2) + (p[1] - center[1]).powi(2) + (p[2] - center[2]).powi(2))
                .sqrt()
        })
        .fold(1e-3f32, f32::max)
}

/// Where the camera looks at a posed model: the first clip at [`FRAME_SAMPLES`] times (or the rest pose without
/// one), the sphere around every pose, so the camera holds still while the clip plays, and every posed point. Leaves
/// `vertices` at the first clip's start, which the scene draws before it plays.
fn posed_frame(
    animator: &mut Animator,
    vertices: &mut [[f32; 8]],
) -> (([f32; 3], f32), Vec<[f32; 3]>) {
    let times: Vec<Option<(usize, f32)>> = match animator.rig().clips.first() {
        Some(c) => (0..=FRAME_SAMPLES)
            .rev()
            .map(|k| Some((0, c.duration * k as f32 / FRAME_SAMPLES as f32)))
            .collect(),
        None => vec![None],
    };
    let mut posed: Vec<[f32; 3]> = Vec::with_capacity(vertices.len() * times.len());
    for t in times {
        animator.write(t, vertices);
        posed.extend(vertices.iter().map(|v| [v[0], v[1], v[2]]));
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in &posed {
        for d in 0..3 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    if lo[0] > hi[0] {
        return (([0.0; 3], 1.0), posed);
    }
    let center = [
        (lo[0] + hi[0]) / 2.0,
        (lo[1] + hi[1]) / 2.0,
        (lo[2] + hi[2]) / 2.0,
    ];
    let r = radius(posed.iter().copied(), center);
    ((center, r), posed)
}

/// A budget for `gpu`'s device: `bytes` of textures, its largest texture side.
pub fn budget_for(gpu: &Gpu, bytes: u64, policy: Policy) -> TextureBudget {
    TextureBudget {
        bytes,
        policy,
        max_side: gpu.device.limits().max_texture_dimension_2d,
    }
}

/// The device wish of a view that may hold compressed textures: ASTC 4x4 (Apple GPUs offer it).
pub fn wish() -> DeviceWish {
    DeviceWish {
        features: wgpu::Features::TEXTURE_COMPRESSION_ASTC,
        ..DeviceWish::default()
    }
}

/// Whether `gpu`'s device was opened with ASTC.
pub fn astc_granted(gpu: &Gpu) -> bool {
    gpu.caps.has(wgpu::Features::TEXTURE_COMPRESSION_ASTC)
}

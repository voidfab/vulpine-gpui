//! The GLB intake: a binary glTF 2.0 file read into world-space triangles, metallic-roughness materials with
//! KHR_materials_ior and KHR_materials_specular, and the embedded images they name.
//!
//! - **Bounded**: the file's size, the chunk lengths, every accessor's bytes and the totals of vertices and indices
//!   are checked before anything is allocated from them ([`MAX_INPUT_BYTES`], [`MAX_VERTICES`], [`MAX_INDICES`]).
//! - **Flattened, and its rig kept**: the default scene's nodes, their transforms flattened into the vertices. A model
//!   with skins, morph targets or clips also keeps them as an [`anim::Rig`] (`glb/rig.rs`), which poses it; a rig the
//!   reader cannot keep is a finding, and the model draws as flattened.
//! - **Falls back, never crashes**: a material without KHR_materials_ior or KHR_materials_specular gets the extensions'
//!   defaults (ior 1.5, specular 1, specular color white), which is core glTF's look. A factor out of the extension's
//!   range ([nanoraster](https://github.com/taucad/nanoraster)'s glb.rs:2090-2110 lists the checks) also falls back,
//!   and a finding names it.
//! - **Refuses what it cannot read**: a file that *requires* an extension this reader does not model (Draco, meshopt,
//!   KTX2/basisu, quantization) is refused with a hint (a glTF-Transform repack: `gltf-transform optimize` with
//!   `--compress false`).
//!   External buffers and images (a `.gltf` beside its files, a `data:` URI) are not read: pack them into a GLB.

mod json;
mod material;
mod rig;

use std::fmt;

use json::{AccessorJ, Doc, NodeJ, PrimJ};
use material::material;

use vulpine_gpui_scene3d::anim::math::{
    apply, apply_normal, mul, normal_matrix, normalize, trs, Mat4, IDENTITY,
};
use vulpine_gpui_scene3d::anim::Rig;

/// The largest file read.
pub const MAX_INPUT_BYTES: u64 = 512 << 20;
/// The most vertices and indices a model may have after its nodes are flattened: 4 M vertices of 32 bytes is a
/// 128 MiB vertex buffer, half of WebGPU's default `max_buffer_size`.
pub const MAX_VERTICES: usize = 4_000_000;
pub const MAX_INDICES: usize = 24_000_000;
/// The most images a model may embed.
pub const MAX_IMAGES: usize = 64;
/// The deepest node chain followed.
const MAX_DEPTH: usize = 64;

/// KHR_materials_ior's default: 1.5, a dielectric F0 of 0.04 (core glTF's).
pub const IOR_DEFAULT: f32 = 1.5;

/// The extensions this reader draws (so a file may require them).
pub const READ_EXTENSIONS: [&str; 4] = [
    "KHR_materials_ior",
    "KHR_materials_specular",
    "KHR_materials_emissive_strength",
    "EXT_texture_webp",
];

const GLB_MAGIC: u32 = 0x4654_6C67;
const CHUNK_JSON: u32 = 0x4E4F_534A;
const CHUNK_BIN: u32 = 0x004E_4942;

/// Why a file was not read.
#[derive(Clone, Debug, PartialEq)]
pub enum GlbError {
    /// Not a GLB (a `.gltf` text file or something else).
    NotGlb(String),
    /// A size over its limit.
    Limit {
        what: &'static str,
        limit: u64,
        got: u64,
    },
    /// A broken container, JSON or accessor.
    Malformed(String),
    /// A feature this reader does not draw, with what to do about it.
    Unsupported { what: String, hint: &'static str },
}

impl fmt::Display for GlbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GlbError::NotGlb(why) => write!(f, "not a GLB: {why}"),
            GlbError::Limit { what, limit, got } => {
                write!(f, "{what} is {got}, over the limit {limit}")
            }
            GlbError::Malformed(why) => write!(f, "malformed glTF: {why}"),
            GlbError::Unsupported { what, hint } => write!(f, "{what} is not supported: {hint}"),
        }
    }
}

impl std::error::Error for GlbError {}

const RECIPE_HINT: &str =
    "repack it without mesh compression or KTX2 (gltf-transform optimize --compress false --texture-compress webp)";

/// How a material's alpha is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Alpha {
    Opaque,
    /// Cut out below the cutoff.
    Mask(f32),
    Blend,
}

/// A material's texture slots, each an index into [`Glb::images`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextureSlots {
    pub base_color: Option<usize>,
    pub metallic_roughness: Option<usize>,
    pub normal: Option<usize>,
    pub occlusion: Option<usize>,
    pub emissive: Option<usize>,
    /// KHR_materials_specular's `specularTexture` (its alpha channel).
    pub specular: Option<usize>,
    /// KHR_materials_specular's `specularColorTexture` (sRGB).
    pub specular_color: Option<usize>,
}

impl TextureSlots {
    /// Every slot with its sRGB flag (color data) and its name, in a fixed order.
    pub fn each(&self) -> [(Option<usize>, bool, &'static str); 7] {
        [
            (self.base_color, true, "base color"),
            (self.metallic_roughness, false, "metallic-roughness"),
            (self.normal, false, "normal"),
            (self.occlusion, false, "occlusion"),
            (self.emissive, true, "emissive"),
            (self.specular, false, "specular"),
            (self.specular_color, true, "specular color"),
        ]
    }
}

/// One material, every factor in the range the lit path reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub name: String,
    /// Linear RGBA.
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// Linear RGB, KHR_materials_emissive_strength applied.
    pub emissive: [f32; 3],
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub alpha: Alpha,
    pub double_sided: bool,
    /// KHR_materials_ior (default [`IOR_DEFAULT`]).
    pub ior: f32,
    /// KHR_materials_specular's `specularFactor` (default 1).
    pub specular: f32,
    /// KHR_materials_specular's `specularColorFactor` (default white; may exceed 1).
    pub specular_color: [f32; 3],
    pub textures: TextureSlots,
    /// Whether the file carried KHR_materials_ior for this material (false: the default).
    pub has_ior: bool,
    /// Whether the file carried KHR_materials_specular for this material.
    pub has_specular: bool,
}

impl Default for Material {
    /// glTF's default material (a material index the file does not give).
    fn default() -> Material {
        Material {
            name: "default".into(),
            base_color: [1.0; 4],
            metallic: 1.0,
            roughness: 1.0,
            emissive: [0.0; 3],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            alpha: Alpha::Opaque,
            double_sided: false,
            ior: IOR_DEFAULT,
            specular: 1.0,
            specular_color: [1.0; 3],
            textures: TextureSlots::default(),
            has_ior: false,
            has_specular: false,
        }
    }
}

/// One drawn primitive, in world space (its node's transform applied).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Primitive {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// An index into [`Glb::materials`]; `None` draws glTF's default material.
    pub material: Option<usize>,
}

/// One embedded image: its bytes inside the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Image<'a> {
    pub name: String,
    pub mime: String,
    pub bytes: &'a [u8],
}

/// A file read.
#[derive(Clone, Debug, Default)]
pub struct Glb<'a> {
    pub primitives: Vec<Primitive>,
    pub materials: Vec<Material>,
    /// Indexed by [`TextureSlots`]; `None` for an image this reader does not take (an external file, a data URI).
    pub images: Vec<Option<Image<'a>>>,
    /// World-space bounds of every position (min, max).
    pub bounds: ([f32; 3], [f32; 3]),
    pub generator: Option<String>,
    pub extensions_used: Vec<String>,
    /// What was read differently from the file (plain words, one line each).
    pub findings: Vec<String>,
    /// The model's skins, morph targets and clips, its deforms parallel to [`Glb::primitives`] (`None`: a static
    /// model, or a rig the reader could not keep; a finding says which).
    pub rig: Option<Rig>,
}

impl Glb<'_> {
    pub fn vertex_count(&self) -> usize {
        self.primitives.iter().map(|p| p.positions.len()).sum()
    }

    pub fn triangle_count(&self) -> usize {
        self.primitives.iter().map(|p| p.indices.len() / 3).sum()
    }
}

// ------------------------------------------------------------------------------------------------- the container

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// The JSON chunk and the BIN chunk (if any) of a GLB.
pub(crate) fn split(bytes: &[u8]) -> Result<(&[u8], &[u8]), GlbError> {
    if bytes.len() as u64 > MAX_INPUT_BYTES {
        return Err(GlbError::Limit {
            what: "the file's size in bytes",
            limit: MAX_INPUT_BYTES,
            got: bytes.len() as u64,
        });
    }
    if bytes.len() < 20 || u32_at(bytes, 0) != GLB_MAGIC {
        return Err(GlbError::NotGlb(
            "no glTF magic (a .gltf text file: pack it into a GLB)".into(),
        ));
    }
    let version = u32_at(bytes, 4);
    if version != 2 {
        return Err(GlbError::Unsupported {
            what: format!("GLB version {version}"),
            hint: "export glTF 2.0",
        });
    }
    let length = (u32_at(bytes, 8) as usize).min(bytes.len());
    let mut at = 12;
    let (mut json, mut bin) = (None, None);
    while at + 8 <= length {
        let len = u32_at(bytes, at) as usize;
        let kind = u32_at(bytes, at + 4);
        let start = at + 8;
        let end = start
            .checked_add(len)
            .filter(|e| *e <= length)
            .ok_or_else(|| {
                GlbError::Malformed(format!("a chunk at byte {at} runs past the file"))
            })?;
        match kind {
            CHUNK_JSON if json.is_none() => json = Some(&bytes[start..end]),
            CHUNK_BIN if bin.is_none() => bin = Some(&bytes[start..end]),
            _ => {}
        }
        at = end.next_multiple_of(4);
    }
    let json = json.ok_or_else(|| GlbError::Malformed("no JSON chunk".into()))?;
    Ok((json, bin.unwrap_or(&[])))
}

// ------------------------------------------------------------------------------------------------- accessors

struct Reader<'d, 'a> {
    doc: &'d Doc,
    bin: &'a [u8],
}

fn malformed(what: impl Into<String>) -> GlbError {
    GlbError::Malformed(what.into())
}

impl<'a> Reader<'_, 'a> {
    /// A buffer view's bytes (buffer 0 is the GLB's BIN chunk; no other buffer is read).
    fn view(&self, ix: usize) -> Result<(&'a [u8], Option<u64>), GlbError> {
        let view = self
            .doc
            .buffer_views
            .get(ix)
            .ok_or_else(|| malformed(format!("bufferView {ix} does not exist")))?;
        let buffer = self.doc.buffers.get(view.buffer);
        if view.buffer != 0 || buffer.is_some_and(|b| b.uri.is_some()) {
            return Err(GlbError::Unsupported {
                what: format!("bufferView {ix}'s external buffer"),
                hint: "pack the model into one GLB",
            });
        }
        let start = view.byte_offset;
        let end = start
            .checked_add(view.byte_length)
            .filter(|e| *e <= self.bin.len() as u64)
            .ok_or_else(|| malformed(format!("bufferView {ix} runs past the BIN chunk")))?;
        Ok((&self.bin[start as usize..end as usize], view.byte_stride))
    }

    /// An accessor's elements as `N` floats each (f32, or normalized integers), checked against its view.
    fn floats<const N: usize>(&self, ix: usize, what: &str) -> Result<Vec<[f32; N]>, GlbError> {
        let acc = self
            .doc
            .accessors
            .get(ix)
            .ok_or_else(|| malformed(format!("accessor {ix} does not exist")))?;
        let width = match acc.kind.as_str() {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            other => return Err(malformed(format!("accessor {ix} ({what}) is a {other}"))),
        };
        if width < N {
            return Err(malformed(format!(
                "accessor {ix} ({what}) has {width} components, {N} wanted"
            )));
        }
        let (size, read): (usize, fn(&[u8]) -> f32) = match (acc.component_type, acc.normalized) {
            (5126, _) => (4, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            (5121, true) => (1, |b| f32::from(b[0]) / 255.0),
            (5123, true) => (2, |b| f32::from(u16::from_le_bytes([b[0], b[1]])) / 65535.0),
            (5120, true) => (1, |b| (f32::from(b[0] as i8) / 127.0).max(-1.0)),
            (5122, true) => (2, |b| {
                (f32::from(i16::from_le_bytes([b[0], b[1]])) / 32767.0).max(-1.0)
            }),
            (t, n) => {
                return Err(GlbError::Unsupported {
                    what: format!("accessor {ix} ({what}): component type {t} (normalized {n})"),
                    hint: RECIPE_HINT,
                })
            }
        };
        let bytes = self.elements(ix, acc, width * size, what)?;
        let mut out = Vec::with_capacity(bytes.len());
        for element in bytes {
            let mut v = [0.0f32; N];
            for (k, slot) in v.iter_mut().enumerate() {
                *slot = read(&element[k * size..]);
            }
            out.push(v);
        }
        Ok(out)
    }

    /// An index accessor (u8, u16 or u32), every index below `vertices`.
    fn indices(&self, ix: usize, vertices: usize) -> Result<Vec<u32>, GlbError> {
        let acc = self
            .doc
            .accessors
            .get(ix)
            .ok_or_else(|| malformed(format!("accessor {ix} does not exist")))?;
        let size = match acc.component_type {
            5121 => 1,
            5123 => 2,
            5125 => 4,
            t => {
                return Err(malformed(format!(
                    "index accessor {ix} has component type {t}"
                )))
            }
        };
        let out: Vec<u32> = self
            .elements(ix, acc, size, "indices")?
            .map(|b| match size {
                1 => u32::from(b[0]),
                2 => u32::from(u16::from_le_bytes([b[0], b[1]])),
                _ => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            })
            .collect();
        if let Some(bad) = out.iter().find(|i| **i as usize >= vertices) {
            return Err(malformed(format!(
                "index accessor {ix} names vertex {bad} of {vertices}"
            )));
        }
        Ok(out)
    }

    /// Each element's bytes, bounds-checked against its view (stride honored).
    fn elements(
        &self,
        ix: usize,
        acc: &AccessorJ,
        element: usize,
        what: &str,
    ) -> Result<impl ExactSizeIterator<Item = &'a [u8]> + use<'a>, GlbError> {
        if acc.sparse.is_some() {
            return Err(GlbError::Unsupported {
                what: format!("accessor {ix} ({what}) is sparse"),
                hint: "repack with gltf-transform optimize --sparse false",
            });
        }
        let count = usize::try_from(acc.count).unwrap_or(usize::MAX);
        if count > MAX_INDICES {
            return Err(GlbError::Limit {
                what: "an accessor's count",
                limit: MAX_INDICES as u64,
                got: acc.count,
            });
        }
        let Some(view_ix) = acc.buffer_view else {
            return Err(malformed(format!(
                "accessor {ix} ({what}) has no bufferView"
            )));
        };
        let (view, stride) = self.view(view_ix)?;
        let stride = stride.map_or(element, |s| s as usize);
        if stride < element {
            return Err(malformed(format!(
                "accessor {ix}: stride {stride} under its element {element}"
            )));
        }
        let offset = acc.byte_offset as usize;
        if count > 0 {
            let last = (count - 1)
                .checked_mul(stride)
                .and_then(|x| x.checked_add(offset))
                .and_then(|x| x.checked_add(element));
            if last.is_none_or(|end| end > view.len()) {
                return Err(malformed(format!(
                    "accessor {ix} ({what}) runs past bufferView {view_ix}"
                )));
            }
        }
        // every element is inside the view: the last one was checked above
        Ok((0..count).map(move |i| &view[offset + i * stride..offset + i * stride + element]))
    }
}

// ------------------------------------------------------------------------------------------------- transforms

fn local(node: &NodeJ) -> Mat4 {
    if let Some(m) = node.matrix {
        return m;
    }
    trs(
        node.translation.unwrap_or([0.0; 3]),
        node.rotation.unwrap_or([0.0, 0.0, 0.0, 1.0]),
        node.scale.unwrap_or([1.0; 3]),
    )
}

/// Smooth normals from the triangles (area-weighted), for a primitive that has none.
pub fn smooth_normals(positions: &[[f32; 3]], indices: &[u32]) -> Vec<[f32; 3]> {
    let mut acc = vec![[0.0f32; 3]; positions.len()];
    for tri in indices.as_chunks::<3>().0 {
        let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let (p, q, r) = (positions[a], positions[b], positions[c]);
        let u = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
        let v = [r[0] - p[0], r[1] - p[1], r[2] - p[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        for k in [a, b, c] {
            for d in 0..3 {
                acc[k][d] += n[d];
            }
        }
    }
    acc.into_iter().map(normalize).collect()
}

/// Every value finite.
fn finite(v: &[f32]) -> bool {
    v.iter().all(|x| x.is_finite())
}

// ------------------------------------------------------------------------------------------------- the read

/// Reads a GLB's bytes: its default scene flattened, its materials, its embedded images.
pub fn read(bytes: &[u8]) -> Result<Glb<'_>, GlbError> {
    let (json, bin) = split(bytes)?;
    let doc: Doc = serde_json::from_slice(json).map_err(|e| malformed(format!("JSON: {e}")))?;
    if !doc.asset.version.starts_with("2.") {
        return Err(GlbError::Unsupported {
            what: format!("glTF version {:?}", doc.asset.version),
            hint: "export glTF 2.0",
        });
    }
    let missing: Vec<&str> = doc
        .extensions_required
        .iter()
        .map(String::as_str)
        .filter(|e| !READ_EXTENSIONS.contains(e))
        .collect();
    if !missing.is_empty() {
        return Err(GlbError::Unsupported {
            what: format!("required extension(s) {}", missing.join(", ")),
            hint: RECIPE_HINT,
        });
    }
    if doc.images.len() > MAX_IMAGES {
        return Err(GlbError::Limit {
            what: "the number of images",
            limit: MAX_IMAGES as u64,
            got: doc.images.len() as u64,
        });
    }
    let mut findings = Vec::new();
    for e in &doc.extensions_used {
        if !READ_EXTENSIONS.contains(&e.as_str()) && e != "KHR_texture_transform" {
            findings.push(format!("extension {e} is used by the file and not drawn"));
        }
    }
    let reader = Reader { doc: &doc, bin };
    let materials: Vec<Material> = doc
        .materials
        .iter()
        .enumerate()
        .map(|(i, m)| material(&doc, i, m, &mut findings))
        .collect();
    let images = doc
        .images
        .iter()
        .enumerate()
        .map(|(i, img)| {
            let name = img.name.clone().unwrap_or_else(|| format!("image {i}"));
            let Some(view) = img.buffer_view else {
                findings.push(format!(
                    "{name}: an external or data: image is not read; pack it into the GLB"
                ));
                return None;
            };
            match reader.view(view) {
                Ok((bytes, _)) => Some(Image {
                    name,
                    mime: img.mime_type.clone().unwrap_or_default(),
                    bytes,
                }),
                Err(e) => {
                    findings.push(format!("{name}: {e}"));
                    None
                }
            }
        })
        .collect();
    let roots = match doc
        .scene
        .or(if doc.scenes.is_empty() { None } else { Some(0) })
    {
        Some(s) => doc
            .scenes
            .get(s)
            .map(|s| s.nodes.clone())
            .unwrap_or_default(),
        // no scene: every node no other node names as its child
        None => {
            let mut child = vec![false; doc.nodes.len()];
            for c in doc.nodes.iter().flat_map(|n| n.children.iter()) {
                if let Some(slot) = child.get_mut(*c) {
                    *slot = true;
                }
            }
            (0..doc.nodes.len()).filter(|i| !child[*i]).collect()
        }
    };
    let mut glb = Glb {
        materials,
        images,
        generator: doc.asset.generator.clone(),
        extensions_used: doc.extensions_used.clone(),
        ..Glb::default()
    };
    let mut totals = (0usize, 0usize);
    // each drawn primitive's node, mesh and index in the mesh (the rig's deforms follow this order)
    let mut sources: Vec<rig::Source> = Vec::new();
    let mut stack: Vec<(usize, Mat4, usize)> =
        roots.into_iter().rev().map(|n| (n, IDENTITY, 0)).collect();
    let mut visits = 0usize;
    while let Some((ix, parent, depth)) = stack.pop() {
        visits += 1;
        if depth > MAX_DEPTH || visits > doc.nodes.len().saturating_mul(4).max(1) {
            return Err(malformed("the node graph is too deep or has a cycle"));
        }
        let node = doc
            .nodes
            .get(ix)
            .ok_or_else(|| malformed(format!("node {ix} does not exist")))?;
        let world = mul(&parent, &local(node));
        if !finite(&world) {
            return Err(malformed(format!("node {ix}'s transform is not finite")));
        }
        if let Some(mesh_ix) = node.mesh {
            let mesh = doc
                .meshes
                .get(mesh_ix)
                .ok_or_else(|| malformed(format!("mesh {mesh_ix} does not exist")))?;
            for (p_ix, prim) in mesh.primitives.iter().enumerate() {
                let at = format!("mesh {mesh_ix} primitive {p_ix}");
                if let Some(p) = primitive(&reader, prim, &world, &at, &mut findings)? {
                    totals.0 += p.positions.len();
                    totals.1 += p.indices.len();
                    if totals.0 > MAX_VERTICES {
                        return Err(GlbError::Limit {
                            what: "the model's vertices",
                            limit: MAX_VERTICES as u64,
                            got: totals.0 as u64,
                        });
                    }
                    if totals.1 > MAX_INDICES {
                        return Err(GlbError::Limit {
                            what: "the model's indices",
                            limit: MAX_INDICES as u64,
                            got: totals.1 as u64,
                        });
                    }
                    glb.primitives.push(p);
                    sources.push(rig::Source {
                        node: ix,
                        mesh: mesh_ix,
                        primitive: p_ix,
                    });
                }
            }
        }
        for child in node.children.iter().rev() {
            stack.push((*child, world, depth + 1));
        }
    }
    glb.bounds = bounds(&glb.primitives);
    glb.rig = rig::read(&reader, &sources, &glb.primitives, &mut findings);
    glb.findings = findings;
    Ok(glb)
}

fn primitive(
    reader: &Reader<'_, '_>,
    prim: &PrimJ,
    world: &Mat4,
    at: &str,
    findings: &mut Vec<String>,
) -> Result<Option<Primitive>, GlbError> {
    if prim.mode.is_some_and(|m| m != 4) {
        findings.push(format!(
            "{at}: mode {} is not triangles, not drawn",
            prim.mode.unwrap_or(4)
        ));
        return Ok(None);
    }
    let Some(&pos_ix) = prim.attributes.get("POSITION") else {
        findings.push(format!("{at}: no POSITION, not drawn"));
        return Ok(None);
    };
    if let Some(m) = prim.material.filter(|m| *m >= reader.doc.materials.len()) {
        return Err(malformed(format!("{at} names material {m}")));
    }
    let local_positions: Vec<[f32; 3]> = reader.floats::<3>(pos_ix, "POSITION")?;
    if !local_positions.iter().all(|p| finite(p)) {
        return Err(malformed(format!("{at}: a POSITION is not finite")));
    }
    let n = local_positions.len();
    let indices = match prim.indices {
        Some(ix) => reader.indices(ix, n)?,
        None => (0..n as u32).collect(),
    };
    let indices: Vec<u32> = indices[..indices.len() - indices.len() % 3].to_vec();
    let normals = match prim.attributes.get("NORMAL") {
        Some(&ix) => {
            let v = reader.floats::<3>(ix, "NORMAL")?;
            if v.len() != n {
                return Err(malformed(format!(
                    "{at}: {} normals for {n} positions",
                    v.len()
                )));
            }
            v
        }
        None => smooth_normals(&local_positions, &indices),
    };
    let uvs = match prim.attributes.get("TEXCOORD_0") {
        Some(&ix) => {
            let v = reader.floats::<2>(ix, "TEXCOORD_0")?;
            if v.len() != n {
                return Err(malformed(format!(
                    "{at}: {} UVs for {n} positions",
                    v.len()
                )));
            }
            v
        }
        None => vec![[0.0; 2]; n],
    };
    let nm = normal_matrix(world);
    Ok(Some(Primitive {
        positions: local_positions.iter().map(|p| apply(world, *p)).collect(),
        normals: normals.iter().map(|v| apply_normal(&nm, *v)).collect(),
        uvs: uvs
            .into_iter()
            .map(|uv| if finite(&uv) { uv } else { [0.0; 2] })
            .collect(),
        indices,
        material: prim.material,
    }))
}

fn bounds(primitives: &[Primitive]) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for p in primitives.iter().flat_map(|p| p.positions.iter()) {
        for d in 0..3 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    if lo[0] > hi[0] {
        return ([-0.5; 3], [0.5; 3]);
    }
    (lo, hi)
}

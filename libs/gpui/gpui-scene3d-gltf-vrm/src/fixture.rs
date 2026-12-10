//! Models authored in code (CC0, written for this kit): the tests' and the showcase's GLB files, built as bytes so no
//! user's model file is ever committed. A user's own Meshy exports are read in place by path, never here. The one file is
//! [`FOX`], the Khronos sample fox (CC0 model, CC-BY 4.0 rig, `tests/fixtures/fox/LICENSE.md`).

use serde_json::{json, Value};

mod rigged;
pub mod vrma;
pub use rigged::{about_z, tail, FOX, TAIL_HEIGHT, TAIL_JOINTS};

/// One sphere's material and texture.
#[derive(Clone, Debug, PartialEq)]
pub struct SphereSpec {
    /// Linear RGBA.
    pub base: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// KHR_materials_ior's `ior` (None: the extension is absent).
    pub ior: Option<f32>,
    /// KHR_materials_specular's `specularFactor` and `specularColorFactor` (None: absent).
    pub specular: Option<(f32, [f32; 3])>,
    /// A checker base-color texture of this side, px (None: no texture).
    pub checker: Option<u32>,
    /// A material extension body written as given (a test's out-of-range factor), merged over the two above.
    pub raw_extensions: Option<Value>,
}

impl Default for SphereSpec {
    /// A dark dielectric of middling roughness: its highlight is nearly all specular and not clipped, so ior and
    /// specular show.
    fn default() -> SphereSpec {
        SphereSpec {
            base: [0.05, 0.05, 0.06, 1.0],
            metallic: 0.0,
            roughness: 0.5,
            ior: None,
            specular: None,
            checker: None,
            raw_extensions: None,
        }
    }
}

/// A mesh: positions, normals, UVs, indices.
pub type Mesh = (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<u32>);

/// A UV sphere of radius 1.
pub fn sphere_mesh(rings: u32, segments: u32) -> Mesh {
    let (mut p, mut n, mut uv, mut ix) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for r in 0..=rings {
        let phi = std::f32::consts::PI * r as f32 / rings as f32;
        for s in 0..=segments {
            let theta = std::f32::consts::TAU * s as f32 / segments as f32;
            let v = [phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin()];
            p.push(v);
            n.push(v);
            uv.push([s as f32 / segments as f32, r as f32 / rings as f32]);
        }
    }
    for r in 0..rings {
        for s in 0..segments {
            let a = r * (segments + 1) + s;
            let b = a + segments + 1;
            ix.extend([a, a + 1, b, a + 1, b + 1, b]);
        }
    }
    (p, n, uv, ix)
}

/// A torus about the y axis (radius `big`, tube `small`).
pub fn torus_mesh(big: f32, small: f32, rings: u32, segments: u32) -> Mesh {
    let (mut p, mut n, mut uv, mut ix) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for r in 0..=rings {
        let u = std::f32::consts::TAU * r as f32 / rings as f32;
        for s in 0..=segments {
            let v = std::f32::consts::TAU * s as f32 / segments as f32;
            let normal = [v.cos() * u.cos(), v.sin(), v.cos() * u.sin()];
            let center = [big * u.cos(), 0.0, big * u.sin()];
            p.push([
                center[0] + small * normal[0],
                small * normal[1],
                center[2] + small * normal[2],
            ]);
            n.push(normal);
            uv.push([r as f32 / rings as f32, s as f32 / segments as f32]);
        }
    }
    for r in 0..rings {
        for s in 0..segments {
            let a = r * (segments + 1) + s;
            let b = a + segments + 1;
            ix.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    (p, n, uv, ix)
}

/// A checker of `side` px in two warm colors, as PNG bytes.
pub fn checker_png(side: u32) -> Vec<u8> {
    use image::ImageEncoder;
    let cell = (side / 8).max(1);
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    for y in 0..side {
        for x in 0..side {
            let on = ((x / cell) + (y / cell)).is_multiple_of(2);
            rgba.extend(if on {
                [232, 120, 52, 255]
            } else {
                [246, 230, 205, 255]
            });
        }
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(&rgba, side, side, image::ExtendedColorType::Rgba8)
        .expect("a PNG encodes into memory");
    out
}

/// A GLB under construction: one BIN chunk and its views.
#[derive(Default)]
struct Builder {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Builder {
    fn view(&mut self, bytes: &[u8]) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        self.views
            .push(json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len()}));
        self.bin.extend_from_slice(bytes);
        self.views.len() - 1
    }

    fn floats<const N: usize>(&mut self, data: &[[f32; N]], kind: &str, bounds: bool) -> usize {
        let bytes: Vec<u8> = data
            .iter()
            .flatten()
            .flat_map(|f| f.to_le_bytes())
            .collect();
        let view = self.view(&bytes);
        let mut acc =
            json!({"bufferView": view, "componentType": 5126, "count": data.len(), "type": kind});
        if bounds {
            let lo: Vec<f32> = (0..N)
                .map(|k| data.iter().map(|v| v[k]).fold(f32::MAX, f32::min))
                .collect();
            let hi: Vec<f32> = (0..N)
                .map(|k| data.iter().map(|v| v[k]).fold(f32::MIN, f32::max))
                .collect();
            acc["min"] = json!(lo);
            acc["max"] = json!(hi);
        }
        self.accessors.push(acc);
        self.accessors.len() - 1
    }

    fn indices(&mut self, data: &[u32]) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|i| i.to_le_bytes()).collect();
        let view = self.view(&bytes);
        self.accessors.push(json!({"bufferView": view, "componentType": 5125, "count": data.len(), "type": "SCALAR"}));
        self.accessors.len() - 1
    }

    fn primitive(&mut self, mesh: Mesh, material: usize) -> Value {
        let (p, n, uv, ix) = mesh;
        let position = self.floats(&p, "VEC3", true);
        let normal = self.floats(&n, "VEC3", false);
        let texcoord = self.floats(&uv, "VEC2", false);
        let indices = self.indices(&ix);
        json!({
            "attributes": {"POSITION": position, "NORMAL": normal, "TEXCOORD_0": texcoord},
            "indices": indices,
            "material": material,
        })
    }

    /// The file: the JSON chunk (padded with spaces) and the BIN chunk (padded with zeros).
    fn finish(mut self, mut doc: Value) -> Vec<u8> {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        doc["asset"] = json!({"version": "2.0", "generator": "vulpine meshy fixture (CC0)"});
        doc["buffers"] = json!([{"byteLength": self.bin.len()}]);
        doc["bufferViews"] = Value::Array(self.views);
        doc["accessors"] = Value::Array(self.accessors);
        glb(&doc, &self.bin)
    }
}

/// `bytes` (a GLB) with every material made emissive: `factor` times its own base-color texture (lit from inside where
/// the fur is bright), at KHR_materials_emissive_strength `strength`. The BIN chunk is kept.
pub fn with_emissive(bytes: &[u8], factor: [f32; 3], strength: f32) -> Vec<u8> {
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().expect("a GLB header")) as usize;
    let mut doc: Value =
        serde_json::from_slice(&bytes[20..20 + json_len]).expect("the GLB's JSON chunk");
    let bin = bytes.get(20 + json_len + 8..).unwrap_or_default();
    if let Some(materials) = doc["materials"].as_array_mut() {
        for m in materials {
            m["emissiveFactor"] = json!(factor);
            let texture = m["pbrMetallicRoughness"]["baseColorTexture"].clone();
            if !texture.is_null() {
                m["emissiveTexture"] = texture;
            }
            m["extensions"]["KHR_materials_emissive_strength"] =
                json!({"emissiveStrength": strength});
        }
    }
    let used = doc["extensionsUsed"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    if !used.iter().any(|e| e == "KHR_materials_emissive_strength") {
        let mut used = used;
        used.push(json!("KHR_materials_emissive_strength"));
        doc["extensionsUsed"] = Value::Array(used);
    }
    glb(&doc, bin)
}

/// A GLB container around a JSON document and a BIN chunk.
pub fn glb(doc: &Value, bin: &[u8]) -> Vec<u8> {
    let mut json = serde_json::to_vec(doc).expect("JSON serializes");
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut bin = bin.to_vec();
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let total = 12 + 8 + json.len() + if bin.is_empty() { 0 } else { 8 + bin.len() };
    let mut out = Vec::with_capacity(total);
    out.extend(0x4654_6C67u32.to_le_bytes());
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(0x4E4F_534Au32.to_le_bytes());
    out.extend(json);
    if !bin.is_empty() {
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(0x004E_4942u32.to_le_bytes());
        out.extend(bin);
    }
    out
}

fn material_json(spec: &SphereSpec, texture: Option<usize>) -> Value {
    let mut m = json!({
        "name": "fixture",
        "pbrMetallicRoughness": {
            "baseColorFactor": spec.base,
            "metallicFactor": spec.metallic,
            "roughnessFactor": spec.roughness,
        },
    });
    if let Some(t) = texture {
        m["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": t});
    }
    let mut ext = serde_json::Map::new();
    if let Some(ior) = spec.ior {
        ext.insert("KHR_materials_ior".into(), json!({"ior": ior}));
    }
    if let Some((factor, color)) = spec.specular {
        ext.insert(
            "KHR_materials_specular".into(),
            json!({"specularFactor": factor, "specularColorFactor": color}),
        );
    }
    if let Some(Value::Object(raw)) = &spec.raw_extensions {
        ext.extend(raw.clone());
    }
    if !ext.is_empty() {
        m["extensions"] = Value::Object(ext);
    }
    m
}

fn used(materials: &[Value]) -> Vec<String> {
    let mut names: Vec<String> = materials
        .iter()
        .filter_map(|m| m.get("extensions").and_then(Value::as_object))
        .flat_map(|e| e.keys().cloned())
        .collect();
    names.sort();
    names.dedup();
    names
}

/// One sphere of radius 1 at the origin with `spec`'s material.
pub fn sphere(spec: &SphereSpec) -> Vec<u8> {
    let mut b = Builder::default();
    let (mut textures, mut images) = (vec![], vec![]);
    if let Some(side) = spec.checker {
        let view = b.view(&checker_png(side));
        images.push(json!({"bufferView": view, "mimeType": "image/png", "name": "checker"}));
        textures.push(json!({"source": 0}));
    }
    let material = material_json(spec, spec.checker.map(|_| 0));
    let prim = b.primitive(sphere_mesh(32, 48), 0);
    let materials = vec![material];
    let doc = json!({
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0, "name": "sphere"}],
        "meshes": [{"primitives": [prim]}],
        "materials": materials,
        "textures": textures,
        "images": images,
        "extensionsUsed": used(&materials),
    });
    b.finish(doc)
}

/// The showcase's model: a checkered dense dielectric (ior 2.4, specular 1)
/// beside a gold torus. The sphere intentionally differs from core glTF's
/// ior 1.5 so the comparison exercises real material inputs. Two nodes with
/// their own transforms, two materials, one 256 px texture.
pub fn showcase() -> Vec<u8> {
    let mut b = Builder::default();
    let view = b.view(&checker_png(256));
    let sphere_spec = SphereSpec {
        base: [1.0, 1.0, 1.0, 1.0],
        roughness: 0.18,
        ior: Some(2.4),
        specular: Some((1.0, [1.0, 1.0, 1.0])),
        checker: Some(256),
        ..SphereSpec::default()
    };
    let gold = SphereSpec {
        base: [1.0, 0.78, 0.34, 1.0],
        metallic: 1.0,
        roughness: 0.28,
        specular: Some((0.8, [1.0, 0.9, 0.7])),
        ..SphereSpec::default()
    };
    let mut sphere_material = material_json(&sphere_spec, Some(0));
    sphere_material["name"] = json!("Dielectric comparison sphere (ior 2.4)");
    let materials = vec![sphere_material, material_json(&gold, None)];
    let sphere = b.primitive(sphere_mesh(32, 48), 0);
    let torus = b.primitive(torus_mesh(0.7, 0.25, 48, 24), 1);
    let doc = json!({
        "scene": 0,
        "scenes": [{"nodes": [0, 1]}],
        "nodes": [
            {"mesh": 0, "name": "sphere", "translation": [-0.75, 0.0, 0.0], "scale": [0.8, 0.8, 0.8]},
            {"mesh": 1, "name": "torus", "translation": [1.0, 0.0, 0.0], "rotation": [0.3826834, 0.0, 0.0, 0.9238795]},
        ],
        "meshes": [{"primitives": [sphere]}, {"primitives": [torus]}],
        "materials": materials,
        "textures": [{"source": 0}],
        "images": [{"bufferView": view, "mimeType": "image/png", "name": "checker"}],
        "extensionsUsed": used(&materials),
    });
    b.finish(doc)
}

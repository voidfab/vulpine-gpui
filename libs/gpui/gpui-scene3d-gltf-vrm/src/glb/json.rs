//! The glTF JSON this reader takes: only the fields a static model draws with; the rest of the document is skipped by
//! serde. Skins, animations and morph targets stay JSON values here: the rig reader (`glb/rig.rs`) parses each on its
//! own, so a broken clip is a finding and never refuses the file.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Doc {
    pub(super) asset: Asset,
    pub(super) scene: Option<usize>,
    pub(super) scenes: Vec<SceneJ>,
    pub(super) nodes: Vec<NodeJ>,
    pub(super) meshes: Vec<MeshJ>,
    pub(super) accessors: Vec<AccessorJ>,
    pub(super) buffer_views: Vec<ViewJ>,
    pub(super) buffers: Vec<BufferJ>,
    pub(super) materials: Vec<MaterialJ>,
    pub(super) textures: Vec<TextureJ>,
    pub(super) images: Vec<ImageJ>,
    pub(super) skins: Vec<Value>,
    pub(super) animations: Vec<Value>,
    pub(super) extensions_used: Vec<String>,
    pub(super) extensions_required: Vec<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct Asset {
    pub(super) version: String,
    pub(super) generator: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct SceneJ {
    pub(super) nodes: Vec<usize>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct NodeJ {
    pub(super) children: Vec<usize>,
    pub(super) mesh: Option<usize>,
    pub(super) skin: Option<usize>,
    pub(super) weights: Option<Vec<f32>>,
    pub(super) matrix: Option<[f32; 16]>,
    pub(super) translation: Option<[f32; 3]>,
    pub(super) rotation: Option<[f32; 4]>,
    pub(super) scale: Option<[f32; 3]>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct MeshJ {
    pub(super) primitives: Vec<PrimJ>,
    pub(super) weights: Option<Vec<f32>>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct PrimJ {
    pub(super) attributes: BTreeMap<String, usize>,
    pub(super) indices: Option<usize>,
    pub(super) material: Option<usize>,
    pub(super) mode: Option<u32>,
    pub(super) targets: Vec<Value>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct AccessorJ {
    pub(super) buffer_view: Option<usize>,
    pub(super) byte_offset: u64,
    pub(super) component_type: u32,
    pub(super) normalized: bool,
    pub(super) count: u64,
    #[serde(rename = "type")]
    pub(super) kind: String,
    pub(super) sparse: Option<Value>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct ViewJ {
    pub(super) buffer: usize,
    pub(super) byte_offset: u64,
    pub(super) byte_length: u64,
    pub(super) byte_stride: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct BufferJ {
    pub(super) uri: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct MaterialJ {
    pub(super) name: Option<String>,
    pub(super) pbr_metallic_roughness: Option<PbrJ>,
    pub(super) normal_texture: Option<TexInfoJ>,
    pub(super) occlusion_texture: Option<TexInfoJ>,
    pub(super) emissive_texture: Option<TexInfoJ>,
    pub(super) emissive_factor: Option<[f32; 3]>,
    pub(super) alpha_mode: Option<String>,
    pub(super) alpha_cutoff: Option<f32>,
    pub(super) double_sided: bool,
    pub(super) extensions: BTreeMap<String, Value>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct PbrJ {
    pub(super) base_color_factor: Option<[f32; 4]>,
    pub(super) base_color_texture: Option<TexInfoJ>,
    pub(super) metallic_factor: Option<f32>,
    pub(super) roughness_factor: Option<f32>,
    pub(super) metallic_roughness_texture: Option<TexInfoJ>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct TexInfoJ {
    pub(super) index: usize,
    pub(super) tex_coord: u32,
    pub(super) scale: Option<f32>,
    pub(super) strength: Option<f32>,
    pub(super) extensions: BTreeMap<String, Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct TextureJ {
    pub(super) source: Option<usize>,
    pub(super) extensions: BTreeMap<String, Value>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct ImageJ {
    pub(super) buffer_view: Option<usize>,
    pub(super) mime_type: Option<String>,
    pub(super) uri: Option<String>,
    pub(super) name: Option<String>,
}

/// A skin (parsed by the rig reader).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SkinJ {
    pub(super) joints: Vec<usize>,
    #[serde(default)]
    pub(super) inverse_bind_matrices: Option<usize>,
}

/// An animation (parsed by the rig reader).
#[derive(Deserialize)]
pub(super) struct AnimationJ {
    #[serde(default)]
    pub(super) name: Option<String>,
    pub(super) channels: Vec<ChannelJ>,
    pub(super) samplers: Vec<SamplerJ>,
}

#[derive(Deserialize)]
pub(super) struct ChannelJ {
    pub(super) sampler: usize,
    pub(super) target: TargetJ,
}

#[derive(Deserialize)]
pub(super) struct TargetJ {
    #[serde(default)]
    pub(super) node: Option<usize>,
    pub(super) path: String,
}

#[derive(Deserialize)]
pub(super) struct SamplerJ {
    pub(super) input: usize,
    pub(super) output: usize,
    #[serde(default)]
    pub(super) interpolation: Option<String>,
}

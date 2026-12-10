//! An imported avatar's resources on omuzaki's renderer: its textures, materials and meshes (with their morph
//! targets), and the materials an expression's colour or UV bind moves, kept ready to re-send.
//!
//! Ported from omuzaki-stage's `avatar/upload.rs` and `upload/release.rs` (Dazsel and Omuzaki contributors, MIT OR
//! Apache-2.0; notice in this crate's `LICENSE-omuzaki`), with the stage's error type and logging replaced by
//! [`VrmError`].

use std::collections::BTreeMap;

use omuzaki_avatar::buffers::{BindDeltas, MaterialDelta};
use omuzaki_avatar_api::avatar::ImportedAvatar;
use omuzaki_char_api::{MaterialError, MaterialName, MaterialSpec, TextureName};
use omuzaki_core::colour::Colour;
use omuzaki_core::glam::Vec4;
use omuzaki_io_api::ColorBindKind;
use omuzaki_render_api::{
    Material, MaterialId, MeshId, MeshOptions, MeshUsage, OutlineStyle, Renderer, Shading,
    TextureId,
};

use super::VrmError;

/// One mesh of the avatar on the renderer.
#[derive(Copy, Clone, Debug)]
pub(super) struct UploadedMesh {
    pub(super) mesh: MeshId,
    pub(super) material: MaterialId,
}

/// A material an expression bind moves: its handle, the material as the file has it, and the copy re-sent with the
/// frame's deltas on top (made once, so a frame that re-sends it allocates nothing).
#[derive(Clone, Debug)]
struct BoundMaterial {
    id: MaterialId,
    base: Material,
    sent: Material,
}

/// The avatar's resources on the renderer; given back with [`AvatarUpload::release`].
#[derive(Debug)]
pub(super) struct AvatarUpload {
    /// In the avatar's mesh order.
    pub(super) meshes: Vec<UploadedMesh>,
    materials: BTreeMap<MaterialName, MaterialId>,
    textures: BTreeMap<TextureName, TextureId>,
    /// The materials a bind moves, in the evaluator's [`BindDeltas`] order.
    bound: Vec<BoundMaterial>,
}

impl AvatarUpload {
    /// Uploads `avatar`: textures, then the materials that read them, then the meshes with their morph targets. All
    /// or nothing: on an error what was created is released.
    pub(super) fn upload(
        renderer: &mut dyn Renderer,
        avatar: &ImportedAvatar,
        bound: &BindDeltas,
    ) -> Result<Self, VrmError> {
        let mut upload = Self {
            meshes: Vec::with_capacity(avatar.meshes.len()),
            materials: BTreeMap::new(),
            textures: BTreeMap::new(),
            bound: Vec::with_capacity(bound.len()),
        };
        if let Err(error) = upload.fill(renderer, avatar, bound) {
            let _ = upload.release(renderer);
            return Err(error);
        }
        Ok(upload)
    }

    fn fill(
        &mut self,
        renderer: &mut dyn Renderer,
        avatar: &ImportedAvatar,
        bound: &BindDeltas,
    ) -> Result<(), VrmError> {
        for (name, data) in &avatar.textures {
            let id = renderer
                .create_texture(&data.desc, Some(&data.rgba8))
                .map_err(|e| VrmError::Render(format!("texture '{name}': {e}")))?;
            self.textures.insert(name.clone(), id);
        }
        for (name, spec) in &avatar.materials {
            let material = self.material_of(name, spec, avatar)?;
            let id = renderer
                .create_material(&material)
                .map_err(|e| VrmError::Render(format!("material '{name}': {e}")))?;
            self.materials.insert(name.clone(), id);
        }
        for (name, _) in bound.iter() {
            let (id, spec) = self
                .materials
                .get(name)
                .copied()
                .zip(avatar.materials.get(name))
                .ok_or_else(|| {
                    VrmError::Avatar(format!(
                        "an expression binds material '{name}', which the avatar lacks"
                    ))
                })?;
            let base = self.material_of(name, spec, avatar)?;
            self.bound.push(BoundMaterial {
                id,
                sent: base.clone(),
                base,
            });
        }
        for (index, avatar_mesh) in avatar.meshes.iter().enumerate() {
            let mesh = &avatar_mesh.mesh;
            let material = *self.materials.get(&mesh.material).ok_or_else(|| {
                VrmError::Avatar(format!(
                    "mesh {index} ('{}') uses material '{}', which the avatar lacks",
                    mesh.name, mesh.material
                ))
            })?;
            let options = MeshOptions {
                usage: MeshUsage::Static,
                morphs: avatar_mesh.morphs.clone(),
            };
            let id = renderer
                .create_mesh_with(&mesh.geometry, &options)
                .map_err(|e| VrmError::Render(format!("mesh {index} ('{}'): {e}", mesh.name)))?;
            self.meshes.push(UploadedMesh { mesh: id, material });
        }
        Ok(())
    }

    /// The renderer material for `spec`, drawing the `MToon` outline and lighting the importer kept for `name`.
    fn material_of(
        &self,
        name: &MaterialName,
        spec: &MaterialSpec,
        avatar: &ImportedAvatar,
    ) -> Result<Material, VrmError> {
        let mut material = spec
            .to_material(&|texture| self.textures.get(texture).copied(), &|_| None)
            .map_err(|e| VrmError::Avatar(format!("material '{name}': {e}")))?;
        if let (Some(line), Some(outline)) = (material.outline.as_mut(), avatar.outlines.get(name))
        {
            line.width = outline.width;
            material.outline_style = OutlineStyle {
                width_mode: outline.width_mode,
                width_texture: outline
                    .width_texture
                    .as_ref()
                    .and_then(|t| self.textures.get(t).copied()),
                lighting_mix: outline.lighting_mix,
            };
        }
        if let Some(mtoon) = avatar.mtoon.get(name) {
            let lit = mtoon.try_map(|texture| {
                self.textures
                    .get(texture)
                    .copied()
                    .ok_or_else(|| MaterialError::MissingTexture(texture.clone()))
            });
            let lit = lit.map_err(|e| VrmError::Avatar(format!("material '{name}': {e}")))?;
            material.mtoon = Some(Box::new(lit));
        }
        Ok(material)
    }

    /// Re-sends every bound material whose deltas moved this frame. Returns how many were sent.
    pub(super) fn send_binds(
        &mut self,
        renderer: &mut dyn Renderer,
        binds: &BindDeltas,
    ) -> Result<u32, VrmError> {
        let mut sent = 0;
        for (bound, (name, delta)) in self.bound.iter_mut().zip(binds.iter()) {
            if !delta.moved() {
                continue;
            }
            apply_delta(&bound.base, delta, &mut bound.sent);
            renderer
                .update_material(bound.id, &bound.sent)
                .map_err(|e| VrmError::Render(format!("material '{name}' moved: {e}")))?;
            sent += 1;
        }
        Ok(sent)
    }

    /// Releases everything in the one order that never fails with `InUse`: materials, then the textures they read,
    /// then meshes. Keeps going after a failure and returns the first.
    pub(super) fn release(self, renderer: &mut dyn Renderer) -> Result<(), VrmError> {
        let mut first = None;
        let ids = self
            .materials
            .values()
            .map(|m| (*m).into())
            .chain(self.textures.values().map(|t| (*t).into()))
            .chain(self.meshes.iter().map(|m| m.mesh.into()));
        for id in ids {
            if let Err(e) = renderer.release(id) {
                first.get_or_insert(e);
            }
        }
        first.map_or(Ok(()), |e| {
            Err(VrmError::Render(format!("releasing the avatar: {e}")))
        })
    }
}

/// `colour` plus a linear-light delta, clamped to what a colour holds.
fn shifted(colour: Colour, delta: Vec4) -> Colour {
    Colour::from_linear(
        colour.to_linear() + delta.truncate(),
        colour.alpha() + delta.w,
    )
}

/// Writes `base` with `delta` on top into `out`, field by field, so `out` keeps its allocations (VRM 1.0
/// `expressions.md`, material colour and texture transform binds).
fn apply_delta(base: &Material, delta: &MaterialDelta, out: &mut Material) {
    out.base = shifted(base.base, delta.colour(ColorBindKind::Color));
    out.uv_transform.scale = base.uv_transform.scale + delta.uv_scale();
    out.uv_transform.offset = base.uv_transform.offset + delta.uv_offset();
    if let (Shading::Toon(from), Shading::Toon(to)) = (&base.shading, &mut out.shading) {
        to.emissive = shifted(from.emissive, delta.colour(ColorBindKind::EmissionColor));
        to.shade = shifted(from.shade, delta.colour(ColorBindKind::ShadeColor));
        to.rim.colour = shifted(from.rim.colour, delta.colour(ColorBindKind::RimColor));
    }
    if let (Some(from), Some(to)) = (&base.mtoon, &mut out.mtoon) {
        to.shade = shifted(from.shade, delta.colour(ColorBindKind::ShadeColor));
        to.rim = shifted(from.rim, delta.colour(ColorBindKind::RimColor));
        to.matcap = shifted(from.matcap, delta.colour(ColorBindKind::MatcapColor));
    }
    if let (Some(from), Some(to)) = (&base.outline, &mut out.outline) {
        to.colour = shifted(from.colour, delta.colour(ColorBindKind::OutlineColor));
    }
}

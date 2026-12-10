//! A glTF material read for the lit path: metallic-roughness factors and slots, alpha, and the KHR_materials_ior /
//! KHR_materials_specular / KHR_materials_emissive_strength parameters, each checked against its extension's range (out
//! of range: the default and a finding).

use serde_json::Value;

use super::json::{Doc, MaterialJ, TexInfoJ};
use super::{finite, Alpha, Material, TextureSlots, IOR_DEFAULT};

/// KHR_materials_ior's `ior`: 1 or more, or exactly 0 (the extension's schema); else the default and a finding.
fn read_ior(ext: Option<&Value>, at: &str, findings: &mut Vec<String>) -> (f32, bool) {
    let Some(body) = ext else {
        return (IOR_DEFAULT, false);
    };
    match body.get("ior").map(Value::as_f64) {
        None => (IOR_DEFAULT, true),
        Some(Some(v)) if v.is_finite() && (v >= 1.0 || v == 0.0) => (v as f32, true),
        Some(v) => {
            findings.push(format!(
                "{at}: KHR_materials_ior ior {v:?} out of range, drawn at {IOR_DEFAULT}"
            ));
            (IOR_DEFAULT, false)
        }
    }
}

/// KHR_materials_specular's factors: `specularFactor` in 0..=1, `specularColorFactor` finite and not negative (no
/// upper bound in the extension); else the defaults and a finding.
fn read_specular(
    ext: Option<&Value>,
    at: &str,
    findings: &mut Vec<String>,
) -> (f32, [f32; 3], bool) {
    let Some(body) = ext else {
        return (1.0, [1.0; 3], false);
    };
    let factor = match body.get("specularFactor").map(Value::as_f64) {
        None => Some(1.0),
        Some(Some(v)) if (0.0..=1.0).contains(&v) => Some(v as f32),
        Some(_) => None,
    };
    let color = match body.get("specularColorFactor") {
        None => Some([1.0; 3]),
        Some(Value::Array(a)) if a.len() == 3 => {
            let c: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
            (c.len() == 3
                && c.iter()
                    .all(|x| x.is_finite() && *x >= 0.0 && *x <= f64::from(f32::MAX)))
            .then(|| [c[0] as f32, c[1] as f32, c[2] as f32])
        }
        Some(_) => None,
    };
    match (factor, color) {
        (Some(f), Some(c)) => (f, c, true),
        _ => {
            findings.push(format!(
                "{at}: KHR_materials_specular factors out of range, drawn at the defaults"
            ));
            (1.0, [1.0; 3], false)
        }
    }
}

/// A texture slot's image index (EXT_texture_webp's source first), or `None` with a finding.
fn slot(doc: &Doc, info: Option<&TexInfoJ>, at: &str, findings: &mut Vec<String>) -> Option<usize> {
    let info = info?;
    if info.tex_coord != 0 {
        findings.push(format!(
            "{at} reads TEXCOORD_{}: not drawn (TEXCOORD_0 only)",
            info.tex_coord
        ));
        return None;
    }
    if info.extensions.contains_key("KHR_texture_transform") {
        findings.push(format!("{at}: KHR_texture_transform ignored"));
    }
    let Some(texture) = doc.textures.get(info.index) else {
        findings.push(format!("{at}: texture {} does not exist", info.index));
        return None;
    };
    let webp = texture
        .extensions
        .get("EXT_texture_webp")
        .and_then(|e| e.get("source"))
        .and_then(Value::as_u64)
        .map(|s| s as usize);
    let source = webp.or(texture.source);
    match source {
        Some(s) if s < doc.images.len() => Some(s),
        _ => {
            findings.push(format!(
                "{at}: texture {} has no image this reader takes",
                info.index
            ));
            None
        }
    }
}

pub(super) fn material(
    doc: &Doc,
    ix: usize,
    m: &MaterialJ,
    findings: &mut Vec<String>,
) -> Material {
    let at = format!("material {ix} ({})", m.name.as_deref().unwrap_or("unnamed"));
    let pbr = m.pbr_metallic_roughness.as_ref();
    let mut out = Material {
        name: m.name.clone().unwrap_or_else(|| format!("material {ix}")),
        ..Material::default()
    };
    let base = pbr.and_then(|p| p.base_color_factor).unwrap_or([1.0; 4]);
    out.base_color = if finite(&base) {
        base.map(|x| x.clamp(0.0, 1.0))
    } else {
        [1.0; 4]
    };
    out.metallic = pbr
        .and_then(|p| p.metallic_factor)
        .filter(|x| x.is_finite())
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    out.roughness = pbr
        .and_then(|p| p.roughness_factor)
        .filter(|x| x.is_finite())
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    let strength = m
        .extensions
        .get("KHR_materials_emissive_strength")
        .and_then(|e| e.get("emissiveStrength"))
        .and_then(Value::as_f64)
        .filter(|s| s.is_finite() && *s >= 0.0)
        .map_or(1.0, |s| s as f32);
    let emissive = m.emissive_factor.unwrap_or([0.0; 3]);
    out.emissive = if finite(&emissive) {
        emissive.map(|x| x.max(0.0) * strength)
    } else {
        [0.0; 3]
    };
    out.normal_scale = m
        .normal_texture
        .as_ref()
        .and_then(|t| t.scale)
        .filter(|x| x.is_finite())
        .unwrap_or(1.0);
    out.occlusion_strength = m
        .occlusion_texture
        .as_ref()
        .and_then(|t| t.strength)
        .filter(|x| x.is_finite())
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    out.alpha = match m.alpha_mode.as_deref() {
        Some("MASK") => Alpha::Mask(
            m.alpha_cutoff
                .filter(|c| c.is_finite())
                .unwrap_or(0.5)
                .clamp(0.0, 1.0),
        ),
        Some("BLEND") => Alpha::Blend,
        _ => Alpha::Opaque,
    };
    out.double_sided = m.double_sided;
    (out.ior, out.has_ior) = read_ior(m.extensions.get("KHR_materials_ior"), &at, findings);
    let spec = m.extensions.get("KHR_materials_specular");
    (out.specular, out.specular_color, out.has_specular) = read_specular(spec, &at, findings);
    let spec_tex = |name: &str| -> Option<TexInfoJ> {
        spec.and_then(|s| s.get(name))
            .and_then(|t| serde_json::from_value(t.clone()).ok())
    };
    out.textures = TextureSlots {
        base_color: slot(
            doc,
            pbr.and_then(|p| p.base_color_texture.as_ref()),
            &format!("{at} base color"),
            findings,
        ),
        metallic_roughness: slot(
            doc,
            pbr.and_then(|p| p.metallic_roughness_texture.as_ref()),
            &format!("{at} metallic-roughness"),
            findings,
        ),
        normal: slot(
            doc,
            m.normal_texture.as_ref(),
            &format!("{at} normal"),
            findings,
        ),
        occlusion: slot(
            doc,
            m.occlusion_texture.as_ref(),
            &format!("{at} occlusion"),
            findings,
        ),
        emissive: slot(
            doc,
            m.emissive_texture.as_ref(),
            &format!("{at} emissive"),
            findings,
        ),
        specular: slot(
            doc,
            spec_tex("specularTexture").as_ref(),
            &format!("{at} specular"),
            findings,
        ),
        specular_color: slot(
            doc,
            spec_tex("specularColorTexture").as_ref(),
            &format!("{at} specular color"),
            findings,
        ),
    };
    out
}

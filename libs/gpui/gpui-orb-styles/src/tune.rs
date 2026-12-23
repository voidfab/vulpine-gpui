//! Two bounded trims per style, applied to the current pose, never to the
//! driver. Reset is bit-exact. No saved value can address a state or clock.
use crate::{OrbStyle, Uniforms};

pub const LIMIT: i8 = 3;
pub type Steps = [i8; 2];

#[derive(Clone, Copy, Debug)]
pub struct Trim {
    pub label: &'static str,
    field: Field,
}

#[derive(Clone, Copy, Debug)]
enum Field {
    Param(usize),
    Color(usize),
}

/// The order is the storage order. Sparse styles offer the intensity of
/// their accent rather than a second scalar that would change the signal.
pub fn controls(style: &OrbStyle) -> Option<[Trim; 2]> {
    let keys = match style.id {
        "classic" => ["radius", "color1"],
        "iris" => ["open", "glow"],
        "signal" => ["core", "rim"],
        "orbital" => ["chromaSpread", "glow"],
        "plasma" => ["sharp", "exposure"],
        "dither" | "water" | "inkblot" | "thermal" => ["gain", "contrast"],
        "storm" => ["warp", "contrast"],
        "cloud" => ["density", "exposure"],
        "phosphor" => ["density", "gain"],
        "radar" => ["swirl", "warp"],
        "galaxy" => ["wind", "density"],
        "scope" => ["width", "halo"],
        "sand" => ["grains", "spread"],
        "ripple" | "spectrogram" => ["radius", "tint"],
        "hypercube" => ["radius", "warm"],
        "cube" | "orbits" | "ribbon" | "web" => ["glow", "zoom"],
        "glass" => ["fold", "rim"],
        "aura" => ["line", "brightness"],
        "aura-mono" => ["line", "shine"],
        "mercury" => ["relief", "sheen"],
        "swell" => ["size", "deform"],
        "mosaic" => ["gap", "strength"],
        "meridian" => ["line", "bloom"],
        "petal-halo" => ["bloom", "trail"],
        "liquid" => ["sigma", "bend"],
        "wave-silk" => ["height", "fold"],
        _ => return None,
    };
    let trim = |key| {
        if let Some(i) = style.param_index(key) {
            let def = style.params[i];
            (!def.integrate).then_some(Trim {
                label: def.label,
                field: Field::Param(i),
            })
        } else {
            let i = style.color_index(key)?;
            Some(Trim {
                label: style.colors[i].label,
                field: Field::Color(i),
            })
        }
    };
    Some([trim(keys[0])?, trim(keys[1])?])
}

/// Adjust a fresh awake pose. Keep positive radii inside the original
/// silhouette's margin. No accumulated drift when frames are repeated.
pub fn apply(style: &OrbStyle, steps: Steps, block: &mut Uniforms) {
    if steps == [0; 2] {
        return;
    }
    let Some(trims) = controls(style) else { return };
    for (trim, step) in trims.into_iter().zip(steps) {
        if step == 0 {
            continue;
        }
        let n = f32::from(step.clamp(-LIMIT, LIMIT));
        match trim.field {
            Field::Param(i) => {
                let p = style.params[i];
                let raw = block.param(i);
                let stride = if p.key == "radius" {
                    0.015
                } else {
                    (raw.abs() * 0.12).max(p.step).min((p.max - p.min) * 0.05)
                };
                block.set_param(i, (raw + n * stride).clamp(p.min, p.max));
            }
            Field::Color(i) => {
                let color = block.color(i).map(|v| (v * (1. + 0.18 * n)).min(1.));
                block.set_color(i, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FaceInputs, OrbFace, Phase, STYLES};

    #[test]
    fn glyph_picker_every_trim_operates_on_an_awake_pose() {
        for style in STYLES {
            let trims = controls(style).unwrap_or_else(|| panic!("no trims for {}", style.id));
            assert_ne!(trims[0].label, trims[1].label);
            let input = FaceInputs {
                style,
                phase: Phase::Speaking,
                audio_enabled: true,
                output: 0.7,
                ..Default::default()
            };
            let original = OrbFace::new(&input, 0.)
                .step(&input, 0., [128.; 2])
                .uniforms;
            for i in 0..2 {
                let mut pair = [original; 2];
                for (block, offset) in pair.iter_mut().zip([-LIMIT, LIMIT]) {
                    let mut steps = [0; 2];
                    steps[i] = offset;
                    apply(style, steps, block);
                }
                assert_ne!(pair[0], pair[1], "{} {i}", style.id);
            }
        }
    }
}

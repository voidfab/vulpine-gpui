//! Aura and Aura mono, voice-ring's two aura types (`src/styles/aura.wgsl`, `aura_mono.wgsl`). They resolve by id and
//! name, Labs-only ports with their notice, and rest like every look (0 frames at idle, one still under Reduce Motion).
//! The numbers Aura's shader bakes are upstream's: the rings' hash draws and the skin's wave vectors, the skin being
//! `vulpine_gpui_motion::skin`'s. And the CPU twin of its ring geometry (the shader's formula: each ring's ellipse at a
//! ray's angle, pushed by the skin less the rings' shared mean and first harmonic, measured on twelve points a ring)
//! bends the ribbon without moving it: the centroid of all six rings stays on the centre, where the same rings without
//! the first harmonic taken out slide off it.

use vulpine_gpui_motion::skin;

use crate::thinking::geom::{hash_d, TAU};
use crate::{find, find_named, FaceInputs, OrbFace, OrbStyle, Phase, Provenance};

const LOOKS: [(&str, &str); 2] = [("aura", "Aura"), ("aura-mono", "Aura mono")];

fn look(id: &str) -> &'static OrbStyle {
    find(id).unwrap_or_else(|| panic!("{id} is not in the registry"))
}

#[test]
fn each_aura_resolves_and_rests() {
    const HZ: f64 = 60.0;
    for (id, name) in LOOKS {
        let style = look(id);
        assert!(std::ptr::eq(find_named(name).unwrap(), style), "{name}");
        assert!(style.labs, "{id} starts in Labs");
        assert_eq!(style.provenance, Provenance::Port("voice-ring"));
        let run = |phase: Phase, reduced: bool| {
            let inputs = FaceInputs {
                style,
                phase,
                reduced_motion: reduced,
                ..FaceInputs::default()
            };
            let mut face = OrbFace::new(&inputs, 0.0);
            let mut settled_at = None;
            for k in 0..=(6.0 * HZ) as usize {
                let settled = face.step(&inputs, k as f64 / HZ, [128.0, 128.0]).settled;
                match (settled, settled_at) {
                    (true, None) => settled_at = Some(k),
                    (false, _) => settled_at = None,
                    _ => {}
                }
            }
            settled_at
        };
        assert!(run(Phase::Idle, false).is_some(), "{id}: rests at idle");
        assert!(
            run(Phase::Speaking, false).is_none(),
            "{id}: moves while speaking"
        );
        for phase in [
            Phase::Idle,
            Phase::Listening,
            Phase::Thinking,
            Phase::Speaking,
        ] {
            assert!(
                run(phase, true).is_some(),
                "{id}: {phase:?} under Reduce Motion rests"
            );
        }
    }
}

/// The value of `const NAME: f32 = value;` or the three of `const NAME: vec3f = vec3f(a, b, c);` in Aura's shader.
fn shader_numbers(name: &str) -> Vec<f64> {
    let frag = look("aura").frag;
    let at = frag
        .find(&format!("const {name}: "))
        .unwrap_or_else(|| panic!("no const {name}"));
    let line = frag[at..].lines().next().unwrap();
    let value = line.split('=').nth(1).unwrap().trim().trim_end_matches(';');
    let inner = value
        .strip_prefix("vec3f(")
        .map_or(value, |v| v.trim_end_matches(')'));
    inner
        .split(',')
        .map(|n| n.trim().parse().unwrap())
        .collect()
}

#[test]
fn the_shaders_numbers_are_upstreams() {
    for k in 0..6 {
        let baked = shader_numbers(&format!("AU_H{k}"));
        let kf = f64::from(k);
        for (i, salt) in [2.1, 3.1, 7.7].into_iter().enumerate() {
            assert!(
                (baked[i] - hash_d(kf, salt)).abs() < 1e-6,
                "ring {k}'s hash {salt}: {} against upstream's {}",
                baked[i],
                hash_d(kf, salt)
            );
        }
    }
    let norm = |v: [f32; 3]| f64::from((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt());
    let sub =
        |a: [f32; 3], b: [f32; 3], s: f32| [a[0] + s * b[0], a[1] + s * b[1], a[2] + s * b[2]];
    for (name, k) in [
        ("AU_K1", norm(skin::LOBE_1)),
        ("AU_K2", norm(skin::LOBE_2)),
        ("AU_KD", norm(sub(skin::FINE_1, skin::FINE_2, -1.0))),
        ("AU_KS", norm(sub(skin::FINE_1, skin::FINE_2, 1.0))),
    ] {
        let baked = shader_numbers(name)[0];
        assert!(
            (baked - k).abs() < 1e-5,
            "{name}: {baked} against vulpine_gpui_motion::skin's {k}"
        );
    }
}

/// The veil ships on, and upstream's two voice answers are settings that ship off (Swell 0 where upstream's is 0.17,
/// Voice glow 0 where upstream's is 1). No preset names any of the three, so no state moves them, and the table still
/// fits the uniform block.
#[test]
fn auras_veil_ships_on_and_its_voice_swell_and_glow_ship_off() {
    let style = look("aura");
    let default = |key: &str| {
        let i = style
            .param_index(key)
            .unwrap_or_else(|| panic!("Aura declares {key}"));
        style.params[i].default
    };
    assert!(default("veil") > 0.0, "the veil ships on");
    assert_eq!(default("lift"), 0.0, "the voice does not brighten it");
    assert_eq!(default("zoom"), 0.0, "the voice does not swell it");
    for preset in style.presets {
        for (key, _) in preset.params {
            assert!(
                !["veil", "lift", "zoom"].contains(key),
                "{:?} moves {key}",
                preset.state
            );
        }
    }
    assert!(style.params.len() <= 40, "{} knobs", style.params.len());
}

/// One ring of the twin: its plane's normal and axes, and its size.
struct Ring {
    n: [f64; 3],
    u: [f64; 3],
    v: [f64; 3],
    size: f64,
}

fn ring(k: u32, t: f64, drive: f64) -> Ring {
    let kf = f64::from(k);
    let sgn = if k % 2 == 1 { 1.0 } else { -1.0 };
    let spin = 0.16 * (0.5 + hash_d(kf, 2.1)) * sgn;
    let lean = (0.91 * (0.2 + 0.8 * hash_d(kf, 3.1))
        + 0.03 * (t * 0.27 + kf * 1.3).sin()
        + 0.08 * (drive * 0.35 + kf * 1.7).sin())
    .max(0.02);
    let dir = hash_d(kf, 7.7) * TAU + t * 0.05 * sgn + drive * spin;
    let n = [lean.sin() * dir.cos(), lean.sin() * dir.sin(), lean.cos()];
    let ul = n[0].hypot(n[2]);
    let u = [n[2] / ul, 0.0, -n[0] / ul];
    let v = [n[1] * u[2], n[2] * u[0] - n[0] * u[2], -n[1] * u[0]];
    Ring {
        n,
        u,
        v,
        size: 1.0 + 0.02 * (kf - 2.5),
    }
}

/// The six rings' points in rest radii at a voice level, on the shader's twelve-point measure of the shared mean and
/// first harmonic, with (`remove` true) or without the harmonic taken out; `points` a ring.
#[allow(clippy::cast_possible_truncation)]
fn ribbon(t: f64, drive: f64, level: f64, remove: bool, points: u32) -> Vec<[f64; 2]> {
    let deform = 1.45;
    let f = skin::field(
        (0.02 + 0.2 * level * deform) as f32,
        (0.01 + 0.1 * level * deform) as f32,
        drive as f32,
        1.75,
    );
    let at = |r: &Ring, th: f64| {
        let (c, s) = (th.cos(), th.sin());
        [r.u[0] * c + r.v[0] * s, r.v[1] * s, r.u[2] * c + r.v[2] * s]
    };
    let rings: Vec<Ring> = (0..6).map(|k| ring(k, t, drive)).collect();
    let (mut sum, mut sx, mut sy, mut dx, mut dy) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for r in &rings {
        for j in 0..12 {
            let p = at(r, f64::from(j) * TAU / 12.0);
            let l = p[0].hypot(p[1]);
            let v = f64::from(f(p.map(|c| c as f32)));
            sum += v;
            sx += v * p[0] / l;
            sy += v * p[1] / l;
            dx += p[0] / l;
            dy += p[1] / l;
        }
    }
    let mean = sum / 72.0;
    let (c1, s1) = if remove {
        (2.0 * (sx - mean * dx) / 72.0, 2.0 * (sy - mean * dy) / 72.0)
    } else {
        (0.0, 0.0)
    };
    let mut out = Vec::new();
    for r in &rings {
        for i in 0..points {
            let p = at(r, f64::from(i) * TAU / f64::from(points));
            let l = p[0].hypot(p[1]);
            let push = f64::from(f(p.map(|c| c as f32))) - mean - c1 * p[0] / l - s1 * p[1] / l;
            let g = r.size * (1.0 + push);
            out.push([p[0] * g, p[1] * g]);
        }
    }
    out
}

fn centroid(points: &[[f64; 2]]) -> f64 {
    let n = points.len() as f64;
    let (x, y) = points
        .iter()
        .fold((0.0, 0.0), |(x, y), p| (x + p[0], y + p[1]));
    (x / n).hypot(y / n)
}

/// The ring's polar formula the shader draws by is the ring itself: at each point's own angle, the ellipse's radius
/// pushed by the skin is that point's distance from the centre.
#[test]
fn the_polar_ring_is_the_ring() {
    let r = ring(3, 1.3, 2.7);
    let toward = [r.n[0], r.n[1]];
    let tl = toward[0].hypot(toward[1]);
    for i in 0..140 {
        let th = f64::from(i) * TAU / 140.0;
        let p = [r.u[0] * th.cos() + r.v[0] * th.sin(), r.v[1] * th.sin()];
        let l = p[0].hypot(p[1]);
        let d = [p[0] / l, p[1] / l];
        let along = (d[0] * toward[0] + d[1] * toward[1]) / tl / r.n[2];
        let across = (d[0] * toward[1] - d[1] * toward[0]) / tl;
        let e = 1.0 / (along * along + across * across).sqrt();
        assert!(
            (e - l).abs() < 1e-9,
            "point {i}: the ellipse gives {e}, the ring {l}"
        );
    }
}

/// The pure case: the first harmonic taken out across all six rings keeps the ribbon on the centre. At upstream's 200
/// px design (rest radius 56 px) the centroid stays within 0.5 px through a full voice; without the harmonic taken out
/// the same ribbon slides several pixels.
#[test]
fn the_ribbon_bends_without_sliding() {
    let rest_px = 0.56 * 100.0;
    let mut worst = 0.0f64;
    let mut control = 0.0f64;
    for t in [0.0, 1.3, 5.0, 7.0, 13.0] {
        for drive in [0.0, 2.7, 9.0, 14.0, 30.0] {
            worst = worst.max(centroid(&ribbon(t, drive, 1.0, true, 140)) * rest_px);
            control = control.max(centroid(&ribbon(t, drive, 1.0, false, 140)) * rest_px);
        }
    }
    assert!(
        worst < 0.5,
        "the ribbon slides {worst:.3} px off the centre"
    );
    assert!(
        control > 2.0,
        "without the harmonic taken out it stays put ({control:.3} px): the test sees nothing"
    );
}

#[cfg(feature = "wgpu")]
mod on_the_gpu {
    use super::*;
    use crate::alive_tests::gpu;
    use crate::render::{picture_float, StyleRenderer, FLOAT_FORMAT};

    /// The review's first finding: at an odd size the centre pixel's uv is exactly 0, where Aura's ray had no direction
    /// (inverseSqrt(0) times 0, a NaN an 8-bit target hides as black). Drawn into half floats, every pixel of both
    /// looks is finite in every state.
    #[test]
    fn every_aura_pixel_is_finite_at_an_odd_size() {
        const SIDE: u32 = 129;
        let gpu = gpu();
        let mut bad = Vec::new();
        for (id, _) in LOOKS {
            let style = look(id);
            let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, style);
            for phase in [
                Phase::Idle,
                Phase::Listening,
                Phase::Thinking,
                Phase::Speaking,
            ] {
                let inputs = FaceInputs {
                    style,
                    phase,
                    input: 0.5,
                    output: 0.5,
                    ..FaceInputs::default()
                };
                let mut face = OrbFace::new(&inputs, 0.0);
                let mut u = face.step(&inputs, 0.0, [SIDE as f32; 2]).uniforms;
                for k in 1..=60 {
                    u = face
                        .step(&inputs, f64::from(k) / 60.0, [SIDE as f32; 2])
                        .uniforms;
                }
                let px = picture_float(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE));
                let n = px.iter().filter(|v| !v.is_finite()).count();
                if n > 0 {
                    bad.push(format!("{id} {phase:?}: {n} channels not finite"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }

    /// The same finding at its source, where Metal's clamps can hide it from the finished picture: Aura's own
    /// `au_radius` asked along the centre pixel's ray (no direction: `uv / max(rho, 1e-5)` is 0 there), written raw
    /// into half floats by a probe that wears Aura's text. The centre pixel's radius is a finite one.
    #[test]
    fn the_ring_radius_is_finite_along_the_centre_pixels_ray() {
        const SIDE: u32 = 129;
        let aura = look("aura");
        let probe = "fn orb(fc: vec2f) -> vec4f {\n    let uv = orb_uv(fc);\n    let skin = au_skin(0.1, 0.05, 1.0, 1.75);\n    let ring = au_ring(0u, 1.0, 1.0, 0.91, 0.02);\n    let r = au_radius(ring, uv / max(length(uv), 1e-5), skin, vec3f(0.0));\n    return vec4f(r, r, r, 1.0);\n}\n";
        let frag = format!(
            "{}\n{probe}",
            aura.frag
                .replace("fn orb(fc: vec2f)", "fn aura_orb(fc: vec2f)")
        );
        let style: &'static crate::OrbStyle = Box::leak(Box::new(crate::OrbStyle {
            id: "aura-radius-probe",
            frag: Box::leak(frag.into_boxed_str()),
            ..*aura
        }));
        let gpu = gpu();
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, style);
        let mut u = crate::Uniforms::default();
        u.set_resolution([SIDE as f32; 2]);
        let px = picture_float(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE));
        let centre = ((SIDE / 2) * SIDE + SIDE / 2) as usize * 4;
        let r = px[centre];
        assert!(
            r.is_finite() && r > 0.5,
            "the centre pixel's ring radius is {r}"
        );
    }
}

/// The face never moves an Aura's own knobs. The voice follower once pinned a key named `soft` (its slow level) and
/// Aura's blur is `soft`, so at idle and thinking the blur fell to a sub-pixel and an M3 drew a white disc
/// inside the rings (the GPU side is `aura_gpu_tests`). Every knob no preset names, that is not a clock and not one of
/// the face's signals (the state weights, the onset, the mic off, wide colour, the voice's `voice_*` shape), stays at
/// its default through every state, the voice loud and a band tap playing.
#[test]
fn the_face_never_moves_an_auras_own_knobs() {
    const SIGNALS: [&str; 6] = ["listen", "think", "talk", "kick", "mute", "wide"];
    for (id, _) in LOOKS {
        let style = look(id);
        let named: Vec<&str> = style
            .presets
            .iter()
            .flat_map(|p| p.params.iter().map(|(k, _)| *k))
            .collect();
        let own: Vec<(usize, &crate::ParamDef)> = style
            .params
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                !p.integrate
                    && !named.contains(&p.key)
                    && !SIGNALS.contains(&p.key)
                    && !p.key.starts_with("voice_")
            })
            .collect();
        assert!(own.len() > 10, "{id}: {} own knobs", own.len());
        let mut inputs = FaceInputs {
            style,
            bands: Some([0.7; crate::bands::BANDS]),
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&inputs, 0.0);
        let mut k = 0u32;
        for phase in [
            Phase::Idle,
            Phase::Listening,
            Phase::Thinking,
            Phase::Speaking,
            Phase::Idle,
        ] {
            for _ in 0..90 {
                k += 1;
                let t = f64::from(k) / 60.0;
                let voice = 0.5 + 0.5 * (t * 9.0).sin();
                (inputs.phase, inputs.input, inputs.output) = (phase, voice, voice);
                let u = face.step(&inputs, t, [256.0, 256.0]).uniforms;
                for (i, p) in &own {
                    assert_eq!(
                        u.param(*i),
                        p.default,
                        "{id} {phase:?} at {t:.2} s: the face moved its own {}",
                        p.key
                    );
                }
            }
        }
    }
}

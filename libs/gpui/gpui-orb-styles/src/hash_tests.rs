//! One integer hash on the CPU, in the prelude every GPU and the browser compile, and in no style a float hash of its
//! own. Pinned values hold the CPU twin (`crate::hash`); vulpine-gpui-motion's noise.wgsl (the prelude's hash, put
//! after it in every style) is held to the twin's constants; and on the GPU (`wgpu` feature) the prelude's hash is read
//! back and compared with the twin bit for bit, so a picture drawn on one Mac is the picture on any other.

use crate::hash::{
    hash, hash1, hash22, hash3, noise, pcg, unit, word, PCG_INC, PCG_MUL, PCG_OUT, SNAP,
};
use crate::{PRELUDE, STYLES};
use vulpine_gpui_motion::wgsl::{EASE, NOISE};

/// The twin's values for fixed inputs, as bits (computed once from the definition and pinned: a change to the hash,
/// its snap or its combine moves every orb picture, and is a decision, not a refactor).
#[test]
fn the_cpu_hash_gives_its_pinned_values_exactly() {
    assert_eq!(
        [pcg(0), pcg(1), pcg(0xdead_beef)],
        [0x07bb_2fe2, 0xa8be_ea3c, 0x6729_9972]
    );
    let h2 = [
        ([0.0, 0.0], 0x3e42_f80c),
        ([1.0, 0.0], 0x3f5b_9c62),
        ([0.0, 1.0], 0x3e20_94a8),
        ([0.5, -3.25], 0x3f05_a1b8),
        ([100_000.0, 7.0], 0x3f27_18aa),
        ([-0.3, 12.9], 0x3f69_ad26),
    ];
    for (p, bits) in h2 {
        assert_eq!(hash(p).to_bits(), bits, "hash({p:?})");
    }
    for (x, bits) in [(0.0, 0x3cf7_65e0), (3.7, 0x3d9a_ba28), (-41.5, 0x3ea9_b7c4)] {
        assert_eq!(hash1(x).to_bits(), bits, "hash1({x})");
    }
    assert_eq!(hash3([0.0, 0.0, 0.0]).to_bits(), 0x3eff_bb68);
    assert_eq!(hash3([1.5, -2.0, 3.25]).to_bits(), 0x3f2b_38cf);
    assert_eq!(
        hash22([4.0, 9.0]).map(f32::to_bits),
        [0x3f64_f181, 0x3f41_73c7]
    );
    assert_eq!(
        hash22([-7.5, 0.25]).map(f32::to_bits),
        [0x3e28_d1a4, 0x3f30_429b]
    );
    for (p, bits) in [
        ([0.3, 0.7], 0x3e88_f52a),
        ([12.5, -4.25], 0x3ea7_47d2),
        ([1000.125, 3.0], 0x3f13_9a70),
    ] {
        assert_eq!(noise(p).to_bits(), bits, "noise({p:?})");
    }
}

/// The snap: a coordinate within 1/8192 of a lattice point of 1/4096 reads that point, signed zeros read alike, and
/// the hash's unit is the top 24 bits, exactly.
#[test]
fn a_coordinate_is_snapped_before_its_bits_are_hashed() {
    assert_eq!(word(1.0), 4096.0_f32.to_bits());
    assert_eq!(word(-0.0), word(0.0));
    assert_eq!(word(0.000_01), 0);
    assert_eq!(word(-0.000_2), (-1.0_f32).to_bits());
    assert_eq!(word(7.3), word(7.3 + 1.0e-5));
    assert_eq!(unit(u32::MAX), 16_777_215.0 / 16_777_216.0);
    assert_eq!(unit(0x0000_00ff), 0.0);
}

/// The value noise is white across cells at every argument a style reaches (the sin hash correlated from about 4e5
/// on the M2 Max and died by 4e7): mean, variance and the lag-one correlation of neighbouring cells.
#[test]
fn the_cpu_hash_is_white_noise_at_any_argument() {
    for base in [0.0_f32, 1.0e3, 1.0e5, 1.0e6, 1.0e7] {
        let side = 96;
        let at = |x: u32, y: u32| f64::from(hash([base + x as f32, base + y as f32]));
        let all: Vec<f64> = (0..side)
            .flat_map(|y| (0..side).map(move |x| (x, y)))
            .map(|(x, y)| at(x, y))
            .collect();
        let mean = all.iter().sum::<f64>() / all.len() as f64;
        let var = all.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / all.len() as f64;
        let corr = |dx: u32, dy: u32| {
            let mut s = 0.0;
            let mut n = 0usize;
            for y in 0..side - dy {
                for x in 0..side - dx {
                    s += (at(x, y) - mean) * (at(x + dx, y + dy) - mean);
                    n += 1;
                }
            }
            s / n as f64 / var
        };
        let (cx, cy) = (corr(1, 0), corr(0, 1));
        assert!(
            (0.47..0.53).contains(&mean)
                && (0.077..0.09).contains(&var)
                && cx.abs() < 0.05
                && cy.abs() < 0.05,
            "base {base}: mean {mean:.4}, variance {var:.4}, neighbours {cx:.4} / {cy:.4}"
        );
    }
}

/// The shared hash's WGSL (vulpine-gpui-motion's noise.wgsl) is the twin's definition, constant for constant and line for line,
/// and every style is assembled with it after the prelude.
#[test]
fn the_prelude_hash_is_the_cpu_hash_text_for_text() {
    let pcg_text = format!(
        "fn pcg(v: u32) -> u32 {{\n    let s = v * {PCG_MUL}u + {PCG_INC}u;\n    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * {PCG_OUT}u;\n    return (w >> 22u) ^ w;\n}}\n"
    );
    let lines = [
        pcg_text,
        format!("fn hash_word(x: f32) -> u32 {{\n    return bitcast<u32>(floor(x * {SNAP:.1} + 0.5));\n}}\n"),
        "fn hash_unit(h: u32) -> f32 {\n    return f32(h >> 8u) * (1.0 / 16777216.0);\n}\n".into(),
        "fn hash_u2(p: vec2f) -> u32 {\n    return pcg(hash_word(p.x) + pcg(hash_word(p.y)));\n}\n".into(),
        "fn hash(p: vec2f) -> f32 {\n    return hash_unit(hash_u2(p));\n}\n".into(),
        "fn hash1(x: f32) -> f32 {\n    return hash_unit(pcg(hash_word(x)));\n}\n".into(),
        "fn hash3(p: vec3f) -> f32 {\n    return hash_unit(pcg(hash_word(p.x) + pcg(hash_word(p.y) + pcg(hash_word(p.z)))));\n}\n".into(),
        "fn hash22(p: vec2f) -> vec2f {\n    let h = hash_u2(p);\n    return vec2f(hash_unit(h), hash_unit(pcg(h)));\n}\n".into(),
    ];
    for line in &lines {
        assert!(
            NOISE.contains(line.as_str()),
            "vulpine-gpui-motion's noise.wgsl no longer has:\n{line}"
        );
        assert!(
            !PRELUDE.contains(line.as_str()),
            "a second copy in the prelude:\n{line}"
        );
    }
    // Every style's assembled shader, the one the native renderer, the stills and the browser module (web.rs) compile.
    for style in STYLES {
        let wgsl = style.wgsl();
        assert!(wgsl.starts_with(PRELUDE), "{}", style.id);
        assert!(wgsl.contains(NOISE) && wgsl.contains(EASE), "{}", style.id);
    }
}

/// No shader the crate ships carries a float hash: no `sin`-based hash in the prelude or any style, and every hash a
/// style names is a call into the prelude's (no `sin`, `cos` or `fract` in its body).
#[test]
fn no_shader_carries_a_float_hash() {
    let shaders = [("prelude", PRELUDE), ("noise", NOISE), ("ease", EASE)]
        .into_iter()
        .chain(STYLES.iter().map(|s| (s.id, s.frag)))
        .chain(std::iter::once(("shutter", crate::shutter::SHUTTER_WGSL)));
    let mut wrong = Vec::new();
    for (id, src) in shaders {
        for needle in ["43758", "fract(sin(", "12.9898"] {
            if src.contains(needle) {
                wrong.push(format!("{id}: {needle}"));
            }
        }
        let mut rest = src;
        while let Some(at) = rest.find("\nfn ") {
            rest = &rest[at + 4..];
            let name = &rest[..rest.find('(').unwrap_or(0)];
            let body = &rest[..rest.find("\n}").unwrap_or(rest.len())];
            let float_hash = ["sin(", "cos(", "fract("]
                .iter()
                .any(|op| body.contains(op));
            if name.contains("hash") && float_hash {
                wrong.push(format!("{id}: fn {name} hashes in floats"));
            }
        }
    }
    assert!(wrong.is_empty(), "float hashes remain: {wrong:#?}");
}

#[cfg(feature = "wgpu")]
mod on_the_gpu {
    use super::*;
    // Only the GPU readback reads the raw word; imported here so the default build has no unused import.
    use crate::alive_tests::gpu;
    use crate::hash::hash_u2;
    use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
    use crate::{OrbStyle, ParamDef, Uniforms};

    /// The prelude's hash of each pixel's point, `(cell + base) * scale + off`, as bytes: `which` 0 the 2D hash's
    /// whole word, 1 the 3D hash's 24 bits, 2 the value noise at an eighth of the cell.
    static PROBE: OrbStyle = OrbStyle {
        id: "hash-twin-probe",
        label: "hash twin probe",
        name: "Hash twin probe",
        note: "the prelude's hash, as bytes",
        provenance: crate::Provenance::Vulpine,
        labs: true,
        frag: "fn orb(fc: vec2f) -> vec4f {
    let p = (floor(fc) + vec2f(P_base())) * P_scale() + vec2f(P_off());
    if P_which() > 1.5 {
        return vec4f(vec3f(noise(p * 0.125)), 1.0);
    }
    var h = hash_u2(p);
    if P_which() > 0.5 {
        h = (u32(hash3(vec3f(p.x, p.y, p.x - p.y)) * 16777216.0) << 8u) | 255u;
    }
    return vec4f(f32(h >> 24u), f32((h >> 16u) & 255u), f32((h >> 8u) & 255u), f32(h & 255u)) / 255.0;
}
",
        params: &[
            ParamDef::new("base", "Base", -1.0e9, 1.0e9, 1.0, 0.0),
            ParamDef::new("scale", "Scale", -4.0, 4.0, 0.25, 1.0),
            ParamDef::new("off", "Offset", -1.0e3, 1.0e3, 1.0, 0.0),
            ParamDef::new("which", "Which", 0.0, 2.0, 1.0, 0.0),
        ],
        colors: &[],
        presets: &[],
    };

    /// The GPU's hash is the CPU's, bit for bit, at the arguments the styles reach (lattice cells out to 1e7, quarter
    /// steps, negatives): an integer hash is the same function on every Mac, which the sin hash was not (the M2 Max and
    /// the M4 differed at every argument). The noise, whose smoothstep and mix are float, is held to a level.
    #[test]
    fn the_gpu_hash_is_the_cpu_hash_bit_for_bit() {
        const SIDE: u32 = 64;
        let gpu = gpu();
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, &PROBE);
        let mut wrong = Vec::new();
        let cases: [(f32, f32, f32, f32); 7] = [
            (0.0, 1.0, 0.0, 0.0),
            (1.0e5, 1.0, 0.0, 0.0),
            (1.0e7, 1.0, 0.0, 0.0),
            (0.0, 0.25, -37.0, 0.0),
            (-500.0, -0.25, 5.0, 0.0),
            (100.0, 0.5, -3.0, 1.0),
            (0.0, 1.0, -20.0, 2.0),
        ];
        for (base, scale, off, which) in cases {
            let mut u = Uniforms::default();
            u.set_resolution([SIDE as f32; 2]);
            for (i, v) in [base, scale, off, which].into_iter().enumerate() {
                u.set_param(i, v);
            }
            let rgba = picture(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE));
            let (mut compared, mut differ, mut worst) = (0usize, 0usize, 0i32);
            for row in 0..SIDE {
                for x in 0..SIDE {
                    // fc is GLSL's gl_FragCoord: pixel centres, origin at the bottom left; only the clip's inside.
                    let (cx, cy) = (x, SIDE - 1 - row);
                    let half = f64::from(SIDE) / 2.0;
                    let r = (f64::from(cx) + 0.5 - half).hypot(f64::from(cy) + 0.5 - half) / half;
                    if r > 1.0 - 4.0 / f64::from(SIDE) {
                        continue;
                    }
                    let p = [
                        (cx as f32 + base) * scale + off,
                        (cy as f32 + base) * scale + off,
                    ];
                    let want: [u8; 4] = match which as u32 {
                        0 => hash_u2(p).to_be_bytes(),
                        1 => (((hash3([p[0], p[1], p[0] - p[1]]) * 16_777_216.0) as u32) << 8
                            | 255)
                            .to_be_bytes(),
                        _ => {
                            let v = (noise([p[0] * 0.125, p[1] * 0.125]) * 255.0).round() as u8;
                            [v, v, v, 255]
                        }
                    };
                    let o = ((row * SIDE + x) * 4) as usize;
                    let got = &rgba[o..o + 4];
                    compared += 1;
                    if got != want {
                        differ += 1;
                        let d = got
                            .iter()
                            .zip(want)
                            .map(|(g, w)| (i32::from(*g) - i32::from(w)).abs())
                            .max()
                            .unwrap_or(0);
                        worst = worst.max(d);
                    }
                }
            }
            eprintln!(
                "hash twin base {base} scale {scale} off {off} which {which}: {compared} px, {differ} differ (worst {worst})"
            );
            let held = if which > 1.5 {
                worst <= 1 && differ * 100 <= compared
            } else {
                differ == 0
            };
            if !held || compared < 2_000 {
                wrong.push(format!(
                    "base {base} scale {scale} off {off} which {which}: {differ} of {compared} px differ (worst {worst})"
                ));
            }
        }
        assert!(
            wrong.is_empty(),
            "the GPU's hash is not the CPU's: {wrong:#?}"
        );
    }
}

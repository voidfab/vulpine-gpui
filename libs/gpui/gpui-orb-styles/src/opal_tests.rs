//! Opal, the Aura's spectrum and light painter as a palette of its own. Each ramp passes through its stops; today's
//! ramp is upstream's spectrum; the vulpine orange is #ff5a00 on an 8-bit surface and its Display P3 twin on a wide
//! one, and the wide spectrum keeps it; the WGSL's numbers are the Rust's; and (wgpu) the GPU's spectrum is the CPU
//! twin's, so a layer that draws Opal on the CPU and one on the GPU agree.

use super::*;

fn close(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

#[test]
fn every_ramp_passes_through_its_stops() {
    for (kind, wide) in [(0, false), (1, false), (2, false), (1, true), (2, true)] {
        let ramp = Ramp::of(kind, wide);
        for (at, color) in &ramp.stops {
            let got = spectrum(&ramp, *at, 0.0, 1.0, wide);
            assert!(
                close(got, *color, 2e-3),
                "ramp {kind} wide {wide} at {at}: {got:?} against {color:?}"
            );
        }
    }
}

#[test]
fn todays_ramp_is_upstreams_spectrum_and_the_others_carry_the_vulpine_orange() {
    let today = Ramp::today();
    assert_eq!(today.stops.len(), 8);
    assert_eq!(today.stops[0], (0.0, crate::hex_rgb(GOLD).unwrap()));
    let warm = Ramp::warm(false);
    assert_eq!(warm.stops.len(), 9);
    assert_eq!(
        warm.stops[1].0, 0.06,
        "the orange sits between the gold and the coral"
    );
    let crown = Ramp::crown(false);
    assert_eq!(crown.stops.len(), 8);
    assert_eq!(crown.stops[0], (0.0, crate::hex_rgb(ACCENT_SRGB).unwrap()));
    assert_eq!(Ramp::DEFAULT, 1, "the warm ramp ships (the recommendation)");
    let aura = crate::find("aura").unwrap();
    let ramp = aura.params.iter().find(|p| p.key == "ramp").unwrap();
    assert_eq!(
        ramp.default,
        f32::from(Ramp::DEFAULT),
        "Aura wears Opal's default"
    );
}

#[test]
fn the_vulpine_orange_is_its_p3_twin_on_a_wide_surface_and_ff5a00_elsewhere() {
    let narrow = accent(false);
    assert_eq!(
        narrow.map(|c| (c * 255.0).round() as u8),
        [0xff, 0x5a, 0x00]
    );
    let wide = accent(true);
    assert!(wide[0] > 1.05 && wide[2] < -0.1, "past sRGB: {wide:?}");
    assert!(close(wide, [1.0813, 0.3431, -0.1707], 2e-3), "{wide:?}");
    // the wide spectrum keeps the P3 orange at the crown; the narrow one clips nothing it does not have to
    let got = spectrum(&Ramp::crown(true), 0.0, 0.0, 1.0, true);
    assert!(close(got, wide, 3e-3), "{got:?}");
    let clipped = spectrum(&Ramp::crown(true), 0.0, 0.0, 1.0, false);
    assert!(
        clipped.iter().all(|c| (0.0..=1.0).contains(c)),
        "{clipped:?}"
    );
}

#[test]
fn the_glow_falls_off_from_the_line() {
    let at = |d: f32| glow(d, 0.7, 0.02, 0.03, 0.04, 0.27, 0.81);
    assert!(at(0.0) > at(0.05) && at(0.05) > at(0.2) && at(0.2) > at(0.5));
    assert!(at(0.5) < 1e-3, "nothing past the halo: {}", at(0.5));
}

#[test]
fn the_wgsl_carries_the_rusts_stops_and_fringes() {
    let three = |c: [f32; 3]| format!("vec3f({:.6}, {:.6}, {:.6})", c[0], c[1], c[2]);
    assert!(WGSL.contains(&format!(
        "const OPAL_GOLD: vec3f = {};",
        three(crate::hex_rgb(GOLD).unwrap())
    )));
    assert!(WGSL.contains(&format!(
        "const OPAL_VULPINE: vec3f = {};",
        three(crate::hex_rgb(ACCENT_SRGB).unwrap())
    )));
    for (at, _) in TAIL {
        assert!(WGSL.contains(&format!("{at}")), "{at}");
    }
    let fringe = |c: [u8; 3]| three(c.map(|v| f32::from(v) / 255.0));
    assert!(WGSL.contains(&fringe(FRINGE_OUT)) && WGSL.contains(&fringe(FRINGE_IN)));
    // Aura draws on Opal: its fragment is Opal's text, then its own
    let aura = crate::find("aura").unwrap();
    assert!(aura.frag.starts_with(WGSL));
}

/// The review's second finding: `OrbFace::set_wide_gamut` on pins `wide` 1 and the vulpine stop to its Display P3 twin;
/// off pins `wide` 0 and lets the stop go back to #ff5a00 exactly.
#[test]
fn set_wide_gamut_pins_the_p3_orange_and_unpins_it() {
    let style = crate::find("aura").unwrap();
    let inputs = crate::FaceInputs {
        style,
        ..crate::FaceInputs::default()
    };
    let mut face = crate::OrbFace::new(&inputs, 0.0);
    let wide_at = style.param_index(WIDE).unwrap();
    let orange_at = style.color_index(ACCENT).unwrap();
    let srgb = hex(ACCENT_SRGB);
    let u = face.step(&inputs, 0.0, [128.0; 2]).uniforms;
    assert_eq!((u.param(wide_at), u.color(orange_at)), (0.0, srgb));
    face.set_wide_gamut(true);
    let u = face.step(&inputs, 1.0 / 60.0, [128.0; 2]).uniforms;
    assert_eq!(u.param(wide_at), 1.0);
    assert!(
        close(u.color(orange_at), [1.0813, 0.3431, -0.1707], 2e-3),
        "{:?}",
        u.color(orange_at)
    );
    face.set_wide_gamut(false);
    let u = face.step(&inputs, 2.0 / 60.0, [128.0; 2]).uniforms;
    assert_eq!((u.param(wide_at), u.color(orange_at)), (0.0, srgb));
}

#[cfg(feature = "wgpu")]
mod on_the_gpu {
    use super::*;
    use crate::alive_tests::gpu;
    use crate::render::{picture, picture_float, StyleRenderer, FLOAT_FORMAT, PICTURE_FORMAT};
    use crate::{OrbStyle, ParamDef, Provenance, Uniforms};

    /// A strip of Opal's spectrum, left to right round the ring, drawn by the GPU: the ramp `kind`, `wide`, the grade
    /// (`hue`, `chroma`) and the vulpine stop (`vr`, `vg`, `vb`, what a host pins) are its params.
    fn strip_style() -> &'static OrbStyle {
        let frag = format!(
            "{WGSL}\nfn orb(fc: vec2f) -> vec4f {{\n    let at = (fc.x - 0.5) / (u.res.x - 1.0);\n    let ramp = opal_ramp(i32(round(P_kind())), vec3f(P_vr(), P_vg(), P_vb()));\n    let c = opal_spectrum(ramp, at, P_hue(), P_chroma(), P_wide());\n    return vec4f(c, 1.0);\n}}\n"
        );
        let params: Vec<ParamDef> = ["kind", "wide", "hue", "chroma", "vr", "vg", "vb"]
            .into_iter()
            .map(|k| ParamDef::new(k, k, -360.0, 360.0, 0.01, 0.0))
            .collect();
        Box::leak(Box::new(OrbStyle {
            id: "opal-strip",
            label: "Opal strip",
            name: "Opal strip",
            note: "",
            provenance: Provenance::Vulpine,
            labs: true,
            frag: Box::leak(frag.into_boxed_str()),
            params: params.leak(),
            colors: &[],
            presets: &[],
        }))
    }

    fn block(w: u32, h: u32, kind: u8, wide: bool, hue: f32, chroma: f32) -> Uniforms {
        let mut u = Uniforms::default();
        u.set_resolution([w as f32, h as f32]);
        let v = accent(wide);
        for (i, value) in [
            f32::from(kind),
            f32::from(u8::from(wide)),
            hue,
            chroma,
            v[0],
            v[1],
            v[2],
        ]
        .into_iter()
        .enumerate()
        {
            u.set_param(i, value);
        }
        u
    }

    /// The GPU's spectrum is the CPU twin's within two levels, along the clip circle's middle row, at two grades.
    #[test]
    fn the_gpus_spectrum_is_the_cpu_twins() {
        let gpu = gpu();
        let style = strip_style();
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let (w, h) = (256u32, 256u32);
        for kind in 0..=2u8 {
            for (hue, chroma) in [(0.0, 1.0), (40.0, 1.3)] {
                let u = block(w, h, kind, false, hue, chroma);
                let rgba = picture(&gpu.device, &gpu.queue, &renderer, &u, (w, h));
                let ramp = Ramp::of(kind, false);
                let row = (h / 2) as usize;
                let mut worst = 0u8;
                // the prelude clips to the inscribed circle: the middle row's inner 90 %
                for x in (w as usize / 20)..(w as usize * 19 / 20) {
                    let at = x as f32 / (w - 1) as f32;
                    let want =
                        spectrum(&ramp, at, hue, chroma, false).map(|c| (c * 255.0).round() as i32);
                    let px = &rgba[(row * w as usize + x) * 4..][..3];
                    for c in 0..3 {
                        worst = worst.max((i32::from(px[c]) - want[c]).unsigned_abs() as u8);
                    }
                }
                assert!(
                    worst <= 2,
                    "ramp {kind} hue {hue} chroma {chroma}: the GPU's spectrum is {worst} levels off the CPU's"
                );
            }
        }
    }

    /// The review's second finding: the wide branch (the WGSL's Display P3 clip and extended sRGB) is the CPU twin's,
    /// drawn into half floats as a wide-gamut surface holds it, the P3 orange past 1 at the crown.
    #[test]
    fn the_gpus_wide_spectrum_is_the_cpu_twins() {
        let gpu = gpu();
        let style = strip_style();
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, style);
        let (w, h) = (256u32, 256u32);
        for kind in 0..=2u8 {
            for (hue, chroma) in [(0.0, 1.0), (40.0, 1.3)] {
                let u = block(w, h, kind, true, hue, chroma);
                let px = picture_float(&gpu.device, &gpu.queue, &renderer, &u, (w, h));
                let ramp = Ramp::of(kind, true);
                let row = (h / 2) as usize;
                let mut worst = 0.0f32;
                let mut reach = 0.0f32;
                for x in (w as usize / 20)..(w as usize * 19 / 20) {
                    let at = x as f32 / (w - 1) as f32;
                    let want = spectrum(&ramp, at, hue, chroma, true);
                    let got = &px[(row * w as usize + x) * 4..][..3];
                    for c in 0..3 {
                        worst = worst.max((got[c] - want[c]).abs());
                        reach = reach.max(got[c]);
                    }
                }
                assert!(
                    worst <= 4e-3,
                    "ramp {kind} hue {hue} chroma {chroma}: the GPU's wide spectrum is {worst} off the CPU's"
                );
                if kind >= 1 && hue == 0.0 {
                    assert!(
                        reach > 1.02,
                        "the P3 orange reaches past sRGB on the GPU: {reach}"
                    );
                }
            }
        }
    }
}

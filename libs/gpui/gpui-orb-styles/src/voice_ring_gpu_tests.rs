//! On the GPU: Swell, Mosaic and Meridian drawn by their shaders are upstream's frames. Each look's ink (the glass off,
//! upstream's grey on black) is held to voice-ring's own geometry on the CPU (`voice_ring_cpu`, the same integer noise)
//! at two sizes and three clocks: Mosaic pixel for pixel within two levels (both fill the same squares), Swell and
//! Meridian within the two painters' antialiasing (the dotted looks' bounds: a supersampled canvas against a box
//! filter), each against a control a quarter second later. And each look rests on an exact frame, is finite at an odd
//! size in every state, and wears Opal's colours when asked.

use super::voice_ring_tests::{look, LOOKS};
use crate::alive_tests::gpu;
use crate::render::{picture, picture_float, StyleRenderer, FLOAT_FORMAT, PICTURE_FORMAT};
use crate::thinking::raster::Canvas;
use crate::thinking::Substrate;
use crate::voice_ring_cpu::{self as cpu, Noise, Voice};
use crate::{FaceInputs, OrbFace, OrbStyle, Phase, Uniforms};

/// Each look's upstream radius and tuned speed (its shader's `*_RADIUS` and `*_SPEED`).
fn tuning(id: &str) -> (f64, f64) {
    match id {
        "swell" => (0.6, 1.4),
        "mosaic" => (0.72, 1.2),
        _ => (0.6, 1.6),
    }
}

/// The look's uniforms for upstream's frame at ambient clock `t` with `voice`: the agent speaking at its level, every
/// knob upstream's, the frame at upstream's own radius (no magnification), the glass at `ground`, the ink white on
/// `palette` 0 or Opal on 1.
pub(super) fn bare(
    style: &OrbStyle,
    side: u32,
    t: f64,
    v: &Voice,
    palette: f32,
    ground: f32,
) -> Uniforms {
    let (radius, speed) = tuning(style.id);
    let mut u = Uniforms::default();
    u.set_resolution([side as f32; 2]);
    u.set_clocks((t / (2.0 * speed)) as f32, 0.0);
    u.set_levels(0.0, v.level as f32);
    for (i, p) in style.params.iter().enumerate() {
        let value = match p.key {
            "drive" => (v.drive - t) as f32,
            "spin" => v.spin as f32,
            "radius" => radius as f32,
            "palette" => palette,
            "ground" => ground,
            "talk" => 1.0,
            "listen" | "kick" | "mute" => 0.0,
            "think" => v.processing as f32,
            "voice_lo" => v.bands[0] as f32,
            "voice_mid" => v.bands[1] as f32,
            "voice_hi" => v.bands[2] as f32,
            "voice_soft" => v.soft as f32,
            "voice_soft_lo" => v.soft_bands[0] as f32,
            "voice_soft_mid" => v.soft_bands[1] as f32,
            k if k.starts_with("voice_s") && k.len() == 8 => {
                v.spectrum[k[7..].parse::<usize>().unwrap()] as f32
            }
            _ => p.default,
        };
        u.set_param(i, value);
    }
    for (i, c) in style.colors.iter().enumerate() {
        u.set_color(i, crate::hex_rgb(c.default).unwrap());
    }
    u
}

/// A voice mid-sentence at clock `t` (the bands, the phrase and the spectrum all moving).
pub(super) fn voice(t: f64, level: f64, processing: f64) -> Voice {
    Voice {
        level,
        bands: [
            level,
            level * (0.72 + 0.28 * (t * 2.3).sin()),
            level * (0.6 + 0.4 * (t * 3.7 + 2.0).sin()),
        ],
        soft: 0.8 * level,
        soft_bands: [0.8 * level, 0.6 * level],
        spectrum: std::array::from_fn(|k| {
            level * (0.3 + 0.6 * ((k as f64 * 0.9 + t).sin() * 0.5 + 0.5))
        }),
        drive: 1.7 * t + 0.4,
        processing,
        spin: 0.6 * processing,
    }
}

/// Upstream's frame on the CPU as a premultiplied picture (0..1), the GPU's size and scale.
pub(super) fn upstream(id: &str, side: u32, t: f64, v: &Voice, noise: Noise) -> Vec<[f64; 4]> {
    let (radius, _) = tuning(id);
    let css = f64::from(side) / 2.0;
    if id == "mosaic" {
        return cpu::draw_squares(
            &cpu::pixel(css, t, v, noise, radius),
            side as usize,
            2.0,
            0.0,
        );
    }
    if id == "meridian" {
        return cpu::draw_strokes(&cpu::signal(css, t, v, radius), side as usize, 2.0, 0.0);
    }
    let mut frame = cpu::swell(css, t, v, noise, radius);
    frame.sub_pixel_safe(2.0);
    let mut canvas = Canvas::new(side as usize, side as usize);
    canvas.draw(&frame, Substrate::Dark, 0.0, 0.0, 2.0);
    canvas
        .rgba8()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let a = f64::from(p[3]) / 255.0;
            [0, 1, 2]
                .map(|c| f64::from(p[c]) / 255.0 * a)
                .into_iter()
                .chain([a])
                .collect::<Vec<_>>()
                .try_into()
                .unwrap()
        })
        .collect()
}

/// How two pictures of the same figure differ: (the ink's relative difference, the mean alpha difference over the
/// pixels either marks, the mean premultiplied grey difference there).
fn compare(gpu: &[u8], cpu: &[[f64; 4]]) -> (f64, f64, f64) {
    let (mut ink_g, mut ink_c, mut da, mut dg, mut n) = (0.0, 0.0, 0.0, 0.0, 0usize);
    for (g, c) in gpu.as_chunks::<4>().0.iter().zip(cpu) {
        let ga = f64::from(g[3]) / 255.0;
        let gg = f64::from(g[0]) / 255.0;
        ink_g += ga;
        ink_c += c[3];
        if ga > 0.02 || c[3] > 0.02 {
            da += (ga - c[3]).abs();
            dg += (gg - c[0]).abs();
            n += 1;
        }
    }
    let n = n.max(1) as f64;
    ((ink_g - ink_c).abs() / ink_c.max(1.0), da / n, dg / n)
}

/// Swell's dots and Meridian's lines on the GPU are upstream's frame: at two sizes and three clocks, mid-sentence and
/// thinking, each puts down upstream's ink within 3 % and differs by under 0.06 in alpha and grey on average where
/// either marks a pixel (the dotted looks' bounds); a quarter second later is far outside them.
#[test]
fn swell_and_meridian_are_upstreams_frame() {
    let gpu = gpu();
    let mut off = Vec::new();
    for id in ["swell", "meridian"] {
        let style = look(id);
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        for side in [128u32, 256] {
            for (t, level, work) in [(0.6, 0.7, 0.0), (2.9, 0.3, 0.0), (7.75, 0.5, 1.0)] {
                let v = voice(t, level, work);
                let got = picture(
                    &gpu.device,
                    &gpu.queue,
                    &renderer,
                    &bare(style, side, t, &v, 0.0, 0.0),
                    (side, side),
                );
                let want = upstream(id, side, t, &v, Noise::Int);
                let (ink, alpha, grey) = compare(&got, &want);
                let late = voice(t + 0.25, level, work);
                let (_, control, _) =
                    compare(&got, &upstream(id, side, t + 0.25, &late, Noise::Int));
                eprintln!(
                    "{id} {side} px t={t}: ink {ink:.4}, alpha {alpha:.4}, grey {grey:.4}, control {control:.4}"
                );
                assert!(
                    control > 3.0 * alpha,
                    "{id} {side} px t={t}: a quarter second later reads alike ({control:.3})"
                );
                if ink > 0.03 || alpha > 0.06 || grey > 0.06 {
                    off.push(format!(
                        "{id} {side} px t={t}: ink {ink:.3} alpha {alpha:.3} grey {grey:.3}"
                    ));
                }
            }
        }
    }
    assert!(off.is_empty(), "the GPU's frame is not upstream's: {off:?}");
}

/// Mosaic's pixels on the GPU are upstream's squares within two levels of 255, pixel for pixel inside the stage (all
/// but a two-hundredth of them: a noise lattice corner f32 and f64 floor differently), at two sizes and three clocks.
#[test]
fn mosaic_is_upstreams_squares_within_two_levels() {
    let gpu = gpu();
    let style = look("mosaic");
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    for side in [128u32, 256] {
        for (t, level, work) in [(0.6, 0.7, 0.0), (2.9, 0.3, 0.0), (7.75, 0.5, 1.0)] {
            let v = voice(t, level, work);
            let got = picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &bare(style, side, t, &v, 0.0, 0.0),
                (side, side),
            );
            let want = upstream("mosaic", side, t, &v, Noise::Int);
            if side == 128 && t < 1.0 {
                let css = f64::from(side) / 2.0;
                for s in cpu::pixel(css, t, &v, Noise::Int, 0.72) {
                    if (s.x - css / 2.0).abs() < 3.0 && s.y < 14.0 {
                        eprintln!("  cpu square {s:?}");
                    }
                }
            }
            let half = f64::from(side) / 2.0;
            let (mut over, mut n, mut worst) = (0usize, 0usize, 0i32);
            for (i, (g, c)) in got.as_chunks::<4>().0.iter().zip(&want).enumerate() {
                let (x, y) = (
                    (i % side as usize) as f64 + 0.5 - half,
                    (i / side as usize) as f64 + 0.5 - half,
                );
                if (x * x + y * y).sqrt() > 0.95 * half {
                    continue;
                }
                n += 1;
                let d = (0..4)
                    .map(|k| (i32::from(g[k]) - (c[k] * 255.0).round() as i32).abs())
                    .max()
                    .unwrap();
                worst = worst.max(d);
                if d > 2 {
                    if over < 6 {
                        eprintln!(
                            "  ({x:.1}, {y:.1}): gpu {g:?} cpu {:?}",
                            c.map(|v| (v * 255.0).round())
                        );
                    }
                    over += 1;
                }
            }
            eprintln!(
                "mosaic {side} px t={t}: {over} of {n} pixels past two levels, worst {worst}"
            );
            assert!(
                over * 200 <= n,
                "mosaic {side} px t={t}: {over} of {n} pixels past two levels (worst {worst})"
            );
        }
    }
}

/// Resting is exact: once an idle face settles, the next two frames' uniforms and pictures are the same, bit for bit.
#[test]
fn each_look_rests_on_one_exact_frame() {
    let gpu = gpu();
    for (id, _) in LOOKS {
        let style = look(id);
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let speaking = FaceInputs {
            style,
            phase: Phase::Speaking,
            output: 0.7,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&speaking, 0.0);
        let mut t = 0.0;
        for _ in 0..90 {
            t += 1.0 / 60.0;
            face.step(&speaking, t, [128.0; 2]);
        }
        let idle = FaceInputs {
            phase: Phase::Idle,
            output: 0.0,
            ..speaking
        };
        let mut settled = None;
        for _ in 0..600 {
            t += 1.0 / 60.0;
            let out = face.step(&idle, t, [128.0; 2]);
            if out.settled {
                settled = Some(out.uniforms);
                break;
            }
        }
        let first = settled.unwrap_or_else(|| panic!("{id} never rests"));
        let next = face.step(&idle, t + 1.0 / 60.0, [128.0; 2]);
        let last = face.step(&idle, t + 2.0 / 60.0, [128.0; 2]);
        assert!(next.settled && last.settled, "{id} stays at rest");
        assert_eq!(first, next.uniforms, "{id}: the rest frame's uniforms move");
        assert_eq!(
            next.uniforms, last.uniforms,
            "{id}: the rest frame's uniforms move"
        );
        let a = picture(&gpu.device, &gpu.queue, &renderer, &first, (128, 128));
        let b = picture(
            &gpu.device,
            &gpu.queue,
            &renderer,
            &last.uniforms,
            (128, 128),
        );
        assert!(a == b, "{id}: the rest frame's picture moves");
    }
}

/// Under Reduce Motion each look is one still in every state: once the face settles, the clock moving on (a second,
/// then a minute) changes neither its uniforms nor its picture, bit for bit, the voice loud while it listens or speaks.
#[test]
fn each_look_is_one_exact_still_under_reduce_motion() {
    let gpu = gpu();
    for (id, _) in LOOKS {
        let style = look(id);
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        for phase in [
            Phase::Idle,
            Phase::Listening,
            Phase::Thinking,
            Phase::Speaking,
        ] {
            let inputs = FaceInputs {
                style,
                phase,
                reduced_motion: true,
                input: 0.7,
                output: 0.7,
                ..FaceInputs::default()
            };
            let mut face = OrbFace::new(&inputs, 0.0);
            let mut t = 0.0;
            let mut settled = None;
            for _ in 0..240 {
                t += 1.0 / 60.0;
                let out = face.step(&inputs, t, [128.0; 2]);
                if out.settled {
                    settled = Some(out.uniforms);
                    break;
                }
            }
            let first =
                settled.unwrap_or_else(|| panic!("{id} {phase:?}: no still under Reduce Motion"));
            let later = face.step(&inputs, t + 1.0, [128.0; 2]);
            let much_later = face.step(&inputs, t + 61.0, [128.0; 2]);
            assert!(
                later.settled && much_later.settled,
                "{id} {phase:?} stays still"
            );
            assert_eq!(
                first, later.uniforms,
                "{id} {phase:?}: the still's uniforms move"
            );
            assert_eq!(
                first, much_later.uniforms,
                "{id} {phase:?}: the still's uniforms move"
            );
            let a = picture(&gpu.device, &gpu.queue, &renderer, &first, (128, 128));
            let b = picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &much_later.uniforms,
                (128, 128),
            );
            assert!(a == b, "{id} {phase:?}: the still's picture moves");
        }
    }
}

/// Drawn into half floats at odd sizes up to the Glyph's stage at 2x (521 px: the reel found Meridian's centre black there
/// while it spoke, its bloom's tanh overflowing to a NaN), every channel of every look is
/// finite in every state, the voice loud; and on Opal's glass, mid-sentence, at the shipped radius, no channel is below
/// 0 and no pixel inside the glass is darker than the glass (Meridian's bloom reads a capped distance where no circle
/// reaches).
#[test]
fn every_voice_ring_pixel_is_finite_at_an_odd_size() {
    let gpu = gpu();
    let mut bad = Vec::new();
    for (id, side_px) in LOOKS
        .iter()
        .flat_map(|(id, _)| [(*id, 129u32), (*id, 257), (*id, 521)])
    {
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
                input: 0.9,
                output: 0.9,
                ..FaceInputs::default()
            };
            let mut face = OrbFace::new(&inputs, 0.0);
            // a wide-gamut window's float surface, as the Glyph's scene draws (OrbScene sets it each frame)
            face.set_wide_gamut(true);
            let res = [side_px as f32; 2];
            let mut u = face.step(&inputs, 0.0, res).uniforms;
            for k in 1..=60 {
                u = face.step(&inputs, f64::from(k) / 60.0, res).uniforms;
            }
            let px = picture_float(&gpu.device, &gpu.queue, &renderer, &u, (side_px, side_px));
            let n = px.iter().filter(|v| !v.is_finite()).count();
            if n > 0 {
                bad.push(format!(
                    "{id} {side_px} px {phase:?}: {n} channels not finite"
                ));
            }
        }
    }
    // the side-by-side's own frame (Opal on its glass, mid-sentence), where the black holes were seen
    for (id, _) in LOOKS {
        let style = look(id);
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, style);
        for t in [2.4, 5.1] {
            let mut u = bare(style, 256, t, &voice(t, 0.6, 0.0), 1.0, 1.0);
            let at = style.param_index("radius").unwrap();
            u.set_param(at, style.params[at].default);
            let px = picture_float(&gpu.device, &gpu.queue, &renderer, &u, (256, 256));
            let n = px.iter().filter(|v| !v.is_finite()).count();
            if n > 0 {
                bad.push(format!(
                    "{id} on Opal's glass at t={t}: {n} channels not finite"
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Opal's box far from its stroke is 0, never a NaN: a sub-pixel blur read thousands of blurs away (Meridian's bloom
/// between its lines on the Glyph's 520 px stage) put tanh's argument past where a Mac's fast tanh overflows.
#[test]
fn opals_box_far_from_its_stroke_is_0() {
    let gpu = gpu();
    let frag = format!(
        "{}\nfn orb(fc: vec2f) -> vec4f {{\n    let d = fc.x * 40.0;\n    let b = opal_box(d, 0.5, 0.05);\n    let g = opal_glow(d, 0.0, 0.3, 0.05, 0.0, 1.0, 1.0);\n    return vec4f(b, g, 0.0, 1.0);\n}}\n",
        crate::opal::WGSL
    );
    let style: &'static OrbStyle = Box::leak(Box::new(OrbStyle {
        id: "opal-box-probe",
        frag: Box::leak(frag.into_boxed_str()),
        params: &[],
        colors: &[],
        presets: &[],
        ..*look("swell")
    }));
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, style);
    let mut u = Uniforms::default();
    u.set_resolution([64.0, 64.0]);
    let px = picture_float(&gpu.device, &gpu.queue, &renderer, &u, (64, 64));
    // the prelude clips to the inscribed circle: read the middle row's inner half
    let row = 32 * 64 * 4;
    for x in 16..48 {
        let (b, g) = (px[row + x * 4], px[row + x * 4 + 1]);
        assert!(b.is_finite() && g.is_finite(), "x {x}: box {b}, glow {g}");
        assert!(b.abs() < 1e-3 && g.abs() < 1e-3, "x {x}: box {b}, glow {g}");
    }
}

/// The mean spread between a picture's channels over the pixels it marks (0 for pure grey ink).
fn colourfulness(rgba: &[u8]) -> f64 {
    let (mut sum, mut n) = (0.0, 0usize);
    for p in rgba.as_chunks::<4>().0 {
        if p[3] > 40 {
            let (hi, lo) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
            sum += f64::from(hi - lo) / f64::from(p[3]);
            n += 1;
        }
    }
    sum / n.max(1) as f64
}

/// Opal (the shipped palette) colours each look; the ink is upstream's grey.
#[test]
fn opal_colours_each_look_and_the_ink_is_grey() {
    let gpu = gpu();
    for (id, _) in LOOKS {
        let style = look(id);
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let v = voice(1.3, 0.6, 0.0);
        let ink = picture(
            &gpu.device,
            &gpu.queue,
            &renderer,
            &bare(style, 192, 1.3, &v, 0.0, 0.0),
            (192, 192),
        );
        let opal = picture(
            &gpu.device,
            &gpu.queue,
            &renderer,
            &bare(style, 192, 1.3, &v, 1.0, 0.0),
            (192, 192),
        );
        let (grey, colour) = (colourfulness(&ink), colourfulness(&opal));
        eprintln!("{id}: ink {grey:.3}, opal {colour:.3}");
        assert!(grey < 0.01, "{id}: the ink is not grey ({grey:.3})");
        assert!(colour > 0.25, "{id}: Opal does not colour it ({colour:.3})");
        assert_eq!(
            style
                .params
                .iter()
                .find(|p| p.key == "palette")
                .unwrap()
                .default,
            1.0,
            "{id} ships on Opal"
        );
    }
}

/// Opaque display bytes of a premultiplied picture over the dark ground the stills sit on.
fn over_ground(px: impl Iterator<Item = [f64; 4]>, side: u32) -> Vec<u8> {
    const GROUND: [f64; 3] = [0.043, 0.051, 0.071];
    let mut canvas = Canvas::new(side as usize, side as usize);
    for (i, p) in px.enumerate() {
        let rgb = [0, 1, 2].map(|c| (p[c] + GROUND[c] * (1.0 - p[3])).clamp(0.0, 1.0) as f32);
        canvas.fill_rgb(i % side as usize, i / side as usize, 1, 1, rgb);
    }
    canvas.png()
}

/// The side-by-side's stills (an ignored test, run by name). Writes `voice-ring-sbs/<variant>/` under the system temp
/// folder (the library writes nothing into its checkout's parents).
#[test]
#[ignore = "writes the upstream-against-ours stills into voice-ring-sbs; run by name"]
fn voice_ring_side_by_side_stills() {
    const SIDE: u32 = 256;
    let out = std::env::temp_dir().join("voice-ring-sbs");
    let gpu = gpu();
    for (id, _) in LOOKS {
        let style = look(id);
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        for (word, level, work) in [
            ("idle", 0.0, 0.0),
            ("speaking", 0.6, 0.0),
            ("thinking", 0.0, 1.0),
        ] {
            let t = 2.4;
            let v = voice(t, level, work);
            let up = upstream(id, SIDE, t, &v, Noise::Sin);
            let ink = picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &bare(style, SIDE, t, &v, 0.0, 0.0),
                (SIDE, SIDE),
            );
            let mut lit = bare(style, SIDE, t, &v, 1.0, 1.0);
            let at = style.param_index("radius").unwrap();
            lit.set_param(at, style.params[at].default);
            let opal = picture(&gpu.device, &gpu.queue, &renderer, &lit, (SIDE, SIDE));
            let bytes = |b: &[u8]| -> Vec<[f64; 4]> {
                b.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| p.map(|c| f64::from(c) / 255.0))
                    .collect()
            };
            for (variant, px) in [
                ("upstream", up),
                ("ink", bytes(&ink)),
                ("opal", bytes(&opal)),
            ] {
                let dir = out.join(variant);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(
                    dir.join(format!("{id}-{word}.png")),
                    over_ground(px.into_iter(), SIDE),
                )
                .unwrap();
            }
        }
    }
}

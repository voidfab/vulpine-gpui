//! On the GPU: Aura's centre is the glass, never a white disc. On an M3 an Aura whose glow read a sub-pixel
//! blur drew a white disc inside its rings at idle and while thinking: Opal's box asked Metal's fast tanh for more than
//! about 44 (a NaN past it), and the composite's `min` and `clamp` turned the NaN into a full, white, premultiplied
//! pixel (met it while its voice follower pinned Aura's own `soft` knob, the blur, to the voice's slow level: 0 at idle
//! and thinking). These hold every knob of Aura and Aura mono, at the ends its sliders reach, to a centre no brighter
//! than the ring's own light (the glass there is under 0.15 in every state, so a centre past a quarter is a disc
//! whatever the ring does), every channel finite, at the sizes the Glyph draws.

use crate::alive_tests::gpu;
use crate::render::{picture, picture_float, StyleRenderer, FLOAT_FORMAT, PICTURE_FORMAT};
use crate::{FaceInputs, OrbFace, OrbStyle, Phase, Uniforms};

/// The face's uniforms a second into `phase` at `side` px, the voice quiet (idle and thinking hear nothing).
fn settled(style: &'static OrbStyle, phase: Phase, side: u32) -> Uniforms {
    let inputs = FaceInputs {
        style,
        phase,
        input: 0.0,
        output: 0.0,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let res = [side as f32; 2];
    let mut u = face.step(&inputs, 0.0, res).uniforms;
    for k in 1..=60 {
        u = face.step(&inputs, f64::from(k) / 60.0, res).uniforms;
    }
    u
}

/// Rec. 709 luminance of a premultiplied pixel.
fn luma(px: &[f32]) -> f32 {
    0.2126 * px[0] + 0.7152 * px[1] + 0.0722 * px[2]
}

/// What a picture's centre and its ring hold: (the mean luminance within a tenth of the side of the centre, the mean
/// luminance of the annulus the rest ring lies on, the count of channels that are not finite).
fn centre_and_ring(px: &[f32], side: u32, ring: f32) -> (f32, f32, usize) {
    let half = side as f32 / 2.0;
    let (mut c, mut nc, mut r, mut nr) = (0.0, 0usize, 0.0, 0usize);
    for (i, p) in px.chunks(4).enumerate() {
        let x = (i % side as usize) as f32 + 0.5 - half;
        let y = (i / side as usize) as f32 + 0.5 - half;
        let rho = (x * x + y * y).sqrt() / half;
        if rho < 0.2 {
            c += luma(p);
            nc += 1;
        } else if (rho - ring).abs() < 0.12 {
            r += luma(p);
            nr += 1;
        }
    }
    let bad = px.iter().filter(|v| !v.is_finite()).count();
    (c / nc.max(1) as f32, r / nr.max(1) as f32, bad)
}

/// Each knob of `style` at its default and at both ends of its slider, in every state, at the sizes the Glyph draws
/// (its 1x and 2x stages, an odd size between): every channel finite and the centre no brighter than the ring. A style
/// that bends toward the pointer is also drawn with the bend at its slider's end, the pointer near the rim, at the
/// stage's corners and on the centre (review: `au_unbend` run at its ends).
fn centre_stays_within_the_ring(id: &str) -> Vec<String> {
    let gpu = gpu();
    let style = crate::find(id).unwrap();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, style);
    let radius = style.param_index("radius").map(|i| style.params[i].default);
    let mut knobs: Vec<(String, Vec<(usize, f32)>)> = vec![("defaults".to_string(), Vec::new())];
    for (i, p) in style.params.iter().enumerate() {
        for v in [p.min, p.max] {
            knobs.push((format!("{} = {v}", p.key), vec![(i, v)]));
        }
    }
    if let (Some(x), Some(y), Some(a)) = (
        style.param_index(crate::hover::X),
        style.param_index(crate::hover::Y),
        style.param_index(crate::hover::AMOUNT),
    ) {
        let most = style.params[a].max;
        for at in [
            [0.8, 0.1],
            [2.0, 2.0],
            [-2.0, -2.0],
            [0.0, 0.0],
            [-0.7, 0.0],
        ] {
            knobs.push((
                format!("bend {most} at {at:?}"),
                vec![(x, at[0]), (y, at[1]), (a, most)],
            ));
        }
    }
    let mut bad = Vec::new();
    for side in [128u32, 257, 521] {
        for phase in [
            Phase::Idle,
            Phase::Listening,
            Phase::Thinking,
            Phase::Speaking,
        ] {
            let base = settled(style, phase, side);
            for (what, set) in &knobs {
                let mut u = base;
                for &(i, v) in set {
                    u.set_param(i, v);
                }
                let ring = set
                    .iter()
                    .find(|(i, _)| style.params[*i].key == "radius")
                    .map_or(radius.unwrap_or(0.69), |(_, v)| *v);
                let px = picture_float(&gpu.device, &gpu.queue, &renderer, &u, (side, side));
                let (centre, rim, nan) = centre_and_ring(&px, side, ring);
                if nan > 0 || centre > rim.max(0.25) {
                    bad.push(format!(
                        "{id} {side} px {phase:?} {what}: centre {centre:.3}, ring {rim:.3}, {nan} channels not finite"
                    ));
                }
            }
        }
    }
    bad
}

#[test]
fn auras_centre_stays_within_its_light_at_idle_and_thinking() {
    let bad = centre_stays_within_the_ring("aura");
    assert!(bad.is_empty(), "{} frames: {bad:#?}", bad.len());
}

#[test]
fn aura_monos_centre_stays_within_its_light_at_idle_and_thinking() {
    let bad = centre_stays_within_the_ring("aura-mono");
    assert!(bad.is_empty(), "{} frames: {bad:#?}", bad.len());
}

/// The radius (in pixels from the centre) where the picture's mean luminance round the centre peaks: the ring.
fn ring_radius(px: &[f32], side: u32) -> f32 {
    let half = side as f32 / 2.0;
    let bins = side as usize / 2;
    let (mut sum, mut n) = (vec![0.0f32; bins], vec![0usize; bins]);
    for (i, p) in px.chunks(4).enumerate() {
        let x = (i % side as usize) as f32 + 0.5 - half;
        let y = (i / side as usize) as f32 + 0.5 - half;
        let b = (x * x + y * y).sqrt() as usize;
        if b < bins {
            sum[b] += luma(p);
            n[b] += 1;
        }
    }
    let means: Vec<f32> = sum
        .iter()
        .zip(&n)
        .map(|(s, n)| s / (*n).max(1) as f32)
        .collect();
    let peak = (0..bins)
        .max_by(|a, b| means[*a].total_cmp(&means[*b]))
        .unwrap();
    peak as f32
}

/// (a), upstream's split (aura.ts): Aura's shape breathes with the phrase and its light follows the syllables. The
/// swell and the skin's broad lobes ride the slow envelopes the face pins (`voice_soft`, `voice_soft_lo` and
/// `voice_soft_mid`: voice.ts's 0.35 s up, 0.9 s down), the fine ripple the highs, and the light half the fast level
/// and half the slow one. So a loud syllable with no phrase behind it brightens the ring and leaves its size; a phrase
/// with no syllable this instant swells it.
///
/// That split of size and light is upstream's, and is now a setting rather than the default (the Mercury method: no
/// swell and no brightening on the voice; `aura_veil_tests` holds the default). It is held here on upstream's knobs
/// (Swell 0.17, Voice glow 1), over the dark glass upstream's split was measured on: Aura ships without the glass,
/// and without it the ring's luminance peak, read against the bare halo, sits 3 px further in on a
/// loud syllable (88 -> 85 px, an M2 Max, the bound is 2). The shipped default's no-pulse limit is `aura_veil_tests`'s,
/// unchanged and passing without the glass.
#[test]
fn auras_shape_breathes_with_the_phrase_and_its_light_follows_syllables() {
    const SIDE: u32 = 256;
    let gpu = gpu();
    let style = crate::find("aura").unwrap();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, style);
    assert!(
        style.param_index("voice_soft").is_some(),
        "Aura reads the phrase level"
    );
    let base = settled(style, Phase::Speaking, SIDE);
    let frame = |level: f32, phrase: f32| {
        let mut u = base;
        u.set_levels(0.0, level);
        for key in ["voice_soft", "voice_soft_lo", "voice_soft_mid"] {
            u.set_param(style.param_index(key).unwrap(), phrase);
        }
        u.set_param(style.param_index("zoom").unwrap(), 0.17);
        u.set_param(style.param_index("lift").expect("Aura declares lift"), 1.0);
        u.set_param(style.param_index("ground").expect("Aura's glass knob"), 1.0);
        let px = picture_float(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE));
        let light: f32 = px.chunks(4).map(luma).sum();
        (ring_radius(&px, SIDE), light)
    };
    let (still, still_light) = frame(0.0, 0.0);
    let (syllable, syllable_light) = frame(1.0, 0.0);
    let (phrase, _) = frame(0.0, 1.0);
    eprintln!("ring: still {still} px, a syllable {syllable} px, a phrase {phrase} px; light {still_light:.0} -> {syllable_light:.0}");
    assert!(
        (syllable - still).abs() <= 2.0,
        "a syllable alone moved the ring from {still} to {syllable} px"
    );
    assert!(
        phrase >= still + 8.0,
        "a phrase did not swell the ring ({still} -> {phrase} px)"
    );
    assert!(
        syllable_light > 1.1 * still_light,
        "a syllable did not brighten it ({still_light:.0} -> {syllable_light:.0})"
    );
}

/// The peak of the light along the centre row, pixels from the centre: (on the right, on the left).
fn ring_along_row(px: &[f32], side: u32) -> (usize, usize) {
    let row = (side / 2) as usize;
    let half = (side / 2) as usize;
    let at = |x: usize| luma(&px[(row * side as usize + x) * 4..][..4]);
    let right = (half..side as usize)
        .max_by(|a, b| at(*a).total_cmp(&at(*b)))
        .unwrap();
    let left = (0..half).max_by(|a, b| at(*a).total_cmp(&at(*b))).unwrap();
    (right - half, half - left)
}

/// (c), upstream's hover bend (bend.ts, `vulpine_gpui_motion::pointer::membrane`): with the face waiting and the
/// pointer just outside the rim on the right, Aura's ring bulges out toward it like a membrane while its far side stays
/// put; a bend of 0 is the frame with no pointer, byte for byte. And the face pins the bend only while no voice moves
/// it.
#[test]
fn aura_bends_toward_the_pointer_and_its_far_side_stays_put() {
    const SIDE: u32 = 256;
    let gpu = gpu();
    let style = crate::find("aura").unwrap();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, style);
    let key = |k: &str| {
        style
            .param_index(k)
            .unwrap_or_else(|| panic!("Aura declares {k}"))
    };
    let (x, y, amount) = (
        key(crate::hover::X),
        key(crate::hover::Y),
        key(crate::hover::AMOUNT),
    );
    let still = settled(style, Phase::Idle, SIDE);
    let draw = |u: &Uniforms| picture_float(&gpu.device, &gpu.queue, &renderer, u, (SIDE, SIDE));
    let mut none = still;
    none.set_param(x, 0.8);
    none.set_param(y, 0.0);
    assert_eq!(
        draw(&none),
        draw(&still),
        "a bend of 0 draws the frame with no pointer"
    );
    let mut bent = none;
    bent.set_param(amount, crate::hover::STRENGTH);
    let (right0, left0) = ring_along_row(&draw(&still), SIDE);
    let (right1, left1) = ring_along_row(&draw(&bent), SIDE);
    eprintln!("ring along the row: right {right0} -> {right1} px, left {left0} -> {left1} px");
    assert!(
        right1 >= right0 + 4,
        "the near side bulges toward the pointer ({right0} -> {right1} px)"
    );
    assert!(
        left1.abs_diff(left0) <= 1,
        "the far side stays put ({left0} -> {left1} px)"
    );
    // the face: the pointer bends a waiting face, not a speaking one
    for (phase, bends) in [
        (Phase::Idle, true),
        (Phase::Thinking, true),
        (Phase::Speaking, false),
    ] {
        let inputs = crate::FaceInputs {
            style,
            phase,
            output: 0.5,
            ..crate::FaceInputs::default()
        };
        let mut face = crate::OrbFace::new(&inputs, 0.0);
        face.set_pointer(Some([0.8, 0.0]));
        let mut u = face.step(&inputs, 0.0, [256.0, 256.0]).uniforms;
        for k in 1..=60 {
            u = face
                .step(&inputs, f64::from(k) / 60.0, [256.0, 256.0])
                .uniforms;
        }
        assert_eq!(
            u.param(amount) > 0.4,
            bends,
            "{phase:?}: bend {}",
            u.param(amount)
        );
    }
}

/// Every other look that draws Opal's glow (Meridian's bloom) is finite with no white disc at each knob's ends
/// in every state: the NaN Metal's fast tanh made past ~44 shows as a full white pixel, not a hole.
#[test]
fn every_opal_glow_look_is_finite_with_no_white_disc_at_its_knobs_ends() {
    let gpu = gpu();
    let users: Vec<&'static OrbStyle> = crate::STYLES
        .iter()
        .copied()
        .filter(|s| s.frag.contains("opal_glow(") || s.frag.contains("opal_box("))
        .filter(|s| !s.id.starts_with("aura"))
        .collect();
    assert!(
        users.iter().any(|s| s.id == "meridian"),
        "Meridian draws Opal's glow"
    );
    let mut bad = Vec::new();
    for style in users {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, style);
        for side in [129u32, 521] {
            for phase in [
                Phase::Idle,
                Phase::Listening,
                Phase::Thinking,
                Phase::Speaking,
            ] {
                let base = settled(style, phase, side);
                let ends = style
                    .params
                    .iter()
                    .enumerate()
                    .flat_map(|(i, p)| [Some((i, p.min)), Some((i, p.max))]);
                for knob in std::iter::once(None).chain(ends) {
                    let mut u = base;
                    if let Some((i, v)) = knob {
                        u.set_param(i, v);
                    }
                    let px = picture_float(&gpu.device, &gpu.queue, &renderer, &u, (side, side));
                    let (centre, _, nan) = centre_and_ring(&px, side, 0.6);
                    if nan > 0 || centre > 0.9 {
                        bad.push(format!(
                            "{} {side} px {phase:?} {:?}: centre {centre:.3}, {nan} channels not finite",
                            style.id,
                            knob.map(|(i, v)| (style.params[i].key, v))
                        ));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} frames: {bad:#?}", bad.len());
}

/// The hover bend's inverse converges wherever its slider reaches: the warp of the point `au_unbend` finds is
/// the pixel again, within a thousandth of the stage, the pointer near the rim and on the ring.
#[test]
fn the_bends_inverse_lands_on_the_pixel_at_every_amount() {
    let gpu = gpu();
    let aura = crate::find("aura").unwrap();
    let frag = aura
        .frag
        .replace("fn orb(fc: vec2f)", "fn orb_unused(fc: vec2f)")
        + "fn orb(fc: vec2f) -> vec4f {
    let p = orb_uv(fc);
    let at = vec2f(P_pointer_x(), P_pointer_y());
    let q = au_unbend(p, at, 0.69, P_pointer_amount());
    let miss = abs(au_warp(q, at, 0.69, P_pointer_amount()) - p);
    return vec4f(miss, 0.0, 1.0);
}
";
    let probe: &'static OrbStyle = Box::leak(Box::new(OrbStyle {
        frag: Box::leak(frag.into_boxed_str()),
        ..*aura
    }));
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, probe);
    let index = |k: &str| aura.param_index(k).unwrap();
    let most = aura.params[index(crate::hover::AMOUNT)].max;
    let mut worst = Vec::new();
    for amount in [0.1, crate::hover::STRENGTH, most] {
        for at in [[0.8f32, 0.1], [0.69, 0.0], [0.0, 0.5]] {
            let mut u = crate::Uniforms::default();
            u.set_resolution([256.0, 256.0]);
            u.set_param(index(crate::hover::X), at[0]);
            u.set_param(index(crate::hover::Y), at[1]);
            u.set_param(index(crate::hover::AMOUNT), amount);
            let px = picture_float(&gpu.device, &gpu.queue, &renderer, &u, (256, 256));
            let miss = px.chunks(4).map(|p| p[0].max(p[1])).fold(0.0f32, f32::max);
            if !miss.is_finite() || miss >= 1e-3 {
                worst.push(format!("amount {amount} at {at:?}: misses by {miss}"));
            }
        }
    }
    assert!(worst.is_empty(), "{worst:?}");
}

/// Aura's first shader: the level drives the swell, the lobes and the light, and no bend.
fn first_aura() -> &'static OrbStyle {
    let aura = crate::find("aura").unwrap();
    let swaps = [
        (
            aura.frag
                .find("Upstream's split: while a voice is heard")
                .and_then(|at| aura.frag[..at].rfind('\n').map(|nl| nl + 1))
                .zip(
                    aura.frag
                        .find("    let skin = au_skin(lobe, fine, drive, P_bulge());\n"),
                ),
            "    let radius = P_radius() * (1.0 + P_zoom() * level) * (1.0 - 0.06 * work);
    let deform = P_deform();
    let skin = au_skin(0.02 + 0.2 * level * deform, 0.01 + 0.1 * level * deform, drive, P_bulge());
",
            "    let skin = au_skin(lobe, fine, drive, P_bulge());\n",
        ),
        (
            aura.frag
                .find("    // the rings are read where")
                .zip(aura.frag.find("    let d = ring_uv / max(rho, 1e-5);\n")),
            "    let rho = length(uv);
    let d = uv / max(rho, 1e-5);
",
            "    let d = ring_uv / max(rho, 1e-5);\n",
        ),
    ];
    let mut frag = aura.frag.to_string();
    // the later block first, so the earlier one's offsets hold
    for (span, with, tail) in swaps.iter().rev() {
        let (a, b) = span.expect("the bend's block in Aura's text");
        frag.replace_range(a..b + tail.len(), with);
    }
    let frag = frag
        .replace(
            "    let voice = level + heard * 0.5 * (phrase - level);",
            "    let voice = level;",
        )
        .replace("    let glass_rho = length(uv);\n", "")
        .replace("glass_rho", "rho");
    assert!(
        !frag.contains("heard") && !frag.contains("ring_uv"),
        "the first Aura's text"
    );
    Box::leak(Box::new(OrbStyle {
        frag: Box::leak(frag.into_boxed_str()),
        ..*aura
    }))
}

/// The rest frames are the byte for byte, in the suite: idle and thinking (no voice heard), and every state
/// under Reduce Motion with a voice (the face's still: Aura reads the state's own level
/// there), drawn by Aura and by the shader on the same GPU.
///
/// With the veil off and Voice glow at upstream's 1 (the veil is in Aura's rest frame now; `aura_veil_tests` holds the
/// same frames against the whole text).
#[test]
fn auras_rest_and_reduce_motion_frames_are_vrg1s_byte_for_byte() {
    let gpu = gpu();
    let aura = crate::find("aura").unwrap();
    let now = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, aura);
    let then = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, first_aura());
    let mut off = Vec::new();
    for side in [128u32, 260] {
        for (phase, reduced) in [
            (Phase::Idle, false),
            (Phase::Thinking, false),
            (Phase::Idle, true),
            (Phase::Listening, true),
            (Phase::Thinking, true),
            (Phase::Speaking, true),
        ] {
            let inputs = FaceInputs {
                style: aura,
                phase,
                input: 0.8,
                output: 0.8,
                reduced_motion: reduced,
                ..FaceInputs::default()
            };
            let mut face = OrbFace::new(&inputs, 0.0);
            let res = [side as f32; 2];
            let mut u = face.step(&inputs, 0.0, res).uniforms;
            for k in 1..=120 {
                u = face.step(&inputs, f64::from(k) / 60.0, res).uniforms;
            }
            u.set_param(aura.param_index("veil").expect("Aura declares veil"), 0.0);
            u.set_param(aura.param_index("lift").expect("Aura declares lift"), 1.0);
            let a = picture(&gpu.device, &gpu.queue, &now, &u, (side, side));
            let b = picture(&gpu.device, &gpu.queue, &then, &u, (side, side));
            if a != b {
                let n = a.iter().zip(&b).filter(|(x, y)| x != y).count();
                off.push(format!(
                    "{side} px {phase:?} reduced {reduced}: {n} bytes differ"
                ));
            }
        }
    }
    assert!(off.is_empty(), "{off:?}");
}

/// Aura as it ships draws its light alone, no opaque disc behind it. With the dark glass on, its centre was the glass
/// (alpha 1 in every state); now the centre and the corners show what lies under the face. It ships, its
/// ring exempt from the same-size band (`alive_tests::LIGHT_NOT_A_BODY`), the no-pulse limit unchanged.
#[test]
fn aura_draws_no_fixed_background() {
    let gpu = gpu();
    let style = crate::find("aura").unwrap();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FLOAT_FORMAT, style);
    let side = 257u32;
    let half = side as f32 / 2.0;
    for phase in [
        Phase::Idle,
        Phase::Listening,
        Phase::Thinking,
        Phase::Speaking,
    ] {
        let u = settled(style, phase, side);
        let px = picture_float(&gpu.device, &gpu.queue, &renderer, &u, (side, side));
        let (mut centre, mut n) = (0.0f32, 0usize);
        for (i, p) in px.chunks(4).enumerate() {
            let x = (i % side as usize) as f32 + 0.5 - half;
            let y = (i / side as usize) as f32 + 0.5 - half;
            if (x * x + y * y).sqrt() / half < 0.2 {
                centre += p[3];
                n += 1;
            }
        }
        let centre = centre / n.max(1) as f32;
        assert!(
            centre < 0.5,
            "{phase:?}: the centre's mean alpha is {centre:.3}: an opaque ground behind the light"
        );
    }
}

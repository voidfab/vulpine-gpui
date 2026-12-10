//! The identity proof. Each livened look draws the same bytes as its base (the shader and presets before it was
//! livened) everywhere but while it listens with motion: at idle, thinking, speaking on a voice,
//! the mic off, and under Reduce Motion idle and listening. The base shaders are copies in
//! `src/fixtures/livened_before/`; the base presets are the current ones with the base listening params
//! put back. A later change to one of these looks' other states replaces its fixture in the same commit. It
//! also holds Swell and Mosaic the same way, on the shaders in `src/fixtures/swell_mosaic_before/`.
//!
//! The control: listening with motion, the two must differ (a proof that cannot see a change proves nothing).

use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, OrbState, OrbStyle, Phase, StatePreset};

const SIDE: u32 = 96;
const HZ: f64 = 60.0;

/// The base of a livened look: its base fragment (or today's, when livening left the shader alone) and, when livening
/// changed its listening preset, the base listening params.
fn base_of(
    id: &str,
    frag: Option<&'static str>,
    listening: Option<&'static [(&'static str, f32)]>,
) -> (&'static OrbStyle, &'static OrbStyle) {
    let now = find(id).expect("a registered look");
    let presets: Vec<StatePreset> = now
        .presets
        .iter()
        .map(|p| match listening {
            Some(params) if p.state == OrbState::Listening => StatePreset { params, ..*p },
            _ => *p,
        })
        .collect();
    let base = OrbStyle {
        id: now.id,
        label: now.label,
        name: now.name,
        note: now.note,
        provenance: now.provenance,
        labs: now.labs,
        frag: frag.unwrap_or(now.frag),
        params: now.params,
        colors: now.colors,
        presets: Box::leak(presets.into_boxed_slice()),
    };
    (now, Box::leak(Box::new(base)))
}

fn bases() -> Vec<(&'static OrbStyle, &'static OrbStyle)> {
    vec![
        base_of(
            "ripple",
            Some(include_str!("fixtures/livened_before/ripple.wgsl")),
            Some(&[("listen", 1.0)]),
        ),
        base_of(
            "sand",
            Some(include_str!("fixtures/livened_before/sand.wgsl")),
            None,
        ),
        base_of(
            "spectrogram",
            Some(include_str!("fixtures/livened_before/spectrogram.wgsl")),
            None,
        ),
        // Redrew Signal in every state (the beam): it is held by classic_signal_tests, and its livened listening by the
        // quiet-room gate, in place of this identity.
        base_of(
            "galaxy",
            None,
            Some(&[
                ("listen", 1.0),
                ("tilt", 0.5),
                ("armSharp", 2.8),
                ("churn", 0.15),
            ]),
        ),
        // Swell and Mosaic on the bar; their base is the shader (`src/fixtures/swell_mosaic_before/`) after the same
        // Opal and voice-ring text, and Swell's base listening params.
        base_of(
            "swell",
            Some(concat!(
                include_str!("opal.wgsl"),
                include_str!("styles/voice_ring.wgsl"),
                include_str!("fixtures/swell_mosaic_before/swell.wgsl")
            )),
            Some(&[("listen", 1.0), ("hue", -28.0)]),
        ),
        base_of(
            "mosaic",
            Some(concat!(
                include_str!("opal.wgsl"),
                include_str!("styles/voice_ring.wgsl"),
                include_str!("fixtures/swell_mosaic_before/mosaic.wgsl")
            )),
            None,
        ),
    ]
}

/// The picture after 3 s from rest at idle into `inputs` (the voice a syllable curve when `voiced`).
fn drawn(
    gpu: &crate::alive_tests::Gpu,
    style: &'static OrbStyle,
    inputs: FaceInputs,
    voiced: bool,
) -> Vec<u8> {
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let mut face = OrbFace::new(
        &FaceInputs {
            style,
            ..FaceInputs::default()
        },
        0.0,
    );
    let res = [SIDE as f32; 2];
    let mut u = None;
    for k in 1..=(3.0 * HZ) as usize {
        let t = k as f64 / HZ;
        let level = if voiced {
            0.5 + 0.4 * (t * std::f64::consts::TAU * 4.0).sin()
        } else {
            0.0
        };
        let step = FaceInputs {
            style,
            output: if inputs.phase == Phase::Speaking {
                level
            } else {
                0.0
            },
            ..inputs
        };
        u = Some(face.step(&step, t, res).uniforms);
    }
    picture(
        &gpu.device,
        &gpu.queue,
        &renderer,
        &u.expect("a frame"),
        (SIDE, SIDE),
    )
}

#[test]
fn the_livened_looks_draw_their_base_bytes_outside_listening_and_under_reduce_motion() {
    let gpu = crate::alive_tests::gpu();
    let at = |phase: Phase| FaceInputs {
        phase,
        ..FaceInputs::default()
    };
    let cases: [(&str, FaceInputs, bool); 7] = [
        ("idle", at(Phase::Idle), false),
        ("thinking", at(Phase::Thinking), false),
        ("speaking", at(Phase::Speaking), true),
        ("speaking quiet", at(Phase::Speaking), false),
        (
            "mic off",
            FaceInputs {
                audio_enabled: false,
                ..at(Phase::Listening)
            },
            false,
        ),
        (
            "idle, Reduce Motion",
            FaceInputs {
                reduced_motion: true,
                ..at(Phase::Idle)
            },
            false,
        ),
        (
            "listening, Reduce Motion",
            FaceInputs {
                reduced_motion: true,
                input: 0.4,
                ..at(Phase::Listening)
            },
            false,
        ),
    ];
    let mut moved = Vec::new();
    let mut blind = Vec::new();
    for (now, base) in bases() {
        for (word, inputs, voiced) in cases {
            if drawn(&gpu, now, inputs, voiced) != drawn(&gpu, base, inputs, voiced) {
                moved.push(format!("{} {word}", now.id));
            }
        }
        // the control: listening with motion in a quiet room, the livening shows
        if drawn(&gpu, now, at(Phase::Listening), false)
            == drawn(&gpu, base, at(Phase::Listening), false)
        {
            blind.push(now.id);
        }
    }
    assert!(moved.is_empty(), "not the base bytes: {moved:?}");
    assert!(
        blind.is_empty(),
        "listening draws the base: the proof cannot see a change: {blind:?}"
    );
}

/// Swell's and Mosaic's quiet-room life gives way to a voice. Their listening uniforms at a full voice (the mic's level
/// 1) draw the frame through the shader; the control, the same uniforms in a quiet room, differs (the quiet room's life
/// shows).
#[test]
fn a_full_voice_draws_vrg2s_frame_for_swell_and_mosaic() {
    let gpu = crate::alive_tests::gpu();
    let mut kept = Vec::new();
    let mut blind = Vec::new();
    for (now, base) in bases()
        .into_iter()
        .filter(|(now, _)| matches!(now.id, "swell" | "mosaic"))
    {
        let inputs = FaceInputs {
            style: now,
            phase: Phase::Listening,
            input: 1.0,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&inputs, 0.0);
        let mut u = None;
        for k in 1..=(3.0 * HZ) as usize {
            u = Some(face.step(&inputs, k as f64 / HZ, [SIDE as f32; 2]).uniforms);
        }
        let mut u = u.expect("a frame");
        let draw = |style: &'static OrbStyle, u: &crate::Uniforms| {
            let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
            picture(&gpu.device, &gpu.queue, &renderer, u, (SIDE, SIDE))
        };
        u.set_levels(1.0, 0.0);
        if draw(now, &u) != draw(base, &u) {
            kept.push(now.id);
        }
        u.set_levels(0.0, 0.0);
        if draw(now, &u) == draw(base, &u) {
            blind.push(now.id);
        }
    }
    assert!(
        kept.is_empty(),
        "the quiet room's life does not give way to a full voice: {kept:?}"
    );
    assert!(
        blind.is_empty(),
        "a quiet room draws the base: the proof cannot see a change: {blind:?}"
    );
}

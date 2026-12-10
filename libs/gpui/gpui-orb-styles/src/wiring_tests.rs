//! What every style on the registry's driver reads, held as a table, and the motion held smooth through every state
//! change.
//!
//! The wiring table is one row per style and one column per input the face carries: the user's level, the agent's
//! level, the voice's onsets and the wake ([`crate::face::KICK`]), a look per state, the mic off and Reduce Motion. Run
//! `cargo test --features wgpu wiring -- --nocapture` to print it. The classic disc and the Iris run drives of their
//! own (ports of the Glyph's) and are not on the driver.

use crate::face::KICK;
use crate::{FaceInputs, OrbFace, OrbState, OrbStyle, Phase, CLASSIC, IRIS, STYLES};

/// The styles on the registry's driver: every style but the classic disc and the Iris, and every face.
fn on_driver() -> impl Iterator<Item = &'static OrbStyle> {
    STYLES
        .iter()
        .copied()
        .filter(|s| !std::ptr::eq(*s, CLASSIC) && !std::ptr::eq(*s, IRIS))
        .chain(crate::faces::FACES.iter().map(|f| f.style))
}

/// The state weights a style reads to tell its states apart, the state each is 1 in, and whether every style must
/// carry it: the listening and speaking weights gate what the voice drives, so every style reads both; the thinking
/// weight is a style's own choice (thinking already differs by its presets), and a style that declares it reads it.
const WEIGHTS: [(&str, OrbState, bool); 3] = [
    ("listen", OrbState::Listening, true),
    ("think", OrbState::Thinking, false),
    ("talk", OrbState::Speaking, true),
];

/// One row of the table: each column's verdict.
fn row(style: &OrbStyle) -> Vec<(&'static str, bool)> {
    let frag = style.frag;
    let reads = |needle: &str| frag.contains(needle);
    let declares = |key: &str| style.param_index(key).is_some();
    let weighted = WEIGHTS.iter().all(|(key, on, required)| {
        if !required && !declares(key) {
            return true;
        }
        declares(key)
            && reads(&format!("P_{key}()"))
            && OrbState::ALL.iter().all(|s| {
                let want = if s == on { 1.0 } else { 0.0 };
                style.param_target(*s, key) == Some(want)
            })
    });
    let four_looks = OrbState::ALL
        .iter()
        .all(|s| style.presets.iter().any(|p| p.state == *s));
    vec![
        ("input", reads("u.input_level")),
        ("output", reads("u.output_level")),
        ("onsets+wake", declares(KICK) && reads("P_kick()")),
        ("four looks", four_looks && weighted),
        (
            "mic off",
            !style.colors.is_empty() || (declares("mute") && reads("P_mute()")),
        ),
        // The driver snaps every value and stops the clocks under Reduce Motion, and the face pins the kick to 0.
        ("reduce motion", true),
    ]
}

/// The wiring table: every style on the driver reads every input the face carries.
#[test]
fn wiring_every_style_reads_what_the_face_carries() {
    let mut table = String::from("| style | name |");
    let header = row(CLASSIC);
    for (col, _) in &header {
        table.push_str(&format!(" {col} |"));
    }
    table.push('\n');
    let mut missing = Vec::new();
    for style in on_driver() {
        table.push_str(&format!("| {} | {} |", style.id, style.name));
        for (col, ok) in row(style) {
            table.push_str(if ok { " yes |" } else { " NO |" });
            if !ok {
                missing.push(format!("{}: {col}", style.id));
            }
        }
        table.push('\n');
    }
    eprintln!("{table}");
    assert!(missing.is_empty(), "inputs a style ignores: {missing:?}");
}

/// No style steps a clock: a `floor` of a clock re-rolls its picture in steps (24 a second at full motion, a few a
/// second as the motion eases to rest), which reads as choppy.
#[test]
fn wiring_no_style_steps_a_clock() {
    let stepped: Vec<&str> = STYLES
        .iter()
        .copied()
        .chain(crate::faces::FACES.iter().map(|f| f.style))
        .filter(|s| {
            ["floor(u.time", "floor(u.anim", "floor(ft)"]
                .iter()
                .any(|n| s.frag.contains(n))
        })
        .map(|s| s.id)
        .collect();
    assert!(stepped.is_empty(), "stepped clocks: {stepped:?}");
}

/// The face pins the onsets into every style that declares them: a syllable kicks while listening and while speaking,
/// the wake kicks, and nothing kicks at idle, thinking, with the mic off or under Reduce Motion. A face at rest has
/// no kick left.
#[test]
fn wiring_the_face_pins_the_onsets() {
    const DT: f64 = 1.0 / 60.0;
    let res = [64.0, 64.0];
    for style in on_driver() {
        let Some(at) = style.param_index(KICK) else {
            continue;
        };
        let run = |phase: Phase, audio: bool, reduced: bool, input: f64, output: f64| {
            let mut face = OrbFace::new(
                &FaceInputs {
                    style,
                    ..FaceInputs::default()
                },
                0.0,
            );
            let mut peak = 0.0f32;
            for k in 1..=120 {
                let on = (k / 20) % 2 == 1;
                let inputs = FaceInputs {
                    style,
                    phase,
                    audio_enabled: audio,
                    reduced_motion: reduced,
                    input: if on { input } else { 0.0 },
                    output: if on { output } else { 0.0 },
                    ..FaceInputs::default()
                };
                peak = peak.max(face.step(&inputs, k as f64 * DT, res).uniforms.param(at));
            }
            peak
        };
        assert!(
            run(Phase::Listening, true, false, 0.8, 0.0) > 0.3,
            "{}",
            style.id
        );
        assert!(
            run(Phase::Speaking, true, false, 0.0, 0.8) > 0.3,
            "{}",
            style.id
        );
        assert!(
            run(Phase::Armed, true, false, 0.0, 0.0) > 0.9,
            "{}",
            style.id
        );
        for (phase, audio, reduced) in [
            (Phase::Idle, true, false),
            (Phase::Thinking, true, false),
            (Phase::Speaking, false, false),
            (Phase::Speaking, true, true),
        ] {
            assert_eq!(
                run(phase, audio, reduced, 0.8, 0.8),
                0.0,
                "{} {phase:?}",
                style.id
            );
        }
        // Back to idle after a burst of speech, the face comes to rest with the kick at 0.
        let mut face = OrbFace::new(
            &FaceInputs {
                style,
                ..FaceInputs::default()
            },
            0.0,
        );
        let speak = FaceInputs {
            style,
            phase: Phase::Speaking,
            output: 0.9,
            ..FaceInputs::default()
        };
        for k in 1..=30 {
            face.step(&speak, k as f64 * DT, res);
        }
        let idle = FaceInputs {
            style,
            ..FaceInputs::default()
        };
        let rest = (31..=900).find_map(|k| {
            let out = face.step(&idle, k as f64 * DT, res);
            out.settled.then_some(out.uniforms.param(at))
        });
        assert_eq!(rest, Some(0.0), "{} rests with no kick", style.id);
    }
}

/// Through every state change, mid-change interrupts included, no value a style reads jumps between two 60 Hz frames:
/// params and colours glide, integrated clocks only move forward at their rate. The kick is an attack by design and is
/// held by its own test. The Iris runs its own tweened drive; it is held by its own tests.
#[test]
fn wiring_no_value_pops_between_frames() {
    const DT: f64 = 1.0 / 60.0;
    let res = [64.0, 64.0];
    // Each phase held for a number of frames: full changes, then interrupts 6 frames into a change.
    let script: [(Phase, bool, usize); 12] = [
        (Phase::Idle, true, 30),
        (Phase::Listening, true, 90),
        (Phase::Thinking, true, 90),
        (Phase::Speaking, true, 90),
        (Phase::Idle, true, 90),
        (Phase::Speaking, true, 6),
        (Phase::Listening, true, 6),
        (Phase::Thinking, true, 6),
        (Phase::Armed, true, 6),
        (Phase::Speaking, true, 60),
        (Phase::Speaking, false, 60),
        (Phase::Listening, true, 60),
    ];
    let mut pops = Vec::new();
    for style in STYLES.iter().copied().filter(|s| !std::ptr::eq(*s, IRIS)) {
        let mut face = OrbFace::new(
            &FaceInputs {
                style,
                ..FaceInputs::default()
            },
            0.0,
        );
        let mut prev: Option<crate::Uniforms> = None;
        let mut k = 0usize;
        for (phase, audio, frames) in script {
            for _ in 0..frames {
                k += 1;
                let t = k as f64 * DT;
                let level = 0.5 + 0.3 * (t * 7.0).sin();
                let inputs = FaceInputs {
                    style,
                    phase,
                    audio_enabled: audio,
                    input: level,
                    output: level,
                    ..FaceInputs::default()
                };
                let u = face.step(&inputs, t, res).uniforms;
                if let Some(p) = prev {
                    for (i, def) in style.params.iter().enumerate() {
                        let d = u.param(i) - p.param(i);
                        let range = (def.max - def.min).abs().max(1e-3);
                        let jump = if def.integrate {
                            d < -1e-4 || d > def.max * 1.01 * DT as f32 + 1e-4
                        } else {
                            def.key != KICK
                                && !crate::trail::is_ledger(def.key)
                                && !crate::voice_shape::is_shape(def.key)
                                && d.abs() > 0.06 * range
                        };
                        if jump {
                            pops.push(format!("{} {} {:+.4} at frame {k}", style.id, def.key, d));
                        }
                    }
                    for i in 0..style.colors.len() {
                        let (a, b) = (u.color(i), p.color(i));
                        if a.iter().zip(b).any(|(x, y)| (x - y).abs() > 0.08) {
                            pops.push(format!("{} colour {i} at frame {k}", style.id));
                        }
                    }
                }
                prev = Some(u);
            }
        }
    }
    pops.truncate(20);
    assert!(pops.is_empty(), "values that jump between frames: {pops:?}");
}

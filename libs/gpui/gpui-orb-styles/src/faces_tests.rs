//! The faces' contract. A face is a style like an orb's, outside the orb registry, drawn in its own stage.

use super::*;
use crate::shutter::ShutterLayout;
use crate::{FaceInputs, OrbFace, OrbState, Phase, MAX_COLORS, MAX_PARAMS, STYLES};

/// Every face's whole shader through naga and to Metal, and it carries the face's entry point beside the orbs'.
#[test]
fn every_face_is_valid_wgsl_with_its_own_entry_point() {
    let mut failures = Vec::new();
    for face in FACES {
        let id = face.style.id;
        let source = face.style.wgsl();
        let module = match naga::front::wgsl::parse_str(&source) {
            Ok(m) => m,
            Err(e) => {
                failures.push(format!("{id}: {}", e.emit_to_string(&source)));
                continue;
            }
        };
        let info = match naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        {
            Ok(info) => info,
            Err(e) => {
                failures.push(format!("{id}: {}", e.emit_to_string(&source)));
                continue;
            }
        };
        for entry in ["vs", "fs", FACE_ENTRY] {
            assert!(
                module.entry_points.iter().any(|e| e.name == entry),
                "{id} has no entry point {entry}"
            );
        }
        assert_eq!(face.style.fragment_entry(), FACE_ENTRY, "{id}");
        if let Err(e) = naga::back::msl::write_string(
            &module,
            &info,
            &naga::back::msl::Options::default(),
            &naga::back::msl::PipelineOptions::default(),
        ) {
            failures.push(format!("{id}: to Metal: {e}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// An orb's shader is what it was: no face entry point, drawn through the prelude's `fs`.
#[test]
fn an_orb_keeps_the_preludes_entry_point() {
    for style in STYLES {
        assert_eq!(style.fragment_entry(), "fs", "{}", style.id);
        assert!(!style.wgsl().contains(FACE_ENTRY), "{}", style.id);
        assert_eq!(stage(style), Stage::Round, "{}", style.id);
        assert!(of(style).is_none(), "{}", style.id);
    }
}

/// The faces are the Glyph's, by its own `family/variant` words, each once, and never in the orb registry (a picker,
/// a voice verb and a remembered orb style go through `crate::find`, which must not meet one).
#[test]
fn the_faces_are_named_by_family_and_variant_and_are_not_orbs() {
    let ids: Vec<&str> = ids().collect();
    assert_eq!(
        ids,
        [
            "scanner/scanner",
            "scanner/led",
            "phonogram/line",
            "phonogram/bloom",
            "cast/seal",
            "cast/sigil",
            "cast/corona",
            "cast/hyphae",
            "cast/ascii"
        ]
    );
    for face in FACES {
        let id = face.style.id;
        let (family, variant) = id.split_once('/').expect("family/variant");
        assert!(
            ["scanner", "phonogram", "cast"].contains(&family) && !variant.is_empty(),
            "{id}"
        );
        assert!(crate::find(id).is_none(), "{id} is in the orb registry");
        assert!(crate::find_named(face.style.name).is_none(), "{id}");
        assert!(std::ptr::eq(find(id).unwrap(), face));
        assert!(std::ptr::eq(of(face.style).unwrap(), face));
        assert!(
            face.style.labs,
            "{id}: a face ships behind Labs until its owner says otherwise"
        );
    }
    assert!(find("classic").is_none() && find("scanner").is_none());
}

/// A face's schema fits the block, its presets name its own keys, and it has a look for each of the four states.
#[test]
fn every_face_schema_fits_and_has_four_states() {
    for face in FACES {
        let style = face.style;
        let id = style.id;
        assert!(style.params.len() <= MAX_PARAMS && style.colors.len() <= MAX_COLORS);
        for (i, p) in style.params.iter().enumerate() {
            assert_eq!(style.param_index(p.key), Some(i), "{id}: {} repeats", p.key);
            assert!(
                p.min <= p.default && p.default <= p.max,
                "{id}: {} default out of range",
                p.key
            );
        }
        for c in style.colors {
            assert!(crate::hex_rgb(c.default).is_some(), "{id}: {}", c.key);
        }
        for state in OrbState::ALL {
            let preset = style
                .presets
                .iter()
                .find(|p| p.state == state)
                .unwrap_or_else(|| panic!("{id}: no preset for {state:?}"));
            for (key, value) in preset.params {
                let def = style
                    .params
                    .iter()
                    .find(|p| p.key == *key)
                    .unwrap_or_else(|| panic!("{id}: preset names {key}"));
                assert!(
                    def.min <= *value && *value <= def.max,
                    "{id}: {key} = {value} out of range"
                );
            }
            for (key, hex) in preset.colors {
                assert!(
                    style.color_index(key).is_some() && crate::hex_rgb(hex).is_some(),
                    "{id}: {key}"
                );
            }
        }
    }
}

/// The mic-off shutter fills the face's own stage: the LED faces' rounded square, as it fills an orb's circle.
#[test]
fn the_shutter_fills_the_faces_stage() {
    for style in STYLES {
        assert_eq!(ShutterLayout::for_style(style), ShutterLayout::CLIP);
    }
    let scanner = find("scanner/scanner").unwrap();
    assert_eq!(scanner.stage, Stage::RoundedSquare(LED_CORNER));
    assert_eq!(
        ShutterLayout::for_style(scanner.style),
        ShutterLayout::rounded_square(LED_CORNER)
    );
    assert!(!ShutterLayout::for_style(scanner.style).round());
    assert!(crate::sleeps_behind_shutter(scanner.style));
    let bar = find("scanner/led").unwrap();
    assert_eq!(
        ShutterLayout::for_style(bar.style),
        ShutterLayout::rounded_square(BAR_CORNER)
    );
    assert!(crate::sleeps_behind_shutter(bar.style));
    // The SVG faces draw their own sleep (a grey drawing, the arm parked, the bud shut), as their page faces do: the
    // shutter never covers them, and each reads the mic off itself.
    for id in ["phonogram/line", "phonogram/bloom"] {
        let face = find(id).unwrap();
        assert_eq!(face.sleep, Sleep::Own, "{id}");
        assert!(!crate::sleeps_behind_shutter(face.style), "{id}");
        assert!(
            face.style.param_index(crate::face::MUTE).is_some()
                && face.style.frag.contains("P_mute()"),
            "{id}: a face that draws its own sleep reads the mic off"
        );
    }
    assert!(ShutterLayout::for_style(find("phonogram/bloom").unwrap().style).round());
}

/// A face rests at idle (no frames asked for), moves in every other state, and is one picture under Reduce Motion
/// whatever the clock.
#[test]
fn every_face_rests_at_idle_and_is_still_under_reduce_motion() {
    for face in FACES {
        let style = face.style;
        let at = |phase: Phase, reduced: bool| FaceInputs {
            style,
            phase,
            reduced_motion: reduced,
            ..FaceInputs::default()
        };
        let mut idle = OrbFace::new(&at(Phase::Idle, false), 0.0);
        let mut settled = false;
        for k in 1..=240 {
            settled = idle
                .step(&at(Phase::Idle, false), f64::from(k) / 60.0, [296.0, 296.0])
                .settled;
        }
        assert!(settled, "{}: idle does not rest", style.id);
        for phase in [Phase::Listening, Phase::Thinking] {
            let mut face = OrbFace::new(&at(Phase::Idle, false), 0.0);
            let mut out = face.step(&at(phase, false), 1.0 / 60.0, [296.0, 296.0]);
            for k in 2..=120 {
                out = face.step(&at(phase, false), f64::from(k) / 60.0, [296.0, 296.0]);
            }
            assert!(!out.settled, "{}: {phase:?} is at rest", style.id);
        }
        for phase in Phase::ALL {
            let inputs = FaceInputs {
                input: 0.6,
                output: 0.7,
                ..at(phase, true)
            };
            let first = OrbFace::new(&inputs, 0.0).step(&inputs, 0.0, [296.0, 296.0]);
            let mut later = OrbFace::new(&inputs, 3.0);
            later.step(&inputs, 3.0, [296.0, 296.0]);
            let second = later.step(&inputs, 7.5, [296.0, 296.0]);
            assert_eq!(
                first.uniforms, second.uniforms,
                "{}: {phase:?} reduced differs with the clock",
                style.id
            );
            assert!(second.settled, "{}: {phase:?} reduced rests", style.id);
        }
    }
}

/// The generated entry point clips to the stage it was asked for.
#[test]
fn the_entry_point_names_its_stage() {
    let square = entry_wgsl(Stage::RoundedSquare(0.24));
    assert!(square.contains("fn fs_face(") && square.contains("0.240000 * 2.0"));
    let round = entry_wgsl(Stage::Round);
    assert!(round.contains("length(uv) - 1.0"));
    assert_eq!(Stage::Round.corner_share(), 0.5);
    assert_eq!(Stage::RoundedSquare(0.9).corner_share(), 0.5);
}

/// On the GPU: a face fills its rounded square (the corners clear, the middle of each edge drawn) and an orb its
/// circle, as before.
#[cfg(feature = "wgpu")]
#[test]
fn a_face_is_clipped_to_its_stage_on_the_gpu() {
    use crate::alive_tests::gpu;
    use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};

    const SIDE: u32 = 296;
    let gpu = gpu();
    let alpha_at = |rgba: &[u8], x: u32, y: u32| rgba[((y * SIDE + x) * 4 + 3) as usize];
    for face in FACES {
        let inputs = FaceInputs {
            style: face.style,
            ..FaceInputs::default()
        };
        let mut drive = OrbFace::new(&inputs, 0.0);
        let u = drive
            .step(&inputs, 1.0 / 60.0, [SIDE as f32, SIDE as f32])
            .uniforms;
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, face.style);
        let rgba = picture(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE));
        let id = face.style.id;
        match face.stage {
            // A face with no ground of its own (Line: a drawing on nothing) has no edge to find.
            Stage::RoundedSquare(0.0) => {
                assert!(rgba.iter().skip(3).step_by(4).any(|a| *a == 255), "{id}");
            }
            Stage::RoundedSquare(share) => {
                assert_eq!(alpha_at(&rgba, 1, 1), 0, "{id}: the corner is drawn");
                assert_eq!(alpha_at(&rgba, SIDE - 2, SIDE - 2), 0, "{id}: the corner");
                // Just inside the corner's arc, on the diagonal.
                let r = share * SIDE as f32;
                let inside = (r - (r - 3.0) * std::f32::consts::FRAC_1_SQRT_2).ceil() as u32;
                assert_eq!(alpha_at(&rgba, inside, inside), 255, "{id}: inside the arc");
                for (x, y) in [
                    (SIDE / 2, 1),
                    (1, SIDE / 2),
                    (SIDE - 2, SIDE / 2),
                    (SIDE / 2, SIDE - 2),
                ] {
                    assert_eq!(alpha_at(&rgba, x, y), 255, "{id}: the edge at {x},{y}");
                }
            }
            Stage::Round => {
                assert_eq!(alpha_at(&rgba, 20, 20), 0, "{id}: outside the circle");
            }
        }
    }
}

/// The bloom's rest state draws a faint ring (the ring fades with the opening, and the armed state has none).
#[test]
fn the_blooms_rest_state_has_a_faint_ring() {
    let frag = find("phonogram/bloom").unwrap().style.frag;
    assert!(frag.contains("BL_RING"), "a ring at the rosette's reach");
    assert!(
        frag.contains("smoothstep(0.1, 0.45, reach)") && frag.contains("(1.0 - armed)"),
        "it is there at rest and goes as the petals open"
    );
}

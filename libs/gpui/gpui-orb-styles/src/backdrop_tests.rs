//! The backdrops' contract. Each scene compiles against the style contract with its own entry point, sits outside the
//! orb and face registries, drifts only while the orb is active, rests (0 frames) once the drift and the window's sway
//! settle, and draws one still under Reduce Motion. The GPU half draws every scene in both appearances.

use super::*;
use crate::{faces, OrbState};

/// Every scene's whole shader through naga and to Metal, with the backdrop's entry point beside the prelude's.
#[test]
fn every_backdrop_is_valid_wgsl_with_its_own_entry_point() {
    let mut failures = Vec::new();
    for backdrop in BACKDROPS {
        let id = backdrop.style.id;
        let source = backdrop.style.wgsl();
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
        for entry in ["vs", "fs", BACKDROP_ENTRY] {
            assert!(
                module.entry_points.iter().any(|e| e.name == entry),
                "{id} has no entry point {entry}"
            );
        }
        assert_eq!(backdrop.style.fragment_entry(), BACKDROP_ENTRY, "{id}");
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

/// The registry: Caustics, Aurora and Bloom first, in upstream's order, each by its id and its plain name, none of them
/// an orb or a face (a picker, a voice verb and a remembered orb style go through `crate::find`, which must not meet
/// one), every one on the shared schema and the shared half.
#[test]
fn the_backdrops_are_their_own_registry() {
    assert_eq!(ids().collect::<Vec<_>>(), ["aurora", "bloom", "caustics"]);
    for backdrop in BACKDROPS {
        let style = &backdrop.style;
        assert_eq!(style.id, format!("backdrop/{}", backdrop.id));
        assert!(
            crate::find(style.id).is_none(),
            "{} is not an orb",
            style.id
        );
        assert!(
            crate::find(backdrop.id).is_none(),
            "{} is not an orb",
            backdrop.id
        );
        assert!(faces::of(style).is_none(), "{} is not a face", style.id);
        assert!(std::ptr::eq(of(style).expect("a backdrop"), backdrop));
        assert!(std::ptr::eq(find(backdrop.id).unwrap(), backdrop));
        assert!(std::ptr::eq(find(style.id).unwrap(), backdrop));
        assert!(std::ptr::eq(
            find_named(&format!(" {} ", style.name.to_uppercase())).unwrap(),
            backdrop
        ));
        assert_eq!(style.provenance, Provenance::DesignLanguage(backdrop.id));
        assert!(style.labs, "a new look starts in Labs");
        assert_eq!(style.params, &PARAMS[..], "{}", style.id);
        let keys: Vec<&str> = style.colors.iter().map(|c| c.key).collect();
        assert_eq!(keys, COLOR_KEYS, "{}", style.id);
        assert!(
            style.frag.starts_with(common_wgsl()),
            "{} carries the shared half first",
            style.id
        );
        assert!(
            backdrop.period >= 20.0,
            "{}: slow, as a wallpaper is",
            style.id
        );
    }
    for style in crate::STYLES {
        assert!(of(style).is_none(), "{} is an orb", style.id);
        assert_eq!(style.fragment_entry(), "fs", "{}", style.id);
        assert!(!style.wgsl().contains(BACKDROP_ENTRY), "{}", style.id);
    }
    assert!(find("dunes").is_none(), "only the first three so far");
}

/// What each scene reads: the clock, the sway, the appearance, the ground and the hues; and it hashes through the
/// prelude, never with a float hash of its own.
#[test]
fn every_scene_reads_its_inputs_and_hashes_through_the_prelude() {
    for backdrop in BACKDROPS {
        let scene = &backdrop.style.frag[common_wgsl().len()..];
        for read in [
            "amb_sway()",
            "amb_dark()",
            "C_base()",
            "C_deep()",
            "amb_hue(",
        ] {
            assert!(scene.contains(read), "{} never reads {read}", backdrop.id);
        }
        assert!(
            scene.contains("amb_time()") || scene.contains("orbit("),
            "{} never reads the clock",
            backdrop.id
        );
        assert!(
            scene.contains("fn scene(p: vec2f) -> vec3f"),
            "{}",
            backdrop.id
        );
        for forbidden in ["43758", "fn hash", "params.", "fn fbm"] {
            assert!(
                !backdrop.style.frag.contains(forbidden),
                "{} carries {forbidden}",
                backdrop.id
            );
        }
    }
}

/// The light ground and the dark one differ, the hues do not; a host's palette wins.
#[test]
fn each_scene_has_a_palette_for_either_appearance() {
    for backdrop in BACKDROPS {
        let dark = backdrop.colors(true);
        let light = backdrop.colors(false);
        let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        assert!(lum(light.base) > lum(dark.base) + 0.4, "{}", backdrop.id);
        assert!(lum(light.deep) > lum(dark.deep) + 0.4, "{}", backdrop.id);
        assert_eq!(dark.hues, light.hues, "{}", backdrop.id);
        let mut drive = BackdropDrive::new(backdrop);
        let own = drive
            .step(&BackdropIn::default(), 0.0, [64.0, 64.0], 1.0)
            .uniforms;
        assert_eq!(own.param(1), 1.0, "dark by default");
        assert_eq!(own.color(0), dark.base);
        let mut theirs = dark;
        theirs.hues[0] = [1.0, 0.0, 0.0];
        let input = BackdropIn {
            dark: false,
            colors: Some(theirs),
            ..BackdropIn::default()
        };
        let host = drive.step(&input, 0.016, [64.0, 64.0], 1.0).uniforms;
        assert_eq!(host.param(1), 0.0);
        assert_eq!(host.color(2), [1.0, 0.0, 0.0]);
    }
}

fn run(
    drive: &mut BackdropDrive,
    input: &BackdropIn,
    from: usize,
    frames: usize,
) -> Vec<BackdropFrame> {
    (from..from + frames)
        .map(|i| drive.step(input, i as f64 / 60.0, [260.0, 260.0], 2.0))
        .collect()
}

/// The first test: an orb at rest asks for no frame of its backdrop, from the first frame on, and nothing moves.
#[test]
fn every_scene_rests_when_the_orb_rests() {
    for backdrop in BACKDROPS {
        let mut drive = BackdropDrive::new(backdrop);
        let frames = run(&mut drive, &BackdropIn::default(), 0, 120);
        assert!(
            frames.iter().all(|f| f.settled),
            "{}: at rest from the first frame",
            backdrop.id
        );
        assert!(
            frames.windows(2).all(|w| w[0].uniforms == w[1].uniforms),
            "{}: nothing moves",
            backdrop.id
        );
        assert_eq!(drive.cycle(), REST);
    }
    assert!(OrbState::Idle.rests(), "the orb's own rest is the cue");
}

/// While the orb is active the scene drifts on its own period; once the orb rests the drift eases to a stop within
/// two seconds and the scene holds where it is (0 frames).
#[test]
fn a_scene_drifts_while_the_orb_is_active_and_eases_to_a_stop() {
    let mut drive = BackdropDrive::new(&CAUSTICS);
    let active = BackdropIn {
        active: true,
        ..BackdropIn::default()
    };
    let moving = run(&mut drive, &active, 0, 240);
    assert!(
        moving[10..].iter().all(|f| !f.settled),
        "drifting is moving"
    );
    let drifted = drive.cycle() - REST;
    // Four seconds, less the second the drift takes to come up, on a 32 s cycle.
    assert!(
        drifted > 2.5 / 32.0 && drifted < 4.0 / 32.0,
        "drifted {drifted}"
    );
    let resting = run(&mut drive, &BackdropIn::default(), 240, 240);
    let stop = resting
        .iter()
        .position(|f| f.settled)
        .expect("it comes to rest");
    assert!(stop < 120, "at rest {stop} frames after the orb");
    assert!(resting[stop..].iter().all(|f| f.settled));
    assert!(resting[stop..]
        .windows(2)
        .all(|w| w[0].uniforms == w[1].uniforms));
    // The ease never jumps the clock: no frame advances it more than a frame of full drift.
    let steps: Vec<f32> = moving
        .iter()
        .chain(&resting)
        .map(|f| f.uniforms.param(0))
        .collect();
    let most = steps
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(most <= 1.0 / 60.0 / 32.0 + 1e-6, "a clock step of {most}");
}

/// Under Reduce Motion the clock goes back to the rest phase: turned off again, the scene drifts on from the still a
/// person saw rather than jumping to where the clock had got to.
#[test]
fn reduce_motion_puts_the_clock_back_at_rest() {
    let mut drive = BackdropDrive::new(&CAUSTICS);
    let active = BackdropIn {
        active: true,
        ..BackdropIn::default()
    };
    run(&mut drive, &active, 0, 240);
    assert!(drive.cycle() > REST + 0.05, "it drifted first");
    let still = BackdropIn {
        reduced_motion: true,
        ..active
    };
    let frame = drive.step(&still, 240.0 / 60.0, [260.0, 260.0], 2.0);
    assert_eq!(frame.uniforms.param(0), REST);
    assert_eq!(drive.cycle(), REST, "the clock waits at the still");
    let after = run(&mut drive, &BackdropIn::default(), 241, 2);
    assert!(
        after
            .iter()
            .all(|f| f.settled && f.uniforms.param(0) == REST),
        "no jump when it is turned off"
    );
}

/// A window shown again somewhere else: `reset_sway` lets go of where it was, so the scene does not swing for the
/// distance it travelled while hidden.
#[test]
fn a_reset_sway_forgets_where_the_window_was() {
    let mut drive = BackdropDrive::new(&BLOOM);
    let at = |x: f32| BackdropIn {
        origin: [x, 0.0],
        ..BackdropIn::default()
    };
    assert!(run(&mut drive, &at(0.0), 0, 2).iter().all(|f| f.settled));
    let mut swung = drive.clone();
    assert!(
        !run(&mut swung, &at(600.0), 2, 1)[0].settled,
        "without it, the move swings the scene"
    );
    drive.reset_sway();
    assert!(
        run(&mut drive, &at(600.0), 2, 1)[0].settled,
        "with it, the scene is where it belongs"
    );
}

/// The cycle wraps: upstream's scenes move by whole turns of it, so the loop is seamless.
#[test]
fn the_cycle_wraps_into_one_turn() {
    let mut drive = BackdropDrive::new(&AURORA);
    let active = BackdropIn {
        active: true,
        ..BackdropIn::default()
    };
    let frames = run(&mut drive, &active, 0, 60 * 50);
    assert!(frames
        .iter()
        .all(|f| (0.0..1.0).contains(&f.uniforms.param(0))));
    assert!(
        frames
            .windows(2)
            .any(|w| w[1].uniforms.param(0) < w[0].uniforms.param(0)),
        "it went round"
    );
}

/// Under Reduce Motion one still frame at the rest phase, no sway when the window moves, settled at once.
#[test]
fn reduce_motion_is_one_still_at_the_rest_phase() {
    for backdrop in BACKDROPS {
        let mut drive = BackdropDrive::new(backdrop);
        let mut input = BackdropIn {
            active: true,
            reduced_motion: true,
            ..BackdropIn::default()
        };
        for i in 0..60 {
            input.origin = [i as f32 * 20.0, 0.0];
            let f = drive.step(&input, i as f64 / 60.0, [260.0, 260.0], 2.0);
            assert!(f.settled, "{}", backdrop.id);
            assert!(f.uniforms.still());
            assert_eq!(f.uniforms.param(0), REST);
            assert_eq!([f.uniforms.param(2), f.uniforms.param(3)], [0.0, 0.0]);
        }
    }
}

/// The window-sway spring (upstream's test, kept): a moved window leaves the scene behind, which swings back and
/// settles in under ten seconds; the backdrop asks for frames while it swings, even with the orb at rest.
#[test]
fn a_moved_window_swings_the_scene_and_settles() {
    let mut drive = BackdropDrive::new(&BLOOM);
    let mut input = BackdropIn::default();
    assert!(run(&mut drive, &input, 0, 2).iter().all(|f| f.settled));
    input.origin = [80.0, 0.0];
    let swing = run(&mut drive, &input, 2, 600);
    assert!(!swing[0].settled, "the scene is left behind");
    assert!(swing[0].uniforms.param(2) < 0.0, "behind the move");
    assert!(swing[0].uniforms.param(2) >= -0.2, "never past the limit");
    let stop = swing.iter().position(|f| f.settled).expect("it settles");
    assert!(stop < 600, "settled after {stop} frames");
    assert_eq!(drive.cycle(), REST, "the sway alone never runs the clock");
}

/// A drag reported every fourth frame, 40 points at a time, as macOS can, swings the scene smoothly (upstream's test).
#[test]
fn a_window_moved_in_uneven_steps_swings_smoothly() {
    let mut sway = Sway::default();
    let mut places = Vec::new();
    for frame in 0..40 {
        sway.step(0.016, [40.0 * (frame / 4) as f32, 0.0], [1000.0, 600.0]);
        places.push(sway.offset([1000.0, 600.0])[0] * 600.0);
    }
    let jolt = places
        .windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .fold(0.0, f32::max);
    assert!(
        jolt < 8.0,
        "the scene's speed never changes by much at once: {jolt} pt"
    );
}

#[cfg(feature = "wgpu")]
#[path = "backdrop_gpu_tests.rs"]
mod gpu;

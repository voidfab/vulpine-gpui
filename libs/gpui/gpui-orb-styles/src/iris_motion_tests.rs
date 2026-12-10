//! The Iris live and quiet (listening, the mic on, nobody talking) moves from the first seconds, never pulses and never
//! breathes, and rests on a still frame at idle and under Reduce Motion. The measures are the motion kit
//! (crate::motion_kit); the bars are the original's, read on the look's own pixels and judged against its own two ends
//! (a frozen picture, correlation 1, and pictures 20 s and more apart) in place of a number picked beside the
//! measurement.
//!
//! The Iris is a lantern eye, a banked ember behind the blades: the lens holds dead centre while it listens, the
//! ember's light travels the fibres and walks the blades, and at idle, with the mic off and under Reduce Motion it
//! draws the bytes it drew before the change (src/fixtures/iris_before_motion/iris.wgsl is that shader).

use crate::alive_tests::{gpu, Gpu};
use crate::motion_kit::{
    best_turn, blob_change, correlation, deepest_period, light_steps, luma_grid, mean_light,
    together, Lattice,
};
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, OrbStyle, Phase, IRIS};

const SIDE: u32 = 128;
const HZ: f64 = 60.0;

/// A look under test: its id and the radius (px at 128) of its own moving pixels (the Iris: the lens inside the bezel's
/// lip, 51.5 px out).
#[derive(Clone, Copy)]
struct Look {
    id: &'static str,
    radius: f64,
}

const IRIS_LOOK: Look = Look {
    id: "iris",
    radius: 50.0,
};

fn quiet(style: &'static OrbStyle, phase: Phase) -> FaceInputs {
    FaceInputs {
        style,
        phase,
        audio_enabled: true,
        ..FaceInputs::default()
    }
}

/// The look from a second at rest at idle into quiet listening for `seconds`, a picture every `every` 60 Hz steps
/// from `from` seconds in, stepped as a host steps it.
fn film(gpu: &Gpu, look: Look, seconds: f64, from: f64, every: usize) -> Vec<Vec<u8>> {
    let style = find(look.id).expect("a registered look");
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let idle = quiet(style, Phase::Idle);
    let mut face = OrbFace::new(&idle, 0.0);
    let res = [SIDE as f32; 2];
    for k in 1..=HZ as usize {
        face.step(&idle, k as f64 / HZ, res);
    }
    let listening = quiet(style, Phase::Listening);
    let mut out = Vec::new();
    // as a host draws it: every display frame, or on the face's own slow step when it asks for one (the Iris's ember)
    let (mut due, mut held) = (0.0, None);
    for k in 0..=(seconds * HZ) as usize {
        let now = 1.0 + (k + 1) as f64 / HZ;
        if now + 1e-9 >= due || held.is_none() {
            held = Some(face.step(&listening, now, res).uniforms);
            due = now + face.slow_step().unwrap_or(0.0);
        }
        let u = held.expect("a step");
        if k >= (from * HZ) as usize && (k - (from * HZ) as usize).is_multiple_of(every) {
            out.push(picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &u,
                (SIDE, SIDE),
            ));
        }
    }
    out
}

fn moves_reshapes_and_is_no_pinwheel(look: Look) {
    let gpu = gpu();
    // 40 s of quiet listening, a picture every half second from half a second in (the state's colours cross-fade first)
    let frames = film(&gpu, look, 40.5, 0.5, 30);
    let lattice = Lattice::new(SIDE, look.radius);
    let lumas: Vec<Vec<f64>> = frames.iter().map(|f| luma_grid(f)).collect();
    let cells: Vec<Vec<f64>> = lumas.iter().map(|l| lattice.cells(l, 0.0)).collect();
    // the first two seconds: the blob-scale change from each second to the next, levels of 255 (the floor is 3)
    let early = (blob_change(&cells[0], &cells[2]) + blob_change(&cells[2], &cells[4])) / 2.0;
    let plain_at = |lag: usize| -> f64 {
        let pairs = cells.len() - lag;
        (0..pairs)
            .map(|k| correlation(&cells[k], &cells[k + lag]))
            .sum::<f64>()
            / pairs as f64
    };
    let turned_at = |lag: usize, every: usize| -> f64 {
        let ks: Vec<usize> = (0..cells.len() - lag).step_by(every).collect();
        ks.iter()
            .map(|&k| {
                best_turn(
                    &lattice,
                    &lumas[k],
                    &cells[k + lag],
                    30,
                    6.0_f64.to_radians(),
                )
            })
            .sum::<f64>()
            / ks.len() as f64
    };
    let (plain, turned) = (plain_at(6), turned_at(6, 2));
    let far = (plain_at(40) + plain_at(50) + plain_at(60)) / 3.0;
    let far_turned = (turned_at(40, 4) + turned_at(50, 4) + turned_at(60, 4)) / 3.0;
    let (ceiling, turned_ceiling) = ((1.0 + far) / 2.0, (1.0 + far_turned) / 2.0);
    eprintln!(
        "{} live and quiet: first 2 s {early:.2} levels a second at blob scale ({} cells); 3 s apart correlation {plain:.4} (unrelated {far:.4}, ceiling {ceiling:.4}); under the best turn {turned:.4} (unrelated {far_turned:.4}, ceiling {turned_ceiling:.4})",
        look.id,
        lattice.len()
    );
    assert!(
        early > 3.0,
        "{}: something to see in the first two seconds ({early:.2} levels a second at blob scale)",
        look.id
    );
    assert!(
        plain < ceiling,
        "{}: three seconds on, the picture is at least half way to an unrelated one ({plain:.4}, ceiling {ceiling:.4})",
        look.id
    );
    assert!(
        turned < turned_ceiling,
        "{}: no turn of the old picture gives the new one: no pinwheel ({turned:.4}, ceiling {turned_ceiling:.4})",
        look.id
    );
}

fn never_pulses_or_changes_size(look: Look) {
    let gpu = gpu();
    // 20 s, a picture every tenth of a second, from 2 s in
    let frames = film(&gpu, look, 22.0, 2.0, 6);
    let lattice = Lattice::new(SIDE, look.radius);
    let lumas: Vec<Vec<f64>> = frames.iter().map(|f| luma_grid(f)).collect();
    let lights: Vec<f64> = lumas
        .iter()
        .map(|l| mean_light(l, SIDE, look.radius))
        .collect();
    let covered: Vec<f64> = frames
        .iter()
        .map(|f| f.as_chunks::<4>().0.iter().filter(|p| p[3] >= 252).count() as f64)
        .collect();
    let (lo, hi) = covered
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    let size = (hi.sqrt() - lo.sqrt()) / hi.sqrt();
    let (step, wander) = light_steps(&lights);
    let cells: Vec<Vec<f64>> = lumas.iter().map(|l| lattice.cells(l, 0.0)).collect();
    let halves: Vec<f64> = cells
        .windows(6)
        .step_by(5)
        .filter_map(|w| together(&w[0], &w[5]))
        .collect();
    let together_ness = halves.iter().sum::<f64>() / halves.len().max(1) as f64;
    eprintln!(
        "{} live and quiet 20 s: size spread {:.3} %, largest step of the mean light a tenth of a second {:.3} %, wander {:.2} %, together-ness {together_ness:.3} over {} half seconds",
        look.id,
        size * 100.0,
        step * 100.0,
        wander * 100.0,
        halves.len()
    );
    assert!(
        size < 0.01,
        "{}: its outline holds ({:.3} %)",
        look.id,
        size * 100.0
    );
    assert!(
        step < 0.015,
        "{}: its mean light never jumps ({:.3} %)",
        look.id,
        step * 100.0
    );
    assert!(
        wander < 0.4,
        "{}: a backstop on the mean light's wander ({:.2} %)",
        look.id,
        wander * 100.0
    );
    assert!(
        !halves.is_empty() && together_ness < 0.33,
        "{}: it changes by moving light about, not by brightening together ({together_ness:.3})",
        look.id
    );
}

fn has_no_breath(look: Look) {
    let gpu = gpu();
    let frames = film(&gpu, look, 42.0, 2.0, 6);
    let lights: Vec<f64> = frames
        .iter()
        .map(|f| mean_light(&luma_grid(f), SIDE, look.radius))
        .collect();
    let (depth, at) = deepest_period(&lights, 10.0, 0.1, 1.0);
    let breathing: Vec<f64> = lights
        .iter()
        .enumerate()
        .map(|(i, v)| v * (1.0 + 0.10 * (std::f64::consts::TAU * i as f64 / 10.0 / 5.5).sin()))
        .collect();
    let (seen, seen_at) = deepest_period(&breathing, 10.0, 0.1, 1.0);
    eprintln!(
        "{} breath over 40 s: deepest periodic part {:.2} % of the mean at {at:.3} Hz; a 10 % breath every 5.5 s put on it reads {:.2} % at {seen_at:.3} Hz",
        look.id,
        depth * 100.0,
        seen * 100.0
    );
    assert!(
        seen > 0.08 && (seen_at - 1.0 / 5.5).abs() < 0.03,
        "{}: the measure sees a 10 % breath ({:.2} % at {seen_at:.3} Hz)",
        look.id,
        seen * 100.0
    );
    assert!(
        depth < 0.05,
        "{}: no breath: the deepest periodic part is {:.2} % of the mean at {at:.3} Hz",
        look.id,
        depth * 100.0
    );
}

/// Two pictures 2 s apart under `inputs` (after 4 s), and whether the face said it rests.
fn held(gpu: &Gpu, inputs: &FaceInputs) -> (Vec<u8>, Vec<u8>, bool) {
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, inputs.style);
    let mut face = OrbFace::new(inputs, 0.0);
    let res = [SIDE as f32; 2];
    let mut shots = Vec::new();
    let mut settled = false;
    for k in 1..=(6.0 * HZ) as usize {
        let out = face.step(inputs, k as f64 / HZ, res);
        settled = out.settled;
        if k == (4.0 * HZ) as usize || k == (6.0 * HZ) as usize {
            shots.push(picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &out.uniforms,
                (SIDE, SIDE),
            ));
        }
    }
    let later = shots.pop().expect("two shots");
    (shots.pop().expect("two shots"), later, settled)
}

fn rests_at_idle_and_under_reduce_motion(look: Look) {
    let gpu = gpu();
    let style = find(look.id).expect("a registered look");
    let (a, b, settled) = held(&gpu, &quiet(style, Phase::Idle));
    assert!(
        a == b && settled,
        "{}: at idle it rests on one frame",
        look.id
    );
    for phase in [Phase::Listening, Phase::Thinking, Phase::Speaking] {
        let (a, b, _) = held(
            &gpu,
            &FaceInputs {
                reduced_motion: true,
                ..quiet(style, phase)
            },
        );
        assert!(
            a == b,
            "{}: under Reduce Motion {} holds one frame",
            look.id,
            phase.word()
        );
    }
}

#[test]
fn iris_live_and_quiet_moves_within_two_seconds_reshapes_and_is_no_pinwheel() {
    moves_reshapes_and_is_no_pinwheel(IRIS_LOOK);
}

#[test]
fn iris_never_pulses_or_changes_size_over_20_s_live_and_quiet() {
    never_pulses_or_changes_size(IRIS_LOOK);
}

#[test]
fn iris_has_no_breath_in_its_mean_light_over_40_s_live_and_quiet() {
    has_no_breath(IRIS_LOOK);
}

#[test]
fn iris_rests_at_idle_and_under_reduce_motion() {
    rests_at_idle_and_under_reduce_motion(IRIS_LOOK);
}

/// The lens holds dead centre while it listens: the life is the ember's, never the gaze's, the blades' turn or the
/// opening's.
#[test]
fn iris_listening_quietly_holds_its_gaze_its_blades_and_its_opening() {
    let inputs = quiet(IRIS, Phase::Listening);
    let mut face = OrbFace::new(&quiet(IRIS, Phase::Idle), 0.0);
    let res = [SIDE as f32; 2];
    let read = |u: &crate::Uniforms, key: &str| u.param(IRIS.param_index(key).expect("a param"));
    let mut opens = Vec::new();
    let mut turn = None;
    for k in 1..=(12.0 * HZ) as usize {
        let u = face.step(&inputs, k as f64 / HZ, res).uniforms;
        if k < (2.0 * HZ) as usize {
            continue;
        }
        assert!(
            read(&u, "look_x") == 0.0 && read(&u, "look_y") == 0.0,
            "the gaze stays at the centre"
        );
        assert!(
            *turn.get_or_insert(read(&u, "rotation")) == read(&u, "rotation"),
            "the blades do not turn"
        );
        opens.push(read(&u, "open"));
    }
    let (lo, hi) = opens
        .iter()
        .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    assert!(hi - lo < 0.002, "the opening holds ({lo} to {hi})");
}

/// The identity proof (the kind): at idle, with the mic off, and under Reduce Motion in every state, the Iris draws the
/// bytes its shader drew before the change (the fixture). The control: listening with motion, the two differ.
#[test]
fn iris_at_rest_draws_the_bytes_it_drew_before_the_ember() {
    let gpu = gpu();
    let base: &'static OrbStyle = Box::leak(Box::new(OrbStyle {
        id: IRIS.id,
        label: IRIS.label,
        name: IRIS.name,
        note: IRIS.note,
        provenance: IRIS.provenance,
        labs: IRIS.labs,
        frag: include_str!("fixtures/iris_before_motion/iris.wgsl"),
        params: IRIS.params,
        colors: IRIS.colors,
        presets: IRIS.presets,
    }));
    let now = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, IRIS);
    let was = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, base);
    let pair = |inputs: FaceInputs| -> (Vec<u8>, Vec<u8>) {
        let mut face = OrbFace::new(&quiet(IRIS, Phase::Idle), 0.0);
        let res = [SIDE as f32; 2];
        let mut u = None;
        for k in 1..=(4.0 * HZ) as usize {
            u = Some(face.step(&inputs, k as f64 / HZ, res).uniforms);
        }
        let u = u.expect("a frame");
        (
            picture(&gpu.device, &gpu.queue, &now, &u, (SIDE, SIDE)),
            picture(&gpu.device, &gpu.queue, &was, &u, (SIDE, SIDE)),
        )
    };
    let (a, b) = pair(quiet(IRIS, Phase::Idle));
    assert!(a == b, "idle draws the base's bytes");
    let (a, b) = pair(FaceInputs {
        audio_enabled: false,
        ..quiet(IRIS, Phase::Idle)
    });
    assert!(a == b, "the mic off draws the base's bytes");
    for phase in [
        Phase::Idle,
        Phase::Listening,
        Phase::Thinking,
        Phase::Speaking,
    ] {
        let (a, b) = pair(FaceInputs {
            reduced_motion: true,
            ..quiet(IRIS, phase)
        });
        assert!(
            a == b,
            "under Reduce Motion {} draws the base's bytes",
            phase.word()
        );
    }
    let (a, b) = pair(quiet(IRIS, Phase::Listening));
    assert!(
        a != b,
        "the control: listening with motion, the ember shows"
    );
}

/// A pixel's relative luminance (sRGB to linear, Rec. 709 weights), as alive_tests reads a pop.
fn linear_light(p: &[u8; 4]) -> f64 {
    let lin = |b: u8| {
        let c = f64::from(b) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(p[0]) + 0.7152 * lin(p[1]) + 0.0722 * lin(p[2])
}

/// The ember must not turn a change of state into a pop. Through the script (alive_tests'
/// `the_iris_reticles_neither_pop_nor_flash_on_the_gpu`: idle, thinking with its saccades, speaking on a voice,
/// thinking, idle), the largest share of the lens whose luminance jumps by more than 0.1 in one frame is read for the
/// Iris and for its base shader under the same uniforms: the ember may add at most 0.05 of the lens to the base's worst
/// frame (it lies behind the blades and keeps its place and its scale when the eye glances and the aperture opens).
#[test]
fn iris_the_ember_adds_no_pop_to_a_change_of_state() {
    const WIDE: u32 = 256;
    let gpu = gpu();
    let base: &'static OrbStyle = Box::leak(Box::new(OrbStyle {
        id: IRIS.id,
        label: IRIS.label,
        name: IRIS.name,
        note: IRIS.note,
        provenance: IRIS.provenance,
        labs: IRIS.labs,
        frag: include_str!("fixtures/iris_before_motion/iris.wgsl"),
        params: IRIS.params,
        colors: IRIS.colors,
        presets: IRIS.presets,
    }));
    let renderers = [
        StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, IRIS),
        StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, base),
    ];
    let half = f64::from(WIDE) / 2.0;
    let inside: Vec<usize> = (0..(WIDE * WIDE) as usize)
        .filter(|i| {
            let (x, y) = (
                (i % WIDE as usize) as f64 + 0.5 - half,
                (i / WIDE as usize) as f64 + 0.5 - half,
            );
            (x * x + y * y).sqrt() < half * 0.9 * 51.0 / 57.0
        })
        .collect();
    let script = [
        (0.5, Phase::Idle),
        (4.0, Phase::Thinking),
        (1.5, Phase::Speaking),
        (1.0, Phase::Thinking),
        (1.0, Phase::Idle),
    ];
    let first = quiet(IRIS, Phase::Idle);
    let mut face = OrbFace::new(&first, 0.0);
    let mut t = 0.0;
    let mut previous: [Option<Vec<f64>>; 2] = [None, None];
    let mut worst = [0.0_f64; 2];
    for (seconds, phase) in script {
        for _ in 0..(seconds * HZ) as usize {
            t += 1.0 / HZ;
            let inputs = FaceInputs {
                phase,
                output: if phase == Phase::Speaking {
                    0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos()
                } else {
                    0.0
                },
                ..first
            };
            let u = face.step(&inputs, t, [WIDE as f32; 2]).uniforms;
            for (n, renderer) in renderers.iter().enumerate() {
                let frame = picture(&gpu.device, &gpu.queue, renderer, &u, (WIDE, WIDE));
                let px = frame.as_chunks::<4>().0;
                let light: Vec<f64> = inside.iter().map(|i| linear_light(&px[*i])).collect();
                if let Some(before) = &previous[n] {
                    let jumped = before
                        .iter()
                        .zip(&light)
                        .filter(|(a, b)| (*a - *b).abs() > 0.1)
                        .count();
                    worst[n] = worst[n].max(jumped as f64 / inside.len() as f64);
                }
                previous[n] = Some(light);
            }
        }
    }
    eprintln!(
        "iris through a search and its lock: the largest share of the lens jumping in a frame {:.4}, the base shader's {:.4}",
        worst[0], worst[1]
    );
    assert!(
        worst[0] < worst[1] + 0.05,
        "the ember adds a pop: {:.4} of the lens in a frame against the base's {:.4}",
        worst[0],
        worst[1]
    );
}

/// The ember's clock wraps (face::iris::ember::LOOP) and the wrap must not show: the fragment's noise loops along the
/// clock's axis, so a listening Iris drawn at a clock and at that clock a whole loop on is the same picture (within two
/// levels: the two clocks round differently in an f32).
#[test]
fn iris_the_embers_clock_wraps_without_a_seam() {
    let gpu = gpu();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, IRIS);
    let inputs = quiet(IRIS, Phase::Listening);
    let mut face = OrbFace::new(&quiet(IRIS, Phase::Idle), 0.0);
    let res = [SIDE as f32; 2];
    let mut u = None;
    for k in 1..=(3.0 * HZ) as usize {
        u = Some(face.step(&inputs, k as f64 / HZ, res).uniforms);
    }
    let mut u = u.expect("a frame");
    let clock = IRIS.param_index("fire_t").expect("fire_t");
    let (mut worst, mut differs) = (0u8, false);
    for at in [0.37_f32, 3.3, 640.2] {
        u.set_param(clock, at);
        let here = picture(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE));
        u.set_param(clock, at + crate::face::iris::ember::LOOP as f32);
        let there = picture(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE));
        u.set_param(clock, at + 1.0);
        differs |= here != picture(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE));
        worst = here
            .iter()
            .zip(&there)
            .map(|(a, b)| a.abs_diff(*b))
            .fold(worst, u8::max);
    }
    eprintln!(
        "iris a loop of the ember's clock apart: the largest channel difference {worst} of 255"
    );
    assert!(
        differs,
        "the control: one unit of the clock on, the picture differs"
    );
    assert!(worst <= 2, "a wrap of the clock shows ({worst} levels)");
}

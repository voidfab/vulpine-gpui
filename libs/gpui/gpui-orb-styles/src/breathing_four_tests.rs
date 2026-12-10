//! The breathing four, Orbital, Plasma, Cloud and Inkblot, held to what
//! made Mercury work. The quiet-room audit read them breathing 8 % to 21 % of their light while they listened in a
//! quiet room, and each lifted its light or its size on the voice. The measures are the (branch history), kept as they
//! were.
//!
//! Each is drawn headless on the GPU at 128 px and read with the shared kit ([`crate::motion_kit`]), on the look's own
//! pixels (the disc out to 56 px):
//!
//! - **quiet listening, 40 s from rest at idle, a picture every tenth of a second.** There is something to see in the
//!   first 2 s (the blob-scale change from one second to the next, the floor). The mean light has no periodic part
//!   between 0.1 and 1 Hz deeper than 5 % (the breath guard; a 10 % breath put on the same series must be read as one),
//!   never steps more than 1.5 % in a tenth of a second, and the picture changes by moving light about, not by
//!   brightening together. Judged against the shader's own two ends, a frozen picture (correlation 1) and pictures 20 s
//!   to 30 s apart (unrelated arrangements): 3 s apart it has gone at least half of the way, and no turn of the earlier
//!   picture gives the later one back (no pinwheel).
//! - **the voice never lifts the light or the size.** On the same clocks, a loud voice against a quiet one, listening
//!   and speaking: the mean light rises by at most 5 % and the body's area holds within 2 %.
//! - **idle holds one frame, and so does Reduce Motion.**

use crate::motion_kit::{
    best_turn, blob_change, correlation, deepest_period, light_steps, luma_grid, mean_light,
    together, Lattice,
};
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, OrbStyle, Phase, Uniforms};

const SIDE: u32 = 128;
const HZ: f64 = 60.0;
/// The circle the measures read (the orb's disc and its rim at 128 px).
const RADIUS: f64 = 56.0;
/// The floor of visible motion at blob scale, levels of 255 from one second to the next.
const FLOOR: f64 = 3.0;
/// The breath guard: the deepest periodic part of the mean light between 0.1 and 1 Hz, a share of the mean.
const BREATH: f64 = 0.05;
/// The largest step of the mean light in a tenth of a second (Mercury's bar).
const STEP: f64 = 0.015;
/// Together-ness half a second apart (1 a pure pulse; Mercury's bar).
const TOGETHER: f64 = 0.33;
/// How far a loud voice may lift the mean light over a quiet one.
const LIFT: f64 = 0.05;
/// How far a loud voice may change the body's area.
const AREA: f64 = 0.02;

const FOUR: [&str; 4] = ["orbital", "plasma", "cloud", "inkblot"];

fn look(id: &str) -> &'static OrbStyle {
    find(id).expect("a registered look")
}

/// The face's uniforms after `seconds` in `inputs`, from rest at idle for a second.
fn settled(style: &'static OrbStyle, inputs: FaceInputs, seconds: f64) -> Uniforms {
    let idle = FaceInputs {
        style,
        phase: Phase::Idle,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&idle, 0.0);
    let res = [SIDE as f32; 2];
    let mut k = 0usize;
    for _ in 0..HZ as usize {
        k += 1;
        face.step(&idle, k as f64 / HZ, res);
    }
    let mut u = Uniforms::default();
    for _ in 0..(seconds * HZ) as usize {
        k += 1;
        u = face.step(&inputs, k as f64 / HZ, res).uniforms;
    }
    u
}

/// `u` on `reference`'s clocks: the ambient and flow clocks and every integrated rate (as `alive_tests` holds two
/// frames to one moment).
fn on_clocks_of(style: &OrbStyle, reference: &Uniforms, u: &Uniforms) -> Uniforms {
    let mut out = *u;
    let [time, anim, _, _] = reference.clocks_and_levels();
    out.set_clocks(time, anim);
    for (i, p) in style.params.iter().enumerate() {
        if p.integrate {
            out.set_param(i, reference.param(i));
        }
    }
    out
}

/// The share of the picture's pixels that are covered (alpha at least a half).
fn area(rgba: &[u8]) -> f64 {
    let covered = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] >= 128)
        .count();
    covered as f64 / (rgba.len() / 4) as f64
}

fn light(rgba: &[u8]) -> f64 {
    mean_light(&luma_grid(rgba), SIDE, RADIUS)
}

/// One look's quiet-room reading.
struct Quiet {
    early: f64,
    corr: f64,
    ceiling: f64,
    turned: f64,
    turned_ceiling: f64,
    together: f64,
    step: f64,
    breath: f64,
    breath_hz: f64,
    control: f64,
    control_hz: f64,
    wander: f64,
    area_spread: f64,
}

fn quiet(gpu: &crate::alive_tests::Gpu, style: &'static OrbStyle) -> Quiet {
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let idle = FaceInputs {
        style,
        phase: Phase::Idle,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let listening = FaceInputs {
        phase: Phase::Listening,
        ..idle
    };
    let mut face = OrbFace::new(&idle, 0.0);
    let res = [SIDE as f32; 2];
    let mut k = 0usize;
    for _ in 0..HZ as usize {
        k += 1;
        face.step(&idle, k as f64 / HZ, res);
    }
    let seconds = 40usize;
    let mut pictures = Vec::new();
    for j in 0..=seconds * HZ as usize {
        k += 1;
        let u = face.step(&listening, k as f64 / HZ, res).uniforms;
        if j % 6 == 0 {
            pictures.push(picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &u,
                (SIDE, SIDE),
            ));
        }
    }
    let lattice = Lattice::new(SIDE, RADIUS);
    let lumas: Vec<Vec<f64>> = pictures.iter().map(|p| luma_grid(p)).collect();
    let cells: Vec<Vec<f64>> = lumas.iter().map(|l| lattice.cells(l, 0.0)).collect();
    // the first 2 s, from half a second in (the state's colours have cross-faded): two one-second steps
    let early = (blob_change(&cells[5], &cells[15]) + blob_change(&cells[15], &cells[25])) / 2.0;
    let plain = |lag: usize| -> f64 {
        let pairs: Vec<usize> = (20..cells.len() - lag).step_by(5).collect();
        pairs
            .iter()
            .map(|&a| correlation(&cells[a], &cells[a + lag]))
            .sum::<f64>()
            / pairs.len() as f64
    };
    let turned = |lag: usize, every: usize| -> f64 {
        let pairs: Vec<usize> = (20..cells.len() - lag).step_by(every).collect();
        pairs
            .iter()
            .map(|&a| {
                best_turn(
                    &lattice,
                    &lumas[a],
                    &cells[a + lag],
                    30,
                    6.0_f64.to_radians(),
                )
            })
            .sum::<f64>()
            / pairs.len() as f64
    };
    let far = (plain(200) + plain(250) + plain(300)) / 3.0;
    let far_turned = (turned(200, 40) + turned(250, 40) + turned(300, 40)) / 3.0;
    let halves: Vec<f64> = (20..cells.len() - 5)
        .step_by(5)
        .filter_map(|a| together(&cells[a], &cells[a + 5]))
        .collect();
    let lights: Vec<f64> = lumas[20..]
        .iter()
        .map(|l| mean_light(l, SIDE, RADIUS))
        .collect();
    let (step, wander) = light_steps(&lights);
    let (breath, breath_hz) = deepest_period(&lights, 10.0, 0.1, 1.0);
    // the control: a 10 % breath every 5.5 s put on the same series must be read, at its own rate
    let breathing: Vec<f64> = lights
        .iter()
        .enumerate()
        .map(|(i, v)| v * (1.0 + 0.10 * (std::f64::consts::TAU * i as f64 / 10.0 / 5.5).sin()))
        .collect();
    let (control, control_hz) = deepest_period(&breathing, 10.0, 0.1, 1.0);
    let areas: Vec<f64> = pictures[20..].iter().map(|p| area(p)).collect();
    let (lo, hi) = areas
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    Quiet {
        early,
        corr: plain(30),
        ceiling: (1.0 + far) / 2.0,
        turned: turned(30, 20),
        turned_ceiling: (1.0 + far_turned) / 2.0,
        together: halves.iter().sum::<f64>() / halves.len().max(1) as f64,
        step,
        breath,
        breath_hz,
        control,
        control_hz,
        wander,
        area_spread: (hi - lo) / ((hi + lo) / 2.0),
    }
}

/// Live and quiet for 40 s, each of the four moves from the first seconds, reshapes against its own frozen and
/// unrelated ends, is no pinwheel, and neither breathes, steps nor pulses.
#[test]
fn the_four_reshape_in_a_quiet_room_and_never_breathe() {
    let gpu = crate::alive_tests::gpu();
    let mut faults = Vec::new();
    for id in FOUR {
        let q = quiet(&gpu, look(id));
        eprintln!(
            "{id} live and quiet 40 s: first 2 s {:.2} levels a second at blob scale; 3 s apart correlation {:.3} (ceiling {:.3}); under the best turn {:.3} (ceiling {:.3}); together-ness {:.3}; largest step a tenth of a second {:.2} %; breath {:.2} % at {:.3} Hz (the control reads {:.2} % at {:.3} Hz); wander {:.1} %; area spread {:.2} %",
            q.early,
            q.corr,
            q.ceiling,
            q.turned,
            q.turned_ceiling,
            q.together,
            q.step * 100.0,
            q.breath * 100.0,
            q.breath_hz,
            q.control * 100.0,
            q.control_hz,
            q.wander * 100.0,
            q.area_spread * 100.0
        );
        let mut say = |fault: bool, what: String| {
            if fault {
                faults.push(format!("{id}: {what}"));
            }
        };
        // the guard must see the fault it guards against: with a 10 % breath put on this look's own series the
        // measure reads at least 8 % (at the breath's rate, or at the look's own if that is deeper still)
        say(
            q.control < 0.08,
            format!(
                "the measure misses a 10 % breath ({:.2} % at {:.3} Hz)",
                q.control * 100.0,
                q.control_hz
            ),
        );
        say(
            q.early < FLOOR,
            format!(
                "near still in the first 2 s ({:.2} levels a second)",
                q.early
            ),
        );
        say(
            q.corr >= q.ceiling,
            format!(
                "3 s on it is not half way to an unrelated picture ({:.3}, ceiling {:.3})",
                q.corr, q.ceiling
            ),
        );
        say(
            q.turned >= q.turned_ceiling,
            format!(
                "a turn gives the old picture back: a pinwheel ({:.3}, ceiling {:.3})",
                q.turned, q.turned_ceiling
            ),
        );
        say(
            q.breath >= BREATH,
            format!(
                "it breathes ({:.2} % at {:.3} Hz)",
                q.breath * 100.0,
                q.breath_hz
            ),
        );
        say(
            q.step >= STEP,
            format!(
                "its light steps ({:.2} % in a tenth of a second)",
                q.step * 100.0
            ),
        );
        say(
            q.together >= TOGETHER,
            format!("it brightens together ({:.3})", q.together),
        );
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// On the same clocks a loud voice against a quiet one, listening and speaking: the light does not rise and the body
/// does not grow.
#[test]
fn the_voice_never_lifts_the_fours_light_or_size() {
    let gpu = crate::alive_tests::gpu();
    let mut faults = Vec::new();
    for id in FOUR {
        let style = look(id);
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let at = |phase: Phase, input: f64, output: f64| FaceInputs {
            style,
            phase,
            audio_enabled: true,
            input,
            output,
            ..FaceInputs::default()
        };
        for (word, quiet_in, loud_in) in [
            (
                "listening",
                at(Phase::Listening, 0.0, 0.0),
                at(Phase::Listening, 0.9, 0.0),
            ),
            (
                "speaking",
                at(Phase::Speaking, 0.0, 0.1),
                at(Phase::Speaking, 0.0, 0.9),
            ),
        ] {
            let quiet_u = settled(style, quiet_in, 3.0);
            let loud_u = on_clocks_of(style, &quiet_u, &settled(style, loud_in, 3.0));
            let a = picture(&gpu.device, &gpu.queue, &renderer, &quiet_u, (SIDE, SIDE));
            let b = picture(&gpu.device, &gpu.queue, &renderer, &loud_u, (SIDE, SIDE));
            let lift = light(&b) / light(&a) - 1.0;
            let grown = area(&b) / area(&a) - 1.0;
            eprintln!(
                "{id} {word}: a loud voice moves the mean light by {:+.2} % and the body's area by {:+.2} %",
                lift * 100.0,
                grown * 100.0
            );
            if lift > LIFT {
                faults.push(format!(
                    "{id} {word}: the voice lifts the light ({:+.2} %)",
                    lift * 100.0
                ));
            }
            if grown.abs() > AREA {
                faults.push(format!(
                    "{id} {word}: the voice changes the size ({:+.2} %)",
                    grown * 100.0
                ));
            }
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// Idle holds one frame (the face reports rest) and quiet listening under Reduce Motion is one still.
#[test]
fn the_four_rest_at_idle_and_under_reduce_motion() {
    let gpu = crate::alive_tests::gpu();
    let res = [SIDE as f32; 2];
    for id in FOUR {
        let style = look(id);
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let idle = FaceInputs {
            style,
            phase: Phase::Idle,
            audio_enabled: true,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&idle, 0.0);
        let (mut shots, mut rested) = (Vec::new(), false);
        for k in 1..=(6.0 * HZ) as usize {
            let out = face.step(&idle, k as f64 / HZ, res);
            if k == (4.0 * HZ) as usize || k == (6.0 * HZ) as usize {
                shots.push(picture(
                    &gpu.device,
                    &gpu.queue,
                    &renderer,
                    &out.uniforms,
                    (SIDE, SIDE),
                ));
                rested = out.settled;
            }
        }
        assert!(rested && shots[0] == shots[1], "{id}: idle holds one frame");
        let reduced = FaceInputs {
            phase: Phase::Listening,
            reduced_motion: true,
            ..idle
        };
        let mut face = OrbFace::new(&reduced, 0.0);
        let mut shots = Vec::new();
        for k in 1..=(6.0 * HZ) as usize {
            let u = face.step(&reduced, k as f64 / HZ, res).uniforms;
            if k == (3.0 * HZ) as usize || k == (6.0 * HZ) as usize {
                shots.push(picture(
                    &gpu.device,
                    &gpu.queue,
                    &renderer,
                    &u,
                    (SIDE, SIDE),
                ));
            }
        }
        assert!(shots[0] == shots[1], "{id}: Reduce Motion holds one frame");
    }
}

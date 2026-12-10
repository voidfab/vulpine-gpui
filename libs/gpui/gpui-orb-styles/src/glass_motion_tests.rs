//! Glass on the Mercury method, read with the kit ([`crate::motion_kit`]) off pictures drawn headless at 128 px.
//!
//! - a voice changes what the light inside does, never how much there is or how big the ball is: over a spoken phrase
//!   the loud pictures are no brighter than the quiet ones, and the ball covers the same pixels in every one;
//! - live and quiet (listening, the mic on, nobody talking) the light moves from place to place and never swings as a
//!   whole: no step, no pulse, no breath between 0.1 and 1 Hz (the control puts a breath on the series and reads it);
//! - it reshapes at blob scale from the first two seconds, judged against the shader's own two ends (a frozen picture
//!   and pictures 20 s and more apart), and no turn of the old picture gives the new one (the studio the ball bent
//!   used to turn round it: a pinwheel);
//! - at Idle and under Reduce Motion it holds one frame.

use crate::motion_kit::{
    best_turn, blob_change, correlation, deepest_period, light_steps, luma_grid, mean_light,
    together, Lattice,
};
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, Phase};

const SIDE: u32 = 128;
const HZ: f64 = 60.0;
/// The circle the measures read: the ball ends 57.6 px out at 128 px; its last ring (the rim's reflection) is left out.
const RADIUS: f64 = 54.0;

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(out) = future.as_mut().poll(&mut cx) {
            return out;
        }
        std::thread::yield_now();
    }
}

struct Rig {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: StyleRenderer,
}

fn rig() -> Rig {
    let style = find("glass").expect("glass");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("an adapter");
    let (device, queue) =
        block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
    let renderer = StyleRenderer::new(&device, &queue, PICTURE_FORMAT, style);
    Rig {
        device,
        queue,
        renderer,
    }
}

/// A speech-shaped level `t` seconds in (look_film's replayed curve: syllables in phrases with gaps).
fn speech(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    let phrase = 0.6 + 0.4 * (t * 0.9).sin().abs();
    let gap = if (t * 0.55).fract() > 0.82 { 0.15 } else { 1.0 };
    syllable * phrase * gap
}

/// Glass live in `phase` for `seconds`, a picture every `every` frames from `skip` seconds in; `level` is the
/// voice at a time (the mic's while listening, the agent's while speaking). Each picture comes with its level.
fn shoot(
    rig: &Rig,
    phase: Phase,
    reduced_motion: bool,
    seconds: f64,
    skip: f64,
    every: usize,
    level: impl Fn(f64) -> f64,
) -> Vec<(f64, Vec<u8>)> {
    let style = find("glass").expect("glass");
    let mut inputs = FaceInputs {
        style,
        phase,
        audio_enabled: true,
        reduced_motion,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let mut shots = Vec::new();
    for k in 1..=(seconds * HZ) as usize {
        let now = k as f64 / HZ;
        let v = level(now);
        inputs.input = if phase == Phase::Listening { v } else { 0.0 };
        inputs.output = if phase == Phase::Speaking { v } else { 0.0 };
        let u = face.step(&inputs, now, [SIDE as f32; 2]).uniforms;
        if now >= skip && k % every == 0 {
            shots.push((
                v,
                picture(&rig.device, &rig.queue, &rig.renderer, &u, (SIDE, SIDE)),
            ));
        }
    }
    shots
}

fn covered(rgba: &[u8]) -> usize {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] >= 128)
        .count()
}

fn light(rgba: &[u8]) -> f64 {
    mean_light(&luma_grid(rgba), SIDE, RADIUS)
}

/// The voice shapes the light inside and never lifts it: over 12 s of a spoken phrase (listening to it, then speaking
/// it) the loudest third of the pictures is within 3 % of the quietest third in mean light, and the ball covers the
/// same pixels in every picture (no swell).
#[test]
fn a_voice_never_lifts_the_glass_light_or_swells_the_ball() {
    let rig = rig();
    for phase in [Phase::Listening, Phase::Speaking] {
        let mut shots = shoot(&rig, phase, false, 14.0, 2.0, 3, speech);
        let sizes: Vec<usize> = shots.iter().map(|(_, p)| covered(p)).collect();
        let (lo, hi) = (
            *sizes.iter().min().expect("pictures"),
            *sizes.iter().max().expect("pictures"),
        );
        shots.sort_by(|a, b| a.0.total_cmp(&b.0));
        let third = shots.len() / 3;
        let mean = |part: &[(f64, Vec<u8>)]| {
            part.iter().map(|(_, p)| light(p)).sum::<f64>() / part.len() as f64
        };
        let (quiet, loud) = (mean(&shots[..third]), mean(&shots[shots.len() - third..]));
        let lift = (loud - quiet) / quiet;
        eprintln!(
            "glass {phase:?} over a spoken phrase: quiet third {quiet:.2}, loud third {loud:.2} ({:+.2} %); covered pixels {lo} to {hi}",
            lift * 100.0
        );
        assert!(
            lift.abs() < 0.03,
            "{phase:?}: a voice does not lift or dim the light ({:+.2} %)",
            lift * 100.0
        );
        assert!(
            (hi - lo) as f64 <= 0.002 * lo as f64,
            "{phase:?}: the ball never swells ({lo} to {hi} pixels)"
        );
    }
}

/// Live and quiet for 40 s: no step in the mean light (under 1.5 % in a tenth of a second), light moved about and not
/// lifted together (together-ness under a third), and no breath: the deepest periodic part of the mean light between
/// 0.1 and 1 Hz is under 5 % (the control reads a 10 % breath every 5 s put on the same series: a whole number of
/// breaths in the run, so the measure reads it at its own depth).
#[test]
fn glass_live_and_quiet_never_steps_pulses_or_breathes() {
    let rig = rig();
    let shots = shoot(&rig, Phase::Listening, false, 42.0, 2.0, 6, |_| 0.0);
    let lights: Vec<f64> = shots.iter().map(|(_, p)| light(p)).collect();
    let (step, wander) = light_steps(&lights);
    let lattice = Lattice::new(SIDE, RADIUS);
    let cells: Vec<Vec<f64>> = shots
        .iter()
        .step_by(5)
        .map(|(_, p)| lattice.cells(&luma_grid(p), 0.0))
        .collect();
    let pairs: Vec<f64> = cells
        .windows(2)
        .filter_map(|w| together(&w[0], &w[1]))
        .collect();
    let together = pairs.iter().sum::<f64>() / pairs.len().max(1) as f64;
    let (depth, at) = deepest_period(&lights, 10.0, 0.1, 1.0);
    let breathing: Vec<f64> = lights
        .iter()
        .enumerate()
        .map(|(i, v)| v * (1.0 + 0.10 * (std::f64::consts::TAU * i as f64 / 10.0 / 5.0).sin()))
        .collect();
    let (seen, seen_at) = deepest_period(&breathing, 10.0, 0.1, 1.0);
    eprintln!(
        "glass live and quiet 40 s: largest step a tenth of a second {:.2} %, wander {:.1} %, together-ness {together:.3} over {} half seconds, deepest periodic part {:.2} % at {at:.3} Hz (a 10 % breath put on it reads {:.2} % at {seen_at:.3} Hz)",
        step * 100.0,
        wander * 100.0,
        pairs.len(),
        depth * 100.0,
        seen * 100.0
    );
    assert!(
        seen > 0.08 && (seen_at - 1.0 / 5.0).abs() < 0.03,
        "the measure sees a 10 % breath every 5 s ({:.2} % at {seen_at:.3} Hz)",
        seen * 100.0
    );
    assert!(
        !pairs.is_empty(),
        "the picture changes from half second to half second"
    );
    assert!(step < 0.015, "no step ({:.2} %)", step * 100.0);
    assert!(
        together < 0.33,
        "light moves about, it is not lifted together ({together:.3})"
    );
    assert!(
        depth < 0.05,
        "no breath: {:.2} % at {at:.3} Hz",
        depth * 100.0
    );
    assert!(
        wander < 0.4,
        "a backstop on the light's whole wander ({:.1} %)",
        wander * 100.0
    );
}

/// From the first frame of quiet listening, 40 s, a picture every half second: in the first two seconds a tenth of
/// the light has moved at blob scale; three seconds apart the picture is at least half way from a frozen one
/// (correlation 1) to an unrelated one (pictures 20 s to 30 s apart); and under the best turn of the earlier picture
/// (every 6 degrees, half a circle each way) it is still half way to what the best turn gives unrelated pictures.
#[test]
fn glass_reshapes_from_the_first_seconds_and_is_no_pinwheel() {
    let rig = rig();
    let shots = shoot(&rig, Phase::Listening, false, 40.5, 0.0, 30, |_| 0.0);
    let lattice = Lattice::new(SIDE, RADIUS);
    let lumas: Vec<Vec<f64>> = shots.iter().map(|(_, p)| luma_grid(p)).collect();
    let cells: Vec<Vec<f64>> = lumas.iter().map(|l| lattice.cells(l, 0.0)).collect();
    let mean = cells[1].iter().sum::<f64>() / cells[1].len() as f64;
    // half a second in (the state's colours have cross-faded) to two and a half
    let early = blob_change(&cells[1], &cells[5]) / mean;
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
        "glass reshaping: first 2 s moved {:.1} % of the light at blob scale; 3 s apart correlation {plain:.3} (unrelated {far:.3}, ceiling {ceiling:.3}); under the best turn {turned:.3} (unrelated {far_turned:.3}, ceiling {turned_ceiling:.3})",
        early * 100.0
    );
    assert!(
        early > 0.10,
        "something to see in the first two seconds ({:.1} %)",
        early * 100.0
    );
    assert!(
        plain < ceiling,
        "three seconds on it is half way to an unrelated picture ({plain:.3}, ceiling {ceiling:.3})"
    );
    assert!(
        turned < turned_ceiling,
        "no turn of the old picture gives the new one ({turned:.3}, ceiling {turned_ceiling:.3})"
    );
}

#[test]
fn glass_at_idle_and_under_reduce_motion_holds_one_frame() {
    let rig = rig();
    let idle = shoot(&rig, Phase::Idle, false, 6.0, 4.0, 60, |_| 0.0);
    assert!(idle[0].1 == idle[1].1, "a resting orb holds its frame");
    let reduced = shoot(&rig, Phase::Listening, true, 6.0, 3.0, 90, |_| 0.0);
    assert!(
        reduced[0].1 == reduced[1].1,
        "under Reduce Motion it holds one frame"
    );
}

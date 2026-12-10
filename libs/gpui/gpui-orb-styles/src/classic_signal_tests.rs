//! The two looks keep their own idea and gain light and life, and neither pulses. What these hold, on the GPU at 128
//! px, through the face every host steps:
//!
//! - **a voice never lifts their light or their size**: listening to a voice and speaking a reply, the mean light and
//!   the covered pixels stay within a few per cent of the same state in silence, and the light does not follow the
//!   level (the voice changes speed, shape and detail);
//! - **thinking never breathes**: over 20 s the mean light has no periodic part between 0.1 and 1 Hz deeper than 5 %
//!   (the guard; the classic disc's thinking was a 2.8 s breath of a fifth of its light);
//! - **quiet listening moves and never pulses**: the reading ([`crate::quiet_motion_tests::read`]) over the floor in
//!   the first 2 s and over 20 s, together-ness under a third, the largest step under the bar, no breath, idle one
//!   frame; and the picture 3 s later is nearer an unrelated picture of the same look than a frozen one, as drawn and
//!   under the best turn (the ceilings are read from the look's own two ends: a frozen picture, correlation 1, and
//!   pictures 10 s and more apart).

use crate::motion_kit::{best_turn, correlation, deepest_period, luma_grid, mean_light, Lattice};
use crate::quiet_motion_tests::{quiet_pictures, read, FLOOR, STEP_BAR};
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, OrbStyle, Phase};

const SIDE: u32 = 128;
const HZ: f64 = 60.0;
const RADIUS: f64 = 56.0;
const LOOKS: [&str; 2] = ["classic", "signal"];

/// A speech-shaped level `t` seconds in (style_clip's replayed curve; numbers, never audio).
fn reply(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    let phrase = 0.6 + 0.4 * (t * 0.9).sin().abs();
    let gap = if (t * 0.55).fract() > 0.82 { 0.15 } else { 1.0 };
    syllable * phrase * gap
}

/// `style` from a second at rest into `phase`: `settle` seconds unread, then a picture every tenth of a second for
/// `seconds`, with the level each picture was drawn on (the mic's while listening, the reply's while speaking; 0 when
/// `voiced` is off).
fn run(
    gpu: &crate::alive_tests::Gpu,
    style: &'static OrbStyle,
    phase: Phase,
    voiced: bool,
    settle: f64,
    seconds: f64,
) -> Vec<(Vec<u8>, f64)> {
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let mut inputs = FaceInputs {
        style,
        phase: Phase::Idle,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let res = [SIDE as f32; 2];
    let mut out = Vec::new();
    let total = ((1.0 + settle + seconds) * HZ) as usize;
    for k in 1..=total {
        let now = k as f64 / HZ;
        let level = if voiced && now > 1.0 { reply(now) } else { 0.0 };
        if now > 1.0 {
            inputs.phase = phase;
            inputs.input = if phase == Phase::Listening {
                0.9 * level
            } else {
                0.0
            };
            inputs.output = if phase == Phase::Speaking { level } else { 0.0 };
        }
        let u = face.step(&inputs, now, res).uniforms;
        if now > 1.0 + settle && k % 6 == 0 {
            out.push((
                picture(&gpu.device, &gpu.queue, &renderer, &u, (SIDE, SIDE)),
                level,
            ));
        }
    }
    out
}

fn light(rgba: &[u8]) -> f64 {
    mean_light(&luma_grid(rgba), SIDE, RADIUS)
}

fn covered(rgba: &[u8]) -> f64 {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] >= 128)
        .count() as f64
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len().max(1) as f64
}

/// The share of the mean light that follows the level: the least-squares slope of light on level, times the level's
/// range, over the mean light.
fn follows(lights: &[f64], levels: &[f64]) -> f64 {
    let (ml, mv) = (mean(lights), mean(levels));
    let (mut cov, mut var) = (0.0, 0.0);
    for (l, v) in lights.iter().zip(levels) {
        cov += (l - ml) * (v - mv);
        var += (v - mv) * (v - mv);
    }
    if var < 1e-9 {
        return 0.0;
    }
    let (lo, hi) = levels
        .iter()
        .fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    (cov / var * (hi - lo) / ml).abs()
}

#[test]
fn a_voice_never_lifts_their_light_or_their_size() {
    let gpu = crate::alive_tests::gpu();
    let mut lifted = Vec::new();
    for id in LOOKS {
        let style = find(id).expect("a registered look");
        for (word, phase) in [
            ("listening", Phase::Listening),
            ("speaking", Phase::Speaking),
        ] {
            let quiet = run(&gpu, style, phase, false, 3.0, 6.0);
            let voiced = run(&gpu, style, phase, true, 3.0, 6.0);
            let lights = |r: &[(Vec<u8>, f64)]| r.iter().map(|(p, _)| light(p)).collect::<Vec<_>>();
            let sizes =
                |r: &[(Vec<u8>, f64)]| r.iter().map(|(p, _)| covered(p)).collect::<Vec<_>>();
            let (lq, lv) = (lights(&quiet), lights(&voiced));
            let lift = mean(&lv) / mean(&lq) - 1.0;
            let size = mean(&sizes(&voiced)) / mean(&sizes(&quiet)) - 1.0;
            let levels: Vec<f64> = voiced.iter().map(|(_, v)| *v).collect();
            let follow = follows(&lv, &levels);
            eprintln!(
                "{id} {word}: a voice moves its light {:+.2} % and its covered pixels {:+.2} %; {:.2} % of its light follows the level",
                lift * 100.0,
                size * 100.0,
                follow * 100.0
            );
            if lift.abs() > 0.04 || size.abs() > 0.02 || follow > 0.05 {
                lifted.push(format!(
                    "{id} {word} (light {:+.1} %, size {:+.1} %, follows {:.1} %)",
                    lift * 100.0,
                    size * 100.0,
                    follow * 100.0
                ));
            }
        }
    }
    assert!(
        lifted.is_empty(),
        "a voice lifts the light or the size: {lifted:?}"
    );
}

#[test]
fn thinking_never_breathes() {
    let gpu = crate::alive_tests::gpu();
    let mut breathing = Vec::new();
    for id in LOOKS {
        let style = find(id).expect("a registered look");
        let lights: Vec<f64> = run(&gpu, style, Phase::Thinking, false, 2.0, 20.0)
            .iter()
            .map(|(p, _)| light(p))
            .collect();
        let (depth, hz) = deepest_period(&lights, 10.0, 0.1, 1.0);
        eprintln!(
            "{id} thinking: the deepest 0.1 to 1 Hz part of its light is {:.2} % at {hz:.2} Hz",
            depth * 100.0
        );
        if depth >= 0.05 {
            breathing.push(format!("{id} ({:.1} % at {hz:.2} Hz)", depth * 100.0));
        }
    }
    // the measure sees a breath when one is there: a 10 % breath on a flat series reads a tenth
    let breath: Vec<f64> = (0..200)
        .map(|i| 100.0 * (1.0 + 0.1 * (std::f64::consts::TAU * 0.35 * f64::from(i) / 10.0).sin()))
        .collect();
    assert!(deepest_period(&breath, 10.0, 0.1, 1.0).0 > 0.08);
    assert!(
        breathing.is_empty(),
        "breathes while it thinks: {breathing:?}"
    );
}

#[test]
fn quiet_listening_moves_within_two_seconds_and_never_pulses_or_wheels() {
    let gpu = crate::alive_tests::gpu();
    let mut failed = Vec::new();
    for id in LOOKS {
        let style = find(id).expect("a registered look");
        let q = read(&gpu, style);
        eprintln!("{}", q.row());
        // the look's own two ends: a frozen picture correlates 1; pictures 10 s and more apart are unrelated
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let pictures = quiet_pictures(&gpu, &renderer, style, false);
        let lattice = Lattice::new(SIDE, RADIUS);
        let lumas: Vec<Vec<f64>> = pictures.iter().map(|p| luma_grid(p)).collect();
        let cells: Vec<Vec<f64>> = lumas.iter().map(|l| lattice.cells(l, 0.0)).collect();
        let far: Vec<(usize, usize)> = (20..cells.len() - 100)
            .step_by(20)
            .map(|k| (k, k + 100))
            .collect();
        let unrelated = mean(
            &far.iter()
                .map(|&(a, b)| correlation(&cells[a], &cells[b]))
                .collect::<Vec<_>>(),
        );
        let unrelated_turn = mean(
            &far.iter()
                .map(|&(a, b)| best_turn(&lattice, &lumas[a], &cells[b], 30, 6.0_f64.to_radians()))
                .collect::<Vec<_>>(),
        );
        let (ceiling, turn_ceiling) = ((1.0 + unrelated) / 2.0, (1.0 + unrelated_turn) / 2.0);
        eprintln!(
            "{id}: 3 s apart {:.3} (unrelated {unrelated:.3}, ceiling {ceiling:.3}); best turn {:.3} (unrelated {unrelated_turn:.3}, ceiling {turn_ceiling:.3})",
            q.corr_3s, q.turn_3s
        );
        let mut why = Vec::new();
        if q.early_blob < FLOOR || q.blob_per_s < FLOOR {
            why.push(format!(
                "near still ({:.2} then {:.2} levels a second)",
                q.early_blob, q.blob_per_s
            ));
        }
        if q.together >= 0.33 {
            why.push(format!("pulses (together {:.2})", q.together));
        }
        if q.step >= STEP_BAR {
            why.push(format!("steps ({:.2} %)", q.step * 100.0));
        }
        if q.breath >= 0.05 {
            why.push(format!("breathes ({:.2} %)", q.breath * 100.0));
        }
        if q.corr_3s > ceiling {
            why.push(format!(
                "3 s later it is the same picture ({:.3} over {ceiling:.3})",
                q.corr_3s
            ));
        }
        if q.turn_3s > turn_ceiling {
            why.push(format!("a wheel ({:.3} over {turn_ceiling:.3})", q.turn_3s));
        }
        if !q.idle_holds {
            why.push("idle does not hold one frame".into());
        }
        if !why.is_empty() {
            failed.push(format!("{id}: {}", why.join(", ")));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

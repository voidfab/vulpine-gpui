//! Why the Fold could fail to hold the eye in a quiet room, each cause as a measure on the GPU at 128 px through the
//! face every host steps, read with the motion kit ([`crate::motion_kit`]). Four causes, each held here:
//!
//! - **flat wings**: if all of the lamp's play is on the brow, a wing is one ink (its tone ranges 3 to 5 levels across
//!   the plane). Each wing carries the lamp's band, so its tone ranges across it;
//! - **nothing travels**: if a re-aim is only an ink changing in place inside fixed seams, edges cross a sixth of the
//!   plate a second. Light slides across the planes and the seams swing, so edges travel;
//! - **the wings come round**: if each wing swaps sides beat by beat on an even beat, its light repeats every two beats
//!   (about three seconds, autocorrelation 0.4 to 0.5). The beats are uneven and a wing sometimes stays;
//! - **it stands still between re-aims**: if the wings only hold between beats, a quarter of the tenths of a second
//!   move nothing at blob scale. The plate rocks a little on its pin while it is awake.
//!
//! The quiet-room bars the Fold already meets (the floor, together-ness, the step, the breath, the ceilings, idle one
//! frame, Reduce Motion a still) stay where they are: [`crate::classic_signal_tests`] and
//! [`crate::quiet_motion_tests`].

use crate::motion_kit::{box_means, edge_travel, edges, luma_grid, repeat_peak, spread};
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, Phase};

const SIDE: u32 = 128;
const HZ: f64 = 60.0;
/// The disc's radius over the canvas's half-height (the classic drive's).
const DISC: f64 = 0.912_260_4;
/// The fold's vertex below the center, and the seams' and the chin's angles from up at rest (classic.wgsl).
const VERTEX: f64 = -0.36;
const SEAM: f64 = 0.698_131_7;
const CHIN: f64 = 2.792_526_8;
/// The boxes the measures read: 4 px (whole cells of the dither), 32 a row.
const BOX: u32 = 4;
const ROW: usize = (SIDE / BOX) as usize;

/// The Fold listening in a quiet room for `seconds`, from a second at rest and two more unread (the state's ease): the
/// luma of a picture every tenth of a second.
fn quiet_room(seconds: usize) -> Vec<Vec<f64>> {
    let gpu = crate::alive_tests::gpu();
    let style = find("classic").expect("the classic disc");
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
    for k in 1..=(3 + seconds) * HZ as usize {
        let now = k as f64 / HZ;
        if now > 1.0 {
            inputs.phase = Phase::Listening;
        }
        let u = face.step(&inputs, now, res).uniforms;
        if now > 3.0 && k % 6 == 0 {
            out.push(luma_grid(&picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &u,
                (SIDE, SIDE),
            )));
        }
    }
    out
}

/// A pixel in the disc's own units (x right, y up) and its angle from up about the fold's vertex.
fn place(i: usize) -> (f64, f64, f64) {
    let s = SIDE as usize;
    let half = f64::from(SIDE) / 2.0;
    let x = (((i % s) as f64 + 0.5) / half - 1.0) / DISC;
    let y = -(((i / s) as f64 + 0.5) / half - 1.0) / DISC;
    (x, y, x.atan2(y - VERTEX))
}

/// The boxes whose every pixel passes `test`.
fn boxes_where(test: impl Fn(f64, f64, f64) -> bool) -> Vec<bool> {
    let s = SIDE as usize;
    let k = BOX as usize;
    (0..ROW * ROW)
        .map(|b| {
            let (bx, by) = (b % ROW, b / ROW);
            (0..k * k).all(|j| {
                let (x, y, phi) = place((by * k + j / k) * s + bx * k + j % k);
                test(x, y, phi)
            })
        })
        .collect()
}

/// The boxes well inside the plate (clear of the bezel), less the last row and column (an edge map has none there).
fn plate() -> Vec<bool> {
    let mut m = boxes_where(|x, y, _| x.hypot(y) < 0.80);
    for (b, v) in m.iter_mut().enumerate() {
        *v &= b % ROW < ROW - 1 && b / ROW < ROW - 1;
    }
    m
}

/// A wing's boxes, well inside its seam and the chin (a seam that swings stays outside them): the left wing's, or the
/// right's.
fn wing(right: bool) -> Vec<bool> {
    boxes_where(move |x, y, phi| {
        let a = if right { phi } else { -phi };
        x.hypot(y) < 0.80 && a > SEAM + 0.25 && a < CHIN - 0.1
    })
}

fn masked(boxes: &[f64], mask: &[bool]) -> Vec<f64> {
    boxes
        .iter()
        .zip(mask)
        .filter(|(_, m)| **m)
        .map(|(v, _)| *v)
        .collect()
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len().max(1) as f64
}

#[test]
fn each_wing_carries_light_of_its_own() {
    let pictures = quiet_room(20);
    for (word, right) in [("left", false), ("right", true)] {
        let mask = wing(right);
        assert!(mask.iter().filter(|m| **m).count() > 30, "a wing's boxes");
        let range = mean(
            &pictures
                .iter()
                .step_by(5)
                .map(|l| spread(&masked(&box_means(l, SIDE, BOX), &mask)))
                .collect::<Vec<_>>(),
        );
        eprintln!(
            "classic quiet: the {word} wing's tone ranges {range:.1} levels across the plane"
        );
        assert!(
            range >= 20.0,
            "the {word} wing is one flat ink ({range:.1} levels across it)"
        );
    }
}

#[test]
fn a_quiet_room_moves_edges_across_the_plate() {
    let pictures = quiet_room(20);
    let inside = plate();
    let maps: Vec<Vec<bool>> = pictures
        .iter()
        .map(|l| edges(&box_means(l, SIDE, BOX), ROW, 10.0))
        .collect();
    let per_s = 10.0
        * mean(
            &maps
                .windows(2)
                .map(|w| edge_travel(&w[0], &w[1], &inside))
                .collect::<Vec<_>>(),
        );
    eprintln!(
        "classic quiet: edges enter or leave {:.1} % of the plate a second",
        per_s * 100.0
    );
    assert!(
        per_s >= 0.40,
        "its tones change in place and nothing travels ({:.1} % of the plate a second)",
        per_s * 100.0
    );
}

#[test]
fn a_wing_never_comes_round_on_a_short_period() {
    let pictures = quiet_room(60);
    for (word, right) in [("left", false), ("right", true)] {
        let mask = wing(right);
        let tone: Vec<f64> = pictures
            .iter()
            .map(|l| mean(&masked(&box_means(l, SIDE, BOX), &mask)))
            .collect();
        // between one and eight seconds; a peak stands over the lags a fifth of a second either side
        let (peak, lag) = repeat_peak(&tone, 10, 80, 2);
        eprintln!(
            "classic quiet: the {word} wing's light comes round with autocorrelation {peak:.2} at {:.1} s",
            lag as f64 / 10.0
        );
        assert!(
            peak < 0.30,
            "the {word} wing repeats every {:.1} s (autocorrelation {peak:.2})",
            lag as f64 / 10.0
        );
    }
}

#[test]
fn a_quiet_room_has_no_dead_stretch() {
    let pictures = quiet_room(60);
    let blobs: Vec<Vec<f64>> = pictures.iter().map(|l| box_means(l, SIDE, 16)).collect();
    let still = blobs
        .windows(2)
        .filter(|w| {
            mean(
                &w[0]
                    .iter()
                    .zip(&w[1])
                    .map(|(a, b)| (b - a).abs())
                    .collect::<Vec<_>>(),
            ) < 0.15
        })
        .count() as f64
        / (blobs.len() - 1) as f64;
    eprintln!(
        "classic quiet: {:.1} % of its tenths of a second move under 0.15 levels at blob scale",
        still * 100.0
    );
    assert!(
        still < 0.15,
        "it stands still between re-aims ({:.1} % of the time)",
        still * 100.0
    );
}

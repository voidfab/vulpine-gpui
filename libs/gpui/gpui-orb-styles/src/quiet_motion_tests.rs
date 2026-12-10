//! Every look moves in a quiet room. The orb listens, the mic is on and nobody talks; the Glyph shows that more than
//! any other state, so a look whose only motion waits for a voice reads as a dead picture there.
//!
//! Each registered look is drawn headless on the GPU at 128 px from rest at idle into quiet listening (the mic level
//! 0), a picture every tenth of a second for 20 s, and read with the shared kit ([`crate::motion_kit`]):
//!
//! - **first 2 s**: the blob-scale change from one second to the next over the first 2 s of listening, read from
//!   half a second in (after the state's colours have cross-faded), levels of 255, and the share of covered pixels
//!   that moved by more than 8 levels;
//! - **over 20 s**: the mean blob-scale change from each second to the next, the pixels moved per second, and the
//!   correlation of pictures 3 s apart (1 a frozen picture);
//! - **together-ness** half a second apart (1 a pure pulse), the mean light's largest step a tenth of a second and its
//!   deepest periodic part between 0.1 and 1 Hz (a breath; the guard), both from 2 s in (the springs settled);
//! - **pinwheel**: the correlation of pictures 3 s apart under the best turn of the earlier one (every 6 degrees,
//!   half a circle each way); near 1 while the plain correlation is low is a wheel going round;
//! - **idle holds**: at idle the face reports rest and its pictures 2 s apart are the same bytes.
//!
//! The gate: every look's quiet listening moves at least [`FLOOR`] levels a second at blob scale, over the 20 s and
//! over the first 2 s, and idle holds one frame. The floor sits above a Mercury that moves 2.26 levels
//! a second, a picture that reads as "not really doing anything"; the spread's gap under it runs from 0.63 to 2.12
//! levels. Only the looks named in [`FINE`], whose motion is finer than a blob (dots, hairlines, flakes), may pass on
//! [`FINE_FLOOR`] of their pixels a second instead.

use crate::motion_kit::{
    best_turn, blob_change, correlation, deepest_period, light_steps, luma_grid, mean_light,
    pixels_moved, together, Lattice,
};
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{FaceInputs, OrbFace, OrbStyle, Phase, STYLES};

const SIDE: u32 = 128;
const HZ: f64 = 60.0;
/// The seconds of quiet listening read, and the frames between two pictures (a tenth of a second).
const SECONDS: usize = 20;
const EVERY: usize = 6;
/// The circle the lattice reads (the orb's disc and its rim at 128 px).
const RADIUS: f64 = 56.0;
/// The floor of visible motion while listening in a quiet room: the blob-scale change from one second to the next,
/// levels of 255 (see the module docs and the receipt for the spread it was read from).
pub(crate) const FLOOR: f64 = 3.0;
/// Or, for a look named in [`FINE`] only, the share of covered pixels that moved by more than 8 levels from one
/// second to the next.
pub(crate) const FINE_FLOOR: f64 = 0.15;

/// The looks whose motion is finer than the blob scale reads (a box an eighth of the picture across averages it
/// away), each with why; they pass on their pixels. Every other look must move at blob scale.
pub(crate) const FINE: &[(&str, &str)] = &[
    (
        "orbits",
        "dotted: particles a few pixels across race round their rings; a 16 px box holds several and averages them",
    ),
    (
        "web",
        "dotted: packets of a few pixels run along hairline links; the links' layout drifts slowly",
    ),
    (
        "aura-mono",
        "two grey tube loops a few pixels thick slide along themselves; the box sees the loop's light, not its travel",
    ),
];

/// The looks the gate reads but does not hold, each with why. The table still prints them.
pub(crate) const HELD_ELSEWHERE: &[(&str, &str)] = &[
    (
        "iris",
        "a port of the web Glyph's OrbIris drive, the default face: its listening is the product owner's call",
    ),
    (
        "mercury",
        "the heavy-liquid rework holds Mercury's quiet motion in its own tests (mercury_motion_tests)",
    ),
];

/// One look's quiet-room reading.
#[derive(Clone, Debug)]
pub(crate) struct Quiet {
    pub(crate) id: &'static str,
    pub(crate) early_blob: f64,
    pub(crate) early_px: f64,
    pub(crate) blob_per_s: f64,
    pub(crate) px_per_s: f64,
    pub(crate) corr_3s: f64,
    /// The correlation 3 s apart under the best turn of the earlier picture (a pinwheel reads near 1).
    pub(crate) turn_3s: f64,
    pub(crate) together: f64,
    pub(crate) step: f64,
    /// The deepest periodic part of the mean light between 0.1 and 1 Hz, a share of the mean (a breath).
    pub(crate) breath: f64,
    pub(crate) idle_holds: bool,
}

impl Quiet {
    pub(crate) fn alive(&self) -> bool {
        let fine = FINE.iter().any(|(id, _)| *id == self.id);
        (self.blob_per_s >= FLOOR || (fine && self.px_per_s >= FINE_FLOOR))
            && (self.early_blob >= FLOOR || (fine && self.early_px >= FINE_FLOOR))
    }

    pub(crate) fn row(&self) -> String {
        format!(
            "| {} | {:.2} | {:.1} % | {:.2} | {:.1} % | {:.3} | {:.3} | {:.2} | {:.2} % | {:.2} % | {} |",
            self.id,
            self.early_blob,
            self.early_px * 100.0,
            self.blob_per_s,
            self.px_per_s * 100.0,
            self.corr_3s,
            self.turn_3s,
            self.together,
            self.step * 100.0,
            self.breath * 100.0,
            if self.idle_holds { "yes" } else { "NO" },
        )
    }
}

pub(crate) const HEADER: &str = "| look | first 2 s blob (levels) | first 2 s pixels | blob per s (levels) | pixels per s | corr 3 s | best turn 3 s | together | largest step / 0.1 s | breath | idle holds |\n| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |";

/// The quiet-listening pictures of `style` (one at the moment listening starts, then every tenth of a second for
/// [`SECONDS`]), from a face at rest at idle for a second first.
pub(crate) fn quiet_pictures(
    gpu: &crate::alive_tests::Gpu,
    renderer: &StyleRenderer,
    style: &'static OrbStyle,
    reduced_motion: bool,
) -> Vec<Vec<u8>> {
    let idle = FaceInputs {
        style,
        phase: Phase::Idle,
        audio_enabled: true,
        reduced_motion,
        ..FaceInputs::default()
    };
    let quiet = FaceInputs {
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
    let mut out = Vec::new();
    for j in 0..=SECONDS * HZ as usize {
        k += 1;
        let u = face.step(&quiet, k as f64 / HZ, res).uniforms;
        if j % EVERY == 0 {
            out.push(picture(&gpu.device, &gpu.queue, renderer, &u, (SIDE, SIDE)));
        }
    }
    out
}

/// Whether `style` at idle reports rest and draws the same bytes 2 s apart.
fn idle_holds(
    gpu: &crate::alive_tests::Gpu,
    renderer: &StyleRenderer,
    style: &'static OrbStyle,
) -> bool {
    let idle = FaceInputs {
        style,
        phase: Phase::Idle,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&idle, 0.0);
    let res = [SIDE as f32; 2];
    let (mut shots, mut settled) = (Vec::new(), false);
    for k in 1..=(6.0 * HZ) as usize {
        let out = face.step(&idle, k as f64 / HZ, res);
        if k == (4.0 * HZ) as usize || k == (6.0 * HZ) as usize {
            shots.push(picture(
                &gpu.device,
                &gpu.queue,
                renderer,
                &out.uniforms,
                (SIDE, SIDE),
            ));
            settled = out.settled;
        }
    }
    settled && shots[0] == shots[1]
}

/// One look's reading (see the module docs).
pub(crate) fn read(gpu: &crate::alive_tests::Gpu, style: &'static OrbStyle) -> Quiet {
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let pictures = quiet_pictures(gpu, &renderer, style, false);
    let lattice = Lattice::new(SIDE, RADIUS);
    let lumas: Vec<Vec<f64>> = pictures.iter().map(|p| luma_grid(p)).collect();
    let cells: Vec<Vec<f64>> = lumas.iter().map(|l| lattice.cells(l, 0.0)).collect();
    let per_s = 10;
    // the first 2 s, from half a second in: the two one-second steps 0.5 to 1.5 s and 1.5 to 2.5 s
    let early = [(per_s / 2, per_s * 3 / 2), (per_s * 3 / 2, per_s * 5 / 2)];
    let early_blob = early
        .iter()
        .map(|&(a, b)| blob_change(&cells[a], &cells[b]))
        .sum::<f64>()
        / 2.0;
    let early_px = early
        .iter()
        .map(|&(a, b)| pixels_moved(&pictures[a], &pictures[b], 8))
        .sum::<f64>()
        / 2.0;
    let seconds: Vec<usize> = (0..=SECONDS).map(|s| s * per_s).collect();
    let blob_per_s = seconds
        .windows(2)
        .map(|w| blob_change(&cells[w[0]], &cells[w[1]]))
        .sum::<f64>()
        / SECONDS as f64;
    let px_per_s = seconds
        .windows(2)
        .map(|w| pixels_moved(&pictures[w[0]], &pictures[w[1]], 8))
        .sum::<f64>()
        / SECONDS as f64;
    let lag = 3 * per_s;
    let corr_3s = (0..cells.len() - lag)
        .step_by(5)
        .map(|k| correlation(&cells[k], &cells[k + lag]))
        .collect::<Vec<_>>();
    let corr_3s = corr_3s.iter().sum::<f64>() / corr_3s.len() as f64;
    // the pinwheel check, on pairs 3 s apart every 2 s (61 turns each)
    let turns: Vec<f64> = (0..cells.len() - lag)
        .step_by(20)
        .map(|k| {
            best_turn(
                &lattice,
                &lumas[k],
                &cells[k + lag],
                30,
                6.0_f64.to_radians(),
            )
        })
        .collect();
    let turn_3s = turns.iter().sum::<f64>() / turns.len() as f64;
    let halves: Vec<f64> = (0..cells.len() - 5)
        .step_by(5)
        .filter_map(|k| together(&cells[k], &cells[k + 5]))
        .collect();
    let together = if halves.is_empty() {
        0.0
    } else {
        halves.iter().sum::<f64>() / halves.len() as f64
    };
    let lights: Vec<f64> = lumas.iter().map(|l| mean_light(l, SIDE, RADIUS)).collect();
    // from 2 s in, the springs settled (the state's colours and weights glide for about a second and a half)
    let (step, _) = light_steps(&lights[2 * per_s..]);
    let (breath, _) = deepest_period(&lights[2 * per_s..], 10.0, 0.1, 1.0);
    Quiet {
        id: style.id,
        early_blob,
        early_px,
        blob_per_s,
        px_per_s,
        corr_3s,
        turn_3s,
        together,
        step,
        breath,
        idle_holds: idle_holds(gpu, &renderer, style),
    }
}

/// The audit and its gate: every registered look moves while it listens in a quiet room, and rests still at idle.
#[test]
fn every_look_moves_while_listening_in_a_quiet_room_and_idle_holds_one_frame() {
    let gpu = crate::alive_tests::gpu();
    let mut rows: Vec<Quiet> = STYLES.iter().map(|s| read(&gpu, s)).collect();
    rows.sort_by(|a, b| a.blob_per_s.total_cmp(&b.blob_per_s));
    eprintln!("{HEADER}");
    for q in &rows {
        eprintln!("{}", q.row());
    }
    let dead: Vec<String> = rows
        .iter()
        .filter(|q| !q.alive() && !HELD_ELSEWHERE.iter().any(|(id, _)| *id == q.id))
        .map(|q| {
            format!(
                "{} ({:.2} levels, {:.1} % pixels a second)",
                q.id,
                q.blob_per_s,
                q.px_per_s * 100.0
            )
        })
        .collect();
    let restless: Vec<&str> = rows
        .iter()
        .filter(|q| !q.idle_holds)
        .map(|q| q.id)
        .collect();
    assert!(
        dead.is_empty(),
        "near still while listening in a quiet room: {dead:?}"
    );
    assert!(
        restless.is_empty(),
        "idle does not hold one frame: {restless:?}"
    );
}

/// The looks given their life back, and how: each moves light about and does not pulse or breathe.
pub(crate) const LIVENED: &[(&str, &str)] = &[
    ("ripple", "three slow rings a third of a cycle apart while it listens (the drift clock)"),
    ("sand", "the figure walks toward a neighbor and back and the grains shiver while it listens (the dance clock)"),
    ("spectrogram", "a faint room hiss drifts through the band while it listens (the ambient clock)"),
    ("signal", "a soft swell of light rolls down the bands and their slow wave runs deeper (the ambient clock)"),
    ("galaxy", "the disc turns and its gas churns while it listens (the listening preset's rates)"),
    // The voice-ring looks, livened on the bar from their own idea.
    ("swell", "its clouds run deeper through the dots and drift a little faster while it listens (the voice clock)"),
    ("mosaic", "slow rings ripple out through the spectrum's eight rings while it listens (the ambient clock)"),
];

/// The largest step of the livened looks' mean light a tenth of a second, from 2 s in (Mercury's 1.5 %).
pub(crate) const STEP_BAR: f64 = 0.015;

/// The livened looks move light about rather than pulse (together-ness under a third, Mercury's bar), their mean light
/// never steps by more than [`STEP_BAR`] a tenth of a second and they do not breathe (no periodic part of the mean
/// light between 0.1 and 1 Hz deeper than 5 %). Each moves at blob scale on its own (none is in [`FINE`]).
#[test]
fn the_livened_looks_move_light_about_and_never_breathe() {
    let gpu = crate::alive_tests::gpu();
    let mut pulsing = Vec::new();
    for (id, _) in LIVENED {
        let q = read(&gpu, crate::find(id).expect("a registered look"));
        eprintln!("{}", q.row());
        if q.together >= 0.33 || q.breath >= 0.05 || q.step >= STEP_BAR {
            pulsing.push(format!(
                "{id} (together {:.2}, breath {:.2} %, largest step {:.2} %)",
                q.together,
                q.breath * 100.0,
                q.step * 100.0
            ));
        }
        assert!(
            !FINE.iter().any(|(f, _)| f == id),
            "{id} must move at blob scale"
        );
    }
    assert!(pulsing.is_empty(), "pulses or breathes: {pulsing:?}");
}

/// Under Reduce Motion quiet listening is one still for every look.
#[test]
fn every_look_listening_under_reduce_motion_is_a_still() {
    let gpu = crate::alive_tests::gpu();
    let mut moving = Vec::new();
    for style in STYLES {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let pictures = quiet_pictures(&gpu, &renderer, style, true);
        // from 1 s on (the springs have snapped), every picture the same bytes
        if pictures[10..].windows(2).any(|w| w[0] != w[1]) {
            moving.push(style.id);
        }
    }
    assert!(moving.is_empty(), "moves under Reduce Motion: {moving:?}");
}

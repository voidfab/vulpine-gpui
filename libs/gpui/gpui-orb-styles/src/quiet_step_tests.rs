//! A look's quiet step reads as its every-frame drift does. A host on a look's quiet step (`OrbFace::slow_step`,
//! `crate::quiet`) shows, at each display frame, the picture of the last step it drew; the measure is how far that held
//! picture is from the one drawn every display frame, at blob scale (the motion kit), frame by frame over a quiet room.
//! The bar is the Iris on its chosen step (a twelfth of a second), accepted by eye;
//! a look's declared step is never held further from its every-frame picture than that. The kit's measures of the
//! motion itself (blob change a second, correlation three seconds apart) read the same stepped as every frame.

use crate::alive_tests::{gpu, Gpu};
use crate::motion_kit::{blob_change, correlation, luma_grid, pixels_moved, Lattice};
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, quiet, FaceInputs, OrbFace, OrbStyle, Phase};

const SIDE: u32 = 128;
const HZ: f64 = 60.0;
/// The lens of the Iris and the disc of the classic look at 128 px (the blob-scale lattice stays inside both).
const RADIUS: f64 = 50.0;
/// How long the quiet room is filmed, after its first three seconds (the state's own ease: the classic disc's flow
/// takes about two and a third seconds to reach its steady rate).
const SECONDS: f64 = 8.0;

fn quiet_room(style: &'static OrbStyle, phase: Phase) -> FaceInputs {
    FaceInputs {
        style,
        phase,
        audio_enabled: true,
        ..FaceInputs::default()
    }
}

/// How a look on a step of `step` seconds reads against itself drawn every display frame.
#[derive(Debug)]
struct Held {
    /// The largest and the mean blob-scale distance (levels of 255) of the held picture from the every-frame one.
    worst: f64,
    mean: f64,
    /// The largest share of covered pixels a held picture has more than 8 levels off.
    pixels: f64,
    /// Pictures the stepped host drew a second while the face drifted.
    per_second: f64,
    /// The kit's measures, every frame then stepped: blob change between pictures a second apart (levels), and the
    /// correlation of pictures three seconds apart.
    change: (f64, f64),
    corr: (f64, f64),
}

/// A face a second at idle, then a quiet room: every display frame for one host and, for the other, a step of `step`
/// seconds whenever the face's last step moved only its quiet drift; from 3 s into the quiet room, both pictures at
/// each display frame.
fn held(gpu: &Gpu, style: &'static OrbStyle, step: f64) -> Held {
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let res = [SIDE as f32; 2];
    let idle = quiet_room(style, Phase::Idle);
    let listening = quiet_room(style, Phase::Listening);
    let (mut every, mut paced) = (OrbFace::new(&idle, 0.0), OrbFace::new(&idle, 0.0));
    for k in 1..=HZ as usize {
        every.step(&idle, k as f64 / HZ, res);
        paced.step(&idle, k as f64 / HZ, res);
    }
    let lattice = Lattice::new(SIDE, RADIUS);
    let (from, to) = ((3.0 * HZ) as usize, ((3.0 + SECONDS) * HZ) as usize);
    let (mut due, mut shown): (f64, Option<Vec<u8>>) = (0.0, None);
    let (mut worst, mut sum, mut pixels, mut drawn) = (0.0f64, 0.0, 0.0f64, 0usize);
    let (mut every_cells, mut paced_cells) = (Vec::new(), Vec::new());
    for k in 1..=to {
        let now = 1.0 + k as f64 / HZ;
        let truth = every.step(&listening, now, res).uniforms;
        if now + 1e-9 >= due || shown.is_none() {
            let u = paced.step(&listening, now, res).uniforms;
            due = now + if paced.drifting() { step } else { 0.0 };
            if k > from {
                drawn += 1;
            }
            shown = Some(picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &u,
                (SIDE, SIDE),
            ));
        }
        if k <= from {
            continue;
        }
        let a = picture(&gpu.device, &gpu.queue, &renderer, &truth, (SIDE, SIDE));
        let b = shown.as_ref().expect("a picture");
        let (ca, cb) = (
            lattice.cells(&luma_grid(&a), 0.0),
            lattice.cells(&luma_grid(b), 0.0),
        );
        let d = blob_change(&ca, &cb);
        worst = worst.max(d);
        sum += d;
        pixels = pixels.max(pixels_moved(&a, b, 8));
        if (k - from) % (HZ as usize / 2) == 0 {
            every_cells.push(ca);
            paced_cells.push(cb);
        }
    }
    let frames = (to - from) as f64;
    // the kit's measures on pictures every half second: blob change a second apart, correlation three seconds apart
    let kit = |cells: &[Vec<f64>]| -> (f64, f64) {
        let change = (0..cells.len() - 2)
            .map(|i| blob_change(&cells[i], &cells[i + 2]))
            .sum::<f64>()
            / (cells.len() - 2) as f64;
        let corr = (0..cells.len() - 6)
            .map(|i| correlation(&cells[i], &cells[i + 6]))
            .sum::<f64>()
            / (cells.len() - 6) as f64;
        (change, corr)
    };
    let (ea, eb) = (kit(&every_cells), kit(&paced_cells));
    Held {
        worst,
        mean: sum / frames,
        pixels,
        per_second: drawn as f64 / SECONDS,
        change: (ea.0, eb.0),
        corr: (ea.1, eb.1),
    }
}

fn line(id: &str, step: f64, h: &Held) -> String {
    format!(
        "{id} on a {:.1} Hz step: held off the every-frame picture by {:.3} levels at worst, {:.3} on average \
         (blob scale), {:.2} % of its pixels past 8 levels at worst; {:.1} pictures a second; blob change a second \
         {:.3} every frame, {:.3} stepped; 3 s apart correlation {:.4} every frame, {:.4} stepped",
        1.0 / step,
        h.worst,
        h.mean,
        h.pixels * 100.0,
        h.per_second,
        h.change.0,
        h.change.1,
        h.corr.0,
        h.corr.1
    )
}

/// Every look that declares a quiet step holds to the bar on it: never further from its every-frame picture than the
/// Iris on its chosen step, and the kit reads its motion the same stepped as every frame.
#[test]
fn every_declared_quiet_step_reads_as_its_every_frame_drift() {
    let gpu = gpu();
    let iris = find("iris").expect("the Iris");
    let bar = held(&gpu, iris, crate::face::iris::ember::STEP_S);
    eprintln!(
        "the bar: {}",
        line("iris", crate::face::iris::ember::STEP_S, &bar)
    );
    let mut measured = 0;
    for &(id, step) in quiet::QUIET_STEPS {
        measured += 1;
        let style = find(id).unwrap_or_else(|| panic!("{id} is a registered look"));
        let h = held(&gpu, style, step);
        eprintln!("{}", line(id, step, &h));
        assert!(
            h.per_second > 0.5 / step && h.per_second < 1.2 / step,
            "{id}: a quiet room is drawn on its step ({:.1} pictures a second, the step's {:.1})",
            h.per_second,
            1.0 / step
        );
        assert!(
            h.worst <= bar.worst + 1e-9,
            "{id}: held no further from its every-frame picture than the Iris on its step ({:.3} against {:.3})",
            h.worst,
            bar.worst
        );
        assert!(
            (h.change.1 - h.change.0).abs() <= 0.1 * h.change.0.max(0.5),
            "{id}: the kit's blob change a second reads the same stepped ({:.3} against {:.3})",
            h.change.1,
            h.change.0
        );
        assert!(
            (h.corr.1 - h.corr.0).abs() < 0.01,
            "{id}: the kit's 3 s correlation reads the same stepped ({:.4} against {:.4})",
            h.corr.1,
            h.corr.0
        );
    }
    assert!(
        measured > 0,
        "the quiet steps table names at least one look"
    );
}

/// The survey behind a step (not run by default): each look that drifts in a quiet room on a ladder of steps, against
/// the Iris on its chosen step. `cargo test --features wgpu --lib quiet_step_tests -- --ignored --nocapture`.
#[test]
#[ignore = "a survey for choosing a step; prints a table"]
fn survey_quiet_steps() {
    let gpu = gpu();
    for id in ["iris", "classic"] {
        let style = find(id).expect("a registered look");
        for hz in [60.0, 30.0, 24.0, 20.0, 15.0, 12.0, 10.0, 8.0, 6.0] {
            let h = held(&gpu, style, 1.0 / hz);
            eprintln!("{}", line(id, 1.0 / hz, &h));
        }
    }
}

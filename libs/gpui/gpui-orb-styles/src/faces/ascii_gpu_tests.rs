//! The face's own wake proves eyes-first on the GPU. The face wakes on the driver's spring (`wake`) and the shader's
//! `as_alpha` mirrors `vulpine_gpui_motion::cellfx::alpha` over the places `cellfx::Order::lead` wrote into its table,
//! so the library's promise is held here on the pictures themselves: the face drawn at a cell-aligned size every 60 Hz
//! frame from asleep through waking, and no cell outside the eyes may change from its sleeping picture until every eye
//! cell has reached its awake one.

use super::ascii::ASCII;
use super::ascii_grid::{cells, CellRole, COLS, ROWS};
use crate::alive_tests::gpu;
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{FaceInputs, OrbFace, Phase};

/// Twelve pixels a cell across, twenty-four down: every cell whole on the pixel grid.
const SIDE: u32 = 384;
const HZ: f64 = 60.0;
/// A cell has changed when a channel of any of its pixels moves by more than this.
const DELTA: u8 = 3;

/// The largest channel difference between two pictures over cell `i`'s pixels.
fn cell_delta(a: &[u8], b: &[u8], i: usize) -> u8 {
    let (cw, ch) = (SIDE / u32::from(COLS), SIDE / u32::from(ROWS));
    let (cx, cy) = (
        (i % usize::from(COLS)) as u32,
        (i / usize::from(COLS)) as u32,
    );
    let mut most = 0;
    for y in cy * ch..(cy + 1) * ch {
        for x in cx * cw..(cx + 1) * cw {
            let p = ((y * SIDE + x) * 4) as usize;
            for c in 0..3 {
                most = most.max(a[p + c].abs_diff(b[p + c]));
            }
        }
    }
    most
}

#[test]
fn waking_on_the_gpu_no_cell_outside_the_eyes_changes_before_every_eye_is_awake() {
    let gpu = gpu();
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, &ASCII);
    let state = |phase| FaceInputs {
        style: &ASCII,
        phase,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let draw = |face: &mut OrbFace, inputs: &FaceInputs, k: u32| {
        let out = face.step(inputs, f64::from(k) / HZ, [SIDE as f32; 2]);
        picture(
            &gpu.device,
            &gpu.queue,
            &renderer,
            &out.uniforms,
            (SIDE, SIDE),
        )
    };
    let asleep = state(Phase::Idle);
    let mut face = OrbFace::new(&asleep, 0.0);
    let mut sleeping = Vec::new();
    for k in 0..60 {
        sleeping = draw(&mut face, &asleep, k);
    }
    let listening = state(Phase::Listening);
    let frames: Vec<Vec<u8>> = (60..60 + 150)
        .map(|k| draw(&mut face, &listening, k))
        .collect();
    let awake = frames.last().expect("frames");
    let grid = cells();
    let eye: Vec<bool> = grid.iter().map(|c| c.role == CellRole::Eye).collect();
    let (mut eyes_were_awake, mut rest_began) = (false, false);
    for (k, frame) in frames.iter().enumerate() {
        let eyes_awake = (0..grid.len())
            .filter(|i| eye[*i])
            .all(|i| cell_delta(frame, awake, i) <= DELTA);
        let begun = (0..grid.len())
            .filter(|i| !eye[*i])
            .find(|i| cell_delta(frame, &sleeping, *i) > DELTA);
        if let Some(cell) = begun {
            assert!(
                eyes_awake,
                "frame {k} of the wake: cell {cell} (not an eye) changed before every eye cell was awake"
            );
            rest_began = true;
        }
        eyes_were_awake |= eyes_awake;
    }
    assert!(
        eyes_were_awake && rest_began,
        "the face woke (eyes {eyes_were_awake}, rest {rest_began})"
    );
}

//! A breath is soft on the GPU too. Each face that breathes is drawn at every step of three breaths at rest;
//! the picture's mean light (premultiplied, Rec. 709 weights) may change by at most a quarter from one step to the
//! next, and the peek's step is held to the same.

use crate::alive_tests::gpu;
use crate::breath::STEPS_PER_BREATH;
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{FaceInputs, OrbFace, OrbStyle, Phase};

const SIDE: u32 = 192;
/// The largest change of the picture's mean light from one step to the next, as a share of the brighter of the two.
const MAX_STEP: f64 = 0.25;

fn light(rgba: &[u8]) -> f64 {
    let px = rgba.as_chunks::<4>().0;
    let sum: f64 = px
        .iter()
        .map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]))
        .sum();
    sum / px.len() as f64
}

fn breathers() -> Vec<&'static OrbStyle> {
    crate::faces::FACES
        .iter()
        .map(|f| f.style)
        .chain(crate::STYLES.iter().copied())
        // Every face that breathes, Line's `settle` included.
        .filter(|s| crate::breath::breathes(s))
        .collect()
}

#[test]
fn every_breathing_face_changes_its_light_by_at_most_a_quarter_a_step() {
    let gpu = gpu();
    let faces = breathers();
    assert!(
        faces.len() >= 13,
        "the ASCII fox, four Cast faces, four dotted looks, the Scanner, Bar, Line and Bloom"
    );
    for style in faces {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let inputs = FaceInputs {
            style,
            phase: Phase::Idle,
            audio_enabled: true,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&inputs, 0.0);
        face.set_breathing(true);
        let mut now = 0.0;
        let mut out = face.step(&inputs, now, [SIDE as f32; 2]);
        while face.next_step().is_none() {
            now += 1.0 / 60.0;
            out = face.step(&inputs, now, [SIDE as f32; 2]);
            assert!(now < 6.0, "{} rests", style.id);
        }
        let mut lights = vec![light(&picture(
            &gpu.device,
            &gpu.queue,
            &renderer,
            &out.uniforms,
            (SIDE, SIDE),
        ))];
        // Three breaths: the ASCII fox's first peek is at the top of the third.
        for _ in 0..STEPS_PER_BREATH * 3 {
            now = face.next_step().expect("it breathes");
            out = face.step(&inputs, now, [SIDE as f32; 2]);
            lights.push(light(&picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &out.uniforms,
                (SIDE, SIDE),
            )));
        }
        let worst = lights
            .windows(2)
            .map(|w| (w[1] - w[0]).abs() / w[0].max(w[1]).max(1e-6))
            .fold(0.0, f64::max);
        eprintln!(
            "{}: the largest step in light {:.1} % ({:?})",
            style.id,
            worst * 100.0,
            lights
        );
        assert!(
            worst <= MAX_STEP,
            "{}: the light moves {:.1} % in one step (at most {:.0} %)",
            style.id,
            worst * 100.0,
            MAX_STEP * 100.0
        );
    }
}

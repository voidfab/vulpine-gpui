use crate::alive_tests::gpu;
use crate::render::{picture, StyleRenderer, PICTURE_FORMAT};
use crate::{find, FaceInputs, OrbFace, Phase, Uniforms};

#[test]
fn petal_halo_remembers_only_live_frames() {
    let gpu = gpu();
    let style = find("petal-halo").expect("Labs face");
    let fresh = || StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let mut renderer = fresh();
    let draw = |r: &StyleRenderer, u: &Uniforms, side| {
        picture(&gpu.device, &gpu.queue, r, u, (side, side))
    };
    let mut input = FaceInputs {
        style,
        phase: Phase::Speaking,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&input, 0.);
    for i in 0..18 {
        let u = face.step(&input, i as f64 / 30., [128.; 2]).uniforms;
        draw(&renderer, &u, 128);
    }
    let u = face.step(&input, 0.6, [128.; 2]).uniforms;
    let warm = draw(&renderer, &u, 128);
    let cold = draw(&fresh(), &u, 128);
    let changed = warm
        .iter()
        .zip(cold)
        .filter(|(a, b)| a.abs_diff(*b) > 5)
        .count();
    assert!(changed > 256, "no visible wake: {changed}");
    assert!(warm == draw(&renderer, &u, 128), "a repaint aged the wake");
    let u = face.step(&input, 0.64, [65.; 2]).uniforms;
    assert!(draw(&renderer, &u, 65) == draw(&fresh(), &u, 65), "resize");
    renderer.set_style(&gpu.device, crate::IRIS);
    renderer.set_style(&gpu.device, style);
    let u = face.step(&input, 0.68, [65.; 2]).uniforms;
    assert!(
        draw(&renderer, &u, 65) == draw(&fresh(), &u, 65),
        "change of face"
    );
    input.reduced_motion = true;
    let still = face.step(&input, 0.7, [65.; 2]).uniforms;
    assert!(
        draw(&renderer, &still, 65) == draw(&fresh(), &still, 65),
        "Reduce Motion"
    );
    input.reduced_motion = false;
    input.phase = Phase::Idle;
    for i in 0..180 {
        let frame = face.step(&input, 0.8 + i as f64 / 30., [65.; 2]);
        let pixels = draw(&renderer, &frame.uniforms, 65);
        if frame.settled {
            assert!(pixels == draw(&fresh(), &frame.uniforms, 65), "parked");
            return;
        }
    }
    panic!("idle still requests frames");
}

//! The VRM under the same avatar-puppet.v1 commands the Live2D fox takes (the director's faces by name, a gaze
//! pick), as pictures. The public-domain Cool Tiger (CC0, read from `VRM_DIR`, never from git), `#[ignore]`d like the
//! scene's other asset tests. `VRM_SHOTS` names the folder for `puppet-<face>.png` (1280x800 @2x offscreen, each face
//! held 1.5 s); each face must also move the drawn weights off neutral.

use std::sync::mpsc;

use super::tests::{asset, DT};
use super::tests_real_model::shot;
use super::*;
use crate::avatar::gaze::GazePick;
use crate::avatar::instinct::face_named;
use vulpine_gpui_surface::offscreen::Offscreen;
use vulpine_gpui_surface::DeviceWish;

fn tiger() -> std::path::PathBuf {
    asset(std::env::var_os("VRM_HAPPY"), "283_CoolTiger.vrm")
}

/// The Tiger framed from the chest up (the Avatar portrait's framing), so the face is readable.
fn open_portrait(path: &std::path::Path) -> (Gpu, mpsc::Sender<Command>, VrmScene) {
    let gpu = Gpu::headless_with(&DeviceWish::renderer()).expect("a headless Metal device");
    let model = VrmModel::load(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (tx, rx) = mpsc::channel();
    let scene = VrmScene::new_portrait(
        &gpu,
        vulpine_gpui_surface::FORMAT,
        model,
        rx,
        Arc::new(Probe::default()),
    )
    .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    (gpu, tx, scene)
}

#[test]
#[ignore = "draws a public-domain VRM read by path (VRM_DIR or its own variable; never in git)"]
fn shots_puppet_faces() {
    let size = (1280, 800);
    for name in [
        "neutral",
        "happy",
        "surprised",
        "concerned",
        "curious",
        "tender",
        "thinking",
        "sleepy",
    ] {
        let (gpu, tx, mut scene) = open_portrait(&tiger());
        let off = Offscreen::new(&gpu, size);
        let mut t = 0.0;
        off.draw(&gpu, &mut scene, t, 2.0);
        let face = face_named(name).unwrap_or_else(|| panic!("the director has {name}"));
        tx.send(Command::Face(face.pick(1.0))).unwrap();
        if name == "curious" {
            tx.send(Command::Gaze(GazePick::Point { x: 0.5, y: 0.25 }))
                .unwrap();
        }
        while t < 1.5 {
            t += DT;
            off.draw(&gpu, &mut scene, t, 2.0);
        }
        if name != "neutral" {
            let drawn = scene.drawn_face();
            assert!(
                drawn.iter().any(|w| *w > 0.05),
                "{name} moved nothing: {drawn:?}"
            );
        }
        shot(&gpu, &off, size, &format!("puppet-{name}.png"));
    }
}

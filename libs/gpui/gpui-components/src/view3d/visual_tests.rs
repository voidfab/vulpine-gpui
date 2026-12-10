//! A script visual's 3D scene off screen ([`vulpine_gpui_surface::offscreen::render`] on a headless device): it draws
//! its solids lit, frames them, and rests after its spin. The shader host and its tests are the app edge's
//! (`shadertoy`), beside vulpine's compiler.

use std::sync::Arc;

use super::prims::{self, Movement, PrimScene, SceneSpec, Segment, Solid, SolidForm};
use vulpine_gpui_surface::input::Input;
use vulpine_gpui_surface::offscreen::render;
use vulpine_gpui_surface::{Gpu, Wake, FORMAT};

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

fn prim_spec(spin: f32) -> SceneSpec {
    SceneSpec {
        solids: vec![
            Solid {
                shape: SolidForm::Box,
                at: [0.0, 0.5, 0.0],
                size: [1.0, 1.0, 1.0],
                color: [0.9, 0.1, 0.1, 1.0],
            },
            Solid {
                shape: SolidForm::Sphere,
                at: [1.5, 0.5, 0.0],
                size: [0.4, 0.4, 0.4],
                color: [0.1, 0.8, 0.2, 1.0],
            },
            Solid {
                shape: SolidForm::Cylinder,
                at: [-1.5, 0.0, 0.0],
                size: [0.3, 1.2, 0.3],
                color: [0.1, 0.2, 0.9, 1.0],
            },
        ],
        segments: vec![Segment {
            a: [-2.0, 0.0, 0.0],
            b: [2.0, 0.0, 0.0],
            color: [0.5, 0.5, 0.5, 1.0],
        }],
        camera: [0.0, 0.2, 1.0],
        spin,
        orbit: true,
        ground: [0.05, 0.05, 0.06, 1.0],
    }
}

#[test]
fn a_scene_draws_its_solids_lit_on_its_ground() {
    let gpu = gpu();
    let link = Arc::new(prims::Link::default());
    let mut scene = PrimScene::new(
        &gpu,
        FORMAT,
        prim_spec(0.0),
        link,
        Input::new(),
        Movement::Live,
    );
    let picture = render(&gpu, &mut scene, (120, 80), 1.0, 0.0).unwrap();
    assert_eq!(picture.wake, Wake::Idle, "a still scene draws once");
    // the box is in the middle: red dominates there; the corner is the ground
    let [r, g, b, _] = picture.pixel(60, 40);
    assert!(r > 60 && r > g * 2 && r > b * 2, "{r} {g} {b}");
    let corner = picture.pixel(1, 1);
    assert!(corner[0] < 30 && corner[1] < 30, "{corner:?}");
}

#[test]
fn a_spinning_scene_rests_after_its_play_window() {
    let gpu = gpu();
    let link = Arc::new(prims::Link::default());
    let mut scene = PrimScene::new(
        &gpu,
        FORMAT,
        prim_spec(0.6),
        link,
        Input::new(),
        Movement::Live,
    );
    assert_eq!(
        render(&gpu, &mut scene, (40, 40), 1.0, 0.0).unwrap().wake,
        Wake::Frame
    );
    let past = render(&gpu, &mut scene, (40, 40), 1.0, prims::PLAY_S + 0.5).unwrap();
    assert_eq!(past.wake, Wake::Idle);
    let mut still = PrimScene::new(
        &gpu,
        FORMAT,
        prim_spec(0.6),
        Arc::new(prims::Link::default()),
        Input::new(),
        Movement::Still,
    );
    assert_eq!(
        render(&gpu, &mut still, (40, 40), 1.0, 0.0).unwrap().wake,
        Wake::Idle
    );
}

#[test]
fn the_camera_frames_the_scene_center() {
    let spec = prim_spec(0.0);
    let bounds = prims::bounds(&spec);
    assert_eq!(bounds.0[0], -2.0);
    assert_eq!(bounds.1[0], 2.0);
    let m = prims::view_projection(bounds, 0.4, 0.3, 1.0, 1.5);
    let c = [0.0_f32, 0.6, 0.0, 1.0];
    let clip: Vec<f32> = (0..4)
        .map(|r| (0..4).map(|k| m[k * 4 + r] * c[k]).sum())
        .collect();
    let (x, y, z) = (clip[0] / clip[3], clip[1] / clip[3], clip[2] / clip[3]);
    assert!(x.abs() < 0.05 && y.abs() < 0.05, "{x} {y}");
    assert!((0.0..1.0).contains(&z), "{z}");
    let prims::Meshes {
        vertices: v,
        indices: i,
        ranges,
    } = prims::meshes();
    assert!(v.len() > 100 && i.len() % 3 == 0);
    assert_eq!(ranges[0], (0, 36));
}

/// The prims scene's depth is memoryless where the adapter saves memory by it (Apple's tile memory), and the scene
/// draws as before with no wgpu error (a memoryless attachment must be cleared on load and discarded on store).
#[test]
fn the_depth_is_memoryless_where_the_gpu_saves_by_it_and_draws_without_error() {
    let gpu = gpu();
    let saves = gpu.adapter.get_info().transient_saves_memory == Some(true);
    assert_eq!(
        gpu.discarded_attachment()
            .contains(vulpine_gpui_surface::wgpu::TextureUsages::TRANSIENT_ATTACHMENT),
        saves
    );
    let mut scene = PrimScene::new(
        &gpu,
        FORMAT,
        prim_spec(0.6),
        Arc::new(prims::Link::default()),
        Input::new(),
        Movement::Live,
    );
    let picture = render(&gpu, &mut scene, (120, 80), 1.0, 0.0).unwrap();
    let [r, g, b, _] = picture.pixel(60, 40);
    assert!(r > 60 && r > g * 2 && r > b * 2, "{r} {g} {b}");
    assert_eq!(gpu.errors(), 0, "wgpu refused a pass");
}

/// The pixel check: the prims scene's pictures as numbers (FNV-1a over the RGBA), run before and after its depth went
/// memoryless; each must match. Run by hand: `-- --ignored --nocapture prims_picture_hashes`.
#[test]
#[ignore = "prints the hashes, run by hand"]
fn prims_picture_hashes() {
    let gpu = gpu();
    for (spin, size, now) in [
        (0.0, (120, 80), 0.0),
        (0.6, (640, 400), 0.4),
        (0.6, (1280, 800), 1.1),
    ] {
        let mut scene = PrimScene::new(
            &gpu,
            FORMAT,
            prim_spec(spin),
            Arc::new(prims::Link::default()),
            Input::new(),
            Movement::Live,
        );
        let picture = render(&gpu, &mut scene, size, 2.0, now).unwrap();
        let hash = picture.rgba.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
        });
        println!(
            "PRIMS {}x{} spin {spin} at {now}: {hash:016x} (errors {})",
            size.0,
            size.1,
            gpu.errors()
        );
    }
}

/// A script picture's motion (the shader host's): a canary plays without end, still never plays.
#[test]
fn a_canary_plays_without_end_and_still_never_plays() {
    assert!(Movement::Live.plays(true));
    assert!(!Movement::Live.plays(false));
    assert!(Movement::Canary.plays(false));
    assert!(!Movement::Still.plays(true));
}

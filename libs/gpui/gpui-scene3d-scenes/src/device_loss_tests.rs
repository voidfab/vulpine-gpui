//! A GPU device loss, headless, for the scenes (the kit's chart and glyph-pass rows stay in vulpine-gpui-components'
//! src/surface3d/device_loss_tests.rs; these left with the scenes): the device is destroyed, the scene is asked to
//! rebuild on the replacement, as a view's producer does, and must say yes and draw the same picture there.

use std::sync::Arc;

use crate::filaments::{FilamentScene as FilamentsLook, Filaments, Link};
use crate::lattice::{self, Setup};
use vulpine_gpui_components::view3d::quality::Choice;
use vulpine_gpui_surface::offscreen::{render, Picture};
use vulpine_gpui_surface::{wgpu, Gpu, Scene3d, FORMAT};

const SIZE: (u32, u32) = (96, 64);

fn lose(gpu: &Gpu) -> Arc<Gpu> {
    gpu.device.destroy();
    let _ = gpu.device.poll(wgpu::PollType::Poll);
    assert!(gpu.is_lost(), "wgpu reports the destroyed device lost");
    gpu.replacement().expect("a new device on the same adapter")
}

fn inked(p: &Picture) -> usize {
    p.rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 0)
        .count()
}

/// Draws `scene` once, loses its device, rebuilds it on the replacement and draws it again at the same time: the
/// pictures before and after must match byte for byte (a still scene) or ink the same share (`exact` false).
fn survives(name: &str, gpu: &Gpu, scene: &mut dyn Scene3d, exact: bool) -> Arc<Gpu> {
    let before = render(gpu, scene, SIZE, 2.0, 0.0).expect("drawn");
    assert!(inked(&before) > 0, "{name}: draws before the loss");
    let fresh = lose(gpu);
    assert!(
        scene.rebuild(&fresh, FORMAT),
        "{name}: rebuilds on the new device"
    );
    let after = render(&fresh, scene, SIZE, 2.0, 0.0).expect("drawn after the loss");
    if exact {
        assert!(before.rgba == after.rgba, "{name}: the same picture after");
    } else {
        let (a, b) = (inked(&before), inked(&after));
        assert!(
            b * 10 >= a * 9 && b * 10 <= a * 11,
            "{name}: {a} inked pixels before, {b} after"
        );
    }
    assert_eq!(fresh.errors(), 0, "{name}: no wgpu error on the new device");
    fresh
}

#[test]
fn the_lattice_redraws_after_a_device_loss() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut scene = lattice::test_scene(&gpu, FORMAT, Setup::default());
    survives("lattice", &gpu, &mut scene, true);
}

#[test]
fn the_filaments_redraw_after_a_device_loss() {
    let gpu = Gpu::headless_with(&crate::filaments::wish()).expect("a Metal device");
    let link = Arc::new(Link::new(Choice::Auto));
    // Reduce Motion: one still of the strands grown, the same each time it is drawn
    let look = FilamentsLook {
        reduce_motion: true,
        ..FilamentsLook::default()
    };
    let mut scene = Filaments::new(&gpu, FORMAT, link, look);
    survives("filaments", &gpu, &mut scene, false);
}

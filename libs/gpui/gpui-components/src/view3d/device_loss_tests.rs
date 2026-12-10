//! A GPU device loss, headless (the lattice's and the filaments' rows are vulpine-gpui-scene3d-scenes'). Each kit scene
//! is drawn on a device of its own, the device is destroyed (as a GPU reset or an unplugged eGPU leaves it, and as wgpu
//! reports it: lost), and the scene is asked to rebuild on the replacement, as a view's producer does; it must say yes
//! and draw the same picture there. The views of one lost `Gpu` move to ONE replacement (a window's charts and its
//! lattice keep sharing a device and its pipeline cache). The orb window's disc and the 3D fox have their own tests
//! beside their scenes.

use std::sync::Arc;

use super::chart::{ChartBody, ChartScene, PlotColors, Tiling, Unveil, MAX_SERIES};
use vulpine_gpui_looks::passes::glyphs::{GlyphControl, GlyphPass, GlyphStyle as GlyphLook, Ink};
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

fn palette() -> PlotColors {
    PlotColors {
        ground: PlotColors::rgb(0x101418),
        grid: PlotColors::rgb(0x2a3038),
        ink: PlotColors::rgb(0xf2efe6),
        quiet: PlotColors::rgb(0x5a6270),
        cool: PlotColors::rgb(0x6aa8ff),
        mild: PlotColors::rgb(0xc8d08a),
        warm: PlotColors::rgb(0xff8a5c),
        empty: PlotColors::rgb(0x1c2128),
        heat: PlotColors::rgb(0xff6a3d),
        mark: PlotColors::rgb(0x9aa4b2),
        series: [PlotColors::rgb(0x6aa8ff); MAX_SERIES],
    }
}

fn heatmap(gpu: &Gpu) -> ChartScene {
    ChartScene::new(
        gpu,
        FORMAT,
        ChartBody::Heatmap {
            rows: 2,
            cols: 3,
            values: vec![0.0, 0.5, 1.0, 0.25, 0.75, 0.1],
            peak: Some(2),
        },
        palette(),
        Tiling::default(),
        Unveil::Still,
    )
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
fn the_views_of_a_lost_gpu_move_to_one_replacement() {
    let gpu = Gpu::headless().expect("a Metal device");
    let first = lose(&gpu);
    let second = gpu.replacement().expect("the same replacement");
    assert!(
        Arc::ptr_eq(&first, &second),
        "every view of the lost Gpu gets one device, not one each"
    );
    assert!(!first.is_lost());
    // two charts rebuilt on it share its pipeline cache: one compile
    let (mut a, mut b) = (heatmap(&gpu), heatmap(&gpu));
    assert!(a.rebuild(&first, FORMAT) && b.rebuild(&second, FORMAT));
    assert_eq!(
        first.pipelines_compiled(),
        1,
        "one chart pipeline on the new device"
    );
    // a replacement lost in turn is replaced in turn
    let third = lose(&first);
    assert!(!Arc::ptr_eq(&first, &third) && !third.is_lost());
}

#[test]
fn a_chart_redraws_after_a_device_loss() {
    let gpu = Gpu::headless().expect("a Metal device");
    let mut chart = heatmap(&gpu);
    survives("chart", &gpu, &mut chart, true);
}

#[test]
fn a_chart_through_the_glyph_pass_redraws_after_a_device_loss() {
    let gpu = Gpu::headless().expect("a Metal device");
    let control = GlyphControl::new(Some(GlyphLook::new(Ink::Phosphor).cell(6.0)));
    let mut pass = GlyphPass::new(&gpu, FORMAT, heatmap(&gpu), control);
    survives("glyph pass", &gpu, &mut pass, true);
}

//! The coverage correction drawn headless. Light text on a black ground gains weight in its edge pixels (never in its
//! solid cores or the ground), on both routes, and a label without it draws as it did.

use super::{Correction, LabelMode, PlacedLabel, Plane, SharpLabelPass};
use crate::view3d::labels::Label;
use vulpine_gpui_surface::offscreen::{render, Picture};
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake, FORMAT};

const SIZE: (u32, u32) = (160, 40);

/// A black ground and one label over it.
struct Words {
    pass: SharpLabelPass,
    label: PlacedLabel,
}

impl Scene3d for Words {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ground"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        self.pass.draw(f, std::slice::from_ref(&self.label));
        Wake::Idle
    }
}

fn drawn(gpu: &Gpu, mode: LabelMode, correction: Option<Correction>) -> Picture {
    let label = Label::new("1287 ms commit", [6.0, 8.0]).size(11.0);
    let mut placed = PlacedLabel::new(label, Plane::flat(SIZE, 1.0)).mode(mode);
    if let Some(c) = correction {
        placed = placed.corrected(c);
    }
    let mut scene = Words {
        pass: SharpLabelPass::new(gpu, FORMAT),
        label: placed,
    };
    render(gpu, &mut scene, SIZE, 1.0, 0.0).expect("drawn")
}

/// The green channel's sum over the edge pixels (neither ground nor a solid core) and how many there are.
fn edges(p: &Picture) -> (u64, usize) {
    let g: Vec<u8> = p.rgba.as_chunks::<4>().0.iter().map(|px| px[1]).collect();
    let mid: Vec<u64> = g
        .iter()
        .filter(|v| **v > 8 && **v < 247)
        .map(|v| u64::from(*v))
        .collect();
    (mid.iter().sum(), mid.len())
}

#[test]
fn light_text_on_dark_gains_weight_at_its_edges_on_both_routes() {
    let gpu = Gpu::headless().expect("a Metal device");
    for mode in [LabelMode::Sharp, LabelMode::Coverage] {
        let plain = drawn(&gpu, mode, None);
        let fixed = drawn(&gpu, mode, Some(Correction::LIGHT_ON_DARK));
        let (a, n) = edges(&plain);
        assert!(n > 20, "{mode:?}: the words have edges ({n})");
        let mean_plain = a as f64 / n as f64;
        // compare the same pixels: the ground stays black, a solid core stays solid, every partly lit pixel can only
        // gain (a faint edge under the counted band too)
        let mut raised = 0;
        let mut lowered = 0;
        for (p, q) in plain
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(fixed.rgba.as_chunks::<4>().0)
        {
            if p[1] == 0 || p[1] >= 250 {
                assert!(
                    q[1].abs_diff(p[1]) <= 1,
                    "{mode:?}: ground and cores keep: {} vs {}",
                    p[1],
                    q[1]
                );
            } else if q[1] > p[1] {
                raised += 1;
            } else if q[1] < p[1] {
                lowered += 1;
            }
        }
        assert!(
            raised > n / 2 && lowered == 0,
            "{mode:?}: the edges gain ({raised} raised, {lowered} lowered of {n}; plain mean {mean_plain:.1})"
        );
    }
}

#[test]
fn a_label_without_a_correction_draws_as_before() {
    let gpu = Gpu::headless().expect("a Metal device");
    let label = PlacedLabel::new(Label::new("x", [0.0, 0.0]), Plane::flat(SIZE, 1.0));
    assert_eq!(label.correction, None);
    let a = drawn(&gpu, LabelMode::Sharp, None);
    let b = drawn(&gpu, LabelMode::Sharp, None);
    assert_eq!(a.rgba, b.rgba);
}

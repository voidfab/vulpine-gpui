//! The words chapter's GPU cost, as profile cases: the label pass drawing a HUD's worth of numbers (ten lines
//! at 9 to 24 pt and one zoomed by Slug) with and without the light-on-dark correction, on both routes, and the
//! dot-font HUD (five rows of five-digit numbers as LEDs and as one-bit dither) as one dot pass. Each case draws every
//! frame so the profiler has frames to read; the real views draw only while something moves.

use crate::profile_bench::{Case, SIZE};
use vulpine_gpui_components::view3d::labels::Label;
use vulpine_gpui_components::view3d::sharp_labels::{
    Correction, LabelMode, PlacedLabel, Plane, SharpLabelPass,
};
use vulpine_gpui_looks::passes::dotmatrix::{board, DotColors, DotMatrix, Layout, Panel};
use vulpine_gpui_surface::{wgpu, Frame, Gpu, OutputColor, Scene3d, Wake, FORMAT};

const NUMBERS: [&str; 5] = [
    "END 1115 ms",
    "BRAIN 1314 ms",
    "VOICE 715 ms",
    "PLAY 309 ms",
    "SUM 3453 ms",
];

/// Ten labels down two columns, and the sum zoomed 4x by Slug.
fn labels(mode: LabelMode, correction: Option<Correction>) -> Vec<PlacedLabel> {
    let plane = Plane::flat(SIZE, 2.0);
    let mut out = Vec::new();
    for (i, size) in [9.0, 11.0, 13.0, 16.0, 24.0].iter().enumerate() {
        for column in 0..2 {
            let at = [24.0 + column as f32 * 400.0, 40.0 + i as f32 * 48.0];
            let label = Label::new(NUMBERS[i], at)
                .size(*size)
                .ink([0.36, 1.0, 0.54, 1.0]);
            out.push(PlacedLabel::new(label, plane).mode(mode));
        }
    }
    let zoom = Plane::tilted(SIZE, 2.0, [420.0, 360.0], 0.0, 0.0, 400.0);
    out.push(
        PlacedLabel::new(Label::new("SUM 3453 ms", [420.0, 360.0]).size(48.0), zoom)
            .mode(LabelMode::Sharp),
    );
    if let Some(c) = correction {
        out = out.into_iter().map(|l| l.corrected(c)).collect();
    }
    out
}

fn label_scene(gpu: &Gpu, mode: LabelMode, correction: Option<Correction>) -> Box<dyn Scene3d> {
    let mut pass = SharpLabelPass::new(gpu, FORMAT);
    let placed = labels(mode, correction);
    Box::new(move |f: &mut Frame<'_>| {
        f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("words ground"),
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
        pass.draw(f, &placed);
        Wake::Frame
    })
}

/// The dot-font HUD: five rows, each a label, the number as LEDs and the number one-bit dithered (2 x 2 squares a dot).
fn hud(gpu: &Gpu) -> Box<dyn Scene3d> {
    let mut panels = Vec::new();
    for (i, words) in ["  953", " 3286", "  413", "  421", " 5073"]
        .iter()
        .enumerate()
    {
        let y = 24.0 + i as f32 * 54.0;
        let led = board::text(words);
        let mut dither = board::Board::new(led.cols() * 2, led.rows() * 2);
        for r in 0..i32::from(led.rows()) {
            for c in 0..i32::from(led.cols()) {
                if led.get(c, r) > 0.5 {
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1)] {
                        dither.set(c * 2 + dx, r * 2 + dy, 1.0);
                    }
                }
            }
        }
        panels.push(
            Panel::new(
                board::text("BRAIN"),
                [24.0, y + 6.0],
                3.0,
                DotColors::signal(),
            )
            .dot_pt(2.2),
        );
        panels.push(Panel::new(led, [148.0, y], 5.0, DotColors::phosphor()).dot_pt(3.9));
        panels.push(Panel::new(dither, [322.0, y], 2.5, DotColors::phosphor()).dot_pt(2.15));
    }
    let mut scene = DotMatrix::new(gpu, FORMAT);
    scene.set(Layout {
        panels,
        glow: 0.5,
        ..Layout::default()
    });
    Box::new(move |f: &mut Frame<'_>| {
        scene.draw(f);
        Wake::Frame
    })
}

/// The cases.
pub fn cases(gpu: &Gpu) -> Vec<Case> {
    let case = |name, scene| Case {
        name,
        scene,
        size: SIZE,
        scale: 2.0,
        color: OutputColor::Srgb,
    };
    let light = Some(Correction::LIGHT_ON_DARK);
    vec![
        case(
            "labels, Slug, as drawn",
            label_scene(gpu, LabelMode::Sharp, None),
        ),
        case(
            "labels, Slug, corrected",
            label_scene(gpu, LabelMode::Sharp, light),
        ),
        case(
            "labels, mask, as drawn",
            label_scene(gpu, LabelMode::Coverage, None),
        ),
        case(
            "labels, mask, corrected",
            label_scene(gpu, LabelMode::Coverage, light),
        ),
        case("dot-font HUD (LEDs and dither)", hud(gpu)),
    ]
}

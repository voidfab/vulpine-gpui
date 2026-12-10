//! Render scale through FSR1. The size a scale draws, the settle rule, the ladder's order, a frame drawn smaller and
//! upscaled held within a perceptual bound of the native frame (the plain filter as the control, a known-wrong picture
//! as the canary), and the rest rule: a view at rest draws nothing more once a new scale settled.

use super::quality::{Choice, Governor, Rung, Verdict, OVER_FRAMES};
use super::upscale::{render_size, RenderScale, RenderSize, Scaled, Settle, SETTLE_FRAMES};
use super::upscale_gate::{
    bilinear, edge_ssim, nearest, psnr, settled_picture, ssim, BOUND_1_5, BOUND_2_0,
};
use vulpine_gpui_surface::offscreen;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Scene3d, Wake, FORMAT};

const SIZE: (u32, u32) = (512, 320);

/// A still picture with smooth ground, a soft-edged disc and fine diagonal stripes, drawn from the frame's own UVs so
/// a smaller frame draws the same picture with fewer pixels.
const PATTERN: &str = r#"
struct VsOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VsOut {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    var out: VsOut;
    out.pos = vec4f(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2f(x, y);
    return out;
}

@fragment
fn fs(v: VsOut) -> @location(0) vec4f {
    let uv = v.uv;
    var col = mix(vec3f(0.08, 0.10, 0.16), vec3f(0.20, 0.35, 0.55), uv.y);
    let d = length((uv - vec2f(0.32, 0.5)) * vec2f(1.6, 1.0)) - 0.3;
    let aa = fwidth(d);
    col = mix(vec3f(0.95, 0.55, 0.15), col, smoothstep(-aa, aa, d));
    if (uv.x > 0.62) {
        let s = sin((uv.x + uv.y) * 120.0);
        let w = fwidth(s);
        col = mix(col, vec3f(0.92, 0.94, 0.96), smoothstep(-w, w, s) * 0.7);
    }
    return vec4f(col, 1.0);
}
"#;

struct Pattern {
    pipeline: wgpu::RenderPipeline,
}

impl Pattern {
    fn new(gpu: &Gpu) -> Pattern {
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("upscale pattern"),
                source: wgpu::ShaderSource::Wgsl(PATTERN.into()),
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("upscale pattern"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    targets: &[Some(FORMAT.into())],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
        Pattern { pipeline }
    }
}

impl Scene3d for Pattern {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        let mut pass = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("upscale pattern"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame.target,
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
        pass.set_pipeline(&self.pipeline);
        pass.draw(0..3, 0..1);
        Wake::Idle
    }
}

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

fn native(gpu: &Gpu, size: (u32, u32)) -> Vec<u8> {
    let mut scene = Pattern::new(gpu);
    offscreen::render(gpu, &mut scene, size, 2.0, 0.0)
        .expect("a frame")
        .rgba
}

#[test]
fn the_fsr1_shaders_build_with_no_validation_error() {
    let gpu = gpu();
    let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let _ = super::upscale::Upscaler::new(&gpu, FORMAT);
    let error = pollster::block_on(scope.pop());
    assert!(error.is_none(), "{error:?}");
}

#[test]
fn a_scale_draws_the_side_divided_and_floored() {
    assert_eq!(render_size((400, 200), 1.0), (400, 200));
    assert_eq!(render_size((400, 200), 0.5), (400, 200), "never larger");
    assert_eq!(render_size((400, 200), 1.5), (266, 133));
    assert_eq!(render_size((400, 200), 2.0), (200, 100));
    // upscaler's resolution.ts: 39 / 1.3 floors to 30 (39 * (1 / 1.3) would floor to 29)
    assert_eq!(render_size((39, 39), 1.3), (30, 30));
    assert_eq!(render_size((1, 1), 2.0), (1, 1));
    assert_eq!(RenderSize::wanted((400, 200), 1.0), RenderSize::Native);
    assert_eq!(
        RenderSize::wanted((400, 200), 2.0),
        RenderSize::Scaled {
            render: (200, 100),
            display: (400, 200)
        }
    );
}

#[test]
fn a_new_value_is_taken_on_its_twelfth_frame_in_a_row() {
    let mut s = Settle::new();
    assert_eq!(s.offer(1), 1, "the first value at once");
    for _ in 1..SETTLE_FRAMES {
        assert_eq!(s.offer(2), 1);
        assert!(s.settling());
    }
    assert_eq!(s.offer(2), 2, "taken on frame {SETTLE_FRAMES}");
    assert!(!s.settling());
    // a run broken by another value starts again (a resize drag)
    for _ in 0..SETTLE_FRAMES - 1 {
        assert_eq!(s.offer(3), 2);
    }
    assert_eq!(s.offer(4), 2);
    assert_eq!(s.offer(3), 2, "the run of 3 starts again");
    // asking for the held value again drops what was pending
    assert_eq!(s.offer(2), 2);
    assert!(!s.settling());
    assert_eq!(s.changes, 1);
}

#[test]
fn a_frame_drawn_at_a_rung_the_verdict_left_is_not_counted() {
    static RUNGS: [Rung; 3] = [
        Rung::new("full", 2.0),
        Rung::new("full", 2.0).at_scale(1.5),
        Rung::new("full", 2.0).at_scale(2.0),
    ];
    let mut g = Governor::new(&RUNGS, Choice::Auto);
    for _ in 0..OVER_FRAMES {
        g.observe(0, 3.0);
    }
    assert_eq!(g.verdict(), Verdict::Run(1));
    // the new rung settles for SETTLE_FRAMES frames: they are drawn (and read back) at rung 0
    for _ in 0..SETTLE_FRAMES {
        g.observe(0, 3.0);
    }
    assert_eq!(g.verdict(), Verdict::Run(1), "one trend, one step");
    assert_eq!(g.steps, (1, 0));
}

#[test]
fn an_upscaled_frame_stays_within_the_bound_of_the_native_one() {
    let gpu = gpu();
    let full = native(&gpu, SIZE);
    for (scale, bound) in [(1.5, BOUND_1_5), (2.0, BOUND_2_0)] {
        let handle = RenderScale::new(scale);
        let mut scene = Scaled::new(&gpu, FORMAT, Pattern::new(&gpu), handle.clone());
        let fsr = settled_picture(&gpu, &mut scene, &handle, scale, SIZE, 1);
        let counts = scene.counts();
        assert_eq!(
            (counts.native, counts.upscaled),
            (0, 1),
            "{scale}: drawn smaller and upscaled"
        );
        let low_size = render_size(SIZE, scale);
        let plain = bilinear(&native(&gpu, low_size), low_size, SIZE);
        let quarter = render_size(SIZE, 4.0);
        let canary = nearest(&native(&gpu, quarter), quarter, SIZE);
        let (s_fsr, s_plain, s_canary) = (
            edge_ssim(&fsr, &full, SIZE),
            edge_ssim(&plain, &full, SIZE),
            edge_ssim(&canary, &full, SIZE),
        );
        eprintln!(
            "UPSCALE scale {scale}: mean ssim fsr {:.4}; edge ssim fsr {s_fsr:.4} bilinear {s_plain:.4} canary {s_canary:.4}; psnr fsr {:.2} \
             bilinear {:.2} dB",
            ssim(&fsr, &full, SIZE),
            psnr(&fsr, &full),
            psnr(&plain, &full)
        );
        assert!(s_fsr >= bound, "{scale}: FSR1 {s_fsr:.4} under {bound}");
        assert!(
            s_canary < bound,
            "{scale}: the canary {s_canary:.4} must fail {bound}"
        );
        assert!(
            s_fsr + 0.01 >= s_plain,
            "{scale}: FSR1 {s_fsr:.4} worse than the plain filter {s_plain:.4}"
        );
    }
}

#[test]
fn at_full_scale_the_scene_draws_the_drawable_itself() {
    let gpu = gpu();
    let handle = RenderScale::default();
    let mut scene = Scaled::new(&gpu, FORMAT, Pattern::new(&gpu), handle.clone());
    let picture = settled_picture(&gpu, &mut scene, &handle, 1.0, SIZE, 1);
    assert_eq!(picture, native(&gpu, SIZE), "1.0: the same bytes");
    assert_eq!(scene.counts().upscaled, 0);
}

#[test]
fn a_resting_view_draws_until_a_new_scale_settles_then_nothing() {
    let gpu = gpu();
    let handle = RenderScale::default();
    let mut scene = Scaled::new(&gpu, FORMAT, Pattern::new(&gpu), handle.clone());
    let target = offscreen::Offscreen::new(&gpu, SIZE);
    assert_eq!(
        target.draw(&gpu, &mut scene, 0.0, 2.0),
        Wake::Idle,
        "at 1.0 it rests at once"
    );
    handle.set(1.5);
    let mut answers = Vec::new();
    for i in 0..SETTLE_FRAMES {
        answers.push(target.draw(&gpu, &mut scene, f64::from(i), 2.0));
    }
    let frames = answers.iter().filter(|w| **w == Wake::Frame).count() as u32;
    assert_eq!(
        frames,
        SETTLE_FRAMES - 1,
        "it draws while 1.5 settles: {answers:?}"
    );
    assert_eq!(answers.last(), Some(&Wake::Idle), "then rests on it");
    assert_eq!(
        scene.counts().upscaled,
        1,
        "only the frame that took it was upscaled"
    );
    assert_eq!(
        target.draw(&gpu, &mut scene, 99.0, 2.0),
        Wake::Idle,
        "and stays at rest"
    );
}

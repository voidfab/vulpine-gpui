//! Source gate: `cargo test --offline --locked --features view3d --example surface3d-color -- --ignored`.
//! Display subject: `surface3d-color <existing output directory>`. Opens ONLY its own accessory window for 9 s,
//! captures before/after surface and device recovery, and prints resolved formats/stats. No activation, audio, network or
//! changes to another app. A PNG is evidence only after validating its embedded profile and comparing known
//! source colors in that space. The adjacent GPUI row is an independent renderer reference.

use std::sync::Arc;
use std::time::Duration;

use vulpine_gpui_components::gpui::{
    div, point, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement, Render,
    Styled, Window, WindowBounds, WindowOptions,
};
use vulpine_gpui_components::view3d::View3d;
use vulpine_gpui_surface::{wgpu, Fault, Frame, Gpu, Options, OutputColor, Scene3d, Wake};

fn samples() -> [[f32; 4]; 5] {
    let vivid = vulpine_gpui_looks::color::oklch(0.65, 0.29, 25.0, 1.0);
    [
        [0.012, 0.016, 0.035, 1.0],
        [0.9, 0.1, 0.15, 1.0],
        [vivid.r, vivid.g, vivid.b, 1.0],
        [
            vivid.r.clamp(0.0, 1.0),
            vivid.g.clamp(0.0, 1.0),
            vivid.b.clamp(0.0, 1.0),
            1.0,
        ],
        [0.8, 0.8, 0.8, 1.0],
    ]
}

struct Probe {
    pipeline: wgpu::RenderPipeline,
    alpha: f32,
}

impl Probe {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, alpha: f32) -> Self {
        let colors = samples()
            .map(|p| {
                format!(
                    "vec4f({:.9}, {:.9}, {:.9}, {:.9})",
                    p[0] * alpha,
                    p[1] * alpha,
                    p[2] * alpha,
                    alpha,
                )
            })
            .join(",\n");
        let source = format!(
            r#"
struct V {{ @builtin(position) pos: vec4f, @location(0) uv: vec2f }};
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {{
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return V(vec4f(p * 2.0 - 1.0, 0.0, 1.0), p);
}}
@fragment fn fs(v: V) -> @location(0) vec4f {{
    let colors = array<vec4f, 5>({colors});
    return colors[min(u32(v.uv.x * 5.0), 4u)];
}}"#
        );
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("surface color probe"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("surface color probe"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            });
        Self { pipeline, alpha }
    }
}

impl Scene3d for Probe {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        let mut pass = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("surface color probe"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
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

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        *self = Self::new(gpu, format, self.alpha);
        true
    }
}

struct Views(Vec<View3d>);

impl Render for Views {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let reference = div()
            .flex()
            .w_full()
            .h(px(48.0))
            .children(samples().map(|[r, g, b, a]| {
                div()
                    .flex_1()
                    .h_full()
                    .bg(vulpine_gpui_components::gpui::Rgba { r, g, b, a })
            }));
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(vulpine_gpui_components::gpui::rgb(0x030409))
            .child(reference)
            .children(self.0.iter().enumerate().map(|(i, s)| {
                div()
                    .w_full()
                    .h(px(64.0))
                    .child(s.element(format!("probe-{i}"), "Color probe").size_full())
            }))
    }
}

fn main() {
    let output =
        std::path::PathBuf::from(std::env::args().nth(1).expect("existing output directory"));
    assert!(output.is_dir(), "create an output directory first");
    vulpine_gpui_mac_shell::appkit::accessory_application().run(move |cx: &mut App| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        vulpine_gpui_mac_shell::appkit::accessory();
        std::fs::write(output.join("samples.json"), serde_json::to_vec(&samples()).unwrap()).unwrap();
        let handle = cx.open_window(WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(80.0), px(60.0)), size: size(px(600.0), px(304.0)),
            })),
            titlebar: None, focus: false, show: true, ..Default::default()
        }, |window, cx| {
            let number = vulpine_gpui_mac_shell::appkit::window_number(window, true).expect("window number");
            println!("COLOR_WINDOW {number}");
            std::fs::write(output.join("window-id"), number.to_string()).unwrap();
            let gpu = Arc::new(Gpu::for_window(window).unwrap());
            let options = |color, transparent| Options { color, transparent, ..Default::default() };
            let sdr = View3d::open_with(window, gpu.clone(), options(OutputColor::Srgb, false), |g, f| Probe::new(g, f, 1.0)).unwrap();
            let wide = View3d::open_with(window, gpu.clone(), options(OutputColor::ExtendedSrgb, false), |g, f| Probe::new(g, f, 1.0)).unwrap();
            let local = View3d::open_on_producer_with(window, gpu.clone(), options(OutputColor::ExtendedSrgb, false), |g, f| Probe::new(g, f, 1.0)).unwrap();
            let alpha = View3d::open_with(window, gpu, options(OutputColor::ExtendedSrgb, true), |g, f| Probe::new(g, f, 0.5)).unwrap();
            println!("COLOR_RESOLVED {:?}", [sdr.output_color(), wide.output_color(), local.output_color(), alpha.output_color()]);
            cx.new(|_| Views(vec![sdr, wide, local, alpha]))
        }).expect("probe window");
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let capture = |name: &str| {
                let id = std::fs::read_to_string(output.join("window-id")).unwrap();
                let status = std::process::Command::new("/usr/sbin/screencapture")
                    .args(["-x", "-o", "-l", id.trim()]).arg(output.join(name)).status().unwrap();
                assert!(status.success(), "own-window capture failed");
            };
            capture("before.png");
            let before = handle.update(cx, |v, _, _| {
                let stats = v.0.iter().map(View3d::stats).collect::<Vec<_>>();
                for s in &v.0 { s.inject(Fault::SurfaceLost); }
                stats
            }).unwrap();
            cx.background_executor().timer(Duration::from_secs(1)).await;
            handle.update(cx, |v, window, cx| {
                window.resize(size(px(640.0), px(304.0)));
                cx.notify();
                for s in &v.0 { s.inject(Fault::Suboptimal); }
            }).unwrap();
            cx.background_executor().timer(Duration::from_secs(1)).await;
            capture("recovered.png");
            let recovered = handle.update(cx, |v, _, _| v.0.iter().map(View3d::stats).collect::<Vec<_>>()).unwrap();
            handle.update(cx, |v, _, _| {
                v.0[0].inject(Fault::DeviceLost);
                // Idle views do not poll a device (zero-rest); ask each for a frame on the lost shared GPU.
                for s in &v.0 { s.request_frame(); }
            }).unwrap();
            cx.background_executor().timer(Duration::from_secs(2)).await;
            capture("device-recovered.png");
            let device = handle.update(cx, |v, _, _| v.0.iter().map(View3d::stats).collect::<Vec<_>>()).unwrap();
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let rest = handle.update(cx, |v, _, _| v.0.iter().map(View3d::stats).collect::<Vec<_>>()).unwrap();
            println!("COLOR_BEFORE {before:?}\nCOLOR_RECOVERED {recovered:?}\nCOLOR_DEVICE {device:?}\nCOLOR_REST {rest:?}");
            for i in 0..4 {
                assert!(before[i].presents > 0, "probe never presented");
                assert!(recovered[i].recreated > 0 && recovered[i].dropped > 0, "fault paths not exercised");
                assert!(device[i].device_lost > 0 && !device[i].stopped, "device recovery failed");
                assert_eq!(device[i].presents, rest[i].presents, "probe drew at rest");
            }
            cx.update(|cx| cx.quit());
        }).detach();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::view3d::upscale::{RenderScale, Scaled};
    use vulpine_gpui_looks::passes::{
        glyphs::{GlyphControl, GlyphPass},
        offscreen,
    };

    #[test]
    #[ignore = "compiles the Metal source; needs a Metal device, run by name"]
    fn float_samples_survive_and_sdr_clips_only_at_store() {
        let gpu = Gpu::headless().unwrap();
        let wide = OutputColor::ExtendedSrgb.format();
        let mut scene = Probe::new(&gpu, wide, 1.0);
        let source = offscreen::render_float(&gpu, &mut scene, (100, 8), 1.0, 0.0).unwrap();
        for (i, want) in samples().iter().enumerate() {
            let got = source.rgba[4 * 100 + i * 20 + 10];
            for ch in 0..4 {
                assert!(
                    (got[ch] - want[ch]).abs() < 0.001,
                    "{i}/{ch}: {got:?} != {want:?}"
                );
            }
        }
        assert!(source.rgba[450][1] < 0.0 && source.rgba[450][0] > 1.0);
        let mut sdr = Probe::new(&gpu, OutputColor::Srgb.format(), 1.0);
        let bytes = offscreen::render(&gpu, &mut sdr, (100, 8), 1.0, 0.0).unwrap();
        assert_eq!(
            bytes.pixel(50, 4),
            bytes.pixel(70, 4),
            "byte path clips vivid to its twin"
        );
        let mut alpha = Probe::new(&gpu, wide, 0.5);
        let alpha = offscreen::render_float(&gpu, &mut alpha, (100, 8), 1.0, 0.0).unwrap();
        assert!((alpha.rgba[450][1] - samples()[2][1] * 0.5).abs() < 0.001);
        assert_eq!(alpha.rgba[450][3], 0.5);
        let mut wrapped = GlyphPass::new(
            &gpu,
            wide,
            Probe::new(&gpu, wide, 1.0),
            GlyphControl::new(None),
        );
        let plain = offscreen::render_float(&gpu, &mut wrapped, (100, 8), 1.0, 0.0).unwrap();
        assert_eq!(
            plain.rgba, source.rgba,
            "plain composition must not quantize/encode twice"
        );
        let mut scaled = Scaled::new(
            &gpu,
            wide,
            Probe::new(&gpu, wide, 1.0),
            RenderScale::new(0.5),
        );
        let up = offscreen::render_float(&gpu, &mut scaled, (100, 16), 1.0, 0.0).unwrap();
        assert!(
            up.rgba[850][1] < 0.0 && up.rgba[850][0] > 1.0,
            "upscale clipped gamut"
        );
        println!(
            "COLOR_FLOAT source={:?} clipped={:?} alpha={:?} scaled={:?}",
            source.rgba[450],
            bytes.pixel(50, 4),
            alpha.rgba[450],
            up.rgba[850]
        );
    }
}

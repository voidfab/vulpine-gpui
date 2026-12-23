//! One HDR test pattern, encoded extended sRGB from 0.5 to 4.0, in three surface3d views of one
//! GPUI window: `OutputColor::EdrEncoded` (EDR on: past 1.0 brighter than UI white, up to the screen's headroom),
//! `OutputColor::ExtendedSrgb` (SDR wide gamut: past 1.0 clips at white) and the same values divided by four on a byte
//! sRGB view, the only row an 8-bit capture can show as a ramp.
//!
//! Display subject: `surface3d-edr-encoded <existing output directory> [frames]`. Opens ONLY its own accessory window
//! (never focused, mouse passes through), steps the pattern's clock by 1/24 s per frame and captures that window by
//! number into `frame-%05d.png`, then `still.png`. It writes `readings.json`: the resolved output of each view, every
//! CAMetalLayer in the window (pixel format, color space, `wantsExtendedDynamicRangeContent`), the screen's EDR
//! headroom (AppKit's current, potential and reference) and the pattern's pixels read back from a half-float target
//! drawn by the same pipeline. A screen capture is 8-bit SDR: it cannot show EDR, the readings say what the layer asks
//! for. No activation, audio, network or changes to another app.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;

use objc2::msg_send;
use objc2::runtime::{AnyClass, AnyObject};
use objc2_foundation::NSRect;
use vulpine_gpui_components::gpui::{
    div, point, px, rgb, size, App, AppContext, Bounds, Context, IntoElement, ParentElement,
    Render, SharedString, Styled, Window, WindowBounds, WindowOptions,
};
use vulpine_gpui_components::view3d::View3d;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, Options, OutputColor, Scene3d, Wake};

/// The patches' encoded values, left to right.
const STEPS: [f32; 8] = [0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0];

/// The film's clock: seconds per captured frame.
const FRAME_S: f32 = 1.0 / 24.0;

const SHADER: &str = r#"
struct U { time: f32, divide: f32, _a: f32, _b: f32 };
@group(0) @binding(0) var<uniform> u: U;
struct V { @builtin(position) pos: vec4f, @location(0) uv: vec2f };
@vertex fn vs(@builtin(vertex_index) i: u32) -> V {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return V(vec4f(p * 2.0 - 1.0, 0.0, 1.0), vec2f(p.x, 1.0 - p.y));
}
@fragment fn fs(v: V) -> @location(0) vec4f {
    var rgb = vec3f(0.0);
    if (v.uv.y < 0.6) {
        // eight grey patches, 0.5 to 4.0 encoded, a thin gap between them
        let cell = v.uv.x * 8.0;
        let i = min(u32(cell), 7u);
        if (fract(cell) > 0.04 && fract(cell) < 0.96) {
            rgb = vec3f(0.5 * f32(i + 1u));
        }
    } else if (v.uv.y > 0.68) {
        // a fox-orange band sweeping left to right every three seconds, 0.5 at its foot and 4.0 at its peak
        let c = fract(u.time / 3.0) * 1.3 - 0.15;
        let d = (v.uv.x - c) / 0.07;
        let level = 0.5 + 3.5 * exp(-d * d);
        rgb = level * vec3f(1.0, 0.45, 0.12);
    }
    return vec4f(rgb / u.divide, 1.0);
}
"#;

struct Pattern {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    divide: f32,
    clock: Arc<AtomicU32>,
}

impl Pattern {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, divide: f32, clock: Arc<AtomicU32>) -> Self {
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("edr encoded pattern"),
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("edr encoded pattern"),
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
        let uniforms = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("edr encoded pattern"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("edr encoded pattern"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        Self {
            pipeline,
            uniforms,
            bind,
            divide,
            clock,
        }
    }

    fn encode(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let time = f32::from_bits(self.clock.load(Relaxed));
        let words = [time, self.divide, 0.0, 0.0];
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("edr encoded pattern"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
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
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
    }
}

impl Scene3d for Pattern {
    fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
        self.encode(frame.gpu, frame.encoder, frame.target);
        // the film steps the clock and asks for each frame: nothing moves on its own
        Wake::Idle
    }

    fn rebuild(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> bool {
        *self = Self::new(gpu, format, self.divide, self.clock.clone());
        true
    }
}

/// The pattern at time 0 drawn into a half-float target and read back: each patch's center, then the band's row at
/// five points across.
fn read_back(gpu: &Gpu) -> serde_json::Value {
    let (w, h) = (800u32, 100u32);
    let format = wgpu::TextureFormat::Rgba16Float;
    let pattern = Pattern::new(gpu, format, 1.0, Arc::new(AtomicU32::new(0f32.to_bits())));
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("edr encoded read back"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let row = w * 8;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("edr encoded read back"),
        size: u64::from(padded * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    pattern.encode(gpu, &mut encoder, &view);
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(h),
            },
        },
        texture.size(),
    );
    gpu.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = gpu.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(Duration::from_secs(2)),
    });
    let bytes = slice.get_mapped_range().expect("mapped read back");
    let texel = |x: u32, y: u32| -> [f32; 4] {
        let at = (y * padded + x * 8) as usize;
        std::array::from_fn(|i| {
            half_to_f32(u16::from_le_bytes([
                bytes[at + 2 * i],
                bytes[at + 2 * i + 1],
            ]))
        })
    };
    let patches: Vec<_> = (0..8u32)
        .map(|i| {
            let x = (2 * i + 1) * w / 16;
            serde_json::json!({ "encoded": STEPS[i as usize], "x": x, "rgba": texel(x, 30) })
        })
        .collect();
    let band: Vec<_> = [0u32, 200, 400, 600, 799]
        .into_iter()
        .map(|x| serde_json::json!({ "x": x, "rgba": texel(x, 90) }))
        .collect();
    serde_json::json!({ "size": [w, h], "format": "Rgba16Float", "time": 0.0, "patches": patches, "band": band })
}

/// An IEEE 754 half's bits as an f32 (normal and zero values: what the pattern writes).
fn half_to_f32(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = i32::from((bits >> 10) & 0x1f);
    let frac = f32::from(bits & 0x3ff);
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        _ => sign * (1.0 + frac / 1024.0) * 2f32.powi(exp - 15),
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: *const c_void;
    static kCGColorSpaceExtendedSRGB: *const c_void;
    static kCGColorSpaceExtendedLinearSRGB: *const c_void;
    fn CGColorSpaceCopyName(space: *mut c_void) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFEqual(a: *const c_void, b: *const c_void) -> u8;
    fn CFRelease(cf: *const c_void);
}

/// Every CAMetalLayer under the window's frame view: its frame in the window, pixel format, color space and EDR flag.
fn metal_layers(window: &Window) -> Vec<serde_json::Value> {
    let Some(ns) = vulpine_gpui_surface::appkit::ns_window(window) else {
        return Vec::new();
    };
    let class = AnyClass::get(c"CAMetalLayer").expect("QuartzCore");
    let mut out = Vec::new();
    // SAFETY: AppKit and Core Animation getters on the main thread, on objects the window retains for the call.
    unsafe {
        let content: *mut AnyObject = msg_send![&*ns, contentView];
        let frame_view: *mut AnyObject = msg_send![content, superview];
        let root = if frame_view.is_null() {
            content
        } else {
            frame_view
        };
        let mut layers = Vec::new();
        let mut views = vec![root];
        while let Some(view) = views.pop() {
            let layer: *mut AnyObject = msg_send![view, layer];
            if !layer.is_null() {
                layers.push(layer);
            }
            let subviews: *mut AnyObject = msg_send![view, subviews];
            let n: usize = msg_send![subviews, count];
            for i in 0..n {
                views.push(msg_send![subviews, objectAtIndex: i]);
            }
        }
        let mut seen = Vec::new();
        while let Some(layer) = layers.pop() {
            if seen.contains(&layer) {
                continue;
            }
            seen.push(layer);
            let sublayers: *mut AnyObject = msg_send![layer, sublayers];
            if !sublayers.is_null() {
                let n: usize = msg_send![sublayers, count];
                for i in 0..n {
                    layers.push(msg_send![sublayers, objectAtIndex: i]);
                }
            }
            let metal: bool = msg_send![layer, isKindOfClass: class];
            if !metal {
                continue;
            }
            let pixel_format: usize = msg_send![layer, pixelFormat];
            let edr: bool = msg_send![layer, wantsExtendedDynamicRangeContent];
            let space: *mut c_void = msg_send![layer, colorspace];
            let name = if space.is_null() {
                "none"
            } else {
                let name = CGColorSpaceCopyName(space);
                let said = [
                    (kCGColorSpaceSRGB, "srgb"),
                    (kCGColorSpaceExtendedSRGB, "extended-srgb"),
                    (kCGColorSpaceExtendedLinearSRGB, "extended-linear-srgb"),
                ]
                .into_iter()
                .find(|(known, _)| !name.is_null() && CFEqual(name, *known) != 0)
                .map_or("other", |(_, said)| said);
                if !name.is_null() {
                    CFRelease(name);
                }
                said
            };
            let bounds: NSRect = msg_send![layer, bounds];
            let in_root: NSRect = {
                let root_layer: *mut AnyObject = msg_send![root, layer];
                if root_layer.is_null() {
                    bounds
                } else {
                    msg_send![layer, convertRect: bounds, toLayer: root_layer]
                }
            };
            out.push(serde_json::json!({
                "frame": [in_root.origin.x, in_root.origin.y, in_root.size.width, in_root.size.height],
                "pixel_format": pixel_format,
                "pixel_format_name": match pixel_format { 80 => "BGRA8Unorm", 115 => "RGBA16Float", _ => "other" },
                "colorspace": name,
                "wants_edr": edr,
            }));
        }
    }
    out
}

struct Row {
    words: SharedString,
    view: View3d,
}

struct Views {
    rows: Vec<Row>,
    footer: SharedString,
}

impl Render for Views {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .p(px(14.0))
            .gap(px(6.0))
            .bg(rgb(0x0b0d12))
            .text_color(rgb(0xd8dbe2))
            .text_size(px(13.0))
            .children(self.rows.iter().enumerate().map(|(i, row)| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(div().child(row.words.clone()))
                    .child(
                        div().w_full().h(px(92.0)).child(
                            row.view
                                .element(format!("edr-{i}"), "HDR test pattern")
                                .size_full(),
                        ),
                    )
            }))
            .child(div().text_color(rgb(0x9aa0ab)).child(self.footer.clone()))
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let output = std::path::PathBuf::from(args.next().expect("existing output directory"));
    let frames: u32 = args
        .next()
        .map_or(72, |n| n.parse().expect("a frame count"));
    assert!(output.is_dir(), "create an output directory first");
    let clock = Arc::new(AtomicU32::new(0f32.to_bits()));
    vulpine_gpui_mac_shell::appkit::accessory_application().run(move |cx: &mut App| {
        vulpine_gpui_components::init(cx);
        #[cfg(target_os = "macos")]
        vulpine_gpui_mac_shell::close::install(cx);
        vulpine_gpui_mac_shell::appkit::accessory();
        let c = clock.clone();
        let out = output.clone();
        let handle = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: point(px(80.0), px(60.0)),
                        size: size(px(860.0), px(440.0)),
                    })),
                    titlebar: None,
                    focus: false,
                    show: true,
                    ..Default::default()
                },
                |window, cx| {
                    let number = vulpine_gpui_mac_shell::appkit::window_number(window, true)
                        .expect("window number");
                    println!("EDR_WINDOW {number}");
                    std::fs::write(out.join("window-id"), number.to_string()).unwrap();
                    let gpu = Arc::new(Gpu::for_window(window).unwrap());
                    let rows = [
                        (OutputColor::EdrEncoded, 1.0, "EdrEncoded: encoded extended sRGB, EDR on; 0.5 to 4.0"),
                        (OutputColor::ExtendedSrgb, 1.0, "ExtendedSrgb: SDR wide gamut, EDR off; the same values clip at white"),
                        (OutputColor::Srgb, 4.0, "the same values divided by 4 on byte sRGB: what an 8-bit capture can show"),
                    ];
                    let rows = rows
                        .into_iter()
                        .map(|(color, divide, words)| {
                            let c = c.clone();
                            let view = View3d::open_with(
                                window,
                                gpu.clone(),
                                Options {
                                    color,
                                    name: format!("edr-{color:?}"),
                                    ..Default::default()
                                },
                                move |g, f| Pattern::new(g, f, divide, c),
                            )
                            .unwrap();
                            println!("EDR_RESOLVED {color:?} -> {:?}", view.output_color());
                            Row {
                                words: words.into(),
                                view,
                            }
                        })
                        .collect();
                    let pixels = read_back(&gpu);
                    println!("EDR_PIXELS {pixels}");
                    std::fs::write(out.join("pixels.json"), serde_json::to_vec_pretty(&pixels).unwrap())
                        .unwrap();
                    cx.new(|_| Views {
                        rows,
                        footer: "reading the screen's headroom...".into(),
                    })
                },
            )
            .expect("pattern window");
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let readings = handle
                .update(cx, |v, window, cx| {
                    let h = vulpine_gpui_components::edr::screen_headroom(window);
                    let layers = metal_layers(window);
                    let resolved: Vec<String> =
                        v.rows.iter().map(|r| format!("{:?}", r.view.output_color())).collect();
                    v.footer = format!(
                        "screen EDR headroom now {:.2}x UI white (potential {:.2}x, reference {}); a capture is SDR",
                        h.current,
                        h.potential,
                        h.reference.map_or("none".into(), |r| format!("{r:.2}x"))
                    )
                    .into();
                    cx.notify();
                    serde_json::json!({
                        "headroom": { "current": h.current, "potential": h.potential, "reference": h.reference },
                        "resolved": resolved,
                        "metal_layers": layers,
                    })
                })
                .unwrap();
            println!("EDR_READINGS {readings}");
            std::fs::write(output.join("readings.json"), serde_json::to_vec_pretty(&readings).unwrap()).unwrap();
            let id = std::fs::read_to_string(output.join("window-id")).unwrap();
            let capture = |name: String| {
                let status = std::process::Command::new("/usr/sbin/screencapture")
                    .args(["-x", "-o", "-l", id.trim()])
                    .arg(output.join(name))
                    .status()
                    .unwrap();
                assert!(status.success(), "own-window capture failed");
            };
            // the headroom as the screen reports it while the EDR layer shows (macOS raises it a while after a
            // layer asks, and only where the panel's brightness leaves room)
            let mut samples = Vec::new();
            for k in 0..frames {
                clock.store((k as f32 * FRAME_S).to_bits(), Relaxed);
                handle
                    .update(cx, |v, _, _| v.rows.iter().for_each(|r| r.view.request_frame()))
                    .unwrap();
                cx.background_executor().timer(Duration::from_millis(120)).await;
                capture(format!("frame-{k:05}.png"));
                if k % 12 == 0 || k + 1 == frames {
                    let h = handle
                        .update(cx, |_, window, _| {
                            vulpine_gpui_components::edr::screen_headroom(window)
                        })
                        .unwrap();
                    samples.push(serde_json::json!({ "frame": k, "current": h.current, "potential": h.potential }));
                }
            }
            let samples = serde_json::Value::Array(samples);
            println!("EDR_HEADROOM {samples}");
            std::fs::write(output.join("headroom.json"), serde_json::to_vec_pretty(&samples).unwrap()).unwrap();
            // the still: the band at the window's middle
            clock.store(1.4f32.to_bits(), Relaxed);
            handle
                .update(cx, |v, _, _| v.rows.iter().for_each(|r| r.view.request_frame()))
                .unwrap();
            cx.background_executor().timer(Duration::from_millis(300)).await;
            capture("still.png".into());
            let stats = handle
                .update(cx, |v, _, _| v.rows.iter().map(|r| r.view.stats()).collect::<Vec<_>>())
                .unwrap();
            println!("EDR_STATS {stats:?}");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

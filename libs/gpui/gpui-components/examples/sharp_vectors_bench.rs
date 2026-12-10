//! What each route of sharp text and vectors costs and how sharp it draws, off screen on a device of its own. For each
//! route: the 10-90 % edge width (`surface3d::sharpness`), its GPU time a draw (40 draws of the route encoded into one
//! command buffer, submit to completion over 40, median of 15; a pass's own timestamps read nothing useful for passes
//! this small on Apple's GPUs, and vello's passes are its own), the CPU time to encode a draw, and the first frame's
//! CPU time in a fresh process (shaping, outlines, tessellation, programs; Metal's own shader cache may already hold
//! them). The row `nothing` is the submit's own floor. Prints one JSON object; `--out PATH` also writes it.
//!
//! `cargo run --release --example sharp_vectors_bench --features view3d,vello -- --out <file>`

use std::time::Instant;

use vulpine_gpui_components::view3d::labels::{Align, Label, LabelPass};
use vulpine_gpui_components::view3d::mesh_paths::{sample_shapes, PlanePath, VectorPass};
use vulpine_gpui_components::view3d::sharp_labels::{
    tilted_label, LabelMode, PlacedLabel, Plane, SharpLabelPass,
};
use vulpine_gpui_components::view3d::sharpness::edges;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, FORMAT};

const SIZE: (u32, u32) = (960, 480);
const SCALE: f32 = 2.0;
/// Draws a command buffer, and command buffers a route.
const REPS: usize = 40;
const SAMPLES: usize = 15;

enum Route {
    Flat(Box<LabelPass>, Vec<Label>),
    Placed(Box<SharpLabelPass>, Vec<PlacedLabel>),
    Lyon(Box<VectorPass>, Vec<PlanePath>),
    #[cfg(feature = "vello")]
    Vello(
        Box<vulpine_gpui_components::view3d::vello_layer::VelloLayer>,
        Vec<PlanePath>,
    ),
}

/// A route's name and how to make it on a device.
type Make = (&'static str, Box<dyn Fn(&Gpu) -> Route>);

impl Route {
    fn draw(&mut self, f: &mut Frame<'_>) {
        match self {
            Route::Flat(p, l) => p.draw(f, l),
            Route::Placed(p, l) => p.draw(f, l),
            Route::Lyon(p, s) => p.draw(f, s),
            #[cfg(feature = "vello")]
            Route::Vello(p, s) => p.draw_shapes(f, s),
        }
    }
}

struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

fn target(gpu: &Gpu) -> Target {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench"),
        size: wgpu::Extent3d {
            width: SIZE.0,
            height: SIZE.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Target { texture, view }
}

/// `reps` draws of `route` after a clear, one command buffer: (CPU ms to encode a draw, ms a draw from submit to
/// completion).
fn frame(gpu: &Gpu, t: &Target, route: &mut Route, now: f64, reps: usize) -> (f64, f64) {
    let start = Instant::now();
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("bench clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &t.view,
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
    for _ in 0..reps {
        let mut f = Frame {
            gpu,
            encoder: &mut encoder,
            target: &t.view,
            format: FORMAT,
            size: SIZE,
            scale: SCALE,
            now,
        };
        route.draw(&mut f);
    }
    let encoded = encoder.finish();
    let encode_ms = start.elapsed().as_secs_f64() * 1e3;
    let submitted = Instant::now();
    gpu.queue.submit([encoded]);
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let gpu_ms = submitted.elapsed().as_secs_f64() * 1e3;
    (encode_ms / reps as f64, gpu_ms / reps as f64)
}

fn read_rgba(gpu: &Gpu, t: &Target) -> Vec<u8> {
    let row = (SIZE.0 * 4).div_ceil(256) * 256;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("bench pixels"),
        size: u64::from(row * SIZE.1),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        t.texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(SIZE.1),
            },
        },
        wgpu::Extent3d {
            width: SIZE.0,
            height: SIZE.1,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let Ok(data) = buffer.slice(..).get_mapped_range() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity((SIZE.0 * SIZE.1 * 4) as usize);
    for y in 0..SIZE.1 {
        let start = (y * row) as usize;
        let (pixels, _) = data[start..start + (SIZE.0 * 4) as usize].as_chunks::<4>();
        for px in pixels {
            out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    out
}

fn median(mut v: Vec<f64>) -> f64 {
    v.retain(|x| x.is_finite());
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn word() -> Label {
    Label::new("Fox HILL vulpi", [240.0, 120.0])
        .align(Align::Center)
        .size(20.0)
        .strong()
}

/// `n` labels in a grid, each tilted about its own point.
fn grid(n: usize, mode: LabelMode) -> Vec<PlacedLabel> {
    (0..n)
        .map(|i| {
            let at = [60.0 + (i % 4) as f32 * 110.0, 40.0 + (i / 4) as f32 * 60.0];
            let l = Label::new(format!("label {i} sharp"), at)
                .align(Align::Center)
                .size(13.0);
            tilted_label(l, SIZE, SCALE, 50.0, 260.0).mode(mode)
        })
        .collect()
}

fn main() {
    let out = std::env::args()
        .skip_while(|a| a != "--out")
        .nth(1)
        .map(std::path::PathBuf::from);
    let gpu = Gpu::headless().expect("a Metal device");
    let t = target(&gpu);
    let flat = Plane::flat(SIZE, SCALE);
    let tilt = |m| vec![tilted_label(word(), SIZE, SCALE, 55.0, 260.0).mode(m)];
    // the tilt 2.5x nearer: the label covers 2.5x the pixels each way (the case the mask blurs in)
    let near = |m| {
        let mut l = word();
        l.at = [l.at[0] / 2.5, l.at[1] / 2.5];
        let plane = Plane::tilted(SIZE, SCALE * 2.5, l.at, 55.0, 0.0, 260.0);
        vec![PlacedLabel::new(l, plane).mode(m)]
    };
    let mut tilted_shapes = sample_shapes(
        [250.0, 60.0],
        Plane::tilted(SIZE, SCALE, [350.0, 120.0], 50.0, -20.0, 260.0),
    );
    let flat_shapes = sample_shapes([20.0, 60.0], flat);
    let mut both = flat_shapes.clone();
    both.append(&mut tilted_shapes);
    let routes: Vec<Make> = vec![
        (
            "nothing (a clear, the submit's floor)",
            Box::new(|g: &Gpu| Route::Flat(Box::new(LabelPass::new(g, FORMAT)), Vec::new())),
        ),
        (
            "label flat, atlas (LabelPass)",
            Box::new(|g: &Gpu| Route::Flat(Box::new(LabelPass::new(g, FORMAT)), vec![word()])),
        ),
        (
            "label tilted 55, coverage mask",
            Box::new(move |g: &Gpu| {
                Route::Placed(
                    Box::new(SharpLabelPass::new(g, FORMAT)),
                    tilt(LabelMode::Coverage),
                )
            }),
        ),
        (
            "label tilted 55, sharp (Slug)",
            Box::new(move |g: &Gpu| {
                Route::Placed(
                    Box::new(SharpLabelPass::new(g, FORMAT)),
                    tilt(LabelMode::Sharp),
                )
            }),
        ),
        (
            "label tilted 55 2.5x near, coverage mask",
            Box::new(move |g: &Gpu| {
                Route::Placed(
                    Box::new(SharpLabelPass::new(g, FORMAT)),
                    near(LabelMode::Coverage),
                )
            }),
        ),
        (
            "label tilted 55 2.5x near, sharp (Slug)",
            Box::new(move |g: &Gpu| {
                Route::Placed(
                    Box::new(SharpLabelPass::new(g, FORMAT)),
                    near(LabelMode::Sharp),
                )
            }),
        ),
        (
            "16 labels tilted 50, coverage mask",
            Box::new(|g: &Gpu| {
                Route::Placed(
                    Box::new(SharpLabelPass::new(g, FORMAT)),
                    grid(16, LabelMode::Coverage),
                )
            }),
        ),
        (
            "16 labels tilted 50, sharp (Slug)",
            Box::new(|g: &Gpu| {
                Route::Placed(
                    Box::new(SharpLabelPass::new(g, FORMAT)),
                    grid(16, LabelMode::Sharp),
                )
            }),
        ),
        (
            "paths flat + tilted, lyon (VectorPass)",
            Box::new(move |g: &Gpu| {
                Route::Lyon(Box::new(VectorPass::new(g, FORMAT)), both.clone())
            }),
        ),
    ];
    // vello's route joins only with the feature (a `mut` the other builds never use:, clippy under visual,profile)
    #[cfg(feature = "vello")]
    let routes = {
        let mut routes = routes;
        let shapes = flat_shapes.clone();
        routes.push((
            "paths flat, vello_gpu 0.3.0",
            Box::new(move |g: &Gpu| {
                Route::Vello(
                    Box::new(
                        vulpine_gpui_components::view3d::vello_layer::VelloLayer::new(
                            g, FORMAT, SIZE,
                        ),
                    ),
                    shapes.clone(),
                )
            }),
        ));
        routes
    };
    let mut rows = Vec::new();
    for (name, make) in &routes {
        let cold = Instant::now();
        let mut route = make(&gpu);
        let _ = frame(&gpu, &t, &mut route, 0.0, 1);
        let first_ms = cold.elapsed().as_secs_f64() * 1e3;
        let rgba = read_rgba(&gpu, &t);
        let e = edges(&rgba, SIZE.0, [0, 0, SIZE.0, SIZE.1]);
        let (mut cpu, mut gpu_ms) = (Vec::new(), Vec::new());
        for i in 0..SAMPLES {
            let (c, g) = frame(&gpu, &t, &mut route, 1.0 + i as f64 / 60.0, REPS);
            cpu.push(c);
            gpu_ms.push(g);
        }
        let r3 = |v: f64| (v * 1000.0).round() / 1000.0;
        let row = serde_json::json!({
            "route": name,
            "edge_px": (f64::from(e.width_px) * 100.0).round() / 100.0,
            "ramp": e.ramp,
            "solid": e.solid,
            "crossings": e.crossings,
            "gpu_ms_a_draw": r3(median(gpu_ms)),
            "encode_cpu_ms_a_draw": r3(median(cpu)),
            "first_frame_cpu_ms": (first_ms * 10.0).round() / 10.0,
        });
        eprintln!("{row}");
        rows.push(row);
    }
    let adapter = gpu.adapter.get_info();
    let doc = serde_json::json!({
        "schema": "vulpine.surface3d-sharp-vectors.v1",
        "adapter": adapter.name,
        "size_px": [SIZE.0, SIZE.1],
        "scale": SCALE,
        "reps": REPS,
        "samples": SAMPLES,
        "vello": cfg!(feature = "vello"),
        "routes": rows,
    });
    let text = serde_json::to_string_pretty(&doc).unwrap_or_default();
    println!("{text}");
    if let Some(path) = out {
        let _ = std::fs::write(path, text + "\n");
    }
}

//! Opt-in GPU-pass receipt, not a visual or whole-window performance gate. Draws on vulpine-gpui-gate's gate (a
//! dev-dependency; sha2 a dev-dependency too); no source/baseline files are written.

use super::*;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use vulpine_gpui_surface::gpu_timer::GpuTimer;
use vulpine_gpui_surface::{DeviceWish, FORMAT};

const BASELINE_SHA256: [&str; 3] = [
    "11647a44c1bd41496dc6b0496d8e3f7094d801e95662503cbb2c67ac0e72cef5",
    "751f96fbcc4a1ff1f2152d9d90e63ce75b1bdb9778e8deb368e045eb922e3532",
    "3b526670ca860f01ea27b462e3e7ab4538911ca7d64eff99a7762b19034eb59e",
];
const WARMUPS: usize = 6;
const SAMPLES: usize = 40;
const WARM_TAG: usize = usize::MAX;

fn palette() -> PlotColors {
    let rgb = PlotColors::rgb;
    let colors = [rgb(0x4dccff), rgb(0xffb33d), rgb(0xe07aff)];
    PlotColors {
        ground: rgb(0x030409),
        grid: rgb(0x1f2b3d),
        ink: rgb(0xf0f7ff),
        quiet: rgb(0x030409),
        cool: colors[0],
        mild: colors[1],
        warm: colors[2],
        empty: rgb(0x030409),
        heat: colors[0],
        mark: colors[0],
        series: std::array::from_fn(|s| colors[s % 3]),
    }
}

fn fixture(mark: Mark, ns: usize, count: usize, stacked: bool) -> ChartBody {
    let mut tops = Vec::new();
    let mut floors = Vec::new();
    let mut below = vec![0.0; count];
    for s in 0..ns {
        for (i, below) in below.iter_mut().enumerate() {
            let phase = ((i * 17 + s * 23) % 101) as f32 / 100.0;
            let height = if stacked {
                0.08 + 0.14 * phase
            } else {
                0.18 + 0.64 * phase
            };
            let floor = if stacked { *below } else { 0.0 };
            floors.push(floor);
            tops.push(floor + height);
            *below = floor + height;
        }
    }
    ChartBody::Plot(UnitPlot {
        mark,
        count,
        tops,
        floors,
        stacked,
        highlight: Some(count / 2),
        forecast: Some(count * 2 / 3),
        threshold: Some(0.5),
        band: Some((0.35, 0.55)),
        ticks: vec![0.0, 0.25, 0.5, 0.75, 1.0],
    })
}

fn scene(
    gpu: &Gpu,
    chart: ChartBody,
    pipeline: Option<&wgpu::RenderPipeline>,
    size: (u32, u32),
    scale: f32,
) -> ChartScene {
    chart.check().expect("valid bounded fixture");
    let mut scene = ChartScene::new(
        gpu,
        FORMAT,
        chart,
        palette(),
        Tiling::default(),
        Unveil::Still,
    );
    if let Some(pipeline) = pipeline {
        // Auto-layout bind groups are pipeline-specific, even for identical binding declarations.
        scene.bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("chart cost bind group"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene.uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: scene.data.as_entire_binding(),
                },
            ],
        });
        scene.pipeline = pipeline.clone();
    }
    gpu.queue
        .write_buffer(&scene.data, 0, &bytes(&pack(&scene.chart)));
    gpu.queue.write_buffer(
        &scene.uniforms,
        0,
        &bytes(&uniform_floats(
            &scene.chart,
            &scene.palette,
            scene.shape,
            size,
            scale,
            1.0,
        )),
    );
    scene.set_moving(false);
    scene
}

// Same pipeline/bind/triangle as ChartScene::draw. Uploads precede warmup;
// resolve/map/submit/wait CPU costs are outside the measured GPU span.
fn frame(
    gpu: &Gpu,
    timer: &mut GpuTimer,
    view: &wgpu::TextureView,
    draw: Option<(&ChartScene, usize)>,
) -> Vec<(usize, f32)> {
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("chart cost"),
        });
    // Apple's timestamps resolve in the NEXT submission, not the pass's own submission.
    let read = timer.collect(&gpu.device, &mut encoder);
    if let Some((scene, tag)) = draw {
        let stamp = timer
            .begin(1)
            .expect("a free timestamp slot after bounded wait");
        let [r, g, b, _] = scene.palette.ground;
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("chart"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(r),
                            g: f64::from(g),
                            b: f64::from(b),
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: Some(wgpu::RenderPassTimestampWrites {
                    query_set: timer.query_set(),
                    beginning_of_pass_write_index: Some(stamp.begin(0)),
                    end_of_pass_write_index: Some(stamp.end(0)),
                }),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&scene.pipeline);
            pass.set_bind_group(0, &scene.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        timer.finish(stamp, tag);
    }
    let submitted = {
        let _submit = gpu.submitting();
        gpu.queue.submit([encoder.finish()])
    };
    gpu.device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submitted),
            timeout: Some(Duration::from_secs(5)),
        })
        .expect("chart cost submission completed within five seconds");
    read
}

fn record(samples: &mut [Vec<f32>; 2], rows: Vec<(usize, f32)>) {
    for (tag, ms) in rows {
        assert!(
            ms.is_finite() && ms > 0.0,
            "unusable timestamp: tag={tag}, ms={ms}"
        );
        if tag != WARM_TAG {
            samples.get_mut(tag).expect("known version tag").push(ms);
        }
    }
}

fn distribution(ms: &[f32]) -> (f32, f32) {
    let mut sorted = ms.to_vec();
    sorted.sort_by(f32::total_cmp);
    let n = sorted.len();
    (
        (sorted[(n - 1) / 2] + sorted[n / 2]) * 0.5,
        sorted[(95 * n).div_ceil(100) - 1],
    )
}

#[test]
#[ignore = "Metal GPU timestamps; release builds only, on an otherwise idle Mac, run by name"]
fn cartesian_shader_cost_receipt() {
    // A runtime precondition: ignored benchmarks must still compile in debug builds.
    let debug_build = cfg!(debug_assertions);
    assert!(!debug_build, "use --release for cost evidence");
    let path = std::env::var_os("CHART_BASELINE_WGSL")
        .expect("set CHART_BASELINE_WGSL to a pinned baseline capture");
    let baseline = std::fs::read(path).expect("read explicit baseline capture");
    let baseline_hash = format!("{:x}", Sha256::digest(&baseline));
    assert!(
        BASELINE_SHA256.contains(&baseline_hash.as_str()),
        "not a pinned original or accepted-exemplar shader capture: {baseline_hash}"
    );
    let current_hash = format!("{:x}", Sha256::digest(SHADER.as_bytes()));
    assert_ne!(
        current_hash, baseline_hash,
        "baseline and candidate must differ"
    );
    let baseline = String::from_utf8(baseline).expect("baseline WGSL is UTF-8");
    let gpu = Gpu::headless_with(&DeviceWish {
        features: wgpu::Features::TIMESTAMP_QUERY,
        ..DeviceWish::default()
    })
    .expect("headless Metal device");
    let old = compile_source(&gpu.device, FORMAT, baseline.into());
    let current = pipeline(&gpu, FORMAT);
    let info = gpu.adapter.get_info();
    println!(
        "{}",
        json!({
            "kind": "chart_cost_context_v1", "adapter": info.name,
            "device_type": format!("{:?}", info.device_type), "format": format!("{FORMAT:?}"),
            "baseline_sha256": baseline_hash, "current_sha256": current_hash,
            "baseline_kind": if baseline_hash == BASELINE_SHA256[0] {
                "pre-material"
            } else if baseline_hash == BASELINE_SHA256[1] {
                "accepted-exemplar"
            } else {
                "all-family-signal"
            },
            "debug_assertions": debug_build,
            "warmups_per_version": WARMUPS, "samples_per_version": SAMPLES,
            "scope": "one clear/store chart GPU pass; no uploads, readback, labels or compositing",
        })
    );
    let started = Instant::now();
    for (site, size, scale) in [
        ("card", (680, 264), 2.0),
        ("stage", (524, 478), 1.0),
        ("stage", (1048, 956), 2.0),
    ] {
        for mark in [Mark::Bar, Mark::Line, Mark::Area, Mark::Step] {
            for ns in [1, 3] {
                for count in [6, MAX_VALUES] {
                    let stack_modes: &[bool] = if mark == Mark::Bar && ns == 3 {
                        &[false, true]
                    } else if mark == Mark::Area {
                        &[true]
                    } else {
                        &[false]
                    };
                    for &stacked in stack_modes {
                        let chart = fixture(mark, ns, count, stacked);
                        let scenes = [
                            scene(&gpu, chart.clone(), Some(&old), size, scale),
                            scene(&gpu, chart, Some(&current), size, scale),
                        ];
                        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                            label: Some("chart cost target"),
                            size: wgpu::Extent3d {
                                width: size.0,
                                height: size.1,
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: FORMAT,
                            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                            view_formats: &[],
                        });
                        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                        let mut timer =
                            GpuTimer::new(&gpu).expect("timestamp queries must be supported");
                        let mut samples: [Vec<f32>; 2] =
                            std::array::from_fn(|_| Vec::with_capacity(SAMPLES));
                        for round in 0..WARMUPS + SAMPLES {
                            // Alternate AB/BA each round to reduce ordering/thermal bias.
                            for version in [round % 2, 1 - round % 2] {
                                assert!(
                                    started.elapsed() < Duration::from_secs(180),
                                    "bounded cost run exceeded three minutes"
                                );
                                let tag = if round < WARMUPS { WARM_TAG } else { version };
                                record(
                                    &mut samples,
                                    frame(&gpu, &mut timer, &view, Some((&scenes[version], tag))),
                                );
                            }
                        }
                        // No extra timed draw: drain the final resolve/map work.
                        for _ in 0..6 {
                            record(&mut samples, frame(&gpu, &mut timer, &view, None));
                        }
                        assert_eq!(
                            timer.unreadable,
                            [0; vulpine_gpui_surface::gpu_timer::PASSES]
                        );
                        assert_eq!(
                            [samples[0].len(), samples[1].len()],
                            [SAMPLES; 2],
                            "missing/extra tagged samples"
                        );
                        assert_eq!(gpu.errors(), 0, "no uncaptured validation/device errors");
                        assert!(!gpu.is_lost(), "device stayed healthy");
                        let (old_median, old_p95) = distribution(&samples[0]);
                        let (new_median, new_p95) = distribution(&samples[1]);
                        println!(
                            "{}",
                            json!({
                                "kind": "chart_gpu_cost_v1", "site": site, "pixels": [size.0, size.1],
                                "scale": scale, "mark": mark.word(), "series": ns, "values": count, "stacked": stacked,
                                "timer_direct": timer.direct(), "timer_unreadable": timer.unreadable,
                                "baseline": {"median_ms": old_median, "p95_ms": old_p95, "samples_ms": &samples[0]},
                                "current": {"median_ms": new_median, "p95_ms": new_p95, "samples_ms": &samples[1]},
                                "delta_median_ms": new_median - old_median, "delta_p95_ms": new_p95 - old_p95,
                            })
                        );
                    }
                }
            }
        }
    }
}

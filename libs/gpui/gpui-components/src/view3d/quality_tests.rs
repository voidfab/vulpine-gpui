//! The ladder and the low-power rule: what drops a rung, what holds the cheapest, what stops; the governor stepping
//! down on GPU time over budget and back up under it; a fixed choice holding.

use super::quality::*;
use vulpine_gpui_surface::gpu_timer::{pass_ticks, GpuTimer};

/// A device with GPU timestamps (the filaments' `wish`, which left with the scenes).
fn timestamps() -> vulpine_gpui_surface::DeviceWish {
    vulpine_gpui_surface::DeviceWish {
        features: vulpine_gpui_surface::wgpu::Features::TIMESTAMP_QUERY,
        ..vulpine_gpui_surface::DeviceWish::default()
    }
}

const RUNGS: [Rung; 3] = [
    Rung::new("full", 2.0),
    Rung::new("medium", 1.0),
    Rung::new("low", 0.5),
];

fn power(words: &str) -> Power {
    Power::parse(words).expect(words)
}

#[test]
fn the_low_power_rule_drops_a_rung_holds_the_cheapest_or_stops() {
    assert_eq!(rule(power("ac")), PowerCap::Drop(0));
    assert_eq!(rule(power("battery")), PowerCap::Drop(1));
    assert_eq!(rule(power("thermal-fair")), PowerCap::Drop(1));
    assert_eq!(rule(power("battery+thermal-fair")), PowerCap::Drop(2));
    assert_eq!(rule(power("lpm")), PowerCap::Cheapest);
    assert_eq!(rule(power("thermal-serious")), PowerCap::Cheapest);
    assert_eq!(
        rule(power("lpm+thermal-serious")),
        PowerCap::Stop(Stop::LowPowerHot)
    );
    assert_eq!(
        rule(power("thermal-critical")),
        PowerCap::Stop(Stop::ThermalCritical)
    );
    assert_eq!(Power::parse("solar"), None);
}

#[test]
fn the_rule_caps_every_choice_and_never_raises_one() {
    let mut g = Governor::new(&RUNGS, Choice::Auto);
    assert_eq!(g.verdict(), Verdict::Run(0));
    g.set_power(power("battery"));
    assert_eq!(g.verdict(), Verdict::Run(1), "battery: one down");
    g.set_power(power("battery+thermal-fair"));
    assert_eq!(g.verdict(), Verdict::Run(2));
    g.set_choice(Choice::Fixed(2));
    g.set_power(power("battery"));
    assert_eq!(g.verdict(), Verdict::Run(2), "never below the cheapest");
    g.set_choice(Choice::Fixed(0));
    g.set_power(power("lpm"));
    assert_eq!(g.verdict(), Verdict::Run(2), "Low Power Mode: the cheapest");
    g.set_power(power("thermal-critical"));
    assert_eq!(g.verdict(), Verdict::Stopped(Stop::ThermalCritical));
    g.set_power(power("ac"));
    assert_eq!(g.verdict(), Verdict::Run(0), "power back: the choice again");
}

#[test]
fn auto_steps_down_over_budget_and_climbs_back_under_it() {
    let mut g = Governor::new(&RUNGS, Choice::Auto);
    // one slow frame is not a trend
    g.observe(0, 3.0);
    assert_eq!(g.verdict(), Verdict::Run(0));
    for _ in 1..OVER_FRAMES {
        g.observe(0, 3.0);
    }
    assert_eq!(g.verdict(), Verdict::Run(1), "six frames over 2 ms: medium");
    // over again at medium: low
    for _ in 0..OVER_FRAMES {
        g.observe(1, 1.4);
    }
    assert_eq!(g.verdict(), Verdict::Run(2));
    // over at the cheapest stays there (nothing below)
    for _ in 0..OVER_FRAMES * 3 {
        g.observe(2, 0.9);
    }
    assert_eq!(g.verdict(), Verdict::Run(2));
    assert_eq!(g.steps, (2, 0));
    // a frame under budget but not far under: no climb
    for _ in 0..UNDER_FRAMES * 2 {
        g.observe(2, 0.3);
    }
    assert_eq!(g.verdict(), Verdict::Run(2));
    // far under for two seconds: one up
    for _ in 0..UNDER_FRAMES {
        g.observe(2, 0.1);
    }
    assert_eq!(g.verdict(), Verdict::Run(1));
    assert_eq!(g.steps, (2, 1));
    // a slow frame breaks the run
    for _ in 0..UNDER_FRAMES - 1 {
        g.observe(1, 0.1);
    }
    g.observe(1, 0.6);
    g.observe(1, 0.1);
    assert_eq!(g.verdict(), Verdict::Run(1));
}

#[test]
fn a_rung_the_power_rule_lowered_does_not_climb_on_its_own() {
    let mut g = Governor::new(&RUNGS, Choice::Auto);
    g.set_power(power("battery"));
    assert_eq!(g.verdict(), Verdict::Run(1));
    for _ in 0..UNDER_FRAMES * 3 {
        g.observe(1, 0.05);
    }
    assert_eq!(g.verdict(), Verdict::Run(1), "battery holds it one down");
    assert_eq!(g.steps, (0, 0));
}

#[test]
fn a_fixed_choice_holds_its_rung_whatever_the_gpu_says() {
    let mut g = Governor::new(&RUNGS, Choice::Fixed(0));
    for _ in 0..OVER_FRAMES * 4 {
        g.observe(0, 9.0);
    }
    assert_eq!(g.verdict(), Verdict::Run(0));
    g.set_choice(Choice::Fixed(7));
    assert_eq!(
        g.verdict(),
        Verdict::Run(2),
        "a rung past the end is the cheapest"
    );
}

#[test]
fn the_control_cycles_auto_then_each_rung() {
    let mut c = Choice::Auto;
    let mut words = vec![c.word(&RUNGS)];
    for _ in 0..4 {
        c = c.next(&RUNGS);
        words.push(c.word(&RUNGS));
    }
    assert_eq!(words, ["auto", "full", "medium", "low", "auto"]);
    assert_eq!(Choice::parse("medium", &RUNGS), Some(Choice::Fixed(1)));
    assert_eq!(Choice::parse("auto", &RUNGS), Some(Choice::Auto));
    assert_eq!(Choice::parse("ultra", &RUNGS), None);
}

#[test]
fn the_readout_carries_the_rung_the_stop_and_the_power() {
    let readout = LadderState::default();
    let mut g = Governor::new(&RUNGS, Choice::Fixed(1));
    g.set_power(power("battery+thermal-fair"));
    readout.store(&g, g.verdict());
    readout.measured(0.4321);
    let r = readout.read();
    assert_eq!(r.rung, 2);
    assert_eq!(r.choice, Choice::Fixed(1));
    assert_eq!(r.stopped, None);
    assert_eq!(r.power, power("battery+thermal-fair"));
    assert!((r.gpu_ms - 0.432).abs() < 1e-6, "{}", r.gpu_ms);
    assert_eq!(r.measured, 1);
    assert_eq!(r.power.words(), "battery, thermal fair");
    // stopped: the rung shown stays the last one drawn
    g.set_power(power("thermal-critical"));
    readout.store(&g, g.verdict());
    let r = readout.read();
    assert_eq!((r.rung, r.stopped), (2, Some(Stop::ThermalCritical)));
    assert_eq!(power("lpm").words(), "Low Power Mode");
}

#[test]
fn a_frame_is_the_sum_of_its_passes_and_a_pass_that_wrote_nothing_spoils_it() {
    let words = |w: &[u64]| -> Vec<u8> { w.iter().flat_map(|v| v.to_ne_bytes()).collect() };
    assert_eq!(
        pass_ticks(&words(&[100, 150, 160, 200, 210, 260]), 3),
        Ok(140)
    );
    assert_eq!(pass_ticks(&words(&[100, 150]), 1), Ok(50));
    assert_eq!(
        pass_ticks(&words(&[100, 100]), 1),
        Ok(0),
        "a pass too short to tick"
    );
    assert_eq!(
        pass_ticks(&words(&[100, 150, 0, 0, 210, 260]), 3),
        Err(1),
        "a pass unwritten"
    );
    assert_eq!(
        pass_ticks(&words(&[100, 90]), 1),
        Err(0),
        "an end before its start"
    );
    assert_eq!(pass_ticks(&words(&[100, 150]), 2), Err(1), "short data");
}

/// One frame's pass on the target (a cleared view and one triangle: Apple's GPU writes no stamps for a pass that
/// draws nothing), timed by `timer` when it has a free slot; returns the times read back.
fn timed_frame(
    gpu: &vulpine_gpui_surface::Gpu,
    timer: &mut GpuTimer,
    target: &Target,
) -> Vec<(usize, f32)> {
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("quality"),
        });
    let read = timer.collect(&gpu.device, &mut encoder);
    let stamp = timer.begin(1);
    {
        let writes = stamp.map(|s| wgpu::RenderPassTimestampWrites {
            query_set: timer.query_set(),
            beginning_of_pass_write_index: Some(s.begin(0)),
            end_of_pass_write_index: Some(s.end(0)),
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("quality clear"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: writes,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&target.pipeline);
        pass.draw(0..3, 0..1);
    }
    if let Some(stamp) = stamp {
        timer.finish(stamp, 0);
    }
    gpu.queue.submit([encoder.finish()]);
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    read
}

struct Target {
    view: wgpu::TextureView,
    pipeline: wgpu::RenderPipeline,
}

const TRIANGLE: &str = "@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = array(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    return vec4f(p[i], 0.0, 1.0);
}
@fragment fn fs() -> @location(0) vec4f { return vec4f(0.2, 0.4, 0.6, 1.0); }";

fn target(gpu: &vulpine_gpui_surface::Gpu, size: u32) -> Target {
    let module = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("quality triangle"),
            source: wgpu::ShaderSource::Wgsl(TRIANGLE.into()),
        });
    let pipeline = gpu
        .device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("quality triangle"),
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
                targets: &[Some(wgpu::TextureFormat::Bgra8Unorm.into())],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
    let view = gpu
        .device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("quality target"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default());
    Target { view, pipeline }
}

/// On an integrated GPU (Apple silicon's unified memory) the device maps a buffer the GPU wrote, so the frame timer
/// resolves its stamps into the buffer it reads and copies nothing; it still reads times back.
#[test]
fn on_an_integrated_gpu_the_timer_reads_the_buffer_its_stamps_resolve_into() {
    let gpu = vulpine_gpui_surface::Gpu::headless_with(&timestamps()).expect("a Metal device");
    let integrated = gpu.adapter.get_info().device_type == wgpu::DeviceType::IntegratedGpu;
    assert_eq!(
        gpu.caps.has(wgpu::Features::MAPPABLE_PRIMARY_BUFFERS),
        integrated,
        "{:?}",
        gpu.adapter.get_info()
    );
    let mut timer = GpuTimer::new(&gpu).expect("GPU timestamps");
    assert_eq!(timer.direct(), integrated);
    let view = target(&gpu, 64);
    let mut times = Vec::new();
    for _ in 0..12 {
        times.extend(timed_frame(&gpu, &mut timer, &view));
    }
    assert!(
        times.len() >= 4,
        "{} times read back in 12 frames (unreadable by pass: {:?})",
        times.len(),
        timer.unreadable
    );
    assert!(times
        .iter()
        .all(|(rung, ms)| *rung == 0 && ms.is_finite() && *ms >= 0.0));
}

/// A scene that clears its target (the readback's subject: what is read, not how it was drawn).
struct Clear;

impl vulpine_gpui_surface::Scene3d for Clear {
    fn draw(&mut self, frame: &mut vulpine_gpui_surface::Frame<'_>) -> vulpine_gpui_surface::Wake {
        let _ = frame
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("quality clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: frame.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.2,
                            g: 0.4,
                            b: 0.6,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        vulpine_gpui_surface::Wake::Idle
    }
}

fn median_p90(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2], v[v.len() * 9 / 10])
}

/// The offscreen readback (draw, texture to buffer, map, convert) at a view's size, wall ms. Prints one `QUALITY-BENCH`
/// JSON line; run by hand:
/// `cargo test --features view3d --lib view3d::quality_tests::readback_timings -- --ignored --nocapture`.
#[test]
#[ignore = "prints a timing, run by hand"]
fn readback_timings() {
    let gpu = vulpine_gpui_surface::Gpu::headless_with(&timestamps()).expect("a Metal device");
    let info = gpu.adapter.get_info();
    let mut rows = Vec::new();
    for (w, h) in [(640u32, 400u32), (1280, 800), (2560, 1600)] {
        let mut ms = Vec::new();
        let mut sum = 0u64;
        for i in 0..43 {
            let t = std::time::Instant::now();
            let picture =
                vulpine_gpui_surface::offscreen::render(&gpu, &mut Clear, (w, h), 2.0, 0.0)
                    .unwrap();
            let took = t.elapsed().as_secs_f64() * 1e3;
            if i >= 3 {
                ms.push(took);
            }
            sum = picture.rgba.iter().map(|b| u64::from(*b)).sum();
        }
        let (median, p90) = median_p90(ms);
        rows.push(format!(
            "{{\"size\":\"{w}x{h}\",\"n\":40,\"median_ms\":{median:.3},\"p90_ms\":{p90:.3},\"pixel_sum\":{sum}}}"
        ));
    }
    println!(
        "QUALITY-BENCH {{\"adapter\":\"{}\",\"type\":\"{:?}\",\"mappable\":{},\"offscreen\":[{}]}}",
        info.name,
        info.device_type,
        gpu.caps.has(wgpu::Features::MAPPABLE_PRIMARY_BUFFERS),
        rows.join(",")
    );
    // the frame timer, each way on the same device: wall ms a timed frame (collect, resolve, submit, wait) and the
    // frames from a stamp to its time read back
    if !gpu.caps.has(wgpu::Features::MAPPABLE_PRIMARY_BUFFERS) {
        return;
    }
    let view = target(&gpu, 256);
    for (way, mut timer) in [
        ("staged", GpuTimer::staged(&gpu).unwrap()),
        ("direct", GpuTimer::new(&gpu).unwrap()),
    ] {
        let mut ms = Vec::new();
        let mut read = 0usize;
        for i in 0..620 {
            let t = std::time::Instant::now();
            let got = timed_frame(&gpu, &mut timer, &view);
            let took = t.elapsed().as_secs_f64() * 1e3;
            if i >= 20 {
                ms.push(took);
                read += got.len();
            }
        }
        let (median, p90) = median_p90(ms);
        println!(
            "QUALITY-TIMER {{\"way\":\"{way}\",\"direct\":{},\"frames\":600,\"read\":{read},\"median_ms\":{median:.4},\"p90_ms\":{p90:.4},\"buffers\":{}}}",
            timer.direct(),
            if timer.direct() { 3 } else { 4 }
        );
    }
}

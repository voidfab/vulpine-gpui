//! The echo drawn headless on a Metal device of its own. At rest the pass is the scene alone and holds no texture; on a
//! flat field the GPU's loop is the CPU twin's pixel; an overdriven loop stays under its headroom off the seed for 600
//! frames, never white; when the voice stops the loop unwinds, answers Idle and lets go.

use std::cell::Cell;
use std::rc::Rc;

use super::{Echo, EchoDrive, EchoIn, EchoLook, EchoPass, Twin, Wake};
use crate::passes::shaders::TimedShaders;
use crate::passes::{wgpu, Frame, Gpu, OutputColor, Scene3d, FORMAT};
use vulpine_gpui_surface::offscreen::{render, render_float, Offscreen};

const SIZE: (u32, u32) = (96, 96);

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

const DISC: &str = r#"
struct FullOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(p.x, 1.0 - p.y);
    return o;
}

struct U { notch: vec4f };
@group(0) @binding(0) var<uniform> u: U;

@fragment
fn fs_disc(i: FullOut) -> @location(0) vec4f {
    let p = i.uv - vec2f(0.5);
    let d = length(p);
    if (d > 0.16) { return vec4f(0.0); }
    let a = atan2(p.y, p.x);
    if (abs(a - u.notch.x) < 0.5 && d > 0.08) { return vec4f(0.165, 0.94, 0.98, 1.0); }
    return vec4f(0.063, 0.18, 0.682, 1.0);
}
"#;

/// A vulpi-blue disc with a cyan notch at the centre, on a transparent ground; the notch walks while `moving` says so
/// (and the scene asks for frames), else it rests.
struct Disc {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    moving: Rc<Cell<bool>>,
    notch: f32,
}

impl Disc {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, moving: Rc<Cell<bool>>) -> Disc {
        let device = &gpu.device;
        let module = device.timed_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("disc"),
            source: wgpu::ShaderSource::Wgsl(DISC.into()),
        });
        let pipeline = device.timed_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("disc"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_disc"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("disc"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("disc"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        Disc {
            pipeline,
            uniforms,
            bind,
            moving,
            notch: 0.0,
        }
    }
}

impl Scene3d for Disc {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        if self.moving.get() {
            self.notch += 0.2;
        }
        let block = [self.notch, 0.0f32, 0.0, 0.0];
        let bytes: Vec<u8> = block.iter().flat_map(|v| v.to_le_bytes()).collect();
        f.gpu.queue.write_buffer(&self.uniforms, 0, &bytes);
        let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("disc"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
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
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
        if self.moving.get() {
            Wake::Frame
        } else {
            Wake::Idle
        }
    }
}

/// A flat premultiplied field of `c`, at rest.
fn flat(c: [f64; 4]) -> impl FnMut(&mut Frame<'_>) -> Wake {
    move |f: &mut Frame<'_>| {
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("flat"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: c[0],
                        g: c[1],
                        b: c[2],
                        a: c[3],
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        Wake::Idle
    }
}

/// A drive the test steers: live or not, at a level.
fn driven(look: EchoLook, input: Rc<Cell<EchoIn>>) -> impl FnMut(f64) -> Echo {
    let mut drive = EchoDrive::new(look);
    move |now| drive.step(&input.get(), now)
}

#[test]
fn at_rest_the_pass_is_the_scene_alone_and_holds_nothing() {
    let gpu = gpu();
    let still = Rc::new(Cell::new(false));
    let mut alone = Disc::new(&gpu, FORMAT, still.clone());
    let want = render(&gpu, &mut alone, SIZE, 1.0, 0.0).expect("drawn");
    let mut pass = EchoPass::new(&gpu, FORMAT, Disc::new(&gpu, FORMAT, still), |_| Echo::OFF);
    for k in 0..3 {
        let got = render(&gpu, &mut pass, SIZE, 1.0, f64::from(k) / 60.0).expect("drawn");
        assert_eq!(got.rgba, want.rgba, "frame {k}: the scene alone");
        assert_eq!(got.wake, Wake::Idle, "frame {k}: the scene's own answer");
        assert!(!pass.running(), "no texture held at rest");
    }
}

/// A scene that wakes itself at its own time at rest (a face breathing on its stepped clock answers `Wake::At`) keeps
/// that answer through the pass: with the echo off, and once a reply's echo has unwound (the pass lets go of its loop
/// and answers what the scene answers). Never a frame loop, never narrowed to `Wake::Idle`, which would stop the breath
/// until the next line.
#[test]
fn a_scenes_own_time_at_rest_passes_through_the_echo() {
    let gpu = gpu();
    let c = [0.2f64, 0.1, 0.4, 0.5];
    let moving = Rc::new(Cell::new(true));
    let seen = moving.clone();
    let timed = move |f: &mut Frame<'_>| {
        let _ = flat(c)(f);
        if seen.get() {
            Wake::Frame
        } else {
            Wake::At(f.now + 0.5)
        }
    };
    let mut off = EchoPass::new(&gpu, FORMAT, timed.clone(), |_| Echo::OFF);
    moving.set(false);
    let got = render(&gpu, &mut off, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(
        got.wake,
        Wake::At(0.5),
        "the echo off: the scene's own answer"
    );
    moving.set(true);
    let input = Rc::new(Cell::new(EchoIn {
        active: true,
        level: 0.5,
        reduced_motion: false,
    }));
    let mut live = EchoPass::new(&gpu, FORMAT, timed, driven(EchoLook::GENTLE, input.clone()));
    let target = Offscreen::new(&gpu, SIZE);
    let mut rested = None;
    for k in 0..400u32 {
        if k == 120 {
            // The reply ends: the voice stops and the face comes to rest, asking for its next step.
            input.set(EchoIn::default());
            moving.set(false);
        }
        let now = f64::from(k) / 60.0;
        let wake = target.draw(&gpu, &mut live, now, 1.0);
        if wake != Wake::Frame {
            rested = Some((now, wake));
            break;
        }
    }
    let (now, wake) = rested.expect("the loop unwinds");
    assert_eq!(
        wake,
        Wake::At(now + 0.5),
        "the unwound pass keeps the scene's own time"
    );
    assert!(!live.running(), "and holds no texture");
}

#[test]
fn on_a_flat_field_the_gpu_loop_is_the_twins_pixel() {
    let gpu = gpu();
    let c = [0.2f32, 0.1, 0.4, 0.5];
    let echo = Echo {
        gain: 1.6,
        hue: 0.3,
        ..Echo::OFF
    };
    let color = OutputColor::ExtendedSrgb;
    let mut pass = EchoPass::new(&gpu, color.format(), flat(c.map(f64::from)), move |_| echo);
    let target = Offscreen::with_color(&gpu, SIZE, color);
    let frames = 12;
    for k in 0..frames {
        let _ = target.draw(&gpu, &mut pass, f64::from(k) / 60.0, 1.0);
    }
    let pic = render_float(&gpu, &mut pass, SIZE, 1.0, f64::from(frames) / 60.0).expect("drawn");
    let mut want = [0.0f32; 4];
    for _ in 0..=frames {
        want = echo.pixel(c, want);
    }
    let got = pic.rgba[(48 * SIZE.0 + 48) as usize];
    for ch in 0..4 {
        assert!(
            (got[ch] - want[ch]).abs() < 4e-3,
            "channel {ch}: the GPU {got:?} against the twin {want:?}"
        );
    }
}

#[test]
fn an_overdriven_loop_stays_under_its_headroom_on_the_gpu_for_600_frames() {
    let gpu = gpu();
    let color = OutputColor::ExtendedSrgb;
    let still = Rc::new(Cell::new(false));
    let mut alone = Disc::new(&gpu, color.format(), still.clone());
    let seed = render_float(&gpu, &mut alone, SIZE, 1.0, 0.0).expect("drawn");
    let input = Rc::new(Cell::new(EchoIn {
        active: true,
        level: 0.6,
        reduced_motion: false,
    }));
    let mut pass = EchoPass::new(
        &gpu,
        color.format(),
        Disc::new(&gpu, color.format(), still),
        driven(EchoLook::OVERDRIVE, input),
    );
    let target = Offscreen::with_color(&gpu, SIZE, color);
    for k in 0..600u32 {
        let now = f64::from(k) / 60.0;
        let wake = if k % 100 == 99 {
            let pic = render_float(&gpu, &mut pass, SIZE, 1.0, now).expect("drawn");
            let mut white = 0;
            for (i, p) in pic.rgba.iter().enumerate() {
                if seed.rgba[i][3] > 0.0 {
                    continue;
                }
                for (ch, v) in p.iter().enumerate() {
                    assert!(
                        *v < 1.0,
                        "frame {k}, pixel {i}, channel {ch}: {v} reached the headroom"
                    );
                }
                if p[0].min(p[1]).min(p[2]) >= 0.97 {
                    white += 1;
                }
            }
            assert_eq!(white, 0, "frame {k}: never white");
            pic.wake
        } else {
            target.draw(&gpu, &mut pass, now, 1.0)
        };
        assert_eq!(wake, Wake::Frame, "frame {k}: overdriven, never at rest");
    }
    assert!(pass.state().gain > 1.0);
}

#[test]
fn when_the_voice_stops_the_loop_unwinds_answers_idle_and_lets_go() {
    let gpu = gpu();
    let moving = Rc::new(Cell::new(true));
    let mut alone = Disc::new(&gpu, FORMAT, Rc::new(Cell::new(false)));
    let input = Rc::new(Cell::new(EchoIn {
        active: true,
        level: 0.5,
        reduced_motion: false,
    }));
    let mut pass = EchoPass::new(
        &gpu,
        FORMAT,
        Disc::new(&gpu, FORMAT, moving.clone()),
        driven(EchoLook::GENTLE, input.clone()),
    );
    let target = Offscreen::new(&gpu, SIZE);
    let mut rested = None;
    for k in 0..400u32 {
        if k == 120 {
            // The reply ends: the voice stops and the face comes to rest.
            input.set(EchoIn::default());
            moving.set(false);
        }
        let wake = target.draw(&gpu, &mut pass, f64::from(k) / 60.0, 1.0);
        if k < 120 {
            assert!(pass.running(), "frame {k}: the loop runs while it speaks");
            assert_eq!(wake, Wake::Frame);
        }
        if wake == Wake::Idle {
            // The frame that answers Idle is the one that let go of the textures.
            assert!(
                !pass.running(),
                "frame {k}: the textures are let go at rest"
            );
            rested = Some(k);
            break;
        }
    }
    let at = rested.expect("the loop came to rest");
    let fall = (EchoLook::GENTLE.fall * 60.0) as u32;
    assert!(
        at <= 120 + fall + 15,
        "at rest {} frames after the voice stopped",
        at - 120
    );
    // The picture left on the drawable is the scene alone: the disc with its notch where the walking one stopped.
    let mut walked = Disc::new(&gpu, FORMAT, Rc::new(Cell::new(true)));
    for _ in 0..120 {
        let _ = render(&gpu, &mut walked, SIZE, 1.0, 0.0);
    }
    walked.moving.set(false);
    let want = render(&gpu, &mut walked, SIZE, 1.0, 0.0).expect("drawn");
    let _ = render(&gpu, &mut alone, SIZE, 1.0, 0.0);
    assert_eq!(
        target.read_rgba(&gpu),
        want.rgba,
        "at rest the window shows the face alone"
    );
}

/// The disc the WGSL draws (`fs_disc`, the notch at 0), on the CPU at texel centres: the twin's seed.
fn disc_seed(size: (u32, u32)) -> Vec<[f32; 4]> {
    let (w, h) = size;
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let p = [
                (x as f32 + 0.5) / w as f32 - 0.5,
                (y as f32 + 0.5) / h as f32 - 0.5,
            ];
            let d = (p[0] * p[0] + p[1] * p[1]).sqrt();
            if d > 0.16 {
                [0.0; 4]
            } else if p[1].atan2(p[0]).abs() < 0.5 && d > 0.08 {
                [0.165, 0.94, 0.98, 1.0]
            } else {
                [0.063, 0.18, 0.682, 1.0]
            }
        })
        .collect()
}

#[test]
fn the_gpu_loop_is_the_twin_on_the_disc_zoomed_turned_and_shifted() {
    let gpu = gpu();
    let color = OutputColor::ExtendedSrgb;
    let echo = Echo {
        zoom: 1.05,
        turn: 0.1,
        shift: [0.02, -0.01],
        hue: 0.2,
        gain: 0.9,
        ..Echo::OFF
    };
    let still = Rc::new(Cell::new(false));
    let scene = Disc::new(&gpu, color.format(), still);
    let mut pass = EchoPass::new(&gpu, color.format(), scene, move |_| echo);
    let target = Offscreen::with_color(&gpu, SIZE, color);
    let seed = disc_seed(SIZE);
    let mut twin = Twin::new(SIZE);
    let frames = 8;
    for k in 0..frames {
        let _ = target.draw(&gpu, &mut pass, f64::from(k) / 60.0, 1.0);
        twin.step(&seed, &echo);
    }
    twin.step(&seed, &echo);
    let pic = render_float(&gpu, &mut pass, SIZE, 1.0, f64::from(frames) / 60.0).expect("drawn");
    let (mut sum, mut worst, mut lit) = (0.0f32, 0.0f32, 0usize);
    for (i, (got, want)) in pic.rgba.iter().zip(&twin.frame).enumerate() {
        if seed[i][3] == 0.0 && want[3] > 0.05 {
            lit += 1;
        }
        for (g, w) in got.iter().zip(want) {
            let d = (g - w).abs();
            sum += d;
            worst = worst.max(d);
        }
    }
    let mean = sum / (pic.rgba.len() * 4) as f32;
    eprintln!("gpu against twin: mean {mean:.5}, worst {worst:.4}, {lit} echo pixels off the seed");
    assert!(lit > 200, "the echo shows off the seed: {lit} pixels");
    assert!(mean < 0.004, "the GPU is the twin on average: {mean}");
    assert!(
        worst < 0.12,
        "and nowhere far from it (the notch's edge, the taps' sub-texel steps): {worst}"
    );
}

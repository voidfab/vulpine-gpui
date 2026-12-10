//! The datamosh hand-over drawn headless on a Metal device of its own. At rest the pass is the scene alone; a hand-over
//! drags the outgoing picture (the GPU held to the CPU twin's frames), ends on the incoming scene's own picture,
//! answers what that scene answers and lets go; with no mosh picked or under Reduce Motion it is a swap.

use super::{MoshControl, MoshPass};
use crate::mosh::{FloatImage, Mosh, Twin};
use crate::passes::{wgpu, Frame, Gpu, OutputColor, Scene3d, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::{render, render_float, FloatPicture};

const SIZE: (u32, u32) = (64, 48);
const DURATION: f64 = 0.5;

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

const PICTURE: &str = r#"
struct FullOut {
    @builtin(position) pos: vec4f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}

struct U { kind: vec4f };
@group(0) @binding(0) var<uniform> u: U;

@fragment
fn fs(i: FullOut) -> @location(0) vec4f {
    let p = vec2u(i.pos.xy);
    if (u.kind.x < 0.5) {
        if (((p.x / 8u) + (p.y / 8u)) % 2u == 0u) { return vec4f(0.9, 0.2, 0.1, 1.0); }
        return vec4f(0.1, 0.1, 0.4, 1.0);
    }
    let t = f32(((p.x + 3u) / 6u) % 2u);
    return vec4f(t, 0.3, 1.0 - t, 1.0);
}
"#;

/// A checker of 8-pixel cells (kind 0) or stripes six pixels wide (kind 1), at rest.
struct Picture {
    pipeline: wgpu::RenderPipeline,
    bind: wgpu::BindGroup,
}

impl Picture {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, kind: f32) -> Picture {
        let device = &gpu.device;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("picture"),
            source: wgpu::ShaderSource::Wgsl(PICTURE.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("picture"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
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
            label: Some("picture"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut bytes = [0u8; 16];
        bytes[..4].copy_from_slice(&kind.to_le_bytes());
        gpu.queue.write_buffer(&uniforms, 0, &bytes);
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("picture"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        Picture { pipeline, bind }
    }
}

impl Scene3d for Picture {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("picture"),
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
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.draw(0..3, 0..1);
        Wake::Idle
    }
}

fn image(pic: &FloatPicture) -> FloatImage {
    FloatImage {
        width: pic.width,
        height: pic.height,
        px: pic.rgba.clone(),
    }
}

/// How many pixels of `a` differ from `b`'s by more than a half-float's rounding.
fn off(a: &FloatImage, b: &FloatImage) -> usize {
    a.px.iter()
        .zip(&b.px)
        .filter(|(p, q)| (0..4).any(|c| (p[c] - q[c]).abs() > 4e-3))
        .count()
}

#[test]
fn at_rest_the_pass_is_the_scene_alone() {
    let gpu = gpu();
    let mut alone = Picture::new(&gpu, FORMAT, 0.0);
    let want = render(&gpu, &mut alone, SIZE, 1.0, 0.0).expect("drawn");
    let control = MoshControl::new(Some((Mosh::HANDOVER, DURATION)));
    let mut pass = MoshPass::new(&gpu, FORMAT, Picture::new(&gpu, FORMAT, 0.0), control);
    let got = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(got.rgba, want.rgba);
    assert_eq!(got.wake, Wake::Idle, "0 frames at rest");
    assert!(!pass.running());
}

#[test]
fn a_hand_over_drags_the_old_picture_as_the_twin_does_and_ends_clean() {
    let gpu = gpu();
    let format = OutputColor::ExtendedSrgb.format();
    let drawn = |kind| {
        let mut scene = Picture::new(&gpu, format, kind);
        image(&render_float(&gpu, &mut scene, SIZE, 1.0, 0.0).expect("drawn"))
    };
    let (old, new) = (drawn(0.0), drawn(1.0));
    let control = MoshControl::new(Some((Mosh::HANDOVER, DURATION)));
    let mut pass = MoshPass::new(
        &gpu,
        format,
        Picture::new(&gpu, format, 0.0),
        control.clone(),
    );
    let _ = render_float(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("at rest");
    pass.hand_over(Picture::new(&gpu, format, 1.0));
    let mut twin = Twin::new(Mosh::HANDOVER);
    let mut acc = old.clone();
    let start = 1.0;
    let mut frames = 0u32;
    let mut early_is_old = false;
    loop {
        let now = start + f64::from(frames) / 60.0;
        let pic = render_float(&gpu, &mut pass, SIZE, 1.0, now).expect("drawn");
        let progress = (((now - start) / DURATION) as f32).clamp(0.0, 1.0);
        acc = twin.decode(&acc, &new, &old, progress);
        let got = image(&pic);
        let wrong = off(&got, &acc);
        assert!(
            wrong <= got.px.len() / 100,
            "frame {frames} (progress {progress}): {wrong} pixels off the twin"
        );
        if progress < 0.3 && off(&got, &new) > got.px.len() / 2 {
            early_is_old = true;
        }
        frames += 1;
        if pic.wake == Wake::Idle {
            assert_eq!(off(&got, &new), 0, "the last frame is the incoming picture");
            break;
        }
        assert!(frames < 120, "the hand-over ends");
    }
    assert!(early_is_old, "the first frames show the old texture");
    assert!(!pass.running(), "the textures are let go");
    assert_eq!(control.counts().runs, 1);
    assert_eq!(control.counts().frames, u64::from(frames));
    let after = render(&gpu, &mut pass, SIZE, 1.0, start + 2.0).expect("after");
    assert_eq!(after.wake, Wake::Idle, "at rest again");
}

#[test]
fn with_no_mosh_or_under_reduce_motion_a_hand_over_is_a_swap() {
    let gpu = gpu();
    let mut alone = Picture::new(&gpu, FORMAT, 1.0);
    let want = render(&gpu, &mut alone, SIZE, 1.0, 0.0).expect("drawn");
    let picked = MoshControl::new(Some((Mosh::HANDOVER, DURATION)));
    picked.set_reduce_motion(true);
    for control in [MoshControl::new(None), picked] {
        let mut pass = MoshPass::new(
            &gpu,
            FORMAT,
            Picture::new(&gpu, FORMAT, 0.0),
            control.clone(),
        );
        let _ = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
        pass.hand_over(Picture::new(&gpu, FORMAT, 1.0));
        let got = render(&gpu, &mut pass, SIZE, 1.0, 1.0 / 60.0).expect("drawn");
        assert_eq!(got.rgba, want.rgba, "the new picture at once");
        assert_eq!(got.wake, Wake::Idle);
        assert!(!pass.running());
        assert_eq!(control.counts().runs, 0);
    }
}

#[test]
fn a_resize_mid_hand_over_ends_it_on_the_new_picture() {
    let gpu = gpu();
    let control = MoshControl::new(Some((Mosh::HANDOVER, DURATION)));
    let mut pass = MoshPass::new(&gpu, FORMAT, Picture::new(&gpu, FORMAT, 0.0), control);
    let _ = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    pass.hand_over(Picture::new(&gpu, FORMAT, 1.0));
    let first = render(&gpu, &mut pass, SIZE, 1.0, 1.0).expect("drawn");
    assert_eq!(first.wake, Wake::Frame);
    assert!(pass.running());
    let bigger = (SIZE.0 * 2, SIZE.1 * 2);
    let mut alone = Picture::new(&gpu, FORMAT, 1.0);
    let want = render(&gpu, &mut alone, bigger, 1.0, 0.0).expect("drawn");
    let got = render(&gpu, &mut pass, bigger, 1.0, 1.0 + 1.0 / 60.0).expect("drawn");
    assert_eq!(got.rgba, want.rgba, "the incoming picture at the new size");
    assert_eq!(got.wake, Wake::Idle);
    assert!(!pass.running());
}

/// A hand-over asked for while one runs starts again (the latch and the accumulator fresh) from the incoming
/// scene's clean picture and ends on the newest scene.
#[test]
fn a_hand_over_during_a_hand_over_ends_on_the_newest_scene() {
    let gpu = gpu();
    let control = MoshControl::new(Some((Mosh::HANDOVER, DURATION)));
    let mut pass = MoshPass::new(
        &gpu,
        FORMAT,
        Picture::new(&gpu, FORMAT, 0.0),
        control.clone(),
    );
    let _ = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    pass.hand_over(Picture::new(&gpu, FORMAT, 1.0));
    for k in 0..10 {
        let got = render(&gpu, &mut pass, SIZE, 1.0, 1.0 + f64::from(k) / 60.0).expect("drawn");
        assert_eq!(got.wake, Wake::Frame);
    }
    pass.hand_over(Picture::new(&gpu, FORMAT, 0.0));
    let mut alone = Picture::new(&gpu, FORMAT, 0.0);
    let want = render(&gpu, &mut alone, SIZE, 1.0, 0.0).expect("drawn");
    let mut now = 2.0;
    let last = loop {
        let got = render(&gpu, &mut pass, SIZE, 1.0, now).expect("drawn");
        if got.wake == Wake::Idle {
            break got;
        }
        now += 1.0 / 60.0;
        assert!(now < 4.0, "the second hand-over ends");
    };
    assert_eq!(last.rgba, want.rgba, "the newest scene's own picture");
    assert_eq!(control.counts().runs, 2);
    assert!(!pass.running());
}

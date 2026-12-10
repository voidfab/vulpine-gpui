//! The exposure drawn headless on a Metal device of its own. Off, the pass is the scene alone and holds nothing; on, a
//! flat picture is shown as the CPU twins say (the exposure within 1e-4 EV of the CPU's from the same histogram, each
//! channel within 2/255); the first frame goes straight to its exposure; a picture that changes in a still scene's one
//! frame (an hour changed) is measured before the pass rests, adapted to in the eye's time and then rests (the scene's
//! Idle); under Reduce Motion it goes there in that frame; a moving scene is never waited on.

use std::cell::Cell;
use std::rc::Rc;

use super::{ExposureControl, ExposurePass};
use crate::exposure::{self, Exposure, BINS, MAX_LOG2, MIN_LOG2};
use crate::passes::{wgpu, Frame, Gpu, Scene3d, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::render;

/// Two tiles across, so the pyramid's last workgroup runs.
const SIZE: (u32, u32) = (96, 64);
const DT: f64 = 1.0 / 60.0;

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// A flat picture whose bytes the test steers; it asks for a frame while `moving` says so.
struct Flat {
    bytes: Rc<Cell<[u8; 3]>>,
    moving: Rc<Cell<bool>>,
}

impl Scene3d for Flat {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let c = self.bytes.get().map(|b| f64::from(b) / 255.0);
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
        if self.moving.get() {
            Wake::Frame
        } else {
            Wake::Idle
        }
    }
}

type Steered = (Flat, Rc<Cell<[u8; 3]>>, Rc<Cell<bool>>);

fn flat(bytes: [u8; 3], moving: bool) -> Steered {
    let b = Rc::new(Cell::new(bytes));
    let m = Rc::new(Cell::new(moving));
    (
        Flat {
            bytes: b.clone(),
            moving: m.clone(),
        },
        b,
        m,
    )
}

/// What the CPU twins say a flat picture of `bytes` is measured at: the clipped mean of its one-bin histogram.
fn cpu_mean(bytes: [u8; 3]) -> f32 {
    let rgb = bytes.map(|b| f32::from(b) / 255.0);
    let mut bins = vec![0u32; BINS];
    bins[exposure::bin(exposure::log_lum(rgb, false))] = 1000;
    let mean = exposure::clipped_mean_log2(&bins, 0.1, 0.1).expect("a mean");
    assert!(mean > MIN_LOG2 && mean < MAX_LOG2);
    mean
}

#[test]
fn off_the_pass_is_the_scene_alone_and_holds_nothing() {
    let gpu = gpu();
    let (mut alone, _, _) = flat([30, 60, 90], false);
    let want = render(&gpu, &mut alone, SIZE, 1.0, 0.0).expect("drawn");
    let (inner, _, _) = flat([30, 60, 90], false);
    let mut pass = ExposurePass::new(&gpu, FORMAT, inner, ExposureControl::new(Exposure::OFF));
    let got = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(got.rgba, want.rgba);
    assert_eq!(got.wake, Wake::Idle);
    assert!(!pass.running());
    assert_eq!(pass.control().counts().frames, 0);
}

#[test]
fn a_flat_picture_is_shown_as_the_twins_say_from_its_first_frame() {
    let gpu = gpu();
    for bytes in [[20u8, 28, 40], [60, 50, 40], [200, 190, 170]] {
        let (inner, _, _) = flat(bytes, false);
        let control = ExposureControl::new(Exposure::SCENE);
        let mut pass = ExposurePass::new(&gpu, FORMAT, inner, control.clone());
        let p = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
        let x = Exposure::SCENE;
        let ev = x.target(cpu_mean(bytes));
        let c = control.counts();
        assert_eq!((c.frames, c.waits, c.measured), (1, 1, 1), "{bytes:?}");
        assert!((c.ev - ev).abs() < 1e-4, "{bytes:?}: GPU {} CPU {ev}", c.ev);
        assert_eq!(p.wake, Wake::Idle, "{bytes:?}: straight there, and resting");
        assert!(c.settled);
        let rgb = bytes.map(|b| f32::from(b) / 255.0);
        let want = exposure::expose(rgb, ev.exp2(), x.knee, false);
        for (y, x) in [(0, 0), (SIZE.1 / 2, SIZE.0 / 2), (SIZE.1 - 1, SIZE.0 - 1)] {
            let px = p.pixel(x, y);
            for ch in 0..3 {
                let w = (want[ch].clamp(0.0, 1.0) * 255.0).round();
                assert!(
                    (f32::from(px[ch]) - w).abs() <= 2.0,
                    "{bytes:?} at ({x}, {y}) channel {ch}: GPU {} CPU {w}",
                    px[ch]
                );
            }
        }
    }
}

/// Frames at 60 Hz from `now` until the pass answers Idle (at most `cap`), and the exposure each showed.
fn until_rest(gpu: &Gpu, pass: &mut ExposurePass<Flat>, now: &mut f64, cap: u32) -> Vec<f32> {
    let mut evs = Vec::new();
    for _ in 0..cap {
        *now += DT;
        let p = render(gpu, pass, SIZE, 1.0, *now).expect("drawn");
        evs.push(pass.control().counts().ev);
        if p.wake == Wake::Idle {
            return evs;
        }
    }
    panic!("no rest in {cap} frames");
}

#[test]
fn a_one_frame_change_is_measured_adapted_to_and_then_rests() {
    let gpu = gpu();
    let x = Exposure::SCENE;
    let (inner, bytes, _) = flat([200, 190, 170], false);
    let control = ExposureControl::new(x);
    let mut pass = ExposurePass::new(&gpu, FORMAT, inner, control.clone());
    let mut now = 0.0;
    assert_eq!(
        render(&gpu, &mut pass, SIZE, 1.0, now).expect("drawn").wake,
        Wake::Idle
    );
    let bright = control.counts().ev;
    // dusk falls in the scene's one frame: the scene says Idle, but the pass has measured the new picture
    bytes.set([20, 28, 40]);
    let evs = until_rest(&gpu, &mut pass, &mut now, 1000);
    let dark = x.target(cpu_mean([20, 28, 40]));
    let bound = x.settle_bound_s(dark - bright);
    assert!(
        evs.len() > 10,
        "adapted over frames, not in one: {}",
        evs.len()
    );
    assert!(
        evs.len() as f32 <= (bound * 60.0).ceil() + 2.0,
        "settled in {} frames, bound {bound} s",
        evs.len()
    );
    assert!(
        evs.windows(2).all(|w| w[1] >= w[0]),
        "brightening only: {evs:?}"
    );
    assert!((evs.last().copied().unwrap_or_default() - dark).abs() < 1e-4);
    // at rest a wake from outside draws one frame, measured, and rests again
    let waits = control.counts().waits;
    assert_eq!(until_rest(&gpu, &mut pass, &mut now, 1).len(), 1);
    assert_eq!(control.counts().waits, waits + 1);
}

#[test]
fn under_reduce_motion_the_change_lands_in_its_frame() {
    let gpu = gpu();
    let (inner, bytes, _) = flat([200, 190, 170], false);
    let control = ExposureControl::new(Exposure::SCENE);
    control.set_reduce_motion(true);
    let mut pass = ExposurePass::new(&gpu, FORMAT, inner, control.clone());
    let mut now = 0.0;
    render(&gpu, &mut pass, SIZE, 1.0, now).expect("drawn");
    bytes.set([20, 28, 40]);
    assert_eq!(until_rest(&gpu, &mut pass, &mut now, 1).len(), 1);
    let dark = Exposure::SCENE.target(cpu_mean([20, 28, 40]));
    assert!((control.counts().ev - dark).abs() < 1e-4);
}

#[test]
fn a_moving_scene_is_never_waited_on_and_its_rest_is() {
    let gpu = gpu();
    let (inner, bytes, moving) = flat([60, 50, 40], true);
    let control = ExposureControl::new(Exposure::SCENE);
    let mut pass = ExposurePass::new(&gpu, FORMAT, inner, control.clone());
    let mut now = 0.0;
    for i in 0..30u8 {
        bytes.set([60 + i, 50, 40]);
        let p = render(&gpu, &mut pass, SIZE, 1.0, now).expect("drawn");
        assert_eq!(p.wake, Wake::Frame);
        now += DT;
    }
    assert_eq!(control.counts().waits, 1, "only the first frame waited");
    assert!(
        control.counts().measured >= 28,
        "measures came back without waiting"
    );
    moving.set(false);
    until_rest(&gpu, &mut pass, &mut now, 600);
    assert!(control.counts().settled);
}

#[test]
fn turned_off_it_lets_go() {
    let gpu = gpu();
    let (inner, _, _) = flat([60, 50, 40], false);
    let control = ExposureControl::new(Exposure::SCENE);
    let mut pass = ExposurePass::new(&gpu, FORMAT, inner, control.clone());
    render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    assert!(pass.running());
    control.set(Exposure::OFF);
    let p = render(&gpu, &mut pass, SIZE, 1.0, DT).expect("drawn");
    assert!(!pass.running());
    assert_eq!(p.wake, Wake::Idle);
    assert_eq!(control.counts().released, 1);
    assert_eq!(p.pixel(0, 0)[..3], [60, 50, 40]);
}

/// A GPU that never answers (a stubbed reader whose measures never come back): the first frame waits once,
/// finds nothing, and the pass rests on the exposure it has; no later frame waits, so none blocks.
#[test]
fn a_gpu_that_never_answers_is_waited_on_once_and_the_pass_rests() {
    let gpu = gpu();
    let (inner, bytes, _) = flat([20, 28, 40], false);
    let control = ExposureControl::new(Exposure::SCENE);
    let mut pass = ExposurePass::new(&gpu, FORMAT, inner, control.clone()).silent();
    let started = std::time::Instant::now();
    let mut now = 0.0;
    for frame in 0..8 {
        if frame == 4 {
            // an hour changed at rest: still no wait
            bytes.set([200, 190, 170]);
        }
        let p = render(&gpu, &mut pass, SIZE, 1.0, now).expect("drawn");
        assert_eq!(p.wake, Wake::Idle, "frame {frame} rests");
        now += DT;
    }
    let c = control.counts();
    assert_eq!(c.waits, 1, "one wait, then none");
    assert_eq!(c.measured, 0);
    assert_eq!(c.ev, 0.0, "shown as painted until a measure comes");
    assert!(started.elapsed().as_secs_f32() < 1.0, "no frame blocked");
}

/// A picture of one colour with a NaN pixel at its top left (written by a fragment shader: a clear cannot carry one).
struct Spot {
    pipeline: wgpu::RenderPipeline,
}

const SPOT: &str = "
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    if pos.x < 1.0 && pos.y < 1.0 {
        let n = bitcast<f32>(0x7fc00000u + u32(pos.z));
        return vec4<f32>(n, n, n, 1.0);
    }
    return vec4<f32>(0.1, 0.12, 0.16, 1.0);
}
";

impl Spot {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Spot {
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("spot"),
                source: wgpu::ShaderSource::Wgsl(SPOT.into()),
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("spot"),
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
        Spot { pipeline }
    }
}

impl Scene3d for Spot {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("spot"),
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
        pass.draw(0..3, 0..1);
        Wake::Idle
    }
}

/// A half-float picture whose one pixel is NaN is measured from its other pixels: the measure is the flat
/// colour's (as the CPU twins say for it alone), the exposure finite, and the pass rests.
#[test]
fn a_nan_pixel_does_not_poison_the_measure() {
    use vulpine_gpui_surface::offscreen::render_float;
    let gpu = gpu();
    let format = wgpu::TextureFormat::Rgba16Float;
    let control = ExposureControl::new(Exposure::SCENE);
    let mut pass = ExposurePass::new(&gpu, format, Spot::new(&gpu, format), control.clone());
    let p = render_float(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(p.wake, Wake::Idle);
    let c = control.counts();
    let mut bins = vec![0u32; BINS];
    bins[exposure::bin(exposure::log_lum([0.1, 0.12, 0.16], false))] = 1000;
    let want = exposure::clipped_mean_log2(&bins, 0.1, 0.1).expect("a mean");
    assert!(c.ev.is_finite(), "{c:?}");
    assert!(
        c.mean.is_some_and(|m| (m - want).abs() < 0.2),
        "{c:?} against {want}"
    );
    assert!(c.top.is_some_and(f32::is_finite), "{c:?}");
}

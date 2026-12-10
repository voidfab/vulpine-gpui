//! The phosphor drawn headless on a Metal device of its own. Off, or on a still scene, the pass is the scene alone and
//! holds nothing; a light that goes out fades as the CPU twin says, frame by frame, and once the trail is under the
//! settle bound the pass answers Idle and lets go; under Reduce Motion it steps aside.

use std::cell::Cell;
use std::rc::Rc;

use super::{GhostControl, GhostPass};
use crate::ghost::Ghost;
use crate::passes::{wgpu, Frame, Gpu, OutputColor, Scene3d, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::{render, render_float};

const SIZE: (u32, u32) = (32, 32);

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

/// A flat field whose colour the test steers; it asks for a frame while `moving` says so.
struct Field {
    color: Rc<Cell<[f64; 4]>>,
    moving: Rc<Cell<bool>>,
}

impl Scene3d for Field {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        let c = self.color.get();
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("field"),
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
        if self.moving.get() {
            Wake::Frame
        } else {
            Wake::Idle
        }
    }
}

/// The field, its colour's handle and its motion's handle.
type Steered = (Field, Rc<Cell<[f64; 4]>>, Rc<Cell<bool>>);

fn field(c: [f64; 4], moving: bool) -> Steered {
    let color = Rc::new(Cell::new(c));
    let moving = Rc::new(Cell::new(moving));
    (
        Field {
            color: color.clone(),
            moving: moving.clone(),
        },
        color,
        moving,
    )
}

#[test]
fn off_the_pass_is_the_scene_alone_and_holds_nothing() {
    let gpu = gpu();
    let c = [0.1, 0.4, 0.8, 1.0];
    let (mut alone, _, _) = field(c, false);
    let want = render(&gpu, &mut alone, SIZE, 1.0, 0.0).expect("drawn");
    let (inner, _, _) = field(c, false);
    let mut pass = GhostPass::new(&gpu, FORMAT, inner, GhostControl::new(Ghost::OFF));
    for k in 0..3 {
        let got = render(&gpu, &mut pass, SIZE, 1.0, f64::from(k) / 60.0).expect("drawn");
        assert_eq!(got.rgba, want.rgba, "frame {k}");
        assert_eq!(got.wake, Wake::Idle);
        assert!(!pass.running());
    }
}

#[test]
fn a_still_scene_is_itself_and_rests_at_once() {
    let gpu = gpu();
    let c = [0.1, 0.4, 0.8, 1.0];
    let (mut alone, _, _) = field(c, false);
    let want = render(&gpu, &mut alone, SIZE, 1.0, 0.0).expect("drawn");
    let (inner, _, _) = field(c, false);
    let mut pass = GhostPass::new(&gpu, FORMAT, inner, GhostControl::new(Ghost::DEFAULT));
    let got = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(got.rgba, want.rgba, "a still picture is its own maximum");
    assert_eq!(got.wake, Wake::Idle, "no trail to fade: 0 frames at rest");
    assert!(
        !pass.running(),
        "the history is let go on the frame it rests"
    );
}

#[test]
fn a_light_that_goes_out_fades_as_the_twin_says_then_rests() {
    let gpu = gpu();
    let color = OutputColor::ExtendedSrgb;
    let lit = [0.9f32, 0.6, 0.2, 1.0];
    let dark = [0.0f32, 0.0, 0.0, 1.0];
    let (inner, paint, moving) = field(lit.map(f64::from), true);
    let ghost = Ghost::DEFAULT;
    let control = GhostControl::new(ghost);
    let mut pass = GhostPass::new(&gpu, color.format(), inner, control.clone());
    let first = render_float(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(first.wake, Wake::Frame, "the scene moves");
    paint.set(dark.map(f64::from));
    moving.set(false);
    let mut want = lit;
    let mut k = 1u32;
    let wake = loop {
        let now = f64::from(k) / 60.0;
        let pic = render_float(&gpu, &mut pass, SIZE, 1.0, now).expect("drawn");
        want = ghost.pixel(want, dark, 1.0 / 60.0);
        let got = pic.rgba[(16 * SIZE.0 + 16) as usize];
        for ch in 0..4 {
            assert!(
                (got[ch] - want[ch]).abs() < 4e-3,
                "frame {k}, channel {ch}: the GPU {got:?} against the twin {want:?}"
            );
        }
        if pic.wake == Wake::Idle || k > 240 {
            break pic.wake;
        }
        k += 1;
    };
    assert_eq!(wake, Wake::Idle, "the trail settles");
    let settle = (ghost.settle_seconds() * 60.0).round() as u32;
    assert!(
        k.abs_diff(settle + 1) <= 1,
        "rests at the settle bound: frame {k}, bound {settle}"
    );
    assert!(!pass.running(), "and lets go");
    assert!(control.counts().released >= 1);
}

#[test]
fn under_reduce_motion_the_pass_steps_aside() {
    let gpu = gpu();
    let (inner, _, _) = field([1.0, 1.0, 1.0, 1.0], true);
    let control = GhostControl::new(Ghost::LONG);
    control.set_reduce_motion(true);
    let mut pass = GhostPass::new(&gpu, FORMAT, inner, control.clone());
    let _ = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    assert!(!pass.running());
    assert_eq!(control.counts().trails, 0);
}

/// Draws `pass` from `now` every `step` seconds until it answers Idle (at most `limit` frames); the last picture and
/// how many frames it took.
fn until_idle(
    gpu: &Gpu,
    pass: &mut GhostPass<Field>,
    size: (u32, u32),
    mut now: f64,
    step: f64,
    limit: u32,
    mut each: impl FnMut(u32, &mut GhostPass<Field>),
) -> (vulpine_gpui_surface::offscreen::FloatPicture, u32) {
    for k in 1..=limit {
        each(k, pass);
        let pic = render_float(gpu, pass, size, 1.0, now).expect("drawn");
        if pic.wake == Wake::Idle {
            return (pic, k);
        }
        now += step;
    }
    panic!("never rested in {limit} frames");
}

/// The trail is released on what is left of it, not on a wall-clock bound, so neither a persistence raised
/// mid-trail nor frame gaps over the fade's cap leave a frozen residual: the frame it rests on is the scene's.
#[test]
fn a_raised_persistence_or_long_gaps_rest_on_the_plain_scene() {
    let gpu = gpu();
    let color = OutputColor::ExtendedSrgb;
    let lit = [0.9, 0.6, 0.2, 1.0];
    let dark = [0.0, 0.0, 0.0, 1.0];
    for (case, step) in [("raised", 1.0 / 60.0), ("gaps", 0.25)] {
        let (inner, paint, moving) = field(lit, true);
        let control = GhostControl::new(Ghost::SHORT);
        let mut pass = GhostPass::new(&gpu, color.format(), inner, control.clone());
        let _ = render_float(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("lit");
        paint.set(dark);
        moving.set(false);
        let raise = control.clone();
        let (last, frames) = until_idle(&gpu, &mut pass, SIZE, step, step, 2000, |k, _| {
            if case == "raised" && k == 3 {
                raise.set(Ghost::LONG);
            }
        });
        let px = last.rgba[(16 * SIZE.0 + 16) as usize];
        {
            assert!(
                px[..3].iter().all(|v| *v < 1.0 / 255.0),
                "{case}: rested after {frames} frames with {px:?} left"
            );
        }
        assert!(!pass.running(), "{case}: let go");
    }
}

/// A still scene redrawn with no trail held is drawn straight through: no history is made.
#[test]
fn a_still_redraw_makes_no_textures() {
    let gpu = gpu();
    let (inner, _, _) = field([0.1, 0.4, 0.8, 1.0], false);
    let control = GhostControl::new(Ghost::DEFAULT);
    let mut pass = GhostPass::new(&gpu, FORMAT, inner, control.clone());
    let _ = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    let trails = control.counts().trails;
    for k in 1..5 {
        let got = render(&gpu, &mut pass, SIZE, 1.0, f64::from(k)).expect("drawn");
        assert_eq!(got.wake, Wake::Idle);
        assert!(!pass.running());
    }
    assert_eq!(
        control.counts().trails,
        trails,
        "no trail pass on a still redraw"
    );
}

/// A resize mid-trail remakes the history at the new size (the trail is dropped) and rests on the scene.
#[test]
fn a_resize_mid_trail_rests_on_the_scene_at_its_new_size() {
    let gpu = gpu();
    let color = OutputColor::ExtendedSrgb;
    let (inner, paint, moving) = field([1.0, 1.0, 1.0, 1.0], true);
    let mut pass = GhostPass::new(&gpu, color.format(), inner, GhostControl::new(Ghost::LONG));
    let _ = render_float(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("lit");
    paint.set([0.0, 0.0, 0.0, 1.0]);
    moving.set(false);
    let mid = render_float(&gpu, &mut pass, SIZE, 1.0, 1.0 / 60.0).expect("trail");
    assert_eq!(mid.wake, Wake::Frame, "a trail shows");
    let bigger = (SIZE.0 * 2, SIZE.1 * 2);
    let got = render_float(&gpu, &mut pass, bigger, 1.0, 2.0 / 60.0).expect("resized");
    let px = got.rgba[(32 * bigger.0 + 32) as usize];
    assert!(
        px[0] < 1.0 / 255.0,
        "the trail is dropped with the old size: {px:?}"
    );
    assert_eq!(got.wake, Wake::Idle);
    assert!(!pass.running());
}

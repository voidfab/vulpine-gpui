//! The EDR pass drawn headless on a Metal device of its own (nothing on screen, half floats read back unclipped): every
//! pixel is what `crate::edr`'s CPU twin fits it to, an SDR surface is rolled into SDR white whatever the headroom, the
//! split compares clip over roll-off, and the pass answers its scene's wake.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

use super::{output_for, EdrControl, EdrPass, Fit, SOURCE_FORMAT};
use crate::edr::{encode_srgb, fit, Headroom, RollOff};
use crate::passes::edr_orbs::{Orbs, PEAKS};
use crate::passes::{wgpu, Frame, Gpu, OutputColor, Wake};
use vulpine_gpui_surface::offscreen::{render, render_float, FloatPicture};

const SIZE: (u32, u32) = (64, 48);

fn gpu() -> Gpu {
    Gpu::headless().expect("a Metal device")
}

fn headroom(current: f32) -> Headroom {
    Headroom {
        current,
        potential: 16.0,
        reference: None,
    }
}

/// A scene that fills its (half-float, linear) target with one value and answers `wake`; it counts its draws.
fn flat(rgb: [f64; 3], wake: Wake, draws: Arc<AtomicU64>) -> impl FnMut(&mut Frame<'_>) -> Wake {
    move |f: &mut Frame<'_>| {
        assert_eq!(
            f.format, SOURCE_FORMAT,
            "the scene draws linear half floats"
        );
        draws.fetch_add(1, Relaxed);
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("flat"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: rgb[0],
                        g: rgb[1],
                        b: rgb[2],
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
        wake
    }
}

fn pixel(pic: &FloatPicture, x: u32, y: u32) -> [f32; 4] {
    pic.rgba[(y * pic.width + x) as usize]
}

fn close(got: [f32; 4], want: [f32; 3], what: &str) {
    for c in 0..3 {
        let tol = 4e-3 * want[c].abs().max(1.0);
        assert!(
            (got[c] - want[c]).abs() <= tol,
            "{what}: channel {c} {got:?} against {want:?}"
        );
    }
}

/// The float picture of a flat `rgb` through the pass on a surface drawing `output` (both float outputs share the
/// half-float drawable, so `render_float` reads either back as written).
fn draw_float(gpu: &Gpu, control: &EdrControl, output: OutputColor, rgb: [f32; 3]) -> FloatPicture {
    let draws = Arc::new(AtomicU64::new(0));
    let scene = flat(rgb.map(f64::from), Wake::Idle, draws);
    let mut pass = EdrPass::new(gpu, output, scene, control.clone());
    render_float(gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn")
}

#[test]
fn every_pixel_on_an_edr_surface_is_the_cpu_twins_fit_to_the_live_headroom() {
    let gpu = gpu();
    let colors = [
        [4.0, 1.6, 0.4],
        [2.0, 2.0, 2.0],
        [0.5, 0.3, 0.1],
        [3.0, 0.2, 2.6],
    ];
    for target in [1.0f32, 1.6, 2.0, 2.7, 4.0] {
        for roll in RollOff::ALL {
            let control = EdrControl::new(Fit::One(roll), 4.0);
            control.set_headroom(headroom(target));
            for rgb in colors {
                let pic = draw_float(&gpu, &control, OutputColor::EdrLinear, rgb);
                let want = fit(rgb, roll, 4.0, target);
                for (x, y) in [(0, 0), (31, 23), (63, 47)] {
                    close(
                        pixel(&pic, x, y),
                        want,
                        &format!("{rgb:?} {roll:?} to {target}"),
                    );
                }
            }
        }
    }
}

#[test]
fn an_sdr_surface_is_rolled_into_white_and_encoded_whatever_the_headroom() {
    let gpu = gpu();
    let control = EdrControl::new(Fit::One(RollOff::Bt2390), 4.0);
    control.set_headroom(headroom(4.0));
    let rgb = [4.0, 1.6, 0.4];
    let want = fit(rgb, RollOff::Bt2390, 4.0, 1.0).map(encode_srgb);
    // Wide (extended sRGB, encoded, no EDR): the float drawable read back as written.
    let pic = draw_float(&gpu, &control, OutputColor::ExtendedSrgb, rgb);
    close(pixel(&pic, 10, 10), want, "wide sRGB");
    assert!(
        pixel(&pic, 10, 10)[0] <= 1.0 + 4e-3,
        "nothing past white without EDR"
    );
    // Bytes (the 8-bit fallback).
    let draws = Arc::new(AtomicU64::new(0));
    let mut pass = EdrPass::new(
        &gpu,
        OutputColor::Srgb,
        flat([4.0, 1.6, 0.4], Wake::Idle, draws),
        control,
    );
    let pic = render(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    let got = pic.pixel(10, 10);
    for c in 0..3 {
        let byte = (want[c].clamp(0.0, 1.0) * 255.0).round() as u8;
        assert!(
            got[c].abs_diff(byte) <= 1,
            "byte {c}: {got:?} against {want:?}"
        );
    }
}

#[test]
fn the_split_clips_the_top_half_and_rolls_the_bottom() {
    let gpu = gpu();
    let control = EdrControl::new(Fit::Split, 4.0);
    control.set_headroom(headroom(2.0));
    let rgb = [4.0, 1.6, 0.4];
    let pic = draw_float(&gpu, &control, OutputColor::EdrLinear, rgb);
    close(pixel(&pic, 5, 3), fit(rgb, RollOff::Clip, 4.0, 2.0), "top");
    close(
        pixel(&pic, 5, SIZE.1 - 3),
        fit(rgb, RollOff::Bt2390, 4.0, 2.0),
        "bottom",
    );
    assert_eq!(Fit::Split.roll_at(3.0, 48.0), RollOff::Clip);
    assert_eq!(Fit::Split.roll_at(30.0, 48.0), RollOff::Bt2390);
}

#[test]
fn the_pass_answers_its_scenes_wake_and_asks_for_edr_only_where_it_shows() {
    let gpu = gpu();
    let draws = Arc::new(AtomicU64::new(0));
    let control = EdrControl::new(Fit::Split, 4.0);
    let mut pass = EdrPass::new(
        &gpu,
        OutputColor::EdrLinear,
        flat([1.0; 3], Wake::Idle, draws.clone()),
        control.clone(),
    );
    let pic = render_float(&gpu, &mut pass, SIZE, 1.0, 0.0).expect("drawn");
    assert_eq!(pic.wake, Wake::Idle);
    assert_eq!(draws.load(Relaxed), 1);
    assert_eq!(control.passes(), 1);
    // A headroom that moves draws a frame; one that only creeps does not.
    assert!(control.set_headroom(headroom(2.0)));
    assert!(!control.set_headroom(headroom(2.005)));
    assert!(control.set_fit(Fit::One(RollOff::Clip)));
    assert!(!control.set_fit(Fit::One(RollOff::Clip)));
    // An SDR target never exceeds white; the EDR one follows the screen.
    assert_eq!(control.target(OutputColor::Srgb), 1.0);
    assert_eq!(control.target(OutputColor::EdrLinear), 2.005);
    assert_eq!(
        output_for(Headroom::SDR, OutputColor::ExtendedSrgb),
        OutputColor::ExtendedSrgb
    );
    assert_eq!(
        output_for(headroom(1.0), OutputColor::Srgb),
        OutputColor::EdrLinear
    );
    for f in Fit::ALL {
        assert_eq!(Fit::parse(f.id()), Some(f));
    }
}

/// The orbs through the pass on an EDR surface: what each core reaches at a set of headrooms, clipped (top row) and
/// rolled (bottom row). Prints the receipt's table (`--nocapture`).
#[test]
fn the_orbs_cores_reach_the_headroom_and_no_further() {
    let gpu = gpu();
    let size = (840, 520);
    println!("EDR values reached (core centre, max channel; columns {PEAKS:?})");
    for current in [1.0f32, 1.6, 2.0, 2.7, 4.0, 16.0] {
        let control = EdrControl::new(Fit::Split, 4.0);
        control.set_headroom(headroom(current));
        let orbs = Orbs::new(&gpu, SOURCE_FORMAT, &PEAKS);
        control.set_source_peak(orbs.peak());
        let centers: Vec<_> = (0..2)
            .map(|row| {
                (0..PEAKS.len() as u32)
                    .map(|col| orbs.center(size, row, col))
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut pass = EdrPass::new(&gpu, OutputColor::EdrLinear, orbs, control);
        let pic = render_float(&gpu, &mut pass, size, 1.0, 0.0).expect("drawn");
        assert_eq!(pic.wake, Wake::Idle, "the orbs rest");
        let top = |p: [f32; 4]| p[0].max(p[1]).max(p[2]);
        let frame_max = pic.rgba.iter().map(|p| top(*p)).fold(0.0, f32::max);
        let reached: Vec<Vec<f32>> = centers
            .iter()
            .map(|row| row.iter().map(|&(x, y)| top(pixel(&pic, x, y))).collect())
            .collect();
        println!(
            "headroom {current:>4}: clip {:?}  roll-off {:?}  frame max {frame_max:.3}",
            reached[0], reached[1]
        );
        let target = current.max(1.0);
        assert!(
            frame_max <= target * 1.004 + 1e-3,
            "nothing past the headroom: {frame_max} > {target}"
        );
        for (col, peak) in PEAKS.iter().enumerate() {
            let want = peak.min(target);
            assert!(
                (reached[0][col] - want).abs() <= 0.01 * want + 2e-3,
                "clip {peak}x at {target}: {reached:?}"
            );
            // The roll-off brings a core over the target into it, never past it.
            assert!(
                reached[1][col] <= target * 1.004,
                "roll {peak}x at {target}: {reached:?}"
            );
            if *peak <= target {
                // Under the target a core keeps most of itself: the knee bends only the top of the range (into SDR white,
                // BT.2390 takes UI white down to about 0.81 of itself to make room for the 4x core).
                assert!(
                    reached[1][col] <= peak * 1.004 && reached[1][col] >= 0.75 * peak,
                    "roll {peak}x at {target}: {reached:?}"
                );
            } else {
                assert!(
                    reached[1][col] >= 0.9 * target,
                    "roll {peak}x at {target}: {reached:?}"
                );
            }
        }
    }
}

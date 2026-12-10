//! The receipt's values, not a gate. Keep white against BT.2390 and the clip on UI white and on a 2x orb at
//! each headroom; the moments tile's bloom at the envelope's glow levels (rest, half, full), half floats read back
//! unclipped. `cargo test --lib hdr_white -- --ignored --nocapture`.

use super::moments::{Cue, CueTimeline, Dynamics};
use vulpine_gpui_looks::edr::{Headroom, RollOff};
use vulpine_gpui_looks::passes::bloom::{self, Bloom, BloomControl, BloomMode};
use vulpine_gpui_looks::passes::edr_orbs::Orbs;
use vulpine_gpui_looks::passes::edr_pass::{EdrControl, EdrPass, Fit, SOURCE_FORMAT};
use vulpine_gpui_surface::offscreen::render_float;
use vulpine_gpui_surface::{wgpu, Frame, Gpu, OutputColor, Scene3d, Wake};

const SIZE: (u32, u32) = (420, 260);

fn control(fit: Fit, peak: f32, headroom: f32) -> EdrControl {
    let c = EdrControl::new(fit, peak);
    c.set_headroom(Headroom {
        current: headroom,
        potential: 16.0,
        reference: None,
    });
    c
}

/// The frame's brightest channel and its share of pixels past white.
fn read(scene: &mut dyn Scene3d, gpu: &Gpu) -> (f32, f64) {
    let pic = render_float(gpu, scene, SIZE, 1.0, 0.0).expect("drawn");
    let tops: Vec<f32> = pic.rgba.iter().map(|p| p[0].max(p[1]).max(p[2])).collect();
    let max = tops.iter().copied().fold(0.0f32, f32::max);
    let past = tops.iter().filter(|t| **t > 1.0 + 1e-3).count() as f64 / tops.len() as f64;
    (max, past * 100.0)
}

/// A flat field of UI white.
fn white() -> impl FnMut(&mut Frame<'_>) -> Wake {
    |f: &mut Frame<'_>| {
        let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ui white"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: f.target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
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

#[test]
#[ignore = "prints the measured values (--ignored --nocapture), not a gate"]
fn hdr_white_measure() {
    let gpu = Gpu::headless().expect("a Metal device");
    let edr = OutputColor::EdrLinear;
    let fits = [
        ("clip", Fit::One(RollOff::Clip)),
        ("BT.2390", Fit::One(RollOff::Bt2390)),
        ("keep white", Fit::One(RollOff::KeepWhite)),
    ];
    for headroom in [1.0f32, 2.0, 4.0, 16.0] {
        for (word, fit) in fits {
            let mut ui = EdrPass::new(&gpu, edr, white(), control(fit, 4.0, headroom));
            let (ui_white, _) = read(&mut ui, &gpu);
            let orb = Orbs::new(&gpu, SOURCE_FORMAT, &[2.0]);
            let mut s = EdrPass::new(&gpu, edr, orb, control(fit, 4.0, headroom));
            let (max, past) = read(&mut s, &gpu);
            println!(
                "fit {word:<10} headroom {headroom:>5.1}: UI white {ui_white:.3}, 2x orb max {max:.3}, past white \
                 {past:.2}%"
            );
        }
    }
    // The moments tile's bloom (intensity 1.6 x glow over a 2x orb, keep white) at the envelope's glow.
    for headroom in [1.0f32, 2.0, 16.0] {
        for glow in [0.0f32, 0.5, 1.0] {
            let settings = bloom::Settings {
                glow: if glow > 0.0 {
                    BloomMode::Edr
                } else {
                    BloomMode::Off
                },
                intensity: 1.6 * glow,
                ..bloom::Settings::default()
            };
            let orb = Orbs::new(&gpu, SOURCE_FORMAT, &[2.0]);
            let mut s = EdrPass::new(
                &gpu,
                edr,
                Bloom::new(&gpu, SOURCE_FORMAT, orb, BloomControl::new(settings)),
                control(Fit::One(RollOff::KeepWhite), 5.2, headroom),
            );
            let (max, past) = read(&mut s, &gpu);
            println!(
                "moments bloom glow {glow:.1} headroom {headroom:>5.1}: max {max:.3}, past white {past:.2}%"
            );
        }
    }
    // The envelopes over one turn shaped like the replay fixture (wake 0.4 s, lands 5.337 s, speaks 5.8 s).
    let mut cues = vec![(0.4, Cue::Wake), (5.337, Cue::Land)];
    for i in 0..348 {
        let t = 5.337 + f64::from(i) / 60.0;
        cues.push((t, Cue::Voice(0.5 + 0.4 * (t * 7.0).sin().abs() as f32)));
    }
    cues.push((5.337 + 5.8, Cue::Quiet));
    let timeline = CueTimeline::new(cues);
    let shape = Dynamics::default();
    for t in [0.0, 0.4, 0.9, 2.0, 4.5, 5.337, 5.6, 8.0, 11.2, 12.0] {
        let lv = timeline.levels_at(t, shape);
        println!(
            "envelope at {t:>6.3} s: bloom glow {:.3}, fox flare {:.3}",
            lv.glow(),
            lv.flare()
        );
    }
    println!(
        "settled at {:.2} s (the last cue {:.2} s)",
        timeline.settled_at(shape),
        timeline.end()
    );
}

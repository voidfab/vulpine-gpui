//! The receipt's values, not a gate. Each hdr chapter scene through the EDR pass on an EDR surface, headless,
//! at the headrooms a screen reports (1.0 SDR, 2.0 a laptop's Liquid Retina, 4.0 and 16.0 an XDR panel), half floats
//! read back unclipped: the frame's brightest channel and the share of pixels past SDR white.
//! `cargo test --lib hdr_measure -- --ignored --nocapture`.

use std::sync::Arc;

use super::stars::{Starfield, StarsControl, DRIFT_S};
use vulpine_gpui_components::view3d::gainmap::{self, GainMapScene, GainMapped, ModeControl};
use vulpine_gpui_looks::edr::{Headroom, RollOff};
use vulpine_gpui_looks::passes::bloom::{self, Bloom, BloomControl, BloomMode};
use vulpine_gpui_looks::passes::edr_orbs::{Orbs, PEAKS};
use vulpine_gpui_looks::passes::edr_pass::{EdrControl, EdrPass, Fit, SOURCE_FORMAT};
use vulpine_gpui_looks::passes::foil::{Foil, FoilControl};
use vulpine_gpui_surface::offscreen::render_float;
use vulpine_gpui_surface::{Gpu, OutputColor, Scene3d};

const SIZE: (u32, u32) = (420, 260);
/// The showcase stage at 2x.
const STAGE: (u32, u32) = (1680, 1040);

fn control(peak: f32, headroom: f32) -> EdrControl {
    let c = EdrControl::new(Fit::One(RollOff::Bt2390), peak);
    c.set_headroom(Headroom {
        current: headroom,
        potential: 16.0,
        reference: None,
    });
    c
}

fn line(name: &str, headroom: f32, scene: &mut dyn Scene3d, gpu: &Gpu, now: f64) {
    line_at(name, headroom, scene, gpu, now, SIZE);
}

/// The stars at the showcase stage's drawable (their density per pixel is the stage's).
fn line_at(
    name: &str,
    headroom: f32,
    scene: &mut dyn Scene3d,
    gpu: &Gpu,
    now: f64,
    size: (u32, u32),
) {
    let pic = render_float(gpu, scene, size, 1.0, now).expect("drawn");
    let tops: Vec<f32> = pic.rgba.iter().map(|p| p[0].max(p[1]).max(p[2])).collect();
    let max = tops.iter().copied().fold(0.0f32, f32::max);
    let past = tops.iter().filter(|t| **t > 1.0).count() as f64 / tops.len() as f64;
    println!(
        "{name:<34} headroom {headroom:>5.1}: max {max:>6.3}, past white {:>6.2}% of pixels",
        past * 100.0
    );
}

#[test]
#[ignore = "prints the measured values (--ignored --nocapture), not a gate"]
fn hdr_measure() {
    let gpu = Gpu::headless().expect("a Metal device");
    let edr = OutputColor::EdrLinear;
    let glow = |g| {
        BloomControl::new(bloom::Settings {
            glow: g,
            ..bloom::Settings::default()
        })
    };
    for headroom in [1.0f32, 2.0, 4.0, 16.0] {
        for (name, g) in [
            ("bloom: orbs alone", BloomMode::Off),
            ("bloom: glow cut at white", BloomMode::Clamped),
            ("bloom: glow past white", BloomMode::Edr),
        ] {
            let orbs = Orbs::new(&gpu, SOURCE_FORMAT, &PEAKS);
            let mut s = EdrPass::new(
                &gpu,
                edr,
                Bloom::new(&gpu, SOURCE_FORMAT, orbs, glow(g)),
                control(7.2, headroom),
            );
            line(name, headroom, &mut s, &gpu, 0.0);
        }
        let image = GainMapped::encode(&gainmap::sunrise(960, 540));
        let c = control(image.peak(), headroom);
        let modes = ModeControl::default();
        modes.set(gainmap::HdrView::Hdr);
        let scene = GainMapScene::new(&gpu, SOURCE_FORMAT, image, c.clone(), edr, modes);
        let mut s = EdrPass::new(&gpu, edr, scene, c);
        line("gain map: HDR rebuilt", headroom, &mut s, &gpu, 0.0);
        let foil = FoilControl::new();
        let mut s = EdrPass::new(
            &gpu,
            edr,
            Foil::new(&gpu, SOURCE_FORMAT, Arc::clone(&foil)),
            control(6.0, headroom),
        );
        for t in [1.0, 2.0, 3.0] {
            line(&format!("foil: sweep at {t} s"), headroom, &mut s, &gpu, t);
        }
        let mut s = EdrPass::new(
            &gpu,
            edr,
            Bloom::new(
                &gpu,
                SOURCE_FORMAT,
                Starfield::new(&gpu, SOURCE_FORMAT, StarsControl::new()),
                BloomControl::new(bloom::Settings {
                    glow: BloomMode::Edr,
                    intensity: 0.35,
                    knee: bloom::Knee {
                        threshold: 1.0,
                        softness: 0.5,
                    },
                    ..bloom::Settings::default()
                }),
            ),
            control(24.0, headroom),
        );
        line_at("stars: drift start", headroom, &mut s, &gpu, 0.0, STAGE);
        line_at(
            "stars: drift end (exposure 4x)",
            headroom,
            &mut s,
            &gpu,
            DRIFT_S,
            STAGE,
        );
    }
}

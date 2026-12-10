//! The inspo panels drawn headless on Metal: `vulpine_gpui_charts::chart::inspo::InspoPanels` in every look, one
//! capture each, checked drawn (far more pixels in the arc's green and the radar's lime than the words paint) and
//! written as PNGs under `.t/native-gate/inspo-panels` for a look at them. No baseline set yet: the first captures are
//! for a person to look at.

mod common;

use std::path::Path;

use vulpine_gpui_charts::chart::inspo::InspoPanels;
use vulpine_gpui_components::gpui::AppContext;
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_gate::gate::out_dir;
use vulpine_gpui_looks::paint::PaintMode;

const WIDTH: f32 = 1000.0;
const HEIGHT: f32 = 860.0;

#[test]
fn every_look_draws_both_panels() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "inspo-panels");
    std::fs::create_dir_all(&dir).expect("the capture folder");
    let mut gate = common::kit_headless();
    let mut findings = Vec::new();
    for look in PaintMode::ALL {
        let handle = gate
            .open(
                "vulpine · inspo panels",
                WIDTH,
                HEIGHT,
                move |window, cx| {
                    let panels = cx.new(|_| InspoPanels::new(look));
                    cx.new(|cx| Root::new(panels, window, cx))
                },
            )
            .expect("the panels open headless");
        let shot = gate.capture(handle.into()).expect("capture");
        // the lime of the radar and the greens of the arc's high end
        let lit = shot
            .pixels()
            .filter(|p| p.0[1] > 150 && p.0[1] as i32 - p.0[2] as i32 > 40 && p.0[0] < 200)
            .count();
        eprintln!("{}: {lit} green pixels", look.word());
        if lit < 400 {
            findings.push(format!(
                "{}: {lit} green pixels: the charts did not draw",
                look.word()
            ));
        }
        let file = dir.join(format!("inspo-{}.png", look.word().to_lowercase()));
        shot.save(&file).expect("the capture writes");
        eprintln!("wrote {}", file.display());
    }
    assert!(findings.is_empty(), "{}", findings.join("\n"));
}

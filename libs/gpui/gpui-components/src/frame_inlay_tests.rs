//! Real Device frame and settings tag. Hold the material clock, not the
//! cursor: it reaches both elements through the window's normal events.
use super::*;
use crate::{
    metal,
    settings_group::{tag_chip, SettingsInk},
    theme::TokenSet,
};
use gpui::{AppContext, Context, Render, Window};
use vulpine_gpui_gate::{
    capture::{Options, Reel, Shot, Timeline, Track},
    gate::PointerStep,
};

struct Details;

impl Render for Details {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut panel = chrome(Housing::Device, false, true);
        panel.title = "vulpi Field".into();
        let mut board = div()
            .size_full()
            .bg(gpui::rgb(0x101318))
            .child(panel.render(vec![]));
        for (left, dark) in [(24., true), (174., false)] {
            let ink = SettingsInk::of(&TokenSet::Fox.theme(dark));
            board = board.child(
                div()
                    .absolute()
                    .top(px(44.))
                    .left(px(left))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(120.))
                    .h(px(50.))
                    .rounded(px(8.))
                    .bg(ink.raised)
                    .child(tag_chip("LABS".into(), ink)),
            );
        }
        board
    }
}

#[test]
#[ignore = "headless Metal, serial held clock"]
fn prism_inlay() {
    let root = vulpine_gpui_gate::gate::out_dir(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")),
        "prism-inlay",
    );
    let mut gate = crate::test_gate::headless();
    let mut plain = Vec::new();
    for reduced in [true, false] {
        metal::set_reduced(reduced);
        metal::set_clock(Some(10.));
        let w = gate
            .open("Inlay", 320., 128., |_, cx| cx.new(|_| Details))
            .unwrap()
            .into();
        let pre = metal::snapshot();
        let deliver = |gate: &mut vulpine_gpui_gate::gate::Headless| {
            gate.app()
                .update_window(w, |_, window, cx| window.simulate_next_frame(cx))
                .unwrap()
        };
        let mut reel = Reel::create(
            root.join(if reduced { "before" } else { "after" }),
            Options::default(),
        )
        .unwrap();
        let film = Timeline::new(30)
            .frames("Nameplate", 52, Track::Rest)
            .frames("Labs", 56, Track::Rest)
            .frames("Lift", 12, Track::Rest);
        let mut costs = Vec::new();
        let mut different = [false; 3];
        reel.play(&film, |step| {
            metal::set_clock(Some(10. + step.clock));
            let (at, index) = match step.index {
                6..=51 => ([14. + (step.index - 6) as f32 * 3.9, 14.], 0),
                52..=79 => ([71. + (step.index - 52) as f32, 69.], 1),
                80..=107 => ([221. + (step.index - 80) as f32, 69.], 2),
                _ => ([310., 106.], 0),
            };
            gate.pointer(w, at, PointerStep::Move)?;
            // A bare draw reuses cached paint when the cursor stops moving.
            // Deliver the scheduled frames as the display link would.
            deliver(&mut gate);
            let t = std::time::Instant::now();
            gate.draw(w)?;
            costs.push(t.elapsed().as_secs_f64() * 1000.);
            let image = gate.capture(w)?;
            if reduced {
                plain.push(image.clone());
            } else if step.index < 6 {
                assert!(plain[step.index] == image);
            } else if step.index < 108 {
                let (left, top, width, height) =
                    [(6, 2, 194, 25), (60, 54, 50, 30), (210, 54, 50, 30)][index];
                let crop = |pic: &image::RgbaImage| {
                    image::imageops::crop_imm(pic, left * 2, top * 2, width * 2, height * 2)
                        .to_image()
                };
                different[index] |= crop(&plain[step.index]) != crop(&image);
            }
            Ok(Some(Shot { image, scale: 2 }))
        })
        .unwrap();
        reel.finish().unwrap();
        let settled = metal::snapshot();
        let last = gate.capture(w).unwrap();
        for _ in 0..3 {
            assert_eq!(deliver(&mut gate), 0);
            gate.draw(w).unwrap();
        }
        assert_eq!(metal::snapshot().paints, settled.paints);
        assert_eq!(settled.frames_asked, metal::snapshot().frames_asked);
        assert_eq!(settled.errors, pre.errors);
        assert!(last == plain[0]);
        costs.sort_by(f64::total_cmp);
        eprintln!(
            "inlay reduced={reduced} redraw median {:.3} p95 {:.3}ms",
            costs[60], costs[114]
        );
        if reduced {
            assert_eq!(settled.frames_asked, pre.frames_asked);
            assert_eq!(settled.paints, pre.paints);
        } else {
            assert_eq!(different, [true; 3]);
            assert!(settled.paints > pre.paints);
        }
    }
    metal::set_clock(None);
}

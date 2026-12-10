//! MetalText and the reflection in a headless window: the metal lands inside the glyphs and nowhere else; a label
//! beside a metal pill catches its metal near the pill, keeps its ink far from it, and none behind an occluder.

use gpui::{div, px, rgb, AppContext, Context, IntoElement, ParentElement, Render, Styled, Window};

use super::{mask, occluder, reflection, size_of, text};
use crate::metal;
use vulpine_gpui_looks::metal::{Alloy, Ground, MetalLook};

const GROUND: u32 = 0x101216;

fn hex(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

struct Word;

impl Render for Word {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().bg(rgb(GROUND)).child(
            div().absolute().left(px(20.0)).top(px(20.0)).child(text(
                "Vulpine",
                40.0,
                true,
                MetalLook::preset(Alloy::Chromatic, Ground::Dark),
                0.6,
            )),
        )
    }
}

#[test]
fn metal_text_fills_the_glyphs_and_nothing_else() {
    let m = mask("Vulpine", 40.0, true).expect("a mask");
    let [w, h] = size_of(&m);
    assert!(w > 100.0 && h > 30.0, "{w} x {h}");
    let mut gate = crate::test_gate::headless();
    metal::set_clock(Some(50.0));
    let handle = gate
        .open("metal-text", 260.0, 100.0, |_, cx| cx.new(|_| Word))
        .expect("opens");
    let shot = gate.capture(handle.into()).expect("capture");
    let (mut inside, mut outside) = (0u32, 0u32);
    for y in 0..shot.height() {
        for x in 0..shot.width() {
            let p = shot.get_pixel(x, y).0;
            if [p[0], p[1], p[2]] == hex(GROUND) {
                continue;
            }
            // the mask's coverage under this device pixel (the box at 20, 20 px; the mask's gutter before it)
            let mx = x as i64 - 40 + i64::from(m.offset[0]);
            let my = y as i64 - 40 + i64::from(m.offset[1]);
            let covered = (-1..=1).any(|dy| {
                (-1..=1).any(|dx| {
                    let (cx, cy) = (mx + dx, my + dy);
                    cx >= 0
                        && cy >= 0
                        && (cx as u32) < m.width
                        && (cy as u32) < m.height
                        && m.coverage[(cy as u32 * m.width + cx as u32) as usize] > 0
                })
            });
            if covered {
                inside += 1;
            } else {
                outside += 1;
            }
        }
    }
    eprintln!("metal text: {inside} px in the glyphs, {outside} outside");
    assert!(inside > 2000, "the glyphs are metal ({inside})");
    assert_eq!(outside, 0, "nothing outside the glyphs");
    metal::set_clock(None);
}

/// A metal pill, a reflecting label beside it, and the same label far away.
struct Scene {
    occluded: bool,
}

impl Render for Scene {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let look = MetalLook::preset(Alloy::Silver, Ground::Dark);
        let ink = [0.45, 0.47, 0.5, 1.0];
        let mut root = div().size_full().relative().bg(rgb(GROUND)).child(
            div()
                .absolute()
                .left(px(20.0))
                .top(px(20.0))
                .w(px(90.0))
                .h(px(26.0))
                .relative()
                .child(
                    metal::source_rim(look, 13.0, 2.0, 1, Some("test-pill"))
                        .absolute()
                        .inset_0(),
                ),
        );
        // the occluder before the labels: a label reads the boxes recorded before it in the frame
        if self.occluded {
            root = root.child(
                div()
                    .absolute()
                    .left(px(113.0))
                    .top(px(10.0))
                    .w(px(3.0))
                    .h(px(50.0))
                    .child(occluder("test-wall").size_full()),
            );
        }
        root = root.child(
            div()
                .absolute()
                .left(px(118.0))
                .top(px(22.0))
                .child(reflection(
                    "Near",
                    18.0,
                    true,
                    ink,
                    "test-pill",
                    Some("test-wall"),
                    40.0,
                )),
        );
        root = root.child(
            div()
                .absolute()
                .left(px(320.0))
                .top(px(22.0))
                .child(reflection(
                    "Near",
                    18.0,
                    true,
                    ink,
                    "test-pill",
                    Some("test-wall"),
                    40.0,
                )),
        );
        root
    }
}

fn brightest(shot: &image::RgbaImage, x0: u32, x1: u32) -> u8 {
    let mut best = 0u8;
    for y in 40..100 {
        for x in x0..x1 {
            best = best.max(shot.get_pixel(x, y).0[1]);
        }
    }
    best
}

#[test]
fn a_label_catches_the_pills_metal_near_it_keeps_its_ink_far_and_none_behind_an_occluder() {
    let mut gate = crate::test_gate::headless();
    metal::set_clock(Some(60.0));
    for occluded in [false, true] {
        let handle = gate
            .open("metal-reflect", 420.0, 80.0, move |_, cx| {
                cx.new(|_| Scene { occluded })
            })
            .expect("opens");
        let window = handle.into();
        gate.draw(window).expect("draws");
        let shot = gate.capture(window).expect("capture");
        let near = brightest(&shot, 236, 300);
        let far = brightest(&shot, 640, 704);
        eprintln!("reflection (occluded {occluded}): near {near}, far {far}");
        if occluded {
            assert!(
                near <= far + 2,
                "behind the occluder the label is its ink ({near} vs {far})"
            );
        } else {
            assert!(
                near > far + 30,
                "the near label catches the metal ({near} vs {far})"
            );
        }
        assert!(far > 90 && far < 140, "far away it is its own ink ({far})");
    }
    metal::set_clock(None);
}

#[cfg(feature = "gate-capture")]
/// The metal family on one card, for the film: the wordmark in metal, a pill whose neighbour label reflects it, a
/// wall that blocks the reflection of a second label, and the "New" badge.
struct Family {
    preset: Alloy,
}

#[cfg(feature = "gate-capture")]
impl Render for Family {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let look = MetalLook::preset(self.preset, Ground::Dark);
        let ink = [0.42, 0.45, 0.5, 1.0];
        let at = |x: f32, y: f32| div().absolute().left(px(x)).top(px(y));
        div()
            .size_full()
            .relative()
            .bg(rgb(0x0c0e12))
            .child(at(40.0, 28.0).child(text("Vulpine", 64.0, true, look, 0.6)))
            // the source and the wall before the labels that read them
            .child(
                at(44.0, 134.0)
                    .w(px(120.0))
                    .h(px(34.0))
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(15.0))
                    .text_color(rgb(0xd8dee8))
                    .child("Listening")
                    .child(
                        metal::source_rim(look, 17.0, 2.5, 7, Some("family-pill"))
                            .absolute()
                            .inset_0(),
                    ),
            )
            .child(
                at(30.0, 186.0)
                    .w(px(150.0))
                    .h(px(3.0))
                    .child(occluder("family-wall").size_full()),
            )
            .child(at(176.0, 140.0).child(reflection(
                "Gateway up",
                18.0,
                true,
                ink,
                "family-pill",
                Some("family-wall"),
                70.0,
            )))
            .child(at(44.0, 196.0).child(reflection(
                "Behind the wall",
                18.0,
                true,
                ink,
                "family-pill",
                Some("family-wall"),
                70.0,
            )))
            .child(at(330.0, 140.0).child(super::badge("New", look)))
    }
}

#[test]
#[ignore = "the metal family's film, run by name with --features metal-text,gate-capture"]
#[cfg(feature = "gate-capture")]
fn metal_family_reel() {
    use gpui::{point, Modifiers, MouseMoveEvent, PlatformInput};
    use vulpine_gpui_gate::capture::{Options, Reel, Shot, Timeline, Track};
    let out = vulpine_gpui_gate::gate::out_dir(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")),
        "metal-family",
    );
    for preset in [Alloy::Chromatic, Alloy::Mercury] {
        let dir = out.join(preset.id());
        let mut reel = Reel::create(&dir, Options::default()).expect("the reel folder");
        let mut gate = crate::test_gate::headless();
        let handle = gate
            .open("metal-family", 440.0, 240.0, move |_, cx| {
                cx.new(|_| Family { preset })
            })
            .expect("opens");
        let window = handle.into();
        let film = Timeline::new(30)
            .frames("at rest", 15, Track::Rest)
            .frames("across the wordmark", 75, Track::Rest)
            .frames(
                "the pill bends, its neighbour catches the metal",
                90,
                Track::Rest,
            )
            .frames("the badge", 45, Track::Rest)
            .frames("the pointer gone: it settles", 45, Track::Rest);
        reel.play(&film, |step| {
            metal::set_clock(Some(100.0 + step.clock));
            let k = step.t / 3.0;
            let (x, y) = match step.segment {
                "at rest" => (-40.0, -40.0),
                "across the wordmark" => (
                    30.0 + 300.0 * (step.local as f32 / 74.0),
                    60.0 + 14.0 * (step.local as f32 * 0.2).sin(),
                ),
                s if s.starts_with("the pill") => {
                    let u = step.local as f32 / 89.0;
                    (
                        40.0 + 130.0 * (0.5 - 0.5 * (u * std::f32::consts::TAU).cos()),
                        132.0 + 8.0 * (u * 2.0 * std::f32::consts::TAU).sin(),
                    )
                }
                "the badge" => (320.0 + 60.0 * (step.local as f32 / 44.0), 150.0),
                _ => (480.0 + k, 300.0),
            };
            gate.app()
                .update_window(window, |_, window, cx| {
                    window.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position: point(px(x), px(y)),
                            pressed_button: None,
                            modifiers: Modifiers::default(),
                        }),
                        cx,
                    );
                })
                .expect("the window");
            gate.draw(window)?;
            Ok(Some(Shot {
                image: gate.capture(window)?,
                scale: 2,
            }))
        })
        .expect("films the family");
        reel.finish().expect("the manifest");
        eprintln!("metal family {}: {} ", preset.id(), dir.display());
    }
    metal::set_clock(None);
}

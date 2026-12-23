//! A composed animation (`vulpine_gpui_motion::flow`) and the 30-a-second beat (`vulpine_gpui_motion::beat`) drawn
//! headless on Metal.
//!
//! - **The flow lands where its time says.** Six cards slide in on a `Stagger` and sway on a `LoopFor`; at any time
//!   the drawn picture is the flow's values at that time, and past its end the picture is the end pose and the flow
//!   asks no frame.
//! - `flow_reel` (ignored, by name): the cards' entrance and sway, and under them one second of 120 Hz display frames
//!   with the frames the beat draws lit (every 4th), a playhead running across, at 30 fps and 2x.
//!
//! The captures land under the test target's temp folder, or under `VULPINE_NATIVE_GATE_OUT`.

mod common;

use std::path::Path;
use std::time::Duration;

use vulpine_gpui_components::gpui::{
    canvas, div, fill, point, px, rgb, rgba, size, AnyWindowHandle, AppContext, Bounds, Context,
    Entity, IntoElement, ParentElement, Render, Styled, Window, WindowHandle,
};
use vulpine_gpui_gate::capture::{Flow, Options, Reel, RgbaImage, Timeline, Track};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_motion::beat::{next_frame, FrameCall, PERIOD};
use vulpine_gpui_motion::easing::Easing;
use vulpine_gpui_motion::flow::Choreography;

const GROUND: u32 = 0x000b_0d12;
const CARD: u32 = 0x3d7eff;
const W: f32 = 520.0;
const H: f32 = 300.0;
const CARDS: usize = 6;
/// Slots 0..6: each card's entrance (0 off to the left, 1 home); slots 6..12: each card's sway (0 to 1 and back).
const SLOTS: usize = 2 * CARDS;
const DISPLAY_HZ: u32 = 120;

fn choreography() -> Choreography {
    let entrance = Choreography::Stagger(
        0.12,
        (0..CARDS)
            .map(|i| Choreography::tween(i, 0.0, 1.0, 0.6, Easing::EaseOut))
            .collect(),
    );
    let sway = Choreography::LoopFor(
        2.4,
        Box::new(Choreography::Stagger(
            0.08,
            (0..CARDS)
                .map(|i| {
                    Choreography::Seq(vec![
                        Choreography::tween(CARDS + i, 0.0, 1.0, 0.3, Easing::EaseInOut),
                        Choreography::tween(CARDS + i, 1.0, 0.0, 0.3, Easing::EaseInOut),
                    ])
                })
                .collect(),
        )),
    );
    Choreography::Seq(vec![entrance, Choreography::Wait(0.3), sway])
}

/// The display frames (0-based, of one second at 120 Hz) the beat draws on.
fn beat_frames() -> Vec<bool> {
    let frame = Duration::from_nanos(1_000_000_000 / u64::from(DISPLAY_HZ));
    let mut since = Duration::ZERO;
    (0..DISPLAY_HZ)
        .map(|_| {
            since += frame;
            let draw = next_frame(since, frame, PERIOD, 1) == FrameCall::Draw;
            if draw {
                since = Duration::ZERO;
            }
            draw
        })
        .collect()
}

struct Stage {
    t: f64,
}

impl Render for Stage {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.t;
        let flow = choreography();
        let mut slots = [0.0; SLOTS];
        flow.at(t, &mut slots);
        let beats = beat_frames();
        div().size_full().bg(rgb(GROUND)).child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let o = bounds.origin;
                    for i in 0..CARDS {
                        let home = 24.0 + i as f32 * 80.0;
                        let x = home - (1.0 - slots[i] as f32) * 420.0;
                        let y = 40.0 - slots[CARDS + i] as f32 * 18.0;
                        let alpha = slots[i].clamp(0.0, 1.0) as f32;
                        let mut color = rgba((CARD << 8) | 0xff);
                        color.a = alpha;
                        window.paint_quad(
                            fill(
                                Bounds::new(o + point(px(x), px(y)), size(px(68.0), px(110.0))),
                                color,
                            )
                            .corner_radii(px(10.0)),
                        );
                    }
                    // One second of display frames, a cell each; the beat's draws lit; the playhead at this time.
                    let cell = 4.0;
                    let head = ((t.fract() * f64::from(DISPLAY_HZ)) as usize).min(beats.len() - 1);
                    for (i, drawn) in beats.iter().enumerate() {
                        let x = 20.0 + i as f32 * cell;
                        let lit = if *drawn { 0xf2a65aff } else { 0x2a3140ff };
                        let tall = if i == head { 40.0 } else { 26.0 };
                        let c = if i == head { 0xffffffff } else { lit };
                        window.paint_quad(fill(
                            Bounds::new(
                                o + point(px(x), px(240.0 - tall / 2.0)),
                                size(px(cell - 1.0), px(tall)),
                            ),
                            rgba(c),
                        ));
                    }
                },
            )
            .size_full(),
        )
    }
}

fn open(gate: &mut Headless) -> (AnyWindowHandle, Entity<Stage>) {
    let mut kept = None;
    let handle: WindowHandle<Stage> = gate
        .open("vulpine · flow", W, H, |_, cx| {
            let stage = cx.new(|_| Stage { t: 0.0 });
            kept = Some(stage.clone());
            stage
        })
        .expect("the stage opens headless");
    (handle.into(), kept.expect("the stage"))
}

fn at(gate: &mut Headless, window: AnyWindowHandle, stage: &Entity<Stage>, t: f64) {
    gate.app().update(|cx| {
        stage.update(cx, |s, cx| {
            s.t = t;
            cx.notify();
        })
    });
    gate.draw(window).unwrap();
}

#[test]
fn the_flow_draws_its_values_at_each_time_and_rests_on_its_end_pose() {
    let mut gate = common::kit_headless();
    let (window, stage) = open(&mut gate);
    let end = choreography().duration().expect("the flow ends");
    assert!(
        !choreography().needs_frame(end + 0.01),
        "past its end the flow asks no frame"
    );
    at(&mut gate, window, &stage, 0.2);
    let early = gate.capture(window).unwrap();
    at(&mut gate, window, &stage, 0.9);
    let home = gate.capture(window).unwrap();
    assert!(early != home, "the cards move between 0.2 s and 0.9 s");
    at(&mut gate, window, &stage, end + 0.5);
    let rest_a = gate.capture(window).unwrap();
    at(&mut gate, window, &stage, end + 3.0);
    let rest_b = gate.capture(window).unwrap();
    // The beat strip's playhead moves with the second's fraction; compare the cards' band only.
    // The cards are drawn above y = 200 px (400 device rows at 2x).
    let band = |img: &RgbaImage| -> Vec<u8> {
        let row = img.width() as usize * 4;
        img.as_raw()[..row * 400].to_vec()
    };
    assert!(
        band(&rest_a) == band(&rest_b),
        "at rest the cards hold the end pose"
    );
}

#[test]
#[ignore = "writes a film; run by name"]
fn flow_reel() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "flow-reel");
    let mut reel = Reel::create(&dir, Options::default()).expect("the reel folder");
    let mut gate = common::kit_headless();
    let (window, stage) = open(&mut gate);
    let film = Timeline::new(30)
        .frames("six cards enter on a stagger", 36, Track::Rest)
        .frames(
            "they sway on a loop; the beat draws every 4th display frame",
            72,
            Track::Rest,
        )
        .frames("at rest on the end pose", 30, Track::Rest);
    reel.record_view(&mut gate, window, &film, |gate, step| {
        at(gate, window, &stage, step.clock);
        Flow::Go
    })
    .expect("films the flow");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("flow reel: {frames} frames in {}", dir.display());
}

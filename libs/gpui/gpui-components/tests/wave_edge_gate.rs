//! `vulpine_gpui_components::wave_edge` drawn headless on Metal, the orb Halo's rim and a chip.
//!
//! - **Ripples, then rest.** While a voice speaks each draw asks the next frame; once it stops the water settles in
//!   bounded frames and three more draws ask none (the next-frame callbacks counted, `Window::simulate_next_frame`).
//! - **Reduce Motion.** The view's own switch and `App::reduce_motion`: the rim holds still at rest and asks no frame
//!   while it would ripple.
//! - **The switch-off.** A closing chip plays its line, dot and ripple, asking frames, then nothing is drawn and nothing
//!   is asked; under Reduce Motion it fades in place.
//! - `wave_edge_sheet` (ignored, run by name): the ripple strip (the Halo's rim and the chip through a sentence and its
//!   settling), the switch-off strip and `wave-edge-times.json` (the water's CPU a frame, the draw a frame while it
//!   moves). No golden frames: nothing here is blessed.
//! - `wave_edge_reel` (ignored, run by name): the reel's frames at 60 fps and 2x, filmed by the capture kit
//!   (`vulpine_gpui_gate::capture`).
//!
//! The captures land in `.t/native-gate/wave-edge` under the test target's temp folder, or under
//! `VULPINE_NATIVE_GATE_OUT`.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;
use std::time::Instant;

use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::theme;
use vulpine_gpui_components::wave_edge::{Depth, EdgeColors, Perimeter, WaveEdge};
use vulpine_gpui_gate::capture::{
    percentile, save_png, stack, Flow, Options, Reel, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_motion::ripple::Voice;

const FRAME: f32 = 1. / 60.;
const GROUND: u32 = 0x000b_0d12;

/// The view on its ground, centred in a box of its own size.
struct Stage {
    view: Entity<WaveEdge>,
    size: (f32, f32),
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(GROUND))
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme::SANS)
            .text_size(px(13.))
            .child(
                div()
                    .w(px(self.size.0))
                    .h(px(self.size.1))
                    .child(self.view.clone()),
            )
    }
}

/// The orb Halo's rim: a dark disc with a cyan rim (the Halo's dock colour).
fn halo() -> WaveEdge {
    WaveEdge::new(Perimeter::Circle, 96, 3)
        .with_depth(Depth {
            depth: 10.,
            trough: 0.4,
        })
        .with_paint(EdgeColors {
            fill: rgb(0x0010_161f),
            rim: Some((2., rgb(0x009f_f3ff))),
            ..EdgeColors::default()
        })
        .with_manual_clock()
}

/// A listening chip: earwig's charcoal pill with the fox accent's rim and a label.
fn chip() -> WaveEdge {
    WaveEdge::new(Perimeter::Pill, 96, 5)
        .with_depth(Depth {
            depth: 8.,
            trough: 0.4,
        })
        .with_paint(EdgeColors {
            rim: Some((1., rgb(0x00ff_7a3d))),
            ..EdgeColors::default()
        })
        .with_label("listening", rgb(0x00c0_caf5))
        .with_manual_clock()
}

/// (name, view, its size, the window's size).
type Case = (&'static str, fn() -> WaveEdge, (f32, f32), (f32, f32));
const CASES: [Case; 2] = [
    ("halo", halo, (120., 120.), (180., 180.)),
    ("chip", chip, (220., 44.), (300., 96.)),
];

fn open(gate: &mut Headless, case: &Case, reduced: bool) -> (AnyWindowHandle, Entity<WaveEdge>) {
    let (_, make, size, window) = *case;
    let mut view = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · wave edge", window.0, window.1, |window, cx| {
            let v = cx.new(|_| make().with_reduced_motion(reduced));
            view = Some(v.clone());
            let stage = cx.new(|_| Stage { view: v, size });
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the view opens headless");
    (handle.into(), view.expect("the view"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

/// The view moved one step: the level set, the clock moved `dt`.
fn moved(gate: &mut Headless, view: &Entity<WaveEdge>, level: Option<f32>, dt: f32) {
    gate.app().update(|cx| {
        view.update(cx, |v, cx| {
            v.set_level(level, cx);
            v.advance(dt, cx);
        })
    });
}

/// One frame: the view moved, a draw, and the frames that draw asked for.
fn frame(
    gate: &mut Headless,
    window: AnyWindowHandle,
    view: &Entity<WaveEdge>,
    level: Option<f32>,
    dt: f32,
) -> usize {
    moved(gate, view, level, dt);
    gate.draw(window).expect("draws");
    frames_asked(gate, window)
}

/// Talking: syllables at 4.5 Hz.
#[allow(clippy::cast_precision_loss)]
fn talk(n: usize) -> f32 {
    let t = n as f32 * FRAME;
    (std::f32::consts::TAU * 4.5 * t).sin().max(0.) * (0.55 + 0.45 * (1.3 * t).sin())
}

fn rests(gate: &mut Headless, view: &Entity<WaveEdge>) -> bool {
    gate.app().update(|cx| !view.read(cx).needs_frame())
}

#[test]
fn the_rim_and_the_chip_ripple_then_ask_no_frame_at_rest() {
    let mut gate = support::headless();
    for case in &CASES {
        let (window, view) = open(&mut gate, case, false);
        frames_asked(&mut gate, window);
        let asked: usize = (0..30)
            .map(|n| frame(&mut gate, window, &view, Some(talk(n + 4)), FRAME))
            .sum();
        assert!(
            asked >= 25,
            "{}: {asked} frames asked over 30 speaking draws",
            case.0
        );
        let settled = (0..240)
            .position(|_| {
                frame(&mut gate, window, &view, None, FRAME);
                rests(&mut gate, &view)
            })
            .expect("settles");
        assert!(settled <= 150, "{}: settles after {settled} frames", case.0);
        let before = gate.app().update(|cx| view.read(cx).frames_asked());
        let resting: usize = (0..3)
            .map(|_| {
                gate.draw(window).expect("draws");
                frames_asked(&mut gate, window)
            })
            .sum();
        let after = gate.app().update(|cx| view.read(cx).frames_asked());
        assert_eq!(
            (resting, after - before),
            (0, 0),
            "{}: frames asked at rest",
            case.0
        );
        assert!(gate.app().update(|cx| view.read(cx).ring().rests()));
    }
}

#[test]
fn reduce_motion_holds_the_rim_still_and_asks_none() {
    let mut gate = support::headless();
    for case in &CASES {
        // The view's own switch.
        let (window, view) = open(&mut gate, case, true);
        frames_asked(&mut gate, window);
        let asked: usize = (0..30)
            .map(|n| frame(&mut gate, window, &view, Some(talk(n + 4)), FRAME))
            .sum();
        assert_eq!(asked, 0, "{}: frames asked with Reduce Motion", case.0);
        assert!(gate.app().update(|cx| view.read(cx).ring().rests()));
        // The app's.
        let (window, view) = open(&mut gate, case, false);
        gate.app().update(|cx| cx.set_reduce_motion(true));
        frames_asked(&mut gate, window);
        let asked: usize = (0..30)
            .map(|n| frame(&mut gate, window, &view, Some(talk(n + 4)), FRAME))
            .sum();
        gate.app().update(|cx| cx.set_reduce_motion(false));
        assert_eq!(
            asked, 0,
            "{}: frames asked under App::reduce_motion",
            case.0
        );
    }
}

#[test]
fn the_switch_off_plays_out_then_asks_none() {
    let mut gate = support::headless();
    for reduced in [false, true] {
        let (window, view) = open(&mut gate, &CASES[1], reduced);
        for n in 0..10 {
            frame(&mut gate, window, &view, Some(talk(n + 4)), FRAME);
        }
        gate.app().update(|cx| view.update(cx, |v, cx| v.close(cx)));
        let asked: Vec<usize> = (0..36)
            .map(|_| frame(&mut gate, window, &view, None, FRAME))
            .collect();
        let playing: usize = asked.iter().take(6).sum();
        assert!(
            playing >= 5,
            "reduced {reduced}: the switch-off asks frames: {asked:?}"
        );
        assert!(
            gate.app().update(|cx| view.read(cx).closed()),
            "reduced {reduced}"
        );
        let resting: usize = (0..3)
            .map(|_| {
                gate.draw(window).expect("draws");
                frames_asked(&mut gate, window)
            })
            .sum();
        assert_eq!(resting, 0, "reduced {reduced}: frames asked once closed");
    }
}

// ------------------------------------------------------------------------------------------------ the sheet

/// The strips' ground between cells.
const SHEET: [u8; 4] = [40, 44, 52, 255];

#[test]
#[ignore = "writes the stills and the frame times; run by name"]
fn wave_edge_sheet() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "wave-edge");
    let mut gate = support::headless();
    // The ripple strip: a sentence of 1.2 s, then its settling, captured at these frames.
    let moments = [0_usize, 9, 21, 36, 54, 72, 87, 108];
    let mut rows = Vec::new();
    let mut draw_ms = Vec::new();
    for case in &CASES {
        let (window, view) = open(&mut gate, case, false);
        let mut cells = vec![gate.capture(window).expect("captures")];
        for n in 1..=*moments.last().unwrap() {
            let level = (n <= 72).then(|| talk(n));
            let started = Instant::now();
            frame(&mut gate, window, &view, level, FRAME);
            draw_ms.push(started.elapsed().as_secs_f64() * 1e3);
            if moments.contains(&n) {
                cells.push(gate.capture(window).expect("captures"));
            }
        }
        let settled = (0..240)
            .position(|_| {
                frame(&mut gate, window, &view, None, FRAME);
                rests(&mut gate, &view)
            })
            .expect("settles");
        let asked: usize = (0..3)
            .map(|_| {
                gate.draw(window).expect("draws");
                frames_asked(&mut gate, window)
            })
            .sum();
        assert_eq!(asked, 0);
        cells.push(gate.capture(window).expect("captures"));
        eprintln!(
            "{}: settled {settled} frames after the last capture",
            case.0
        );
        let row = stack(&cells, true, 4, SHEET);
        save_png(&dir, &format!("ripple-strip-{}.png", case.0), &row).expect("writes");
        rows.push(row);
    }
    save_png(&dir, "ripple-strip.png", &stack(&rows, false, 8, SHEET)).expect("writes");

    // The switch-off strip: the chip mid-sentence, closed, captured every few frames to nothing.
    for (name, reduced) in [
        ("switch-off-strip.png", false),
        ("switch-off-strip-reduced.png", true),
    ] {
        let (window, view) = open(&mut gate, &CASES[1], reduced);
        for n in 0..24 {
            frame(&mut gate, window, &view, Some(talk(n + 4)), FRAME);
        }
        let mut cells = vec![gate.capture(window).expect("captures")];
        gate.app().update(|cx| view.update(cx, |v, cx| v.close(cx)));
        for n in 1..=24 {
            frame(&mut gate, window, &view, None, FRAME);
            if n % 2 == 0 {
                cells.push(gate.capture(window).expect("captures"));
            }
        }
        save_png(&dir, name, &stack(&cells, true, 4, SHEET)).expect("writes");
    }

    // The water's CPU a frame: a 96-node ring through 10 s of talk and its settling.
    let mut voice = Voice::new(96, 9);
    let mut sim_us = Vec::new();
    for n in 0..720 {
        let level = (n < 600).then(|| talk(n));
        let started = Instant::now();
        voice.advance(FRAME, level);
        sim_us.push(started.elapsed().as_secs_f64() * 1e6);
    }
    let times = format!(
        "{{\"nodes\":96,\"sim_us\":[{:.2},{:.2}],\"draw_ms_moving\":[{:.3},{:.3}],\"frames\":{}}}\n",
        percentile(&mut sim_us.clone(), 0.5),
        percentile(&mut sim_us, 0.95),
        percentile(&mut draw_ms.clone(), 0.5),
        percentile(&mut draw_ms, 0.95),
        720,
    );
    std::fs::write(dir.join("wave-edge-times.json"), &times).expect("writes");
    eprintln!("wave-edge times {times}");
    eprintln!("wave-edge sheet in {}", dir.display());
}

// ------------------------------------------------------------------------------------------------ the reel

/// A scripted sentence for the reel: three phrases of syllables at about 4.5 Hz with short pauses between.
#[allow(clippy::cast_precision_loss)]
fn sentence(n: usize) -> Option<f32> {
    let t = n as f32 * FRAME;
    let phrase = [(0.0, 0.9), (1.1, 2.0), (2.25, 3.0)]
        .iter()
        .any(|&(from, to)| (from..to).contains(&t));
    phrase.then(|| talk(n + 4).max(0.08))
}

/// The reel on the capture kit: each frame centred on a 640 x 400 device-pixel canvas of the ground.
#[test]
#[ignore = "writes the reel's frames (60 fps, 2x) for an MP4; run by name"]
fn wave_edge_reel() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "wave-edge-reel");
    let options = Options {
        canvas: Some((640, 400)),
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    let mut gate = support::headless();
    // The Halo: 0.5 s at rest, a 3 s sentence, its settling, 0.5 s at rest.
    let halo = Timeline::new(60)
        .frames("halo at rest", 30, Track::Rest)
        .frames("halo speaking", 180, Track::curve(sentence))
        .until("halo settling", 240, Track::Rest)
        .frames("halo settled", 30, Track::Rest);
    let (window, view) = open(&mut gate, &CASES[0], false);
    reel.record_view(&mut gate, window, &halo, |gate, step| {
        if step.segment == "halo settling" && rests(gate, &view) {
            return Flow::Done;
        }
        moved(gate, &view, step.level, step.dt);
        Flow::Go
    })
    .expect("films the halo");
    // The chip: speaking, closed (the CRT switch-off), then the same under Reduce Motion (a fade).
    for (reduced, speaking, closing) in [
        (false, "chip speaking", "chip switch-off"),
        (
            true,
            "chip speaking, reduce motion",
            "chip fade, reduce motion",
        ),
    ] {
        let chip = Timeline::new(60)
            .frames(speaking, 48, Track::curve(|n| Some(talk(n + 4))))
            .frames(closing, 54, Track::Rest);
        let (window, view) = open(&mut gate, &CASES[1], reduced);
        reel.record_view(&mut gate, window, &chip, |gate, step| {
            if step.segment == closing && step.local == 0 {
                gate.app().update(|cx| view.update(cx, |v, cx| v.close(cx)));
            }
            moved(gate, &view, step.level, step.dt);
            Flow::Go
        })
        .expect("films the chip");
    }
    let settling = reel.written("halo settling").unwrap_or(0);
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!(
        "wave-edge reel: {frames} frames (halo settled {settling} frames after the sentence) in {}",
        dir.display()
    );
}

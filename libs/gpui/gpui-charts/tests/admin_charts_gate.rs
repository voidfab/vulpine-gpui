//! The Admin charts drawn headless on Metal, on the capture kit.
//!
//! - **At rest, nothing is asked.** The budget lanes and an interactive sparkline draw, then three draws ask no next
//!   frame (`Window::simulate_next_frame`). A pointer that moves within one reading's reach notifies nothing: the
//!   stage's notifications are counted (`App::observe`), since a notify is what makes the next frame draw.
//! - **The pointer's rules.** A plain wheel leaves the chart alone (the page scrolls); Command and the wheel zoom it
//!   ("showing readings a\u{2013}b of n"); a brush released outside the chart still lands, and is not left drawn; a
//!   pointer over an empty sparkline reads nothing and does not panic.
//! - `admin_charts_stills` (ignored, by name): the lanes of four turn legs from three receipts (one over its budget)
//!   and the crosshair on a reading.
//! - `admin_charts_reel` (ignored, by name): the crosshair read across a sparkline, a wheel zoom, a brush and the
//!   double click back, at 30 fps and 2x. Nothing is blessed.
//!
//! The captures land under the test target's temp folder, or under `VULPINE_NATIVE_GATE_OUT`.

mod common;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use vulpine_gpui_charts::chart::budget::{render_lanes, Allowance, Tones};
use vulpine_gpui_charts::chart::interact::{InteractInk, InteractiveSpark};
use vulpine_gpui_charts::chart::spark::Sparkline;
use vulpine_gpui_components::gpui::{
    div, point, px, rgb, AnyWindowHandle, AppContext, Context, IntoElement, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PlatformInput, Render,
    ScrollDelta, ScrollEvent, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{save_png, Flow, Options, Reel, Timeline, Track};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_looks::paint::PaintMode;

const W: f32 = 800.0;
const H: f32 = 360.0;
const GROUND: u32 = 0x000b_0d12;
/// Where the sparkline sits in the window.
const SPARK: (f32, f32, f32, f32) = (40.0, 196.0, 720.0, 120.0);
/// Where an empty sparkline sits.
const EMPTY: (f32, f32, f32, f32) = (40.0, 326.0, 200.0, 24.0);

/// The turn legs of three committed receipts against turn-budget.v1's slow budgets (ms).
fn receipt_lanes() -> Vec<Allowance> {
    vec![
        Allowance::new("Hearing you finish", 3735.0, 1200.0).typical(653.0),
        Allowance::new("Thinking", 2372.0, 5500.0).typical(1540.0),
        Allowance::new("Making the speech", 810.0, 850.0).typical(380.0),
        Allowance::new("Playing the speech", 346.0, 350.0).typical(302.0),
    ]
}

fn tones() -> Tones {
    Tones {
        track: rgb(0x0022_262e),
        within: rgb(0x00ff_7a3d),
        over: rgb(0x00e5_4d4d),
        ceiling: rgb(0x0088_8c96),
        text: rgb(0x00e8_eaee),
        muted: rgb(0x0098_9ca6),
    }
}

/// A turn leg's p50 over 120 readings (ms): a slow swell, a little noise, two slow turns.
fn readings() -> Vec<f32> {
    (0..120)
        .map(|i| {
            let t = i as f32;
            let spike = if i == 37 || i == 88 { 2100.0 } else { 0.0 };
            1150.0 + (t * 0.11).sin() * 220.0 + ((t * 1.7).sin() * 40.0) + spike
        })
        .collect()
}

fn word(v: f32) -> String {
    vulpine_gpui_charts::chart::budget::seconds(v)
}

struct Stage;

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let line = rgb(0x00ff_7a3d);
        let spark = Sparkline::new(readings(), (0.0, 3600.0), line)
            .guide(1300.0, with_alpha(rgb(0x0088_8c96), 0.8));
        let ink = InteractInk {
            crosshair: rgb(0x00e8_eaee),
            brush: with_alpha(line, 0.18),
            tooltip_ground: rgb(0x0016_1a21),
            tooltip_text: rgb(0x00e8_eaee),
        };
        div()
            .size_full()
            .relative()
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .child(
                div()
                    .absolute()
                    .left(px(40.0))
                    .top(px(36.0))
                    .w(px(720.0))
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .children(render_lanes(
                        "charts-lane",
                        &receipt_lanes(),
                        &tones(),
                        PaintMode::Flat,
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left(px(SPARK.0))
                    .top(px(SPARK.1))
                    .w(px(SPARK.2))
                    .h(px(SPARK.3))
                    .child(InteractiveSpark::new(
                        "charts-trend",
                        "Thinking lately",
                        "120 readings",
                        PaintMode::Flat,
                        spark,
                        word,
                        ink,
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left(px(EMPTY.0))
                    .top(px(EMPTY.1))
                    .w(px(EMPTY.2))
                    .h(px(EMPTY.3))
                    .child(InteractiveSpark::new(
                        "charts-empty",
                        "Nothing yet",
                        "no readings",
                        PaintMode::Flat,
                        Sparkline::new(Vec::new(), (0.0, 1.0), line),
                        word,
                        ink,
                    )),
            )
    }
}

fn open(gate: &mut Headless) -> AnyWindowHandle {
    open_counted(gate).0
}

/// The window, and a count of the stage's notifications (each one is a frame to draw).
fn open_counted(gate: &mut Headless) -> (AnyWindowHandle, Rc<Cell<usize>>) {
    let mut kept = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · admin charts", W, H, |window, cx| {
            let stage = cx.new(|_| Stage);
            kept = Some(stage.clone());
            cx.new(|cx| Root::new(stage, window, cx))
        })
        .expect("the stage opens headless");
    let window = handle.into();
    let stage = kept.expect("the stage");
    let count = Rc::new(Cell::new(0));
    let seen = count.clone();
    gate.app().update(|cx| {
        cx.observe(&stage, move |_, _| seen.set(seen.get() + 1))
            .detach()
    });
    gate.draw(window).unwrap();
    (window, count)
}

/// What the trend says to a screen reader.
fn trend_says(gate: &mut Headless, window: AnyWindowHandle) -> String {
    gate.tree(window)
        .expect("the tree")
        .one("Image", "Thinking lately")
        .expect("the trend")
        .value
        .clone()
        .unwrap_or_default()
}

fn at(gate: &mut Headless, window: AnyWindowHandle, x: f32, y: f32, held: bool) {
    send(
        gate,
        window,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: held.then_some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }),
    );
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn send(gate: &mut Headless, window: AnyWindowHandle, input: PlatformInput) {
    gate.app()
        .update_window(window, |_, window, cx| {
            window.dispatch_event(input, cx);
        })
        .unwrap();
    gate.draw(window).unwrap();
}

/// The pointer at `t` (0..1) across the sparkline, at its middle height.
fn over(t: f32) -> vulpine_gpui_components::gpui::Point<vulpine_gpui_components::gpui::Pixels> {
    point(px(SPARK.0 + SPARK.2 * t), px(SPARK.1 + SPARK.3 / 2.0))
}

fn hover(gate: &mut Headless, window: AnyWindowHandle, t: f32, held: bool) {
    let pressed_button = held.then_some(MouseButton::Left);
    send(
        gate,
        window,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: over(t),
            pressed_button,
            modifiers: Modifiers::default(),
        }),
    );
}

fn press(gate: &mut Headless, window: AnyWindowHandle, t: f32, clicks: usize) {
    send(
        gate,
        window,
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: over(t),
            click_count: clicks,
            ..Default::default()
        }),
    );
}

fn release(gate: &mut Headless, window: AnyWindowHandle, t: f32, clicks: usize) {
    send(
        gate,
        window,
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: over(t),
            click_count: clicks,
            ..Default::default()
        }),
    );
}

/// A wheel of `lines` over the sparkline; `zoom` holds Command (a plain wheel is the page's).
fn wheel(gate: &mut Headless, window: AnyWindowHandle, t: f32, lines: f32, zoom: bool) {
    send(
        gate,
        window,
        PlatformInput::Scroll(ScrollEvent {
            position: over(t),
            delta: ScrollDelta::Lines(point(0.0, lines)),
            modifiers: Modifiers {
                platform: zoom,
                ..Modifiers::default()
            },
            ..Default::default()
        }),
    );
}

#[test]
fn the_charts_rest_and_an_idle_pointer_asks_no_frame() {
    let mut gate = common::kit_headless();
    let (window, notified) = open_counted(&mut gate);
    for _ in 0..3 {
        gate.draw(window).unwrap();
        assert_eq!(frames_asked(&mut gate, window), 0, "at rest");
    }
    assert_eq!(notified.get(), 0, "at rest nothing notifies");
    hover(&mut gate, window, 0.5, false);
    assert_eq!(notified.get(), 1, "the crosshair lands: one notify");
    let read = trend_says(&mut gate, window);
    assert!(
        read.contains("at the pointer"),
        "the crosshair reads a turn: {read:?}"
    );
    // Within one reading's reach (720 px over 119 gaps: 6 px apart), the crosshair stays: no notify, no frame.
    for k in 1..=3 {
        hover(&mut gate, window, 0.5 + k as f32 / SPARK.2, false);
        assert_eq!(notified.get(), 1, "an idle pointer notifies nothing");
        assert_eq!(frames_asked(&mut gate, window), 0, "an idle pointer");
    }
}

#[test]
fn a_plain_wheel_is_the_pages_and_command_zooms() {
    let mut gate = common::kit_headless();
    let (window, notified) = open_counted(&mut gate);
    hover(&mut gate, window, 0.5, false);
    let before = notified.get();
    wheel(&mut gate, window, 0.5, 2.0, false);
    assert_eq!(
        notified.get(),
        before,
        "a plain wheel leaves the chart alone"
    );
    assert!(!trend_says(&mut gate, window).contains("showing readings"));
    wheel(&mut gate, window, 0.5, 2.0, true);
    assert_eq!(notified.get(), before + 1, "Command and the wheel zoom it");
    let read = trend_says(&mut gate, window);
    assert!(read.contains("showing readings"), "{read:?}");
    gate.draw(window).unwrap();
    assert_eq!(
        frames_asked(&mut gate, window),
        0,
        "a zoom jumps; nothing animates"
    );
}

#[test]
fn a_brush_released_outside_the_chart_still_lands() {
    let mut gate = common::kit_headless();
    let window = open(&mut gate);
    press(&mut gate, window, 0.2, 1);
    hover(&mut gate, window, 0.5, true);
    // Out of the chart (over the lanes above it), then the button comes up there.
    at(&mut gate, window, 400.0, 60.0, true);
    send(
        &mut gate,
        window,
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: point(px(400.0), px(60.0)),
            click_count: 1,
            ..Default::default()
        }),
    );
    let read = trend_says(&mut gate, window);
    assert!(
        read.contains("showing readings 25\u{2013}61 of 120"),
        "{read:?}"
    );
}

#[test]
fn an_empty_sparkline_reads_nothing_under_the_pointer() {
    let mut gate = common::kit_headless();
    let window = open(&mut gate);
    at(
        &mut gate,
        window,
        EMPTY.0 + EMPTY.2 / 2.0,
        EMPTY.1 + EMPTY.3 / 2.0,
        false,
    );
    gate.draw(window).unwrap();
    let tree = gate.tree(window).expect("the tree");
    let empty = tree.one("Image", "Nothing yet").expect("the empty trend");
    assert_eq!(empty.value.as_deref(), Some("no readings"));
}

fn stills_dir(name: &str) -> std::path::PathBuf {
    out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name)
}

#[test]
#[ignore = "writes stills; run by name"]
fn admin_charts_stills() {
    let dir = stills_dir("charts-stills");
    let mut gate = common::kit_headless();
    let window = open(&mut gate);
    let rest = gate.capture(window).unwrap();
    save_png(&dir, "admin-charts-at-rest.png", &rest).unwrap();
    hover(&mut gate, window, 37.0 / 119.0, false);
    let read = gate.capture(window).unwrap();
    save_png(&dir, "admin-charts-crosshair.png", &read).unwrap();
    eprintln!("admin charts stills: {}", dir.display());
}

#[test]
#[ignore = "writes a film; run by name"]
fn admin_charts_reel() {
    let dir = stills_dir("charts-reel");
    let mut reel = Reel::create(&dir, Options::default()).expect("the reel folder");
    let mut gate = common::kit_headless();
    let window = open(&mut gate);
    let film = Timeline::new(30)
        .frames("at rest", 20, Track::Rest)
        .frames("the crosshair reads each turn", 75, Track::Rest)
        .frames("the wheel zooms in", 30, Track::Rest)
        .frames("a brush picks a span", 36, Track::Rest)
        .frames("a double click shows every turn", 24, Track::Rest)
        .frames("at rest again", 20, Track::Rest);
    reel.record_view(&mut gate, window, &film, |gate, step| {
        let n = step.local as f32;
        match step.segment {
            "the crosshair reads each turn" => hover(gate, window, 0.02 + 0.96 * n / 74.0, false),
            "the wheel zooms in" if step.local % 5 == 0 => wheel(gate, window, 0.7, 1.0, true),
            "a brush picks a span" => match step.local {
                0 => press(gate, window, 0.2, 1),
                35 => release(gate, window, 0.55, 1),
                k => hover(gate, window, 0.2 + 0.35 * k as f32 / 34.0, true),
            },
            "a double click shows every turn" if step.local == 6 => {
                press(gate, window, 0.5, 2);
                release(gate, window, 0.5, 2);
            }
            "a double click shows every turn" => hover(gate, window, 0.5, false),
            _ => {}
        }
        Flow::Go
    })
    .expect("films the charts");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("admin charts reel: {frames} frames in {}", dir.display());
}

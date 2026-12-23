//! The chart foundations (`chart::{settle, glide, reveal, ink, interact_plot, quad_batch}`) drawn
//! headless on Metal through their sample page, `chart::foundations::Foundations`, on a fixed clock the test moves.
//!
//! - **Frames only while moving.** The bars grow in and the page asks frames while they do, then three draws ask none;
//!   new tile sizes glide (frames asked) and rest (none). Under Reduce Motion nothing asks a frame.
//! - **The long plot.** A plain wheel leaves it alone; Command and the wheel zoom it ("showing readings a\u{2013}b");
//!   the pointer over it reads the nearest point; nothing animates.
//! - `quad_batch_paint_cost` (ignored, by name): the measurement taken before any batching, the hexbin, the heatmap and
//!   bars at about 5,000 cells each: a frame's median (the view re-rendered, laid out, painted and drawn by Metal into
//!   the captured frame) against a bare window's and the shape building's; one JSON line each.
//! - `foundations_stills` and `foundations_reel` (ignored, by name): stills (at rest, two tiles mid-glide, the bars a
//!   third of the way, the crosshair) and a film. Nothing is blessed.

mod common;

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use vulpine_gpui_charts::chart::foundations::{tiles, Foundations, PageTime, SIZE};
use vulpine_gpui_charts::chart::hex_cells::{hex_chart, HexChart};
use vulpine_gpui_charts::chart::quad_batch::{self, PaintCost, BOX};
use vulpine_gpui_charts::chart::{chart, Chart};
use vulpine_gpui_components::gpui::{
    div, point, px, AnyElement, AnyWindowHandle, AppContext, Context, Entity, IntoElement,
    Modifiers, MouseMoveEvent, ParentElement, PlatformInput, Render, ScrollDelta, ScrollEvent,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_gate::capture::{save_png, Flow, Options, Reel, Timeline, Track};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_looks::paint::PaintMode;

const FRAME: Duration = Duration::from_millis(16);
/// The long plot's middle, in window px (the fourth panel of the 2 x 2 page).
const PLOT: (f32, f32) = (717.0, 470.0);

fn open(gate: &mut Headless, reduce: bool) -> (AnyWindowHandle, Entity<Foundations>) {
    let mut kept = None;
    let handle: WindowHandle<Root> = gate
        .open(
            "vulpine · chart foundations",
            SIZE.0,
            SIZE.1,
            |window, cx| {
                let page =
                    cx.new(|_| Foundations::new(PaintMode::Flat, PageTime::Pinned).reduced(reduce));
                kept = Some(page.clone());
                cx.new(|cx| Root::new(page, window, cx))
            },
        )
        .expect("the page opens headless");
    let window = handle.into();
    gate.draw(window).unwrap();
    (window, kept.expect("the page"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

/// Moves the page's clock on by `dt` and draws.
fn tick(gate: &mut Headless, window: AnyWindowHandle, page: &Entity<Foundations>, dt: Duration) {
    gate.app().update(|cx| {
        page.update(cx, |p, cx| {
            p.advance(dt);
            cx.notify();
        })
    });
    gate.draw(window).unwrap();
}

fn change(gate: &mut Headless, page: &Entity<Foundations>, f: impl FnOnce(&mut Foundations)) {
    gate.app().update(|cx| {
        page.update(cx, |p, cx| {
            f(p);
            cx.notify();
        })
    });
}

/// Draws frame by frame until the page rests; how many frames that took (bounded).
fn run_to_rest(gate: &mut Headless, window: AnyWindowHandle, page: &Entity<Foundations>) -> usize {
    let mut frames = 0;
    while gate.app().read_entity(page, |p, _| p.moving()) {
        tick(gate, window, page, FRAME);
        frames += 1;
        assert!(frames < 200, "the page never rests");
    }
    frames
}

fn resting(gate: &mut Headless, window: AnyWindowHandle, what: &str) {
    // A frame asked by the draw that ended the move shows once.
    let _ = frames_asked(gate, window);
    for draw in 0..3 {
        gate.draw(window).unwrap();
        assert_eq!(frames_asked(gate, window), 0, "{what}, draw {draw}");
    }
}

#[test]
fn the_page_asks_frames_only_while_something_moves() {
    let mut gate = common::kit_headless();
    let (window, page) = open(&mut gate, false);
    assert!(frames_asked(&mut gate, window) > 0, "the bars grow in");
    let swept = run_to_rest(&mut gate, window, &page);
    assert!(swept > 10, "a sweep, not a jump: {swept} frames");
    resting(&mut gate, window, "after the bars grew in");
    change(&mut gate, &page, |p| p.set_tiles(tiles(1)));
    tick(&mut gate, window, &page, FRAME);
    assert!(frames_asked(&mut gate, window) > 0, "new tiles glide");
    // A retarget mid-flight keeps it moving, from where it stands.
    tick(&mut gate, window, &page, Duration::from_millis(120));
    change(&mut gate, &page, |p| p.set_tiles(tiles(2)));
    tick(&mut gate, window, &page, FRAME);
    assert!(frames_asked(&mut gate, window) > 0, "a retarget glides on");
    run_to_rest(&mut gate, window, &page);
    resting(&mut gate, window, "after the tiles glided");
}

#[test]
fn reduce_motion_lands_every_move_at_once() {
    let mut gate = common::kit_headless();
    let (window, page) = open(&mut gate, true);
    resting(&mut gate, window, "the bars are whole at once");
    change(&mut gate, &page, |p| p.set_tiles(tiles(1)));
    gate.draw(window).unwrap();
    resting(&mut gate, window, "new tiles land at once");
}

fn plot_says(gate: &mut Headless, window: AnyWindowHandle) -> String {
    gate.tree(window)
        .expect("the tree")
        .one("Image", "Two long series")
        .expect("the plot")
        .value
        .clone()
        .unwrap_or_default()
}

fn send(gate: &mut Headless, window: AnyWindowHandle, input: PlatformInput) {
    gate.app()
        .update_window(window, |_, window, cx| {
            window.dispatch_event(input, cx);
        })
        .unwrap();
    gate.draw(window).unwrap();
}

fn hover(gate: &mut Headless, window: AnyWindowHandle, x: f32, y: f32) {
    send(
        gate,
        window,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: None,
            modifiers: Modifiers::default(),
        }),
    );
}

fn wheel(gate: &mut Headless, window: AnyWindowHandle, lines: f32, zoom: bool) {
    send(
        gate,
        window,
        PlatformInput::Scroll(ScrollEvent {
            position: point(px(PLOT.0), px(PLOT.1)),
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
fn the_long_plot_zooms_only_with_command_and_reads_the_pointer() {
    let mut gate = common::kit_headless();
    let (window, page) = open(&mut gate, false);
    run_to_rest(&mut gate, window, &page);
    hover(&mut gate, window, PLOT.0, PLOT.1);
    let read = plot_says(&mut gate, window);
    assert!(read.contains("at the pointer #"), "{read:?}");
    wheel(&mut gate, window, 3.0, false);
    assert!(
        !plot_says(&mut gate, window).contains("showing"),
        "a plain wheel is the page's"
    );
    wheel(&mut gate, window, 3.0, true);
    let read = plot_says(&mut gate, window);
    assert!(read.contains("showing readings"), "{read:?}");
    resting(&mut gate, window, "a zoom jumps; nothing animates");
}

#[test]
fn a_keyboard_reader_can_inspect_zoom_and_leave_the_long_plot() {
    let mut gate = common::kit_headless();
    let (window, page) = open(&mut gate, true);
    run_to_rest(&mut gate, window, &page);
    gate.reach(window, "Image", "Two long series").unwrap();
    gate.press(window, "home").unwrap();
    let start = plot_says(&mut gate, window);
    assert!(start.contains("selected #"), "{start}");
    gate.press(window, "right").unwrap();
    assert_ne!(plot_says(&mut gate, window), start);
    gate.press(window, "left").unwrap();
    assert_eq!(plot_says(&mut gate, window), start);
    gate.press(window, "up").unwrap();
    let zoom = plot_says(&mut gate, window);
    assert!(zoom.contains("showing readings"), "{zoom}");
    gate.press(window, "end").unwrap();
    assert_ne!(plot_says(&mut gate, window), zoom);
    gate.press(window, "escape").unwrap();
    let rest = plot_says(&mut gate, window);
    assert!(
        !rest.contains("selected") && !rest.contains("showing"),
        "{rest}"
    );
    resting(&mut gate, window, "keyboard inspection");
}

// ------------------------------------------------------------------------------------------ the measurement

/// How many times a [`Cells`] view has rendered: the measurement proves each timed frame re-rendered it.
static RENDERS: AtomicUsize = AtomicUsize::new(0);

/// One chart filling the window, or nothing (the bare window).
struct Cells {
    which: Option<&'static str>,
}

impl Render for Cells {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        RENDERS.fetch_add(1, Ordering::SeqCst);
        let body: Option<AnyElement> = match self.which {
            Some("hexbin") => Some(
                hex_chart(
                    "cells",
                    "Cells",
                    "",
                    PaintMode::Flat,
                    quad_batch::hexbin(6.0),
                )
                .size_full()
                .into_any_element(),
            ),
            Some("heat") => Some(
                chart("cells", "Cells", "", PaintMode::Flat, quad_batch::heat())
                    .size_full()
                    .into_any_element(),
            ),
            Some("bars") => Some(
                chart("cells", "Cells", "", PaintMode::Flat, quad_batch::bars())
                    .size_full()
                    .into_any_element(),
            ),
            _ => None,
        };
        div()
            .w(px(BOX.0))
            .h(px(BOX.1))
            .bg(vulpine_gpui_components::theme::rgb(0x0b0d12))
            .children(body)
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The median microseconds of `n` frames of `which`, each in a fresh window: opened, drawn (render, layout, paint)
/// and drawn by Metal into the captured frame, then closed. A fresh window's first frame always renders its view (a
/// notified view in a window already drawn did not re-render in the headless context, so the probe does not rely on
/// invalidation); the count of renders proves it. Window creation and the read-back are in the bare window's frames
/// too, so the subtraction takes them out. One untimed frame first warms the shaders and the text system.
fn draws(gate: &mut Headless, which: Option<&'static str>, n: usize) -> f64 {
    let frame = |gate: &mut Headless| {
        let before = RENDERS.load(Ordering::SeqCst);
        let started = Instant::now();
        let handle: WindowHandle<Root> = gate
            .open("vulpine · cells", BOX.0, BOX.1, |window, cx| {
                let cells = cx.new(|_| Cells { which });
                cx.new(|cx| Root::new(cells, window, cx))
            })
            .expect("opens");
        let window: AnyWindowHandle = handle.into();
        gate.draw(window).unwrap();
        gate.capture(window).unwrap();
        let took = started.elapsed().as_secs_f64() * 1e6;
        assert!(
            RENDERS.load(Ordering::SeqCst) > before,
            "a timed frame of {which:?} did not render the view"
        );
        gate.app()
            .update_window(window, |_, window, _| window.remove_window())
            .expect("closes");
        took
    };
    let _ = frame(gate);
    median((0..n).map(|_| frame(gate)).collect())
}

fn build_us(f: impl Fn()) -> f64 {
    median(
        (0..15)
            .map(|_| {
                let started = Instant::now();
                f();
                started.elapsed().as_secs_f64() * 1e6
            })
            .collect(),
    )
}

#[test]
#[ignore = "measures; run by name"]
fn quad_batch_paint_cost() {
    let mut gate = common::kit_headless();
    let bare = draws(&mut gate, None, 15);
    let (w, h) = BOX;
    let hex = quad_batch::hexbin(6.0);
    let rows: [(&str, usize, f64); 3] = [
        (
            "hexbin",
            hex.shades(w, h).len(),
            build_us(|| {
                let _ = hex.hex_paint(PaintMode::Flat, w, h);
            }),
        ),
        (
            "heat",
            quad_batch::heat().cells.len(),
            build_us(|| {
                let _ = quad_batch::heat().shapes(PaintMode::Flat, w, h);
            }),
        ),
        (
            "bars",
            quad_batch::bars().values.len(),
            build_us(|| {
                let _ = quad_batch::bars().shapes(PaintMode::Flat, w, h);
            }),
        ),
    ];
    for (name, cells, build) in rows {
        let cost = PaintCost {
            draw_us: draws(&mut gate, Some(name), 15),
            bare_us: bare,
            build_us: build,
        };
        println!(
            "{{\"chart\":\"{name}\",\"cells\":{cells},\"draw_us\":{:.0},\"bare_us\":{:.0},\"build_us\":{:.0},\"paint_ms\":{:.2},\"paint_bound\":{}}}",
            cost.draw_us,
            cost.bare_us,
            cost.build_us,
            cost.paint_ms(),
            cost.paint_bound()
        );
    }
}

// ------------------------------------------------------------------------------------------ the pictures

fn dir(name: &str) -> std::path::PathBuf {
    out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name)
}

#[test]
#[ignore = "writes stills; run by name"]
fn foundations_stills() {
    let dir = dir("foundations-stills");
    let mut gate = common::kit_headless();
    let (window, page) = open(&mut gate, false);
    // The bars a third of the way: the front at 8 of 24 bars (24 bars a second: a third of a second in, frame by
    // frame, since one long step is cut to the clock's cap as a stall is).
    for _ in 0..20 {
        tick(&mut gate, window, &page, Duration::from_nanos(16_666_667));
    }
    save_png(&dir, "bars-a-third.png", &gate.capture(window).unwrap()).unwrap();
    run_to_rest(&mut gate, window, &page);
    save_png(&dir, "at-rest.png", &gate.capture(window).unwrap()).unwrap();
    change(&mut gate, &page, |p| p.set_tiles(tiles(1)));
    tick(&mut gate, window, &page, Duration::ZERO);
    for _ in 0..6 {
        tick(&mut gate, window, &page, Duration::from_millis(15));
    }
    save_png(
        &dir,
        "tiles-mid-glide-1.png",
        &gate.capture(window).unwrap(),
    )
    .unwrap();
    for _ in 0..6 {
        tick(&mut gate, window, &page, Duration::from_millis(15));
    }
    save_png(
        &dir,
        "tiles-mid-glide-2.png",
        &gate.capture(window).unwrap(),
    )
    .unwrap();
    run_to_rest(&mut gate, window, &page);
    hover(&mut gate, window, PLOT.0, PLOT.1);
    save_png(&dir, "plot-crosshair.png", &gate.capture(window).unwrap()).unwrap();
    wheel(&mut gate, window, 6.0, true);
    save_png(&dir, "plot-zoomed.png", &gate.capture(window).unwrap()).unwrap();
    eprintln!("foundations stills: {}", dir.display());
}

#[test]
#[ignore = "writes a film; run by name"]
fn foundations_reel() {
    let dir = dir("foundations-reel");
    let mut reel = Reel::create(&dir, Options::default()).expect("the reel folder");
    let mut gate = common::kit_headless();
    let (window, page) = open(&mut gate, false);
    let film = Timeline::new(30)
        .frames("the bars grow in", 36, Track::Rest)
        .frames("new data: the tiles glide", 12, Track::Rest)
        .frames("changed again mid-flight", 24, Track::Rest)
        .frames("the crosshair reads the long series", 45, Track::Rest)
        .frames("Command and the wheel zoom in", 24, Track::Rest)
        .frames("the bars grow in again", 36, Track::Rest)
        .frames("at rest", 15, Track::Rest);
    reel.record_view(&mut gate, window, &film, |gate, step| {
        let dt = Duration::from_secs_f32(step.dt);
        match (step.segment, step.local) {
            ("new data: the tiles glide", 0) => change(gate, &page, |p| p.set_tiles(tiles(1))),
            ("changed again mid-flight", 0) => change(gate, &page, |p| p.set_tiles(tiles(2))),
            ("the crosshair reads the long series", k) => {
                let x = PLOT.0 - 200.0 + 400.0 * k as f32 / 44.0;
                hover(gate, window, x, PLOT.1);
            }
            ("Command and the wheel zoom in", k) if k % 4 == 0 => wheel(gate, window, 1.0, true),
            ("the bars grow in again", 0) => change(gate, &page, Foundations::replay),
            _ => {}
        }
        tick(gate, window, &page, dt);
        Flow::Go
    })
    .expect("films the page");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("foundations reel: {frames} frames in {}", dir.display());
}

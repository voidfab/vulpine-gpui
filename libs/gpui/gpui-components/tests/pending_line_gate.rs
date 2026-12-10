//! A card's loading line drawn headless on Metal (`vulpine_gpui_components::pending_line` under `Card::loading`).
//!
//! - **A young wait shimmers, a stalled one is today's line.** Two moments of the shimmer differ; past the stall the
//!   card is pixel for pixel the card before the change (its body the plain muted state line), and so is the card a
//!   gate draws.
//! - **No frame loop.** A pinned clock schedules no timer; a live clock schedules one step timer for a draw, and a
//!   still line (Reduce Motion, a host's `hold_still`, a gate) none.
//! - `reading_stills`, `reading_reel` and `reading_cost` (ignored, run by name): the "today | new" still, the reel's
//!   frames (30 fps, 1x) for the capture kit's film, and what a draw of a shimmering card costs beside a still one.
//!   Nothing is blessed.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;
use std::time::Instant;

use vulpine_gpui_components::card::{state_line, Card, READING};
use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::pending_line::steps_asked;
use vulpine_gpui_components::presence::{hold_clock, hold_still, land_at_once};
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{
    save_png, side_by_side, Flow, LabelStyle, Options, Reel, Scale, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};

/// The fades' clock and the still switches are process-wide: one test at a time.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const GROUND: u32 = 0x000b_0d12;
const SIZE: (f32, f32) = (420., 132.);
const SHEET: [u8; 4] = [40, 44, 52, 255];

/// A page with one card waiting for its first answer. `before`: the card as it was drawn before the change (the plain
/// muted state line as its body), which is what the new card must rest as.
struct Stage {
    before: bool,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .p(px(16.))
            .child(if self.before {
                Card::new("agents", "Agents", "Agents").child(state_line(READING))
            } else {
                Card::new("agents", "Agents", "Agents").loading()
            })
    }
}

fn open(gate: &mut Headless) -> (AnyWindowHandle, Entity<Stage>) {
    open_as(gate, false)
}

fn open_as(gate: &mut Headless, before: bool) -> (AnyWindowHandle, Entity<Stage>) {
    let mut stage = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · reading", SIZE.0, SIZE.1, |window, cx| {
            let v = cx.new(|_| Stage { before });
            stage = Some(v.clone());
            cx.new(|cx| Root::new(v, window, cx))
        })
        .expect("the stage opens headless");
    (handle.into(), stage.expect("the stage"))
}

/// Draws the card again (as the step's notify would) with the clock pinned at `secs`.
fn at(gate: &mut Headless, window: AnyWindowHandle, stage: &Entity<Stage>, secs: f64) {
    hold_clock(Some(secs));
    redraw(gate, window, stage);
}

fn redraw(gate: &mut Headless, window: AnyWindowHandle, stage: &Entity<Stage>) {
    gate.app()
        .update(|cx| stage.update(cx, |_, cx| cx.notify()));
    gate.draw(window).expect("draws");
}

/// A fresh gate whose motion runs (Headless lands it at once by default).
fn moving() -> Headless {
    let gate = support::headless();
    land_at_once(false);
    hold_still(false);
    gate
}

/// The card before the change: its loading body the plain muted line.
fn today() -> image::RgbaImage {
    hold_clock(Some(10.0));
    let mut gate = support::headless();
    let (window, stage) = open_as(&mut gate, true);
    redraw(&mut gate, window, &stage);
    gate.capture(window).expect("captures")
}

#[test]
fn a_young_wait_shimmers_and_a_stalled_one_is_todays_line() {
    let _serial = serial();
    let today = today();
    // a gate (Headless lands motion at once) draws the loading card as the card before the change: no blessed still
    // moves
    let gated = {
        let mut gate = support::headless();
        let (window, stage) = open(&mut gate);
        redraw(&mut gate, window, &stage);
        gate.capture(window).expect("captures")
    };
    assert_eq!(gated.as_raw(), today.as_raw(), "a gate draws today's card");
    let mut gate = moving();
    hold_clock(Some(10.0));
    let (window, stage) = open(&mut gate);
    let before = steps_asked();
    // the band is on the word a third of the way through its 1.6 s pass, and further along 0.2 s later
    at(&mut gate, window, &stage, 10.6);
    let a = gate.capture(window).expect("captures");
    at(&mut gate, window, &stage, 10.8);
    let b = gate.capture(window).expect("captures");
    assert_ne!(a.as_raw(), today.as_raw(), "a young wait is lit");
    assert_ne!(a.as_raw(), b.as_raw(), "the band moves");
    // 8 s after its first draw the wait has stalled: the dim line, as before
    at(&mut gate, window, &stage, 18.1);
    let stalled = gate.capture(window).expect("captures");
    assert_eq!(
        stalled.as_raw(),
        today.as_raw(),
        "a stalled wait rests as today's line"
    );
    assert_eq!(
        steps_asked() - before,
        0,
        "a pinned clock schedules no timer"
    );
    hold_clock(None);
    land_at_once(true);
}

#[test]
fn a_live_wait_schedules_one_step_timer_and_a_still_one_none() {
    let _serial = serial();
    hold_clock(None);
    let mut gate = moving();
    // the window's first draw is its opening
    let before = steps_asked();
    let (window, stage) = open(&mut gate);
    gate.draw(window).expect("draws");
    assert!(
        steps_asked() - before >= 1,
        "a moving draw schedules its step"
    );
    // a host's own reduced motion holds it still (the kit's one switch, the fades' `presence::hold_still`)
    hold_still(true);
    let before = steps_asked();
    for _ in 0..3 {
        redraw(&mut gate, window, &stage);
    }
    assert_eq!(steps_asked() - before, 0, "held still by the host");
    hold_still(false);
    // Reduce Motion
    gate.app().update(|cx| cx.set_reduce_motion(true));
    let before = steps_asked();
    for _ in 0..3 {
        redraw(&mut gate, window, &stage);
    }
    assert_eq!(steps_asked() - before, 0, "Reduce Motion");
    let reduced = gate.capture(window).expect("captures");
    gate.app().update(|cx| cx.set_reduce_motion(false));
    land_at_once(true);
    assert_eq!(
        reduced.as_raw(),
        today().as_raw(),
        "Reduce Motion draws today's line"
    );
}

// ------------------------------------------------------------------------------------------------ stills, reel, cost

#[test]
#[ignore = "writes the stills; run by name"]
fn reading_stills() {
    let _serial = serial();
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "reading");
    let today = today();
    let mut gate = moving();
    hold_clock(Some(10.0));
    let (window, stage) = open(&mut gate);
    for (name, secs) in [
        ("reading-600ms", 10.6),
        ("reading-900ms", 10.9),
        ("reading-stalled", 18.1),
    ] {
        at(&mut gate, window, &stage, secs);
        let new = gate.capture(window).expect("captures");
        save_png(&dir, &format!("{name}-new.png"), &new).expect("writes");
        let pair = side_by_side(
            &[("today", &today), ("new", &new)],
            12,
            SHEET,
            LabelStyle::default(),
        );
        save_png(&dir, &format!("{name}.png"), &pair).expect("writes");
    }
    save_png(&dir, "reading-today.png", &today).expect("writes");
    hold_clock(None);
    land_at_once(true);
}

/// One reel: `still` films today's card (the dim line), else the shimmer through its stall.
fn film(name: &str, still: bool) {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name);
    let options = Options {
        scale: Scale::X1,
        canvas: None,
        labels: false,
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    hold_clock(Some(200.0));
    let mut gate = moving();
    let (window, stage) = open_as(&mut gate, still);
    // four passes of the band, then the last second before the stall and the rest after it
    let timeline = Timeline::new(30)
        .frames("reading", 192, Track::Rest)
        .frames("stalls", 60, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let secs = if step.segment == "stalls" {
            207.0 + step.local as f64 / 30.0
        } else {
            200.0 + step.clock
        };
        hold_clock(Some(secs));
        gate.app()
            .update(|cx| stage.update(cx, |_, cx| cx.notify()));
        Flow::Go
    })
    .expect("films");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    hold_clock(None);
    land_at_once(true);
    eprintln!("{name}: {frames} frames in {}", dir.display());
}

#[test]
#[ignore = "writes the two reels' frames (30 fps, 1x) for a today | new film; run by name"]
fn reading_reel() {
    let _serial = serial();
    film("reading-reel-today", true);
    film("reading-reel-new", false);
}

/// The time of `n` draws of the card (a notify, then the window's draw), in milliseconds, sorted.
fn draws(
    gate: &mut Headless,
    window: AnyWindowHandle,
    stage: &Entity<Stage>,
    n: usize,
) -> Vec<f64> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        hold_clock(Some(300.0 + i as f64 / 30.0 % 7.0));
        gate.app()
            .update(|cx| stage.update(cx, |_, cx| cx.notify()));
        let start = Instant::now();
        gate.draw(window).expect("draws");
        out.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    out.sort_by(f64::total_cmp);
    out
}

#[test]
#[ignore = "prints what a shimmering card's draw costs beside a still one; run by name"]
fn reading_cost() {
    let _serial = serial();
    const N: usize = 600;
    let row = |name: &str, still: bool| {
        let mut gate = moving();
        hold_clock(Some(300.0));
        let (window, stage) = open_as(&mut gate, still);
        draws(&mut gate, window, &stage, 60);
        let ms = draws(&mut gate, window, &stage, N);
        let mean = ms.iter().sum::<f64>() / N as f64;
        eprintln!(
            "reading_cost {name}: {N} draws, mean {mean:.3} ms, p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms",
            ms[N / 2],
            ms[N * 95 / 100],
            ms[N - 1]
        );
        mean
    };
    let still = row("still (today)", true);
    let shimmer = row("shimmer", false);
    eprintln!(
        "reading_cost delta: {:+.3} ms a draw, at most 30 draws a second for at most 8 s a wait",
        shimmer - still
    );
    hold_clock(None);
    land_at_once(true);
}

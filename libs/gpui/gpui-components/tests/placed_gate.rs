//! Placed: three of the kit's pieces in place, drawn headless on Metal.
//!
//! - **A fresh QR code draws in from its middle** (`qr::qr_arriving`, cellfx's radial reveal over a third of a
//!   second): its plate at once, its modules from the centre out, then pixel for pixel the code `qr::qr` draws, asking
//!   no frame. A gate, Reduce Motion and a host's `presence::hold_still` draw the whole code at once.
//! - **A sidebar entry fades to its hover ground and back** (`presence::HoverFade::ground` in `nav`): 150 ms each
//!   way, at rest the plain ground, under Reduce Motion the hover ground at once.
//! - **A glance line too long for its box fades into the ground** (`text_fx::FadeEnd`, as the Island's glance now
//!   draws it) where it ended in an ellipsis; a line that fits is drawn as before.
//! - `placed_stills`, `placed_reel` and `placed_cost` (ignored, run by name): the "today | new" stills, the reels'
//!   frames (30 fps, 1x) for the capture kit's films, and what a draw costs with each piece moving beside at rest.
//!   Nothing is blessed.
//!
//! The kit's motion clock is pinned (`presence::hold_clock`), so a still is the same frame every run.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use vulpine_gpui_components::elements::ItemState;
use vulpine_gpui_components::gpui::{
    div, point, px, rgb, AnyWindowHandle, App, AppContext, BoxShadow, Context, Entity, FontWeight,
    IntoElement, Modifiers, MouseMoveEvent, ParentElement, PlatformInput, Render, SharedString,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::nav::{Entry, Group, Nav, NavStyle};
use vulpine_gpui_components::presence::{frames_asked, hold_clock, hold_still, land_at_once};
use vulpine_gpui_components::qr::{self, Ecc, QrInk, ARRIVE_SECS};
use vulpine_gpui_components::text_fx::FadeEnd;
use vulpine_gpui_components::theme::{self, Theme};
use vulpine_gpui_gate::capture::{
    save_png, side_by_side, Flow, LabelStyle, Options, Reel, Scale, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};

/// The kit's clock and switches are process-wide: one test at a time.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const GROUND: u32 = 0x000b_0d12;
const SIZE: (f32, f32) = (560., 300.);
const SHEET: [u8; 4] = [40, 44, 52, 255];
/// The nav column's width; the hovered entry's centre (the second entry: the list's 8 pt pad, one 30 pt entry).
const NAV_W: f32 = 220.;
const ENTRY: (f32, f32) = (110., 8. + 30. + 15.);
/// The code's box: left, top, side (6 pt a module).
const CODE: (f32, f32, f32) = (250., 16., 174.);
/// The glance: left, top, width, height (the Island's glance box, white words on the shape's black).
const GLANCE: (f32, f32, f32, f32) = (250., 220., 240., 28.);
const NOTCH: u32 = 0x0000_0000;
const LONG: &str = "codex-2 is waiting for an answer about the migration plan";
const SHORT: &str = "codex-2 waits";

/// What the stage draws: the code `today` (`qr::qr`) or arriving at `arrived`; the glance line `today` (an ellipsis) or
/// new (the fade), long or short.
struct Stage {
    code_today: bool,
    arrived: Option<f64>,
    glance_today: bool,
    glance_line: &'static str,
}

fn entry(key: &str, label: &str, state: ItemState) -> Entry {
    Entry::new(
        key.to_string(),
        label.to_string(),
        format!("{label}'s page"),
        state,
    )
}

/// The glance as the Island drew it before this change (`today`) or draws it now: a dot, a count, the line.
fn glance(today: bool, line: &'static str) -> impl IntoElement {
    let words = SharedString::from(line);
    let line_el = if today {
        div()
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .child(words)
            .into_any_element()
    } else {
        div()
            .flex_1()
            .min_w_0()
            .child(
                FadeEnd::new(24.0)
                    .line("glance-line", words, rgb(NOTCH))
                    .size(px(12.0)),
            )
            .into_any_element()
    };
    div()
        .absolute()
        .left(px(GLANCE.0))
        .top(px(GLANCE.1))
        .w(px(GLANCE.2))
        .h(px(GLANCE.3))
        .px(px(12.))
        .rounded(px(14.))
        .bg(rgb(NOTCH))
        .flex()
        .items_center()
        .gap(px(7.0))
        .text_size(px(12.0))
        .text_color(rgb(0x00ff_ffff))
        .whitespace_nowrap()
        .child(
            div()
                .flex_none()
                .size(px(8.0))
                .rounded(px(4.0))
                .bg(rgb(0x00ff_9f43))
                .shadow(vec![BoxShadow::new(
                    px(0.0),
                    px(0.0),
                    rgb(0x00ff_9f43).into(),
                )
                .blur_radius(px(8.0))]),
        )
        .child(div().flex_none().font_weight(FontWeight::BOLD).child("2"))
        .child(line_el)
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let nav = Nav::new(vec![Group::new(
            None,
            vec![
                entry("home", "Home", ItemState::Current),
                entry("agents", "Agents", ItemState::Open),
                entry("voice", "Voice", ItemState::Open),
            ],
        )])
        .expect("a good model");
        let grid = qr::encode_text(
            "vulpine-reach:1:made-up-invitation-for-the-gate",
            Ecc::Medium,
        )
        .expect("fits");
        let ink = QrInk::of(&Theme::fox());
        let code = if self.code_today {
            qr::qr("code", "Invitation as a QR code", grid, ink)
        } else {
            qr::qr_arriving("code", "Invitation as a QR code", grid, ink, self.arrived)
        };
        div()
            .size_full()
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .text_size(px(13.))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .w(px(NAV_W))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(nav.list(
                        "nav",
                        "Pages",
                        NavStyle::default(),
                        Rc::new(|_: &SharedString, _: &mut Window, _: &mut App| {}),
                    )),
            )
            .child(
                div()
                    .absolute()
                    .left(px(CODE.0))
                    .top(px(CODE.1))
                    .size(px(CODE.2))
                    .child(code.size_full()),
            )
            .child(glance(self.glance_today, self.glance_line))
    }
}

fn open_with(gate: &mut Headless, stage: Stage) -> (AnyWindowHandle, Entity<Stage>) {
    let mut out = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · placed", SIZE.0, SIZE.1, |window, cx| {
            let v = cx.new(|_| stage);
            out = Some(v.clone());
            cx.new(|cx| Root::new(v, window, cx))
        })
        .expect("the stage opens headless");
    (handle.into(), out.expect("the stage"))
}

fn stage(code_today: bool, arrived: Option<f64>) -> Stage {
    Stage {
        code_today,
        arrived,
        glance_today: true,
        glance_line: SHORT,
    }
}

/// Draws again (as a notify or an asked frame would) with the clock pinned at `secs`; the frames that draw asked for.
fn at(gate: &mut Headless, window: AnyWindowHandle, view: &Entity<Stage>, secs: f64) -> usize {
    hold_clock(Some(secs));
    let before = frames_asked();
    gate.app().update(|cx| view.update(cx, |_, cx| cx.notify()));
    gate.draw(window).expect("draws");
    frames_asked() - before
}

/// A fresh gate whose motion runs (Headless lands it at once by default).
fn moving() -> Headless {
    let gate = support::headless();
    land_at_once(false);
    hold_still(false);
    gate
}

fn done() {
    hold_clock(None);
    land_at_once(true);
    hold_still(false);
}

/// The code as `qr::qr` draws it, at rest.
fn todays_code() -> image::RgbaImage {
    let mut gate = support::headless();
    let (window, view) = open_with(&mut gate, stage(true, None));
    at(&mut gate, window, &view, 10.0);
    gate.capture(window).expect("captures")
}

fn mouse(gate: &mut Headless, window: AnyWindowHandle, x: f32, y: f32) {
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
}

/// The hovered entry's ground near its right end (past its label), summed over the channels.
fn entry_ground(gate: &mut Headless, window: AnyWindowHandle) -> u32 {
    let image = gate.capture(window).expect("captures");
    let scale = image.width() as f32 / SIZE.0;
    let p = image.get_pixel((180. * scale) as u32, ((ENTRY.1 - 9.) * scale) as u32);
    u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])
}

fn sum(c: u32) -> u32 {
    ((c >> 16) & 0xff) + ((c >> 8) & 0xff) + (c & 0xff)
}

#[test]
fn a_fresh_code_draws_in_from_its_middle_then_rests_as_todays_code() {
    let _serial = serial();
    let today = todays_code();
    // a gate (Headless lands motion at once) draws an arriving code whole: no blessed still moves
    {
        let mut gate = support::headless();
        let (window, view) = open_with(&mut gate, stage(false, Some(10.0)));
        at(&mut gate, window, &view, 10.1);
        let gated = gate.capture(window).expect("captures");
        assert_eq!(gated.as_raw(), today.as_raw(), "a gate draws today's code");
    }
    let mut gate = moving();
    let (window, view) = open_with(&mut gate, stage(false, Some(10.0)));
    assert!(
        at(&mut gate, window, &view, 10.0) >= 1,
        "its start asks the next frame"
    );
    let start = gate.capture(window).expect("captures");
    assert!(
        at(&mut gate, window, &view, 10.0 + ARRIVE_SECS / 2.0) >= 1,
        "mid-way asks the next frame"
    );
    let mid = gate.capture(window).expect("captures");
    assert_ne!(
        start.as_raw(),
        today.as_raw(),
        "at its start only the plate"
    );
    assert_ne!(mid.as_raw(), start.as_raw(), "the code draws in");
    assert_ne!(mid.as_raw(), today.as_raw(), "mid-way it is not whole yet");
    // settled: pixel for pixel today's code, and every draw after asks nothing
    let mut asked = 0;
    for secs in [10.0 + ARRIVE_SECS, 10.5, 11.0] {
        asked += at(&mut gate, window, &view, secs);
    }
    let rest = gate.capture(window).expect("captures");
    assert_eq!(rest.as_raw(), today.as_raw(), "settled, it is today's code");
    assert_eq!(asked, 0, "at rest the code asks no frame");
    // Reduce Motion and a host's own setting draw it whole at once
    let (window, view) = open_with(&mut gate, stage(false, Some(20.0)));
    gate.app().update(|cx| cx.set_reduce_motion(true));
    assert_eq!(
        at(&mut gate, window, &view, 20.1),
        0,
        "Reduce Motion asks nothing"
    );
    assert_eq!(
        gate.capture(window).expect("captures").as_raw(),
        today.as_raw(),
        "Reduce Motion"
    );
    gate.app().update(|cx| cx.set_reduce_motion(false));
    hold_still(true);
    assert_eq!(
        at(&mut gate, window, &view, 20.1),
        0,
        "held still asks nothing"
    );
    assert_eq!(
        gate.capture(window).expect("captures").as_raw(),
        today.as_raw(),
        "held still"
    );
    done();
}

#[test]
fn a_sidebar_entry_fades_to_its_hover_ground_and_back() {
    let _serial = serial();
    let mut gate = moving();
    let (window, view) = open_with(&mut gate, stage(true, None));
    at(&mut gate, window, &view, 10.0);
    let rest_image = gate.capture(window).expect("captures");
    let rest = entry_ground(&mut gate, window);
    assert_eq!(rest, sum(theme::SLATE_950), "at rest the plain ground");
    mouse(&mut gate, window, ENTRY.0, ENTRY.1);
    at(&mut gate, window, &view, 10.0);
    at(&mut gate, window, &view, 10.075);
    let mid = entry_ground(&mut gate, window);
    at(&mut gate, window, &view, 10.3);
    let full = entry_ground(&mut gate, window);
    assert_eq!(
        full,
        sum(theme::SLATE_850),
        "whole: the hover ground the instant hover drew"
    );
    assert!(
        rest < mid && mid < full,
        "mid-way between: {rest} < {mid} < {full}"
    );
    // out again: mid-way back, then the rest pixel for pixel, asking nothing (the clock is pinned at the moment the
    // pointer leaves: the move's notify may draw at once)
    hold_clock(Some(20.0));
    mouse(&mut gate, window, -50., -50.);
    at(&mut gate, window, &view, 20.0);
    at(&mut gate, window, &view, 20.075);
    let back = entry_ground(&mut gate, window);
    assert!(rest < back && back < full, "fading out: {back}");
    at(&mut gate, window, &view, 20.3);
    let asked: usize = [20.4, 20.5]
        .iter()
        .map(|s| at(&mut gate, window, &view, *s))
        .sum();
    assert_eq!(asked, 0, "at rest the entry asks no frame");
    assert_eq!(
        gate.capture(window).expect("captures").as_raw(),
        rest_image.as_raw(),
        "back at rest"
    );
    // Reduce Motion: the hover ground at once
    gate.app().update(|cx| cx.set_reduce_motion(true));
    mouse(&mut gate, window, ENTRY.0, ENTRY.1);
    at(&mut gate, window, &view, 30.0);
    assert_eq!(
        entry_ground(&mut gate, window),
        full,
        "Reduce Motion lands it at once"
    );
    gate.app().update(|cx| cx.set_reduce_motion(false));
    done();
}

/// The glance drawn `today` or new over `line`, at rest.
fn glance_capture(today: bool, line: &'static str) -> image::RgbaImage {
    let mut gate = support::headless();
    let (window, view) = open_with(
        &mut gate,
        Stage {
            code_today: true,
            arrived: None,
            glance_today: today,
            glance_line: line,
        },
    );
    at(&mut gate, window, &view, 10.0);
    at(&mut gate, window, &view, 10.0);
    gate.capture(window).expect("captures")
}

#[test]
fn a_long_glance_line_fades_into_the_shape_and_a_short_one_is_unchanged() {
    let _serial = serial();
    assert_eq!(
        glance_capture(true, SHORT).as_raw(),
        glance_capture(false, SHORT).as_raw(),
        "a line that fits is drawn as before"
    );
    let (today, new) = (glance_capture(true, LONG), glance_capture(false, LONG));
    assert_ne!(
        today.as_raw(),
        new.as_raw(),
        "a long line ends in a fade, not three dots"
    );
    // the line's last points before the box's padding are the shape's black: the words fade into it
    let scale = new.width() as f32 / SIZE.0;
    let x = ((GLANCE.0 + GLANCE.2 - 12. - 1.) * scale) as u32;
    for dy in [-3., 0., 3.] {
        let p = new.get_pixel(x, ((GLANCE.1 + GLANCE.3 / 2. + dy) * scale) as u32);
        assert!(
            p[0] < 8 && p[1] < 8 && p[2] < 8,
            "the fade's end is the ground: {p:?}"
        );
    }
    done();
}

// ------------------------------------------------------------------------------------------------ stills, reel, cost

#[test]
#[ignore = "writes the stills; run by name"]
fn placed_stills() {
    let _serial = serial();
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "placed");
    let pair = |name: &str, today: &image::RgbaImage, new: &image::RgbaImage| {
        let sheet = side_by_side(
            &[("today", today), ("new", new)],
            12,
            SHEET,
            LabelStyle::default(),
        );
        save_png(&dir, &format!("{name}.png"), &sheet).expect("writes");
    };
    // the code: today it pops in whole; new, a third of the way and two thirds of the way in
    let today = todays_code();
    let mut gate = moving();
    let (window, view) = open_with(&mut gate, stage(false, Some(10.0)));
    for (name, t) in [
        ("qr-arrive-33pc", 0.33),
        ("qr-arrive-66pc", 0.66),
        ("qr-arrive-rest", 2.0),
    ] {
        at(&mut gate, window, &view, 10.0 + ARRIVE_SECS * t);
        let new = gate.capture(window).expect("captures");
        pair(name, &today, &new);
    }
    // the sidebar entry: today it jumps to its hover ground; new, 75 ms into the fade
    let (window, view) = open_with(&mut gate, stage(true, None));
    at(&mut gate, window, &view, 40.0);
    mouse(&mut gate, window, ENTRY.0, ENTRY.1);
    at(&mut gate, window, &view, 40.0);
    at(&mut gate, window, &view, 40.5);
    let hovered = gate.capture(window).expect("captures");
    hold_clock(Some(41.0));
    mouse(&mut gate, window, -50., -50.);
    at(&mut gate, window, &view, 41.0);
    at(&mut gate, window, &view, 41.5);
    hold_clock(Some(42.0));
    mouse(&mut gate, window, ENTRY.0, ENTRY.1);
    at(&mut gate, window, &view, 42.0);
    at(&mut gate, window, &view, 42.075);
    let mid = gate.capture(window).expect("captures");
    pair("nav-hover-75ms", &hovered, &mid);
    // the glance: today's ellipsis, the new fade
    pair(
        "glance-long",
        &glance_capture(true, LONG),
        &glance_capture(false, LONG),
    );
    pair(
        "glance-short",
        &glance_capture(true, SHORT),
        &glance_capture(false, SHORT),
    );
    done();
}

/// One reel at 30 fps: the code arriving (and resting), then the entry hovered and left.
fn film(name: &str, today: bool) {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name);
    let options = Options {
        scale: Scale::X1,
        canvas: None,
        labels: false,
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    let mut gate = if today { support::headless() } else { moving() };
    hold_clock(Some(100.0));
    let (window, view) = open_with(&mut gate, stage(today, Some(100.0)));
    let timeline = Timeline::new(30)
        .frames("arrive", 24, Track::Rest)
        .frames("hover", 15, Track::Rest)
        .frames("leave", 15, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let secs = match step.segment {
            "arrive" => 100.0 + step.local as f64 / 30.0,
            "hover" => 200.0 + step.local as f64 / 30.0,
            _ => 300.0 + step.local as f64 / 30.0,
        };
        hold_clock(Some(secs));
        if step.local == 0 && step.segment == "hover" {
            mouse(gate, window, ENTRY.0, ENTRY.1);
        }
        if step.local == 0 && step.segment == "leave" {
            mouse(gate, window, -50., -50.);
        }
        gate.app().update(|cx| view.update(cx, |_, cx| cx.notify()));
        Flow::Go
    })
    .expect("films");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    done();
    eprintln!("{name}: {frames} frames in {}", dir.display());
}

#[test]
#[ignore = "writes the two reels' frames (30 fps, 1x) for a today | new film; run by name"]
fn placed_reel() {
    let _serial = serial();
    film("placed-reel-today", true);
    film("placed-reel-new", false);
}

/// The time of `n` draws (a notify, then the window's draw), in milliseconds, sorted; `clock` pins each draw's moment.
fn draws(
    gate: &mut Headless,
    window: AnyWindowHandle,
    view: &Entity<Stage>,
    n: usize,
    clock: impl Fn(usize) -> f64,
) -> Vec<f64> {
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        hold_clock(Some(clock(i)));
        gate.app().update(|cx| view.update(cx, |_, cx| cx.notify()));
        let start = Instant::now();
        gate.draw(window).expect("draws");
        out.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    out.sort_by(f64::total_cmp);
    out
}

fn report(name: &str, ms: &[f64]) -> f64 {
    let n = ms.len();
    let mean = ms.iter().sum::<f64>() / n as f64;
    eprintln!(
        "placed_cost {name}: {n} draws, mean {mean:.3} ms, p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms",
        ms[n / 2],
        ms[n * 95 / 100],
        ms[n - 1]
    );
    mean
}

#[test]
#[ignore = "prints what a draw of the stage costs with each piece moving beside at rest; run by name"]
fn placed_cost() {
    let _serial = serial();
    const N: usize = 600;
    // the code: at rest (today's runs) beside arriving (one quad a dark module, the clock held inside the reveal)
    let row = |name: &str, s: Stage, clock: &dyn Fn(usize) -> f64, hover: bool| {
        let mut gate = moving();
        let (window, view) = open_with(&mut gate, s);
        draws(&mut gate, window, &view, 2, |_| 300.0);
        if hover {
            mouse(&mut gate, window, ENTRY.0, ENTRY.1);
        }
        draws(&mut gate, window, &view, 60, clock);
        let ms = draws(&mut gate, window, &view, N, clock);
        report(name, &ms)
    };
    let rest = row("code at rest", stage(false, Some(0.0)), &|_| 300.0, false);
    let arriving = row(
        "code arriving",
        stage(false, Some(300.0)),
        &|i| 300.0 + (i % 9) as f64 * ARRIVE_SECS / 10.0,
        false,
    );
    eprintln!(
        "placed_cost code delta: {:+.3} ms a draw, for the {ARRIVE_SECS} s of one arrival",
        arriving - rest
    );
    // the entry: at rest beside fading (the pointer over it, the clock held inside the 150 ms)
    let fading = row(
        "entry fading",
        stage(true, None),
        &|i| 300.0 + (i % 10) as f64 * 0.012,
        true,
    );
    let still = row("entry at rest", stage(true, None), &|_| 300.0, false);
    eprintln!(
        "placed_cost entry delta: {:+.3} ms a draw, for 150 ms a hover",
        fading - still
    );
    // the glance: today's ellipsis beside the fade, a long line, both at rest (the fade asks no frame)
    let glance = |today: bool| Stage {
        code_today: true,
        arrived: None,
        glance_today: today,
        glance_line: LONG,
    };
    let dots = row("glance ellipsis (today)", glance(true), &|_| 300.0, false);
    let fade = row("glance fade", glance(false), &|_| 300.0, false);
    eprintln!(
        "placed_cost glance delta: {:+.3} ms a draw (a draw only when the window draws)",
        fade - dots
    );
    done();
}

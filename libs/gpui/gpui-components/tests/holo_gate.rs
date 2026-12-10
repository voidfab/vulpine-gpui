//! A card washed in light when its state changes (vulpine_gpui_components::holo) drawn headless on Metal.
//!
//! - **Seen first, at rest.** A card drawn for the first time, and a card whose state has not changed, is the plain card
//!   pixel for pixel: no dot, no veil, no frame asked.
//! - **A change.** A changed state washes the card: dots and the veil over it mid-run, every one inside the card's
//!   rounded corners (the page beside it untouched), the rim alone near the end, and at the end of its run the plain card
//!   in its new state, pixel for pixel.
//! - **Frames.** A frame asks the next only while a wash is under way, never once it ends, never under a held clock.
//! - **Reduce Motion.** A change lands at once: no dot, no frame, the plain card in its new state.
//! - `holo_stills` and `holo_reel` (ignored, by name): the stills of a run and the frames of two films to
//!   set side by side: today (the card snaps to its new state) and new (the wash). Nothing here is blessed.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;
use std::time::Instant;

use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Rgba, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::holo::{self, wash};
use vulpine_gpui_components::presence::{hold_clock, land_at_once};
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{
    save_png, side_by_side, Flow, LabelStyle, Options, Reel, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_motion::holo::{MAX_DOTS, RUN_SECS};

const GROUND: u32 = 0x00f4_f4f2;
const CARD: u32 = 0x0014_1416;
const EDGE: u32 = 0x0026_2629;
const W: f32 = 560.0;
const H: f32 = 300.0;
/// The card's corner, in points.
const CORNER: f32 = 14.0;
/// The card's box in the window, in points: left, top, width, height (24 pt of page round it, 160 pt tall).
const BOX: (f32, f32, f32, f32) = (24.0, 24.0, W - 48.0, 160.0);
/// A dot is one quad, two triangles: the design ceiling for one card's wash in a frame.
const TRIANGLE_BUDGET: usize = 8_192;
const TRIANGLES_PER_DOT: usize = 2;

/// The process-wide things these tests read or set (the painted-dot and seen-change counts, the held clock,
/// land-at-once) are shared by every test in this binary: each test holds this lock so none sees another's card.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The two states the sample card flips between: a title, a line and the line's dot colour.
const STATES: [(&str, &str, u32); 2] = [
    ("Release 2.5.0", "Ready to go out", 0x00fc_d34d),
    ("Release 2.5.0", "Out and answering", 0x006e_e7b7),
];

/// The bloom's palette (rose, amber, green, sky, indigo) and the new state's rim ink.
fn palette() -> Vec<Rgba> {
    [
        0x00fd_a4af,
        0x00fc_d34d,
        0x006e_e7b7,
        0x007d_d3fc,
        0x00a5_b4fc,
    ]
    .into_iter()
    .map(rgb)
    .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    /// Today: the card snaps to its new state.
    Plain,
    /// New: the wash.
    Holo,
}

struct Host {
    state: usize,
    mode: Mode,
}

fn card(state: usize) -> vulpine_gpui_components::gpui::Div {
    let (title, line, dot) = STATES[state % STATES.len()];
    div()
        .w(px(BOX.2))
        .h(px(BOX.3))
        .p(px(20.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .rounded(px(CORNER))
        .border_1()
        .border_color(rgb(EDGE))
        .bg(rgb(CARD))
        .child(
            div()
                .text_size(px(13.0))
                .text_color(rgb(0x0080_8084))
                .child(title),
        )
        .child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .child(div().size(px(10.0)).rounded(px(5.0)).bg(rgb(dot)))
                .child(
                    div()
                        .text_size(px(22.0))
                        .text_color(rgb(0x00f2_f2f0))
                        .child(line),
                ),
        )
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let inner = match self.mode {
            Mode::Plain => card(self.state).into_any_element(),
            Mode::Holo => wash("card", self.state as u64, palette(), card(self.state))
                .rim(rgb(STATES[self.state % STATES.len()].2))
                .veil(rgb(CARD))
                .corner(CORNER)
                .into_any_element(),
        };
        div()
            .size_full()
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .p(px(BOX.0))
            .child(inner)
    }
}

fn open(gate: &mut Headless, state: usize, mode: Mode) -> (AnyWindowHandle, Entity<Host>) {
    let mut host = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · holo", W, H, |window, cx| {
            let v = cx.new(|_| Host { state, mode });
            host = Some(v.clone());
            cx.new(|cx| Root::new(v, window, cx))
        })
        .expect("opens headless");
    (handle.into(), host.expect("the host"))
}

/// The card's state set to `state` with the clock at `at` (`None`: the real clock). The update draws the window
/// itself, so the change is seen at that moment: hold the clock first.
fn set(gate: &mut Headless, host: &Entity<Host>, state: usize, at: Option<f64>) {
    hold_clock(at);
    gate.app().update(|cx| {
        host.update(cx, |h, cx| {
            h.state = state;
            cx.notify();
        })
    });
}

/// Draws `window` with the clock held at `secs` (each draw a fresh frame: the host is notified first).
fn draw_at(gate: &mut Headless, window: AnyWindowHandle, host: &Entity<Host>, secs: f64) {
    hold_clock(Some(secs));
    gate.app().update(|cx| host.update(cx, |_, cx| cx.notify()));
    gate.draw(window).expect("draws");
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

/// The plain card in `state`, captured.
fn plain(gate: &mut Headless, state: usize) -> image::RgbaImage {
    let (window, _) = open(gate, state, Mode::Plain);
    gate.draw(window).expect("draws");
    gate.capture(window).expect("a still")
}

/// How many pixels differ between two stills inside (or outside) the box `r` (points; the scale is 2).
fn differ(
    a: &image::RgbaImage,
    b: &image::RgbaImage,
    r: (f32, f32, f32, f32),
    inside: bool,
) -> usize {
    assert_eq!(a.dimensions(), b.dimensions());
    let (x0, y0, x1, y1) = (r.0 * 2.0, r.1 * 2.0, (r.0 + r.2) * 2.0, (r.1 + r.3) * 2.0);
    a.enumerate_pixels()
        .filter(|(px, py, p)| {
            let (x, y) = (*px as f32, *py as f32);
            let within = x >= x0 && x < x1 && y >= y0 && y < y1;
            within == inside && **p != *b.get_pixel(*px, *py)
        })
        .count()
}

/// How many of the 5 pt cells (the dots' pitch) in the box `r` hold a pixel that differs between `a` and `b`, of
/// how many cells.
fn cells_lit(
    a: &image::RgbaImage,
    b: &image::RgbaImage,
    r: (f32, f32, f32, f32),
) -> (usize, usize) {
    const CELL: u32 = 10;
    let (x0, y0) = ((r.0 * 2.0) as u32, (r.1 * 2.0) as u32);
    let (cols, rows) = ((r.2 * 2.0) as u32 / CELL, (r.3 * 2.0) as u32 / CELL);
    let mut lit = 0;
    for row in 0..rows {
        for col in 0..cols {
            let any = (0..CELL).any(|dy| {
                (0..CELL).any(|dx| {
                    let (x, y) = (x0 + col * CELL + dx, y0 + row * CELL + dy);
                    a.get_pixel(x, y) != b.get_pixel(x, y)
                })
            });
            lit += usize::from(any);
        }
    }
    (lit, (cols * rows) as usize)
}

/// The card's middle: `m` points in from each side.
fn middle(m: f32) -> (f32, f32, f32, f32) {
    (BOX.0 + m, BOX.1 + m, BOX.2 - 2.0 * m, BOX.3 - 2.0 * m)
}

#[test]
fn a_card_seen_first_or_at_rest_is_the_plain_card() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    hold_clock(None);
    let (before_dots, before_seen) = (holo::dots_painted(), holo::changes_seen());
    let (window, _host) = open(&mut gate, 0, Mode::Holo);
    for draw in 0..3 {
        gate.draw(window).expect("draws");
        assert_eq!(frames_asked(&mut gate, window), 0, "at rest, draw {draw}");
    }
    let washed = gate.capture(window).expect("a still");
    assert_eq!(
        holo::dots_painted(),
        before_dots,
        "no dot on a card seen first"
    );
    assert_eq!(
        holo::changes_seen(),
        before_seen,
        "the first state is not a change"
    );
    let bare = plain(&mut gate, 0);
    assert!(
        washed == bare,
        "a card at rest under a wash is the plain card"
    );
}

#[test]
fn a_change_washes_the_card_inside_its_corners_then_leaves_the_plain_card() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let start = 50.0;
    // The plain new card first, so no other window is drawn while the wash runs.
    let new = plain(&mut gate, 1);
    let (window, host) = open(&mut gate, 0, Mode::Holo);
    draw_at(&mut gate, window, &host, start - 1.0);
    let seen = holo::changes_seen();
    set(&mut gate, &host, 1, Some(start));
    draw_at(&mut gate, window, &host, start);
    assert_eq!(holo::changes_seen(), seen + 1, "the change is seen once");
    let at = |gate: &mut Headless, share: f64| {
        let (before, _) = (holo::dots_painted(), ());
        draw_at(gate, window, &host, start + share * RUN_SECS);
        let dots = holo::dots_painted() - before;
        eprintln!("holo: {share} of the run paints {dots} dots");
        (gate.capture(window).expect("a still"), dots)
    };
    let everything = (0.0, 0.0, W, H);
    // The peak: dots over most of the card and its content veiled; nothing outside the card's box moves.
    let (peak, dots) = at(&mut gate, 0.34);
    assert!(
        dots > 400 && dots <= MAX_DOTS,
        "the peak paints {dots} dots"
    );
    assert!(
        dots * TRIANGLES_PER_DOT <= TRIANGLE_BUDGET,
        "{} triangles",
        dots * TRIANGLES_PER_DOT
    );
    assert_eq!(
        differ(&peak, &new, BOX, false),
        0,
        "the page beside the card is untouched"
    );
    // Covered: nearly every dot cell of the card's middle holds a dot (a few stay dark on purpose: the ragged halftone).
    let (lit, cells) = cells_lit(&peak, &new, middle(30.0));
    assert!(
        lit * 100 >= cells * 85,
        "the bloom covers the card's middle: {lit} of {cells} cells"
    );
    // Inside the corners: the corner squares' outer pixels (outside the curve) are the page's.
    let corner = (BOX.0, BOX.1, 3.0, 3.0);
    assert_eq!(
        differ(&peak, &new, corner, true),
        0,
        "nothing past the top-left corner's curve"
    );
    // Late: the rim alone; the card's middle is the new card.
    let (late, rim_dots) = at(&mut gate, 0.85);
    assert!(rim_dots > 40, "the rim paints {rim_dots} dots");
    assert_eq!(
        differ(&late, &new, middle(14.0), true),
        0,
        "late, the middle is the new card"
    );
    assert!(differ(&late, &new, BOX, true) > 0, "late, the rim is lit");
    // The end: the plain card in its new state.
    let (ended, last) = at(&mut gate, 1.0);
    assert_eq!(last, 0, "no dot at the end");
    assert_eq!(
        differ(&ended, &new, everything, true),
        0,
        "the end is the plain new card"
    );
    hold_clock(None);
}

#[test]
fn frames_only_while_a_wash_is_under_way() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    hold_clock(None);
    let (window, host) = open(&mut gate, 0, Mode::Holo);
    gate.draw(window).expect("draws");
    assert_eq!(frames_asked(&mut gate, window), 0, "seen first");
    set(&mut gate, &host, 1, None);
    gate.draw(window).expect("draws");
    assert!(
        frames_asked(&mut gate, window) > 0,
        "a wash under way asks its next frame"
    );
    // A capture holds the clock and steps it itself: no frame asked mid-run.
    draw_at(&mut gate, window, &host, 1.0e9);
    let _ = frames_asked(&mut gate, window);
    hold_clock(None);
    for draw in 0..3 {
        gate.draw(window).expect("draws");
        assert_eq!(
            frames_asked(&mut gate, window),
            0,
            "a wash that is over asks none, draw {draw}"
        );
    }
    // Mid-run under a held clock: dots, no frame.
    let painted = holo::dots_painted();
    set(&mut gate, &host, 0, Some(10.0));
    draw_at(&mut gate, window, &host, 10.0);
    let _ = frames_asked(&mut gate, window);
    draw_at(&mut gate, window, &host, 10.0 + 0.3 * RUN_SECS);
    assert_eq!(
        frames_asked(&mut gate, window),
        0,
        "a held clock asks no frame"
    );
    assert!(
        holo::dots_painted() > painted,
        "a held clock still paints the wash"
    );
    hold_clock(None);
    // Cost: nine frames of a run, each a new moment.
    let mut times = Vec::new();
    for step in 0..9 {
        let started = Instant::now();
        draw_at(
            &mut gate,
            window,
            &host,
            10.0 + (0.2 + 0.02 * step as f64) * RUN_SECS,
        );
        times.push(started.elapsed().as_micros());
    }
    hold_clock(None);
    times.sort_unstable();
    eprintln!(
        "holo: one card's wash drawn in {} us (median of 9)",
        times[4]
    );
}

#[test]
fn under_reduce_motion_a_change_lands_at_once() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(true);
    hold_clock(None);
    let (window, host) = open(&mut gate, 0, Mode::Holo);
    gate.draw(window).expect("draws");
    let (dots, seen) = (holo::dots_painted(), holo::changes_seen());
    set(&mut gate, &host, 1, None);
    gate.draw(window).expect("draws");
    let asked = frames_asked(&mut gate, window);
    let still = gate.capture(window).expect("a still");
    assert_eq!(holo::changes_seen(), seen + 1, "the change is still seen");
    assert_eq!(holo::dots_painted(), dots, "no dot under Reduce Motion");
    assert_eq!(asked, 0, "no frame under Reduce Motion");
    let new = plain(&mut gate, 1);
    assert!(still == new, "the plain card in its new state at once");
    land_at_once(false);
}

#[test]
#[ignore = "writes the stills of a wash; run by name"]
fn holo_stills() {
    let _serial = serial();
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "holo");
    let mut gate = support::headless();
    land_at_once(false);
    let (window, host) = open(&mut gate, 0, Mode::Holo);
    draw_at(&mut gate, window, &host, 9.0);
    set(&mut gate, &host, 1, Some(10.0));
    draw_at(&mut gate, window, &host, 10.0);
    let mut stills = Vec::new();
    for share in [0.05, 0.12, 0.22, 0.34, 0.5, 0.65, 0.8, 0.92] {
        draw_at(&mut gate, window, &host, 10.0 + share * RUN_SECS);
        let still = gate.capture(window).expect("a still");
        save_png(
            &dir,
            &format!("holo-{:03}.png", (share * 100.0) as u32),
            &still,
        )
        .expect("saves");
        stills.push(still);
    }
    hold_clock(None);
    let today = plain(&mut gate, 1);
    let pair = side_by_side(
        &[("today", &today), ("new", &stills[3])],
        16,
        [255, 255, 255, 255],
        LabelStyle::default(),
    );
    save_png(&dir, "today-new.png", &pair).expect("saves");
    eprintln!(
        "holo_stills: {} stills in {}",
        stills.len() + 1,
        dir.display()
    );
}

/// The film's script: the card flips at 0.5 s and again at 2.5 s (a wash each), at rest between and after.
fn state_at(t: f32) -> usize {
    usize::from((0.5..2.5).contains(&t))
}

fn reel(name: &str, mode: Mode) {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name);
    let options = Options {
        labels: false,
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    let mut gate = support::headless();
    land_at_once(false);
    hold_clock(Some(0.0));
    let (window, host) = open(&mut gate, 0, mode);
    let timeline = Timeline::new(60).frames("film", 4 * 60 + 30, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        hold_clock(Some(f64::from(step.t)));
        let state = state_at(step.t);
        gate.app().update(|cx| {
            host.update(cx, |h, cx| {
                h.state = state;
                cx.notify();
            })
        });
        Flow::Go
    })
    .expect("films");
    hold_clock(None);
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("{name}: {frames} frames in {}", dir.display());
}

#[test]
#[ignore = "writes the wash's two reels' frames (60 fps, 2x) for a today | new film; run by name"]
fn holo_reel() {
    let _serial = serial();
    reel("holo-today", Mode::Plain);
    reel("holo-new", Mode::Holo);
}

//! A list row that leaves as dust (vulpine_gpui_components::dust) drawn headless on Metal.
//!
//! - **Gone is gone.** A row at the end of its run leaves the list pixel for pixel as if it had never been in it (its
//!   space closed, no grain left).
//! - **The front.** Part way through, the row is gone left of the front and untouched well right of it.
//! - **Frames and cost.** A list at rest, or a row at the end of its run, asks no frame; a row under way asks its next
//!   one, unless a capture holds the clock. A frame paints at most `MAX_GRAINS` quads a row (900 quads, 1,800 triangles).
//! - `dust_stills` and `dust_reel` (ignored, by name): the stills part way through and the frames of two films
//!   to set side by side: today (a row fades where it stood, then the list jumps) and new (dust, the space closing),
//!   three rows removed in turn, Restore counting them, then the empty list. Nothing here is blessed.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;
use std::time::Instant;

use vulpine_gpui_components::dust::{self, dissolve, restore_words};
use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Rgba, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{
    save_png, side_by_side, Flow, LabelStyle, Options, Reel, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_motion::dust::MAX_GRAINS;

const GROUND: u32 = 0x00f4_f4f2;
const CARD: u32 = 0x000e_0e0f;
const ROW: u32 = 0x0016_1617;
const W: f32 = 560.0;
const H: f32 = 330.0;
/// A fade's run (today: the Events log's leaving rows fade for 0.6 s).
const FADE_SECS: f32 = 0.6;

/// Three sample rows (a name and a detail line).
const ROWS: [(&str, &str); 3] = [
    ("First row", "Twelve items · ready"),
    ("Second row", "Three items · waiting"),
    ("Third row", "One item"),
];
/// The row's name ink (a grain's ink, 0x00e8_e8e6, is darker: no grain lands on it exactly).
const NAME_INK: u32 = 0x00f2_f2f0;
/// The draw ceiling for one row's dust in a frame (a grain is one quad, two triangles).
const TRIANGLE_BUDGET: usize = 1_800;
const TRIANGLES_PER_GRAIN: usize = 2;

/// The process-wide things these tests read or set (the painted-quad count, the held clock, land-at-once) are
/// shared by every test in this binary: each test holds this lock so none sees another's rows.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Row {
    Whole,
    /// On its way out, at this share of its run.
    Leaving(f32),
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    /// Today: a row fades where it stood, then goes at once.
    Fade,
    /// New: dust.
    Dust,
}

struct Host {
    rows: Vec<Row>,
    mode: Mode,
}

fn ink() -> Rgba {
    rgb(0x00e8_e8e6)
}

fn row(i: usize) -> vulpine_gpui_components::gpui::Div {
    let (name, detail) = ROWS[i % ROWS.len()];
    div().w_full().pb(px(8.0)).child(
        div()
            .w_full()
            .h(px(56.0))
            .px(px(14.0))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.0))
            .rounded(px(12.0))
            .bg(rgb(ROW))
            .child(div().size(px(28.0)).rounded(px(14.0)).bg(rgb(0x0023_2325)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(14.0))
                            .text_color(rgb(NAME_INK))
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(0x0080_8084))
                            .child(detail),
                    ),
            )
            .child(div().size(px(7.0)).rounded(px(4.0)).bg(rgb(0x0034_d399)))
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(rgb(0x0060_6064))
                    .child("Remove"),
            ),
    )
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let left = self.rows.iter().filter(|r| **r != Row::Gone).count();
        let gone = self.rows.len() - left;
        let mut header = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .pb(px(12.0))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(0x00d8_d8d6))
                            .child("Sample rows"),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(0x0058_585c))
                            .child(left.to_string()),
                    ),
            );
        if let Some(words) = restore_words(gone) {
            header = header.child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(0x0090_9094))
                    .child(words),
            );
        }
        let mut list = div().w_full().flex().flex_col();
        for (i, state) in self.rows.iter().enumerate() {
            list = match (*state, self.mode) {
                (Row::Whole, _) => list.child(row(i)),
                (Row::Leaving(t), Mode::Dust) => {
                    list.child(dissolve(format!("row-{i}"), row(i), t, ink()))
                }
                (Row::Leaving(t), Mode::Fade) => list.child(row(i).opacity(1.0 - t)),
                (Row::Gone, _) => list,
            };
        }
        if left == 0 {
            list = list.child(
                div()
                    .w_full()
                    .h(px(96.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(rgb(0x0080_8084))
                            .child("Nothing left."),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(0x00d8_d8d6))
                            .child("Restore rows"),
                    ),
            );
        }
        div()
            .size_full()
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .p(px(24.0))
            .child(
                div()
                    .w_full()
                    .p(px(14.0))
                    .rounded(px(22.0))
                    .bg(rgb(CARD))
                    .child(header)
                    .child(list),
            )
    }
}

fn open(gate: &mut Headless, rows: Vec<Row>, mode: Mode) -> (AnyWindowHandle, Entity<Host>) {
    let mut host = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · dust", W, H, |window, cx| {
            let v = cx.new(|_| Host { rows, mode });
            host = Some(v.clone());
            cx.new(|cx| Root::new(v, window, cx))
        })
        .expect("opens headless");
    (handle.into(), host.expect("the host"))
}

fn set(gate: &mut Headless, host: &Entity<Host>, rows: Vec<Row>) {
    gate.app().update(|cx| {
        host.update(cx, |h, cx| {
            h.rows = rows;
            cx.notify();
        })
    });
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

/// Where the list's first row starts, in points (the header and the card's padding above it).
const LIST_TOP: f32 = 71.0;

/// The pixels of a still from `top` (points; the test window's scale is 2) down.
fn below(still: &image::RgbaImage, top: f32) -> Vec<u8> {
    let (w, _) = still.dimensions();
    let skip = (top * 2.0) as usize * w as usize * 4;
    still.as_raw()[skip..].to_vec()
}

/// How many pixels of `still` in columns `x` (shares of its width) and lines `y` (points; the scale is 2) are `color`.
fn count_in(still: &image::RgbaImage, x: (f32, f32), y: (f32, f32), color: u32) -> usize {
    let (w, h) = still.dimensions();
    let want = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
    let (x0, x1) = ((w as f32 * x.0) as u32, (w as f32 * x.1) as u32);
    let (y0, y1) = ((y.0 * 2.0) as u32, ((y.1 * 2.0) as u32).min(h));
    (y0..y1)
        .flat_map(|py| (x0..x1).map(move |px| (px, py)))
        .filter(|&(px, py)| still.get_pixel(px, py).0[..3] == want)
        .count()
}

/// The pixels of a still in columns `from..to` (as a share of its width).
fn columns(still: &image::RgbaImage, from: f32, to: f32) -> Vec<u8> {
    let (w, h) = still.dimensions();
    let (a, b) = ((w as f32 * from) as u32, (w as f32 * to) as u32);
    let mut out = Vec::new();
    for y in 0..h {
        for x in a..b {
            out.extend_from_slice(&still.get_pixel(x, y).0);
        }
    }
    out
}

#[test]
fn a_gone_row_leaves_the_list_as_if_it_had_never_been_there() {
    let _serial = serial();
    let mut gate = support::headless();
    // A headless gate lands motion at once (`Headless::new`); this one films the run.
    vulpine_gpui_components::presence::land_at_once(false);
    let (window, host) = open(
        &mut gate,
        vec![Row::Leaving(1.0), Row::Whole, Row::Whole],
        Mode::Dust,
    );
    // A frame while the row was whole keeps its height, as a live run would have.
    set(
        &mut gate,
        &host,
        vec![Row::Leaving(0.0), Row::Whole, Row::Whole],
    );
    gate.draw(window).expect("draws");
    set(
        &mut gate,
        &host,
        vec![Row::Leaving(1.0), Row::Whole, Row::Whole],
    );
    gate.draw(window).expect("draws");
    let ended = gate.capture(window).expect("a still");
    // The same list with that row gone (each row keeps its own words).
    let (never, _) = open(
        &mut gate,
        vec![Row::Gone, Row::Whole, Row::Whole],
        Mode::Dust,
    );
    gate.draw(never).expect("draws");
    let without = gate.capture(never).expect("a still");
    assert_eq!(ended.dimensions(), without.dimensions());
    // LIST_TOP is where the first row starts: the line above it is the card's gap under the header, the line below
    // it is a row's fill.
    let at = |y: f32| count_in(&without, (0.1, 0.9), (y, y + 0.5), ROW);
    assert_eq!(
        at(LIST_TOP - 1.0),
        0,
        "the header and its gap end above LIST_TOP"
    );
    assert!(at(LIST_TOP + 1.0) > 100, "a row starts at LIST_TOP");
    // The list, from its first row down (the header counts a row still on its way out as left: the host's words).
    let (a, b) = (below(&ended, LIST_TOP), below(&without, LIST_TOP));
    let first = a.iter().zip(&b).position(|(x, y)| x != y);
    let at = first.map(|i| {
        let w = ended.width() as usize;
        ((i / 4) % w, (i / 4) / w + (LIST_TOP * 2.0) as usize)
    });
    assert!(
        first.is_none(),
        "a row at the end of its run is drawn as no row at all; first differing pixel at {at:?}"
    );
}

#[test]
fn the_front_hides_the_row_from_the_left_and_spares_its_right() {
    let _serial = serial();
    let mut gate = support::headless();
    // A headless gate lands motion at once (`Headless::new`); this one films the run.
    vulpine_gpui_components::presence::land_at_once(false);
    let (window, host) = open(
        &mut gate,
        vec![Row::Leaving(0.0), Row::Whole, Row::Whole],
        Mode::Dust,
    );
    gate.draw(window).expect("draws");
    let whole = gate.capture(window).expect("a still");
    set(
        &mut gate,
        &host,
        vec![Row::Leaving(0.2), Row::Whole, Row::Whole],
    );
    gate.draw(window).expect("draws");
    let mid = gate.capture(window).expect("a still");
    // At 0.2 the front is half way and no grain has drifted past three quarters of the row.
    assert_eq!(
        columns(&whole, 0.82, 1.0),
        columns(&mid, 0.82, 1.0),
        "the row's right is untouched"
    );
    // Left of the front (half way at 0.2; columns 0.12 to 0.42 of the window are well left of it) the row is clipped:
    // what shows is the card and the grains over it, never the row's fill or its name's ink.
    let band = (LIST_TOP + 4.0, LIST_TOP + 52.0);
    let fill_whole = count_in(&whole, (0.12, 0.42), band, ROW);
    let fill_mid = count_in(&mid, (0.12, 0.42), band, ROW);
    assert!(fill_whole > 10_000, "the whole row's fill: {fill_whole} px");
    assert!(
        fill_mid * 50 <= fill_whole,
        "the row's fill left of the front: {fill_mid} of {fill_whole} px"
    );
    assert!(
        count_in(&whole, (0.12, 0.42), band, NAME_INK) > 0,
        "the whole row's name"
    );
    assert_eq!(
        count_in(&mid, (0.12, 0.42), band, NAME_INK),
        0,
        "the row's name left of the front"
    );
}

#[test]
fn under_reduce_motion_a_leaving_row_is_drawn_gone_with_no_grain_and_no_frame() {
    let _serial = serial();
    let mut gate = support::headless();
    // The kit's land-at-once (what Reduce Motion asks; a headless gate sets it, `Headless::new`, and the tests above
    // turn it off to see the run): the dissolve honours it itself.
    vulpine_gpui_components::presence::land_at_once(true);
    let before = dust::quads_painted();
    let (window, _host) = open(
        &mut gate,
        vec![Row::Leaving(0.3), Row::Whole, Row::Whole],
        Mode::Dust,
    );
    gate.draw(window).expect("draws");
    let painted = dust::quads_painted() - before;
    let asked = frames_asked(&mut gate, window);
    let still = gate.capture(window).expect("a still");
    let (never, _) = open(
        &mut gate,
        vec![Row::Gone, Row::Whole, Row::Whole],
        Mode::Dust,
    );
    gate.draw(never).expect("draws");
    let without = gate.capture(never).expect("a still");
    assert_eq!(painted, 0, "no grain under Reduce Motion");
    assert_eq!(asked, 0, "no frame asked under Reduce Motion");
    assert!(
        below(&still, LIST_TOP) == below(&without, LIST_TOP),
        "a row mid-run under Reduce Motion is drawn as no row at all"
    );
}

#[test]
fn frames_only_while_a_row_is_under_way_and_a_frame_under_the_ceiling() {
    let _serial = serial();
    let mut gate = support::headless();
    // A headless gate lands motion at once (`Headless::new`); this one films the run.
    vulpine_gpui_components::presence::land_at_once(false);
    let (window, host) = open(&mut gate, vec![Row::Whole; 3], Mode::Dust);
    for draw in 0..3 {
        gate.draw(window).expect("draws");
        assert_eq!(frames_asked(&mut gate, window), 0, "at rest, draw {draw}");
    }
    // Counted from before the change: the app's update draws the changed window itself.
    let before = dust::quads_painted();
    set(
        &mut gate,
        &host,
        vec![Row::Leaving(0.3), Row::Whole, Row::Whole],
    );
    gate.draw(window).expect("draws");
    let one = dust::quads_painted() - before;
    assert!(one > 40 && one <= MAX_GRAINS, "one row: {one} quads");
    assert!(
        frames_asked(&mut gate, window) > 0,
        "a row under way asks its next frame"
    );
    set(
        &mut gate,
        &host,
        vec![Row::Leaving(1.0), Row::Whole, Row::Whole],
    );
    gate.draw(window).expect("draws");
    // The frame the run asked for before it ended is the last: from then on, none.
    let _ = frames_asked(&mut gate, window);
    for draw in 0..3 {
        gate.draw(window).expect("draws");
        assert_eq!(
            frames_asked(&mut gate, window),
            0,
            "a run that is over asks none, draw {draw}"
        );
    }
    // A capture holds the clock and steps it itself: no frame asked.
    vulpine_gpui_components::presence::hold_clock(Some(2.0));
    set(
        &mut gate,
        &host,
        vec![Row::Leaving(0.3), Row::Whole, Row::Whole],
    );
    gate.draw(window).expect("draws");
    gate.draw(window).expect("draws");
    let held = frames_asked(&mut gate, window);
    vulpine_gpui_components::presence::hold_clock(None);
    assert_eq!(held, 0, "a held clock asks no frame");
    // Twelve rows under way at once (the Events log's ghost cap): the ceiling a row, and its cost.
    let (many, host) = open(&mut gate, vec![Row::Whole; 12], Mode::Dust);
    gate.draw(many).expect("draws");
    let mut times = Vec::new();
    for step in 0..9 {
        // Each step a new moment of the run, so each frame paints (the app's update draws it).
        let before = dust::quads_painted();
        let started = Instant::now();
        set(
            &mut gate,
            &host,
            vec![Row::Leaving(0.3 + 0.01 * step as f32); 12],
        );
        gate.draw(many).expect("draws");
        times.push(started.elapsed().as_micros());
        let quads = dust::quads_painted() - before;
        assert!(quads > 12 * 40, "twelve rows paint: {quads} quads");
        assert!(quads <= 12 * MAX_GRAINS, "twelve rows: {quads} quads");
        assert!(
            quads * TRIANGLES_PER_GRAIN <= 12 * TRIANGLE_BUDGET,
            "twelve rows: {} triangles",
            quads * TRIANGLES_PER_GRAIN
        );
    }
    times.sort_unstable();
    eprintln!(
        "dust: one row {one} quads; twelve rows drawn in {} us (median of 9)",
        times[4]
    );
}

#[test]
#[ignore = "writes the dust's stills part way through; run by name"]
fn dust_stills() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "dust");
    let mut gate = support::headless();
    // A headless gate lands motion at once (`Headless::new`); this one films the run.
    vulpine_gpui_components::presence::land_at_once(false);
    let (window, host) = open(
        &mut gate,
        vec![Row::Leaving(0.0), Row::Whole, Row::Whole],
        Mode::Dust,
    );
    gate.draw(window).expect("draws");
    let mut stills = Vec::new();
    for t in [0.0, 0.1, 0.2, 0.3, 0.45, 0.6, 0.85, 1.0] {
        set(
            &mut gate,
            &host,
            vec![Row::Leaving(t), Row::Whole, Row::Whole],
        );
        gate.draw(window).expect("draws");
        let still = gate.capture(window).expect("a still");
        save_png(&dir, &format!("dust-{:03}.png", (t * 100.0) as u32), &still).expect("saves");
        stills.push((format!("{t:.2}"), still));
    }
    let (today, fade) = open(
        &mut gate,
        vec![Row::Leaving(0.5), Row::Whole, Row::Whole],
        Mode::Fade,
    );
    gate.draw(today).expect("draws");
    let fade_mid = gate.capture(today).expect("a still");
    let _ = fade;
    let pair = side_by_side(
        &[("today", &fade_mid), ("new", &stills[3].1)],
        16,
        [255, 255, 255, 255],
        LabelStyle::default(),
    );
    save_png(&dir, "today-new.png", &pair).expect("saves");
    eprintln!(
        "dust_stills: {} stills in {}",
        stills.len() + 1,
        dir.display()
    );
}

/// The film's script: a quarter second at rest, then each row removed in turn (its run, then a beat), the empty list,
/// and Restore bringing the three back.
fn script(mode: Mode, t: f32) -> Vec<Row> {
    let run = match mode {
        Mode::Fade => FADE_SECS,
        Mode::Dust => vulpine_gpui_motion::dust::RUN_SECS as f32,
    };
    let starts = [0.4f32, 2.2, 4.0];
    if t >= 6.0 {
        return vec![Row::Whole; 3];
    }
    starts
        .iter()
        .map(|s| {
            if t < *s {
                Row::Whole
            } else if t < s + run {
                Row::Leaving((t - s) / run)
            } else {
                Row::Gone
            }
        })
        .collect()
}

#[cfg(feature = "gate-capture")]
fn reel(name: &str, mode: Mode) {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name);
    let options = Options {
        labels: false,
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    let mut gate = support::headless();
    // A headless gate lands motion at once (`Headless::new`); this one films the run.
    vulpine_gpui_components::presence::land_at_once(false);
    let (window, host) = open(&mut gate, vec![Row::Whole; 3], mode);
    let timeline = Timeline::new(60).frames("film", 6 * 60 + 30, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let rows = script(mode, step.t);
        gate.app().update(|cx| {
            host.update(cx, |h, cx| {
                h.rows = rows;
                cx.notify();
            })
        });
        Flow::Go
    })
    .expect("films");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("{name}: {frames} frames in {}", dir.display());
}

#[cfg(feature = "gate-capture")]
#[test]
#[ignore = "writes the dust's two reels' frames (60 fps, 2x) for a today | new film; run by name"]
fn dust_reel() {
    reel("dust-today", Mode::Fade);
    reel("dust-new", Mode::Dust);
}

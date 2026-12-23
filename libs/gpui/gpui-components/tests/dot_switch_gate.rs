//! A dot switch (vulpine_gpui_components::dot_switch) drawn headless on Metal.
//!
//! - **Opens at rest.** A switch drawn first is drawn in its state and asks no frame, draw after draw.
//! - **A flip.** A change asks frames while the glyph scatters and gathers, never under a held clock; midway the switch
//!   is neither its off picture nor its on picture; after the flip it is the on picture exactly and asks nothing.
//! - **Reduce Motion.** A change lands at once (the first draw after it is the on picture), nothing asked.
//! - **Compact.** The compact switch (`DotSwitch::compact`) draws no taller than the kit's plain settings switch, so a
//!   settings row that wears it keeps its height; it opens at rest and its flip lands on its own on picture.
//! - `dot_switch_stills` and `dot_switch_reel` (ignored, by name): the stills (today, the kit's settings switch; new,
//!   the dot switch; and the compact dot switch) and the frames of films to set side by side, flipped by the same
//!   presses. Nothing is blessed.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;

use vulpine_gpui_components::dot_switch::{dot_switch, moon, sun};
use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::presence::{frames_asked, hold_clock, land_at_once};
use vulpine_gpui_components::settings_group::{control_element, Control, Row, SettingsInk};
use vulpine_gpui_components::theme::{self, Theme};
use vulpine_gpui_gate::capture::{
    save_png, side_by_side, Flow, LabelStyle, Options, Reel, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_motion::dot_flip::FLIP_SECS;

const GROUND: u32 = 0x0018_191d;
const W: f32 = 240.0;
const H: f32 = 136.0;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    /// Today: the kit's settings switch.
    Plain,
    /// New: the dot switch.
    Dots,
    /// The compact dot switch, for a settings row.
    Compact,
}

struct Host {
    on: bool,
    mode: Mode,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let inner = match self.mode {
            Mode::Dots => {
                dot_switch("quiet", "Quiet hours", self.on, sun(), moon()).into_any_element()
            }
            Mode::Compact => dot_switch("quiet", "Quiet hours", self.on, sun(), moon())
                .compact()
                .into_any_element(),
            Mode::Plain => {
                let row = Row::new("quiet", "Quiet hours", Control::Switch { on: self.on });
                control_element(
                    &"quiet".into(),
                    &row,
                    SettingsInk::of(&Theme::fox()),
                    std::rc::Rc::new(|_, _, _, _| {}),
                )
            }
        };
        div()
            .size_full()
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .flex()
            .items_center()
            .justify_center()
            .child(inner)
    }
}

fn open(gate: &mut Headless, on: bool, mode: Mode) -> (AnyWindowHandle, Entity<Host>) {
    let mut host = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · switch", W, H, |window, cx| {
            let v = cx.new(|_| Host { on, mode });
            host = Some(v.clone());
            cx.new(|cx| Root::new(v, window, cx))
        })
        .expect("opens headless");
    (handle.into(), host.expect("the host"))
}

fn set(gate: &mut Headless, host: &Entity<Host>, on: bool) {
    gate.app().update(|cx| {
        host.update(cx, |h, cx| {
            h.on = on;
            cx.notify();
        })
    });
}

fn draw_at(gate: &mut Headless, window: AnyWindowHandle, host: &Entity<Host>, secs: f64) {
    hold_clock(Some(secs));
    gate.app().update(|cx| host.update(cx, |_, cx| cx.notify()));
    gate.draw(window).expect("draws");
}

fn asked_next(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

#[test]
fn a_switch_opens_at_rest_and_asks_no_frame() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    hold_clock(None);
    let (window, _host) = open(&mut gate, false, Mode::Dots);
    for draw in 0..3 {
        gate.draw(window).expect("draws");
        assert_eq!(asked_next(&mut gate, window), 0, "at rest, draw {draw}");
    }
}

#[test]
fn a_flip_moves_through_a_cloud_and_lands_on_the_on_picture() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let start = 40.0;
    hold_clock(Some(start));
    // The on picture at rest, from a switch that opens on.
    let (on_window, on_host) = open(&mut gate, true, Mode::Dots);
    draw_at(&mut gate, on_window, &on_host, start);
    let on_rest = gate.capture(on_window).expect("a still");
    let (window, host) = open(&mut gate, false, Mode::Dots);
    draw_at(&mut gate, window, &host, start);
    let off_rest = gate.capture(window).expect("a still");
    assert_ne!(off_rest, on_rest, "off and on are different pictures");
    // On the live clock, a flip asks its next frame.
    hold_clock(None);
    set(&mut gate, &host, true);
    gate.draw(window).expect("draws");
    assert!(
        asked_next(&mut gate, window) > 0,
        "a flip asks its next frame"
    );
    // On a held clock (a fresh switch, as a capture steps one), it asks none, is neither picture midway, then lands.
    let held = start + 10.0;
    hold_clock(Some(held));
    let (window, host) = open(&mut gate, false, Mode::Dots);
    draw_at(&mut gate, window, &host, held);
    let _ = asked_next(&mut gate, window);
    set(&mut gate, &host, true);
    draw_at(&mut gate, window, &host, held);
    draw_at(&mut gate, window, &host, held + FLIP_SECS / 2.0);
    assert_eq!(
        asked_next(&mut gate, window),
        0,
        "a held clock asks no frame"
    );
    let mid = gate.capture(window).expect("a still");
    assert!(
        mid != off_rest && mid != on_rest,
        "midway it is neither picture (off: {}, on: {})",
        mid == off_rest,
        mid == on_rest
    );
    draw_at(&mut gate, window, &host, held + FLIP_SECS + 0.05);
    let landed = gate.capture(window).expect("a still");
    assert_eq!(landed, on_rest, "after the flip it is the on picture");
    hold_clock(None);
    gate.draw(window).expect("draws");
    assert_eq!(asked_next(&mut gate, window), 0, "and at rest");
}

#[test]
fn a_flip_turned_back_midway_returns_from_where_it_is_and_lands_off() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let start = 80.0;
    hold_clock(Some(start));
    let (window, host) = open(&mut gate, false, Mode::Dots);
    draw_at(&mut gate, window, &host, start);
    let off_rest = gate.capture(window).expect("a still");
    set(&mut gate, &host, true);
    draw_at(&mut gate, window, &host, start);
    draw_at(&mut gate, window, &host, start + 0.3 * FLIP_SECS);
    let going = gate.capture(window).expect("a still");
    assert_ne!(going, off_rest, "on its way");
    // Turned back: it does not jump to either end.
    set(&mut gate, &host, false);
    draw_at(&mut gate, window, &host, start + 0.3 * FLIP_SECS);
    let turned = gate.capture(window).expect("a still");
    assert_eq!(turned, going, "turned back, it starts from where it was");
    draw_at(&mut gate, window, &host, start + 0.45 * FLIP_SECS);
    assert_ne!(
        gate.capture(window).expect("a still"),
        off_rest,
        "half way home it is not home yet"
    );
    // Home over the share it had gone (0.3 of a flip), not a whole flip.
    draw_at(&mut gate, window, &host, start + 0.62 * FLIP_SECS);
    assert_eq!(
        gate.capture(window).expect("a still"),
        off_rest,
        "home over the share it had gone"
    );
    hold_clock(None);
    gate.draw(window).expect("draws");
    assert_eq!(asked_next(&mut gate, window), 0, "and at rest");
}

#[test]
fn under_reduce_motion_a_flip_lands_at_once() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(true);
    hold_clock(Some(60.0));
    let (on_window, on_host) = open(&mut gate, true, Mode::Dots);
    draw_at(&mut gate, on_window, &on_host, 60.0);
    let on_rest = gate.capture(on_window).expect("a still");
    let (window, host) = open(&mut gate, false, Mode::Dots);
    draw_at(&mut gate, window, &host, 60.0);
    hold_clock(None);
    let before = frames_asked();
    set(&mut gate, &host, true);
    hold_clock(Some(60.0));
    draw_at(&mut gate, window, &host, 60.0);
    assert_eq!(
        gate.capture(window).expect("a still"),
        on_rest,
        "on at once"
    );
    assert_eq!(frames_asked(), before, "nothing asked");
    hold_clock(None);
    land_at_once(false);
}

/// The rows and columns of `still` that are not the window's ground: the drawn switch's extent, in device pixels.
fn drawn_extent(still: &image::RgbaImage) -> (u32, u32) {
    let ground = [(GROUND >> 16) as u8, (GROUND >> 8) as u8, GROUND as u8];
    let off_ground = |x: u32, y: u32| {
        let p = still.get_pixel(x, y).0;
        (0..3).any(|c| p[c].abs_diff(ground[c]) > 2)
    };
    let rows: Vec<u32> = (0..still.height())
        .filter(|&y| (0..still.width()).any(|x| off_ground(x, y)))
        .collect();
    let cols: Vec<u32> = (0..still.width())
        .filter(|&x| (0..still.height()).any(|y| off_ground(x, y)))
        .collect();
    let span = |v: &[u32]| v.last().map_or(0, |last| last - v[0] + 1);
    (span(&cols), span(&rows))
}

#[test]
fn a_compact_switch_draws_no_taller_than_the_plain_settings_switch() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let start = 120.0;
    hold_clock(Some(start));
    let mut extents = Vec::new();
    for mode in [Mode::Plain, Mode::Compact, Mode::Dots] {
        let (window, host) = open(&mut gate, false, mode);
        draw_at(&mut gate, window, &host, start);
        let still = gate.capture(window).expect("a still");
        let scale = still.width() as f32 / W;
        let (w, h) = drawn_extent(&still);
        extents.push((mode, w as f32 / scale, h as f32 / scale));
    }
    let (plain, compact, regular) = (extents[0], extents[1], extents[2]);
    assert!(
        compact.2 <= plain.2 + 2.0,
        "compact {compact:?} is taller than the plain switch {plain:?}"
    );
    assert!(
        compact.1 <= plain.1 + 6.0,
        "compact {compact:?} is much wider than the plain switch {plain:?}"
    );
    assert!(
        regular.2 > 2.0 * compact.2,
        "the regular switch {regular:?} is the big one"
    );
    // It opens at rest, and a flip lands on its own on picture.
    let (on_window, on_host) = open(&mut gate, true, Mode::Compact);
    draw_at(&mut gate, on_window, &on_host, start);
    let on_rest = gate.capture(on_window).expect("a still");
    let (window, host) = open(&mut gate, false, Mode::Compact);
    draw_at(&mut gate, window, &host, start);
    assert_eq!(asked_next(&mut gate, window), 0, "at rest");
    let off_rest = gate.capture(window).expect("a still");
    assert_ne!(off_rest, on_rest, "off and on differ");
    set(&mut gate, &host, true);
    draw_at(&mut gate, window, &host, start);
    draw_at(&mut gate, window, &host, start + FLIP_SECS + 0.05);
    assert_eq!(gate.capture(window).expect("a still"), on_rest, "landed on");
    hold_clock(None);
}

/// The film: off at rest, three presses (on, off, on) with a hold after each, at 60 frames a second.
const FPS: u32 = 60;
const PRESSES: [(f64, bool); 3] = [(0.6, true), (2.0, false), (3.4, true)];
const LENGTH: f64 = 4.8;

fn state_at(t: f64) -> bool {
    PRESSES
        .iter()
        .filter(|(at, _)| *at <= t)
        .last()
        .is_some_and(|(_, on)| *on)
}

fn film(gate: &mut Headless, mode: Mode, dir: &Path) {
    hold_clock(Some(100.0));
    let (window, host) = open(gate, false, mode);
    let frames = (LENGTH * f64::from(FPS)) as usize;
    let timeline = Timeline::new(FPS).frames(
        match mode {
            Mode::Plain => "today: a plain switch",
            Mode::Dots => "new: a dot switch",
            Mode::Compact => "new: a compact dot switch",
        },
        frames,
        Track::Rest,
    );
    let mut reel = Reel::create(
        dir,
        Options {
            labels: true,
            ..Options::default()
        },
    )
    .expect("a reel");
    reel.record_view(gate, window, &timeline, |gate, step| {
        hold_clock(Some(100.0 + step.clock));
        set(gate, &host, state_at(step.clock));
        Flow::Go
    })
    .expect("films");
    reel.finish().expect("its index");
    hold_clock(None);
}

#[test]
#[ignore = "writes the today | new films' frames; run by name"]
fn dot_switch_reel() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let root = out_dir(
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
        "dot-switch",
    );
    film(&mut gate, Mode::Plain, &root.join("today"));
    film(&mut gate, Mode::Dots, &root.join("new"));
    film(&mut gate, Mode::Compact, &root.join("compact"));
}

#[test]
#[ignore = "writes the stills; run by name"]
fn dot_switch_stills() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let root = out_dir(
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
        "dot-switch",
    );
    std::fs::create_dir_all(&root).expect("a folder");
    let start = 300.0;
    for (name, share) in [
        ("off", None),
        ("quarter", Some(0.25)),
        ("half", Some(0.5)),
        ("on", Some(2.0)),
    ] {
        let pair: Vec<_> = [Mode::Plain, Mode::Dots, Mode::Compact]
            .into_iter()
            .map(|mode| {
                hold_clock(Some(start));
                let (window, host) = open(&mut gate, false, mode);
                draw_at(&mut gate, window, &host, start);
                if let Some(share) = share {
                    set(&mut gate, &host, true);
                    draw_at(&mut gate, window, &host, start);
                    draw_at(&mut gate, window, &host, start + FLIP_SECS * share);
                }
                gate.capture(window).expect("a still")
            })
            .collect();
        let both = side_by_side(
            &[
                ("today", &pair[0]),
                ("new", &pair[1]),
                ("compact", &pair[2]),
            ],
            24,
            [0x18, 0x19, 0x1d, 0xff],
            LabelStyle::default(),
        );
        save_png(&root, &format!("dot-switch-{name}.png"), &both).expect("saved");
    }
    hold_clock(None);
    eprintln!("dot_switch: stills in {}", root.display());
}

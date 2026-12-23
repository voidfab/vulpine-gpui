//! State tiles (vulpine_gpui_components::state_tile) drawn headless on Metal.
//!
//! - **Opens settled.** Tiles drawn first are drawn in their settled pictures and ask no frame, draw after draw, even a
//!   done tile (no entrance on open) and a working one.
//! - **A change plays its move.** A tile that turns done asks frames while its sheen laps and its dots burst, never
//!   under a held clock; midway it is not its settled picture; after it is the settled done picture exactly.
//! - **Moves stop.** A working tile scans while its state is young and draws its settled picture once it is old.
//! - **Reduce Motion.** A change draws the settled picture at once; nothing asked.
//! - `state_tile_stills` and `state_tile_reel` (ignored, by name): the stills (today, the Agents page's pixel glyphs for
//!   the same states; new, the tiles) and the frames of films to set side by side. Nothing is blessed.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;

use vulpine_gpui_components::activity::{self, Activity};
use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::presence::{frames_asked, hold_clock, land_at_once};
use vulpine_gpui_components::state_tile::{state_tile, TILE};
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{
    save_png, side_by_side, Flow, LabelStyle, Options, Reel, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_motion::state_face::{TileState, CELEBRATE_SECS, YOUNG_SECS};

const GROUND: u32 = 0x0012_1318;
const GAP: f32 = 18.0;
const LABEL: f32 = 18.0;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    /// Today: the Agents page's pixel glyph for each state.
    Pixel,
    /// New: state tiles.
    Tiles,
}

/// The Agents page's activity nearest each state, for the "today" half.
fn today(state: TileState) -> Activity {
    match state {
        TileState::Rest | TileState::Leaving => Activity::Idle,
        TileState::Working => Activity::Thinking,
        TileState::Done => Activity::Done,
        TileState::AsksYou => Activity::NeedsYou,
        TileState::Ready => Activity::Ready,
        TileState::Tidying => Activity::Analyzing,
        TileState::Stuck => Activity::Failed,
    }
}

struct Host {
    states: Vec<TileState>,
    mode: Mode,
    /// The pixel glyphs' clock step (the today half's).
    step: u64,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (mode, step) = (self.mode, self.step);
        let cells = self.states.iter().enumerate().map(|(i, &state)| {
            let face = match mode {
                Mode::Tiles => {
                    state_tile(format!("tile-{i}"), format!("agent {i}"), state).into_any_element()
                }
                Mode::Pixel => activity::decor(today(state), step, false, 28.0).into_any_element(),
            };
            div()
                .w(px(TILE.0))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .h(px(TILE.1))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(face),
                )
                .child(
                    div()
                        .h(px(LABEL))
                        .text_size(px(12.0))
                        .text_color(rgb(0x00a0_a4b0))
                        .child(state.word().to_uppercase()),
                )
        });
        div()
            .size_full()
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .flex()
            .flex_row()
            .flex_wrap()
            .justify_center()
            .content_center()
            .gap(px(GAP))
            .p(px(GAP))
            .children(cells)
    }
}

fn size_for(n: usize) -> (f32, f32) {
    let across = n.clamp(1, 4) as f32;
    let down = n.div_ceil(4).max(1) as f32;
    (
        across * TILE.0 + (across + 1.0) * GAP,
        down * (TILE.1 + LABEL + 6.0) + (down + 1.0) * GAP,
    )
}

fn open(gate: &mut Headless, states: &[TileState], mode: Mode) -> (AnyWindowHandle, Entity<Host>) {
    let (w, h) = size_for(states.len());
    let mut host = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · state tiles", w, h, |window, cx| {
            let v = cx.new(|_| Host {
                states: states.to_vec(),
                mode,
                step: 0,
            });
            host = Some(v.clone());
            cx.new(|cx| Root::new(v, window, cx))
        })
        .expect("opens headless");
    (handle.into(), host.expect("the host"))
}

fn set(gate: &mut Headless, host: &Entity<Host>, states: &[TileState]) {
    gate.app().update(|cx| {
        host.update(cx, |h, cx| {
            h.states = states.to_vec();
            cx.notify();
        })
    });
}

fn draw_at(gate: &mut Headless, window: AnyWindowHandle, host: &Entity<Host>, secs: f64) {
    hold_clock(Some(secs));
    gate.app().update(|cx| {
        host.update(cx, |h, cx| {
            h.step = (secs / 0.08) as u64;
            cx.notify();
        })
    });
    gate.draw(window).expect("draws");
}

fn asked_next(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

#[test]
fn tiles_open_settled_and_ask_no_frame() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    hold_clock(None);
    let (window, _host) = open(&mut gate, &TileState::ALL, Mode::Tiles);
    for draw in 0..3 {
        gate.draw(window).expect("draws");
        assert_eq!(asked_next(&mut gate, window), 0, "settled, draw {draw}");
    }
}

#[test]
fn a_tile_that_turns_done_plays_its_move_and_rests_on_the_done_picture() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let start = 40.0;
    hold_clock(Some(start));
    let (done_window, done_host) = open(&mut gate, &[TileState::Done], Mode::Tiles);
    draw_at(&mut gate, done_window, &done_host, start);
    let done_rest = gate.capture(done_window).expect("a still");
    // On the live clock, a change asks its next frame.
    hold_clock(None);
    let (window, host) = open(&mut gate, &[TileState::Ready], Mode::Tiles);
    gate.draw(window).expect("draws");
    set(&mut gate, &host, &[TileState::Done]);
    gate.draw(window).expect("draws");
    assert!(
        asked_next(&mut gate, window) > 0,
        "a change asks its next frame"
    );
    // On a held clock it asks none, is not the done picture midway, then rests on it.
    let held = start + 10.0;
    hold_clock(Some(held));
    let (window, host) = open(&mut gate, &[TileState::Ready], Mode::Tiles);
    draw_at(&mut gate, window, &host, held);
    let _ = asked_next(&mut gate, window);
    set(&mut gate, &host, &[TileState::Done]);
    draw_at(&mut gate, window, &host, held);
    draw_at(&mut gate, window, &host, held + 0.4);
    assert_eq!(
        asked_next(&mut gate, window),
        0,
        "a held clock asks no frame"
    );
    let mid = gate.capture(window).expect("a still");
    assert_ne!(mid, done_rest, "midway it is still moving");
    draw_at(&mut gate, window, &host, held + CELEBRATE_SECS + 0.05);
    assert_eq!(
        gate.capture(window).expect("a still"),
        done_rest,
        "after its move it is the done picture"
    );
}

#[test]
fn a_working_tile_scans_while_young_and_holds_still_when_old() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let start = 200.0;
    hold_clock(Some(start));
    let (rest_window, rest_host) = open(&mut gate, &[TileState::Working], Mode::Tiles);
    draw_at(&mut gate, rest_window, &rest_host, start);
    let settled = gate.capture(rest_window).expect("a still");
    let (window, host) = open(&mut gate, &[TileState::Rest], Mode::Tiles);
    draw_at(&mut gate, window, &host, start);
    set(&mut gate, &host, &[TileState::Working]);
    draw_at(&mut gate, window, &host, start + 0.3);
    let a = gate.capture(window).expect("a still");
    draw_at(&mut gate, window, &host, start + 0.9);
    let b = gate.capture(window).expect("a still");
    assert_ne!(a, b, "young, it scans");
    draw_at(&mut gate, window, &host, start + YOUNG_SECS + 1.0);
    assert_eq!(
        gate.capture(window).expect("a still"),
        settled,
        "old, it holds its settled picture"
    );
    hold_clock(None);
}

#[test]
fn under_reduce_motion_a_change_draws_the_settled_picture_at_once() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(true);
    hold_clock(Some(60.0));
    let (done_window, done_host) = open(&mut gate, &[TileState::Done], Mode::Tiles);
    draw_at(&mut gate, done_window, &done_host, 60.0);
    let done_rest = gate.capture(done_window).expect("a still");
    let (window, host) = open(&mut gate, &[TileState::Working], Mode::Tiles);
    draw_at(&mut gate, window, &host, 60.0);
    hold_clock(None);
    let before = frames_asked();
    set(&mut gate, &host, &[TileState::Done]);
    hold_clock(Some(60.0));
    draw_at(&mut gate, window, &host, 60.0);
    assert_eq!(gate.capture(window).expect("a still"), done_rest);
    assert_eq!(frames_asked(), before, "nothing asked");
    hold_clock(None);
    land_at_once(false);
}

/// The film: all eight tiles open resting, then each turns to its state a beat after the one before (so every move is
/// seen once), then the young ones loop, at 60 frames a second.
const FPS: u32 = 60;
const BEAT: f64 = 0.45;
const LENGTH: f64 = 7.0;

fn states_at(t: f64) -> Vec<TileState> {
    TileState::ALL
        .into_iter()
        .enumerate()
        .map(|(i, s)| {
            if t >= 0.5 + BEAT * i as f64 {
                s
            } else {
                TileState::Rest
            }
        })
        .collect()
}

fn film(gate: &mut Headless, mode: Mode, dir: &Path) {
    hold_clock(Some(100.0));
    let (window, host) = open(gate, &[TileState::Rest; 8], mode);
    let frames = (LENGTH * f64::from(FPS)) as usize;
    let timeline = Timeline::new(FPS).frames(
        match mode {
            Mode::Pixel => "today: pixel glyphs",
            Mode::Tiles => "new: state tiles",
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
        let t = 100.0 + step.clock;
        hold_clock(Some(t));
        gate.app().update(|cx| {
            host.update(cx, |h, cx| {
                h.states = states_at(step.clock);
                h.step = (t / 0.08) as u64;
                cx.notify();
            })
        });
        Flow::Go
    })
    .expect("films");
    reel.finish().expect("its index");
    hold_clock(None);
}

#[test]
#[ignore = "writes the today | new films' frames; run by name"]
fn state_tile_reel() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let root = out_dir(
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
        "state-tile",
    );
    film(&mut gate, Mode::Pixel, &root.join("today"));
    film(&mut gate, Mode::Tiles, &root.join("new"));
}

#[test]
#[ignore = "writes the stills; run by name"]
fn state_tile_stills() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let root = out_dir(
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
        "state-tile",
    );
    std::fs::create_dir_all(&root).expect("a folder");
    let start = 300.0;
    // Settled; and mid-move (each tile 0.35 s into its state: the scan, the sheen and burst, the shake).
    for (name, into) in [("settled", None), ("moving", Some(0.35))] {
        let pair: Vec<_> = [Mode::Pixel, Mode::Tiles]
            .into_iter()
            .map(|mode| {
                hold_clock(Some(start));
                let (window, host) = open(&mut gate, &TileState::ALL, mode);
                if let Some(into) = into {
                    set(&mut gate, &host, &[TileState::Rest; 8]);
                    draw_at(&mut gate, window, &host, start);
                    set(&mut gate, &host, &TileState::ALL);
                    draw_at(&mut gate, window, &host, start);
                    draw_at(&mut gate, window, &host, start + into);
                } else {
                    draw_at(&mut gate, window, &host, start);
                }
                gate.capture(window).expect("a still")
            })
            .collect();
        let both = side_by_side(
            &[("today", &pair[0]), ("new", &pair[1])],
            24,
            [0x12, 0x13, 0x18, 0xff],
            LabelStyle::default(),
        );
        save_png(&root, &format!("state-tile-{name}.png"), &both).expect("saved");
        save_png(&root, &format!("state-tile-{name}-new.png"), &pair[1]).expect("saved");
    }
    hold_clock(None);
    eprintln!("state_tile: stills in {}", root.display());
}

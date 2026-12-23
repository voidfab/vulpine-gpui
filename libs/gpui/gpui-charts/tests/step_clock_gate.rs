//! The step clock (`chart::settle::StepClock`) drawn headless on Metal: one scripted turn (bars that glide to new
//! values and retarget mid-flight, bars that grow in behind a front, a path replayed step by step), every mover reading
//! the one clock, played at 30 fps and at 120 fps.
//!
//! - **Equal times, equal frames.** Each rate steps the clock by its own frames (a 120 fps frame is a quarter of a
//!   30 fps one, each frame's length rounded to whole nanoseconds so the two reach the same moments exactly); the
//!   frames captured at every 30 fps moment are compared pixel by pixel. The glide and the replay are worked out from
//!   the moment itself; the reveal's front is a sum of steps (one at 30 fps, four at 120), which could differ by float
//!   rounding, a few millionths of a bar. Measured on Metal: 0 pixels differ in any of the 37 frames (max channel 0),
//!   so the rounding moves no pixel and the tolerance is none: a frame that differs by one pixel fails. The measured
//!   difference is printed (one JSON line).
//! - **The gate fires.** The same turn on a clock capped below a 30 fps frame (20 ms) trails at 30 fps, and the
//!   comparison catches it (measured: 73,780 pixels apart, a channel up to 233).
//! - **Idle asks nothing; Reduce Motion lands at once.** After the turn three draws ask no frame; under Reduce Motion
//!   the turn lands in its first frame and asks none.

mod common;

use std::time::Duration;

use vulpine_gpui_charts::chart::bars::Bars;
use vulpine_gpui_charts::chart::glide::{Approach, GLIDE};
use vulpine_gpui_charts::chart::replay::{Replay, ReplayRole};
use vulpine_gpui_charts::chart::reveal::{GrowFront, RAMP};
use vulpine_gpui_charts::chart::settle::{ask, StepClock};
use vulpine_gpui_charts::chart::{chart, Chart};
use vulpine_gpui_components::gpui::{
    div, px, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_components::theme::rgb;
use vulpine_gpui_gate::capture::RgbaImage;
use vulpine_gpui_gate::gate::rates::{compare, differ, moment};
use vulpine_gpui_gate::gate::Headless;
use vulpine_gpui_looks::paint::PaintMode;

const SIZE: (f32, f32) = (480.0, 360.0);
/// The turn runs this long (the glide's 450 ms after its retarget at 300 ms, the reveal's 24 bars, the 900 ms
/// replay), then rests.
const TURN_MS: u64 = 1_200;
/// When the glide's values change again, mid-flight.
const RETARGET_MS: u64 = 300;

fn first() -> Vec<f64> {
    vec![4.0, 9.0, 3.0, 12.0, 7.0, 15.0]
}
fn second() -> Vec<f64> {
    vec![14.0, 2.0, 11.0, 5.0, 13.0, 6.0]
}
fn third() -> Vec<f64> {
    vec![8.0, 12.0, 6.0, 9.0, 3.0, 11.0]
}
fn events() -> Vec<f32> {
    (0..24)
        .map(|h| 6.0 + (h as f32 * 0.55).sin() * 4.0 + (h as f32 * 1.9).cos() * 2.0)
        .collect()
}

/// The replay's steps as rows, each at its role's strength.
#[derive(Clone)]
struct Rows(Vec<ReplayRole>);

impl Chart for Rows {
    fn shapes(&self, _look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let n = self.0.len().max(1) as f32;
        self.0
            .iter()
            .enumerate()
            .map(|(i, role)| {
                let a = role.alpha(0.35);
                let color = if *role == ReplayRole::Current {
                    rgb(0xff7a3d)
                } else {
                    rgb(0xe8eaee)
                };
                Figure::Rect {
                    x: 0.0,
                    y: h * i as f32 / n + 2.0,
                    w: w * a,
                    h: h / n - 4.0,
                    color,
                    radius: 3.0,
                }
            })
            .collect()
    }
}

/// One turn on one step clock: every mover reads it.
struct Turn {
    clock: StepClock,
    reduce: bool,
    values: Vec<f64>,
    glide: Approach,
    reveal: GrowFront,
    replay: Replay,
    moving: bool,
}

impl Turn {
    fn new(clock: StepClock, reduce: bool) -> Turn {
        Turn {
            clock,
            reduce,
            values: first(),
            glide: Approach::new(),
            reveal: GrowFront::new(0.0, RAMP, events().len()).reduced(reduce),
            replay: Replay::new(6).reduced(reduce),
            moving: false,
        }
    }

    /// The turn begins at the clock's moment: new values glide, the bars grow in, the replay plays.
    fn begin(&mut self) {
        self.values = second();
        self.reveal = GrowFront::new(0.0, RAMP, events().len()).reduced(self.reduce);
        self.replay.play(&self.clock);
    }
}

impl Render for Turn {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let glided = self
            .glide
            .follow(&[self.values.clone()], GLIDE, &self.clock, self.reduce);
        let grown = self.reveal.step(&self.clock);
        let roles = self.replay.step(&self.clock);
        self.moving = glided.moving || grown.moving || roles.moving;
        ask(window, self.moving);
        let fox = rgb(0xff7a3d);
        let glide_bars: Vec<f32> = glided.now[0].iter().map(|v| *v as f32).collect();
        div()
            .size_full()
            .bg(rgb(0x161a21))
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                chart(
                    "glide",
                    "Bars gliding",
                    "",
                    PaintMode::Flat,
                    Bars::new(glide_bars, 16.0, fox),
                )
                .h(px(110.0)),
            )
            .child(
                chart(
                    "reveal",
                    "Bars growing in",
                    "",
                    PaintMode::Flat,
                    Bars::new(self.reveal.grown(&events()), 16.0, rgb(0x5aa9e6)),
                )
                .h(px(110.0)),
            )
            .child(
                chart(
                    "replay",
                    "A path replayed",
                    "",
                    PaintMode::Flat,
                    Rows(roles.now),
                )
                .h(px(90.0)),
            )
    }
}

fn open(gate: &mut Headless, clock: StepClock, reduce: bool) -> (AnyWindowHandle, Entity<Turn>) {
    let mut kept = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · step clock", SIZE.0, SIZE.1, |window, cx| {
            let turn = cx.new(|_| Turn::new(clock, reduce));
            kept = Some(turn.clone());
            cx.new(|cx| Root::new(turn, window, cx))
        })
        .expect("the turn opens headless");
    let window = handle.into();
    gate.draw(window).unwrap();
    (window, kept.expect("the turn"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn update(gate: &mut Headless, turn: &Entity<Turn>, f: impl FnOnce(&mut Turn)) {
    gate.app().update(|cx| {
        turn.update(cx, |t, cx| {
            f(t);
            cx.notify();
        })
    });
}

/// Plays the turn at `fps` on `clock` and captures the frame at every 30 fps moment (the gate's `play_at`).
fn play(gate: &mut Headless, fps: u64, clock: StepClock) -> Vec<RgbaImage> {
    let (window, turn) = open(gate, clock, false);
    update(gate, &turn, Turn::begin);
    let shots = gate
        .play_at(
            window,
            fps,
            30,
            Duration::from_millis(TURN_MS),
            |gate, dt, k| {
                let retarget = moment(k, fps) == RETARGET_MS * 1_000_000;
                update(gate, &turn, |t| {
                    t.clock.advance(dt);
                    if retarget {
                        t.values = third();
                    }
                });
            },
        )
        .expect("the turn plays");
    gate.app()
        .update_window(window, |_, window, _| window.remove_window())
        .expect("closes");
    shots
}

#[test]
fn the_same_turn_at_30_and_120_fps_draws_the_same_frames_at_equal_times() {
    let mut gate = common::kit_headless();
    let slow = play(&mut gate, 30, StepClock::new());
    let fast = play(&mut gate, 120, StepClock::new());
    assert_eq!(slow.len() as u64, TURN_MS * 30 / 1000 + 1);
    // The turn moves: its first and middle frames differ (else equal frames would prove nothing).
    let (moved, _) = differ(&slow[0], &slow[slow.len() / 2]).expect("one size");
    assert!(moved > 32, "the turn barely moves: {moved}");
    let gap = compare(&slow, &fast).expect("the same moments");
    println!("{}", gap.json("step_clock_30_vs_120"));
    // No tolerance: the measured difference is none (see the module's words).
    assert!(
        gap.none(),
        "frame {} (at {} ms): a channel {} apart over {} pixels",
        gap.worst_frame,
        gap.worst_frame as u64 * 1000 / 30,
        gap.max_channel,
        gap.pixels
    );
    // The gate fires: a clock capped below a 30 fps frame trails at 30 fps.
    let trailing = play(&mut gate, 30, StepClock::capped(Duration::from_millis(20)));
    let gap = compare(&trailing, &fast).expect("the same moments");
    println!("{}", gap.json("step_clock_capped_20ms_30_vs_120"));
    assert!(!gap.none(), "a 20 ms cap at 30 fps should trail: {gap:?}");
}

#[test]
fn after_the_turn_nothing_asks_a_frame_and_reduce_motion_lands_at_once() {
    let mut gate = common::kit_headless();
    let (window, turn) = open(&mut gate, StepClock::new(), false);
    update(&mut gate, &turn, Turn::begin);
    gate.draw(window).unwrap();
    assert!(frames_asked(&mut gate, window) > 0, "the turn moves");
    for _ in 0..(TURN_MS / 16 + 2) {
        update(&mut gate, &turn, |t| {
            t.clock.advance(Duration::from_millis(16));
        });
        gate.draw(window).unwrap();
    }
    assert!(!gate.app().read_entity(&turn, |t, _| t.moving), "rested");
    let _ = frames_asked(&mut gate, window);
    for draw in 0..3 {
        gate.draw(window).unwrap();
        assert_eq!(frames_asked(&mut gate, window), 0, "at rest, draw {draw}");
    }
    // A stall at rest moves nothing and asks nothing.
    update(&mut gate, &turn, |t| {
        t.clock.advance(Duration::from_secs(5));
    });
    gate.draw(window).unwrap();
    assert_eq!(frames_asked(&mut gate, window), 0, "a stall at rest");

    let (window, turn) = open(&mut gate, StepClock::new(), true);
    update(&mut gate, &turn, Turn::begin);
    gate.draw(window).unwrap();
    assert!(
        !gate.app().read_entity(&turn, |t, _| t.moving),
        "landed at once"
    );
    let _ = frames_asked(&mut gate, window);
    for draw in 0..3 {
        gate.draw(window).unwrap();
        assert_eq!(
            frames_asked(&mut gate, window),
            0,
            "Reduce Motion, draw {draw}"
        );
    }
}

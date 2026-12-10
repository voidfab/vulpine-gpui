//! The live seam in GPUI's headless test context: it asks for frames while the turn moves, none once it rests, none
//! under Reduce Motion or paused, and its node names the phase; the board draws every phase.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    div, px, size, Context, IntoElement, ParentElement, Render, Styled, TestAppContext,
    TestDispatcher, WindowHandle,
};

use vulpine_gpui_convo_panel::seam::board::{board, BoardLook};
use vulpine_gpui_convo_panel::seam::view::REST_AFTER;
use vulpine_gpui_convo_panel::seam::{Dot, FrameOpts, Hull, Phase, SeamView, Variant};

fn context() -> TestAppContext {
    let dispatcher = TestDispatcher::new(0);
    std::mem::forget(dispatcher.clone());
    TestAppContext::build(dispatcher, None)
}

fn open(cx: &mut TestAppContext, view: SeamView) -> WindowHandle<SeamView> {
    cx.open_window(size(px(200.0), px(200.0)), move |_, _| view)
}

/// One whole frame (the headless platform has no display link) and the frames the view has asked for since it opened.
fn draw(cx: &mut TestAppContext, w: WindowHandle<SeamView>) -> usize {
    w.update(cx, |_, window, cx| {
        let _ = window.draw(cx);
    })
    .unwrap();
    w.update(cx, |v, _, _| v.frames_asked()).unwrap()
}

fn step(cx: &mut TestAppContext, w: WindowHandle<SeamView>, seconds: f32) {
    for _ in 0..(seconds * 30.0) as usize {
        w.update(cx, |v, _, cx| v.advance(1.0 / 30.0, cx)).unwrap();
    }
}

#[test]
fn a_turn_moves_it_and_rest_stills_it() {
    let mut cx = context();
    let w = open(&mut cx, SeamView::new(1).with_manual_clock());
    w.update(&mut cx, |v, _, cx| v.set_phase(Phase::Speaking, cx))
        .unwrap();
    let a = draw(&mut cx, w);
    step(&mut cx, w, 0.5);
    let b = draw(&mut cx, w);
    assert!(b > a, "speaking asks for frames: {a} then {b}");
    w.update(&mut cx, |v, _, cx| v.set_phase(Phase::Idle, cx))
        .unwrap();
    step(&mut cx, w, 3.0 + REST_AFTER);
    assert!(
        !w.update(&mut cx, |v, _, _| v.needs_frame()).unwrap(),
        "settled at rest"
    );
    let rested = draw(&mut cx, w);
    assert_eq!(draw(&mut cx, w), rested, "no frame at rest");
    // a level wakes it: listening with your voice in
    w.update(&mut cx, |v, _, cx| {
        v.set_phase(Phase::Listening, cx);
        v.set_input(0.6, cx);
    })
    .unwrap();
    assert!(w.update(&mut cx, |v, _, _| v.needs_frame()).unwrap());
    // and silence while listening rests it again
    w.update(&mut cx, |v, _, cx| v.set_input(0.0, cx)).unwrap();
    step(&mut cx, w, 3.0 + REST_AFTER);
    assert!(
        !w.update(&mut cx, |v, _, _| v.needs_frame()).unwrap(),
        "a silent listen rests"
    );
}

#[test]
fn reduce_motion_and_a_pause_ask_for_no_frame() {
    let mut cx = context();
    let w = open(
        &mut cx,
        SeamView::new(2)
            .with_manual_clock()
            .with_reduced_motion(true),
    );
    w.update(&mut cx, |v, _, cx| v.set_phase(Phase::Thinking, cx))
        .unwrap();
    step(&mut cx, w, 0.2);
    assert_eq!(draw(&mut cx, w), 0, "a still under Reduce Motion");
    let thinking = w
        .update(&mut cx, |v, _, _| v.field().weights().thinking)
        .unwrap();
    assert!(
        thinking > 0.95,
        "the still is settled to the phase: {thinking}"
    );
    let p = open(&mut cx, SeamView::new(3).with_manual_clock());
    p.update(&mut cx, |v, _, cx| {
        v.set_phase(Phase::Speaking, cx);
        v.set_paused(true, cx);
    })
    .unwrap();
    assert_eq!(draw(&mut cx, p), 0, "a paused seam asks for nothing");
}

#[test]
fn the_stand_in_drives_the_knot_only_while_speaking() {
    let mut cx = context();
    let w = open(
        &mut cx,
        SeamView::new(4)
            .with_manual_clock()
            .with_stand_in_reply(true),
    );
    w.update(&mut cx, |v, _, cx| v.set_phase(Phase::Speaking, cx))
        .unwrap();
    step(&mut cx, w, 1.0);
    let (voice, reply) = w.update(&mut cx, |v, _, _| v.field().levels()).unwrap();
    assert!(
        reply > 0.2 && voice == 0.0,
        "the stand-in is the reply's: {reply}, {voice}"
    );
    w.update(&mut cx, |v, _, cx| v.set_output(Some(0.0), cx))
        .unwrap();
    step(&mut cx, w, 1.0);
    assert!(
        w.update(&mut cx, |v, _, _| v.field().levels().1).unwrap() < 0.01,
        "a given level wins"
    );
}

struct Board;

impl Render for Board {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        let look = BoardLook {
            well: gpui::rgb(0x020617),
            card: gpui::rgb(0x0f172a),
            edge: gpui::rgb(0x334155),
            text: gpui::rgb(0xe2e8f0),
            strong: gpui::rgb(0xf1f5f9),
            soft: gpui::rgb(0xcbd5e1),
            muted: gpui::rgb(0x64748b),
            accent: gpui::rgb(0xa5b4fc),
            sans: ".AppleSystemUIFont".into(),
            mono: "Menlo".into(),
            heading: 14.0,
            body: 13.0,
            small: 12.0,
            dark: true,
        };
        div()
            .size_full()
            .child(board(&look, Variant::Conduit, Hull::Knot))
    }
}

#[test]
fn the_board_lays_out_in_a_settings_window() {
    let mut cx = context();
    let w = cx.open_window(size(px(900.0), px(1400.0)), |_, _| Board);
    w.update(&mut cx, |_, window, cx| {
        let _ = window.draw(cx);
    })
    .unwrap();
}

/// The still a reduced view holds, drawn at the clock a still is drawn at.
fn still_of(cx: &mut TestAppContext, w: WindowHandle<SeamView>) -> Vec<Dot> {
    w.update(cx, |v, _, _| {
        v.field()
            .clone()
            .frame(360.0, &FrameOpts::new(Variant::Conduit, Hull::Knot, 0.6))
            .to_vec()
    })
    .unwrap()
}

#[test]
fn under_reduce_motion_a_level_never_redraws_the_still() {
    let mut cx = context();
    let w = open(
        &mut cx,
        SeamView::new(5)
            .with_manual_clock()
            .with_reduced_motion(true),
    );
    w.update(&mut cx, |v, _, cx| v.set_phase(Phase::Listening, cx))
        .unwrap();
    step(&mut cx, w, 0.1);
    let first = still_of(&mut cx, w);
    for n in 0..10 {
        w.update(&mut cx, |v, _, cx| {
            v.set_input(0.1 * n as f32, cx);
            v.set_vad(0.05 * n as f32, cx);
        })
        .unwrap();
        step(&mut cx, w, 0.1);
        draw(&mut cx, w);
    }
    assert_eq!(
        still_of(&mut cx, w),
        first,
        "ten levels later, the same still"
    );
}

#[test]
fn under_reduce_motion_the_same_phase_draws_the_same_still_whatever_came_before() {
    let mut cx = context();
    let a = open(
        &mut cx,
        SeamView::new(6)
            .with_manual_clock()
            .with_reduced_motion(true),
    );
    let b = open(
        &mut cx,
        SeamView::new(6)
            .with_manual_clock()
            .with_reduced_motion(true),
    );
    a.update(&mut cx, |v, _, cx| v.set_phase(Phase::Thinking, cx))
        .unwrap();
    step(&mut cx, a, 0.1);
    for phase in [Phase::Speaking, Phase::Listening, Phase::Thinking] {
        b.update(&mut cx, |v, _, cx| v.set_phase(phase, cx))
            .unwrap();
        step(&mut cx, b, 0.1);
    }
    assert_eq!(still_of(&mut cx, a), still_of(&mut cx, b));
}

/// One frame on the live path: the view notified (its animation frame), then drawn.
fn live_frame(cx: &mut TestAppContext, w: WindowHandle<SeamView>) -> usize {
    w.update(cx, |_, _, cx| cx.notify()).unwrap();
    draw(cx, w)
}

#[test]
fn the_live_clock_steps_the_field_each_frame_and_rests_at_rest() {
    let mut cx = context();
    let clock = Rc::new(Cell::new(Instant::now()));
    let source = clock.clone();
    let w = open(&mut cx, SeamView::new(7).with_clock(move || source.get()));
    w.update(&mut cx, |v, _, cx| v.set_phase(Phase::Thinking, cx))
        .unwrap();
    live_frame(&mut cx, w);
    let before = w
        .update(&mut cx, |v, _, _| v.field().weights().thinking)
        .unwrap();
    for _ in 0..30 {
        clock.set(clock.get() + Duration::from_millis(50));
        live_frame(&mut cx, w);
    }
    let after = w
        .update(&mut cx, |v, _, _| v.field().weights().thinking)
        .unwrap();
    assert!(
        after > before + 0.5,
        "1.5 s of frames ease the field to thinking: {before} then {after}"
    );
    // a stall of a minute is one short step, not a jump
    clock.set(clock.get() + Duration::from_secs(60));
    w.update(&mut cx, |v, _, cx| v.set_phase(Phase::Speaking, cx))
        .unwrap();
    live_frame(&mut cx, w);
    let speaking = w
        .update(&mut cx, |v, _, _| v.field().weights().speaking)
        .unwrap();
    assert!(
        speaking < 0.5,
        "one frame after the stall moved at most a tenth of a second: {speaking}"
    );
    // at rest the field settles, rests and asks for nothing more
    w.update(&mut cx, |v, _, cx| v.set_phase(Phase::Idle, cx))
        .unwrap();
    for _ in 0..120 {
        clock.set(clock.get() + Duration::from_millis(50));
        live_frame(&mut cx, w);
    }
    assert!(
        !w.update(&mut cx, |v, _, _| v.needs_frame()).unwrap(),
        "rested on the live clock"
    );
    let asked = live_frame(&mut cx, w);
    clock.set(clock.get() + Duration::from_millis(50));
    assert_eq!(live_frame(&mut cx, w), asked, "no frame asked at rest");
}

#[test]
fn the_apps_reduce_motion_stills_a_live_seam() {
    let mut cx = context();
    cx.update(|cx| cx.set_reduce_motion(true));
    let w = open(&mut cx, SeamView::new(8));
    w.update(&mut cx, |v, _, cx| v.set_phase(Phase::Speaking, cx))
        .unwrap();
    for _ in 0..5 {
        live_frame(&mut cx, w);
    }
    assert_eq!(
        draw(&mut cx, w),
        0,
        "the app's Reduce Motion: no frame asked"
    );
    let speaking = w
        .update(&mut cx, |v, _, _| v.field().weights().speaking)
        .unwrap();
    assert!(speaking > 0.95, "the still is the phase's: {speaking}");
}

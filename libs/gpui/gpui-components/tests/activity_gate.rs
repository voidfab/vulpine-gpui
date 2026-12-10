//! `vulpine_gpui_components::activity` drawn headless on Metal.
//!
//! - **Frames at rest.** A board of settled glyphs, or any board under Reduce Motion, schedules no step timer and asks no
//!   frame; a board with a working glyph schedules exactly one timer (the next 80 ms step), never a frame loop.
//! - **One clock.** A board draws one step for every glyph; a pinned step draws the same bytes each time.
//! - `activity_sheet` (ignored, run by name): the gallery still (the eleven glyphs and the mark's looks) and the fleet rows
//!   at four steps, written under `VULPINE_NATIVE_GATE_OUT` (or the test target's temp folder). Nothing here is blessed.
//! - `activity_reel` (ignored, run by name): the board moving, 30 fps, filmed by the capture kit.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;

use vulpine_gpui_components::activity::{self, clock, Activity, Beat, Mark, Status, ALL};
use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{save_png, Flow, Options, Reel, Timeline, Track};
use vulpine_gpui_gate::gate::{out_dir, Headless};

const GROUND: u32 = 0x000b_0d12;

/// A host: the eleven glyphs, the marks and four fleet rows. `fixed` pins the clock's step (a still, a reel frame);
/// without it the host reads the shared clock and keeps its beat.
struct Board {
    kinds: Vec<Activity>,
    fixed: Option<u64>,
    reduced: bool,
    beat: Beat,
}

impl Board {
    fn new(kinds: &[Activity], fixed: Option<u64>, reduced: bool) -> Board {
        Board {
            kinds: kinds.to_vec(),
            fixed,
            reduced,
            beat: Beat::default(),
        }
    }

    fn step(&self) -> u64 {
        self.fixed
            .unwrap_or_else(|| clock::step(std::time::Instant::now()))
    }

    fn moving(&self) -> bool {
        self.fixed.is_none() && self.kinds.iter().any(|a| a.moving(self.reduced))
    }
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.beat.drive(self.moving(), window, cx);
        let step = self.step();
        let mut glyphs = div().flex().flex_row().items_end().gap(px(18.));
        for (i, a) in self.kinds.iter().enumerate() {
            glyphs = glyphs.child(activity::glyph(
                ("g", i),
                a.label(),
                *a,
                step,
                self.reduced,
                28.,
            ));
        }
        let mut marks = div().flex().flex_row().gap(px(18.));
        for (i, look) in [
            Status::Working(None),
            Status::Working(Some(55)),
            Status::Waiting,
            Status::Error,
            Status::Done,
            Status::Idle,
        ]
        .into_iter()
        .enumerate()
        {
            let m = Mark::new(look, step, step);
            marks = marks.child(activity::mark(
                ("m", i),
                "Mark",
                "mark",
                m,
                self.reduced,
                activity::color(ALL[i]),
                20.,
            ));
        }
        let mut rows = div().flex().flex_col().w(px(360.));
        for (i, (host, a)) in [
            ("host 1", Activity::Thinking),
            ("host 2", Activity::Creating),
            ("host 3", Activity::Watching),
            ("host 4", Activity::NeedsYou),
        ]
        .into_iter()
        .enumerate()
        {
            rows = rows.child(activity::row(("r", i), host, a, step, self.reduced));
        }
        div()
            .size_full()
            .bg(rgb(GROUND))
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(22.))
            .font_family(theme::SANS)
            .text_size(px(13.))
            .child(glyphs)
            .child(marks)
            .child(rows)
    }
}

fn open(gate: &mut Headless, board: Board) -> (AnyWindowHandle, Entity<Board>) {
    let mut view = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · activity", 560., 330., |window, cx| {
            let v = cx.new(|_| board);
            view = Some(v.clone());
            cx.new(|cx| Root::new(v, window, cx))
        })
        .expect("the board opens headless");
    (handle.into(), view.expect("the board"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn scheduled(gate: &mut Headless, view: &Entity<Board>) -> bool {
    gate.app().update(|cx| view.read(cx).beat.scheduled())
}

#[test]
fn settled_glyphs_and_reduced_motion_schedule_nothing_and_ask_no_frame() {
    let settled: Vec<Activity> = ALL.iter().copied().filter(|a| !a.animates()).collect();
    let mut gate = support::headless();
    for (name, kinds, reduced) in [
        ("settled glyphs", settled, false),
        ("every glyph, reduce motion", ALL.to_vec(), true),
    ] {
        let (window, view) = open(&mut gate, Board::new(&kinds, None, reduced));
        for draw in 0..4 {
            gate.draw(window).expect("draws");
            assert_eq!(frames_asked(&mut gate, window), 0, "{name}: draw {draw}");
            assert!(
                !scheduled(&mut gate, &view),
                "{name}: draw {draw} set a timer"
            );
        }
    }
}

#[test]
fn a_working_glyph_schedules_one_step_timer_and_never_a_frame_loop() {
    let mut gate = support::headless();
    let (window, view) = open(&mut gate, Board::new(&ALL, None, false));
    for draw in 0..3 {
        gate.draw(window).expect("draws");
        assert_eq!(
            frames_asked(&mut gate, window),
            0,
            "draw {draw}: no frame loop"
        );
        assert!(
            scheduled(&mut gate, &view),
            "draw {draw}: the next step is timed"
        );
    }
}

#[test]
fn a_pinned_step_draws_the_same_bytes_every_time() {
    let mut gate = support::headless();
    let (window, view) = open(&mut gate, Board::new(&ALL, Some(7), false));
    gate.draw(window).expect("draws");
    let a = gate.capture(window).expect("a still");
    gate.app().update(|cx| view.update(cx, |_, cx| cx.notify()));
    gate.draw(window).expect("draws");
    let b = gate.capture(window).expect("a still");
    assert_eq!(a.as_raw(), b.as_raw(), "a pinned step draws the same bytes");
}

#[test]
#[ignore = "writes the gallery still and the fleet rows; run by name"]
fn activity_sheet() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "activity");
    let mut gate = support::headless();
    for step in [0u64, 4, 9, 14] {
        let (window, _) = open(&mut gate, Board::new(&ALL, Some(step), false));
        gate.draw(window).expect("draws");
        let still = gate.capture(window).expect("a still");
        save_png(&dir, &format!("activity-step-{step:02}.png"), &still).expect("saves");
    }
    let (window, _) = open(&mut gate, Board::new(&ALL, Some(9), true));
    gate.draw(window).expect("draws");
    let still = gate.capture(window).expect("a still");
    save_png(&dir, "activity-reduce-motion.png", &still).expect("saves");
    eprintln!("activity sheet in {}", dir.display());
}

#[test]
#[ignore = "writes the reel's frames (30 fps) for an MP4; run by name"]
fn activity_reel() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "activity-reel");
    let options = Options {
        canvas: Some((560, 330)),
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    let mut gate = support::headless();
    let (window, view) = open(&mut gate, Board::new(&ALL, Some(0), false));
    // 30 fps, one clock step is 2.4 frames: the film pins the step the clock would show at that time.
    let film = Timeline::new(30).frames("the board, 5 s", 150, Track::Rest);
    reel.record_view(&mut gate, window, &film, |gate, step| {
        let clock_step = (step.clock / clock::STEP_SECS) as u64;
        gate.app().update(|cx| {
            view.update(cx, |v, cx| {
                v.fixed = Some(clock_step);
                cx.notify();
            })
        });
        Flow::Go
    })
    .expect("films the board");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("activity reel: {frames} frames in {}", dir.display());
}

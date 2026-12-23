//! A live plan card (vulpine_gpui_components::plan_run) drawn headless on Metal.
//!
//! - **Opens whole, rests still.** A card drawn first is drawn whole, and a plan of waiting and done steps asks no
//!   frame, draw after draw.
//! - **Under way.** A step that works asks its next frame (its wedge sweeps), never under a held clock.
//! - **Taller, then back.** A new sub-step opens the card taller over its unfold; when its step finishes the card folds
//!   back to the height it had with every step shut; the card is the window's only change.
//! - **Reduce Motion.** Each change lands at once (the card at its new height on the first draw), nothing asked.
//! - `plan_run_stills` and `plan_run_reel` (ignored, by name): the stills of the sample run and the frames of two films
//!   to set side by side: today (the kit's checklist of the same steps) and new (the live plan). Nothing is blessed.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;

use vulpine_gpui_components::checklist::{self, Item, State};
use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Bounds, Context, Entity, IntoElement, ParentElement,
    Pixels, Render, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::plan_run::{self, plan, sample, RunStep, SubStep};
use vulpine_gpui_components::presence::{frames_asked, hold_clock, land_at_once};
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{
    save_png, side_by_side, Flow, LabelStyle, Options, Reel, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_motion::plan_run::Standing;

const GROUND: u32 = 0x001b_1b1c;
const W: f32 = 520.0;
const H: f32 = 420.0;
/// The card's left and top in the window, and its width.
const AT: (f32, f32) = (40.0, 40.0);
const CARD_W: f32 = W - 80.0;

static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    /// Today: the kit's checklist of the same steps.
    Checklist,
    /// New: the live plan.
    Live,
}

struct Host {
    steps: Vec<RunStep>,
    mode: Mode,
    /// The card's box as last laid out (read back by the tests).
    card: Option<Bounds<Pixels>>,
}

/// Today's reading of a plan: a checklist row a step, the state its mark says.
fn as_checklist(steps: &[RunStep]) -> Vec<Item> {
    steps
        .iter()
        .map(|s| {
            let (state, chip) = match s.mark() {
                Standing::Done => (State::Ready, "done"),
                Standing::Working => (State::Waiting, "working"),
                Standing::Waiting => (State::Waiting, "waiting"),
                Standing::Asks => (State::Needed, "asks first"),
                Standing::Stuck => (State::Failed, "stopped"),
            };
            Item::new(s.key().clone(), s.name().clone(), state).chip(chip)
        })
        .collect()
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let inner = match self.mode {
            Mode::Live => plan("plan", "The evening scene", self.steps.clone()).into_any_element(),
            Mode::Checklist => checklist::checklist(
                "plan",
                "The evening scene",
                &as_checklist(&self.steps),
                &|_| false,
                std::rc::Rc::new(|_, _, _| {}),
                std::rc::Rc::new(|_, _, _| {}),
            )
            .into_any_element(),
        };
        let host = cx.entity();
        div()
            .size_full()
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .pl(px(AT.0))
            .pt(px(AT.1))
            .child(div().w(px(CARD_W)).flex().flex_col().child(inner).child(
                vulpine_gpui_components::gpui::canvas(
                    move |bounds, _, cx| {
                        host.update(cx, |h, _| h.card = Some(bounds));
                    },
                    |_, _, _, _| {},
                ),
            ))
    }
}

fn open(gate: &mut Headless, steps: Vec<RunStep>, mode: Mode) -> (AnyWindowHandle, Entity<Host>) {
    let mut host = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · plan", W, H, |window, cx| {
            let v = cx.new(|_| Host {
                steps,
                mode,
                card: None,
            });
            host = Some(v.clone());
            cx.new(|cx| Root::new(v, window, cx))
        })
        .expect("opens headless");
    (handle.into(), host.expect("the host"))
}

fn set(gate: &mut Headless, host: &Entity<Host>, steps: Vec<RunStep>) {
    gate.app().update(|cx| {
        host.update(cx, |h, cx| {
            h.steps = steps;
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

/// The card's height: the canvas under it sits at the card's foot.
fn card_foot(gate: &mut Headless, host: &Entity<Host>) -> f32 {
    gate.app()
        .update(|cx| host.read(cx).card)
        .map(|b| f32::from(b.origin.y) - AT.1)
        .expect("laid out")
}

fn settled() -> Vec<RunStep> {
    vec![
        RunStep::new("a", "Read the room's sensors", Standing::Done).secs(3),
        RunStep::new("b", "Compare with yesterday", Standing::Waiting),
        RunStep::new("c", "Turn the scene on", Standing::Asks).badge("Asks first"),
    ]
}

fn working(lines: Vec<SubStep>) -> Vec<RunStep> {
    vec![
        RunStep::new("a", "Read the room's sensors", Standing::Done).secs(3),
        RunStep::new("b", "Compare with yesterday", Standing::Working)
            .secs(1)
            .lines(lines),
        RunStep::new("c", "Turn the scene on", Standing::Asks).badge("Asks first"),
    ]
}

#[test]
fn a_card_opens_whole_and_a_settled_plan_asks_no_frame() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    hold_clock(None);
    let (window, host) = open(&mut gate, settled(), Mode::Live);
    for draw in 0..3 {
        gate.draw(window).expect("draws");
        assert_eq!(asked_next(&mut gate, window), 0, "at rest, draw {draw}");
    }
    let foot = card_foot(&mut gate, &host);
    assert_eq!(
        foot,
        2.0 * plan_run::PAD.1 + 3.0 * plan_run::STEP_H,
        "three shut steps"
    );
}

#[test]
fn a_working_step_asks_its_next_frame_but_not_under_a_held_clock() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    hold_clock(None);
    let (window, host) = open(&mut gate, settled(), Mode::Live);
    gate.draw(window).expect("draws");
    let _ = asked_next(&mut gate, window);
    set(
        &mut gate,
        &host,
        working(vec![SubStep::doing("m", "Matching the hours")]),
    );
    gate.draw(window).expect("draws");
    assert!(
        asked_next(&mut gate, window) > 0,
        "a step under way asks its next frame"
    );
    hold_clock(Some(5.0));
    let _ = asked_next(&mut gate, window);
    draw_at(&mut gate, window, &host, 5.0);
    draw_at(&mut gate, window, &host, 5.1);
    assert_eq!(
        asked_next(&mut gate, window),
        0,
        "a held clock asks no frame"
    );
    hold_clock(None);
}

#[test]
fn a_new_sub_step_opens_the_card_and_a_finished_step_folds_it_back() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let start = 20.0;
    // The clock is held from the first draw, so nothing the card asks waits in the window's queue.
    hold_clock(Some(start));
    let (window, host) = open(&mut gate, working(vec![]), Mode::Live);
    draw_at(&mut gate, window, &host, start);
    let _ = asked_next(&mut gate, window);
    let shut = card_foot(&mut gate, &host);
    hold_clock(Some(start + 1.0));
    set(
        &mut gate,
        &host,
        working(vec![SubStep::doing("m", "Matching the hours")]),
    );
    draw_at(&mut gate, window, &host, start + 1.0);
    assert_eq!(
        card_foot(&mut gate, &host),
        shut,
        "a new sub-step starts shut"
    );
    draw_at(&mut gate, window, &host, start + 1.0 + 0.17);
    let mid = card_foot(&mut gate, &host);
    assert!(mid > shut, "half way it is opening: {mid} over {shut}");
    draw_at(&mut gate, window, &host, start + 2.0);
    let open = card_foot(&mut gate, &host);
    assert_eq!(
        open,
        shut + plan_run::LINE_H + 2.0 * plan_run::LINES_PAD,
        "open: one row and its room"
    );
    assert!(open > mid);
    let mut done = working(vec![
        SubStep::doing("m", "Matching the hours").done("Matched 24 hours")
    ]);
    done[1] = RunStep::new("b", "Compare with yesterday", Standing::Done)
        .secs(2)
        .lines(vec![
            SubStep::doing("m", "Matching the hours").done("Matched 24 hours")
        ]);
    hold_clock(Some(start + 3.0));
    set(&mut gate, &host, done);
    draw_at(&mut gate, window, &host, start + 3.0 + 0.1);
    let folding = card_foot(&mut gate, &host);
    assert!(folding < open && folding > shut, "folding: {folding}");
    draw_at(&mut gate, window, &host, start + 4.0);
    assert_eq!(card_foot(&mut gate, &host), shut, "folded back");
    assert_eq!(asked_next(&mut gate, window), 0, "and at rest");
    hold_clock(None);
}

#[test]
fn under_reduce_motion_each_change_lands_at_once() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(true);
    hold_clock(None);
    let (window, host) = open(&mut gate, working(vec![]), Mode::Live);
    gate.draw(window).expect("draws");
    let shut = card_foot(&mut gate, &host);
    let before = frames_asked();
    set(
        &mut gate,
        &host,
        working(vec![SubStep::doing("m", "Matching the hours")]),
    );
    gate.draw(window).expect("draws");
    assert_eq!(
        card_foot(&mut gate, &host),
        shut + plan_run::LINE_H + 2.0 * plan_run::LINES_PAD,
        "open at once"
    );
    assert_eq!(
        frames_asked(),
        before,
        "nothing asked, even with a step under way"
    );
    land_at_once(false);
}

#[test]
fn the_sample_runs_its_steps_in_order_and_ends_asking_first() {
    let at = |t: f64| -> Vec<Standing> { sample::sample(t).iter().map(RunStep::mark).collect() };
    assert!(at(0.0)[..4].iter().all(|m| *m == Standing::Waiting));
    assert_eq!(at(sample::LEAD_IN + 0.1)[0], Standing::Working);
    let end = at(sample::length() + 1.0);
    assert!(end[..4].iter().all(|m| *m == Standing::Done), "{end:?}");
    // At its end exactly (a host under Reduce Motion draws it there), the last step is done too.
    let held = at(sample::length());
    assert!(held[..4].iter().all(|m| *m == Standing::Done), "{held:?}");
    assert_eq!(end[4], Standing::Asks);
    // Every working moment has at most one sub-step still doing.
    let mut t = 0.0;
    while t < sample::length() {
        for step in sample::sample(t) {
            let doing = step.line_count() - step.finished_count();
            assert!(doing <= 1, "{t}: {doing} sub-steps doing at once");
        }
        t += 0.05;
    }
}

/// The film's moments: the sample's length and a held end.
const FPS: u32 = 60;

fn film(gate: &mut Headless, mode: Mode, dir: &Path) {
    let (window, host) = open(gate, sample::sample(0.0), mode);
    let total = sample::length() + 1.6;
    let frames = (total * f64::from(FPS)) as usize;
    let timeline = Timeline::new(FPS).frames(
        match mode {
            Mode::Checklist => "today: a checklist",
            Mode::Live => "new: a live plan",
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
        set(gate, &host, sample::sample(step.clock));
        Flow::Go
    })
    .expect("films");
    reel.finish().expect("its index");
    hold_clock(None);
}

#[test]
#[ignore = "writes the today | new films' frames; run by name"]
fn plan_run_reel() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let root = out_dir(
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
        "plan-run",
    );
    film(&mut gate, Mode::Checklist, &root.join("today"));
    film(&mut gate, Mode::Live, &root.join("new"));
}

#[test]
#[ignore = "writes the stills; run by name"]
fn plan_run_stills() {
    let _serial = serial();
    let mut gate = support::headless();
    land_at_once(false);
    let root = out_dir(
        std::path::Path::new(env!("CARGO_TARGET_TMPDIR")),
        "plan-run",
    );
    std::fs::create_dir_all(&root).expect("a folder");
    let mut shots = Vec::new();
    for (name, t) in [
        ("start", 0.0),
        ("first", 1.6),
        ("third", 7.6),
        ("asks", 30.0),
    ] {
        let pair: Vec<_> = [Mode::Checklist, Mode::Live]
            .into_iter()
            .map(|mode| {
                let (window, host) = open(&mut gate, sample::sample(t), mode);
                draw_at(&mut gate, window, &host, 200.0);
                gate.capture(window).expect("a still")
            })
            .collect();
        let both = side_by_side(
            &[("today", &pair[0]), ("new", &pair[1])],
            24,
            [0x1b, 0x1b, 0x1c, 0xff],
            LabelStyle::default(),
        );
        save_png(&root, &format!("plan-run-{name}.png"), &both).expect("saved");
        shots.push(name);
    }
    hold_clock(None);
    eprintln!("plan_run: stills {shots:?} in {}", root.display());
}

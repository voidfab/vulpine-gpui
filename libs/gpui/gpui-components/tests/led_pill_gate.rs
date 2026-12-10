//! The LED matrix and its status pill (vulpine_gpui_components::activity::{led, pill}) drawn headless on Metal.
//!
//! - **Frames at rest.** A tour that has not played, or any tour under Reduce Motion, schedules no step timer and asks
//!   no frame; a playing tour schedules exactly one timer (the next 80 ms step), never a frame loop.
//! - **One picture per step.** A pinned step of the play draws the same bytes every time.
//! - `led_sheet` (ignored, by name): the stills: the eleven activities as today's pixel glyphs beside the LED
//!   matrix (today | new), the six ways of saying thinking, the pill at each stop and halfway through a change.
//! - `led_reels` (ignored, by name): the frames of two films to set side by side: today (the pixel row stepping through
//!   the same six states) and new (the LED pill's tour), 30 fps. Nothing here is blessed.

#[path = "support/headless.rs"]
mod support;

use std::path::Path;

use vulpine_gpui_components::activity::led::THINKING;
use vulpine_gpui_components::activity::pill::{self, Tour, TourView};
use vulpine_gpui_components::activity::{self, Activity, ALL};
use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{
    self, save_png, Flow, LabelStyle, Options, Reel, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};

const GROUND: u32 = 0x0007_0709;
const W: f32 = 520.0;
const H: f32 = 150.0;

/// The today half of the films: the kit's pixel row walking the same six states the tour does.
const TODAY: [Activity; 6] = [
    Activity::Thinking,
    Activity::Reading,
    Activity::Debugging,
    Activity::Analyzing,
    Activity::Creating,
    Activity::Done,
];

/// A host for one picture: the pill's tour (a view), or the today row at a fixed step of the same play.
enum Show {
    Tour(Entity<TourView>),
    Today(u64),
    Sheet(u64),
}

struct Host {
    show: Show,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let stage = div()
            .size_full()
            .bg(rgb(GROUND))
            .flex()
            .items_center()
            .justify_center()
            .font_family(theme::SANS);
        match &self.show {
            Show::Tour(view) => stage.child(view.clone()),
            Show::Today(play) => {
                let dwell = Tour::sample().dwell;
                let index = (*play / dwell).min(TODAY.len() as u64 - 1) as usize;
                stage.child(div().w(px(360.0)).child(activity::row_sized(
                    "today",
                    "Agent",
                    TODAY[index],
                    *play,
                    false,
                    2.0,
                )))
            }
            Show::Sheet(step) => stage.child(sheet(*step)),
        }
    }
}

/// The eleven activities, pixel above LED, the six ways of thinking, at clock step `step`.
fn sheet(step: u64) -> vulpine_gpui_components::gpui::Div {
    let mut pixel = div().flex().flex_row().gap(px(14.0));
    let mut leds = div().flex().flex_row().gap(px(14.0));
    for a in ALL {
        pixel = pixel.child(activity::decor(a, step, false, 24.0));
        leds = leds.child(pill::decor_for(a, step, false, 24.0));
    }
    let mut ways = div().flex().flex_row().gap(px(14.0));
    for p in THINKING {
        ways = ways.child(pill::decor(
            p,
            activity::color(Activity::Thinking),
            step,
            false,
            36.0,
        ));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(18.0))
        .child(pixel)
        .child(leds)
        .child(ways)
}

fn open(gate: &mut Headless, show: Show, w: f32, h: f32) -> (AnyWindowHandle, Entity<Host>) {
    let mut host = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · led pill", w, h, |window, cx| {
            let v = cx.new(|_| Host { show });
            host = Some(v.clone());
            cx.new(|cx| Root::new(v, window, cx))
        })
        .expect("opens headless");
    (handle.into(), host.expect("the host"))
}

fn tour_view(gate: &mut Headless, make: impl FnOnce(TourView) -> TourView) -> Entity<TourView> {
    gate.app()
        .update(|cx| cx.new(|_| make(TourView::new(Tour::sample(), "led-tour", "Status light"))))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn scheduled(gate: &mut Headless, view: &Entity<TourView>) -> bool {
    gate.app().update(|cx| view.read(cx).scheduled())
}

#[test]
fn a_still_or_reduced_tour_schedules_nothing_and_asks_no_frame() {
    let mut gate = support::headless();
    let cases: [(&str, fn(TourView) -> TourView); 2] = [
        ("never played", |v| v),
        ("played under reduce motion", |mut v| {
            v.set_reduced(true);
            v.playing()
        }),
    ];
    for (name, make) in cases {
        let view = tour_view(&mut gate, make);
        let (window, _) = open(&mut gate, Show::Tour(view.clone()), W, H);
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
fn a_playing_tour_schedules_one_step_timer_and_never_a_frame_loop() {
    let mut gate = support::headless();
    let view = tour_view(&mut gate, TourView::playing);
    let (window, _) = open(&mut gate, Show::Tour(view.clone()), W, H);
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
fn a_pinned_step_of_the_play_draws_the_same_bytes_every_time() {
    let mut gate = support::headless();
    let view = tour_view(&mut gate, |mut v| {
        v.fixed = Some(27);
        v
    });
    let (window, _) = open(&mut gate, Show::Tour(view.clone()), W, H);
    gate.draw(window).expect("draws");
    let a = gate.capture(window).expect("a still");
    gate.app().update(|cx| view.update(cx, |_, cx| cx.notify()));
    gate.draw(window).expect("draws");
    let b = gate.capture(window).expect("a still");
    assert_eq!(a.as_raw(), b.as_raw(), "a pinned step draws the same bytes");
}

/// The pill is one Status node (its words the value); its per-letter words, the unseen copy that sizes them and the
/// LEDs read back as nothing, mid-crossfade too (both lines drawn).
#[test]
fn a_pill_reads_back_as_one_status_and_no_text() {
    let mut gate = support::headless();
    let tour = Tour::sample();
    let mid = tour.dwell * 3 + 2;
    let view = tour_view(&mut gate, |mut v| {
        v.fixed = Some(mid);
        v
    });
    let (window, _) = open(&mut gate, Show::Tour(view), W, H);
    gate.draw(window).expect("draws");
    let tree = gate.tree(window).expect("the tree");
    let status = tree.one("Status", "Status light").expect("the pill's node");
    assert_eq!(status.value.as_deref(), Some("Sorting"));
    let words: Vec<String> = tour.stops.iter().map(|s| s.label.to_string()).collect();
    let spoken: Vec<(String, Option<String>)> = tree
        .names()
        .into_values()
        .filter(|(role, label)| {
            role == "Label"
                || label
                    .as_deref()
                    .is_some_and(|l| l.chars().count() == 1 || words.iter().any(|w| w == l))
        })
        .collect();
    assert!(
        spoken.is_empty(),
        "the pill's drawing reads back as text: {spoken:?}"
    );
}

#[test]
#[ignore = "writes the LED stills; run by name"]
fn led_sheet() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "led-pill");
    let mut gate = support::headless();
    for step in [4u64, 13] {
        let (window, _) = open(&mut gate, Show::Sheet(step), 560.0, 220.0);
        gate.draw(window).expect("draws");
        let still = gate.capture(window).expect("a still");
        save_png(&dir, &format!("led-sheet-step-{step:02}.png"), &still).expect("saves");
    }
    let tour = Tour::sample();
    for (i, stop) in tour.stops.iter().enumerate() {
        let play = i as u64 * tour.dwell + 12;
        let view = tour_view(&mut gate, |mut v| {
            v.fixed = Some(play);
            v
        });
        let (window, _) = open(&mut gate, Show::Tour(view), W, H);
        gate.draw(window).expect("draws");
        let new = gate.capture(window).expect("a still");
        let (window, _) = open(&mut gate, Show::Today(play), W, H);
        gate.draw(window).expect("draws");
        let today = gate.capture(window).expect("a still");
        let pair = capture::side_by_side(
            &[("today", &today), ("new", &new)],
            16,
            capture::GROUND,
            LabelStyle::default(),
        );
        let name = stop.label.to_lowercase();
        save_png(&dir, &format!("led-pill-{i}-{name}.png"), &new).expect("saves");
        save_png(&dir, &format!("pair-{i}-{name}.png"), &pair).expect("saves");
    }
    let halfway = tour.dwell * 3 + 2;
    let view = tour_view(&mut gate, |mut v| {
        v.fixed = Some(halfway);
        v
    });
    let (window, _) = open(&mut gate, Show::Tour(view), W, H);
    gate.draw(window).expect("draws");
    let still = gate.capture(window).expect("a still");
    save_png(&dir, "led-pill-crossfade.png", &still).expect("saves");
    let reduced = tour_view(&mut gate, |mut v| {
        v.set_reduced(true);
        v.playing()
    });
    let (window, _) = open(&mut gate, Show::Tour(reduced), W, H);
    gate.draw(window).expect("draws");
    let still = gate.capture(window).expect("a still");
    save_png(&dir, "led-pill-reduce-motion.png", &still).expect("saves");
    eprintln!("led sheet in {}", dir.display());
}

/// One film of the play: `today` the pixel row, else the pill, 30 fps over the whole tour and a second held.
fn film(name: &str, today: bool) {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name);
    let options = Options {
        canvas: None,
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    let mut gate = support::headless();
    let tour = Tour::sample();
    let view = tour_view(&mut gate, |mut v| {
        v.fixed = Some(0);
        v
    });
    let show = if today {
        Show::Today(0)
    } else {
        Show::Tour(view.clone())
    };
    let (window, host) = open(&mut gate, show, W, H);
    let steps = tour.length() + 13;
    let frames = (steps as f64 * 0.08 * 30.0) as usize;
    let timeline = Timeline::new(30).frames("the tour", frames, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let play = (step.clock / activity::clock::STEP_SECS) as u64;
        gate.app().update(|cx| {
            if today {
                host.update(cx, |h, cx| {
                    h.show = Show::Today(play);
                    cx.notify();
                });
            } else {
                view.update(cx, |v, cx| {
                    v.fixed = Some(play);
                    cx.notify();
                });
            }
        });
        Flow::Go
    })
    .expect("films");
    let n = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("{name}: {n} frames in {}", dir.display());
}

#[test]
#[ignore = "writes the today and new reels' frames (30 fps); run by name"]
fn led_reels() {
    film("led-reel-today", true);
    film("led-reel-new", false);
}

//! The live turn charts (`chart::{live, strip, trend, meter, waterfall, diag, replay, flow}`) drawn headless on Metal
//! through their sample page, `chart::live_turn::LiveTurn`, on a fixed clock the test moves.
//!
//! - **Frames only while a turn runs.** A turn asks frames (the tip glides, the meter moves, the replay walks the legs,
//!   the lanes flow) and then rests: three draws ask none. Under Reduce Motion a turn lands at once and asks none.
//! - **The unmeasured leg.** The third fixture turn has no tool round: the waterfall says so in its words and its
//!   accessible value ("1 not measured").
//! - `live_turn_stills` and `live_turn_reel` (ignored, by name): stills (at rest, mid-turn, the spike turn) and a film
//!   of several turns, the spike among them. Nothing is blessed.

mod common;

use std::path::Path;
use std::time::Duration;

use vulpine_gpui_charts::chart::foundations::PageTime;
use vulpine_gpui_charts::chart::live_turn::{LiveTurn, SIZE, TURN};
use vulpine_gpui_components::gpui::{AnyWindowHandle, AppContext, Entity, WindowHandle};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_gate::capture::{save_png, Flow, Options, Reel, Timeline, Track};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_looks::paint::PaintMode;

const FRAME: Duration = Duration::from_millis(16);

fn open(gate: &mut Headless, reduce: bool) -> (AnyWindowHandle, Entity<LiveTurn>) {
    let mut kept = None;
    let handle: WindowHandle<Root> = gate
        .open(
            "vulpine · live turn charts",
            SIZE.0,
            SIZE.1,
            |window, cx| {
                let page =
                    cx.new(|_| LiveTurn::new(PaintMode::Flat, PageTime::Pinned).reduced(reduce));
                kept = Some(page.clone());
                cx.new(|cx| Root::new(page, window, cx))
            },
        )
        .expect("the page opens headless");
    let window = handle.into();
    gate.draw(window).unwrap();
    (window, kept.expect("the page"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

/// Moves the page's clock on by `dt` and draws.
fn tick(gate: &mut Headless, window: AnyWindowHandle, page: &Entity<LiveTurn>, dt: Duration) {
    gate.app().update(|cx| {
        page.update(cx, |p, cx| {
            p.advance(dt);
            cx.notify();
        })
    });
    gate.draw(window).unwrap();
}

/// Draws frame by frame for `ms` of the page's clock (one long step would be cut to the clock's cap, as a stall is).
fn run_for(gate: &mut Headless, window: AnyWindowHandle, page: &Entity<LiveTurn>, ms: u64) {
    let frames = ms.div_ceil(FRAME.as_millis() as u64);
    for _ in 0..frames {
        tick(gate, window, page, FRAME);
    }
}

fn play(gate: &mut Headless, window: AnyWindowHandle, page: &Entity<LiveTurn>) {
    gate.app().update(|cx| {
        page.update(cx, |p, cx| {
            p.play_turn();
            cx.notify();
        })
    });
    gate.draw(window).unwrap();
}

fn run_to_rest(gate: &mut Headless, window: AnyWindowHandle, page: &Entity<LiveTurn>) -> usize {
    let mut frames = 0;
    while gate.app().read_entity(page, |p, _| p.moving()) {
        tick(gate, window, page, FRAME);
        frames += 1;
        assert!(frames < 400, "the page never rests");
    }
    frames
}

fn resting(gate: &mut Headless, window: AnyWindowHandle, what: &str) {
    let _ = frames_asked(gate, window);
    for draw in 0..3 {
        gate.draw(window).unwrap();
        assert_eq!(frames_asked(gate, window), 0, "{what}, draw {draw}");
    }
}

fn says(gate: &mut Headless, window: AnyWindowHandle, name: &str) -> String {
    gate.tree(window)
        .expect("the tree")
        .one("Image", name)
        .unwrap_or_else(|e| panic!("the {name} chart: {e:?}"))
        .value
        .clone()
        .unwrap_or_default()
}

#[test]
fn a_turn_asks_frames_only_while_it_runs_then_rests() {
    let mut gate = common::kit_headless();
    let (window, page) = open(&mut gate, false);
    resting(&mut gate, window, "the first turn is shown at rest");
    play(&mut gate, window, &page);
    tick(&mut gate, window, &page, FRAME);
    assert!(frames_asked(&mut gate, window) > 0, "a turn moves");
    let frames = run_to_rest(&mut gate, window, &page);
    let turn_frames = (TURN.as_millis() / FRAME.as_millis()) as usize;
    assert!(
        frames >= turn_frames / 2,
        "the turn plays out, not a jump: {frames} frames"
    );
    resting(&mut gate, window, "after the turn");
    // A second turn moves again and rests again.
    play(&mut gate, window, &page);
    tick(&mut gate, window, &page, FRAME);
    assert!(frames_asked(&mut gate, window) > 0, "the next turn moves");
    run_to_rest(&mut gate, window, &page);
    resting(&mut gate, window, "after the second turn");
}

#[test]
fn reduce_motion_lands_a_turn_at_once() {
    let mut gate = common::kit_headless();
    let (window, page) = open(&mut gate, true);
    resting(&mut gate, window, "the first turn at rest");
    play(&mut gate, window, &page);
    resting(&mut gate, window, "a turn lands at once");
    assert_eq!(gate.app().read_entity(&page, |p, _| p.turn()), 1);
}

#[test]
fn the_waterfall_names_the_unmeasured_leg() {
    let mut gate = common::kit_headless();
    let (window, page) = open(&mut gate, true);
    let whole = says(&mut gate, window, "Turn waterfall");
    assert!(!whole.contains("not measured"), "{whole:?}");
    play(&mut gate, window, &page);
    play(&mut gate, window, &page);
    let gap = says(&mut gate, window, "Turn waterfall");
    assert!(gap.contains("1 not measured"), "{gap:?}");
    let line = says(&mut gate, window, "First text, live");
    assert!(!line.is_empty(), "the live line says its reading");
}

// ------------------------------------------------------------------------------------------ the pictures

fn dir(name: &str) -> std::path::PathBuf {
    out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name)
}

/// Compare the moving light with the actual rounded fill, not with the
/// larger groove. The end of the wait is inside the plot, not at its edge.
#[test]
fn director_intervals_no_light_escapes_the_first_text_bar() {
    use vulpine_gpui_charts::intervals::{TimingPalette, TimingStyle, WaitTrace};
    use vulpine_gpui_components::gpui::{
        div, rgb, Context, IntoElement, ParentElement, Render, Styled, Window,
    };
    struct Trace(f32);
    impl Render for Trace {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let trace = WaitTrace::new(&["First text"], &[(120, 1240)], 1650, Some(0)).unwrap();
            let style = TimingStyle::new(TimingPalette {
                text: rgb(0xffffff),
                secondary: rgb(0xc6d2e2),
                track: rgb(0x374152),
                data: rgb(0x67cadb),
                pin: rgb(0xf6a05d),
            });
            div().size_full().bg(rgb(0x101626)).child(trace.view(
                "trace",
                "Reply stages",
                style,
                1.,
                Some(self.0),
            ))
        }
    }
    let mut gate = common::kit_headless();
    for width in [280, 760] {
        let mut draw = |step: u32| {
            let window = gate
                .open("Scan", width as f32, 58., |_, cx| {
                    cx.new(|_| Trace(step as f32 / 100.))
                })
                .unwrap()
                .into();
            gate.draw(window).unwrap();
            let image = gate.capture(window).unwrap();
            save_png(
                &dir("wait-scan"),
                &format!("trace-{width}-{step}.png"),
                &image,
            )
            .unwrap();
            image
        };
        // The reading stays lit even at zero. Only the moving stroke changes.
        let base = draw(0);
        for step in [2, 50, 98, 100] {
            let frame = draw(step);
            let mut lit = 0;
            let mut outside = 0;
            for (before, after) in base.pixels().zip(frame.pixels()) {
                if before != after {
                    lit += 1;
                    if before[0] <= before[1] || before[1] <= before[2] {
                        outside += 1;
                    }
                }
            }
            assert_eq!(
                outside, 0,
                "{width} pt, {step}%: light outside the measured bar"
            );
            if step >= 50 {
                assert!(lit > 10, "the light disappeared");
            }
        }
    }
}

/// In a narrow transcript the first table can scroll above the viewport.
/// The pin's number must still be visible below the comparison, and must
/// not be mistaken for the maximum printed above the chart.
#[test]
fn director_intervals_the_lower_axis_keeps_the_pinned_measurement() {
    use vulpine_gpui_charts::intervals::{PinnedHistory, TimingPalette, TimingStyle};
    use vulpine_gpui_components::gpui::{
        div, rgb, Context, IntoElement, ParentElement, Render, Styled, Window,
    };

    struct History(PinnedHistory);
    impl Render for History {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let style = TimingStyle::new(TimingPalette {
                text: rgb(0xfdfcfb),
                secondary: rgb(0xc6d2e2),
                track: rgb(0x374152),
                data: rgb(0x67cadb),
                pin: rgb(0xf6a05d),
            });
            div().size_full().bg(rgb(0x101626)).child(self.0.view(
                "history",
                "Earlier replies",
                style,
                1.,
            ))
        }
    }
    let mut gate = common::kit_headless();
    let mut draw = |pin| {
        let history = PinnedHistory::new(pin, &[2200, 700, 1100]).unwrap();
        let window = gate
            .open("History", 252., 132., |_, cx| cx.new(|_| History(history)))
            .unwrap()
            .into();
        gate.draw(window).unwrap();
        let text = says(&mut gate, window, "Earlier replies");
        assert!(text.contains(&format!("This reply: {pin} ms")));
        let image = gate.capture(window).unwrap();
        save_png(&dir("pinned-history"), &format!("pin-{pin}.png"), &image).unwrap();
        assert_eq!(frames_asked(&mut gate, window), 0);
        image
    };
    let first = draw(1650);
    let later = draw(1999);
    let changes = |top, bottom| {
        first
            .enumerate_pixels()
            .filter(|(x, y, pixel)| {
                *x > first.width() / 2
                    && (top..bottom).contains(&(y * 132 / first.height()))
                    && *pixel != later.get_pixel(*x, *y)
            })
            .count()
    };
    assert_eq!(changes(0, 16), 0, "the reference scale moved");
    assert!(
        changes(114, 132) > 10,
        "the pin lost its number below the plot"
    );
}

/// The production Fleet fixture has fewer than 24 nodes. Exercise the seeded
/// layout separately, keeping the same routed path through all three views.
#[test]
#[ignore = "writes three views of the seeded fleet; run by name"]
fn fleet_24_stills() {
    use vulpine_gpui_charts::chart::chart;
    use vulpine_gpui_charts::chart::plexus::{Plexus, PlexusChart, PlexusColors, PlexusNode};
    use vulpine_gpui_charts::chart::Chart;
    use vulpine_gpui_components::gpui::{
        div, rgb, Context, IntoElement, ParentElement, Render, Styled, Window,
    };
    use vulpine_gpui_components::look::Figure;

    struct Sky(PlexusChart);
    impl Render for Sky {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().bg(rgb(0x101626)).child(
                chart(
                    "fleet",
                    "Fleet",
                    "24 nodes. Gateway to host 3 to agent 7.",
                    PaintMode::Flat,
                    self.0.clone(),
                )
                .size_full(),
            )
        }
    }

    let mut nodes = vec![PlexusNode::new("Gateway", 1.)];
    let mut edges = Vec::new();
    for host in 1..=4 {
        edges.push((0, host));
        nodes.push(PlexusNode::new(format!("H{host}"), 0.67));
    }
    for agent in 1..=19 {
        edges.push((1 + (agent - 1) % 4, agent + 4));
        nodes.push(PlexusNode::new(format!("Agent {agent}"), 0.3));
    }
    let mut plexus = Plexus::new(nodes, edges, 42);
    plexus.layout(55);
    plexus.light(&[0, 3, 11]);
    let mut gate = common::kit_headless();
    let mut previous = None;
    for (index, yaw) in [-0.72, 0., 0.72].into_iter().enumerate() {
        let view = PlexusChart {
            plexus: plexus.clone(),
            yaw,
            colors: PlexusColors {
                muted: rgb(0x75beff),
                text: rgb(0xe1edff),
                primary: rgb(0xff862e),
            },
        };
        let shapes = view.shapes(PaintMode::Flat, 480., 360.);
        assert_eq!(
            shapes
                .iter()
                .filter(|s| matches!(s, Figure::Text { .. }))
                .count(),
            5,
            "all four hosts and the gateway at yaw {yaw}"
        );
        let window = gate
            .open("Fleet", 480., 360., |_, cx| cx.new(|_| Sky(view)))
            .unwrap()
            .into();
        gate.draw(window).unwrap();
        let image = gate.capture(window).unwrap();
        assert!(previous.as_ref() != Some(&image), "yaw must move the sky");
        assert!(
            image.pixels().any(|p| p[0] > 180 && p[2] < 110),
            "missing path"
        );
        assert_eq!(frames_asked(&mut gate, window), 0);
        save_png(&dir("fleet-24"), &format!("yaw-{index}.png"), &image).unwrap();
        previous = Some(image);
    }
}

#[test]
#[ignore = "writes stills; run by name"]
fn live_turn_stills() {
    let dir = dir("live-turn-stills");
    let mut gate = common::kit_headless();
    let (window, page) = open(&mut gate, false);
    save_png(&dir, "at-rest.png", &gate.capture(window).unwrap()).unwrap();
    play(&mut gate, window, &page);
    run_for(&mut gate, window, &page, 600);
    save_png(&dir, "mid-turn.png", &gate.capture(window).unwrap()).unwrap();
    run_to_rest(&mut gate, window, &page);
    // Turns 2 to 4 (the second has no tool round), then the spike, turn 5, mid-turn.
    for _ in 0..3 {
        play(&mut gate, window, &page);
        run_to_rest(&mut gate, window, &page);
        if gate.app().read_entity(&page, |p, _| p.turn()) == 2 {
            save_png(&dir, "unmeasured-leg.png", &gate.capture(window).unwrap()).unwrap();
        }
    }
    play(&mut gate, window, &page);
    run_for(&mut gate, window, &page, 700);
    save_png(&dir, "spike-turn.png", &gate.capture(window).unwrap()).unwrap();
    run_to_rest(&mut gate, window, &page);
    save_png(&dir, "spike-at-rest.png", &gate.capture(window).unwrap()).unwrap();
    eprintln!("live turn stills: {}", dir.display());
}

#[test]
#[ignore = "writes a film; run by name"]
fn live_turn_reel() {
    let dir = dir("live-turn-reel");
    let mut reel = Reel::create(&dir, Options::default()).expect("the reel folder");
    let mut gate = common::kit_headless();
    let (window, page) = open(&mut gate, false);
    let mut film = Timeline::new(30);
    for k in 1..=6 {
        film = film.frames(
            match k {
                2 => "a turn with no tool round",
                5 => "the spike turn",
                _ => "a turn",
            },
            60,
            Track::Rest,
        );
    }
    film = film.frames("at rest", 15, Track::Rest);
    reel.record_view(&mut gate, window, &film, |gate, step| {
        let dt = Duration::from_secs_f32(step.dt);
        if step.local == 0 && step.segment != "at rest" {
            play(gate, window, &page);
        }
        tick(gate, window, &page, dt);
        Flow::Go
    })
    .expect("films the page");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("live turn reel: {frames} frames in {}", dir.display());
}

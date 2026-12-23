//! `vulpine_gpui_charts::dashboard_grid` drawn headless. At rest it asks for no frame; a press of a card's Move later
//! button reorders the cards, the moved cards glide (frames asked) and then rest (none asked); under Reduce Motion the
//! same press lands at once and asks none; the cards enter in a character and rest after. No golden frames.
//! `dashboard_grid_reel` (ignored, by name) films one card run entering in each of the three characters, then a
//! rearrange, on the capture kit (feature `capture`).

mod common;

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use vulpine_gpui_charts::dashboard_grid::{
    dashboard_grid, DashboardLayout, GridCard, GridInk, GridMotion, GridOptions, GridState,
};
use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{Flow, Options, Reel, RgbaImage, Timeline, Track};
use vulpine_gpui_gate::gate::rates::{compare, differ, moment};
use vulpine_gpui_gate::gate::{out_dir, Headless};
use vulpine_gpui_motion::character::Character;

const FRAME: f64 = 1. / 60.;
const GROUND: u32 = 0x000b_0d12;
const CARDS: [(&str, &str, u32); 4] = [
    ("budget", "Turn budget", 0x00ff_7a3d),
    ("legs", "Steps of a turn", 0x009f_f3ff),
    ("gateway", "Gateway", 0x00a5_b4fc),
    ("fleet", "Fleet", 0x0086_efac),
];

/// The grid on its ground, on a clock the test moves.
struct Stage {
    state: Entity<GridState>,
    clock: Rc<Cell<f64>>,
    rearrange: bool,
}

fn card(title: &'static str, ink: u32) -> vulpine_gpui_components::gpui::AnyElement {
    let bars = [0.4f32, 0.7, 0.55, 0.9, 0.35, 0.6];
    div()
        .h(px(150.))
        .rounded(px(10.))
        .bg(rgb(theme::SLATE_850))
        .border_1()
        .border_color(rgb(theme::SLATE_700))
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .text_color(rgb(theme::SLATE_200))
        .child(title)
        .child(
            div()
                .flex_1()
                .flex()
                .flex_row()
                .items_end()
                .gap(px(6.))
                .children(
                    bars.iter()
                        .map(|h| div().w(px(14.)).h(px(80. * h)).rounded(px(3.)).bg(rgb(ink))),
                ),
        )
        .into_any_element()
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let clock = self.clock.clone();
        let cards = CARDS
            .iter()
            .map(|(key, title, ink)| GridCard {
                key,
                label: (*title).into(),
                body: card(title, *ink),
            })
            .collect();
        let options = GridOptions {
            now: self.clock.get(),
            clock: Rc::new(move || clock.get()),
            rearrange: self.rearrange,
            basis: 180.,
            gap: 12.,
            ink: GridInk {
                grip: rgb(theme::SLATE_800),
                grip_text: rgb(theme::SLATE_300),
                well: rgb(0x00a5_b4fc),
                glow: rgb(0x00ff_7a3d),
            },
            on_change: Rc::new(|_, _, _| {}),
        };
        let grid = dashboard_grid("grid", &self.state, cards, options, window, cx);
        div()
            .size_full()
            .bg(rgb(GROUND))
            .p(px(24.))
            .font_family(theme::SANS)
            .text_size(px(13.))
            .child(grid)
    }
}

fn open(
    gate: &mut Headless,
    character: Character,
    reduced: bool,
    rearrange: bool,
) -> (AnyWindowHandle, Entity<Stage>) {
    let mut stage = None;
    let handle: WindowHandle<Root> = gate
        .open("dashboard grid", 840., 420., |window, cx| {
            let state = cx.new(|_| {
                GridState::new(
                    DashboardLayout::default(),
                    GridMotion::new(character, reduced),
                )
            });
            let s = cx.new(|_| Stage {
                state,
                clock: Rc::new(Cell::new(10.)),
                rearrange,
            });
            stage = Some(s.clone());
            cx.new(|cx| Root::new(s, window, cx))
        })
        .expect("the grid opens headless");
    (handle.into(), stage.expect("the stage"))
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn tick(gate: &mut Headless, stage: &Entity<Stage>, dt: f64) {
    gate.app().update(|cx| {
        stage.update(cx, |s, cx| {
            s.clock.set(s.clock.get() + dt);
            cx.notify();
        })
    });
}

/// Draws frames until nothing is asked (at most `most`); the frames drawn.
fn settle(
    gate: &mut Headless,
    window: AnyWindowHandle,
    stage: &Entity<Stage>,
    most: usize,
) -> usize {
    for n in 0..most {
        tick(gate, stage, FRAME);
        gate.draw(window).expect("draws");
        if frames_asked(gate, window) == 0 {
            return n;
        }
    }
    most
}

fn order(gate: &mut Headless, stage: &Entity<Stage>) -> Vec<String> {
    gate.app().update(|cx| {
        let state = stage.read(cx).state.clone();
        let keys: Vec<&str> = CARDS.iter().map(|c| c.0).collect();
        state
            .read(cx)
            .layout
            .resolve(&keys)
            .into_iter()
            .map(str::to_string)
            .collect()
    })
}

#[test]
fn at_rest_no_frame_a_move_glides_then_rests_and_reduce_motion_lands_at_once() {
    let mut gate = common::kit_headless();
    for reduced in [false, true] {
        let (window, stage) = open(&mut gate, Character::PLAYFUL, reduced, true);
        gate.draw(window).expect("draws");
        assert_eq!(frames_asked(&mut gate, window), 0, "at rest: no frame");
        gate.draw(window).expect("the seats are drawn");
        gate.activate(window, "Button", "Move Turn budget later")
            .expect("the button is reachable");
        assert_eq!(
            order(&mut gate, &stage),
            ["legs", "budget", "gateway", "fleet"]
        );
        gate.draw(window).expect("draws");
        let asked = frames_asked(&mut gate, window);
        if reduced {
            assert_eq!(asked, 0, "Reduce Motion lands at once");
        } else {
            assert!(asked > 0, "the moved cards glide");
            let frames = settle(&mut gate, window, &stage, 240);
            assert!(
                frames > 3 && frames < 240,
                "it glides, then rests ({frames} frames)"
            );
        }
        assert_eq!(frames_asked(&mut gate, window), 0, "rested: no frame");
    }
}

#[test]
fn the_cards_enter_in_their_character_then_rest() {
    let mut gate = common::kit_headless();
    let (window, stage) = open(&mut gate, Character::SNAPPY, false, false);
    gate.app().update(|cx| {
        let state = stage.read(cx).state.clone();
        let now = stage.read(cx).clock.get();
        state.update(cx, |s, _| s.enter_on(now));
        stage.update(cx, |_, cx| cx.notify());
    });
    gate.draw(window).expect("draws");
    assert!(frames_asked(&mut gate, window) > 0, "entering asks");
    let frames = settle(&mut gate, window, &stage, 240);
    let expected = (Character::SNAPPY.entrance_ends(4) / FRAME).ceil() as usize;
    assert!(
        frames + 2 >= expected && frames < 240,
        "{frames} frames for {expected}"
    );
}

/// The four cards' entrance played at `fps` for 1.2 s, the host's clock set to each frame's moment (no float drift)
/// and the frame kept at every 30 fps moment (the gate's `play_at`).
fn entrance_at(gate: &mut Headless, fps: u64) -> Vec<RgbaImage> {
    let (window, stage) = open(gate, Character::PLAYFUL, false, false);
    gate.app().update(|cx| {
        let state = stage.read(cx).state.clone();
        let now = stage.read(cx).clock.get();
        state.update(cx, |s, _| s.enter_on(now));
        stage.update(cx, |_, cx| cx.notify());
    });
    let shots = gate
        .play_at(
            window,
            fps,
            30,
            Duration::from_millis(1200),
            |gate, _, k| {
                gate.app().update(|cx| {
                    stage.update(cx, |s, cx| {
                        s.clock.set(10. + moment(k, fps) as f64 / 1e9);
                        cx.notify();
                    })
                });
            },
        )
        .expect("the entrance plays");
    gate.app()
        .update_window(window, |_, window, _| window.remove_window())
        .expect("closes");
    shots
}

#[test]
fn the_entrance_at_30_and_120_fps_draws_the_same_frames_at_equal_times() {
    let mut gate = common::kit_headless();
    let slow = entrance_at(&mut gate, 30);
    let fast = entrance_at(&mut gate, 120);
    assert_eq!(slow.len(), 37);
    // The cards move: the first frame and one 0.2 s in differ (else equal frames would prove nothing).
    let (moved, _) = differ(&slow[0], &slow[6]).expect("one size");
    assert!(moved > 32, "the entrance barely moves: {moved}");
    let gap = compare(&slow, &fast).expect("the same moments");
    println!("{}", gap.json("dashboard_grid_entrance_30_vs_120"));
    assert!(
        gap.none(),
        "frame {}: a channel {} apart over {} pixels",
        gap.worst_frame,
        gap.max_channel,
        gap.pixels
    );
}

/// The reel on the capture kit: four cards entering in each character, then a rearrange (two moves and a drop's
/// flight), at 60 fps and 2x.
#[test]
#[ignore = "writes the reel's frames (60 fps, 2x) for an MP4; run by name"]
fn dashboard_grid_reel() {
    let dir = out_dir(
        Path::new(env!("CARGO_TARGET_TMPDIR")),
        "dashboard-grid-reel",
    );
    let mut reel = Reel::create(&dir, Options::default()).expect("the reel folder");
    let mut gate = common::kit_headless();
    for character in Character::ALL {
        let (window, stage) = open(&mut gate, character, false, false);
        let name = format!("{} entrance", character.word);
        let timeline = Timeline::new(60)
            .frames(&format!("{} at rest", character.word), 12, Track::Rest)
            .frames(&name, 60, Track::Rest)
            .frames(&format!("{} settled", character.word), 18, Track::Rest);
        reel.record_view(&mut gate, window, &timeline, |gate, step| {
            if step.segment == name && step.local == 0 {
                gate.app().update(|cx| {
                    let state = stage.read(cx).state.clone();
                    let now = stage.read(cx).clock.get();
                    state.update(cx, |s, _| s.enter_on(now));
                });
            }
            tick(gate, &stage, f64::from(step.dt));
            Flow::Go
        })
        .expect("films the entrance");
    }
    let (window, stage) = open(&mut gate, Character::PLAYFUL, false, true);
    let timeline = Timeline::new(60)
        .frames("rearrange", 20, Track::Rest)
        .frames("move later", 50, Track::Rest)
        .frames("move earlier", 50, Track::Rest)
        .frames("drop on the fleet", 80, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        if step.local == 0 {
            match step.segment {
                "move later" => {
                    let _ = gate.activate(window, "Button", "Move Turn budget later");
                }
                "move earlier" => {
                    let _ = gate.activate(window, "Button", "Move Fleet earlier");
                }
                "drop on the fleet" => gate.app().update(|cx| {
                    let state = stage.read(cx).state.clone();
                    let now = stage.read(cx).clock.get();
                    state.update(cx, |s, cx| {
                        let keys: Vec<&str> = CARDS.iter().map(|c| c.0).collect();
                        let next = s.layout.dropped_on(&keys, "legs", "fleet");
                        let slot = s.seats().get("fleet");
                        s.apply(&keys, next, now);
                        if let Some(to) = slot {
                            let from = vulpine_gpui_motion::flight::Rect::new(
                                to.x - 260.,
                                to.y + 90.,
                                to.w,
                                to.h,
                            );
                            s.motion.land("legs", from, to, now);
                        }
                        cx.notify();
                    });
                }),
                _ => {}
            }
        }
        tick(gate, &stage, f64::from(step.dt));
        Flow::Go
    })
    .expect("films the rearrange");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("dashboard-grid reel: {frames} frames in {}", dir.display());
}

use vulpine_gpui_components::gpui::{
    point, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
};

fn seat(
    gate: &mut Headless,
    stage: &Entity<Stage>,
    key: &str,
) -> vulpine_gpui_motion::flight::Rect {
    gate.app().update(|cx| {
        let state = stage.read(cx).state.clone();
        let seat = state.read(cx).seats().get(key);
        seat.expect("the card's seat is drawn")
    })
}

fn mouse(gate: &mut Headless, window: AnyWindowHandle, event: PlatformInput) {
    gate.app()
        .update_window(window, |_, window, cx| {
            window.dispatch_event(event, cx);
        })
        .expect("the window");
}

fn down(at: (f64, f64)) -> PlatformInput {
    PlatformInput::MouseDown(MouseDownEvent {
        button: MouseButton::Left,
        position: point(px(at.0 as f32), px(at.1 as f32)),
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    })
}

fn moved_to(at: (f64, f64)) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent {
        position: point(px(at.0 as f32), px(at.1 as f32)),
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    })
}

fn up(at: (f64, f64)) -> PlatformInput {
    PlatformInput::MouseUp(MouseUpEvent {
        button: MouseButton::Left,
        position: point(px(at.0 as f32), px(at.1 as f32)),
        modifiers: Modifiers::default(),
        click_count: 1,
    })
}

fn has_drag(gate: &mut Headless) -> bool {
    gate.app().update(|cx| cx.has_active_drag())
}

fn held(gate: &mut Headless, stage: &Entity<Stage>) -> Option<String> {
    gate.app().update(|cx| {
        let state = stage.read(cx).state.clone();
        state.read(cx).held()
    })
}

/// A press on a Move arrow that wobbles a few points is still a press of the arrow: the card moves one place
/// and no drag starts. Before the fix: the whole cell was the drag handle, so the wobble lifted the card.
#[test]
fn a_shaky_press_on_a_move_arrow_moves_the_card_and_lifts_nothing() {
    let mut gate = common::kit_headless();
    let (window, stage) = open(&mut gate, Character::CALM, true, true);
    gate.draw(window).expect("draws");
    gate.draw(window).expect("the seats are drawn");
    let r = seat(&mut gate, &stage, "budget");
    // The Move later arrow: the grip bar's right end (8 pt of padding, then the arrow's 6 pt and its glyph).
    let arrow = (r.x + r.w - 19.0, r.y + 12.0);
    mouse(&mut gate, window, down(arrow));
    mouse(&mut gate, window, moved_to((arrow.0 + 4.0, arrow.1 + 1.0)));
    gate.draw(window).expect("draws");
    mouse(&mut gate, window, up((arrow.0 + 4.0, arrow.1 + 1.0)));
    gate.draw(window).expect("draws");
    assert!(!has_drag(&mut gate), "no drag started");
    assert_eq!(
        order(&mut gate, &stage),
        ["legs", "budget", "gateway", "fleet"]
    );
}

/// The drag and drop path: a card lifted by its grip and let go over another card's place takes that place,
/// flies from exactly where it was let go, and no card stays dimmed.
#[test]
fn a_card_dragged_by_its_grip_onto_another_flies_from_where_it_was_let_go() {
    let mut gate = common::kit_headless();
    let (window, stage) = open(&mut gate, Character::CALM, false, true);
    gate.draw(window).expect("draws");
    gate.draw(window).expect("the seats are drawn");
    let budget = seat(&mut gate, &stage, "budget");
    let gateway = seat(&mut gate, &stage, "gateway");
    let grab = (budget.x + 30.0, budget.y + 12.0);
    let release = (gateway.x + gateway.w / 2.0, gateway.y + gateway.h / 2.0);
    let grip = seat(
        &mut gate,
        &stage,
        &vulpine_gpui_charts::dashboard_grid::grip_seat("budget"),
    );
    assert!(
        grip.x > budget.x && grip.y >= budget.y,
        "the grip sits in the card: {grip:?}"
    );
    mouse(&mut gate, window, down(grab));
    mouse(&mut gate, window, moved_to((grab.0 + 20.0, grab.1 + 5.0)));
    gate.draw(window).expect("draws");
    assert!(has_drag(&mut gate), "the grip lifts the card");
    assert_eq!(held(&mut gate, &stage).as_deref(), Some("budget"));
    mouse(&mut gate, window, moved_to(release));
    gate.draw(window).expect("draws");
    mouse(&mut gate, window, up(release));
    gate.draw(window).expect("draws");
    assert_eq!(
        order(&mut gate, &stage),
        ["legs", "gateway", "budget", "fleet"]
    );
    // It flies from where it was let go: its corner is the release point less the grab's offset in the card.
    let (pose, now) = gate.app().update(|cx| {
        let s = stage.read(cx);
        let now = s.clock.get();
        let state = s.state.clone();
        let pose = state.read(cx).motion.pose("budget", 2, 4, now);
        (pose, now)
    });
    let _ = now;
    // GPUI takes the grab where the drag starts (the first move past its threshold: grab + (20, 5)), and the ghost is
    // drawn card-shaped over the card, so the card's corner keeps that offset from the pointer.
    let start = (grab.0 + 20.0, grab.1 + 5.0);
    let from = (
        release.0 - (start.0 - budget.x),
        release.1 - (start.1 - budget.y),
    );
    assert!((gateway.x + pose.dx - from.0).abs() < 1.0, "{pose:?}");
    assert!((gateway.y + pose.dy - from.1).abs() < 1.0, "{pose:?}");
    assert!(!has_drag(&mut gate));
    assert_eq!(held(&mut gate, &stage), None, "no card stays dimmed");
}

/// A drag let go away from every card ends it: nothing moves and no card stays held (before the fix: the
/// held card stayed recorded and dimmed under the next unrelated drag).
#[test]
fn a_drag_let_go_away_from_the_cards_leaves_no_card_held() {
    let mut gate = common::kit_headless();
    let (window, stage) = open(&mut gate, Character::CALM, false, true);
    gate.draw(window).expect("draws");
    gate.draw(window).expect("the seats are drawn");
    let budget = seat(&mut gate, &stage, "budget");
    let grab = (budget.x + 30.0, budget.y + 12.0);
    mouse(&mut gate, window, down(grab));
    mouse(&mut gate, window, moved_to((grab.0 + 20.0, grab.1 + 5.0)));
    gate.draw(window).expect("draws");
    let away = (grab.0, 400.0);
    mouse(&mut gate, window, moved_to(away));
    gate.draw(window).expect("draws");
    mouse(&mut gate, window, up(away));
    gate.draw(window).expect("draws");
    gate.draw(window).expect("draws");
    assert!(!has_drag(&mut gate));
    assert_eq!(
        order(&mut gate, &stage),
        ["budget", "legs", "gateway", "fleet"]
    );
    assert_eq!(held(&mut gate, &stage), None);
}

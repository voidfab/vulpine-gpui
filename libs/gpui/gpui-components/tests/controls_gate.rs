//! The arc knob and the risk-tiered confirm drawn headless on Metal.
//!
//! - **One drag, one edit.** A real pointer drag (mouse down, moves, up dispatched to the window) sweeps the knob's range
//!   in 200 px and ends in exactly one edit; a drag whose mouse-up was lost is committed once by the next press; Escape
//!   mid-drag puts the start value back and records nothing.
//! - **At rest.** After the drag, three draws ask no frame.
//! - `controls_stills` (ignored, run by name): the knob row; today's confirm cards beside the risk cards (High, Low and the
//!   folded "allowed for 14 min" line). No golden frames: nothing here is blessed.
//! - `controls_reel` (ignored, run by name): a drag, a Shift fine drag and the cards, 60 fps at 2x on the capture kit.
//! - `settings_reels` (ignored): real pointer input, cancel and commit, one 30 fps film per control.
//!
//! The captures land in `.t/native-gate/controls` under the test target's temp folder, or under `VULPINE_NATIVE_GATE_OUT`.

#[path = "support/precision.rs"]
mod precision;
#[path = "support/headless.rs"]
mod support;

use std::path::Path;
use std::time::Duration;

use vulpine_gpui_components::confirm::risk::{
    folded_grant, risk_card, Grant, Now, Risk, Scope, A_WHILE,
};
use vulpine_gpui_components::confirm::{confirm_card, Plan};
use vulpine_gpui_components::gesture::Edit;
use vulpine_gpui_components::gpui::{
    div, point, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, Keystroke,
    Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement,
    PlatformInput, Render, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::knob::{knob, KnobState, Range};
use vulpine_gpui_components::settings_group::{
    control_element, Control, Press, Row, Set, SettingsInk,
};
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{
    save_png, side_by_side, Flow, LabelStyle, Options, Reel, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};

const GROUND: u32 = 0x0002_0617;
/// Where the first knob's dial centre sits in the window (the board's padding, the label, half the dial).
const DIAL: (f32, f32) = (20.0 + 36.0, 20.0 + 16.0 + 2.0 + 20.0);
const RANGE: Range = Range::new(0.0, 100.0, 1.0);

/// What the board draws.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Show {
    Knobs,
    Today,
    New,
}

struct Board {
    value: f64,
    second: f64,
    states: Option<[Entity<KnobState>; 3]>,
    commits: Vec<Edit<f64>>,
    changes: usize,
    show: Show,
    granted_at: Now,
}

fn stop() -> Plan {
    Plan {
        id: "service-stop".into(),
        title: "Stop the gateway".into(),
        words: "Stops the gateway: voice and this window stop answering until you press Start on this page.".into(),
        confirm: "Confirm stop".into(),
    }
}

fn mute() -> Plan {
    Plan {
        id: "notify-mute".into(),
        title: "Mute notifications".into(),
        words: "Mute every notification at once (phone pushes and spoken lines) until you unmute; no restart.".into(),
        confirm: "Confirm mute".into(),
    }
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let [a, b, c] = self.states.clone().unwrap_or_else(|| {
            ["controls-knob-a", "controls-knob-b", "controls-knob-c"]
                .map(|id| window.use_keyed_state(id, cx, |_, _| KnobState::new()))
        });
        self.states = Some([a.clone(), b.clone(), c.clone()]);
        let this = cx.entity().downgrade();
        let live = this.clone();
        let mut body = div()
            .size_full()
            .p(px(20.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .text_size(px(theme::SIZE_BODY))
            .text_color(theme::ink(theme::Tone::Plain));
        if self.show == Show::Knobs {
            let ms = Range::new(1_000.0, 300_000.0, 5_000.0);
            body = body.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(16.0))
                    .child(
                        knob("controls-a", "Notes per turn", &a, self.value, RANGE)
                            .label("Notes")
                            .format(|v| format!("{v:.0}").into())
                            .parse(|t| t.parse().ok())
                            .on_change(move |_, _, app| {
                                let _ = live.update(app, |b, _| b.changes += 1);
                            })
                            .on_commit(move |e, _, app| {
                                let _ = this.update(app, |b, cx| {
                                    b.commits.push(e);
                                    b.value = e.to;
                                    cx.notify();
                                });
                            }),
                    )
                    .child(
                        knob("controls-b", "Longest utterance", &b, self.second, ms)
                            .label("Utterance")
                            .width(96.0)
                            .format(|v| format!("{:.0} s", v / 1000.0).into()),
                    )
                    .child(
                        knob("controls-c", "Trim", &c, 0.0, Range::new(-12.0, 12.0, 0.5))
                            .label("Trim")
                            .bipolar()
                            .format(|v| format!("{v:+.1} dB").into()),
                    ),
            );
        }
        match self.show {
            Show::Knobs => {}
            Show::Today => {
                body = body
                    .child(confirm_card(
                        "today-stop",
                        &stop(),
                        false,
                        |_, _| {},
                        |_, _| {},
                    ))
                    .child(confirm_card(
                        "today-mute",
                        &mute(),
                        false,
                        |_, _| {},
                        |_, _| {},
                    ));
            }
            Show::New => {
                let grant =
                    Grant::new(Scope::For(A_WHILE), self.granted_at).expect("a timed grant");
                body = body
                    .child(risk_card(
                        "new-stop",
                        &stop(),
                        Risk::High,
                        false,
                        |_, _, _| {},
                        |_, _| {},
                    ))
                    .child(risk_card(
                        "new-mute",
                        &mute(),
                        Risk::Low,
                        false,
                        |_, _, _| {},
                        |_, _| {},
                    ))
                    .child(folded_grant(
                        "new-fold",
                        "Mute or unmute notifications",
                        &grant,
                        self.granted_at.after(Duration::from_secs(60)),
                        |_, _| {},
                    ));
            }
        }
        body
    }
}

fn open(gate: &mut Headless, show: Show, size: (f32, f32)) -> (AnyWindowHandle, Entity<Board>) {
    let mut board = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · controls", size.0, size.1, |window, cx| {
            let b = cx.new(|_| Board {
                value: 40.0,
                second: 60_000.0,
                states: None,
                commits: Vec::new(),
                changes: 0,
                show,
                granted_at: Now::current(),
            });
            board = Some(b.clone());
            cx.new(|cx| Root::new(b, window, cx))
        })
        .expect("the board opens headless");
    (handle.into(), board.expect("the board"))
}

fn send(gate: &mut Headless, window: AnyWindowHandle, input: PlatformInput) {
    gate.app()
        .update_window(window, |_, window, cx| {
            window.dispatch_event(input, cx);
        })
        .expect("the window");
    gate.draw(window).expect("draws");
}

fn down(gate: &mut Headless, window: AnyWindowHandle, y: f32) {
    press_at(gate, window, DIAL.0, y);
}

fn press_at(gate: &mut Headless, window: AnyWindowHandle, x: f32, y: f32) {
    send(
        gate,
        window,
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: point(px(x), px(y)),
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }),
    );
}

fn drag_to(gate: &mut Headless, window: AnyWindowHandle, y: f32, shift: bool) {
    move_to(gate, window, DIAL.0, y, shift, true);
}

fn move_to(gate: &mut Headless, window: AnyWindowHandle, x: f32, y: f32, shift: bool, held: bool) {
    send(
        gate,
        window,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(x), px(y)),
            pressed_button: held.then_some(MouseButton::Left),
            modifiers: Modifiers {
                shift,
                ..Modifiers::default()
            },
        }),
    );
}

fn up(gate: &mut Headless, window: AnyWindowHandle, y: f32) {
    release_at(gate, window, DIAL.0, y);
}

fn release_at(gate: &mut Headless, window: AnyWindowHandle, x: f32, y: f32) {
    send(
        gate,
        window,
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: point(px(x), px(y)),
            modifiers: Modifiers::default(),
            click_count: 1,
        }),
    );
}

fn frames_asked(gate: &mut Headless, window: AnyWindowHandle) -> usize {
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window")
}

fn commits(gate: &mut Headless, board: &Entity<Board>) -> Vec<Edit<f64>> {
    gate.app().update(|cx| board.read(cx).commits.clone())
}

#[derive(Clone, Copy)]
enum Sample {
    Switch,
    Button,
}

struct SampleBoard {
    sample: Sample,
    actions: Vec<Set>,
    filming: bool,
    palette: Option<(theme::TokenSet, bool)>,
}

impl Render for SampleBoard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        let row = match self.sample {
            Sample::Switch => {
                let on = self.actions.last() == Some(&Set::Toggle(true));
                Row::new("wake", "Wake", Control::Switch { on })
            }
            Sample::Button => {
                let reset = Press::new("reset", "Reset")
                    .not_now((!self.actions.is_empty()).then_some("Already at defaults"));
                Row::new(
                    "defaults",
                    "Defaults",
                    Control::Buttons {
                        presses: vec![reset],
                    },
                )
            }
        };
        let palette = self.palette.map(|(set, dark)| set.theme(dark));
        let mut ink = SettingsInk::of(palette.as_ref().unwrap_or(&theme::Theme::fox()));
        if palette.is_some() {
            ink.ring = Some(ink.plain);
        }
        let mut body = vulpine_gpui_components::focus_ring::tab_scope("sample", window, cx)
            .size_full()
            .bg(palette
                .as_ref()
                .map_or(rgb(GROUND), |t| theme::hex(&t.ui.ground)))
            .flex()
            .font_family(theme::SANS)
            .items_center()
            .justify_center()
            .child(control_element(
                &row.key,
                &row,
                ink,
                std::rc::Rc::new(move |_, change, _, app| {
                    this.update(app, |board, cx| {
                        board.actions.push(change);
                        cx.notify();
                    })
                    .expect("sample board");
                }),
            ));
        if self.filming {
            // A headless window has no OS cursor. Mark the actual pointer just below its tip.
            let tip = window.mouse_position();
            body = body.child(
                div()
                    .absolute()
                    .left(tip.x - px(4.0))
                    .top(tip.y + px(2.0))
                    .size(px(8.0))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(0xffffff))
                    .bg(gpui::rgba(0x020617aa)),
            );
        }
        body
    }
}

fn sample_window(
    gate: &mut Headless,
    sample: Sample,
    filming: bool,
) -> (AnyWindowHandle, Entity<SampleBoard>) {
    let mut board = None;
    // Centre the target on the same vertical pointer path as the knob.
    let handle: WindowHandle<Root> = gate
        .open("settings", DIAL.0 * 2.0, 80.0, |window, cx| {
            let b = cx.new(|_| SampleBoard {
                sample,
                actions: Vec::new(),
                filming,
                palette: None,
            });
            board = Some(b.clone());
            cx.new(|cx| Root::new(b, window, cx))
        })
        .expect("settings open");
    (handle.into(), board.unwrap())
}

fn hover_at(gate: &mut Headless, window: AnyWindowHandle, y: f32) {
    move_to(gate, window, DIAL.0, y, false, false);
}

#[test]
fn pressed_thumb_and_button_across_themes_and_scene_scales() {
    let mut gate = support::headless();
    for set in theme::TokenSet::ALL {
        for dark in [false, true] {
            let _palette = theme::scoped_active(Some(&set.theme(dark)));
            for scale in [1., 2.] {
                for (sample, role, label, actions) in [
                    (Sample::Switch, "Switch", "Wake", 2),
                    (Sample::Button, "Button", "Reset", 1),
                ] {
                    let (window, board) = sample_window(&mut gate, sample, false);
                    gate.app()
                        .update_window(window, |_, w, cx| {
                            w.set_scale_factor(scale);
                            board.update(cx, |b, cx| {
                                b.palette = Some((set, dark));
                                cx.notify();
                            });
                        })
                        .unwrap();
                    gate.draw(window).unwrap();
                    // focus_next alone does not enter GPUI's keyboard modality.
                    let target = gate
                        .tree(window)
                        .unwrap()
                        .one(role, label)
                        .unwrap()
                        .id
                        .clone();
                    assert_eq!(gate.key(window, "tab").unwrap().node.unwrap().id, target);
                    let [x, y, w, h] = gate.ring(window).unwrap().bounds.unwrap_or_else(|| {
                        panic!("no {role} ring at {scale}x, {set:?}, dark={dark}")
                    });
                    let cx = (x + w / 2) as f32 / scale;
                    let cy = (y + h / 2) as f32 / scale;
                    assert!(
                        (cx - DIAL.0).abs() < 4. && (cy - 40.).abs() < 4.,
                        "{role} at {scale}x: {cx},{cy}"
                    );
                    hover_at(&mut gate, window, 40.);
                    let hover = gate.capture(window).unwrap();
                    down(&mut gate, window, 40.);
                    assert!(
                        hover != gate.capture(window).unwrap(),
                        "{role} {set:?} {dark} {scale}x"
                    );
                    move_to(&mut gate, window, 1., 1., false, true);
                    release_at(&mut gate, window, 1., 1.);
                    assert!(gate.app().update(|cx| board.read(cx).actions.is_empty()));
                    gate.reach(window, role, label).unwrap();
                    gate.key(window, "enter").unwrap();
                    gate.key(window, "space").unwrap();
                    assert_eq!(
                        gate.app().update(|cx| board.read(cx).actions.len()),
                        actions
                    );
                    frames_asked(&mut gate, window);
                    gate.draw(window).unwrap();
                    assert_eq!(frames_asked(&mut gate, window), 0);
                }
            }
        }
    }
}

#[test]
fn pressed_thumb_previews_both_directions_and_commits_only_on_release_inside() {
    let mut gate = support::headless();
    let (window, board) = sample_window(&mut gate, Sample::Switch, false);
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "switch");
    let at = |gate: &mut Headless, y| {
        hover_at(gate, window, y);
        gate.capture(window).unwrap()
    };
    for (index, value) in ["off", "on"].into_iter().enumerate() {
        let rest = at(&mut gate, 74.0);
        let hover = at(&mut gate, 40.0);
        down(&mut gate, window, 40.0);
        let held = gate.capture(window).unwrap();
        let tree = gate.tree(window).unwrap();
        assert_eq!(
            tree.one("Switch", "Wake").unwrap().value.as_deref(),
            Some(value)
        );
        drag_to(&mut gate, window, 74.0, false);
        up(&mut gate, window, 74.0);
        assert_eq!(gate.app().update(|cx| board.read(cx).actions.len()), index);
        assert!(
            rest == gate.capture(window).unwrap(),
            "cancel must restore the thumb"
        );
        let sheet = side_by_side(
            &[("rest", &rest), ("hover", &hover), ("held", &held)],
            8,
            SHEET,
            LabelStyle::default(),
        );
        save_png(&dir, &format!("{value}.png"), &sheet).unwrap();
        down(&mut gate, window, 40.0);
        up(&mut gate, window, 40.0);
        assert_eq!(
            gate.app().update(|cx| board.read(cx).actions.len()),
            index + 1
        );
        assert!(hover != held, "press must differ from hover ({value})");
    }
    assert_eq!(
        gate.app().update(|cx| board.read(cx).actions.clone()),
        [Set::Toggle(true), Set::Toggle(false)]
    );
    frames_asked(&mut gate, window);
    gate.draw(window).unwrap();
    assert_eq!(frames_asked(&mut gate, window), 0);
}

#[test]
fn tactile_button_sinks_then_cancels_or_commits_once() {
    let mut gate = support::headless();
    let (window, board) = sample_window(&mut gate, Sample::Button, false);
    hover_at(&mut gate, window, 74.0);
    let rest = gate.capture(window).unwrap();
    hover_at(&mut gate, window, 40.0);
    let hover = gate.capture(window).unwrap();
    down(&mut gate, window, 40.0);
    let held = gate.capture(window).unwrap();
    drag_to(&mut gate, window, 74.0, false);
    up(&mut gate, window, 74.0);
    assert!(gate.app().update(|cx| board.read(cx).actions.is_empty()));
    assert!(gate.capture(window).unwrap() == rest);
    down(&mut gate, window, 40.0);
    up(&mut gate, window, 40.0);
    let disabled = gate.capture(window).unwrap();
    let tree = gate.tree(window).unwrap();
    assert_eq!(
        tree.one("Button", "Reset").unwrap().value.as_deref(),
        Some("unavailable")
    );
    down(&mut gate, window, 40.0);
    assert!(gate.capture(window).unwrap() == disabled);
    up(&mut gate, window, 40.0);
    assert_eq!(
        gate.app().update(|cx| board.read(cx).actions.clone()),
        [Set::Pick("reset".into())]
    );
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "button");
    let sheet = side_by_side(
        &[
            ("rest", &rest),
            ("hover", &hover),
            ("held", &held),
            ("off", &disabled),
        ],
        8,
        SHEET,
        LabelStyle::default(),
    );
    save_png(&dir, "reset.png", &sheet).unwrap();
    assert!(hover != held, "press must differ from hover");
    frames_asked(&mut gate, window);
    gate.draw(window).unwrap();
    assert_eq!(frames_asked(&mut gate, window), 0);
}

#[test]
#[ignore = "records the settings switch and button reels on Metal"]
fn settings_reels() {
    let mut gate = support::headless();
    for (sample, name, result) in [
        (Sample::Switch, "spark-switch", "On"),
        (Sample::Button, "spark-button", "Reset complete"),
    ] {
        let (window, board) = sample_window(&mut gate, sample, true);
        let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name);
        let mut reel = Reel::create(
            dir,
            Options {
                canvas: Some((384, 216)),
                ground: [2, 6, 23, 255],
                labels: true,
                ..Options::default()
            },
        )
        .unwrap();
        let timeline = Timeline::new(30)
            .frames("Rest", 18, Track::Rest)
            .frames("Hover", 24, Track::Rest)
            .frames("Hold", 24, Track::Rest)
            .frames("Drag out", 15, Track::Rest)
            .frames("Cancel", 24, Track::Rest)
            .frames("Return", 18, Track::Rest)
            .frames("Press", 21, Track::Rest)
            .frames("Release", 36, Track::Rest)
            .labeled(result);
        let (outside, inside) = (68.0, 48.0);
        reel.record_view(&mut gate, window, &timeline, |gate, step| {
            let t = (step.t * 2.5).min(1.0);
            let travel = (outside - inside) * t * t * (3.0 - 2.0 * t);
            match step.segment {
                "Rest" if step.local == 0 => hover_at(gate, window, outside),
                "Hover" | "Return" => hover_at(gate, window, outside - travel),
                "Hold" | "Press" if step.local == 0 => down(gate, window, inside),
                "Drag out" => drag_to(gate, window, inside + travel, false),
                "Cancel" if step.local == 0 => up(gate, window, outside),
                "Release" if step.local == 0 => up(gate, window, inside),
                "Release" => hover_at(gate, window, inside + travel),
                _ => {}
            }
            Flow::Go
        })
        .unwrap();
        assert_eq!(gate.app().update(|cx| board.read(cx).actions.len()), 1);
        reel.finish().unwrap();
    }
}

#[test]
fn a_pointer_drag_on_the_knob_is_one_edit_and_the_knob_rests_after() {
    let mut gate = support::headless();
    let (window, board) = open(&mut gate, Show::Knobs, (360.0, 140.0));
    down(&mut gate, window, DIAL.1);
    for step in 1..=20 {
        drag_to(&mut gate, window, DIAL.1 - 10.0 * step as f32, false);
    }
    assert!(
        commits(&mut gate, &board).is_empty(),
        "nothing recorded mid-drag"
    );
    up(&mut gate, window, DIAL.1 - 200.0);
    assert_eq!(
        commits(&mut gate, &board),
        vec![Edit {
            from: 40.0,
            to: 100.0
        }],
        "200 px up from 40 reaches the top, as one edit"
    );
    let told = gate.app().update(|cx| board.read(cx).changes);
    assert!(told >= 1, "the drag told its preview ({told})");
    frames_asked(&mut gate, window);
    let resting: usize = (0..3)
        .map(|_| {
            gate.draw(window).expect("draws");
            frames_asked(&mut gate, window)
        })
        .sum();
    assert_eq!(resting, 0, "frames asked at rest");
}

#[test]
fn a_lost_mouse_up_commits_once_at_the_next_press_and_escape_restores_the_start() {
    let mut gate = support::headless();
    let (window, board) = open(&mut gate, Show::Knobs, (360.0, 140.0));
    down(&mut gate, window, DIAL.1);
    drag_to(&mut gate, window, DIAL.1 - 50.0, false);
    // The mouse-up is lost (released outside the window); the next press ends the first drag.
    down(&mut gate, window, DIAL.1);
    assert_eq!(
        commits(&mut gate, &board),
        vec![Edit {
            from: 40.0,
            to: 65.0
        }]
    );
    up(&mut gate, window, DIAL.1);
    assert_eq!(
        commits(&mut gate, &board).len(),
        1,
        "the second press moved nothing"
    );
    // Escape mid-drag: back to the start, nothing recorded.
    down(&mut gate, window, DIAL.1);
    drag_to(&mut gate, window, DIAL.1 - 40.0, false);
    gate.app()
        .update_window(window, |_, window, cx| {
            window.dispatch_keystroke(Keystroke::parse("escape").expect("a key"), cx);
        })
        .expect("the window");
    gate.draw(window).expect("draws");
    up(&mut gate, window, DIAL.1 - 40.0);
    assert_eq!(
        commits(&mut gate, &board).len(),
        1,
        "a cancelled drag records nothing"
    );
}

/// The stills' ground between cells.
const SHEET: [u8; 4] = [40, 44, 52, 255];

#[test]
#[ignore = "writes the stills; run by name"]
fn controls_stills() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "controls");
    let mut gate = support::headless();
    let (window, _) = open(&mut gate, Show::Knobs, (360.0, 140.0));
    let knobs = gate.capture(window).expect("captures");
    save_png(&dir, "knob-row.png", &knobs).expect("writes");
    let (today, _) = open(&mut gate, Show::Today, (620.0, 420.0));
    let today = gate.capture(today).expect("captures");
    let (new, _) = open(&mut gate, Show::New, (620.0, 420.0));
    let new = gate.capture(new).expect("captures");
    save_png(&dir, "confirm-new.png", &new).expect("writes");
    let pair = side_by_side(
        &[("today", &today), ("new", &new)],
        16,
        SHEET,
        LabelStyle::default(),
    );
    save_png(&dir, "confirm-today-new.png", &pair).expect("writes");
    eprintln!("controls stills in {}", dir.display());
}

#[test]
#[ignore = "writes the reel's frames (60 fps, 2x) for an MP4; run by name"]
fn controls_reel() {
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "controls-reel");
    let options = Options {
        canvas: Some((1240, 840)),
        ground: [2, 6, 23, 255],
        labels: true,
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    let mut gate = support::headless();
    let (window, _) = open(&mut gate, Show::Knobs, (360.0, 140.0));
    let timeline = Timeline::new(60)
        .frames("at rest", 30, Track::Rest)
        .labeled("a knob at rest")
        .frames("drag", 60, Track::Rest)
        .labeled("drag up: 200 px sweeps the range")
        .frames("release", 30, Track::Rest)
        .labeled("released: one edit")
        .frames("fine", 60, Track::Rest)
        .labeled("shift held: a tenth as far")
        .frames("escape", 60, Track::Rest)
        .labeled("escape mid-drag: back where it began")
        .frames("rest", 30, Track::Rest)
        .labeled("at rest: no frame asked");
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        let k = step.local as f32 + 1.0;
        match step.segment {
            "drag" => {
                if step.local == 0 {
                    down(gate, window, DIAL.1);
                }
                drag_to(gate, window, DIAL.1 - 200.0 * k / 60.0, false);
                if step.local == 59 {
                    up(gate, window, DIAL.1 - 200.0);
                }
            }
            "fine" => {
                if step.local == 0 {
                    down(gate, window, DIAL.1);
                }
                drag_to(gate, window, DIAL.1 + 200.0 * k / 60.0, true);
                if step.local == 59 {
                    up(gate, window, DIAL.1 + 200.0);
                }
            }
            "escape" => {
                if step.local == 0 {
                    down(gate, window, DIAL.1);
                }
                if step.local < 40 {
                    drag_to(gate, window, DIAL.1 + 160.0 * k / 40.0, false);
                }
                if step.local == 40 {
                    gate.app()
                        .update_window(window, |_, window, cx| {
                            window
                                .dispatch_keystroke(Keystroke::parse("escape").expect("a key"), cx);
                        })
                        .expect("the window");
                }
                if step.local == 59 {
                    up(gate, window, DIAL.1 + 160.0);
                }
            }
            _ => {}
        }
        Flow::Go
    })
    .expect("films the knob");
    let (cards, _) = open(&mut gate, Show::New, (620.0, 420.0));
    let still = Timeline::new(60)
        .frames("cards", 120, Track::Rest)
        .labeled("high: cmd return only. low: allow for 15 min, then one line");
    reel.record_view(&mut gate, cards, &still, |_, _| Flow::Go)
        .expect("films the cards");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    eprintln!("controls reel: {frames} frames in {}", dir.display());
}

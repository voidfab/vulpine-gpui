//! The drawn risk card and the knob driven through the window, keys and pointer dispatched as a person's would
//! be, sends and edits counted.
//!
//! - **Return answers only the focused button.** Tab to Keep (or to "Allow for 15 min") and press Return: the card sends
//!   nothing it was not asked to; a High card's focused Confirm ignores a plain Return and takes Cmd+Return once.
//! - **A stuck drag ends.** After a lost release, a move with no button held commits the drag once and moves nothing
//!   more; a press anywhere else in the window ends it the same way.
//! - **The step grid is the step's multiples.** A knob whose minimum is off the grid still steps onto 65 s, 5 min.

#[path = "support/headless.rs"]
mod support;

use vulpine_gpui_components::confirm::risk::{risk_card, Risk, Scope, A_WHILE};
use vulpine_gpui_components::confirm::Plan;
use vulpine_gpui_components::gesture::Edit;
use vulpine_gpui_components::gpui::{
    div, point, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, KeyDownEvent,
    KeyUpEvent, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement,
    PlatformInput, Render, Styled, Window, WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::knob::{knob, KnobState, Range};
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::gate::Headless;

fn plan() -> Plan {
    Plan {
        id: "stop".into(),
        title: "Stop the gateway".into(),
        words: "Stops the gateway until you press Start.".into(),
        confirm: "Confirm stop".into(),
    }
}

/// A card at one risk, its answers counted.
struct Card {
    risk: Risk,
    sends: Vec<Scope>,
    keeps: usize,
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (send, keep) = (cx.entity().downgrade(), cx.entity().downgrade());
        div()
            .size_full()
            .p(px(20.0))
            .bg(rgb(0x0002_0617))
            .font_family(theme::SANS)
            .child(risk_card(
                "card",
                &plan(),
                self.risk,
                false,
                move |scope, _, app| {
                    let _ = send.update(app, |c, _| c.sends.push(scope));
                },
                move |_, app| {
                    let _ = keep.update(app, |c, _| c.keeps += 1);
                },
            ))
    }
}

fn open_card(gate: &mut Headless, risk: Risk) -> (AnyWindowHandle, Entity<Card>) {
    let mut card = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · controls card", 640.0, 300.0, |window, cx| {
            let c = cx.new(|_| Card {
                risk,
                sends: Vec::new(),
                keeps: 0,
            });
            card = Some(c.clone());
            cx.new(|cx| Root::new(c, window, cx))
        })
        .expect("the card opens headless");
    (handle.into(), card.expect("the card"))
}

/// Tabs until the focused node is named `label`; false after a lap.
fn tab_to(gate: &mut Headless, window: AnyWindowHandle, label: &str) -> bool {
    for _ in 0..16 {
        gate.app()
            .update_window(window, |_, window, cx| window.focus_next(cx))
            .expect("the window");
        gate.draw(window).expect("draws");
        let tree = gate.tree(window).expect("the tree");
        if tree.focused().and_then(|n| n.label.as_deref()) == Some(label) {
            return true;
        }
    }
    false
}

/// One key pressed and released, as the platform sends it (the button's keyboard click fires on the release).
fn key(gate: &mut Headless, window: AnyWindowHandle, stroke: &'static str) {
    let keystroke = Keystroke::parse(stroke)
        .expect("a key")
        .with_simulated_ime();
    for input in [
        PlatformInput::KeyDown(KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: false,
            prefer_character_input: false,
        }),
        PlatformInput::KeyUp(KeyUpEvent {
            keystroke: keystroke.clone(),
        }),
    ] {
        gate.app()
            .update_window(window, |_, window, cx| {
                window.dispatch_event(input, cx);
            })
            .expect("the window");
        gate.draw(window).expect("draws");
    }
}

fn answers(gate: &mut Headless, card: &Entity<Card>) -> (Vec<Scope>, usize) {
    gate.app().update(|cx| {
        let c = card.read(cx);
        (c.sends.clone(), c.keeps)
    })
}

#[test]
fn return_on_a_focused_keep_sends_nothing_at_any_risk() {
    let mut gate = support::headless();
    for risk in [Risk::Low, Risk::Medium, Risk::High] {
        let (window, card) = open_card(&mut gate, risk);
        assert!(
            tab_to(&mut gate, window, "Keep: Stop the gateway"),
            "{risk:?}: Keep takes the focus"
        );
        key(&mut gate, window, "enter");
        assert_eq!(
            answers(&mut gate, &card),
            (Vec::new(), 1),
            "{risk:?}: Return on Keep keeps, sends nothing"
        );
    }
}

#[test]
fn return_on_a_focused_standing_yes_grants_only_that_and_never_a_plain_send() {
    let mut gate = support::headless();
    let (window, card) = open_card(&mut gate, Risk::Low);
    assert!(tab_to(
        &mut gate,
        window,
        "Allow for 15 min: Stop the gateway"
    ));
    key(&mut gate, window, "enter");
    assert_eq!(answers(&mut gate, &card), (vec![Scope::For(A_WHILE)], 0));
}

#[test]
fn a_high_card_s_focused_confirm_ignores_return_and_takes_cmd_return_once() {
    let mut gate = support::headless();
    let (window, card) = open_card(&mut gate, Risk::High);
    assert!(tab_to(&mut gate, window, "Confirm stop"));
    key(&mut gate, window, "enter");
    key(&mut gate, window, "space");
    assert_eq!(
        answers(&mut gate, &card),
        (Vec::new(), 0),
        "plain Return and Space send nothing"
    );
    key(&mut gate, window, "cmd-enter");
    assert_eq!(
        answers(&mut gate, &card),
        (vec![Scope::Once], 0),
        "Cmd+Return sends once"
    );
}

#[test]
fn below_high_return_on_the_focused_confirm_sends_once() {
    let mut gate = support::headless();
    for risk in [Risk::Low, Risk::Medium] {
        let (window, card) = open_card(&mut gate, risk);
        assert!(tab_to(&mut gate, window, "Confirm stop"));
        key(&mut gate, window, "enter");
        assert_eq!(
            answers(&mut gate, &card),
            (vec![Scope::Once], 0),
            "{risk:?}"
        );
        key(&mut gate, window, "escape");
        assert_eq!(answers(&mut gate, &card).1, 1, "{risk:?}: Escape keeps");
    }
}

// ------------------------------------------------------------------------------------------------ the knob

/// One knob in `range` at `value`, its edits counted (every edit becomes the value, as a caller would set it).
struct Dial {
    range: Range,
    value: f64,
    state: Option<Entity<KnobState>>,
    edits: Vec<Edit<f64>>,
}

/// Where the dial's centre sits (the padding, the label, half the dial).
const AT: (f32, f32) = (20.0 + 36.0, 20.0 + 16.0 + 2.0 + 20.0);

impl Render for Dial {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self
            .state
            .get_or_insert_with(|| window.use_keyed_state("dial", cx, |_, _| KnobState::new()))
            .clone();
        let this = cx.entity().downgrade();
        div()
            .size_full()
            .p(px(20.0))
            .bg(rgb(0x0002_0617))
            .font_family(theme::SANS)
            .child(
                knob("dial", "Longest utterance", &state, self.value, self.range)
                    .label("Utterance")
                    .format(|v| format!("{v:.0}").into())
                    .on_commit(move |e, _, app| {
                        let _ = this.update(app, |d, cx| {
                            d.edits.push(e);
                            d.value = e.to;
                            cx.notify();
                        });
                    }),
            )
    }
}

fn open_dial(gate: &mut Headless, range: Range, value: f64) -> (AnyWindowHandle, Entity<Dial>) {
    let mut dial = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · controls knob", 420.0, 160.0, |window, cx| {
            let d = cx.new(|_| Dial {
                range,
                value,
                state: None,
                edits: Vec::new(),
            });
            dial = Some(d.clone());
            cx.new(|cx| Root::new(d, window, cx))
        })
        .expect("the knob opens headless");
    (handle.into(), dial.expect("the knob"))
}

fn send(gate: &mut Headless, window: AnyWindowHandle, input: PlatformInput) {
    gate.app()
        .update_window(window, |_, window, cx| {
            window.dispatch_event(input, cx);
        })
        .expect("the window");
    gate.draw(window).expect("draws");
}

fn press(gate: &mut Headless, window: AnyWindowHandle, x: f32, y: f32) {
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

fn hover(gate: &mut Headless, window: AnyWindowHandle, y: f32, held: bool) {
    send(
        gate,
        window,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: point(px(AT.0), px(y)),
            pressed_button: held.then_some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }),
    );
}

fn edits(gate: &mut Headless, dial: &Entity<Dial>) -> (Vec<Edit<f64>>, f64) {
    gate.app().update(|cx| {
        let d = dial.read(cx);
        (d.edits.clone(), d.value)
    })
}

const UNIT: Range = Range::new(0.0, 100.0, 1.0);

#[test]
fn a_move_with_no_button_held_ends_a_lost_drag_once_and_moves_nothing_more() {
    let mut gate = support::headless();
    let (window, dial) = open_dial(&mut gate, UNIT, 40.0);
    press(&mut gate, window, AT.0, AT.1);
    hover(&mut gate, window, AT.1 - 50.0, true);
    // The release was lost: the pointer now moves with no button held.
    hover(&mut gate, window, AT.1 - 120.0, false);
    hover(&mut gate, window, AT.1 - 160.0, false);
    assert_eq!(
        edits(&mut gate, &dial),
        (
            vec![Edit {
                from: 40.0,
                to: 65.0
            }],
            65.0
        ),
        "one edit, where the drag was; the hover moves nothing"
    );
}

#[test]
fn a_press_anywhere_else_ends_a_stuck_drag() {
    let mut gate = support::headless();
    let (window, dial) = open_dial(&mut gate, UNIT, 40.0);
    press(&mut gate, window, AT.0, AT.1);
    hover(&mut gate, window, AT.1 - 50.0, true);
    press(&mut gate, window, 360.0, 140.0);
    assert_eq!(
        edits(&mut gate, &dial),
        (
            vec![Edit {
                from: 40.0,
                to: 65.0
            }],
            65.0
        )
    );
}

#[test]
fn keys_step_on_the_step_s_multiples_so_an_off_grid_minimum_still_reaches_the_defaults() {
    let mut gate = support::headless();
    // The gateway's longest utterance: 1 s to 300 s in 5 s steps; the default is 30 s.
    let (window, dial) = open_dial(&mut gate, Range::new(1_000.0, 300_000.0, 5_000.0), 25_000.0);
    assert!(
        tab_to(&mut gate, window, "Longest utterance"),
        "the knob takes the focus"
    );
    key(&mut gate, window, "up");
    assert_eq!(
        edits(&mut gate, &dial).1,
        30_000.0,
        "one step up from 25 s is 30 s"
    );
    key(&mut gate, window, "home");
    key(&mut gate, window, "up");
    assert_eq!(
        edits(&mut gate, &dial).1,
        5_000.0,
        "from the 1 s floor, the next step is 5 s"
    );
}

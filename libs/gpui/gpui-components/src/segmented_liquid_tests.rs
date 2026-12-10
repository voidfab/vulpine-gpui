//! The liquid strip's own state through a pick and a drag, headless (the state is the module's, so this reads it where
//! the integration test cannot).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, point, px, AppContext, Context, ElementId, IntoElement, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PlatformInput, Render,
    SharedString, Styled, Window,
};

use super::liquid::{drag_of, key, segments, state_of, strips_held};
use super::{liquid_frames_asked, segmented};
use crate::goo;

fn items() -> Vec<(SharedString, SharedString)> {
    vec![
        ("a".into(), "Alpha".into()),
        ("b".into(), "Bravo".into()),
        ("c".into(), "Charlie".into()),
    ]
}

struct View {
    id: SharedString,
    current: SharedString,
    picks: Rc<RefCell<Vec<SharedString>>>,
}

impl View {
    fn on(current: &str) -> (Self, Rc<RefCell<Vec<SharedString>>>) {
        let picks = Rc::<RefCell<Vec<SharedString>>>::default();
        (
            View {
                id: "diag-strip".into(),
                current: current.to_string().into(),
                picks: picks.clone(),
            },
            picks,
        )
    }
}

impl Render for View {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let picks = self.picks.clone();
        div().size_full().p_4().child(segmented(
            self.id.clone(),
            "Diag",
            &items(),
            &self.current,
            Rc::new(move |key, _, _| picks.borrow_mut().push(key.clone())),
        ))
    }
}

fn mouse(
    gate: &mut vulpine_gpui_gate::gate::Headless,
    window: gpui::AnyWindowHandle,
    input: gpui::PlatformInput,
) {
    gate.app()
        .update_window(window, |_, window, cx| {
            window.dispatch_event(input, cx);
        })
        .expect("the window");
}

fn down(x: f32) -> PlatformInput {
    PlatformInput::MouseDown(MouseDownEvent {
        button: MouseButton::Left,
        position: point(px(x), px(16.0 + 10.0)),
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    })
}

fn drag_to(x: f32) -> PlatformInput {
    PlatformInput::MouseMove(MouseMoveEvent {
        position: point(px(x), px(16.0 + 10.0)),
        pressed_button: Some(MouseButton::Left),
        modifiers: Modifiers::default(),
    })
}

fn up(x: f32) -> PlatformInput {
    PlatformInput::MouseUp(MouseUpEvent {
        button: MouseButton::Left,
        position: point(px(x), px(16.0 + 10.0)),
        modifiers: Modifiers::default(),
        click_count: 1,
    })
}

#[test]
fn a_pick_moves_the_indicator_as_goo_and_it_rests() {
    let mut gate = crate::test_gate::headless();
    let handle = gate
        .open("liquid strip", 320.0, 60.0, |_, cx| {
            cx.new(|_| View::on("a").0)
        })
        .expect("opens");
    let window = handle.into();
    let k = key(&ElementId::from("diag-strip"), &items());
    let mut t = 5.0;
    goo::hold_clock(Some(t));
    gate.draw(window).expect("draws");
    let first = state_of(&k);
    assert_eq!(
        first,
        Some((Some(0), false, 3, false)),
        "at rest on Alpha, every segment laid out"
    );
    // the app may draw as the pick's effects flush: count from before it
    let (asked, painted) = (liquid_frames_asked(), goo::this_thread().paints);
    gate.app()
        .update(|cx| {
            handle.update(cx, |v, _, cx| {
                v.current = "c".into();
                cx.notify();
            })
        })
        .expect("picks");
    t += 1.0 / 60.0;
    goo::hold_clock(Some(t));
    gate.draw(window).expect("draws");
    gate.capture(window).expect("captures");
    let picked = state_of(&k);
    assert_eq!(
        picked.map(|s| (s.0, s.1, s.3)),
        Some((Some(2), true, true)),
        "moving on a trail"
    );
    assert!(liquid_frames_asked() > asked, "a frame asked");
    assert!(goo::this_thread().paints > painted, "goo painted");
    let mut frames = 0;
    while state_of(&k).is_some_and(|s| s.1) && frames < 240 {
        gate.app()
            .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
            .expect("frames");
        t += 1.0 / 60.0;
        goo::hold_clock(Some(t));
        gate.draw(window).expect("draws");
        frames += 1;
    }
    assert!(frames < 180, "it rests ({frames})");
    goo::hold_clock(None);
}

#[test]
fn a_drag_holds_the_pointer_and_moves_the_indicator() {
    let mut gate = crate::test_gate::headless();
    let handle = gate
        .open("liquid strip drag", 320.0, 60.0, |_, cx| {
            cx.new(|_| View::on("a").0)
        })
        .expect("opens");
    let window = handle.into();
    let k = key(&ElementId::from("diag-strip"), &items());
    goo::hold_clock(Some(7.0));
    gate.draw(window).expect("draws");
    // the strip sits 16 px in (p_4); its first segment's middle is a little further
    mouse(&mut gate, window, down(30.0));
    let pressed = drag_of(&k);
    for x in [40.0, 60.0, 90.0] {
        mouse(&mut gate, window, drag_to(x));
    }
    let moved = drag_of(&k);
    let painted = goo::this_thread().paints;
    goo::hold_clock(Some(7.0 + 1.0 / 60.0));
    gate.draw(window).expect("draws");
    gate.capture(window).expect("captures");
    assert_eq!(
        pressed.map(|d| (d.0, d.1)),
        Some((30.0, false)),
        "the press starts a drag where it pressed, not yet moved"
    );
    assert_eq!(
        moved.map(|d| (d.0, d.1)),
        Some((90.0, true)),
        "the moves make it a drag, held at the last move"
    );
    assert!(
        goo::this_thread().paints > painted,
        "the frame after the moves paints the goo"
    );
    goo::hold_clock(None);
}

/// A frame drawn after the press and after every move (as a live window draws): the drag holds each move's x, each
/// move's frame paints the goo and asks for another, and the release picks the segment nearest the pointer, once.
#[test]
fn a_drag_frame_by_frame_keeps_its_state() {
    let mut gate = crate::test_gate::headless();
    let (view, picks) = View::on("a");
    let handle = gate
        .open("liquid strip drag frames", 320.0, 60.0, move |_, cx| {
            cx.new(|_| view)
        })
        .expect("opens");
    let window: gpui::AnyWindowHandle = handle.into();
    let k = key(&ElementId::from("diag-strip"), &items());
    let mut t = 9.0;
    let mut frame = |gate: &mut vulpine_gpui_gate::gate::Headless| {
        t += 1.0 / 60.0;
        goo::hold_clock(Some(t));
        gate.draw(window).expect("draws");
        gate.capture(window).expect("captures");
        gate.app()
            .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
            .expect("frames")
    };
    frame(&mut gate);
    mouse(&mut gate, window, down(30.0));
    assert_eq!(
        drag_of(&k).map(|d| (d.0, d.1, d.2)),
        Some((30.0, false, true))
    );
    frame(&mut gate);
    assert_eq!(
        drag_of(&k).map(|d| d.1),
        Some(false),
        "a frame alone does not make the press a drag"
    );
    let last = 140.0;
    for x in [40.0, 60.0, 90.0, last] {
        mouse(&mut gate, window, drag_to(x));
        assert_eq!(
            drag_of(&k).map(|d| (d.0, d.1)),
            Some((x, true)),
            "the drag holds {x}"
        );
        let painted = goo::this_thread().paints;
        let asked = frame(&mut gate);
        assert!(
            asked > 0,
            "the frame after the move to {x} asks for another"
        );
        assert!(
            goo::this_thread().paints > painted,
            "the frame after the move to {x} paints the goo"
        );
        assert_eq!(
            state_of(&k).map(|s| s.0),
            Some(Some(0)),
            "no pick while it drags"
        );
    }
    let bounds = segments(&k);
    let want = (0..bounds.len())
        .min_by(|&a, &b| {
            let d = |i: usize| (f32::from(bounds[i].expect("laid out").center().x) - last).abs();
            d(a).total_cmp(&d(b))
        })
        .expect("segments");
    mouse(&mut gate, window, up(last));
    assert_eq!(drag_of(&k), None, "the release ends the drag");
    assert_eq!(
        *picks.borrow(),
        vec![items()[want].0.clone()],
        "the release picks the segment nearest {last}, once"
    );
    goo::hold_clock(None);
}

/// A strip no longer drawn leaves the strips' map: a strip drawn under twelve ids in turn leaves at most the last few.
#[test]
fn the_map_lets_go_of_strips_no_longer_drawn() {
    let mut gate = crate::test_gate::headless();
    let handle = gate
        .open("liquid strip ids", 320.0, 60.0, |_, cx| {
            cx.new(|_| View::on("a").0)
        })
        .expect("opens");
    let window: gpui::AnyWindowHandle = handle.into();
    let before = strips_held();
    for i in 0..12 {
        gate.app()
            .update(|cx| {
                handle.update(cx, |v, _, cx| {
                    v.id = format!("evict-{i}").into();
                    cx.notify();
                })
            })
            .expect("a new id");
        gate.draw(window).expect("draws");
    }
    gate.draw(window).expect("draws");
    let held = strips_held() - before.min(strips_held());
    assert!(
        held <= 3,
        "twelve ids drawn in turn leave {held} strips held"
    );
}

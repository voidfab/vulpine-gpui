//! Older turns put in above what the reader is reading leave it where it is on screen, in the frame that draws them; a
//! reader on the tail stays on the tail; a new look keeps the place.

use gpui::{
    point, px, size, AppContext, Bounds, Pixels, ScrollHandle, TestAppContext, TestDispatcher,
    VisualTestContext, WindowHandle,
};

use vulpine_gpui_convo_panel::{ConvoPanel, Input, Reply, ReplyState, Tokens, Turn, UserLine};

fn context() -> TestAppContext {
    let dispatcher = TestDispatcher::new(0);
    std::mem::forget(dispatcher.clone());
    TestAppContext::build(dispatcher, None)
}

/// A kept turn: a line asked and a two-paragraph reply (tall enough that a few fill the transcript).
fn kept(n: usize) -> Turn {
    Turn {
        key: Some(format!("k{n}")),
        user: Some(UserLine {
            text: format!("question number {n}"),
            state: vulpine_gpui_convo_panel::LineState::Settled,
            note: None,
        }),
        reply: Some(Reply {
            state: ReplyState::Done,
            voice: None,
            text: format!("Answer {n}.\n\nA second paragraph so the turn has some height to it."),
        }),
        ..Turn::default()
    }
}

/// One whole frame (the headless platform has no display link to ask for it), drawn through the window's erased handle:
/// the panel itself is not leased while it renders.
fn draw(cx: &mut TestAppContext, window: WindowHandle<ConvoPanel>) {
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| {
        let _ = window.draw(cx);
    })
    .unwrap();
}

fn entry(
    cx: &mut TestAppContext,
    window: WindowHandle<ConvoPanel>,
    id: u64,
) -> Option<Bounds<Pixels>> {
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.debug_bounds(Box::leak(
        format!("convo-panel-entry-{id}").into_boxed_str(),
    ))
}

/// Ten kept turns (ids 0..=9), drawn, then scrolled `down` points from the top and drawn again.
fn open_scrolled(cx: &mut TestAppContext, down: f32) -> WindowHandle<ConvoPanel> {
    let window = cx.open_window(size(px(390.0), px(600.0)), |_, _| {
        ConvoPanel::new(Tokens::slate(), Input::open("Say something")).without_mark()
    });
    window
        .update(cx, |panel, _, cx| panel.restore((0..10).map(kept), cx))
        .unwrap();
    draw(cx, window);
    // The handle is set from outside the panel's update (a set offset marks the panel to draw again).
    handle(cx, window).set_offset(point(px(0.0), px(-down)));
    draw(cx, window);
    window
}

/// The panel's scroll handle (a clone: reads and sets happen outside the panel's update).
fn handle(cx: &mut TestAppContext, window: WindowHandle<ConvoPanel>) -> ScrollHandle {
    window
        .update(cx, |panel, _, _| panel.scroll_handle().clone())
        .unwrap()
}

/// How far down the reader is, and the most they can be.
fn scrolled(cx: &mut TestAppContext, window: WindowHandle<ConvoPanel>) -> (f32, f32) {
    let h = handle(cx, window);
    (-f32::from(h.offset().y), f32::from(h.max_offset().y))
}

#[test]
fn older_turns_above_leave_the_line_being_read_where_it_is() {
    let mut cx = context();
    let window = open_scrolled(&mut cx, 400.0);
    let before = entry(&mut cx, window, 4).expect("turn 4 is drawn");
    let added = window
        .update(&mut cx, |panel, _, cx| {
            panel.restore_before((100..103).map(kept), cx)
        })
        .unwrap();
    assert_eq!(added, 3);
    // One frame: the one that draws the older turns.
    cx.update_window(window.into(), |_, window, cx| {
        let _ = window.draw(cx);
    })
    .unwrap();
    let after = entry(&mut cx, window, 4).expect("turn 4 is still drawn");
    assert!(
        (after.origin.y - before.origin.y).abs() <= px(0.5),
        "turn 4 stayed under the reader's eye: {before:?} then {after:?}"
    );
    // The older turns are above it, scrolled out of view.
    let older = entry(&mut cx, window, 10).expect("the older turns are laid out");
    assert!(older.origin.y < before.origin.y, "{older:?}");
    let (y, _) = scrolled(&mut cx, window);
    assert!(
        y > 400.0 + 100.0,
        "the scroll moved down by the older turns' height: {y}"
    );
    // At rest the next frame moves nothing.
    draw(&mut cx, window);
    let rest = entry(&mut cx, window, 4).unwrap();
    assert!(
        (rest.origin.y - after.origin.y).abs() <= px(0.5),
        "{rest:?}"
    );
}

#[test]
fn a_reader_on_the_tail_stays_on_the_tail() {
    let mut cx = context();
    let window = open_scrolled(&mut cx, 1.0e6);
    let last = entry(&mut cx, window, 9).expect("the newest turn is drawn");
    window
        .update(&mut cx, |panel, _, cx| {
            panel.restore_before((100..106).map(kept), cx)
        })
        .unwrap();
    draw(&mut cx, window);
    let after = entry(&mut cx, window, 9).unwrap();
    assert!(
        (after.origin.y - last.origin.y).abs() <= px(0.5),
        "{last:?} then {after:?}"
    );
}

#[test]
fn turns_into_an_empty_transcript_land_at_the_tail() {
    let mut cx = context();
    let window = cx.open_window(size(px(390.0), px(600.0)), |_, _| {
        ConvoPanel::new(Tokens::slate(), Input::open("Say something")).without_mark()
    });
    draw(&mut cx, window);
    window
        .update(&mut cx, |panel, _, cx| {
            panel.restore_before((0..10).map(kept), cx)
        })
        .unwrap();
    draw(&mut cx, window);
    let (y, max) = scrolled(&mut cx, window);
    assert!(
        max > 0.0 && (max - y).abs() <= 0.5,
        "at the tail: {y} of {max}"
    );
}

#[test]
fn a_new_look_keeps_the_place_and_the_tail() {
    let mut cx = context();
    let window = open_scrolled(&mut cx, 300.0);
    let mut bigger = Tokens::slate();
    bigger.fonts.size_body += 4.0;
    window
        .update(&mut cx, |panel, _, cx| panel.set_look(bigger.clone(), cx))
        .unwrap();
    draw(&mut cx, window);
    let (y, _) = scrolled(&mut cx, window);
    assert!(
        (y - 300.0).abs() <= 0.5,
        "a reader mid-way keeps their distance: {y}"
    );

    let window = open_scrolled(&mut cx, 1.0e6);
    window
        .update(&mut cx, |panel, _, cx| panel.set_look(bigger.clone(), cx))
        .unwrap();
    draw(&mut cx, window);
    let (y, max) = scrolled(&mut cx, window);
    assert!(
        (max - y).abs() <= 0.5,
        "a reader on the tail stays on it: {y} of {max}"
    );
}

/// Of: a turn that asks for the tail in the same tick as older turns go in above ends at the tail.
#[test]
fn a_tail_asked_for_in_the_same_tick_wins_over_a_prepend() {
    let mut cx = context();
    let window = open_scrolled(&mut cx, 400.0);
    window
        .update(&mut cx, |panel, _, cx| {
            panel.apply(
                vulpine_gpui_convo_panel::PanelEvent::Heard {
                    text: "and tomorrow".into(),
                    heard: vulpine_gpui_convo_panel::Heard::Final,
                },
                cx,
            );
            panel.restore_before((100..103).map(kept), cx);
        })
        .unwrap();
    draw(&mut cx, window);
    let (y, max) = scrolled(&mut cx, window);
    assert!(
        (max - y).abs() <= 0.5,
        "the new turn is in view: {y} of {max}"
    );
}

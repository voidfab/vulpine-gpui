//! A host that publishes the panel to assistive technology itself hears where every readable or
//! pressable piece is drawn, in reading order, when that changes; and a piece out of the transcript's sight is scrolled
//! into it on the host's word.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{px, size, AppContext, Role, TestAppContext, TestDispatcher, WindowHandle};

use vulpine_gpui_convo_panel::{
    ChipState, ConvoPanel, Heard, Input, PanelEvent, PanelPiece, Reply, ReplyState, Tokens, Turn,
    UserLine,
};

fn context() -> TestAppContext {
    let dispatcher = TestDispatcher::new(0);
    std::mem::forget(dispatcher.clone());
    TestAppContext::build(dispatcher, None)
}

fn draw(cx: &mut TestAppContext, window: WindowHandle<ConvoPanel>) {
    cx.run_until_parked();
    cx.update_window(window.into(), |_, window, cx| {
        let _ = window.draw(cx);
    })
    .unwrap();
}

type Told = Rc<RefCell<Vec<Vec<PanelPiece>>>>;

fn open(cx: &mut TestAppContext, heard: &Told, input: Input) -> WindowHandle<ConvoPanel> {
    let heard = heard.clone();
    cx.open_window(size(px(390.0), px(600.0)), move |_, _| {
        ConvoPanel::new(Tokens::slate(), input)
            .without_mark()
            .on_send(|_, _| {})
            .on_placed(move |list, _, _| heard.borrow_mut().push(list.to_vec()))
    })
}

fn ids(list: &[PanelPiece]) -> Vec<&str> {
    list.iter().map(|p| p.id.as_ref()).collect()
}

fn find<'a>(list: &'a [PanelPiece], id: &str) -> &'a PanelPiece {
    list.iter()
        .find(|p| p.id.as_ref() == id)
        .unwrap_or_else(|| panic!("{id} in {:?}", ids(list)))
}

#[test]
fn every_piece_is_placed_in_reading_order_with_its_role_and_words() {
    let mut cx = context();
    let heard = Told::default();
    let window = open(&mut cx, &heard, Input::open("Say something"));
    window
        .update(&mut cx, |panel, _, cx| {
            panel.apply_all(
                [
                    PanelEvent::Heard {
                        text: "what is the week like".into(),
                        heard: Heard::Final,
                    },
                    PanelEvent::ToolStarted {
                        words: "forecast".into(),
                    },
                    PanelEvent::ToolEnded {
                        state: ChipState::Ok,
                        ms: Some(84),
                    },
                    PanelEvent::ReplyStarted {
                        turn: "t1".into(),
                        voice: None,
                    },
                    PanelEvent::ReplyDelta {
                        turn: "t1".into(),
                        text: "Mild and dry.".into(),
                    },
                    PanelEvent::ReplyDone { turn: "t1".into() },
                    PanelEvent::Notice {
                        code: "brain_slow".into(),
                        words: "The brain took long.".into(),
                    },
                ],
                cx,
            )
        })
        .unwrap();
    draw(&mut cx, window);
    let list = heard.borrow().last().cloned().expect("the host heard");
    let order = ids(&list);
    let at = |id: &str| order.iter().position(|o| *o == id).unwrap();
    let you = order.iter().find(|id| id.starts_with("you-")).unwrap();
    let reply = order.iter().find(|id| id.starts_with("reply-")).unwrap();
    let tools = order.iter().find(|id| id.starts_with("tools-")).unwrap();
    let notice = order.iter().find(|id| id.starts_with("notice-")).unwrap();
    assert_eq!(order[0], "header", "the header first: {order:?}");
    assert!(at(you) < at(tools) && at(tools) < at(reply) && at(reply) < at(notice));
    assert_eq!(
        &order[order.len() - 2..],
        ["composer", "composer-send"],
        "the input row last"
    );
    let you = find(&list, you);
    assert_eq!(
        (you.role, you.name.as_ref(), you.value.as_ref(), you.scrolls),
        (Role::Paragraph, "You said", "what is the week like", true)
    );
    let reply = find(&list, reply);
    assert_eq!(
        (reply.name.as_ref(), reply.value.as_ref()),
        ("Reply", "Mild and dry.")
    );
    assert!(
        find(&list, tools).value.contains("forecast"),
        "{:?}",
        find(&list, tools)
    );
    let field = find(&list, "composer");
    assert_eq!(
        (field.role, field.name.as_ref(), field.scrolls),
        (Role::MultilineTextInput, "Message", false)
    );
    assert!(field.pressable() && find(&list, "composer-send").pressable());
    assert!(!you.pressable());
    // Every piece has a frame inside the window, the field under the transcript.
    for piece in &list {
        assert!(
            !piece.bounds.is_empty(),
            "{} has no frame: {:?}",
            piece.id,
            piece.bounds
        );
    }
    assert!(field.bounds.top() > you.bounds.bottom());
    // Nothing changed: the host is not told again.
    let told = heard.borrow().len();
    window.update(&mut cx, |_, _, cx| cx.notify()).unwrap();
    draw(&mut cx, window);
    assert_eq!(heard.borrow().len(), told, "told only of a change");
    // The draft is the field's words.
    window
        .update(&mut cx, |panel, _, cx| panel.set_draft("hello there", cx))
        .unwrap();
    draw(&mut cx, window);
    let list = heard.borrow().last().cloned().unwrap();
    assert_eq!(find(&list, "composer").value.as_ref(), "hello there");
}

#[test]
fn a_read_only_input_row_is_placed_as_its_reason_and_has_no_send() {
    let mut cx = context();
    let heard = Told::default();
    let window = open(&mut cx, &heard, Input::read_only("Pair a gateway to type"));
    draw(&mut cx, window);
    let list = heard.borrow().last().cloned().expect("the host heard");
    let field = find(&list, "composer");
    assert_eq!(
        (field.role, field.value.as_ref()),
        (Role::Status, "Pair a gateway to type")
    );
    assert!(!ids(&list).contains(&"composer-send"));
}

#[test]
fn a_panel_no_host_listens_to_records_nothing() {
    let mut cx = context();
    let window = cx.open_window(size(px(390.0), px(600.0)), |_, _| {
        ConvoPanel::new(Tokens::slate(), Input::open("Say something")).without_mark()
    });
    draw(&mut cx, window);
    let placed = window
        .update(&mut cx, |panel, _, _| panel.placed())
        .unwrap();
    assert!(placed.is_empty());
}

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

#[test]
fn a_piece_out_of_sight_is_scrolled_into_the_transcripts_sight() {
    let mut cx = context();
    let heard = Told::default();
    let window = open(&mut cx, &heard, Input::open("Say something"));
    window
        .update(&mut cx, |panel, _, cx| panel.restore((0..10).map(kept), cx))
        .unwrap();
    draw(&mut cx, window);
    draw(&mut cx, window);
    let (list, frame) = window
        .update(&mut cx, |panel, _, _| {
            (panel.placed(), panel.transcript_frame())
        })
        .unwrap();
    let frame = frame.expect("the transcript's frame");
    let first = find(&list, "you-0").bounds;
    assert!(
        first.bottom() < frame.top(),
        "on the tail, the first turn is above sight: {first:?} {frame:?}"
    );
    // In sight already: nothing to do.
    let newest = list
        .iter()
        .rev()
        .find(|p| p.id.starts_with("reply-"))
        .unwrap()
        .id
        .clone();
    assert!(!window
        .update(&mut cx, |panel, _, cx| panel.reveal(&newest, cx))
        .unwrap());
    assert!(window
        .update(&mut cx, |panel, _, cx| panel.reveal("you-0", cx))
        .unwrap());
    draw(&mut cx, window);
    let list = heard.borrow().last().cloned().unwrap();
    let first = find(&list, "you-0").bounds;
    assert!(
        first.top() >= frame.top() && first.bottom() <= frame.bottom(),
        "now in sight: {first:?} {frame:?}"
    );
    // Not a piece the panel drew: nothing.
    assert!(!window
        .update(&mut cx, |panel, _, cx| panel.reveal("composer", cx))
        .unwrap());
}

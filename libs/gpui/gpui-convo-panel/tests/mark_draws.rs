//! The header's mark in GPUI's headless test context: it asks for frames while the turn is in a looping phase, none
//! once idle has played, none under Reduce Motion, and it follows a new look.

use gpui::{px, size, AppContext, TestAppContext, TestDispatcher, WindowHandle};

use vulpine_gpui_convo_panel::{ConvoPanel, Input, PanelEvent, Tokens};

fn context() -> TestAppContext {
    let dispatcher = TestDispatcher::new(0);
    std::mem::forget(dispatcher.clone());
    TestAppContext::build(dispatcher, None)
}

fn open(cx: &mut TestAppContext, panel: ConvoPanel) -> WindowHandle<ConvoPanel> {
    cx.open_window(size(px(360.0), px(480.0)), move |_, _| panel)
}

/// One whole frame, through the window (the root view is not held, so a dirty panel renders).
fn draw(cx: &mut TestAppContext, w: WindowHandle<ConvoPanel>) {
    cx.update_window(w.into(), |_, window, cx| {
        let _ = window.draw(cx);
    })
    .unwrap();
}

fn frames(cx: &mut TestAppContext, w: WindowHandle<ConvoPanel>) -> usize {
    w.update(cx, |p, _, cx| {
        p.mark_view().map_or(0, |v| v.read(cx).frames_asked())
    })
    .unwrap()
}

fn advance(cx: &mut TestAppContext, w: WindowHandle<ConvoPanel>, seconds: f64) {
    for _ in 0..(seconds * 30.0) as usize {
        w.update(cx, |p, _, cx| {
            if let Some(v) = p.mark_view() {
                v.update(cx, |v, cx| v.advance(1.0 / 30.0, cx));
            }
        })
        .unwrap();
    }
}

fn phase(cx: &mut TestAppContext, w: WindowHandle<ConvoPanel>, word: &str) {
    w.update(cx, |p, _, cx| p.apply(PanelEvent::Phase(word.into()), cx))
        .unwrap();
}

fn panel() -> ConvoPanel {
    ConvoPanel::new(Tokens::slate(), Input::open("Say something")).with_manual_mark_clock()
}

#[test]
fn the_mark_moves_with_the_turn_and_rests_at_idle() {
    let mut cx = context();
    let w = open(&mut cx, panel());
    draw(&mut cx, w);
    assert!(
        w.update(&mut cx, |p, _, _| p.mark_view().is_some())
            .unwrap(),
        "the header draws a mark"
    );
    // idle plays once (a blink and an ear), then rests
    advance(&mut cx, w, 2.0);
    draw(&mut cx, w);
    let rested = frames(&mut cx, w);
    draw(&mut cx, w);
    draw(&mut cx, w);
    assert_eq!(frames(&mut cx, w), rested, "no frame at rest");
    // thinking loops while the turn is in it
    phase(&mut cx, w, "thinking");
    draw(&mut cx, w);
    advance(&mut cx, w, 0.5);
    draw(&mut cx, w);
    let thinking = frames(&mut cx, w);
    assert!(
        thinking > rested,
        "thinking asks for frames: {rested} then {thinking}"
    );
    assert!(w
        .update(&mut cx, |p, _, cx| p
            .mark_view()
            .is_some_and(|v| v.read(cx).needs_frame(cx)))
        .unwrap());
    // back to idle: one more play, then rest again
    phase(&mut cx, w, "idle");
    advance(&mut cx, w, 2.0);
    draw(&mut cx, w);
    let again = frames(&mut cx, w);
    draw(&mut cx, w);
    assert_eq!(frames(&mut cx, w), again, "rests again after idle");
}

#[test]
fn reduce_motion_holds_the_mark_still() {
    let mut cx = context();
    cx.update(|cx| cx.set_reduce_motion(true));
    let w = open(&mut cx, panel());
    phase(&mut cx, w, "speaking");
    draw(&mut cx, w);
    draw(&mut cx, w);
    assert_eq!(frames(&mut cx, w), 0, "Reduce Motion asks for nothing");
}

#[test]
fn a_host_mark_replaces_the_fox_and_none_hides_it() {
    let mut cx = context();
    let bad = ConvoPanel::new(Tokens::slate(), Input::open("Say something")).with_mark(b"{}");
    assert!(bad.is_err(), "a document that is not a Lottie is refused");
    let w = open(
        &mut cx,
        ConvoPanel::new(Tokens::slate(), Input::open("Say something")).without_mark(),
    );
    draw(&mut cx, w);
    assert!(w
        .update(&mut cx, |p, _, _| p.mark_view().is_none())
        .unwrap());
}

/// An animated star from 5 to a billion points: over a mark's limits, refused when read, never drawn.
const HOSTILE: &[u8] = br#"{"v":"5.7.4","fr":30,"ip":0,"op":30,"w":64,"h":64,"layers":[{"ty":4,"ind":1,"ip":0,"op":30,"st":0,"ks":{},"shapes":[{"ty":"gr","it":[{"ty":"sr","sy":1,"d":1,"p":{"a":0,"k":[32,32]},"or":{"a":0,"k":20},"ir":{"a":0,"k":10},"os":{"a":0,"k":0},"is":{"a":0,"k":0},"r":{"a":0,"k":0},"pt":{"a":1,"k":[{"t":0,"s":[5]},{"t":30,"s":[1000000000]}]}},{"ty":"fl","c":{"a":0,"k":[1,0,0,1]},"o":{"a":0,"k":100}},{"ty":"tr"}]}]}]}"#;

#[test]
fn a_hostile_host_mark_is_refused_with_its_error_and_the_fox_stays() {
    assert!(matches!(
        ConvoPanel::new(Tokens::slate(), Input::open("Say something")).with_mark(HOSTILE),
        Err(vulpine_gpui_surface::vector::Error::Limit { .. })
    ));
    let mut cx = context();
    let w = open(&mut cx, panel());
    draw(&mut cx, w);
    let scene = |cx: &mut TestAppContext| {
        w.update(cx, |p, _, cx| {
            p.mark_view().map(|v| v.read(cx).player().scene().clone())
        })
        .unwrap()
        .expect("a mark")
    };
    let fox = scene(&mut cx);
    w.update(&mut cx, |p, _, cx| {
        p.load_mark(HOSTILE.to_vec(), cx).detach()
    })
    .unwrap();
    cx.run_until_parked();
    draw(&mut cx, w);
    assert!(
        std::sync::Arc::ptr_eq(&fox, &scene(&mut cx)),
        "the fox stays"
    );
    // a good host mark read off the main thread takes the fox's place
    w.update(&mut cx, |p, _, cx| {
        p.load_mark(vulpine_gpui_convo_panel::mark::FOX_MARK.to_vec(), cx)
            .detach()
    })
    .unwrap();
    cx.run_until_parked();
    draw(&mut cx, w);
    assert!(
        !std::sync::Arc::ptr_eq(&fox, &scene(&mut cx)),
        "read and put"
    );
}

#[test]
fn a_new_look_recolours_the_mark() {
    let mut cx = context();
    let w = open(&mut cx, panel());
    draw(&mut cx, w);
    let before = w
        .update(&mut cx, |p, _, cx| {
            p.mark_view().map(|v| v.read(cx).player().draws(28.0, 28.0))
        })
        .unwrap();
    let mut light = Tokens::slate();
    light.colors.page = gpui::rgb(0xf8fafc);
    light.colors.text = gpui::rgb(0x0f172a);
    light.colors.job_running = gpui::rgb(0x2563eb);
    w.update(&mut cx, |p, _, cx| p.set_look(light, cx)).unwrap();
    draw(&mut cx, w);
    let after = w
        .update(&mut cx, |p, _, cx| {
            p.mark_view().map(|v| v.read(cx).player().draws(28.0, 28.0))
        })
        .unwrap();
    let (before, after) = (before.expect("a mark"), after.expect("a mark"));
    assert_eq!(before.len(), after.len(), "the same shapes");
    assert_ne!(before[0].rgba, after[0].rgba, "in the new look's tones");
}

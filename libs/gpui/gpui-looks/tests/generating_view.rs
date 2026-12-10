//! The generating card in GPUI's headless test context: a loading card asks for redraws (one pending a window), a card
//! whose picture stands and a still under Reduce Motion ask for none, and a held clock (a capture's) schedules nothing.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    div, px, size, Context, IntoElement, ParentElement, Render, RenderImage, Styled,
    TestAppContext, TestDispatcher, Window, WindowHandle,
};
use vulpine_gpui_looks::generating::palette::ChannelOrder;
use vulpine_gpui_looks::generating::presets::{chromium_flow, Polarity};
use vulpine_gpui_looks::generating::view::{clock, generating, ticks};
use vulpine_gpui_looks::generating::Card;

struct Stage {
    cards: Vec<Rc<RefCell<Card>>>,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(self.cards.iter().map(|card| {
                div()
                    .w(px(240.0))
                    .h(px(150.0))
                    .child(generating(card.clone(), None))
            }))
    }
}

fn context() -> TestAppContext {
    let dispatcher = TestDispatcher::new(0);
    std::mem::forget(dispatcher.clone());
    TestAppContext::build(dispatcher, None)
}

fn open(cx: &mut TestAppContext, cards: Vec<Rc<RefCell<Card>>>) -> WindowHandle<Stage> {
    cx.open_window(size(px(260.0), px(480.0)), move |_, _| Stage { cards })
}

fn draw(cx: &mut TestAppContext, w: WindowHandle<Stage>) {
    w.update(cx, |_, window, cx| {
        let _ = window.draw(cx);
    })
    .unwrap();
}

fn card(seed: u32) -> Rc<RefCell<Card>> {
    Rc::new(RefCell::new(Card::new(
        chromium_flow(Polarity::Dark),
        seed,
        clock::now(),
    )))
}

#[test]
fn a_loading_card_asks_for_one_redraw_a_window() {
    let mut cx = context();
    let before = ticks();
    let w = open(&mut cx, vec![card(1), card(2), card(3)]);
    draw(&mut cx, w);
    let after = ticks();
    assert_eq!(after - before, 1, "three loading cards, one pending redraw");
}

#[test]
fn a_shown_card_and_a_still_ask_for_nothing() {
    let mut cx = context();
    let now = clock::now();
    let shown = card(4);
    shown.borrow_mut().arrive(
        now - 60.0,
        &[200, 120, 40, 255].repeat(16),
        4,
        4,
        ChannelOrder::Rgba,
    );
    let still = Rc::new(RefCell::new(
        Card::new(chromium_flow(Polarity::Light), 5, now).reduced(true),
    ));
    let before = ticks();
    let w = open(&mut cx, vec![shown.clone(), still]);
    draw(&mut cx, w);
    draw(&mut cx, w);
    assert_eq!(ticks(), before, "at rest: no redraw is scheduled");
    assert!(shown.borrow().resolved(clock::now()));
}

#[test]
fn a_held_clock_schedules_nothing() {
    let mut cx = context();
    clock::hold(Some(12.0));
    let before = ticks();
    let w = open(&mut cx, vec![card(6)]);
    draw(&mut cx, w);
    draw(&mut cx, w);
    clock::hold(None);
    assert_eq!(ticks(), before, "a capture steps the clock itself");
}

/// One card with its picture, drawn through the view as a host draws it.
struct Pictured {
    card: Rc<RefCell<Card>>,
    picture: Arc<RenderImage>,
}

impl Render for Pictured {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            div()
                .w(px(240.0))
                .h(px(150.0))
                .child(generating(self.card.clone(), Some(self.picture.clone()))),
        )
    }
}

#[test]
fn a_real_picture_arrives_through_the_view_unpremultiplied_and_rests() {
    // A RenderImage holds premultiplied BGRA; the palette is read from straight colour
    let mut cx = context();
    let bgra = [0u8, 0, 128, 128].repeat(40 * 30);
    let picture = Arc::new(RenderImage::new(vec![image::Frame::new(
        image::RgbaImage::from_raw(40, 30, bgra).expect("a 40 x 30 picture"),
    )]));
    // the picture arrives ten seconds ago on the cards' clock, so on the live clock it already stands
    let t0 = clock::now();
    clock::hold(Some(t0 - 10.0));
    let card = Rc::new(RefCell::new(Card::new(
        chromium_flow(Polarity::Dark),
        9,
        t0 - 11.0,
    )));
    let w = {
        let (card, picture) = (card.clone(), picture.clone());
        cx.open_window(size(px(260.0), px(200.0)), move |_, _| Pictured {
            card,
            picture,
        })
    };
    w.update(&mut cx, |_, window, cx| {
        let _ = window.draw(cx);
    })
    .unwrap();
    clock::hold(None);
    assert!(
        card.borrow().has_arrived(),
        "the view handed the card its picture"
    );
    let sampled = card.borrow().sampled().expect("a palette from the picture");
    assert_eq!(
        sampled.card_bg.to_u8(),
        [255, 0, 0],
        "half-transparent red is red, not premultiplied dark red"
    );
    let before = ticks();
    for _ in 0..2 {
        w.update(&mut cx, |_, window, cx| {
            let _ = window.draw(cx);
        })
        .unwrap();
    }
    assert!(card.borrow().resolved(clock::now()));
    assert_eq!(
        ticks(),
        before,
        "the picture stands: no redraw is scheduled"
    );
}

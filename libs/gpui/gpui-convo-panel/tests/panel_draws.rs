//! The whole panel drawn in GPUI's headless test context at a phone's size and a window's: the header, the transcript
//! and the input row each laid out inside the window, the input at the foot, and the transcript under the header.

use gpui::{
    px, size, Bounds, Pixels, TestAppContext, TestDispatcher, VisualTestContext, WindowHandle,
};

use vulpine_gpui_convo_panel::{
    Card, CardBlock, ChipState, ConvoPanel, Fact, Heard, Input, LinkRow, PanelEvent, Picture,
    Series, Tokens,
};

/// A test context whose scheduler outlives the app (the GPUI line's teardown waits on it otherwise).
fn context() -> TestAppContext {
    let dispatcher = TestDispatcher::new(0);
    std::mem::forget(dispatcher.clone());
    TestAppContext::build(dispatcher, None)
}

fn events() -> Vec<PanelEvent> {
    vec![
        PanelEvent::Phase("listening".into()),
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
        PanelEvent::Card(Card {
            title: "Week ahead".into(),
            summary: Some("Mild and dry until Thursday.".into()),
            blocks: vec![
                CardBlock::Facts(vec![Fact {
                    label: "high today".into(),
                    value: "18 °C".into(),
                }]),
                CardBlock::Table {
                    columns: vec!["day".into(), "high".into()],
                    rows: vec![vec!["Mon".into(), "18".into()]],
                },
            ],
        }),
        PanelEvent::ReplyStarted {
            turn: "t1".into(),
            voice: None,
        },
        PanelEvent::ReplyDelta {
            turn: "t1".into(),
            text: "## The week\n\nMild and dry.\n\n- rain on Friday\n\n```\nhigh 21\n```".into(),
        },
        PanelEvent::ReplyDone { turn: "t1".into() },
        PanelEvent::Notice {
            code: "brain_slow".into(),
            words: "The brain took long.".into(),
        },
    ]
}

fn open(cx: &mut TestAppContext, w: f32, h: f32, input: Input) -> WindowHandle<ConvoPanel> {
    let window = cx.open_window(size(px(w), px(h)), move |_, _| {
        ConvoPanel::new(Tokens::slate(), input).on_send(|_, _| {})
    });
    window
        .update(cx, |panel, _, cx| panel.apply_all(events(), cx))
        .unwrap();
    cx.run_until_parked();
    // One whole frame: the headless platform has no display link to ask for it.
    window
        .update(cx, |_, window, cx| {
            let _ = window.draw(cx);
        })
        .unwrap();
    window
}

fn bounds(vcx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    vcx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

fn assert_laid_out(cx: &mut TestAppContext, window: WindowHandle<ConvoPanel>, w: f32, h: f32) {
    let mut vcx = VisualTestContext::from_window(window.into(), cx);
    vcx.run_until_parked();
    let header = bounds(&mut vcx, "convo-panel-header");
    let log = bounds(&mut vcx, "convo-panel-log");
    let composer = bounds(&mut vcx, "convo-panel-composer");
    for (name, b) in [("header", header), ("log", log), ("composer", composer)] {
        assert!(
            b.origin.x >= px(0.0) && b.origin.x + b.size.width <= px(w + 0.5),
            "{name} fits the width: {b:?}"
        );
        assert!(
            b.origin.y >= px(0.0) && b.origin.y + b.size.height <= px(h + 0.5),
            "{name} fits the height: {b:?}"
        );
    }
    assert!(log.origin.y >= header.origin.y + header.size.height - px(0.5));
    assert!(composer.origin.y >= log.origin.y + log.size.height - px(0.5));
    assert!(
        log.size.height > px(0.0),
        "the transcript has room: {log:?}"
    );
    assert!(
        (composer.origin.y + composer.size.height - px(h)).abs() <= px(0.5),
        "the input row is the panel's foot: {composer:?}"
    );
}

#[test]
fn the_panel_draws_at_a_phones_size() {
    let mut cx = context();
    let window = open(&mut cx, 390.0, 844.0, Input::open("Say something"));
    let turns = window
        .update(&mut cx, |panel, _, _| panel.transcript().turns().count())
        .unwrap();
    assert_eq!(turns, 1);
    assert_laid_out(&mut cx, window, 390.0, 844.0);
}

#[test]
fn the_panel_draws_read_only_at_a_windows_size() {
    let mut cx = context();
    let window = open(
        &mut cx,
        440.0,
        600.0,
        Input::read_only("Read only: this panel observes a session"),
    );
    assert_laid_out(&mut cx, window, 440.0, 600.0);
}

/// A card's picture, line, sparkline and links blocks lay out inside a phone's width; the picture keeps its aspect once
/// its pixels are in the store, and draws its words before.
#[test]
fn a_picture_a_line_and_links_draw_at_a_phones_size() {
    let mut cx = context();
    let (w, h) = (390.0, 844.0);
    let card = Card {
        title: "A fennec fox".into(),
        summary: Some("PNG, 14 KB".into()),
        blocks: vec![
            CardBlock::Picture(Picture {
                key: "k-fox".into(),
                alt: "fennec.png".into(),
            }),
            CardBlock::Line {
                series: vec![Series {
                    label: "high".into(),
                    values: vec![18.0, 21.0, f64::NAN, 19.0],
                }],
                spark: false,
            },
            CardBlock::Line {
                series: vec![Series {
                    label: String::new(),
                    values: vec![1.0, 3.0, 2.0],
                }],
                spark: true,
            },
            CardBlock::Links(vec![LinkRow {
                label: "Fennec fox".into(),
                detail: Some("The smallest fox".into()),
                url: Some("https://en.wikipedia.org/wiki/Fennec_fox".into()),
            }]),
        ],
    };
    let window = cx.open_window(size(px(w), px(h)), move |_, _| {
        ConvoPanel::new(Tokens::slate(), Input::open("Say something")).on_send(|_, _| {})
    });
    window
        .update(&mut cx, |panel, _, cx| {
            panel.apply_all(
                [
                    PanelEvent::Heard {
                        text: "show me a fennec fox".into(),
                        heard: Heard::Final,
                    },
                    PanelEvent::Card(card),
                ],
                cx,
            )
        })
        .unwrap();
    let draw = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        window
            .update(cx, |_, window, cx| {
                let _ = window.draw(cx);
            })
            .unwrap();
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        bounds(&mut vcx, "convo-panel-picture")
    };
    let before = draw(&mut cx);
    assert!(
        before.size.height > px(0.0),
        "the words stand in: {before:?}"
    );
    let pixels = vulpine_gpui_convo_panel::pictures::decode(&png(400, 200), 1_280).unwrap();
    cx.update(|cx| vulpine_gpui_convo_panel::pictures::put("k-fox", pixels, cx));
    let after = draw(&mut cx);
    assert!(
        after.origin.x >= px(0.0) && after.origin.x + after.size.width <= px(w + 0.5),
        "the picture fits the width: {after:?}"
    );
    let aspect = f32::from(after.size.width) / f32::from(after.size.height);
    assert!(
        (aspect - 2.0).abs() < 0.05,
        "the picture keeps its aspect: {after:?}"
    );
    cx.update(vulpine_gpui_convo_panel::pictures::clear);
}

/// A picture the host draws live (a shader on its own surface) is a box of the height it asked for, the card's width,
/// holding the host's element; taken back, the card shows its words again.
#[test]
fn a_live_picture_is_the_hosts_element_in_a_box_of_its_height() {
    use gpui::{div, InteractiveElement, IntoElement, Styled};
    use std::rc::Rc;

    let mut cx = context();
    let (w, h) = (390.0, 844.0);
    let card = Card {
        title: "Plasma".into(),
        summary: Some("A plasma shader.".into()),
        blocks: vec![CardBlock::Picture(Picture {
            key: "visual-live".into(),
            alt: "A slow plasma".into(),
        })],
    };
    let window = cx.open_window(size(px(w), px(h)), move |_, _| {
        ConvoPanel::new(Tokens::slate(), Input::open("Say something")).on_send(|_, _| {})
    });
    window
        .update(&mut cx, |panel, _, cx| {
            panel.apply_all([PanelEvent::Card(card)], cx)
        })
        .unwrap();
    let draw = |cx: &mut TestAppContext, selector: &'static str| {
        cx.run_until_parked();
        window
            .update(cx, |_, window, cx| {
                let _ = window.draw(cx);
            })
            .unwrap();
        let mut vcx = VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        vcx.debug_bounds(selector)
    };
    assert!(draw(&mut cx, "host-live").is_none(), "nothing live yet");
    cx.update(|cx| {
        vulpine_gpui_convo_panel::pictures::put_live(
            "visual-live",
            180.0,
            Rc::new(|| {
                Some(
                    div()
                        .size_full()
                        .debug_selector(|| "host-live".into())
                        .into_any_element(),
                )
            }),
            cx,
        )
    });
    let live = draw(&mut cx, "host-live").expect("the host's element is drawn");
    assert!(
        (f32::from(live.size.height) - 180.0).abs() < 0.5,
        "the box is the height asked for: {live:?}"
    );
    assert!(
        live.origin.x >= px(0.0) && live.origin.x + live.size.width <= px(w + 0.5),
        "inside the width: {live:?}"
    );
    assert!(cx.update(|cx| vulpine_gpui_convo_panel::pictures::take_live("visual-live", cx)));
    assert!(
        draw(&mut cx, "host-live").is_none(),
        "taken back: the words again"
    );
    assert!(draw(&mut cx, "convo-panel-picture").is_some());
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        width,
        height,
        image::Rgba([200, 120, 40, 255]),
    ))
    .write_to(&mut out, image::ImageFormat::Png)
    .unwrap();
    out.into_inner()
}

/// A finished reply the host can replay shows a Play button under its head, and the button hands the host that turn's
/// key; a reply the host cannot replay (no audio kept) shows none.
#[test]
fn a_replayable_reply_shows_play_and_hands_its_turn_to_the_host() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let mut cx = context();
    let asked: Rc<RefCell<Vec<String>>> = Rc::default();
    let seen = asked.clone();
    let window = cx.open_window(size(px(390.0), px(844.0)), move |_, _| {
        ConvoPanel::new(Tokens::slate(), Input::open("Say something"))
            .on_replay(move |turn, _, _| seen.borrow_mut().push(turn.to_string()))
    });
    window
        .update(&mut cx, |panel, _, cx| panel.apply_all(events(), cx))
        .unwrap();
    let mut vcx = VisualTestContext::from_window(window.into(), &cx);
    vcx.run_until_parked();
    assert!(
        vcx.debug_bounds("convo-panel-replay").is_none(),
        "no button before the host says the reply can play"
    );
    window
        .update(&mut cx, |panel, _, cx| {
            assert!(panel.set_replayable(["t1".to_string()], None, cx));
            assert!(
                !panel.set_replayable(["t1".to_string()], None, cx),
                "the same set again changes nothing"
            );
        })
        .unwrap();
    let mut vcx = VisualTestContext::from_window(window.into(), &cx);
    vcx.run_until_parked();
    let play = vcx
        .debug_bounds("convo-panel-replay")
        .expect("a Play button under the finished reply");
    vcx.simulate_click(play.center(), gpui::Modifiers::none());
    assert_eq!(asked.borrow().as_slice(), ["t1"]);
}

/// A link row with an address is pressable only when the host wired an opener, and a press hands the host that address
/// (the phone opens a page.v1 card's page in the system browser); a row with no address, or a panel with no opener,
/// opens nothing.
#[test]
fn a_link_row_hands_its_address_to_the_hosts_opener() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let card = Card {
        title: "Retro weather".into(),
        summary: Some("A page the brain made".into()),
        blocks: vec![CardBlock::Links(vec![
            LinkRow {
                label: "Open the page".into(),
                detail: None,
                url: Some("https://pages.example/retro-weather".into()),
            },
            LinkRow {
                label: "No address".into(),
                detail: None,
                url: None,
            },
        ])],
    };
    let open_with = |opener: bool, cx: &mut TestAppContext| {
        let asked: Rc<RefCell<Vec<String>>> = Rc::default();
        let seen = asked.clone();
        let card = card.clone();
        let window = cx.open_window(size(px(390.0), px(844.0)), move |_, _| {
            let panel = ConvoPanel::new(Tokens::slate(), Input::open("Say something"));
            if opener {
                panel.on_open_link(move |url, _, _| seen.borrow_mut().push(url.to_string()))
            } else {
                panel
            }
        });
        window
            .update(cx, |panel, _, cx| {
                panel.apply_all(
                    [
                        PanelEvent::Heard {
                            text: "make me a weather page".into(),
                            heard: Heard::Final,
                        },
                        PanelEvent::Card(card),
                    ],
                    cx,
                )
            })
            .unwrap();
        let vcx = VisualTestContext::from_window(window.into(), cx);
        vcx.run_until_parked();
        (vcx, asked)
    };
    let mut cx = context();
    let (mut vcx, asked) = open_with(true, &mut cx);
    let row = vcx
        .debug_bounds("convo-panel-link-0")
        .expect("the row with an address is drawn as a link");
    assert!(
        vcx.debug_bounds("convo-panel-link-1").is_none(),
        "a row with no address is not a link"
    );
    vcx.simulate_click(row.center(), gpui::Modifiers::none());
    assert_eq!(
        asked.borrow().as_slice(),
        ["https://pages.example/retro-weather"]
    );
    let mut cx = context();
    let (mut vcx, asked) = open_with(false, &mut cx);
    assert!(
        vcx.debug_bounds("convo-panel-link-0").is_none(),
        "no opener: the row draws as before and opens nothing"
    );
    assert!(asked.borrow().is_empty());
}

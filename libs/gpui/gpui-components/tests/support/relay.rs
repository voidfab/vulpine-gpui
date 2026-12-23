//! A real grouped sidebar and a card driven by the selected key, on the presence clock.

use super::*;
use vulpine_gpui_components::card::Card;
use vulpine_gpui_components::elements::ItemState;
use vulpine_gpui_components::nav::{Entry, Group, Nav, NavStyle, OnSelect};

const PAGES: [(&str, &str, &str); 5] = [
    ("Overview", "All systems online", "4 rooms connected"),
    ("Listening", "Studio", "Voice activity detected"),
    ("Voices", "Evening", "A quiet voice for the study"),
    ("Rooms", "Studio", "2 speakers connected"),
    ("Activity", "Last hour", "18 conversations"),
];

struct Pages(SharedString);

impl Render for Pages {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = PAGES
            .iter()
            .map(|&(key, _, detail)| {
                let state = if key == self.0.as_ref() {
                    ItemState::Current
                } else {
                    ItemState::Open
                };
                Entry::new(key, key, detail, state)
            })
            .collect();
        let nav = Nav::new(vec![Group::new(Some("Workspace"), entries)]).unwrap();
        let this = cx.entity().downgrade();
        let pick: OnSelect = Rc::new(move |key, _, app| {
            this.update(app, |pages, cx| {
                pages.0 = key.clone();
                cx.notify();
            })
            .unwrap();
        });
        let style = NavStyle {
            edge: rgb(0xff853d),
            ground: rgb(0x442519),
            ..NavStyle::default()
        };
        let (list, relay) = nav.linked_list("places", "Pages", style, pick, None);
        let &(page, title, detail) = PAGES.iter().find(|p| p.0 == self.0.as_ref()).unwrap();
        let card = Card::new("destination", page, page).child(
            div()
                .p(px(18.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(20.))
                        .text_color(rgb(0xf1f5f9))
                        .child(title),
                )
                .child(div().text_color(rgb(0x94a3b8)).child(detail)),
        );
        div()
            .size_full()
            .bg(rgb(0x020617))
            .font_family(theme::SANS)
            .flex()
            .items_center()
            .px(px(20.))
            .gap(px(64.))
            .child(div().w(px(150.)).h(px(200.)).flex().flex_col().child(list))
            .child(div().flex_1().child(relay.card(card, window, cx)))
    }
}

fn pages(gate: &mut Headless) -> AnyWindowHandle {
    let window: WindowHandle<Root> = gate
        .open("navigation", 540., 252., |window, cx| {
            let view = cx.new(|_| Pages("Overview".into()));
            cx.new(|cx| Root::new(view, window, cx))
        })
        .unwrap();
    window.into()
}

#[test]
fn relay_moves_but_never_delays_content_or_runs_at_rest() {
    let _serial = serial();
    let mut gate = fading();
    hold_clock(Some(10.));
    let window = pages(&mut gate);
    assert_eq!(at(&mut gate, window, 10.), 0);
    let shot = gate.capture(window).unwrap();
    let gutter = shot.width() * 195 / 540;
    assert!(
        (0..shot.height()).any(|y| shot.get_pixel(gutter, y)[0] > 60),
        "the connection must cross the empty gutter, not clip to the card"
    );
    gate.activate(window, "Button", "Activity").unwrap();
    let moving = at(&mut gate, window, 10.01);
    assert!(has(&mut gate, window, "Region", "Activity"));
    assert!(moving > 0, "selection should start the relay");
    at(&mut gate, window, 10.11);
    gate.activate(window, "Button", "Listening").unwrap();
    assert!(at(&mut gate, window, 10.12) > 0);
    assert!(has(&mut gate, window, "Region", "Listening"));
    // The perimeter pulse lasts 1040 ms from the *second* pick.
    // Check both sides of the landing, including the final sweep.
    assert!(at(&mut gate, window, 11.14) > 0);
    assert_eq!(at(&mut gate, window, 11.16), 0);
    let settled = gate.capture(window).unwrap();
    assert_eq!(at(&mut gate, window, 11.18), 0);
    assert!(settled == gate.capture(window).unwrap());
    gate.activate(window, "Button", "Voices").unwrap();
    assert!(at(&mut gate, window, 11.38) > 0);
    land_at_once(true);
    assert_eq!(at(&mut gate, window, 11.39), 0);
    let parked = gate.capture(window).unwrap();
    land_at_once(false);
    assert_eq!(at(&mut gate, window, 11.55), 0);
    assert!(parked == gate.capture(window).unwrap());
    land_at_once(true);
    gate.activate(window, "Button", "Rooms").unwrap();
    assert_eq!(at(&mut gate, window, 11.6), 0);
    assert!(has(&mut gate, window, "Region", "Rooms"));
    hold_clock(None);
}

#[test]
#[ignore = "records the sidebar and card reel"]
fn relay_reel() {
    let _serial = serial();
    let mut gate = fading();
    hold_clock(Some(20.));
    let window = pages(&mut gate);
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "spark-relay");
    let mut reel = Reel::create(dir, Options::default()).unwrap();
    let timeline = Timeline::new(60)
        .frames("Overview", 36, Track::Rest)
        .frames("Activity", 72, Track::Rest)
        .frames("Listening", 66, Track::Rest)
        .frames("Rooms", 10, Track::Rest)
        .frames("Voices", 62, Track::Rest)
        .frames("Activity", 54, Track::Rest)
        .frames("Overview", 60, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        hold_clock(Some(20. + step.clock));
        gate.app()
            .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        if step.index != 0 && step.local == 0 {
            gate.activate(window, "Button", step.segment).unwrap();
        }
        Flow::Go
    })
    .unwrap();
    reel.finish().unwrap();
    hold_clock(None);
}

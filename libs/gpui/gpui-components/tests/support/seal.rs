//! An actual Confirm and keyboard presses. Only the unsolicited answer is supplied by the film.

use super::*;
use vulpine_gpui_components::confirm::{Confirm, Receipt, Step};
use vulpine_gpui_components::elements::button;
use vulpine_gpui_components::gpui::AnyElement;

const TITLE: &str = "Save the studio mix";
const SAVED: &str = "Studio mix saved to Evening.";
const DECLINED: &str = "Evening is read-only. Choose another preset.";

fn plan() -> Plan {
    Plan {
        id: "mix".into(),
        title: TITLE.into(),
        words: "Replace the Evening preset with this mix.".into(),
        confirm: "Save mix".into(),
    }
}

struct Desk(Confirm<()>);

impl Render for Desk {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let send = cx.entity().downgrade();
        let keep = send.clone();
        let content: AnyElement = match self.0.decision() {
            Some(decision) => decision
                .card(
                    "decision",
                    window,
                    cx,
                    move |_, app| {
                        send.update(app, |s, cx| {
                            assert!(s.0.confirm().is_some());
                            cx.notify();
                        })
                        .unwrap();
                    },
                    move |_, app| {
                        keep.update(app, |s, cx| {
                            assert!(s.0.keep());
                            cx.notify();
                        })
                        .unwrap();
                    },
                )
                .into_any_element(),
            None => button("review", "Review changes", "Review changes")
                .on_click(cx.listener(|s, _, _, cx| {
                    assert!(s.0.ask(plan(), ()));
                    cx.notify();
                }))
                .into_any_element(),
        };
        div()
            .size_full()
            .bg(rgb(0x060a16))
            .font_family(theme::SANS)
            .text_size(px(theme::SIZE_BODY))
            .text_color(rgb(0xe2e8f0))
            .flex()
            .flex_col()
            .justify_center()
            .px(px(26.))
            .child(content)
    }
}

fn desk(gate: &mut Headless) -> (AnyWindowHandle, Entity<Desk>) {
    hold_clock(Some(5.));
    let mut desk = None;
    let w: WindowHandle<Root> = gate
        .open("Review", 510., 222., |window, cx| {
            let view = cx.new(|_| Desk(Confirm::new()));
            desk = Some(view.clone());
            cx.new(|cx| Root::new(view, window, cx))
        })
        .unwrap();
    let w = w.into();
    assert_eq!(at(gate, w, 5.), 0);
    (w, desk.unwrap())
}

fn key(gate: &mut Headless, w: AnyWindowHandle, name: &str) {
    gate.activate(w, "Button", name).unwrap();
}

fn answer(gate: &mut Headless, view: &Entity<Desk>, answer: Option<Receipt>) {
    gate.app().update(|cx| {
        view.update(cx, |s, cx| {
            assert!(match answer {
                Some(r) => s.0.settle(r),
                None => s.0.ask(plan(), ()),
            });
            cx.notify();
        })
    });
}

#[test]
fn seal_review_keep_never_sends_or_leaves_targets() {
    let _lock = serial();
    let mut gate = fading();
    let (w, view) = desk(&mut gate);
    key(&mut gate, w, "Review changes");
    let tree = gate.tree(w).unwrap();
    let region = tree.one("Region", TITLE).unwrap();
    assert_eq!(region.description.as_deref(), Some(plan().said().as_str()));
    assert_eq!(region.value.as_deref(), Some("asking"));
    assert!(at(&mut gate, w, 5.08) > 0);
    let mid = gate.capture(w).unwrap();
    assert_eq!(at(&mut gate, w, 6.), 0);
    assert!(mid != gate.capture(w).unwrap());
    key(&mut gate, w, "Keep: Save the studio mix");
    assert!(!has(&mut gate, w, "Button", "Save mix"));
    assert!(!has(&mut gate, w, "Status", "Last change"));
    assert!(gate
        .app()
        .update(|cx| matches!(view.read(cx).0.step(), Step::Idle)));
    land_at_once(true);
    key(&mut gate, w, "Review changes");
    assert_eq!(at(&mut gate, w, 6.1), 0);
    hold_clock(None);
}

#[test]
fn seal_sending_settles_without_inventing_an_answer() {
    let _lock = serial();
    let mut gate = fading();
    let (w, _) = desk(&mut gate);
    key(&mut gate, w, "Review changes");
    key(&mut gate, w, "Save mix");
    assert!(at(&mut gate, w, 5.22) > 0);
    let moving = gate.capture(w).unwrap();
    assert_eq!(at(&mut gate, w, 9.), 0);
    assert!(moving != gate.capture(w).unwrap());
    assert!(!has(&mut gate, w, "Status", "Last change"));
    assert!(!has(&mut gate, w, "Button", "Save mix"));
    let tree = gate.tree(w).unwrap();
    let region = tree.one("Region", TITLE).unwrap();
    assert_eq!(region.value.as_deref(), Some("sending"));
    assert!(!region
        .description
        .as_deref()
        .unwrap()
        .contains("until you confirm"));
    hold_clock(None);
}

#[test]
fn seal_receipt_tracks_the_answer_not_the_clock() {
    let _lock = serial();
    let mut gate = fading();
    let (w, view) = desk(&mut gate);
    for (i, (r, value)) in [
        (Receipt::done(SAVED), "done"),
        (Receipt::not_done(DECLINED), "not done"),
    ]
    .into_iter()
    .enumerate()
    {
        let now = 5. + i as f64 * 0.25;
        answer(&mut gate, &view, None);
        at(&mut gate, w, now);
        assert!(!has(&mut gate, w, "Status", "Last change"));
        key(&mut gate, w, "Save mix");
        answer(&mut gate, &view, Some(r.clone()));
        assert!(at(&mut gate, w, now + 0.01) > 0);
        let tree = gate.tree(w).unwrap();
        let status = tree.one("Status", "Last change").unwrap();
        assert_eq!(status.value.as_deref(), Some(value));
        assert_eq!(status.description.as_ref().unwrap(), r.words.as_ref());
        assert!(at(&mut gate, w, now + 0.16) > 0);
    }
    land_at_once(true);
    assert_eq!(at(&mut gate, w, 5.5), 0);
    let landed = gate.capture(w).unwrap();
    land_at_once(false);
    assert_eq!(at(&mut gate, w, 6.5), 0);
    assert!(landed == gate.capture(w).unwrap());
    hold_clock(None);
}

#[test]
#[ignore = "exports the three confirmation films"]
fn seal_films() {
    let _lock = serial();
    for (name, frames) in [("review", 90), ("sending", 105), ("receipt", 144)] {
        let mut gate = fading();
        let (w, view) = desk(&mut gate);
        let dir = out_dir(
            Path::new(env!("CARGO_TARGET_TMPDIR")),
            &format!("spark-{name}"),
        );
        let mut film = Reel::create(dir, Options::default()).unwrap();
        let timeline = Timeline::new(30).frames(name, frames, Track::Rest);
        film.record_view(&mut gate, w, &timeline, |gate, step| {
            hold_clock(Some(5. + step.clock));
            gate.app()
                .update_window(w, |_, window, cx| window.simulate_next_frame(cx))
                .unwrap();
            match (name, step.index) {
                ("review", 12 | 60) | ("sending" | "receipt", 0) => key(gate, w, "Review changes"),
                ("review", 45) => key(gate, w, "Keep: Save the studio mix"),
                ("sending", 25) | ("receipt", 17 | 88) => key(gate, w, "Save mix"),
                ("receipt", 32) => answer(gate, &view, Some(Receipt::done(SAVED))),
                ("receipt", 71) => answer(gate, &view, None),
                ("receipt", 103) => answer(gate, &view, Some(Receipt::not_done(DECLINED))),
                _ => {}
            }
            Flow::Go
        })
        .unwrap();
        film.finish().unwrap();
    }
    hold_clock(None);
}

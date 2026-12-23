//! One real card, three isolated treatments. The little pointer ring is only in the films.

use super::*;
use std::cell::Cell;
use vulpine_gpui_components::card::{Card, CardBevel};
use vulpine_gpui_components::disclosure::unfold_rows;
use vulpine_gpui_components::gpui::{
    rgba, MouseButton, MouseDownEvent, MouseUpEvent, StatefulInteractiveElement,
};

#[derive(Clone, Copy, PartialEq)]
enum Scene {
    Rim,
    Lift,
    Unfold,
}

const DETAILS: [(&str, &str); 3] = [
    ("Voice", "Juniper"),
    ("Speed", "0.95×"),
    ("Output", "Studio speakers"),
];

struct Studio {
    scene: Scene,
    playing: bool,
    bodies: Rc<Cell<usize>>,
    pointer: Option<(f32, f32, bool)>,
}

fn waveform(playing: bool) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(69.))
        .children((0..64).map(move |i| {
            let x = i as f32;
            let peak = (x * 0.19).sin().abs() * (x * 1.23).cos().abs();
            let color = if i < 27 {
                0xff9454
            } else if playing {
                0xffcf9c
            } else {
                0x45617d
            };
            div()
                .rounded(px(2.))
                .w(px(3.))
                .h(px(4. + 37. * peak))
                .bg(rgb(color))
        }))
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let action = if self.playing { "Pause" } else { "Play" };
        let button = labeled("play", Role::Button, action)
            .cursor_pointer()
            .w(px(68.))
            .h(px(30.))
            .rounded(px(15.))
            .bg(rgb(0xff9454))
            .text_color(rgb(0x190e08))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|s, _, _, cx| {
                s.playing = !s.playing;
                cx.notify();
            }))
            .child(action);
        let mut card = Card::new("session", "Studio session", "Night shift")
            .summary("Studio   /   00:18")
            .action(button)
            .child(div().px(px(18.)).child(waveform(self.playing)));
        if self.scene == Scene::Unfold {
            let details = unfold_rows("mix", "Playback details", window, cx, || {
                self.bodies.set(self.bodies.get() + 1);
                DETAILS
            });
            card = card.child(div().px(px(18.)).pb(px(16.)).child(details));
        } else {
            card = card.child(
                div()
                    .px(px(18.))
                    .pb(px(14.))
                    .flex()
                    .justify_between()
                    .text_size(px(12.))
                    .text_color(rgb(0xa5b6cb))
                    .child("Juniper")
                    .child("Studio speakers"),
            );
        }
        let card = card.finish(
            CardBevel {
                rim: (self.scene == Scene::Rim).then(|| rgb(0xff8433)),
                lift: self.scene == Scene::Lift,
            },
            window,
            cx,
        );
        let mut board = div()
            .size_full()
            .bg(rgb(0x070e1d))
            .font_family(theme::SANS)
            .pt(px(52.))
            .px(px(48.))
            .child(card);
        if let Some((x, y, held)) = self.pointer {
            let r = if held { 5. } else { 7. };
            board = board.child(
                div()
                    .absolute()
                    .left(px(x - r))
                    .top(px(y - r))
                    .size(px(2. * r))
                    .rounded(px(r))
                    .border_1()
                    .border_color(rgb(0xffffff))
                    .bg(rgba(if held { 0xffffffbb } else { 0x07152655 })),
            );
        }
        board
    }
}

fn studio(gate: &mut Headless, scene: Scene) -> (AnyWindowHandle, Entity<Studio>) {
    hold_clock(Some(10.));
    let mut view = None;
    let h: WindowHandle<Root> = gate
        .open(
            "Studio",
            480.,
            if scene == Scene::Unfold { 358. } else { 262. },
            |window, cx| {
                let studio = cx.new(|_| Studio {
                    scene,
                    playing: false,
                    bodies: Rc::default(),
                    pointer: None,
                });
                view = Some(studio.clone());
                cx.new(|cx| Root::new(studio, window, cx))
            },
        )
        .unwrap();
    let window = h.into();
    assert_eq!(at(gate, window, 10.), 0);
    (window, view.unwrap())
}

fn press(gate: &mut Headless, w: AnyWindowHandle, x: f32, y: f32, down: bool) {
    let position = point(px(x), px(y));
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    let input = if down {
        PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        })
    } else {
        PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        })
    };
    gate.app()
        .update_window(w, |_, window, cx| {
            window.dispatch_event(input, cx);
        })
        .unwrap();
}

#[test]
fn spark_rim_follows_the_pointer_without_touching_text_or_surroundings() {
    let _lock = serial();
    let mut gate = fading();
    let (w, _) = studio(&mut gate, Scene::Rim);
    let rest = gate.capture(w).unwrap();
    mouse(&mut gate, w, 104., 59.);
    at(&mut gate, w, 10.1);
    let left = gate.capture(w).unwrap();
    mouse(&mut gate, w, 362., 59.);
    assert_eq!(at(&mut gate, w, 10.2), 0);
    let right = gate.capture(w).unwrap();
    let scale = rest.width() / 480;
    let mut peaks = [0, 0];
    for (x, y, p) in rest.enumerate_pixels() {
        let (a, b) = (left.get_pixel(x, y), right.get_pixel(x, y));
        if a != p || b != p {
            assert!(
                (48 * scale..432 * scale).contains(&x) && (52 * scale..62 * scale).contains(&y),
                "stray light at {x},{y}"
            );
            let i = usize::from(x > 240 * scale);
            if (i == 0 && a[0] > b[0]) || (i == 1 && b[0] > a[0]) {
                peaks[i] += 1;
            }
        }
    }
    assert!(peaks.iter().all(|&n| n > 40), "{peaks:?}");
    mouse(&mut gate, w, 20., 20.);
    assert_eq!(at(&mut gate, w, 10.3), 0);
    assert!(rest == gate.capture(w).unwrap());
    hold_clock(None);
}

#[test]
fn spark_lift_settles_and_leaves_the_action_in_charge() {
    let _lock = serial();
    let mut gate = fading();
    let (w, _) = studio(&mut gate, Scene::Lift);
    let rest = gate.capture(w).unwrap();
    mouse(&mut gate, w, 380., 80.);
    assert!(at(&mut gate, w, 10.01) > 0);
    at(&mut gate, w, 10.08);
    let mid = gate.capture(w).unwrap();
    assert_eq!(at(&mut gate, w, 11.), 0);
    let lifted = gate.capture(w).unwrap();
    assert!(mid != rest && mid != lifted && rest != lifted);
    press(&mut gate, w, 380., 80., true);
    at(&mut gate, w, 11.01);
    at(&mut gate, w, 11.12);
    assert!(gate.capture(w).unwrap() != lifted);
    mouse(&mut gate, w, 20., 20.);
    press(&mut gate, w, 20., 20., false);
    at(&mut gate, w, 11.13);
    assert_eq!(at(&mut gate, w, 12.), 0);
    assert!(has(&mut gate, w, "Button", "Play"));
    assert!(rest == gate.capture(w).unwrap());
    land_at_once(true);
    mouse(&mut gate, w, 380., 80.);
    assert_eq!(at(&mut gate, w, 12.1), 0);
    press(&mut gate, w, 380., 80., true);
    assert_eq!(at(&mut gate, w, 12.2), 0);
    press(&mut gate, w, 380., 80., false);
    assert_eq!(at(&mut gate, w, 12.3), 0);
    gate.activate(w, "Button", "Pause").unwrap();
    assert!(has(&mut gate, w, "Button", "Play"));
    hold_clock(None);
}

#[test]
fn spark_unfold_reverses_without_hidden_buttons_or_closed_body_work() {
    let _lock = serial();
    let mut gate = fading();
    let (w, view) = studio(&mut gate, Scene::Unfold);
    let bodies = gate.app().update(|cx| view.read(cx).bodies.clone());
    assert_eq!(bodies.get(), 0);
    let stops = gate.tree(w).unwrap().tab_stop_count;
    let toggle = |gate: &mut Headless, value: &str| {
        gate.activate(w, "Button", "Playback details").unwrap();
        let tree = gate.tree(w).unwrap();
        assert_eq!(
            tree.one("Button", "Playback details")
                .unwrap()
                .value
                .as_deref(),
            Some(value)
        );
        assert_eq!(tree.tab_stop_count, stops);
    };
    toggle(&mut gate, "expanded");
    assert!(at(&mut gate, w, 10.085) > 0);
    let mid = gate.capture(w).unwrap();
    toggle(&mut gate, "collapsed");
    assert!(!has(&mut gate, w, "Group", "Voice: Juniper"));
    let count = bodies.get();
    assert!(at(&mut gate, w, 10.15) > 0);
    assert_eq!(count, bodies.get());
    toggle(&mut gate, "expanded");
    assert!(at(&mut gate, w, 10.19) > 0);
    assert_eq!(at(&mut gate, w, 11.), 0);
    assert!(gate.capture(w).unwrap() != mid);
    assert!(has(&mut gate, w, "Group", "Voice: Juniper"));
    assert!(bodies.get() > 0);
    land_at_once(true);
    toggle(&mut gate, "collapsed");
    assert_eq!(at(&mut gate, w, 11.1), 0);
    toggle(&mut gate, "expanded");
    assert_eq!(at(&mut gate, w, 11.2), 0);
    hold_clock(None);
}

#[test]
#[ignore = "exports the three card reels"]
fn spark_films() {
    let _lock = serial();
    for (scene, name) in [
        (Scene::Rim, "spark-rim"),
        (Scene::Lift, "spark-lift"),
        (Scene::Unfold, "spark-unfold"),
    ] {
        let mut gate = fading();
        let (w, view) = studio(&mut gate, scene);
        let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), name);
        let mut reel = Reel::create(dir, Options::default()).unwrap();
        let timeline = Timeline::new(30).frames(name, 165, Track::Rest);
        let mut held = false;
        reel.record_view(&mut gate, w, &timeline, |gate, step| {
            hold_clock(Some(10. + step.clock));
            gate.app()
                .update_window(w, |_, window, cx| window.simulate_next_frame(cx))
                .unwrap();
            let i = step.index;
            let (x, y) = match scene {
                Scene::Rim => travel(
                    i,
                    &[
                        (0, 18., 36.),
                        (18, 76., 61.),
                        (58, 418., 61.),
                        (78, 420., 194.),
                        (118, 62., 194.),
                        (138, 61., 70.),
                        (154, 20., 36.),
                    ],
                ),
                Scene::Lift => travel(
                    i,
                    &[
                        (0, 452., 24.),
                        (21, 380., 80.),
                        (51, 380., 80.),
                        (64, 454., 36.),
                        (78, 454., 36.),
                        (95, 380., 80.),
                        (139, 380., 80.),
                        (156, 454., 36.),
                    ],
                ),
                Scene::Unfold => (0., 0.),
            };
            if scene == Scene::Unfold {
                if matches!(i, 15 | 61 | 66 | 95 | 123) {
                    gate.activate(w, "Button", "Playback details").unwrap();
                }
            } else {
                mouse(gate, w, x, y);
                if scene == Scene::Lift && matches!(i, 37 | 65 | 111 | 126) {
                    held = !held;
                    press(gate, w, x, y, held);
                }
                gate.app().update(|cx| {
                    view.update(cx, |s, cx| {
                        s.pointer = Some((x, y, held));
                        cx.notify();
                    })
                });
            }
            Flow::Go
        })
        .unwrap();
        reel.finish().unwrap();
    }
    hold_clock(None);
}

fn travel(i: usize, path: &[(usize, f32, f32)]) -> (f32, f32) {
    for pair in path.windows(2) {
        let (a, x, y) = pair[0];
        let (b, u, v) = pair[1];
        if i <= b {
            let t = (i - a) as f32 / (b - a) as f32;
            let t = t * t * (3. - 2. * t);
            return (x + (u - x) * t, y + (v - y) * t);
        }
    }
    let &(_, x, y) = path.last().unwrap();
    (x, y)
}

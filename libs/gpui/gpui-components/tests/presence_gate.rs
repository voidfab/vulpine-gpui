//! `vulpine_gpui_components::presence` drawn headless on Metal, on a dropdown's menu, a confirm card and a list row's
//! hover.
//!
//! - **An exit stays until its fade ends.** The menu opened, then closed: mid-exit it is still in the accessibility
//!   tree and drawn part way, then it is gone; at rest every draw asks no frame (the counter, across three draws).
//! - **The card** enters and exits the same way.
//! - **The hover tint** takes 150 ms in and out: darker than rest at 75 ms, whole at 150 ms, and back.
//! - **Reduce Motion** lands each at once and asks nothing.
//! - `presence_stills` and `presence_reel` (ignored, run by name): "today | new" stills mid-enter and mid-exit, and the
//!   reel's frames (30 fps, 1x), filmed by the capture kit. Nothing is blessed.
//!
//! The gate pins the fades' clock (`presence::hold_clock`), so a still is the same frame every run.

#[path = "support/relay.rs"]
mod relay;
#[path = "support/seal.rs"]
mod seal;
#[path = "support/spark.rs"]
mod spark;
#[path = "support/headless.rs"]
mod support;

use std::path::Path;
use std::rc::Rc;

use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_components::confirm::{confirm_card, Plan};
use vulpine_gpui_components::dropdown::{dropdown, Choice};
use vulpine_gpui_components::gpui::{
    div, point, px, rgb, AnyWindowHandle, AppContext, Context, Entity, IntoElement, Modifiers,
    MouseMoveEvent, ParentElement, PlatformInput, Render, Role, SharedString, Styled, Window,
    WindowHandle,
};
use vulpine_gpui_components::gpui_component::Root;
use vulpine_gpui_components::presence::{
    frames_asked, hold_clock, land_at_once, HoverFade, Present,
};
use vulpine_gpui_components::theme;
use vulpine_gpui_gate::capture::{
    save_png, side_by_side, Flow, LabelStyle, Options, Reel, Scale, Timeline, Track,
};
use vulpine_gpui_gate::gate::{out_dir, Headless};

/// The fades' clock is process-wide: one test at a time.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const GROUND: u32 = 0x000b_0d12;
const SIZE: (f32, f32) = (440., 370.);
/// The row's box in points: left, top, width, height.
const ROW: (f32, f32, f32, f32) = (16., 320., 400., 36.);

struct Stage {
    on_rest: Option<Rc<dyn Fn()>>,
    card_open: bool,
    plan: Plan,
}

impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let items = vec![
            Choice::new("", "All").count(42),
            Choice::new("tts", "tts").count(30),
            Choice::new("stt", "stt").count(12),
            Choice::new("brain", "brain"),
        ];
        let menu = dropdown(
            "pick",
            "Component",
            &items,
            "tts",
            window,
            cx,
            Rc::new(
                |_: &SharedString, _: &mut Window, _: &mut vulpine_gpui_components::gpui::App| {},
            ),
        );
        let mut card = Present::new(
            "card",
            self.card_open,
            confirm_card("ask", &self.plan, false, |_, _| {}, |_, _| {}),
        );
        if let Some(f) = self.on_rest.clone() {
            card = card.on_rest(move |_, _| f());
        }
        let row = HoverFade::new(
            "row",
            labeled("sitrep-row", Role::Row, "sitrep")
                .flex()
                .items_center()
                .w(px(ROW.2))
                .h(px(ROW.3))
                .px(px(12.))
                .child("verb sitrep, used 6 in 30 days"),
            rgb(theme::role::RAISED),
        );
        div()
            .size_full()
            .bg(rgb(GROUND))
            .font_family(theme::SANS)
            .text_size(px(13.))
            .text_color(rgb(0x00c0_caf5))
            .child(div().absolute().left(px(16.)).top(px(16.)).child(menu))
            .child(
                div()
                    .absolute()
                    .left(px(16.))
                    .top(px(214.))
                    .w(px(400.))
                    .child(card),
            )
            .child(div().absolute().left(px(ROW.0)).top(px(ROW.1)).child(row))
    }
}

fn open(gate: &mut Headless) -> (AnyWindowHandle, Entity<Stage>) {
    let mut stage = None;
    let handle: WindowHandle<Root> = gate
        .open("vulpine · presence", SIZE.0, SIZE.1, |window, cx| {
            let v = cx.new(|_| Stage {
                on_rest: None,
                card_open: false,
                plan: Plan {
                    id: "a".into(),
                    title: "Advance bake-4".into(),
                    words: "Advance pipeline bake-4 to its next step.".into(),
                    confirm: "Confirm advance".into(),
                },
            });
            stage = Some(v.clone());
            cx.new(|cx| Root::new(v, window, cx))
        })
        .expect("the stage opens headless");
    (handle.into(), stage.expect("the stage"))
}

/// Draws at the pinned clock `secs`; the frames the draw asked for.
fn at(gate: &mut Headless, window: AnyWindowHandle, secs: f64) -> usize {
    hold_clock(Some(secs));
    let before = frames_asked();
    // The frame the last draw asked for comes (it dirties the view), then the draw it brings.
    gate.app()
        .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
        .expect("the window");
    gate.draw(window).expect("draws");
    frames_asked() - before
}

fn card(gate: &mut Headless, stage: &Entity<Stage>, open: bool) {
    gate.app().update(|cx| {
        stage.update(cx, |s, cx| {
            s.card_open = open;
            cx.notify();
        })
    });
}

fn mouse(gate: &mut Headless, window: AnyWindowHandle, x: f32, y: f32) {
    gate.app()
        .update_window(window, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: point(px(x), px(y)),
                    pressed_button: None,
                    modifiers: Modifiers::default(),
                }),
                cx,
            );
        })
        .expect("the window");
}

fn over_row(gate: &mut Headless, window: AnyWindowHandle) {
    mouse(gate, window, ROW.0 + ROW.2 / 2., ROW.1 + ROW.3 / 2.);
}

fn off_row(gate: &mut Headless, window: AnyWindowHandle) {
    mouse(gate, window, -50., -50.);
}

fn has(gate: &mut Headless, window: AnyWindowHandle, role: &str, name: &str) -> bool {
    !gate.tree(window).expect("tree").find(role, name).is_empty()
}

/// The row's ground just inside its left edge, summed over the channels.
fn row_ground(gate: &mut Headless, window: AnyWindowHandle) -> u32 {
    let image = gate.capture(window).expect("captures");
    let scale = image.width() as f32 / SIZE.0;
    let p = image.get_pixel(
        ((ROW.0 + 4.) * scale) as u32,
        ((ROW.1 + ROW.3 / 2.) * scale) as u32,
    );
    u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2])
}

/// A fresh gate whose fades run (Headless lands them at once by default).
fn fading() -> Headless {
    let gate = support::headless();
    land_at_once(false);
    gate
}

#[test]
fn a_menu_exit_stays_drawn_until_its_fade_ends_then_unmounts_and_rests() {
    let _serial = serial();
    hold_clock(Some(10.0));
    let mut gate = fading();
    let (window, _) = open(&mut gate);
    assert!(!has(&mut gate, window, "MenuListPopup", "Component"));
    gate.activate(window, "ComboBox", "Component")
        .expect("opens");
    assert!(
        has(&mut gate, window, "MenuListPopup", "Component"),
        "enter mounts at once"
    );
    assert!(
        at(&mut gate, window, 10.08) > 0,
        "mid-enter asks the next frame"
    );
    assert!(has(&mut gate, window, "MenuListPopup", "Component"));
    at(&mut gate, window, 10.5);
    let resting: usize = (0..3)
        .map(|n| at(&mut gate, window, 10.6 + f64::from(n)))
        .sum();
    assert_eq!(resting, 0, "frames asked with the menu open and settled");

    hold_clock(Some(20.0));
    gate.activate(window, "ComboBox", "Component")
        .expect("closes");
    assert!(
        at(&mut gate, window, 20.05) > 0,
        "mid-exit asks the next frame"
    );
    assert!(
        has(&mut gate, window, "MenuListPopup", "Component"),
        "mid-exit the menu is still mounted"
    );
    at(&mut gate, window, 20.2);
    assert!(
        !has(&mut gate, window, "MenuListPopup", "Component"),
        "unmounted when its fade ends"
    );
    let resting: usize = (0..3)
        .map(|n| at(&mut gate, window, 21.0 + f64::from(n)))
        .sum();
    assert_eq!(resting, 0, "frames asked once gone");
    hold_clock(None);
}

#[test]
fn a_card_enters_and_exits_in_place_and_rests() {
    let _serial = serial();
    hold_clock(Some(30.0));
    let mut gate = fading();
    let (window, stage) = open(&mut gate);
    assert!(!has(&mut gate, window, "Region", "Advance bake-4"));
    card(&mut gate, &stage, true);
    assert!(at(&mut gate, window, 30.0) > 0 || at(&mut gate, window, 30.08) > 0);
    assert!(has(&mut gate, window, "Region", "Advance bake-4"));
    at(&mut gate, window, 30.5);
    let resting: usize = (0..3)
        .map(|n| at(&mut gate, window, 31.0 + f64::from(n)))
        .sum();
    assert_eq!(resting, 0, "frames asked with the card settled");
    hold_clock(Some(40.0));
    card(&mut gate, &stage, false);
    at(&mut gate, window, 40.0);
    assert!(at(&mut gate, window, 40.05) > 0, "mid-exit asks");
    assert!(
        has(&mut gate, window, "Region", "Advance bake-4"),
        "still drawn mid-exit"
    );
    at(&mut gate, window, 40.3);
    assert!(!has(&mut gate, window, "Region", "Advance bake-4"));
    let resting: usize = (0..3)
        .map(|n| at(&mut gate, window, 41.0 + f64::from(n)))
        .sum();
    assert_eq!(resting, 0, "frames asked once gone");
    hold_clock(None);
}

#[test]
fn a_leaving_present_tells_its_owner_once_its_exit_has_ended() {
    let _serial = serial();
    hold_clock(Some(80.0));
    let mut gate = fading();
    let (window, stage) = open(&mut gate);
    let rested = std::rc::Rc::new(std::cell::Cell::new(0_usize));
    gate.app().update(|cx| {
        let seen = rested.clone();
        stage.update(cx, |s, cx| {
            s.on_rest = Some(std::rc::Rc::new(move || seen.set(seen.get() + 1)));
            s.card_open = true;
            cx.notify();
        })
    });
    at(&mut gate, window, 80.0);
    at(&mut gate, window, 80.5);
    assert_eq!(rested.get(), 0, "open: not at rest");
    hold_clock(Some(81.0));
    card(&mut gate, &stage, false);
    at(&mut gate, window, 81.0);
    at(&mut gate, window, 81.05);
    assert_eq!(rested.get(), 0, "mid-exit: not yet");
    at(&mut gate, window, 81.3);
    assert!(rested.get() >= 1, "the exit ended: told");
    hold_clock(None);
}

#[test]
fn a_row_tints_in_over_150_ms_and_out_again() {
    let _serial = serial();
    hold_clock(Some(50.0));
    let mut gate = fading();
    let (window, _) = open(&mut gate);
    off_row(&mut gate, window);
    at(&mut gate, window, 50.0);
    let rest = row_ground(&mut gate, window);
    over_row(&mut gate, window);
    at(&mut gate, window, 50.0);
    assert!(
        at(&mut gate, window, 50.075) > 0,
        "mid-fade asks the next frame"
    );
    let mid = row_ground(&mut gate, window);
    assert_eq!(at(&mut gate, window, 50.2), 0, "the fade has ended");
    let full = row_ground(&mut gate, window);
    assert!(
        rest < mid && mid < full,
        "rest {rest}, mid {mid}, full {full}"
    );
    let resting: usize = (0..3)
        .map(|n| at(&mut gate, window, 51.0 + f64::from(n)))
        .sum();
    assert_eq!(resting, 0, "frames asked with the pointer still");
    hold_clock(Some(60.0));
    off_row(&mut gate, window);
    at(&mut gate, window, 60.0);
    at(&mut gate, window, 60.075);
    let back = row_ground(&mut gate, window);
    assert!(
        rest < back && back < full,
        "fading out: {rest} < {back} < {full}"
    );
    at(&mut gate, window, 60.2);
    assert_eq!(row_ground(&mut gate, window), rest);
    hold_clock(None);
}

#[test]
fn reduce_motion_lands_each_at_once_and_asks_nothing() {
    let _serial = serial();
    hold_clock(Some(70.0));
    let mut gate = fading();
    let (window, stage) = open(&mut gate);
    gate.app().update(|cx| cx.set_reduce_motion(true));
    let before = frames_asked();
    gate.activate(window, "ComboBox", "Component")
        .expect("opens");
    card(&mut gate, &stage, true);
    gate.draw(window).expect("draws");
    assert!(has(&mut gate, window, "MenuListPopup", "Component"));
    assert!(has(&mut gate, window, "Region", "Advance bake-4"));
    gate.activate(window, "ComboBox", "Component")
        .expect("closes");
    card(&mut gate, &stage, false);
    gate.draw(window).expect("draws");
    assert!(!has(&mut gate, window, "MenuListPopup", "Component"));
    assert!(!has(&mut gate, window, "Region", "Advance bake-4"));
    assert_eq!(
        frames_asked() - before,
        0,
        "frames asked under Reduce Motion"
    );
    gate.app().update(|cx| cx.set_reduce_motion(false));
    hold_clock(None);
}

// ------------------------------------------------------------------------------------------------ stills and reel

const SHEET: [u8; 4] = [40, 44, 52, 255];

/// The six moments, drawn at the named offsets into each fade. `today`: every fade lands at once, as before.
fn moments(today: bool) -> Vec<(&'static str, image::RgbaImage)> {
    hold_clock(Some(100.0));
    let mut gate = support::headless();
    land_at_once(today);
    let (window, stage) = open(&mut gate);
    let mut out = Vec::new();
    gate.activate(window, "ComboBox", "Component")
        .expect("opens");
    at(&mut gate, window, 100.08);
    out.push(("menu-enter-80ms", gate.capture(window).expect("captures")));
    at(&mut gate, window, 100.6);
    hold_clock(Some(101.0));
    gate.activate(window, "ComboBox", "Component")
        .expect("closes");
    at(&mut gate, window, 101.05);
    out.push(("menu-exit-50ms", gate.capture(window).expect("captures")));
    at(&mut gate, window, 101.5);
    hold_clock(Some(102.0));
    card(&mut gate, &stage, true);
    at(&mut gate, window, 102.0);
    at(&mut gate, window, 102.08);
    out.push(("card-enter-80ms", gate.capture(window).expect("captures")));
    at(&mut gate, window, 102.6);
    hold_clock(Some(103.0));
    card(&mut gate, &stage, false);
    at(&mut gate, window, 103.0);
    at(&mut gate, window, 103.05);
    out.push(("card-exit-50ms", gate.capture(window).expect("captures")));
    at(&mut gate, window, 103.5);
    hold_clock(Some(104.0));
    over_row(&mut gate, window);
    at(&mut gate, window, 104.0);
    at(&mut gate, window, 104.075);
    out.push(("row-hover-in-75ms", gate.capture(window).expect("captures")));
    at(&mut gate, window, 104.5);
    hold_clock(Some(105.0));
    off_row(&mut gate, window);
    at(&mut gate, window, 105.0);
    at(&mut gate, window, 105.075);
    out.push((
        "row-hover-out-75ms",
        gate.capture(window).expect("captures"),
    ));
    hold_clock(None);
    out
}

#[test]
#[ignore = "writes the stills; run by name"]
fn presence_stills() {
    let _serial = serial();
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "presence");
    let today = moments(true);
    let new = moments(false);
    for ((name, a), (_, b)) in today.iter().zip(&new) {
        save_png(&dir, &format!("{name}-today.png"), a).expect("writes");
        save_png(&dir, &format!("{name}-new.png"), b).expect("writes");
        let pair = side_by_side(
            &[("today", a), ("new", b)],
            12,
            SHEET,
            LabelStyle::default(),
        );
        save_png(&dir, &format!("{name}.png"), &pair).expect("writes");
    }
}

#[test]
#[ignore = "writes the reel's frames (30 fps, 1x) for an MP4; run by name"]
fn presence_reel() {
    let _serial = serial();
    let dir = out_dir(Path::new(env!("CARGO_TARGET_TMPDIR")), "presence-reel");
    let options = Options {
        scale: Scale::X1,
        canvas: None,
        labels: true,
        ..Options::default()
    };
    let mut reel = Reel::create(&dir, options).expect("the reel folder");
    hold_clock(Some(200.0));
    let mut gate = fading();
    let (window, stage) = open(&mut gate);
    let timeline = Timeline::new(30)
        .frames("at rest", 8, Track::Rest)
        .frames("menu in", 18, Track::Rest)
        .frames("menu open", 12, Track::Rest)
        .frames("menu out", 12, Track::Rest)
        .frames("card in", 18, Track::Rest)
        .frames("card out", 12, Track::Rest)
        .frames("row hover in", 12, Track::Rest)
        .frames("row hover out", 12, Track::Rest);
    reel.record_view(&mut gate, window, &timeline, |gate, step| {
        hold_clock(Some(200.0 + step.clock));
        // The frame the last draw asked for comes first, as the window's own loop runs it.
        gate.app()
            .update_window(window, |_, window, cx| window.simulate_next_frame(cx))
            .expect("the window");
        if step.local == 0 {
            match step.segment {
                "menu in" | "menu out" => {
                    gate.activate(window, "ComboBox", "Component")
                        .expect("toggles");
                }
                "card in" => card(gate, &stage, true),
                "card out" => card(gate, &stage, false),
                "row hover in" => over_row(gate, window),
                "row hover out" => off_row(gate, window),
                _ => {}
            }
        }
        Flow::Go
    })
    .expect("films");
    let frames = reel.frames();
    reel.finish().expect("the reel's manifest");
    hold_clock(None);
    eprintln!("presence reel: {frames} frames in {}", dir.display());
}

//! The segmented strip's liquid indicator under the pointer, drawn headless on Metal (feature `goo`), a frame drawn
//! after every event as a live window draws.
//!
//! - **A drag follows the pointer and picks on release**: the fill's centre tracks the pointer, rests under it when it
//!   holds still, and the release picks the nearest segment once (the segment's own click is swallowed), between two
//!   segments too.
//! - **A lost release ends the drag without a pick** (a move with no button held, Escape): the fill slides back, the
//!   frames stop, and the next click picks.
//! - **Two copies of one strip at two offsets** (a page and its hand-over picture) each slide under their own segments
//!   and both finish.

#[path = "support/headless.rs"]
mod support;

use std::rc::Rc;

use vulpine_gpui_components::goo;
use vulpine_gpui_components::gpui::{
    div, px, rgb, AnyWindowHandle, AppContext, Context, InteractiveElement, IntoElement,
    KeyDownEvent, Keystroke, ParentElement, PlatformInput, Render, SharedString, Styled, Window,
    WindowHandle,
};
use vulpine_gpui_components::segmented::{liquid_segments, segmented};
use vulpine_gpui_gate::gate::Headless;

#[path = "goo_strip_kit/mod.rs"]
mod kit;
use kit::*;

/// Where the fill's centre sits along the strip `id` drawn `dy` points below the copy [`liquid_segments`] reads
/// (window points): the middle of the widest run of the fill's colour on a row just inside the segments' top, between
/// the first segment's left and the last one's right (the strip's border is the fill's colour too). None when no fill
/// shows there.
fn fill_centre(shot: &image::RgbaImage, id: &'static str, dy: f32) -> Option<f32> {
    let bounds = liquid_segments(id, &items());
    let first = bounds.first().copied().flatten()?;
    let last = bounds.last().copied().flatten()?;
    let (x0, x1) = (
        (f32::from(first.left()) * 2.0) as u32,
        (f32::from(last.right()) * 2.0) as u32,
    );
    let row = ((f32::from(first.top()) + dy + 2.5) * 2.0) as u32;
    let mut best: Option<(u32, u32)> = None;
    let mut run: Option<u32> = None;
    for x in x0..=x1 {
        let p = shot.get_pixel(x, row).0;
        let is_fill = x < x1 && near([p[0], p[1], p[2]], quiet()) <= 3;
        match (is_fill, run) {
            (true, None) => run = Some(x),
            (false, Some(start)) => {
                if best.is_none_or(|(a, b)| x - start > b - a) {
                    best = Some((start, x));
                }
                run = None;
            }
            _ => {}
        }
    }
    best.map(|(a, b)| (a + b) as f32 / 4.0)
}

/// Where the drag's fill rests for a pointer at `x`: under it, kept inside the strip.
fn held_at(id: &'static str, x: f32) -> f32 {
    let bounds = liquid_segments(id, &items());
    let (first, last) = (bounds[0].expect("laid out"), bounds[2].expect("laid out"));
    let nearest = bounds
        .iter()
        .flatten()
        .min_by(|a, b| {
            (f32::from(a.center().x) - x)
                .abs()
                .total_cmp(&(f32::from(b.center().x) - x).abs())
        })
        .expect("segments");
    let half = f32::from(nearest.size.width) / 2.0;
    x.clamp(
        f32::from(first.left()) - 2.0 + half + 2.0,
        f32::from(last.right()) + 2.0 - half - 2.0,
    )
}

#[test]
fn a_drag_follows_the_pointer_and_picks_once_on_release() {
    // A frame drawn after every event, as a live window draws: the fill's centre follows the pointer as goo while the
    // drag moves (its own view draws again on each move), rests under the pointer when it holds still, and the release
    // picks the nearest segment, once.
    let _clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut gate = support::headless();
    let (window, strip) = open_bare(&mut gate, "drag", "system");
    let mut t = 0.0;
    frame(&mut gate, window, &mut t);
    let [from, _, to] = centres("drag");
    frame(&mut gate, window, &mut t);
    mouse(&mut gate, window, "down", from);
    frame(&mut gate, window, &mut t);
    let mut painted = 0;
    let mut seen = Vec::new();
    for i in 1..=20 {
        let x = from + (to - from) * i as f32 / 20.0;
        mouse(&mut gate, window, "move", x);
        let (_, p) = frame(&mut gate, window, &mut t);
        painted += p;
        if i % 5 == 0 {
            let shot = gate.capture(window).expect("captures");
            seen.push((x, fill_centre(&shot, "drag", 0.0).expect("the fill shows")));
        }
    }
    assert!(
        painted >= 15,
        "the goo follows the pointer from {from} to {to}: {painted}"
    );
    assert!(
        seen.windows(2).all(|w| w[1].1 > w[0].1 + 4.0),
        "the fill's centre moves on with the pointer: {seen:?}"
    );
    // held still, the fill comes to rest under the pointer
    for _ in 0..40 {
        frame(&mut gate, window, &mut t);
    }
    let shot = gate.capture(window).expect("captures");
    let held = fill_centre(&shot, "drag", 0.0).expect("the fill shows");
    assert!(
        (held - held_at("drag", to)).abs() <= 2.0,
        "held still at {to}, the fill rests under it: {held} (want {})",
        held_at("drag", to)
    );
    mouse(&mut gate, window, "up", to);
    let mut frames = 0;
    while frame(&mut gate, window, &mut t).0 > 0 && frames < 240 {
        frames += 1;
    }
    let picks = gate.app().update(|cx| strip.read(cx).picks.clone());
    assert_eq!(
        picks,
        vec![SharedString::from("light")],
        "one pick, the release's"
    );
    assert!(frames < 180, "it settles after the release ({frames})");
    let rest: usize = (0..3).map(|_| frame(&mut gate, window, &mut t).0).sum();
    assert_eq!(rest, 0, "nothing asked once at rest");
    goo::hold_clock(None);
}

#[test]
fn the_release_between_two_segments_picks_the_nearer_once() {
    // The pointer comes to rest between the second and third segments, nearer the second: the fill sits under the
    // pointer, the release picks the second once, and the fill settles on it.
    let _clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut gate = support::headless();
    let (window, strip) = open_bare(&mut gate, "between", "system");
    let mut t = 0.0;
    frame(&mut gate, window, &mut t);
    let [c0, c1, c2] = centres("between");
    frame(&mut gate, window, &mut t);
    let x = c1 + (c2 - c1) * 0.4;
    mouse(&mut gate, window, "down", c0);
    frame(&mut gate, window, &mut t);
    for i in 1..=10 {
        mouse(&mut gate, window, "move", c0 + (x - c0) * i as f32 / 10.0);
        frame(&mut gate, window, &mut t);
    }
    for _ in 0..40 {
        frame(&mut gate, window, &mut t);
    }
    let shot = gate.capture(window).expect("captures");
    let held = fill_centre(&shot, "between", 0.0).expect("the fill shows");
    assert!(
        (held - held_at("between", x)).abs() <= 2.0,
        "held between the two, the fill rests under the pointer: {held} (want {})",
        held_at("between", x)
    );
    mouse(&mut gate, window, "up", x);
    let mut frames = 0;
    while frame(&mut gate, window, &mut t).0 > 0 && frames < 240 {
        frames += 1;
    }
    assert!(frames < 180, "it settles after the release ({frames})");
    let picks = gate.app().update(|cx| strip.read(cx).picks.clone());
    assert_eq!(
        picks,
        vec![SharedString::from("dark")],
        "one pick, the nearer segment's"
    );
    // the chosen label is set semibold, so the segments are laid out again: read the second's centre now
    let [_, c1, _] = centres("between");
    let shot = gate.capture(window).expect("captures");
    let rest = fill_centre(&shot, "between", 0.0).expect("the fill shows");
    assert!(
        (rest - c1).abs() <= 1.5,
        "the fill rests on the pick: {rest} (want {c1})"
    );
    goo::hold_clock(None);
}

/// Presses the first segment, drags halfway to the second and holds, then loses the release with `lose`: the drag ends
/// without a pick, the fill slides back and the frames stop, and the next click on the third segment picks it.
fn a_lost_release(id: &'static str, lose: impl Fn(&mut Headless, AnyWindowHandle, f32)) {
    let _clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut gate = support::headless();
    let (window, strip) = open_bare(&mut gate, id, "system");
    let mut t = 0.0;
    frame(&mut gate, window, &mut t);
    let [c0, c1, c2] = centres(id);
    frame(&mut gate, window, &mut t);
    let x = c0 + (c1 - c0) * 0.6;
    mouse(&mut gate, window, "down", c0);
    frame(&mut gate, window, &mut t);
    for i in 1..=6 {
        mouse(&mut gate, window, "move", c0 + (x - c0) * i as f32 / 6.0);
        frame(&mut gate, window, &mut t);
    }
    lose(&mut gate, window, x);
    let mut frames = 0;
    while frame(&mut gate, window, &mut t).0 > 0 && frames < 240 {
        frames += 1;
    }
    assert!(
        frames < 120,
        "{id}: after the lost release the fill settles and the frames stop ({frames})"
    );
    let rest: usize = (0..3).map(|_| frame(&mut gate, window, &mut t).0).sum();
    assert_eq!(rest, 0, "{id}: nothing asked once at rest");
    let shot = gate.capture(window).expect("captures");
    let back = fill_centre(&shot, id, 0.0).expect("the fill shows");
    assert!(
        (back - c0).abs() <= 1.5,
        "{id}: the fill is back on the choice: {back} (want {c0})"
    );
    let picks = gate.app().update(|cx| strip.read(cx).picks.clone());
    assert!(
        picks.is_empty(),
        "{id}: a lost release picks nothing: {picks:?}"
    );
    // the next click picks
    mouse(&mut gate, window, "down", c2);
    mouse(&mut gate, window, "up", c2);
    frame(&mut gate, window, &mut t);
    let picks = gate.app().update(|cx| strip.read(cx).picks.clone());
    assert_eq!(
        picks,
        vec![SharedString::from("light")],
        "{id}: the next click picks"
    );
    goo::hold_clock(None);
}

#[test]
fn a_move_with_no_button_held_ends_the_drag_without_a_pick() {
    a_lost_release("lost-move", |gate, window, x| {
        mouse(gate, window, "hover", x)
    });
}

#[test]
fn escape_ends_the_drag_without_a_pick() {
    a_lost_release("lost-escape", |gate, window, _| {
        send(
            gate,
            window,
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke: Keystroke::parse("escape").expect("escape"),
                is_held: false,
                prefer_character_input: false,
            }),
        );
    });
}

/// The second copy's offset below the first, points.
const TWIN_DY: f32 = 40.0;

/// One strip drawn twice in one window, `TWIN_DY` apart (as the Admin draws a page and its look hand-over's picture of
/// it): two places, one id.
struct Twin {
    current: SharedString,
}

impl Render for Twin {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let copy = |place: &'static str, dy: f32, current: &SharedString| {
            div()
                .id(place)
                .absolute()
                .left(px(AT.0))
                .top(px(AT.1 + dy))
                .child(segmented(
                    "twin",
                    "Appearance",
                    &items(),
                    current,
                    Rc::new(|_, _, _| {}),
                ))
        };
        div()
            .size_full()
            .bg(rgb(GROUND))
            .child(copy("the-page", 0.0, &self.current))
            .child(copy("its-picture", TWIN_DY, &self.current))
    }
}

#[test]
fn two_copies_at_two_offsets_each_slide_under_their_own_choice() {
    let _clock = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut gate = support::headless();
    let handle: WindowHandle<Twin> = gate
        .open(
            "vulpine · two copies",
            WINDOW.0,
            WINDOW.1 + TWIN_DY,
            |_, cx| {
                cx.new(|_| Twin {
                    current: "system".into(),
                })
            },
        )
        .expect("the copies open headless");
    let window: AnyWindowHandle = handle.into();
    let mut t = 0.0;
    frame(&mut gate, window, &mut t);
    frame(&mut gate, window, &mut t);
    let shot = gate.capture(window).expect("captures");
    let [c0, _, _] = centres("twin");
    for (dy, copy) in [(0.0, "the page"), (TWIN_DY, "its picture")] {
        let at = fill_centre(&shot, "twin", dy - TWIN_DY);
        assert!(
            at.is_some_and(|x| (x - c0).abs() <= 1.5),
            "{copy}: at rest on the first segment ({at:?}, want {c0})"
        );
    }
    gate.app()
        .update(|cx| {
            handle.update(cx, |v, _, cx| {
                v.current = "light".into();
                cx.notify();
            })
        })
        .expect("picks");
    let mut frames = 0;
    while frame(&mut gate, window, &mut t).0 > 0 && frames < 240 {
        frames += 1;
    }
    assert!(frames < 180, "both slides finish ({frames} frames)");
    let rest: usize = (0..3).map(|_| frame(&mut gate, window, &mut t).0).sum();
    assert_eq!(rest, 0, "nothing asked once both rest");
    // the chosen label is set semibold, so the segments are laid out again: read the third's centre now
    let [_, _, c2] = centres("twin");
    let shot = gate.capture(window).expect("captures");
    for (dy, copy) in [(0.0, "the page"), (TWIN_DY, "its picture")] {
        let at = fill_centre(&shot, "twin", dy - TWIN_DY);
        assert!(
            at.is_some_and(|x| (x - c2).abs() <= 1.5),
            "{copy}: its fill rests under its own third segment ({at:?}, want {c2})"
        );
    }
    goo::hold_clock(None);
}

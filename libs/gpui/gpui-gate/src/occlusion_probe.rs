//! What `NSWindow.occlusionState()` reports for a GPUI window on this Mac, state by state.
//!
//! The idle display-link patch (a commit on the gpui-fast fork) starts a window's display link only while its occlusion
//! state holds NSWindowOcclusionStateVisible (bit 1, 0x2). macOS 26 was found reporting visible background windows with
//! an undocumented bit 13 (0x2000) and without 0x2, which froze gpui's display link after the first paint; treating bit
//! 13 as visible works around it. This probe reads the bits of one subject window (a kit window) through a fixed run of
//! states, with the app an Accessory app that never activates (so another app is always frontmost, the condition the
//! freeze was seen in):
//!
//! `front` (ordered front without activating), `partly_covered` and `covered` (by a window of this probe's own),
//! `uncovered`, `ordered_out`, `front_again`, `offscreen` (moved past every screen), `back_on_screen` and, last,
//! `minimized` (last, because bringing a window back from the Dock may activate its app). A subject with a frame
//! counter (the kit window's [`Ticker`]) also shows whether GPUI kept drawing in each state: a frozen link is a count
//! that stops while the window is visible.
//!
//! One JSON line per state on stdout (`vulpine.occlusion-probe.v1`) and a summary line; nothing audible, no focus
//! taken, no other app's window touched. Another Space is not a state: making one needs Mission Control.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    div, point, px, rgb, size, AnyWindowHandle, App, AppContext, AsyncApp, Bounds, Context,
    IntoElement, ParentElement, Render, Styled, Window, WindowBounds, WindowOptions,
};
use objc2::rc::Retained;
use objc2_app_kit::NSWindow;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use serde_json::{json, Value};

/// NSWindowOcclusionStateVisible.
pub const VISIBLE: usize = 1 << 1;
/// The undocumented bit macOS 26 reports in place of [`VISIBLE`].
pub const BIT_13: usize = 1 << 13;

/// The window's occlusion state as its raw bits.
pub fn bits(ns: &NSWindow) -> usize {
    ns.occlusionState().0
}

/// The freeze in one set of bits: bit 13 without the visible bit.
pub fn bit_13_without_visible(bits: usize) -> bool {
    bits & BIT_13 != 0 && bits & VISIBLE == 0
}

/// A view that asks for the next frame in every frame and counts its frames: while its window's display link runs
/// the count climbs, and a link frozen after the first paint shows as a count that stops.
pub struct Ticker {
    frames: Rc<Cell<u64>>,
}

impl Render for Ticker {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.frames.set(self.frames.get() + 1);
        window.request_animation_frame();
        div()
            .size_full()
            .bg(rgb(0x1f2630))
            .text_color(rgb(0xe8e4da))
            .child(format!("occlusion probe: frame {}", self.frames.get()))
    }
}

struct Plain;

impl Render for Plain {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(0x3a2f28))
    }
}

/// What the probe reads: the window, and its frame counter when it has one.
pub struct Subject {
    pub handle: AnyWindowHandle,
    pub frames: Option<Rc<Cell<u64>>>,
}

fn options(origin: (f32, f32), wh: (f32, f32)) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(origin.0), px(origin.1)),
            size: size(px(wh.0), px(wh.1)),
        })),
        focus: false,
        show: true,
        // the count is the display's rate, not GPUI's 30 fps cap for inactive windows
        inactive_frame_interval: None,
        ..Default::default()
    }
}

/// The kit's subject: a titled GPUI window (so it can be minimized) holding a [`Ticker`].
pub fn open_kit_subject(cx: &mut App) -> Result<Subject, String> {
    let frames = Rc::new(Cell::new(0));
    let counter = frames.clone();
    let handle = cx
        .open_window(options((80.0, 120.0), (360.0, 220.0)), move |_, cx| {
            cx.new(|_| Ticker { frames: counter })
        })
        .map_err(|e| format!("open_window: {e}"))?;
    Ok(Subject {
        handle: handle.into(),
        frames: Some(frames),
    })
}

fn ns_of(cx: &mut AsyncApp, handle: AnyWindowHandle) -> Option<Retained<NSWindow>> {
    cx.update_window(handle, |_, window, _| {
        vulpine_gpui_mac_shell::appkit::ns_window(window)
    })
    .ok()
    .flatten()
}

async fn settle(cx: &mut AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

/// One state's row: the subject's and the cover's bits after the change settled, and the subject's frames over the
/// last 500 ms of the 800 ms wait.
async fn row(
    cx: &mut AsyncApp,
    state: &str,
    subject: &NSWindow,
    cover: &NSWindow,
    frames: &Option<Rc<Cell<u64>>>,
) -> Value {
    settle(cx, 300).await;
    let before = frames.as_ref().map(|f| f.get());
    settle(cx, 500).await;
    let drawn = frames.as_ref().zip(before).map(|(f, b)| f.get() - b);
    let (s, c) = (bits(subject), bits(cover));
    json!({
        "schema": "vulpine.occlusion-probe.v1",
        "state": state,
        "subject_bits": s,
        "subject_visible": s & VISIBLE != 0,
        "subject_bit_13": s & BIT_13 != 0,
        "cover_bits": c,
        "cover_visible": c & VISIBLE != 0,
        "cover_opaque": cover.isOpaque(),
        // front to back among this app's windows (0 is the front)
        "subject_index": subject.orderedIndex(),
        "cover_index": cover.orderedIndex(),
        "subject_origin": [subject.frame().origin.x, subject.frame().origin.y],
        "on_screen": subject.isVisible(),
        "miniaturized": subject.isMiniaturized(),
        "frames_in_500ms": drawn,
        "app_active": vulpine_gpui_mac_shell::appkit::app_is_active(),
    })
}

/// Runs the states on `subject` (named `label` in every row), prints the rows and a summary, and exits the process
/// (0 measured, 3 BLOCKED: no NSWindow).
pub fn run(cx: &mut App, label: &'static str, subject: Subject) {
    let cover = cx.open_window(
        WindowOptions {
            show: false,
            ..options((0.0, 0.0), (200.0, 120.0))
        },
        |_, cx| cx.new(|_| Plain),
    );
    let Ok(cover) = cover else {
        println!("occlusion_probe: BLOCKED, the cover window did not open");
        std::process::exit(3);
    };
    let cover: AnyWindowHandle = cover.into();
    let frames = subject.frames.clone();
    cx.spawn(async move |cx| {
        settle(cx, 600).await;
        let (Some(ns), Some(cv)) = (ns_of(cx, subject.handle), ns_of(cx, cover)) else {
            println!("occlusion_probe: BLOCKED, no NSWindow behind the GPUI windows");
            std::process::exit(3);
        };
        cv.orderOut(None);
        cv.setLevel(ns.level());
        // an opaque cover, so the window server can count the subject as hidden behind it
        cv.setOpaque(true);
        let mut rows = Vec::new();
        let mut emit = |mut v: Value| {
            v["subject"] = json!(label);
            println!("{v}");
            rows.push(v);
        };
        ns.orderFrontRegardless();
        emit(row(cx, "front", &ns, &cv, &frames).await);
        let f = ns.frame();
        cv.setFrame_display(
            NSRect::new(
                NSPoint::new(f.origin.x + f.size.width / 2.0, f.origin.y - 24.0),
                NSSize::new(f.size.width, f.size.height),
            ),
            true,
        );
        cv.orderFrontRegardless();
        emit(row(cx, "partly_covered", &ns, &cv, &frames).await);
        cv.setFrame_display(
            NSRect::new(
                NSPoint::new(f.origin.x - 8.0, f.origin.y - 8.0),
                NSSize::new(f.size.width + 16.0, f.size.height + 16.0),
            ),
            true,
        );
        cv.orderFrontRegardless();
        emit(row(cx, "covered", &ns, &cv, &frames).await);
        cv.orderOut(None);
        emit(row(cx, "uncovered", &ns, &cv, &frames).await);
        ns.orderOut(None);
        emit(row(cx, "ordered_out", &ns, &cv, &frames).await);
        ns.orderFrontRegardless();
        emit(row(cx, "front_again", &ns, &cv, &frames).await);
        ns.setFrameOrigin(NSPoint::new(-30_000.0, -30_000.0));
        emit(row(cx, "offscreen", &ns, &cv, &frames).await);
        ns.setFrameOrigin(f.origin);
        ns.orderFrontRegardless();
        emit(row(cx, "back_on_screen", &ns, &cv, &frames).await);
        ns.miniaturize(None);
        settle(cx, 700).await;
        emit(row(cx, "minimized", &ns, &cv, &frames).await);
        settle(cx, 2_000).await;
        emit(row(cx, "minimized_later", &ns, &cv, &frames).await);
        // the states in which some of the subject is on a screen and in front of this probe's own windows
        let shown = [
            "front",
            "partly_covered",
            "uncovered",
            "front_again",
            "back_on_screen",
        ];
        let cap = rows.iter().any(|r| {
            let state = r["state"].as_str().unwrap_or_default();
            shown.contains(&state)
                && r["subject_bits"]
                    .as_u64()
                    .is_some_and(|b| bit_13_without_visible(b as usize))
        });
        let seen: std::collections::BTreeSet<u64> = rows
            .iter()
            .filter_map(|r| r["subject_bits"].as_u64())
            .collect();
        let took_focus = rows.iter().any(|r| r["app_active"] == json!(true));
        println!(
            "{}",
            json!({
                "schema": "vulpine.occlusion-probe.v1",
                "summary": label,
                "bits_seen": seen,
                "bit_13_without_visible_on_screen": cap,
                "took_focus": took_focus,
                "not_set_up": ["another Space (making one needs Mission Control)"],
            })
        );
        std::process::exit(0);
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_freeze_is_bit_13_without_the_visible_bit() {
        assert!(bit_13_without_visible(BIT_13));
        assert!(!bit_13_without_visible(BIT_13 | VISIBLE));
        assert!(!bit_13_without_visible(VISIBLE));
        assert!(!bit_13_without_visible(0));
    }
}

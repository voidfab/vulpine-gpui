//! A kit window that macOS reports occluded draws nothing, unless the test-only switch is on.
//!
//! gpui-fast-macos starts a window's display link only while the window's occlusion state holds the visible bit (0x2).
//! The lock screen clears it on every window, so while the session is locked no GPUI window draws, and the on-screen
//! proofs wait for an unlock. The gpui-fast fork's `draw-occluded` commit (kit feature `gate-draw-occluded`,
//! `VULPINE_TEST_DRAW_OCCLUDED=1`) treats every window as visible. An awake screen cannot be locked from a test, so the
//! test makes the occlusion state lose the visible bit the way the probe did: it orders the window out, which reads
//! 0x2000 without 0x2, the same bits the lock screen leaves.
//!
//! An Accessory app that never activates opens one 240 x 140 window without focus whose view asks for the next frame
//! in every frame and counts its frames (inactive frame interval off, so the count is the display's rate):
//!
//! 1. `front`: ordered front, frames over 1 s. The control: under 10 frames is BLOCKED (exit 3), this run cannot
//!    draw at all (no display, the session already locked with the switch off).
//! 2. `occluded`: ordered out, then frames over 1 s after a 300 ms settle, with the occlusion bits and GPUI's own
//!    visibility read.
//!
//! What must hold: with `VULPINE_TEST_DRAW_OCCLUDED=1`, the occluded window draws at least 10 frames (and the build
//! must have the feature: a build without it fails here, which is the failing case and the proof that the variable
//! alone does nothing); without the variable, it draws none (at most 1, a frame already in flight), whatever the build.
//! One JSON line per state and a verdict line (`vulpine.draw-occluded.v1`). `harness = false`: AppKit wants the main
//! thread. Nothing audible, no capture, no other app's window touched. On a private virtual display (`VDISPLAY_*`) the
//! window opens there. Run while the session is locked, the `front` row is occluded too: with the switch both rows
//! draw. Without it the front window never reads the visible bit: it may draw through the show intent's grace, and once
//! ordered out it must draw nothing (a window opened under a lock screen can draw 128 frames a second in both rows:
//! that is the FAIL this test exists for). The verdict is tests/support/occluded.rs, judged without a window by
//! tests/occluded_verdict.rs.

#[cfg(target_os = "macos")]
#[path = "show/mod.rs"]
mod show;

// The verdict and the screen it reads, shared with tests/occluded_verdict.rs.
#[cfg(target_os = "macos")]
#[path = "support/occluded.rs"]
mod occluded;
#[cfg(target_os = "macos")]
#[path = "support/screen.rs"]
mod screen;

#[cfg(target_os = "macos")]
fn main() {
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("draw_occluded: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    use vulpine_gpui_components::gpui::{
        div, point, px, rgb, size, AnyWindowHandle, AppContext, AsyncApp, Bounds, Context,
        IntoElement, ParentElement, Render, Styled, Window, WindowBounds, WindowOptions,
    };
    use vulpine_gpui_gate::draw_occluded;

    use super::occluded::{judge, Rows, Switch, VISIBLE};
    use super::{screen, show};
    use objc2::rc::Retained;
    use objc2_app_kit::NSWindow;
    use serde_json::{json, Value};

    /// The stamp stays on the HUD this long before the row exits.
    const STAMP_HOLD_MS: u64 = 1200;

    struct Ticker {
        frames: Rc<Cell<u64>>,
        /// The show: a frame clock instead of the counter.
        clock: bool,
    }

    /// Ticks on the frame clock's ring, one lit per frame drawn.
    const TICKS: u64 = 60;
    /// Lit ticks behind the newest, fading.
    const TRAIL: u64 = 10;

    /// The frame clock: 60 ticks round a ring, the newest frame's lit with a fading trail, so a stall freezes it.
    fn clock(frame: u64, w: f32, h: f32) -> impl IntoElement {
        let (cx, cy) = (w / 2.0, h / 2.0);
        let r = (w.min(h) / 2.0 - 14.0).max(10.0);
        let head = frame % TICKS;
        let mut ring = div().size_full().relative().bg(rgb(0x0b1220));
        for i in 0..TICKS {
            let behind = (head + TICKS - i) % TICKS;
            let a = std::f32::consts::TAU * i as f32 / TICKS as f32 - std::f32::consts::FRAC_PI_2;
            let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
            let lit = behind < TRAIL;
            let size_pt = if behind == 0 {
                9.0
            } else if lit {
                6.0
            } else {
                3.0
            };
            let mut color = if lit { rgb(0x7dd3fc) } else { rgb(0x334155) };
            if lit {
                color.a = 1.0 - behind as f32 / TRAIL as f32 * 0.8;
            }
            ring = ring.child(
                div()
                    .absolute()
                    .left(px(x - size_pt / 2.0))
                    .top(px(y - size_pt / 2.0))
                    .size(px(size_pt))
                    .rounded(px(size_pt / 2.0))
                    .bg(color),
            );
        }
        // the centre beats once a second at 60 Hz
        let beat = 1.0 - (frame % 60) as f32 / 60.0;
        let core = 18.0 + 10.0 * beat;
        ring.child(
            div()
                .absolute()
                .left(px(cx - core / 2.0))
                .top(px(cy - core / 2.0))
                .size(px(core))
                .rounded(px(core / 2.0))
                .bg(rgb(0xe8772e)),
        )
    }

    impl Render for Ticker {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.frames.set(self.frames.get() + 1);
            window.request_animation_frame();
            if self.clock {
                let b = window.viewport_size();
                return div()
                    .size_full()
                    .child(clock(
                        self.frames.get(),
                        f32::from(b.width),
                        f32::from(b.height),
                    ))
                    .into_any_element();
            }
            div()
                .size_full()
                .bg(rgb(0x1f2630))
                .text_color(rgb(0xe8e4da))
                .child(format!("draw_occluded: frame {}", self.frames.get()))
                .into_any_element()
        }
    }

    async fn settle(cx: &mut AsyncApp, ms: u64) {
        cx.background_executor()
            .timer(Duration::from_millis(ms))
            .await;
    }

    fn ns_of(cx: &mut AsyncApp, handle: AnyWindowHandle) -> Option<Retained<NSWindow>> {
        cx.update_window(handle, |_, window, _| {
            vulpine_gpui_mac_shell::appkit::ns_window(window)
        })
        .ok()
        .flatten()
    }

    async fn row(
        cx: &mut AsyncApp,
        state: &str,
        handle: AnyWindowHandle,
        ns: &NSWindow,
        frames: &Rc<Cell<u64>>,
    ) -> Value {
        settle(cx, 300).await;
        let before = frames.get();
        settle(cx, 1_000).await;
        let drawn = frames.get() - before;
        let bits = ns.occlusionState().0;
        let gpui_visible = cx
            .update_window(handle, |_, window, _| window.is_visible())
            .ok();
        json!({
            "schema": "vulpine.draw-occluded.v1",
            "state": state,
            "frames_in_1s": drawn,
            "occlusion_bits": bits,
            "occlusion_visible": bits & VISIBLE != 0,
            "gpui_visible": gpui_visible,
            "on_screen": ns.isVisible(),
            "app_active": vulpine_gpui_mac_shell::appkit::app_is_active(),
        })
    }

    pub fn run() {
        let (mode, mut hud) = show::begin("draw_occluded");
        let shows = mode.shows();
        vulpine_gpui_mac_shell::appkit::accessory_application().run(move |cx| {
            vulpine_gpui_components::init(cx);
            #[cfg(target_os = "macos")]
            vulpine_gpui_mac_shell::close::install(cx);
            vulpine_gpui_mac_shell::appkit::accessory();
            let frames = Rc::new(Cell::new(0));
            let counter = frames.clone();
            // on a private virtual display (`VDISPLAY_*`) when the run has one
            let (x, y) = draw_occluded::virtual_display().map_or((0.0, 0.0), |v| v.origin);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(x as f32 + 96.0), px(y as f32 + 140.0)),
                    size: size(px(240.0), px(140.0)),
                })),
                focus: false,
                show: true,
                inactive_frame_interval: None,
                ..Default::default()
            };
            let handle: AnyWindowHandle = match cx
                .open_window(options, move |_, cx| {
                    cx.new(|_| Ticker {
                        frames: counter,
                        clock: shows,
                    })
                })
            {
                Ok(handle) => handle.into(),
                Err(e) => {
                    println!("draw_occluded: BLOCKED, open_window: {e}");
                    std::process::exit(3);
                }
            };
            cx.spawn(async move |cx| {
                settle(cx, 500).await;
                let Some(ns) = ns_of(cx, handle) else {
                    println!("draw_occluded: BLOCKED, no NSWindow behind the GPUI window");
                    std::process::exit(3);
                };
                ns.orderFrontRegardless();
                hud.case(1, 2, "on screen", "The window is ordered front: the frame clock runs at the display's rate.");
                hud.step(1, 2, "Counting frames for 1.0 s", 1.3);
                let front = row(cx, "front", handle, &ns, &frames).await;
                println!("{front}");
                let drawn = |v: &serde_json::Value| v["frames_in_1s"].as_u64().unwrap_or(0);
                hud.measures(&[("frames in 1 s", format!("on screen {}", drawn(&front)))]);
                ns.orderOut(None);
                hud.case(
                    2,
                    2,
                    "hidden",
                    "The window is ordered out, so macOS reports it hidden, as the lock screen leaves every window. Its clock must stop.",
                );
                hud.step(2, 2, "Counting frames for 1.0 s while hidden", 1.3);
                let occluded = row(cx, "occluded", handle, &ns, &frames).await;
                println!("{occluded}");
                hud.measures(&[(
                    "frames in 1 s",
                    format!("on screen {} · hidden {}", drawn(&front), drawn(&occluded)),
                )]);
                let took_focus =
                    front["app_active"] == json!(true) || occluded["app_active"] == json!(true);
                let bits = |v: &serde_json::Value| v["occlusion_bits"].as_u64().unwrap_or(0) as usize;
                let (code, why) = judge(
                    Rows {
                        front: drawn(&front),
                        front_bits: bits(&front),
                        occluded: drawn(&occluded),
                        occluded_bits: bits(&occluded),
                    },
                    Switch {
                        requested: draw_occluded::requested(),
                        built: draw_occluded::BUILT,
                    },
                    screen::screen_state(),
                );
                let code = if took_focus && code == 0 { 1 } else { code };
                let result = match code {
                    0 => "PASS",
                    1 => "FAIL",
                    _ => "BLOCKED",
                };
                let end = show::end_row(
                    mode,
                    hud,
                    result,
                    vec![why.clone()],
                    Vec::new(),
                    None,
                    None,
                    Duration::from_millis(STAMP_HOLD_MS),
                );
                let (late, why_lines) = (end.text_verdict, end.fails);
                let code = show::exit_code(mode, end.result);
                println!(
                    "{}",
                    json!({
                        "schema": "vulpine.draw-occluded.v1",
                        "verdict": why,
                        "requested": draw_occluded::requested(),
                        "built": draw_occluded::BUILT,
                        "took_focus": took_focus,
                        "show": {"mode": mode.word(), "text_verdict": late, "why": why_lines},
                        "exit": code,
                    })
                );
                std::process::exit(code);
            })
            .detach();
        });
    }
}

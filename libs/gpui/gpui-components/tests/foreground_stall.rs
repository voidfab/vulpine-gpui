//! Do GPUI's foreground tasks stall while an animation with no frame cap runs? zed-industries/gpui#367 on our pin.
//!
//! zed-industries/gpui#367 (open, 2026-12) reports that on macOS, while an `Animation::repeat()` runs uncapped, GPUI's
//! foreground tasks can stop for tens of seconds while the window keeps drawing: `dispatch_on_main_thread` sends every
//! runnable to GCD's main queue, and when the display link's tick is already pending each time AppKit enters the run
//! loop, the loop serves the tick and returns, and the main queue's port never gets its turn. Its author measured Zed
//! with no reply from a foreground task for 23 to 34 s of 60 in 6 of 6 runs on an Intel MacBook (macOS 15.8.2), none
//! on an M4 desktop, and dated it to zed #67486 (CAMetalDisplayLink replaced by CADisplayLink), which our pin predates. Our
//! dispatcher is upstream's (`dispatch_on_main_thread` to the GCD main queue) and the orb animates continuously, so
//! this probe says whether we see it. It reports; it fixes nothing.
//!
//! An Accessory app that never activates opens one 240 x 140 window without focus (floating, the mouse passes
//! through). A foreground task wakes every `TICK` from a background timer and records how late it ran: the timer
//! fires off the main thread and hands the task back through `dispatch_on_main_thread`, so the lateness is how long a
//! foreground runnable waited for the main queue. Two phases, each `PHASE` long:
//!
//! 1. `rest`: the window settled, nothing animating: the control.
//! 2. `animate`: a dot pulsing under `Animation::repeat()` (a frame asked for every frame, no cap), as #367's probe
//!    and the orb do. The window's inactive cap is off (`inactive_frame_interval: None`): a window that is not key
//!    draws at most 30 fps by GPUI's default, which is a cap, and this one is never key.
//!
//! Each phase reports the task's runs, its worst and p99 lateness, the longest gap between two runs, the seconds in
//! which it never ran (#367's measure) and the frames drawn. The verdict (`vulpine.foreground-stall.v1`): STALL, exit 1,
//! when the animated phase has a gap of a second or more or a second with no run; SLOW, exit 1, when its worst
//! lateness passes `SLOW_MS`; PASS, exit 0, otherwise; BLOCKED, exit 3, when nobody can see the screen, the load stays
//! over the live rows' floor (support/load_floor.rs), or the animation drew under `MIN_FPS` (an animation that does not
//! run cannot starve anything). `harness = false`: AppKit wants the main thread. Nothing audible, no capture, no other
//! app's window touched. `cargo test -p vulpine-gpui-components --test foreground_stall` on a Mac with a display.

#[cfg(target_os = "macos")]
#[path = "support/screen.rs"]
mod screen;

#[cfg(target_os = "macos")]
#[path = "support/load_floor.rs"]
mod load_floor;

#[cfg(target_os = "macos")]
fn main() {
    macos::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("foreground_stall: macOS only, skipped");
}

/// The phases' numbers and the verdict, pure, checked on fixed numbers before any window opens.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod verdict {
    /// A gap between two runs of the task this long (ms) is a stall.
    pub const STALL_GAP_MS: f64 = 1_000.0;
    /// Worst lateness (ms) past which an animated phase reads SLOW.
    pub const SLOW_MS: f64 = 250.0;
    /// Frames a second the animated phase must draw, or it proves nothing.
    pub const MIN_FPS: f64 = 30.0;

    /// One phase as the task saw it.
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Phase {
        pub runs: usize,
        pub late_max_ms: f64,
        pub late_p99_ms: f64,
        pub gap_max_ms: f64,
        /// Whole seconds of the phase in which the task never ran.
        pub silent_s: u32,
        pub fps: f64,
    }

    /// A phase from each run's lateness and its time since the phase began (both ms), the phase's length (s) and the
    /// frames drawn in it.
    pub fn phase(runs: &[(f64, f64)], seconds: u32, frames: u64) -> Phase {
        let mut late: Vec<f64> = runs.iter().map(|r| r.0).collect();
        late.sort_by(f64::total_cmp);
        let p99 = if late.is_empty() {
            0.0
        } else {
            late[((late.len() as f64 * 0.99).ceil() as usize).clamp(1, late.len()) - 1]
        };
        let mut gap_max: f64 = 0.0;
        let mut previous = 0.0;
        for &(_, at) in runs {
            gap_max = gap_max.max(at - previous);
            previous = at;
        }
        gap_max = gap_max.max(f64::from(seconds) * 1_000.0 - previous);
        let silent = (0..seconds)
            .filter(|s| {
                let (from, to) = (f64::from(*s) * 1_000.0, f64::from(*s + 1) * 1_000.0);
                !runs.iter().any(|&(_, at)| at >= from && at < to)
            })
            .count() as u32;
        Phase {
            runs: runs.len(),
            late_max_ms: late.last().copied().unwrap_or(0.0),
            late_p99_ms: p99,
            gap_max_ms: gap_max,
            silent_s: silent,
            fps: if seconds == 0 {
                0.0
            } else {
                frames as f64 / f64::from(seconds)
            },
        }
    }

    /// 0 PASS, 1 STALL or SLOW, 3 BLOCKED, and why.
    pub fn judge(rest: &Phase, animate: &Phase, unseen: Option<&str>) -> (i32, String) {
        if let Some(why) = unseen {
            return (3, format!("BLOCKED: {why}"));
        }
        if animate.fps < MIN_FPS {
            return (
                3,
                format!(
                    "BLOCKED: the animation drew {:.1} fps (under {MIN_FPS}): it cannot starve anything",
                    animate.fps
                ),
            );
        }
        let base = format!(
            "animate: worst {:.0} ms, p99 {:.0} ms, longest gap {:.0} ms, {} silent s, {:.0} fps; rest: worst {:.0} ms, longest gap {:.0} ms",
            animate.late_max_ms,
            animate.late_p99_ms,
            animate.gap_max_ms,
            animate.silent_s,
            animate.fps,
            rest.late_max_ms,
            rest.gap_max_ms
        );
        if animate.gap_max_ms >= STALL_GAP_MS || animate.silent_s > 0 {
            (
                1,
                format!("STALL: foreground tasks stopped under the animation ({base})"),
            )
        } else if animate.late_max_ms > SLOW_MS {
            (
                1,
                format!(
                    "SLOW: a foreground task waited past {SLOW_MS} ms under the animation ({base})"
                ),
            )
        } else {
            (0, format!("PASS: no stall ({base})"))
        }
    }

    pub fn selftest() {
        let even: Vec<(f64, f64)> = (1..=50).map(|i| (2.0, f64::from(i) * 100.0)).collect();
        let p = phase(&even, 5, 300);
        assert_eq!((p.runs, p.silent_s), (50, 0));
        assert!((p.gap_max_ms - 100.0).abs() < 1e-9 && (p.fps - 60.0).abs() < 1e-9);
        // a 3 s hole: three silent seconds, a 3.1 s gap
        let holed: Vec<(f64, f64)> = even
            .iter()
            .copied()
            .filter(|&(_, at)| !(1_000.0..4_100.0).contains(&at))
            .collect();
        let h = phase(&holed, 5, 300);
        assert_eq!(h.silent_s, 3);
        assert!(h.gap_max_ms > 3_000.0);
        assert_eq!(judge(&p, &h, None).0, 1);
        assert_eq!(judge(&p, &p, None).0, 0);
        assert_eq!(judge(&p, &p, Some("locked")).0, 3);
        assert_eq!(judge(&p, &phase(&even, 5, 50), None).0, 3);
        let slow = Phase {
            late_max_ms: 400.0,
            ..p.clone()
        };
        assert_eq!(judge(&p, &slow, None).0, 1);
        // a run that stops before the phase ends leaves a gap to its end
        assert!(phase(&even[..10], 5, 300).gap_max_ms >= 4_000.0);
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use serde_json::json;
    use vulpine_gpui_components::gpui::{
        div, point, px, rgb, size, Animation, AnimationExt as _, AppContext, AsyncApp, Bounds,
        Context, IntoElement, ParentElement, Render, Styled, Window, WindowBounds, WindowOptions,
    };

    use super::verdict::{judge, phase, selftest, Phase};

    /// The foreground task's period.
    const TICK: Duration = Duration::from_millis(100);
    /// Each phase's length, whole seconds.
    const PHASE_S: u32 = 30;
    /// The window, away from the screen's middle (x, y, width, height).
    const SPOT: (f32, f32, f32, f32) = (60.0, 120.0, 240.0, 140.0);

    /// A dot that pulses under `Animation::repeat()` while `animate` is on; it counts its renders (one per frame while
    /// animating: the animation asks for the next frame every frame).
    struct Pulse {
        animate: bool,
        frames: Rc<Cell<u64>>,
    }

    impl Render for Pulse {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.frames.set(self.frames.get() + 1);
            let dot = div().size(px(48.0)).rounded_full().bg(rgb(0x38bdf8));
            let root = div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(0x0f172a));
            if self.animate {
                root.child(dot.with_animation(
                    "pulse",
                    Animation::new(Duration::from_millis(1_200)).repeat(),
                    |dot, delta| dot.opacity(0.25 + 0.75 * (1.0 - (2.0 * delta - 1.0).abs())),
                ))
            } else {
                root.child(dot)
            }
        }
    }

    async fn wait(cx: &mut AsyncApp, d: Duration) {
        cx.background_executor().timer(d).await;
    }

    /// Runs the task for one phase: each run's lateness and its time since the phase began (ms).
    async fn sample(cx: &mut AsyncApp, seconds: u32) -> Vec<(f64, f64)> {
        let from = Instant::now();
        let end = from + Duration::from_secs(u64::from(seconds));
        let mut runs = Vec::new();
        loop {
            let due = Instant::now() + TICK;
            if due > end {
                break;
            }
            wait(cx, TICK).await;
            let now = Instant::now();
            runs.push((
                now.saturating_duration_since(due).as_secs_f64() * 1_000.0,
                now.duration_since(from).as_secs_f64() * 1_000.0,
            ));
        }
        runs
    }

    fn line(name: &str, p: &Phase) {
        println!(
            "{}",
            json!({"schema": "vulpine.foreground-stall.v1", "phase": name, "runs": p.runs,
                "late_max_ms": p.late_max_ms, "late_p99_ms": p.late_p99_ms, "gap_max_ms": p.gap_max_ms,
                "silent_s": p.silent_s, "fps": p.fps, "load1": super::load_floor::load1()})
        );
    }

    pub fn run() {
        selftest();
        super::load_floor::selftest();
        if let Err(why) = super::load_floor::wait_for_floor("foreground_stall") {
            println!(
                "{}",
                json!({"schema": "vulpine.foreground-stall.v1", "verdict": format!("BLOCKED: {why}"), "exit": 3})
            );
            std::process::exit(3);
        }
        vulpine_gpui_mac_shell::appkit::accessory_application().run(move |cx| {
            vulpine_gpui_mac_shell::appkit::accessory();
            let frames = Rc::new(Cell::new(0));
            let view = Rc::new(RefCell::new(None));
            let (f, v) = (frames.clone(), view.clone());
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(SPOT.0), px(SPOT.1)),
                    size: size(px(SPOT.2), px(SPOT.3)),
                })),
                focus: false,
                show: true,
                // Uncapped, as #367 asks: a window that is not key is held to GPUI's 30 fps inactive cap otherwise, and
                // this Accessory app's window never is.
                inactive_frame_interval: None,
                ..Default::default()
            };
            let opened = cx.open_window(options, move |window, cx| {
                vulpine_gpui_mac_shell::appkit::window_number(window, true);
                let pulse = cx.new(|_| Pulse {
                    animate: false,
                    frames: f,
                });
                *v.borrow_mut() = Some(pulse.clone());
                pulse
            });
            if let Err(e) = opened {
                println!("foreground_stall: BLOCKED, open_window: {e}");
                std::process::exit(3);
            }
            let Some(pulse) = view.borrow_mut().take() else {
                println!("foreground_stall: BLOCKED, the window built no view");
                std::process::exit(3);
            };
            cx.spawn(async move |cx| {
                wait(cx, Duration::from_millis(2_000)).await;
                let f0 = frames.get();
                let rest_runs = sample(cx, PHASE_S).await;
                let rest = phase(&rest_runs, PHASE_S, frames.get() - f0);
                line("rest", &rest);
                let _ = cx.update(|cx| {
                    pulse.update(cx, |p, cx| {
                        p.animate = true;
                        cx.notify();
                    })
                });
                let f1 = frames.get();
                let animate_runs = sample(cx, PHASE_S).await;
                let animate = phase(&animate_runs, PHASE_S, frames.get() - f1);
                line("animate", &animate);
                let unseen = super::screen::unseen(super::screen::screen_state());
                let (code, why) = judge(&rest, &animate, unseen);
                println!(
                    "{}",
                    json!({"schema": "vulpine.foreground-stall.v1", "verdict": why, "exit": code})
                );
                std::process::exit(code);
            })
            .detach();
        });
    }
}

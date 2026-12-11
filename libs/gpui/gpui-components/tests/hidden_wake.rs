//! A kit window that is hidden while its data keeps changing must still rest.
//!
//! Vulpine Gateway.app 0.2.12, closed to the menu bar on a laptop, woke its process 55 to 64 times a second, its
//! main thread at 0.3 % CPU. `sample` showed why: the window's `CAMetalDisplayLink` firing on every vsync (QuartzCore's
//! `display_timer_callback`, then `CAMetalLayerShouldDispatchLink` asking the hidden layer for a drawable) with no GPUI
//! frame behind it. On macOS 14 and later gpui-fast pauses a hidden window's Metal link (`display_link_lifecycle`:
//! `PauseMetal`), and the frame waker resumes a paused link (`MetalFrames::wake`) whenever the window becomes dirty. A
//! hidden window's view notified by live data (the Admin's read loop goes on with the window closed: the menu bar's
//! mark needs it) resumed a link CoreAnimation never dispatches for a layer nobody sees, so nothing paused it again
//! until the window showed. The kit's idle row never saw it: its windows rest on screen and none is notified while
//! hidden.
//!
//! An Accessory app that never activates opens one 240 x 140 window without focus whose view counts its renders, and
//! a second, larger window (the cover) off to the side:
//!
//! 1. `front`: on screen, settled, at rest for 6 s: the control (a window that cannot rest on screen says nothing about
//!    a hidden one; a run nobody can see is BLOCKED).
//! 2. Three ways a window leaves the screen, each then fed (its view notified every `FEED_EVERY` for 6 s, as a live
//!    feed does) and brought back, one notify still pending, which must be drawn within the case's limit:
//!    - `ordered-out` (the menu bar's close), back with `orderFrontRegardless` (the show intent: a new link);
//!    - `miniaturized`, back with `deminiaturize`;
//!    - `covered` by the cover window moved over it, back by moving the cover away: no order-front at all, only the
//!      occlusion notification, the path every uncover, Space switch and display wake takes (a link held for a hidden
//!      window must resume on it, or the window never redraws).
//!
//!    While out and fed, the process must wake at most `LIMIT` times a second and draw at most one frame.
//!
//! Each row also carries its trace, one entry a second: the wakeups, the watched window's display link and the cover's
//! as GPUI's debug state reads them (`run`, `paused`, `none`; `+held` while gpui-fast holds it for a hidden window,
//! `/vis` with the visible bit) and whether anyone used the machine. In the runs that set these rules the covered row
//! failed at 6 to 43 wakeups a second with both links paused and held in every second and neither window drawing; the
//! extra wakeups ran on AppKit's `com.apple.NSEventThread` and the main thread, and came only while someone was using
//! the machine (with someone at it, 5 of 8 covered counts went over the limit while ordered-out and miniaturized stayed
//! at 1.1/s; none of 14 runs with the HID idle past 3 minutes did). So a link read running, or unreadable, while out is
//! a FAIL at any rate; a count over `LIMIT` with the link paused or stopped in every second and someone's input in
//! every second over the limit is counted again (`COUNTS`) and reads BLOCKED, never PASS, if it stays disturbed; a pass
//! after such a count stands only when a quiet count (no input) confirms it; a count over the limit with no input, or
//! with seconds over it that had none, is a FAIL as before. A miniaturize macOS lets pass is asked again, and a window
//! that never minimizes reads BLOCKED with what AppKit said.
//!
//! The run starts only under the load floor (load1 under 12, waited for up to 180 s, else BLOCKED naming the load, the
//! busiest processes and WindowServer's CPU: support/load_floor.rs), and each case's line splits its back time: the
//! back call's own time (`back_call_ms`, the window server's fence), when AppKit's visible bit came back (`visible_ms`)
//! and the draw (`back_ms`), with load1, WindowServer's CPU and the user's idle seconds. In those runs GPUI drew 8 to
//! 14 ms after the visible bit in every case (covered back in 25 to 44 ms, the deminiaturize's visible bit at 101 to
//! 131 ms); 14 CPU spinners at load1 12 to 17 left all five runs passing, so the earlier misses (WindowServer at 112 %
//! while someone used the machine) were the window server's. A miniaturize macOS refuses three times is asked once more
//! as a stock window (normal level, stock collection behaviour, put back after the case; `out_via` says so, and the
//! verdict line names the case); a refusal of that too reads BLOCKED with what the desktop was doing. load1 stands in
//! for a busy window server, it does not cure one; a BLOCKED with the screen seen refuses a push as a FAIL did, after
//! up to 180 s of waiting (idle_wakeups waits as long first: about 6 minutes on a busy push).
//!
//! One JSON line per row and a verdict line (`vulpine.hidden-wake.v1`); exit 0 PASS, 1 FAIL, 3 BLOCKED.
//! `harness = false`: AppKit wants the main thread; behind the `gate` feature, as the idle row. Nothing audible, no
//! capture, no other app's window touched.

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
    println!("hidden_wake: macOS only, skipped");
}

/// The verdict, pure, so the run checks it on fixed numbers before it opens a window.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod verdict {
    /// Wakeups a second a resting window may cost, on screen or out of sight and fed (the kit's idle row's limit).
    pub const LIMIT: f64 = 5.0;
    /// A window back on screen must draw what changed while it was away within this many milliseconds.
    pub const SHOW_LIMIT_MS: f64 = 250.0;
    /// The counts a case may take. A count over `LIMIT` in which the operator used the machine and the window's display
    /// link read paused in every second is taken again, so a quiet stretch decides; the limit is never raised, and a
    /// count with no input, or one in which the link ran, is judged as it is.
    pub const COUNTS: u32 = 3;

    /// Every second's link word reads `paused` or `none` (held, paused or stopped). A word starting `run` is a running
    /// link and `unknown` an unreadable one (a CVDisplayLink source has no paused flag; a busy borrow gives null).
    pub fn link_rested(link: &[String]) -> bool {
        link.iter()
            .all(|w| w.starts_with("paused") || w.starts_with("none"))
    }

    pub fn link_ran(link: &[String]) -> bool {
        link.iter().any(|w| w.starts_with("run"))
    }

    pub fn link_unread(link: &[String]) -> bool {
        link.iter().any(|w| w.starts_with("unknown"))
    }

    /// Every second over `LIMIT` had the operator's input in it.
    pub fn bursts_with_input(per_s: &[u64], input: &[u8]) -> bool {
        per_s
            .iter()
            .zip(input)
            .all(|(&w, &i)| w as f64 <= LIMIT || i == 1)
    }

    /// Whether a count is taken again. A count over the limit is, when the link rested in every second and every second
    /// over the limit had input; a count under it is, when an earlier one went over and this one still had input (only
    /// a quiet count confirms a pass). Never past `COUNTS`.
    pub fn count_again(
        rate: f64,
        per_s: &[u64],
        link: &[String],
        input: &[u8],
        worst_earlier: Option<f64>,
        counts: u32,
    ) -> bool {
        if counts >= COUNTS {
            return false;
        }
        if rate > LIMIT {
            input.contains(&1) && link_rested(link) && bursts_with_input(per_s, input)
        } else {
            worst_earlier.is_some_and(|w| w > LIMIT) && input.contains(&1)
        }
    }

    /// One way out and back: what it read.
    #[derive(Clone, Debug)]
    pub struct Case {
        pub name: &'static str,
        /// Whether the window read hidden (no visible bit) while out: else the case saw nothing.
        pub went_out: bool,
        /// Why it never went out, when the run knows (macOS refusing a miniaturize, say).
        pub out_why: Option<String>,
        pub rate: f64,
        pub frames: u64,
        pub notifies: u64,
        /// From bringing it back to the render that drew the pending notify; None: never drawn.
        pub back_ms: Option<f64>,
        pub limit_ms: f64,
        /// The window's display link read running (attached, not paused) at the end of a second it was out.
        pub link_ran: bool,
        /// The link's state could not be read in a second it was out (`unknown`).
        pub link_unread: bool,
        /// Seconds of the judged count in which the operator used the machine (any HID input), and the counts taken
        /// (see `COUNTS`).
        pub input_s: u32,
        pub counts: u32,
        /// Every second of the judged count over `LIMIT` had input in it ([`bursts_with_input`]).
        pub input_aligned: bool,
        /// The highest rate of the counts taken again before the judged one, if any.
        pub worst_disturbed: Option<f64>,
        /// It went out only when asked as a stock window (macOS refused the kit's floating one).
        pub out_stock: bool,
    }

    /// 0 PASS, 1 FAIL, 3 BLOCKED, and why; `unseen` says why nobody could see the screen, if so. The line says which
    /// cases went out only as a stock window.
    pub fn judge(front_rate: f64, cases: &[Case], unseen: Option<&str>) -> (i32, String) {
        let (code, why) = judge_cases(front_rate, cases, unseen);
        let stock: Vec<&str> = cases
            .iter()
            .filter(|c| c.out_stock)
            .map(|c| c.name)
            .collect();
        if stock.is_empty() {
            return (code, why);
        }
        (
            code,
            format!(
                "{why} ({} went out only as a stock window: normal level, the stock collection behaviour)",
                stock.join(", ")
            ),
        )
    }

    fn judge_cases(front_rate: f64, cases: &[Case], unseen: Option<&str>) -> (i32, String) {
        if let Some(why) = unseen {
            return (3, format!("BLOCKED: {why}"));
        }
        if front_rate > LIMIT {
            return (
                3,
                format!(
                    "BLOCKED: the window did not rest on screen ({front_rate:.1} wakeups/s): the other rows prove nothing"
                ),
            );
        }
        let mut fails = Vec::new();
        let mut blocked = Vec::new();
        for c in cases {
            if !c.went_out || c.notifies == 0 {
                let why = c
                    .out_why
                    .as_deref()
                    .unwrap_or("the window never left the screen or was never fed");
                blocked.push(format!("{}: {why}", c.name));
                continue;
            }
            if c.link_ran {
                fails.push(format!(
                    "{}: out of sight and notified, its display link ran with nothing to draw",
                    c.name
                ));
            }
            if c.link_unread {
                fails.push(format!(
                    "{}: its display link state was unreadable in a second it was out (no paused flag in the debug state): the count cannot be read",
                    c.name
                ));
            }
            if c.rate > LIMIT {
                if c.link_ran || c.link_unread {
                    fails.push(format!(
                        "{}: out of sight and notified {} times it woke {:.1} times a second (limit {LIMIT})",
                        c.name, c.notifies, c.rate
                    ));
                } else if c.input_s > 0 && c.input_aligned {
                    blocked.push(format!(
                        "{}: woke {:.1} times a second (limit {LIMIT}) with its display link paused or stopped in every second while the operator used the machine (input in every second over the limit; {} s of the last of {} counts): the count cannot tell the window's wakes from the window server's",
                        c.name, c.rate, c.input_s, c.counts
                    ));
                } else if c.input_s > 0 {
                    fails.push(format!(
                        "{}: out of sight and notified {} times it woke {:.1} times a second (limit {LIMIT}) with its display link paused, in seconds without input: something else woke it",
                        c.name, c.notifies, c.rate
                    ));
                } else {
                    fails.push(format!(
                        "{}: out of sight and notified {} times it woke {:.1} times a second (limit {LIMIT}) with its display link paused and no input: something else woke it",
                        c.name, c.notifies, c.rate
                    ));
                }
            }
            if c.rate <= LIMIT
                && c.input_s > 0
                && let Some(worst) = c.worst_disturbed.filter(|&w| w > LIMIT)
            {
                blocked.push(format!(
                    "{}: an earlier count woke {worst:.1} times a second (limit {LIMIT}) under the operator's input and no quiet count confirmed the pass ({} counts)",
                    c.name, c.counts
                ));
            }
            if c.frames > 1 {
                fails.push(format!("{}: drew {} frames out of sight", c.name, c.frames));
            }
            match c.back_ms {
                None => fails.push(format!(
                    "{}: back on screen, it never drew its pending notify",
                    c.name
                )),
                Some(ms) if ms > c.limit_ms => fails.push(format!(
                    "{}: back on screen, it drew its pending notify after {ms:.0} ms (limit {})",
                    c.name, c.limit_ms
                )),
                Some(_) => {}
            }
        }
        if !fails.is_empty() {
            return (1, format!("FAIL: {}", fails.join("; ")));
        }
        if !blocked.is_empty() {
            return (3, format!("BLOCKED: {}", blocked.join("; ")));
        }
        let said: Vec<String> = cases
            .iter()
            .map(|c| {
                let earlier = c
                    .worst_disturbed
                    .map(|w| format!(" (a disturbed count {w:.1}/s)"))
                    .unwrap_or_default();
                format!(
                    "{} {:.1}/s{earlier}, back in {:.0} ms",
                    c.name,
                    c.rate,
                    c.back_ms.unwrap_or(0.0)
                )
            })
            .collect();
        (
            0,
            format!("PASS: on screen {front_rate:.1}/s; {}", said.join("; ")),
        )
    }

    pub fn selftest() {
        let ok = Case {
            name: "covered",
            went_out: true,
            out_why: None,
            rate: 1.2,
            frames: 0,
            notifies: 6,
            back_ms: Some(30.0),
            limit_ms: SHOW_LIMIT_MS,
            link_ran: false,
            link_unread: false,
            input_s: 0,
            counts: 1,
            input_aligned: true,
            worst_disturbed: None,
            out_stock: false,
        };
        // A case that went out only as a stock window says so in the verdict, PASS or not
        let stocked = Case {
            out_stock: true,
            ..ok.clone()
        };
        let (code, why) = judge(0.4, &[stocked], None);
        assert_eq!(code, 0, "{why}");
        assert!(
            why.contains("covered went out only as a stock window"),
            "{why}"
        );
        assert_eq!(judge(0.4, std::slice::from_ref(&ok), None).0, 0);
        let spun = Case {
            rate: 61.0,
            link_ran: true,
            ..ok.clone()
        };
        assert_eq!(judge(0.4, &[spun], None).0, 1);
        // A link read running fails at any rate, and with the operator's input too
        let ran = Case {
            link_ran: true,
            ..ok.clone()
        };
        assert_eq!(judge(0.4, &[ran], None).0, 1);
        let ran_busy = Case {
            rate: 30.0,
            link_ran: true,
            input_s: 4,
            counts: COUNTS,
            ..ok.clone()
        };
        assert_eq!(judge(0.4, &[ran_busy], None).0, 1);
        // over the limit with the link paused: a FAIL with no input, BLOCKED only when the operator's input was there
        let woke = Case {
            rate: 15.6,
            ..ok.clone()
        };
        assert_eq!(judge(0.4, std::slice::from_ref(&woke), None).0, 1);
        let busy = Case {
            input_s: 3,
            counts: COUNTS,
            ..woke
        };
        let (code, why) = judge(0.4, &[busy], None);
        assert_eq!(code, 3, "{why}");
        assert!(why.contains("operator"), "{why}");
        // An unreadable link fails at any rate and never reads BLOCKED under input
        let unread = Case {
            link_unread: true,
            ..ok.clone()
        };
        let (code, why) = judge(0.4, &[unread], None);
        assert_eq!(code, 1);
        assert!(why.contains("unreadable"), "{why}");
        let unread_busy = Case {
            rate: 12.0,
            link_unread: true,
            input_s: 5,
            counts: COUNTS,
            ..ok.clone()
        };
        assert_eq!(judge(0.4, &[unread_busy], None).0, 1);
        // seconds over the limit without input: a FAIL, input elsewhere in the count or not
        let unaligned = Case {
            rate: 9.0,
            input_s: 2,
            counts: COUNTS,
            input_aligned: false,
            ..ok.clone()
        };
        assert_eq!(judge(0.4, &[unaligned], None).0, 1);
        // a pass after a disturbed count stands only when quiet
        let unconfirmed = Case {
            rate: 1.5,
            input_s: 3,
            counts: COUNTS,
            worst_disturbed: Some(9.8),
            ..ok.clone()
        };
        let (code, why) = judge(0.4, &[unconfirmed], None);
        assert_eq!(code, 3, "{why}");
        assert!(why.contains("no quiet count"), "{why}");
        let confirmed = Case {
            rate: 1.5,
            input_s: 0,
            counts: 2,
            worst_disturbed: Some(9.8),
            ..ok.clone()
        };
        let (code, why) = judge(0.4, &[confirmed], None);
        assert_eq!(code, 0, "{why}");
        assert!(why.contains("9.8"), "{why}");
        // when a count is taken again
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let rested = words(&["paused+held", "none+held", "paused+held"]);
        assert!(count_again(9.0, &[9, 20, 1], &rested, &[1, 1, 0], None, 1));
        assert!(!count_again(
            9.0,
            &[9, 20, 1],
            &rested,
            &[1, 1, 0],
            None,
            COUNTS
        ));
        assert!(
            !count_again(9.0, &[9, 20, 1], &rested, &[0, 1, 0], None, 1),
            "a burst without input"
        );
        assert!(
            !count_again(9.0, &[9, 20, 1], &rested, &[0, 0, 0], None, 1),
            "no input"
        );
        let unknown = words(&["paused+held", "unknown", "paused+held"]);
        assert!(
            !count_again(9.0, &[9, 20, 1], &unknown, &[1, 1, 1], None, 1),
            "an unreadable link"
        );
        let ran = words(&["paused+held", "run", "paused+held"]);
        assert!(
            !count_again(9.0, &[9, 20, 1], &ran, &[1, 1, 1], None, 1),
            "a running link"
        );
        assert!(
            count_again(1.5, &[1, 2, 1], &rested, &[0, 1, 0], Some(9.8), 2),
            "confirm quietly"
        );
        assert!(
            !count_again(1.5, &[1, 2, 1], &rested, &[0, 0, 0], Some(9.8), 2),
            "quiet: judged"
        );
        assert!(
            !count_again(1.5, &[1, 2, 1], &rested, &[1, 1, 1], None, 1),
            "nothing to confirm"
        );
        let stale = Case {
            back_ms: None,
            ..ok.clone()
        };
        assert_eq!(
            judge(0.4, &[stale], None).0,
            1,
            "a window that never redraws"
        );
        let late = Case {
            back_ms: Some(900.0),
            ..ok.clone()
        };
        assert_eq!(judge(0.4, &[late], None).0, 1);
        let stayed = Case {
            went_out: false,
            ..ok.clone()
        };
        assert_eq!(judge(0.4, &[stayed], None).0, 3);
        // MacOS refusing a miniaturize is BLOCKED and says so, never a FAIL
        let refused = Case {
            went_out: false,
            out_why: Some("macOS never miniaturized the window".into()),
            rate: 7.2,
            frames: 5,
            ..ok.clone()
        };
        let (code, why) = judge(0.4, &[refused], None);
        assert_eq!(code, 3);
        assert!(why.contains("never miniaturized"), "{why}");
        assert_eq!(judge(60.0, std::slice::from_ref(&ok), None).0, 3);
        assert_eq!(judge(0.4, &[ok], Some("the screen is locked")).0, 3);
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use objc2::rc::Retained;
    use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior};
    use objc2_foundation::NSPoint;
    use serde_json::json;
    use vulpine_gpui_components::gpui::{
        div, point, px, rgb, size, AnyWindowHandle, AppContext, AsyncApp, Bounds, Context, Entity,
        IntoElement, ParentElement, Render, Styled, Window, WindowBounds, WindowOptions,
    };

    use super::verdict::{
        bursts_with_input, count_again, judge, link_ran, link_unread, selftest, Case, SHOW_LIMIT_MS,
    };

    /// The feed out of sight: one notify this often (the Admin's read loop lands every 4 s; faster here so a short
    /// count sees several).
    const FEED_EVERY: Duration = Duration::from_millis(1_000);
    /// Each row counts this long.
    const MEASURE: Duration = Duration::from_secs(6);
    /// How many times a miniaturize is asked before the case reads BLOCKED (macOS let it pass).
    const MINIATURIZE_ASKS: u32 = 3;
    /// The deminiaturize animation runs before the window is on screen again (about 0.3 s); its limit adds that.
    const DEMINIATURIZE_LIMIT_MS: f64 = SHOW_LIMIT_MS + 400.0;
    /// The watched window's frame (GPUI's: origin top left) and where the cover opens, to its right, in points.
    const SPOT: (f64, f64, f64, f64) = (96.0, 140.0, 240.0, 140.0);
    const COVER_AWAY: (f64, f64) = (760.0, 140.0);

    /// The watched view: its value, its renders and the last value a render drew.
    struct Counter {
        value: u64,
        renders: Rc<Cell<u64>>,
        drawn: Rc<Cell<u64>>,
    }

    impl Render for Counter {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            self.renders.set(self.renders.get() + 1);
            self.drawn.set(self.value);
            div()
                .size_full()
                .bg(rgb(0x1f2630))
                .text_color(rgb(0xe8e4da))
                .child(format!("hidden_wake: value {}", self.value))
        }
    }

    /// The cover: an opaque block, never notified.
    struct Cover;

    impl Render for Cover {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().bg(rgb(0x334155))
        }
    }

    #[repr(C)]
    struct RusageInfoV4 {
        uuid: [u8; 16],
        // ri_user_time through ri_runnable_time; [2] pkg_idle_wkups, [3] interrupt_wkups.
        fields: [u64; 35],
    }

    #[link(name = "proc")]
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut RusageInfoV4) -> i32;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }

    /// Seconds since the operator's last input of any kind (keys, mouse, trackpad), from the HID system state: a read,
    /// no permission and no event tap.
    fn operator_idle_s() -> f64 {
        // SAFETY: a plain CoreGraphics read; 1 is kCGEventSourceStateHIDSystemState, !0 kCGAnyInputEventType.
        unsafe { CGEventSourceSecondsSinceLastEventType(1, u32::MAX) }
    }

    /// This process's package-idle plus interrupt wakeups so far (the idle row's counters).
    fn wakeups() -> u64 {
        let mut info = RusageInfoV4 {
            uuid: [0; 16],
            fields: [0; 35],
        };
        // SAFETY: flavor 4 is RUSAGE_INFO_V4, whose layout the struct mirrors; the buffer outlives the call.
        let rc = unsafe { proc_pid_rusage(std::process::id() as i32, 4, &mut info) };
        let _ = info.uuid;
        if rc == 0 {
            info.fields[2] + info.fields[3]
        } else {
            0
        }
    }

    async fn wait(cx: &mut AsyncApp, d: Duration) {
        cx.background_executor().timer(d).await;
    }

    fn ns_of(cx: &mut AsyncApp, handle: AnyWindowHandle) -> Option<Retained<NSWindow>> {
        cx.update_window(handle, |_, window, _| {
            vulpine_gpui_mac_shell::appkit::ns_window(window)
        })
        .ok()
        .flatten()
    }

    /// Milliseconds since `t`, to a tenth.
    fn ms_since(t: Instant) -> f64 {
        (t.elapsed().as_secs_f64() * 10_000.0).round() / 10.0
    }

    fn rate(from: u64, since: Instant) -> f64 {
        let rate = wakeups().saturating_sub(from) as f64 / since.elapsed().as_secs_f64();
        (rate * 100.0).round() / 100.0
    }

    fn visible(ns: &NSWindow) -> bool {
        ns.occlusionState().0 & 2 != 0
    }

    /// A window's display link now, from GPUI's debug state: `none` (no link attached), `paused` or `run`, `+held`
    /// while the fork holds it for a hidden window, `/vis` while AppKit reports the visible bit. Read once per feed
    /// tick, so it costs no wakeup of its own; a FAIL then says which second the link ran.
    fn link_word(cx: &mut AsyncApp, handle: AnyWindowHandle) -> String {
        let id = handle.window_id().as_u64();
        let state = cx.update(|cx| cx.debug_state());
        let Some(window) = state["windows"]
            .as_array()
            .and_then(|windows| windows.iter().find(|w| w["id"].as_u64() == Some(id)))
        else {
            return "unknown".into();
        };
        let platform = &window["platform"];
        let source = &platform["frame_source"];
        let mut word = match (source["attached"].as_bool(), source["paused"].as_bool()) {
            (Some(false), _) => "none",
            (_, Some(true)) => "paused",
            (_, Some(false)) => "run",
            _ => "unknown",
        }
        .to_string();
        if source["hidden"].as_bool() == Some(true) {
            word.push_str("+held");
        }
        if platform["occlusion_state_visible"].as_bool() == Some(true) {
            word.push_str("/vis");
        }
        word
    }

    fn options(x: f64, y: f64, w: f64, h: f64) -> WindowOptions {
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(x as f32), px(y as f32)),
                size: size(px(w as f32), px(h as f32)),
            })),
            focus: false,
            show: true,
            ..Default::default()
        }
    }

    /// How a case takes the window off the screen and brings it back.
    #[derive(Clone, Copy)]
    enum Way {
        OrderedOut,
        Miniaturized,
        Covered,
    }

    impl Way {
        fn name(self) -> &'static str {
            match self {
                Way::OrderedOut => "ordered-out",
                Way::Miniaturized => "miniaturized",
                Way::Covered => "covered",
            }
        }

        fn limit_ms(self) -> f64 {
            match self {
                Way::Miniaturized => DEMINIATURIZE_LIMIT_MS,
                _ => SHOW_LIMIT_MS,
            }
        }

        fn out(self, ns: &NSWindow, cover: &NSWindow) {
            match self {
                Way::OrderedOut => ns.orderOut(None),
                Way::Miniaturized => ns.miniaturize(None),
                Way::Covered => {
                    // the cover is the watched window's frame and 40 points more each way (AppKit's frames, origin
                    // bottom left, both read here), ordered above it
                    let spot = ns.frame();
                    cover.setFrameOrigin(NSPoint::new(spot.origin.x - 40.0, spot.origin.y - 40.0));
                    cover.orderFrontRegardless();
                }
            }
        }

        fn back(self, ns: &NSWindow, cover: &NSWindow) {
            match self {
                Way::OrderedOut => ns.orderFrontRegardless(),
                Way::Miniaturized => ns.deminiaturize(None),
                Way::Covered => {
                    let spot = ns.frame();
                    cover.setFrameOrigin(NSPoint::new(
                        spot.origin.x + spot.size.width + 120.0,
                        spot.origin.y - 40.0,
                    ));
                }
            }
        }
    }

    /// Takes the window out and waits for it to read hidden: (gone, why not, `stock` when it went out only as a stock
    /// window). A miniaturize macOS let pass (the window still visible a second later) is asked again, up to
    /// `MINIATURIZE_ASKS` times (about half the runs that set this found the window still on screen 1 s after one ask,
    /// and read a BLOCKED nobody could tell from a missing feed). Then once more as a stock window (normal level, the
    /// stock collection behaviour; put back after the case), and a refusal says what the desktop was doing (Stage
    /// Manager, minimize into the app icon, the front app).
    async fn go_out(
        cx: &mut AsyncApp,
        way: Way,
        ns: &NSWindow,
        cover: &NSWindow,
    ) -> (bool, Option<String>, Option<&'static str>) {
        way.out(ns, cover);
        let asks = match way {
            Way::Miniaturized => MINIATURIZE_ASKS,
            _ => 1,
        };
        for ask in 1..=asks {
            if ask > 1 {
                ns.miniaturize(None);
            }
            // a second for the order-out, the occlusion notification or the minimize animation
            let asked = Instant::now();
            while asked.elapsed() < Duration::from_millis(1_000) {
                wait(cx, Duration::from_millis(50)).await;
            }
            // the visible bit is what the case needs (AppKit's isMiniaturized read false on every run with the
            // window minimized and its visible bit clear, so it is only reported)
            if !visible(ns) {
                return (true, None, None);
            }
        }
        if let Way::Miniaturized = way {
            float(ns, false);
            ns.miniaturize(None);
            let asked = Instant::now();
            while asked.elapsed() < Duration::from_millis(1_000) {
                wait(cx, Duration::from_millis(50)).await;
            }
            if !visible(ns) {
                return (true, None, Some("stock"));
            }
            float(ns, true);
        }
        let why = match way {
            Way::Miniaturized => format!(
                "macOS never miniaturized the window ({asks} asks a second apart and one as a stock window; isMiniaturized {}, visible bit {}; {})",
                ns.isMiniaturized(),
                visible(ns),
                super::load_floor::desktop_now(operator_idle_s())
            ),
            _ => format!(
                "the window still read visible 1 s after it was {}",
                way.name()
            ),
        };
        (false, Some(why), None)
    }

    /// The watched window as `vulpine_gpui_mac_shell::appkit::window_number` sets it (`true`: floating level 3, on
    /// every Space, beside full-screen windows) or as a stock window (`false`: normal level, the stock collection
    /// behaviour).
    fn float(ns: &NSWindow, floating: bool) {
        if floating {
            ns.setLevel(3);
            ns.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary,
            );
        } else {
            ns.setLevel(0);
            ns.setCollectionBehavior(NSWindowCollectionBehavior::Default);
        }
    }

    /// One case: out, settled, fed for MEASURE (counted again while the operator's input disturbs it, see `COUNTS`), a
    /// last notify left pending, back, and the time to draw it.
    async fn case(
        cx: &mut AsyncApp,
        way: Way,
        (handle, ns): (AnyWindowHandle, &NSWindow),
        (cover_handle, cover): (AnyWindowHandle, &NSWindow),
        view: &Entity<Counter>,
        renders: &Rc<Cell<u64>>,
        drawn: &Rc<Cell<u64>>,
    ) -> Case {
        let notify = |cx: &mut AsyncApp| {
            cx.update(|cx| {
                view.update(cx, |v, cx| {
                    v.value += 1;
                    cx.notify();
                    v.value
                })
            })
        };
        let (went_out, out_why, out_via) = go_out(cx, way, ns, cover).await;
        let mut counts = 0u32;
        let mut disturbed = Vec::new();
        let (rate, frames, notifies, per_s, link, cover_link, input) = loop {
            counts += 1;
            let frames_before = renders.get();
            let (w, t) = (wakeups(), Instant::now());
            let mut notifies = 0u64;
            // each second's wakeups and, at its end, the watched window's link, the cover's and whether the operator
            // used the machine in it (the trace)
            let (mut per_s, mut link, mut cover_link, mut input) =
                (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            while t.elapsed() + FEED_EVERY <= MEASURE {
                notify(cx);
                notifies += 1;
                let tick = wakeups();
                wait(cx, FEED_EVERY).await;
                per_s.push(wakeups().saturating_sub(tick));
                link.push(link_word(cx, handle));
                cover_link.push(link_word(cx, cover_handle));
                input.push(u8::from(operator_idle_s() < FEED_EVERY.as_secs_f64()));
            }
            let rate = rate(w, t);
            let frames = renders.get() - frames_before;
            let worst_earlier = disturbed.iter().copied().reduce(f64::max);
            if went_out && count_again(rate, &per_s, &link, &input, worst_earlier, counts) {
                disturbed.push(rate);
                continue;
            }
            break (rate, frames, notifies, per_s, link, cover_link, input);
        };
        // one notify the window has not drawn: back on screen it must
        let pending = notify(cx);
        let back = Instant::now();
        way.back(ns, cover);
        // The back call's own time (the window server's fence for an order-front or a deminiaturize) and when the
        // visible bit came back (AppKit's occlusion notification, read every 2 ms), so a late draw says whether the
        // window server or GPUI took the time
        let call_ms = ms_since(back);
        let mut vis_ms = None;
        while drawn.get() < pending && back.elapsed() < Duration::from_secs(3) {
            if vis_ms.is_none() && visible(ns) {
                vis_ms = Some(ms_since(back));
            }
            wait(cx, Duration::from_millis(2)).await;
        }
        let back_ms = (drawn.get() >= pending).then(|| ms_since(back));
        // an order-front draws before AppKit says visible (the show intent): read the bit on, at most 500 ms more
        while vis_ms.is_none() && back.elapsed() < Duration::from_secs(3) {
            if visible(ns) {
                vis_ms = Some(ms_since(back));
                break;
            }
            if back_ms.is_some_and(|ms| ms_since(back) > ms + 500.0) {
                break;
            }
            wait(cx, Duration::from_millis(2)).await;
        }
        // the stock case's floating setup back, once its visible bit is read
        if out_via.is_some() {
            float(ns, true);
        }
        let row = Case {
            name: way.name(),
            went_out,
            out_why,
            rate,
            frames,
            notifies,
            back_ms,
            limit_ms: way.limit_ms(),
            link_ran: link_ran(&link),
            link_unread: link_unread(&link),
            input_s: input.iter().map(|&i| u32::from(i)).sum(),
            counts,
            input_aligned: bursts_with_input(&per_s, &input),
            worst_disturbed: disturbed.iter().copied().reduce(f64::max),
            out_stock: out_via.is_some(),
        };
        println!(
            "{}",
            json!({"schema": "vulpine.hidden-wake.v1", "row": row.name, "went_out": went_out,
                "out_why": row.out_why, "wakeups_per_s": rate, "frames": frames, "notifies": notifies,
                "back_ms": back_ms, "limit_ms": row.limit_ms, "per_s": per_s, "link": link,
                "cover_link": cover_link, "input": input, "counts": counts, "disturbed_rates": disturbed,
                "worst_disturbed_rate": row.worst_disturbed, "input_aligned": row.input_aligned,
                "link_unread": row.link_unread, "back_call_ms": call_ms, "visible_ms": vis_ms,
                "load1": super::load_floor::load1(), "out_via": out_via,
                "windowserver_cpu": super::load_floor::windowserver_cpu(&super::load_floor::procs()),
                "operator_idle_s": (operator_idle_s() * 10.0).round() / 10.0})
        );
        // settle on screen before the next case
        wait(cx, Duration::from_millis(1_000)).await;
        row
    }

    pub fn run() {
        selftest();
        super::load_floor::selftest();
        // The load floor before any window opens (support/load_floor.rs)
        if let Err(why) = super::load_floor::wait_for_floor("hidden_wake") {
            println!(
                "{}",
                json!({"schema": "vulpine.hidden-wake.v1", "verdict": format!("BLOCKED: {why}"), "exit": 3})
            );
            std::process::exit(3);
        }
        vulpine_gpui_mac_shell::appkit::accessory_application().run(move |cx| {
            vulpine_gpui_components::init(cx);
            #[cfg(target_os = "macos")]
            vulpine_gpui_mac_shell::close::install(cx);
            vulpine_gpui_mac_shell::appkit::accessory();
            let renders = Rc::new(Cell::new(0));
            let drawn = Rc::new(Cell::new(0));
            let (r, d) = (renders.clone(), drawn.clone());
            let mut view: Option<Entity<Counter>> = None;
            let opened = cx.open_window(options(SPOT.0, SPOT.1, SPOT.2, SPOT.3), |window, cx| {
                // floats on every Space and lets the mouse through, so no other window covers it (the idle row's way)
                vulpine_gpui_mac_shell::appkit::window_number(window, true);
                let v = cx.new(|_| Counter {
                    value: 0,
                    renders: r,
                    drawn: d,
                });
                view = Some(v.clone());
                v
            });
            let cover = cx.open_window(
                options(COVER_AWAY.0, COVER_AWAY.1, SPOT.2 + 80.0, SPOT.3 + 80.0),
                |window, cx| {
                    vulpine_gpui_mac_shell::appkit::window_number(window, true);
                    cx.new(|_| Cover)
                },
            );
            let (handle, cover_handle): (AnyWindowHandle, AnyWindowHandle) = match (opened, cover) {
                (Ok(a), Ok(b)) => (a.into(), b.into()),
                (Err(e), _) | (_, Err(e)) => {
                    println!("hidden_wake: BLOCKED, open_window: {e}");
                    std::process::exit(3);
                }
            };
            let view = view.expect("the view");
            cx.spawn(async move |cx| {
                wait(cx, Duration::from_millis(1_500)).await;
                let (Some(ns), Some(cover)) = (ns_of(cx, handle), ns_of(cx, cover_handle)) else {
                    println!("hidden_wake: BLOCKED, no NSWindow behind a GPUI window");
                    std::process::exit(3);
                };
                ns.orderFrontRegardless();
                wait(cx, Duration::from_millis(1_500)).await;
                // 1. on screen, at rest
                let (w0, t0) = (wakeups(), Instant::now());
                wait(cx, MEASURE).await;
                let front_rate = rate(w0, t0);
                let front_visible = visible(&ns);
                println!(
                    "{}",
                    json!({"schema": "vulpine.hidden-wake.v1", "row": "front",
                    "wakeups_per_s": front_rate, "occlusion_visible": front_visible,
                    "load1": super::load_floor::load1()})
                );
                // 2. three ways out and back
                let mut cases = Vec::new();
                for way in [Way::OrderedOut, Way::Miniaturized, Way::Covered] {
                    cases.push(
                        case(
                            cx,
                            way,
                            (handle, &ns),
                            (cover_handle, &cover),
                            &view,
                            &renders,
                            &drawn,
                        )
                        .await,
                    );
                }
                let unseen = super::screen::unseen(super::screen::screen_state());
                let (code, why) = judge(
                    front_rate,
                    &cases,
                    unseen
                        .or((!front_visible).then_some("the window never read visible on screen")),
                );
                println!(
                    "{}",
                    json!({"schema": "vulpine.hidden-wake.v1", "verdict": why, "exit": code})
                );
                std::process::exit(code);
            })
            .detach();
        });
    }
}

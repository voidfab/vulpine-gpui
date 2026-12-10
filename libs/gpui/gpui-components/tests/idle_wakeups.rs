//! The idle-wakeups row of the native gate: a kit window at rest must not wake its process.
//!
//! Every GPUI window used to wake its process at the display's refresh rate with nothing to draw: gpui-fast's macOS
//! platform kept the window's CVDisplayLink running while the window was visible (the showdown measured about 196
//! wakeups a second; an M3 laptop's 60 Hz panel shows 61). The kit links a patched platform
//! (the gpui-fast fork's idle display-link commit) that parks the link while GPUI wants no frame.
//!
//! The test is its own `main` (`harness = false`): it starts five copies of itself, each one GPUI app with one
//! window that floats without focus (an Accessory app, never activated, the mouse passes through):
//!
//! * `gallery`: the kit gallery (`vulpine_gpui_components::gallery::Gallery` in gpui-component's Root), the row's subject;
//! * `bare`: a plain gpui-fast window, no gpui-component, the bisection's other half;
//! * `canary`: a box moving every frame (`request_animation_frame`, inactive throttling off). It must wake its
//!   process and draw near the display's rate: a counter that sees no wakeups, or a window that is not on screen,
//!   would let an idle row pass for the wrong reason (BLOCKED), and an animation below 50 fps is a FAIL;
//! * `wake`: a settled window whose view is notified every 2 s from a timer. Every notify must be drawn, within
//!   100 ms: a parked display link that a notify does not restart would leave the window frozen (FAIL);
//! * `stream`: a view notified every 4 ms from a timer, BETWEEN frames (as a log or a feed delivers). It must draw at
//!   55 fps or more with no gap over 50 ms: a link that counts a frame drawn for data that arrived between vsyncs as
//!   idle parks and restarts under a steady stream (the showdown's four-loads set fell to a 47 fps second, FAIL). One
//!   long gap is the load-sensitive half: over its limit on a host that was not quiet by the perf-pins row's rule
//!   (`idle/host_quiet.rs`, observed once a second over the window) it is INVALID, never FAIL or PASS.
//!
//! * `recover`: a settled window whose display-link start is refused. Before each notify the test's own injector
//!   (`fault` below: under the Metal link's start and `CVDisplayLinkStart`, forwarding to the system's) is armed to
//!   refuse the next `RECOVER_REFUSALS` starts, and the platform's own restart (the session notification, below) makes
//!   the start it refuses: on macOS 14 and later a settled window's `CAMetalDisplayLink` is paused, not parked, and a
//!   notify only resumes it, so a notify alone starts nothing. Every notify must still be drawn, within
//!   `RECOVER_LIMIT_MS`: the patch used to clear `parked` before the start, so the waker never retried and the window
//!   froze (FAIL). An injector that refused nothing proves nothing (BLOCKED);
//! * `session`: a settled window whose next start (the injected restart) reports success but leaves the link stopped
//!   (CoreVideo stopping a link across a session switch, zeron's zui#3), so the notify is not drawn. After
//!   `SESSION_HOLD` the child posts `NSWorkspaceSessionDidBecomeActiveNotification` on its own workspace notification
//!   center; the window must draw within `SESSION_LIMIT_MS` of it. A notify drawn during the hold means the dud did not
//!   take (BLOCKED).
//! * `show` ([panoply](https://github.com/anzal1/panoply)'s shell-test toggle loop): a panel ordered out for
//!   `SHOW_HIDDEN`, then shown again the way the overlay's hotkey shows it (the view notified, then
//!   `orderFrontRegardless`), `SHOW_SHOWN` on screen, for the whole measured window. Each show's latency runs from the
//!   notify to the `on_next_frame` callback registered by the render that drew it (one vsync after that frame). Every
//!   show must be drawn and the p95 must stay within `SHOW_LIMIT_FRAMES` of the window's display (40 ms on a 60 Hz
//!   panel, `SHOW_LIMIT_MS` when the display's rate is unknown): a hidden window's display link restarted only by the
//!   occlusion notification (the window server's round trip after the order-front) put the p95 at 64 ms on a 60 Hz
//!   panel (FAIL). Its wakeups are not judged. The receipt also carries the order-front call's own p95
//!   (`show_front_ms_p95`): AppKit's window management makes a synchronous window-server fence inside it, which a busy
//!   window server answers whole frames late, so a FAIL says how much of its p95 the window server took before GPUI
//!   could draw.
//!
//! * `trail`: a shell that attaches a focus trail (`vulpine_gpui_components::focus_trail`) and lays its blaze over the
//!   window, over a page (a child view) of three labeled, ringed controls each wrapped in a spot: the Admin's shape.
//!   Nothing is focused, so it is judged as the bare window is: we measured a showcase tile with live spots at 60
//!   wakeups a second on one host, and the kit's headless gates, which count next-frame callbacks, cannot see a wake
//!   that asks for none.
//!
//! `-- --only a,b` runs those children alone (the canary always runs with them): one row's failure or a bisection.
//!
//! Each child settles for `VULPINE_IDLE_SETTLE_S` (15 s), then the parent counts its package-idle plus interrupt
//! wakeups (`proc_pid_rusage`, the showdown's method) over `VULPINE_IDLE_WINDOW_S` (15 s). A child reports at the end
//! whether its window was still visible (`occlusionState`) and how many frames it drew in the window. The gallery and
//! the bare window must wake at most 5 times a second and draw at most `IDLE_FRAMES` GPUI frames over the window (the
//! `trail` page too): wakeups catch a display link left running (it wakes the process without a frame to draw), frames
//! catch a view that redraws at rest. A sleeping display is BLOCKED, not PASS.
//!
//! Neither the HUD nor any child opens until the 1-minute load is under the load floor (12, waited for up to 180 s);
//! past that the row reads BLOCKED naming the load, the busiest processes and WindowServer's CPU
//! (support/load_floor.rs): the show row's p95 under load is the window server's order-front fence, not the window's.
//! load1 stands in for a busy window server, it does not cure one; a BLOCKED with the screen seen refuses a push as a
//! FAIL did, after up to 180 s of waiting here (and as long again in hidden_wake).
//!
//! Verdict: exit 0 PASS, 1 FAIL, 3 BLOCKED, 5 INVALID; `VULPINE_IDLE_OUT=<file>` also writes the receipt as JSON.
//! Nothing audible, no network, no focus taken.

#[cfg(target_os = "macos")]
#[path = "idle/host_quiet.rs"]
mod host_quiet;
#[cfg(target_os = "macos")]
#[path = "support/load_floor.rs"]
mod load_floor;
#[cfg(target_os = "macos")]
#[path = "show/mod.rs"]
mod show;
#[cfg(target_os = "macos")]
#[path = "idle/stream_gap.rs"]
mod stream_gap;

#[cfg(target_os = "macos")]
fn main() {
    show::hud::run_if_asked();
    match std::env::var("VULPINE_IDLE_CHILD") {
        Ok(kind) => macos::child(&kind),
        Err(_) => std::process::exit(macos::parent()),
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("idle_wakeups: macOS only, skipped");
}

#[cfg(target_os = "macos")]
#[path = "idle/fault.rs"]
mod fault;

#[cfg(target_os = "macos")]
mod macos {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    use objc2_app_kit::NSWindowOcclusionState;
    use serde_json::{json, Value};
    use vulpine_gpui_components::gallery::Gallery;
    use vulpine_gpui_components::gpui::{
        div, point, px, size, App, AppContext, Bounds, Context, IntoElement, ParentElement, Render,
        Styled, Window, WindowBounds, WindowOptions,
    };
    use vulpine_gpui_components::gpui_component::Root;

    /// The row's limit: wakeups a second for a settled window.
    pub const IDLE_LIMIT: f64 = 5.0;
    /// GPUI frames a settled window may draw over the whole window (an occlusion change may cost one or two).
    pub const IDLE_FRAMES: u64 = 2;
    /// Below this the canary proves nothing: the counter or the display saw no frames.
    const CANARY_MIN_WAKEUPS: f64 = 30.0;
    /// The canary's animation must hold this many frames a second (a 60 Hz panel draws 60).
    const CANARY_MIN_FPS: f64 = 50.0;
    /// A notify of a settled (parked) window must be drawn within this many milliseconds: the link restarts and
    /// delivers its next vsync (about 17 ms at 60 Hz) plus the link's own start.
    const WAKE_LIMIT_MS: f64 = 100.0;
    /// The `wake` child notifies its view this often once settled.
    const WAKE_EVERY: Duration = Duration::from_secs(2);
    /// The `stream` child notifies its view this often: faster than any display, always between two vsyncs.
    const STREAM_EVERY: Duration = Duration::from_millis(4);
    /// A steady stream must hold this many frames a second, with no gap between frames over the row's `gap_limit_ms`
    /// (50 ms on a quiet host, stretched by load to at most 150 ms: `stream_gap`).
    const STREAM_MIN_FPS: f64 = 55.0;
    /// The `recover` child notifies this often once settled, each time with the next starts refused.
    const RECOVER_EVERY: Duration = Duration::from_secs(2);
    /// Starts refused before each `recover` notify: the waker's, then the first retry's.
    const RECOVER_REFUSALS: u32 = 2;
    /// A notify whose starts were refused must still be drawn within this many milliseconds (the platform retries
    /// at 50 ms, then 100 ms, then draws on the next vsync).
    const RECOVER_LIMIT_MS: f64 = 500.0;
    /// The `session` child: a dud start and a notify this often, the session notification `SESSION_HOLD` later.
    const SESSION_EVERY: Duration = Duration::from_secs(3);
    const SESSION_HOLD: Duration = Duration::from_millis(400);
    /// The window must draw within this many milliseconds of the session notification.
    const SESSION_LIMIT_MS: f64 = 200.0;
    /// How long a fault child waits for the injected restart to reach the injector before it notifies anyway.
    const FAULT_TAKE_MAX: Duration = Duration::from_millis(100);
    /// The `show` child: hidden this long, then shown for `SHOW_SHOWN`, once settled, for the measured window.
    const SHOW_HIDDEN: Duration = Duration::from_millis(250);
    const SHOW_SHOWN: Duration = Duration::from_millis(350);
    /// A show's p95 (notify to the first `on_next_frame` after its frame) must stay within this many of the display's
    /// frames: 40 ms at 60 Hz, 20 ms at 120 Hz (the pre-started link and the order-in's own draw give about 1.5).
    pub const SHOW_LIMIT_FRAMES: f64 = 2.4;
    /// The limit when the window's display does not say its rate.
    pub const SHOW_LIMIT_MS: f64 = 40.0;

    /// The show row's limit for a display of `max_fps` frames a second.
    pub fn show_limit_ms(max_fps: Option<f64>) -> f64 {
        match max_fps {
            Some(fps) if fps > 0.0 => (SHOW_LIMIT_FRAMES * 1000.0 / fps * 10.0).round() / 10.0,
            _ => SHOW_LIMIT_MS,
        }
    }
    /// Fewer shows than this prove nothing (the child ended early or the window never left the screen).
    const SHOW_MIN: usize = 10;

    fn seconds(name: &str, default: f64) -> f64 {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    // ------------------------------------------------------------------ the parent: start, count, judge

    #[repr(C)]
    struct RusageInfoV4 {
        uuid: [u8; 16],
        // ri_user_time through ri_runnable_time; [2] pkg_idle_wkups, [3] interrupt_wkups, [7] phys_footprint.
        fields: [u64; 35],
    }

    #[link(name = "proc")]
    unsafe extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut RusageInfoV4) -> i32;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayIsAsleep(display: u32) -> u32;
    }

    /// (wakeups so far, footprint in MiB) of a process.
    fn wakeups(pid: u32) -> Option<(u64, f64)> {
        let mut info = RusageInfoV4 {
            uuid: [0; 16],
            fields: [0; 35],
        };
        // SAFETY: flavor 4 is RUSAGE_INFO_V4, whose layout the struct mirrors; the buffer outlives the call.
        let rc = unsafe { proc_pid_rusage(pid as i32, 4, &mut info) };
        (rc == 0).then(|| {
            let _ = info.uuid;
            (
                info.fields[2] + info.fields[3],
                info.fields[7] as f64 / 1_048_576.0,
            )
        })
    }

    fn display_asleep() -> bool {
        // SAFETY: plain CoreGraphics reads with no arguments to keep alive.
        unsafe { CGDisplayIsAsleep(CGMainDisplayID()) != 0 }
    }

    struct Run {
        kind: &'static str,
        child: Child,
    }

    include!("idle/judge.rs");

    /// Every child, in the order they open. `trail`: a page of focus-trail spots under a shell that attaches the trail,
    /// at rest (the Admin's shape); judged as the bare window is.
    const KINDS: [&str; 9] = [
        "gallery", "bare", "canary", "wake", "stream", "recover", "session", "show", "trail",
    ];

    /// The children `--only a,b` names (after `--`), or every one.
    fn only_kinds(args: impl Iterator<Item = String>) -> Option<Vec<String>> {
        let mut args = args.skip_while(|a| a != "--only").skip(1);
        args.next()
            .map(|v| v.split(',').map(|w| w.trim().to_string()).collect())
    }

    /// The stamp stays on the HUD this long before the row exits.
    const STAMP_HOLD_MS: u64 = 1200;

    pub fn parent() -> i32 {
        judge_selftest();
        super::load_floor::selftest();
        // The load floor before the HUD or any child opens (support/load_floor.rs); the show row's p95 is the
        // window server's fence under load
        if let Err(why) = super::load_floor::wait_for_floor("idle_wakeups") {
            println!("  {why}\nidle_wakeups: BLOCKED");
            let receipt = json!({"schema": "vulpine.native-gate.idle-wakeups.v1", "result": "BLOCKED",
                "rows": [], "fails": [], "blocked": [why], "invalid": [],
                "load_floor": {"load1_max": super::load_floor::LOAD_MAX,
                    "wait_s": super::load_floor::WAIT.as_secs()}});
            if let Ok(path) = std::env::var("VULPINE_IDLE_OUT") {
                let _ = std::fs::write(&path, format!("{receipt:#}\n"));
            }
            return super::show::exit_code(super::show::Mode::get(), "BLOCKED");
        }
        let (mode, mut hud) = super::show::begin("idle_wakeups");
        let settle = seconds("VULPINE_IDLE_SETTLE_S", 15.0);
        let window = seconds("VULPINE_IDLE_WINDOW_S", 15.0);
        hud.case(
            1,
            2,
            "settling",
            "Nine windows open, none focused: the gallery, a bare window, an animating canary, a notified window, a fed view, a recovering view, a session view, a hide-and-show panel and a page of focus-trail spots.",
        );
        hud.step(1, 2, "Letting every window settle", settle);
        let exe = std::env::current_exe().expect("the test's own path");
        let mut runs = Vec::new();
        // `-- --only a,b` runs those children alone (a row's failure, a bisection); the canary always runs.
        let only = only_kinds(std::env::args());
        for kind in KINDS
            .into_iter()
            .filter(|k| *k == "canary" || only.as_ref().is_none_or(|o| o.iter().any(|w| w == k)))
        {
            let child = Command::new(&exe)
                .env("VULPINE_IDLE_CHILD", kind)
                .env("VULPINE_IDLE_SETTLE_S", settle.to_string())
                .env("VULPINE_IDLE_WINDOW_S", window.to_string())
                .env_remove("DYLD_INSERT_LIBRARIES")
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("start a child window");
            runs.push(Run { kind, child });
        }
        std::thread::sleep(Duration::from_secs_f64(settle));
        hud.case(
            2,
            2,
            "measuring",
            "Counting each process's wakeups and frames: a settled window must sleep; the canary and the fed view must keep drawing.",
        );
        hud.step(2, 2, "Counting wakeups and frames", window);
        let asleep_start = display_asleep();
        let load_start = super::stream_gap::load_now();
        let start: Vec<_> = runs.iter().map(|r| wakeups(r.child.id())).collect();
        let t0 = Instant::now();
        // The window is watched by the perf-pins row's quiet-host rule, once a second.
        let looks = super::host_quiet::watch(Duration::from_secs_f64(window));
        let end: Vec<_> = runs.iter().map(|r| wakeups(r.child.id())).collect();
        let host = super::host_quiet::host_over(&looks);
        let (host_quiet, host_noise) = match &host {
            super::stream_gap::Host::Quiet => (json!(true), Value::Null),
            super::stream_gap::Host::Busy(why) => (json!(false), json!(why)),
            super::stream_gap::Host::Unread => (Value::Null, Value::Null),
        };
        let elapsed = t0.elapsed().as_secs_f64();
        let asleep = asleep_start || display_asleep();
        let gap_limit = super::stream_gap::limit_now(load_start);
        let mut rows = Vec::new();
        for ((run, a), b) in runs.iter_mut().zip(start).zip(end) {
            let reported = run
                .child
                .stdout
                .take()
                .and_then(|out| BufReader::new(out).lines().map_while(Result::ok).last())
                .and_then(|line| serde_json::from_str::<Value>(&line).ok())
                .unwrap_or(Value::Null);
            let _ = run.child.wait();
            let rate = match (a, b) {
                (Some((w0, _)), Some((w1, _))) => Some((w1 - w0) as f64 / elapsed),
                _ => None,
            };
            rows.push(json!({
                "kind": run.kind,
                "wakeups_per_s": rate.map(|r| (r * 10.0).round() / 10.0),
                "footprint_mib": b.map(|(_, mib)| (mib * 10.0).round() / 10.0),
                "visible": reported["visible"],
                "fps": reported["fps"],
                "frames": reported["frames"],
                "notifies": reported["notifies"],
                "drawn": reported["drawn"],
                "wake_ms_max": reported["wake_ms_max"],
                "gap_ms_max": reported["gap_ms_max"],
                "gap_limit_ms": (run.kind == "stream").then(|| gap_limit["limit_ms"].clone()),
                "host_quiet": (run.kind == "stream").then(|| host_quiet.clone()),
                "host_noise": (run.kind == "stream").then(|| host_noise.clone()),
                "held": reported["held"],
                "link_starts": reported["link_starts"],
                "refused": reported["refused"],
                "duds": reported["duds"],
                "fault_log": reported["fault_log"],
                "show_ms": reported["show_ms"],
                "show_ms_p50": reported["show_ms_p50"],
                "show_ms_p95": reported["show_ms_p95"],
                "max_fps": reported["max_fps"],
                "show_front_ms_p95": reported["show_front_ms_p95"],
            }));
        }
        let (result, fails, blocked, invalid) = judge(&rows, asleep);
        let settled = |key: &str| {
            rows.iter()
                .filter(|r| r["kind"] == "gallery" || r["kind"] == "bare")
                .filter_map(|r| r[key].as_f64())
                .fold(0.0f64, f64::max)
        };
        let canary = |key: &str| {
            rows.iter()
                .find(|r| r["kind"] == "canary")
                .and_then(|r| r[key].as_f64())
                .unwrap_or(0.0)
        };
        hud.measures(&[
            (
                "wakeups",
                format!(
                    "settled {} · canary {}",
                    super::show::checks::wakeups(settled("wakeups_per_s")),
                    super::show::checks::wakeups(canary("wakeups_per_s"))
                ),
            ),
            (
                "frames",
                format!(
                    "settled {} · canary {}",
                    settled("frames") as u64,
                    canary("frames") as u64
                ),
            ),
        ]);
        // The HUD's stamp says the INVALID lines with the blocked ones; the receipt keeps them apart.
        let end = super::show::end_row(
            mode,
            hud,
            result,
            fails,
            [blocked, invalid.clone()].concat(),
            None,
            None,
            Duration::from_millis(STAMP_HOLD_MS),
        );
        let (result, fails, late_verdict) = (end.result, end.fails, end.text_verdict);
        let blocked: Vec<String> = end
            .blocked
            .into_iter()
            .filter(|line| !invalid.contains(line))
            .collect();
        let receipt = json!({
            "show": {"mode": mode.word(), "text_verdict": late_verdict},
            "schema": "vulpine.native-gate.idle-wakeups.v1",
            "result": result,
            "limit_wakeups_per_s": IDLE_LIMIT,
            "limit_frames_at_rest": IDLE_FRAMES,
            "limit_show_frames_p95": SHOW_LIMIT_FRAMES,
            "settle_s": settle,
            "window_s": (elapsed * 10.0).round() / 10.0,
            "display_asleep": asleep,
            "stream_gap": gap_limit,
            "host_quiet": {
                "quiet": host_quiet,
                "why": host_noise,
                "looks": looks.len(),
                "rule": {
                    "load_per_core_below": super::host_quiet::LOAD_PER_CORE_MAX,
                    "build_cpu_percent_min": super::host_quiet::BUILD_CPU_MIN,
                    "build_processes": super::host_quiet::BUILD_PROCESSES,
                },
            },
            "rows": rows,
            "fails": fails,
            "blocked": blocked,
            "invalid": invalid,
        });
        for row in receipt["rows"].as_array().into_iter().flatten() {
            println!(
                "idle_wakeups: {:<8} {:>6} wakeups/s  {:>6} MiB  frames {}  fps {}  wake ms max {}  show ms p50/p95 {}/{} (order-front p95 {})  visible {}",
                row["kind"].as_str().unwrap_or("?"),
                row["wakeups_per_s"],
                row["footprint_mib"],
                row["frames"],
                row["fps"],
                row["wake_ms_max"],
                row["show_ms_p50"],
                row["show_ms_p95"],
                row["show_front_ms_p95"],
                row["visible"]
            );
        }
        for line in fails.iter().chain(invalid.iter()).chain(blocked.iter()) {
            println!("  {line}");
        }
        println!("idle_wakeups: {result}");
        if let Ok(path) = std::env::var("VULPINE_IDLE_OUT")
            && let Err(err) = std::fs::write(&path, format!("{receipt:#}\n"))
        {
            eprintln!("idle_wakeups: VULPINE_IDLE_OUT {path}: {err}");
        }
        super::show::exit_code(mode, result)
    }

    include!("idle/judge_selftest.rs");

    // ------------------------------------------------------------------ a child: one window, then a report

    include!("idle/views.rs");

    /// Nearest rank, as panoply's bench.py takes its p95 (`sorted[int(n * q) - 1]`).
    fn rank(sorted: &[f64], q: f64) -> Option<f64> {
        let at = ((sorted.len() as f64 * q) as usize).max(1) - 1;
        sorted.get(at).copied()
    }

    /// Posts `NSWorkspaceSessionDidBecomeActiveNotification` on this process's own workspace notification center (it
    /// reaches only this app's observers; main thread).
    fn post_session_active() {
        use objc2_app_kit::{NSWorkspace, NSWorkspaceSessionDidBecomeActiveNotification};
        // SAFETY: AppKit's shared workspace and its notification center on the main thread; the name is AppKit's own
        // constant and no object is attached.
        unsafe {
            NSWorkspace::sharedWorkspace()
                .notificationCenter()
                .postNotificationName_object(NSWorkspaceSessionDidBecomeActiveNotification, None);
        }
    }

    pub fn child(kind: &str) {
        let settle = Duration::from_secs_f64(seconds("VULPINE_IDLE_SETTLE_S", 15.0));
        let window_len = Duration::from_secs_f64(seconds("VULPINE_IDLE_WINDOW_S", 15.0));
        if matches!(kind, "recover" | "session") {
            crate::fault::install_metal();
        }
        let kind = kind.to_string();
        let _ = WINDOW.set((Instant::now(), settle, window_len));
        vulpine_gpui_mac_shell::appkit::accessory_application().run(move |cx: &mut App| {
            vulpine_gpui_components::init(cx);
            #[cfg(target_os = "macos")]
            vulpine_gpui_mac_shell::close::install(cx);
            vulpine_gpui_mac_shell::appkit::accessory();
            let (origin, extent) = match kind.as_str() {
                "gallery" => ((40.0, 80.0), (640.0, 420.0)),
                "bare" => ((700.0, 80.0), (360.0, 200.0)),
                "wake" => ((40.0, 540.0), (360.0, 160.0)),
                "stream" => ((420.0, 540.0), (360.0, 160.0)),
                "recover" => ((1080.0, 80.0), (300.0, 160.0)),
                "session" => ((1080.0, 300.0), (300.0, 160.0)),
                "show" => ((800.0, 540.0), (260.0, 160.0)),
                "trail" => ((1080.0, 520.0), (300.0, 160.0)),
                _ => ((700.0, 300.0), (360.0, 200.0)),
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(origin.0), px(origin.1)),
                    size: size(px(extent.0), px(extent.1)),
                })),
                focus: false,
                show: true,
                // The canary measures the display's rate, not GPUI's 30 fps cap for inactive windows.
                inactive_frame_interval: None,
                ..Default::default()
            };
            let canary = std::rc::Rc::new(std::cell::RefCell::new(None));
            let canary_slot = canary.clone();
            let wake = std::rc::Rc::new(std::cell::RefCell::new(None));
            let wake_slot = wake.clone();
            let stream = std::rc::Rc::new(std::cell::RefCell::new(None));
            let stream_slot = stream.clone();
            let faulted = std::rc::Rc::new(std::cell::RefCell::new(None));
            let faulted_slot = faulted.clone();
            let shown = std::rc::Rc::new(std::cell::RefCell::new(None));
            let shown_slot = shown.clone();
            let opened = match kind.as_str() {
                "show" => cx
                    .open_window(options, move |window, cx| {
                        vulpine_gpui_mac_shell::appkit::window_number(window, true);
                        let view = cx.new(|_| Shown::default());
                        *shown_slot.borrow_mut() = Some(view.clone());
                        view
                    })
                    .map(|h| h.into()),
                "recover" | "session" => cx
                    .open_window(options, move |window, cx| {
                        vulpine_gpui_mac_shell::appkit::window_number(window, true);
                        let view = cx.new(|_| Faulted::default());
                        *faulted_slot.borrow_mut() = Some(view.clone());
                        view
                    })
                    .map(|h| h.into()),
                "gallery" => cx
                    .open_window(options, |window, cx| {
                        vulpine_gpui_mac_shell::appkit::window_number(window, true);
                        let gallery = cx.new(|_| Gallery::new(None));
                        let counted = cx.new(|_| Counted { inner: gallery });
                        cx.new(|cx| Root::new(counted, window, cx))
                    })
                    .map(|h| h.into()),
                "bare" => cx
                    .open_window(options, |window, cx| {
                        vulpine_gpui_mac_shell::appkit::window_number(window, true);
                        cx.new(|_| Bare)
                    })
                    .map(|h| h.into()),
                "trail" => cx
                    .open_window(options, |window, cx| {
                        vulpine_gpui_mac_shell::appkit::window_number(window, true);
                        let page = cx.new(|_| TrailPage);
                        cx.new(|_| TrailShell {
                            page,
                            trail: vulpine_gpui_components::focus_trail::FocusTrail::new(false),
                            attached: false,
                        })
                    })
                    .map(|h| h.into()),
                "wake" => cx
                    .open_window(options, move |window, cx| {
                        vulpine_gpui_mac_shell::appkit::window_number(window, true);
                        let view = cx.new(|_| Wake {
                            asked: None,
                            sent: 0,
                            drawn: 0,
                            worst_ms: 0.0,
                        });
                        *wake_slot.borrow_mut() = Some(view.clone());
                        view
                    })
                    .map(|h| h.into()),
                "stream" => cx
                    .open_window(options, move |window, cx| {
                        vulpine_gpui_mac_shell::appkit::window_number(window, true);
                        let view = cx.new(|_| Stream {
                            pushed: 0,
                            counted: 0,
                            last: None,
                            gap_ms: 0.0,
                            from: Instant::now(),
                            settle,
                            window: window_len,
                        });
                        *stream_slot.borrow_mut() = Some(view.clone());
                        view
                    })
                    .map(|h| h.into()),
                _ => cx
                    .open_window(options, move |window, cx| {
                        vulpine_gpui_mac_shell::appkit::window_number(window, true);
                        let view = cx.new(|_| Canary {
                            frames: 0,
                            counted: 0,
                            from: Instant::now(),
                            settle,
                            window: window_len,
                        });
                        *canary_slot.borrow_mut() = Some(view.clone());
                        view
                    })
                    .map(|h| h.into()),
            };
            let handle: vulpine_gpui_components::gpui::AnyWindowHandle = match opened {
                Ok(handle) => handle,
                Err(err) => {
                    eprintln!("idle_wakeups child {kind}: open_window: {err}");
                    std::process::exit(2);
                }
            };
            // The wake child: once settled (its link parked), a notify every WAKE_EVERY until the window ends.
            if let Some(view) = wake.borrow().clone() {
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(settle).await;
                    // By the clock, as the fault rows below: the timers drift (about 100 ms a cycle, more on a busy
                    // laptop), so a seventh notify counted by periods could be sent after the report's deadline
                    // and read as "a parked link never woke" (one run at load 14: 6 of 7 drawn, 2 runs of 4).
                    let born = WINDOW.get().map_or_else(Instant::now, |w| w.0);
                    let needs = Duration::from_secs_f64(WAKE_LIMIT_MS / 1000.0);
                    loop {
                        cx.background_executor().timer(WAKE_EVERY).await;
                        if born.elapsed() + needs >= settle + window_len {
                            break;
                        }
                        cx.update(|cx| {
                            view.update(cx, |view, cx| {
                                view.asked = Some(Instant::now());
                                view.sent += 1;
                                cx.notify();
                            })
                        });
                    }
                })
                .detach();
            }
            // The stream child: a notify every STREAM_EVERY for the whole run, always between two vsyncs.
            if let Some(view) = stream.borrow().clone() {
                cx.spawn(async move |cx| loop {
                    cx.background_executor().timer(STREAM_EVERY).await;
                    cx.update(|cx| {
                        view.update(cx, |view, cx| {
                            view.pushed += 1;
                            cx.notify();
                        })
                    });
                })
                .detach();
            }
            // The fault cases, once settled. `recover`: refuse the next starts, restart the link, then notify.
            // `session`: make the next start a dud, restart the link, notify, and after the hold post session
            // activation again.
            if let Some(view) = faulted.borrow().clone() {
                let session = kind == "session";
                cx.spawn(async move |cx| {
                    use std::sync::atomic::Ordering;
                    cx.background_executor().timer(settle).await;
                    let (every, needs) = if session {
                        (
                            SESSION_EVERY,
                            FAULT_TAKE_MAX
                                + SESSION_HOLD
                                + Duration::from_secs_f64(SESSION_LIMIT_MS / 1000.0),
                        )
                    } else {
                        (
                            RECOVER_EVERY,
                            FAULT_TAKE_MAX + Duration::from_secs_f64(RECOVER_LIMIT_MS / 1000.0),
                        )
                    };
                    // By the clock, not by counting periods: the timers drift (about 100 ms a cycle), and a fault
                    // sent less than its limit before the report would be judged before it could be drawn.
                    let born = WINDOW.get().map_or_else(Instant::now, |w| w.0);
                    loop {
                        cx.background_executor().timer(every).await;
                        if born.elapsed() + needs >= settle + window_len {
                            break;
                        }
                        if session {
                            crate::fault::DUD.store(1, Ordering::Release);
                        } else {
                            crate::fault::REFUSE.store(RECOVER_REFUSALS, Ordering::Release);
                        }
                        // The fault needs a start to land on. A notify starts nothing on macOS 14 and later: a settled
                        // window's CAMetalDisplayLink is paused, not parked, and the waker only resumes it. So the
                        // platform's own restart (the session notification: every window's link stopped and started
                        // again) makes the start the fault takes, before the notify that must be drawn.
                        let taken = || {
                            crate::fault::REFUSED.load(Ordering::Acquire)
                                + crate::fault::DUDS.load(Ordering::Acquire)
                        };
                        let before = taken();
                        cx.update(|_| post_session_active());
                        let asked = Instant::now();
                        while taken() == before && asked.elapsed() < FAULT_TAKE_MAX {
                            cx.background_executor()
                                .timer(Duration::from_millis(2))
                                .await;
                        }
                        cx.update(|cx| {
                            view.update(cx, |view, cx| {
                                view.asked = Some(Instant::now());
                                view.from = None;
                                view.sent += 1;
                                view.notifies.push((crate::fault::now_ms(), None));
                                cx.notify();
                            })
                        });
                        if !session {
                            continue;
                        }
                        cx.background_executor().timer(SESSION_HOLD).await;
                        cx.update(|cx| {
                            view.update(cx, |view, _| {
                                if view.asked.is_some() {
                                    view.held += 1;
                                    view.from = Some(Instant::now());
                                }
                            });
                            post_session_active();
                        });
                    }
                })
                .detach();
            }
            // The show child, once settled: ordered out, then notified and ordered front (the overlay's hotkey path),
            // until the measured window ends; it ends on screen.
            if let Some(view) = shown.borrow().clone() {
                cx.spawn(async move |cx| {
                    cx.background_executor().timer(settle).await;
                    let ns = cx
                        .update_window(handle, |_, window, _| {
                            vulpine_gpui_mac_shell::appkit::ns_window(window)
                        })
                        .ok()
                        .flatten();
                    let Some(ns) = ns else {
                        return;
                    };
                    let fps = ns.screen().map(|screen| screen.maximumFramesPerSecond());
                    cx.update(|cx| view.update(cx, |view, _| view.max_fps = fps));
                    let born = WINDOW.get().map_or_else(Instant::now, |w| w.0);
                    while born.elapsed() + SHOW_HIDDEN + SHOW_SHOWN < settle + window_len {
                        ns.orderOut(None);
                        cx.background_executor().timer(SHOW_HIDDEN).await;
                        cx.update(|cx| {
                            view.update(cx, |view, cx| {
                                view.pending = Some(Instant::now());
                                view.sent += 1;
                                cx.notify();
                            })
                        });
                        let front = Instant::now();
                        ns.orderFrontRegardless();
                        let ms = (front.elapsed().as_secs_f64() * 100_000.0).round() / 100.0;
                        cx.update(|cx| view.update(cx, |view, _| view.fronts_ms.push(ms)));
                        cx.background_executor().timer(SHOW_SHOWN).await;
                    }
                })
                .detach();
            }
            // One timer for the whole run: it fires once, after the parent's window has closed.
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(settle + window_len + Duration::from_millis(500))
                    .await;
                let visible = cx
                    .update_window(handle, |_, window, _| {
                        vulpine_gpui_mac_shell::appkit::ns_window(window).map(|ns| {
                            ns.occlusionState()
                                .contains(NSWindowOcclusionState::Visible)
                        })
                    })
                    .ok()
                    .flatten();
                let streamed = cx.update(|cx| {
                    stream.borrow().as_ref().map(|view| {
                        let view = view.read(cx);
                        (view.counted, (view.gap_ms * 10.0).round() / 10.0)
                    })
                });
                let counted = cx
                    .update(|cx| canary.borrow().as_ref().map(|view| view.read(cx).counted))
                    .or(streamed.map(|s| s.0))
                    .or_else(|| {
                        matches!(kind.as_str(), "gallery" | "bare" | "trail")
                            .then(|| DRAWS.load(std::sync::atomic::Ordering::Relaxed))
                    });
                let gap_ms_max = streamed.map(|s| s.1);
                let fps =
                    counted.map(|n| (n as f64 / window_len.as_secs_f64() * 10.0).round() / 10.0);
                let woke = cx.update(|cx| {
                    wake.borrow().as_ref().map(|view| {
                        let view = view.read(cx);
                        (view.sent, view.drawn, (view.worst_ms * 10.0).round() / 10.0)
                    })
                });
                let faults = cx.update(|cx| {
                    faulted.borrow().as_ref().map(|view| {
                        let view = view.read(cx);
                        let w = (view.sent, view.drawn, (view.worst_ms * 10.0).round() / 10.0);
                        (w, view.held, view.notifies.clone())
                    })
                });
                let fault_log = faults.as_ref().map(|f| {
                    let starts = crate::fault::LOG
                        .lock()
                        .map(|log| log.clone())
                        .unwrap_or_default();
                    json!({"notifies": f.2, "starts": starts})
                });
                let held = faults.as_ref().map(|f| f.1);
                let woke = woke.or(faults.map(|f| f.0));
                let showed = cx.update(|cx| {
                    shown.borrow().as_ref().map(|view| {
                        let view = view.read(cx);
                        let mut fronts = view.fronts_ms.clone();
                        fronts.sort_by(f64::total_cmp);
                        (
                            view.sent,
                            view.shows_ms.borrow().clone(),
                            view.max_fps,
                            rank(&fronts, 0.95),
                        )
                    })
                });
                let max_fps = showed.as_ref().and_then(|s| s.2);
                let mut show_sorted = showed.as_ref().map(|s| s.1.clone()).unwrap_or_default();
                show_sorted.sort_by(f64::total_cmp);
                let front_p95 = showed.as_ref().and_then(|s| s.3);
                let woke = woke.or(showed.as_ref().map(|(sent, ms, _, _)| {
                    (
                        *sent,
                        ms.len() as u64,
                        show_sorted.last().copied().unwrap_or(0.0),
                    )
                }));
                let show_ms = showed.map(|s| s.1);
                let (show_p50, show_p95) = if show_ms.is_some() {
                    (rank(&show_sorted, 0.5), rank(&show_sorted, 0.95))
                } else {
                    (None, None)
                };
                let (link_starts, refused, duds) = {
                    use std::sync::atomic::Ordering::Relaxed;
                    (
                        crate::fault::CALLS.load(Relaxed),
                        crate::fault::REFUSED.load(Relaxed),
                        crate::fault::DUDS.load(Relaxed),
                    )
                };
                println!(
                    "{}",
                    json!({
                        "kind": kind,
                        "visible": visible,
                        "frames": counted,
                        "fps": fps,
                        "notifies": woke.map(|w| w.0),
                        "drawn": woke.map(|w| w.1),
                        "wake_ms_max": woke.map(|w| w.2),
                        "gap_ms_max": gap_ms_max,
                        "held": held,
                        "link_starts": link_starts,
                        "refused": refused,
                        "duds": duds,
                        "fault_log": fault_log,
                        "show_ms": show_ms,
                        "show_ms_p50": show_p50,
                        "show_ms_p95": show_p95,
                        "max_fps": max_fps,
                        "show_front_ms_p95": front_p95,
                    })
                );
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    }
}

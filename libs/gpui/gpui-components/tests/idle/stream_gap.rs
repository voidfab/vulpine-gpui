//! The stream row's gap limit, stretched by the host's load.
//!
//! On a quiet host a steady stream keeps the row's written bounds: 55 fps or more and no gap between frames over
//! [`QUIET_GAP_MS`]. A run once failed on one 70 ms gap at 113 fps while two builds compiled: the window server and the
//! child shared the cores with rustc, so one frame came late without any parked link. The fps bound is never stretched
//! (a parked link drops whole seconds, which the fps catches at any load); the gap bound is stretched by the 1-minute
//! load per core times `VULPINE_TEST_DEADLINE_SCALE`, but capped at [`GAP_SCALE_CAP`] instead of a deadline's usual
//! 16x: at 3x the limit is 150 ms, so the regression the row exists for (a link that parks under a stream, the
//! showdown's frozen second) and an injected 200 ms stall still fail on the busiest host. The load is read at the
//! window's start and its end and the higher one is used, because the 1-minute average lags a burst.
//!
//! `VULPINE_IDLE_STREAM_STALL_MS=<ms>` (the proof's seam) makes the stream child block its main thread once, that
//! long, halfway through the measured window: the row must FAIL with it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The longest gap between two frames of a steady stream on a quiet host.
pub const QUIET_GAP_MS: f64 = 50.0;
/// The most the gap limit is stretched (150 ms): an injected 200 ms stall fails at any load.
pub const GAP_SCALE_CAP: f64 = 3.0;
/// The most the operator may stretch a deadline (the gateway's `DEADLINE_SCALE_MAX`).
const DEADLINE_SCALE_MAX: f64 = 64.0;

/// Load per core, clamped to at least 1 (no reading is 1).
pub fn load_scale(load: Option<f64>, cores: usize) -> f64 {
    match load {
        Some(load) if load.is_finite() && load > 0.0 => (load / cores.max(1) as f64).max(1.0),
        _ => 1.0,
    }
}

/// The gap limit in ms for a load factor and an operator scale: [`QUIET_GAP_MS`] times their product, at most
/// [`GAP_SCALE_CAP`] times; an operator scale under 1 squeezes it (a failing run).
pub fn gap_limit_ms(load_scale: f64, operator: f64) -> f64 {
    (QUIET_GAP_MS * (load_scale * operator).min(GAP_SCALE_CAP) * 10.0).round() / 10.0
}

/// The host's 1-minute load average, if it reads.
pub fn load_now() -> Option<f64> {
    unsafe extern "C" {
        fn getloadavg(loadavg: *mut f64, nelem: i32) -> i32;
    }
    let mut loads = [0f64; 3];
    // SAFETY: getloadavg writes at most `nelem` (1) doubles into a 3-slot buffer.
    let filled = unsafe { getloadavg(loads.as_mut_ptr(), 1) };
    (filled >= 1).then_some(loads[0])
}

/// The limit for a window that began at load `start` (read now for its end), with what it was read from.
pub fn limit_now(start: Option<f64>) -> serde_json::Value {
    let load = [start, load_now()]
        .into_iter()
        .flatten()
        .fold(None, |m: Option<f64>, l| Some(m.map_or(l, |m| m.max(l))));
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let scale = load_scale(load, cores);
    let operator = operator_scale(std::env::var("VULPINE_TEST_DEADLINE_SCALE").ok().as_deref());
    serde_json::json!({
        "limit_ms": gap_limit_ms(scale, operator),
        "load_1m": load.map(|l| (l * 100.0).round() / 100.0),
        "cores": cores,
        "operator_scale": operator,
    })
}

/// `VULPINE_TEST_DEADLINE_SCALE`: unset or blank is 1; a value that is not a number in (0, 64] is a panic naming
/// the variable, never a silent default.
pub fn operator_scale(raw: Option<&str>) -> f64 {
    match raw.map(str::trim) {
        None | Some("") => 1.0,
        Some(text) => match text.parse::<f64>() {
            Ok(s) if s.is_finite() && s > 0.0 && s <= DEADLINE_SCALE_MAX => s,
            _ => panic!(
                "VULPINE_TEST_DEADLINE_SCALE={text:?} is not a number in (0, {DEADLINE_SCALE_MAX}]"
            ),
        },
    }
}

/// What the host did over the measured window, by the perf-pins row's rule (`host_quiet.rs`).
#[derive(Clone, Debug, PartialEq)]
pub enum Host {
    /// Every observation in the window was quiet.
    Quiet,
    /// Not quiet, and why (the load per core over its bar, a build tool at work).
    Busy(String),
    /// Nothing was observed: judged as a quiet host is (a gap over its limit stays a FAIL).
    Unread,
}

/// The stream row's verdict.
#[derive(Clone, Debug, PartialEq)]
pub enum Stream {
    Pass,
    Fail(String),
    /// Measured, but on a host that was not quiet: proves nothing either way, never a pass.
    Invalid(String),
}

/// The stream row's verdict from its fps, its longest gap, the gap's limit, the fps floor and the host. The fps floor
/// fails at any load (a parked link drops whole seconds); a gap over its limit fails on a quiet host (or one not
/// observed) and is INVALID on a host that was not quiet; a gap that is no number never passes.
pub fn stream_verdict(fps: f64, gap: f64, limit: f64, min_fps: f64, host: &Host) -> Stream {
    // The HUD's units (numbersFormatted): fps at one decimal, whole ms rounded up so a gap past the limit never prints
    // as the limit itself.
    let said = || {
        format!(
            "stream: a steady stream drew {fps:.1} fps with a {:.0} ms gap (limits {min_fps:.1} fps, {limit:.0} ms)",
            gap.ceil()
        )
    };
    // An fps that is no number is under the floor too.
    if fps.is_nan() || fps < min_fps || !gap.is_finite() {
        return Stream::Fail(said());
    }
    if gap <= limit {
        return Stream::Pass;
    }
    match host {
        Host::Busy(why) => Stream::Invalid(format!(
            "{} on a host that was not quiet ({why}): one long gap there proves nothing either way",
            said()
        )),
        Host::Quiet | Host::Unread => Stream::Fail(said()),
    }
}

/// The proof's seam: once per process, halfway through the measured window, block this (the main) thread for
/// `VULPINE_IDLE_STREAM_STALL_MS`.
pub fn stall_once(since: Duration, settle: Duration, window: Duration) {
    static DONE: AtomicBool = AtomicBool::new(false);
    if since < settle + window / 2 || DONE.load(Ordering::Relaxed) {
        return;
    }
    DONE.store(true, Ordering::Relaxed);
    if let Some(ms) = std::env::var("VULPINE_IDLE_STREAM_STALL_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

/// The rule's own cases, run with the judge's before every measurement.
pub fn selftest() {
    assert_eq!(load_scale(None, 12), 1.0);
    assert_eq!(load_scale(Some(f64::NAN), 12), 1.0);
    assert_eq!(
        load_scale(Some(6.0), 12),
        1.0,
        "a quiet host keeps the written bound"
    );
    assert_eq!(load_scale(Some(24.0), 12), 2.0);
    assert_eq!(gap_limit_ms(1.0, 1.0), QUIET_GAP_MS);
    assert_eq!(
        gap_limit_ms(1.5, 1.0),
        75.0,
        "a 70 ms gap passes at 1.5 load per core"
    );
    assert_eq!(gap_limit_ms(16.0, 1.0), 150.0, "capped at 3x");
    assert!(
        gap_limit_ms(16.0, 64.0) < 200.0,
        "an injected 200 ms stall fails at any load and any operator scale"
    );
    assert_eq!(
        gap_limit_ms(1.0, 0.5),
        25.0,
        "the operator squeezes a failing run"
    );
    assert_eq!(operator_scale(None), 1.0);
    assert_eq!(operator_scale(Some(" ")), 1.0);
    assert_eq!(operator_scale(Some("2")), 2.0);
}

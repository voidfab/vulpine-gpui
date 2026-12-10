// The idle row's verdict (included into idle_wakeups.rs's `macos` module, beside `judge_selftest`): moved here whole to
// keep the row's file under its size cap.

/// The verdict over the children's numbers, kept apart from the measuring so it is tested on its own: the result
/// (FAIL, then INVALID, then BLOCKED, then PASS), and the failing, blocked and invalid lines.
pub fn judge(
    rows: &[Value],
    asleep: bool,
) -> (&'static str, Vec<String>, Vec<String>, Vec<String>) {
    use super::stream_gap::{stream_verdict, Host, Stream};
    let mut fails = Vec::new();
    let mut blocked = Vec::new();
    let mut invalid = Vec::new();
    if asleep {
        blocked.push(
            "the display slept during the window: nothing is composited, so no row is read".into(),
        );
    }
    for row in rows {
        let kind = row["kind"].as_str().unwrap_or("?");
        let Some(rate) = row["wakeups_per_s"].as_f64() else {
            fails.push(format!("{kind}: no wakeup count (the process ended early)"));
            continue;
        };
        if row["visible"] != json!(true) {
            blocked.push(format!(
                "{kind}: the window was not visible at the end, so its display link could not run"
            ));
            continue;
        }
        match kind {
            "canary" => {
                let fps = row["fps"].as_f64().unwrap_or(0.0);
                if rate < CANARY_MIN_WAKEUPS {
                    blocked.push(format!(
                        "canary: {rate:.1} wakeups/s while animating (under {CANARY_MIN_WAKEUPS}): the count is blind"
                    ));
                } else if fps < CANARY_MIN_FPS {
                    fails.push(format!(
                        "canary: the animation drew {fps:.1} fps (under {CANARY_MIN_FPS:.1} fps)"
                    ));
                }
            }
            "stream" => {
                let fps = row["fps"].as_f64().unwrap_or(0.0);
                let gap = row["gap_ms_max"].as_f64().unwrap_or(f64::INFINITY);
                let limit = row["gap_limit_ms"]
                    .as_f64()
                    .unwrap_or(super::stream_gap::QUIET_GAP_MS);
                let host = match row["host_quiet"].as_bool() {
                    Some(true) => Host::Quiet,
                    Some(false) => {
                        Host::Busy(row["host_noise"].as_str().unwrap_or("unsaid").into())
                    }
                    None => Host::Unread,
                };
                match stream_verdict(fps, gap, limit, STREAM_MIN_FPS, &host) {
                    Stream::Pass => {}
                    Stream::Fail(line) => fails.push(line),
                    Stream::Invalid(line) => invalid.push(line),
                }
            }
            "wake" => {
                let sent = row["notifies"].as_u64().unwrap_or(0);
                let drawn = row["drawn"].as_u64().unwrap_or(0);
                let worst = row["wake_ms_max"].as_f64().unwrap_or(f64::INFINITY);
                if sent == 0 {
                    fails.push("wake: no notify was sent".into());
                } else if drawn < sent {
                    fails.push(format!(
                        "wake: {drawn} of {sent} notifies of a settled window were drawn (a parked link never woke)"
                    ));
                } else if worst > WAKE_LIMIT_MS {
                    fails.push(format!(
                        "wake: a settled window drew a notify after {worst:.1} ms (limit {WAKE_LIMIT_MS})"
                    ));
                }
            }
            "recover" => {
                let sent = row["notifies"].as_u64().unwrap_or(0);
                let drawn = row["drawn"].as_u64().unwrap_or(0);
                let worst = row["wake_ms_max"].as_f64().unwrap_or(f64::INFINITY);
                if row["refused"].as_u64().unwrap_or(0) == 0 || sent == 0 {
                    blocked.push(format!(
                        "recover: the injector refused no display-link start ({} calls, {sent} notifies): the case saw nothing",
                        row["link_starts"]
                    ));
                } else if drawn < sent {
                    fails.push(format!(
                        "recover: {drawn} of {sent} notifies drawn after a refused display-link start (the window froze)"
                    ));
                } else if worst > RECOVER_LIMIT_MS {
                    fails.push(format!(
                        "recover: a notify after a refused start drew after {worst:.1} ms (limit {RECOVER_LIMIT_MS})"
                    ));
                }
            }
            "session" => {
                let sent = row["notifies"].as_u64().unwrap_or(0);
                let drawn = row["drawn"].as_u64().unwrap_or(0);
                let held = row["held"].as_u64().unwrap_or(0);
                let worst = row["wake_ms_max"].as_f64().unwrap_or(f64::INFINITY);
                if row["duds"].as_u64().unwrap_or(0) == 0 || sent == 0 {
                    blocked.push(format!(
                        "session: the injector made no dud start ({} calls, {sent} notifies): the case saw nothing",
                        row["link_starts"]
                    ));
                } else if held < sent {
                    blocked.push(format!(
                        "session: {} of {sent} notifies drew before the session notification: the dud did not stop the link",
                        sent - held
                    ));
                } else if drawn < sent {
                    fails.push(format!(
                        "session: {drawn} of {sent} stopped links restarted on session activation (the window froze)"
                    ));
                } else if worst > SESSION_LIMIT_MS {
                    fails.push(format!(
                        "session: a window drew {worst:.1} ms after session activation (limit {SESSION_LIMIT_MS})"
                    ));
                }
            }
            "show" => {
                let sent = row["notifies"].as_u64().unwrap_or(0);
                let drawn = row["drawn"].as_u64().unwrap_or(0);
                let p95 = row["show_ms_p95"].as_f64().unwrap_or(f64::INFINITY);
                let limit = show_limit_ms(row["max_fps"].as_f64());
                if (sent as usize) < SHOW_MIN {
                    blocked.push(format!(
                        "show: {sent} shows sent (under {SHOW_MIN}): the case saw nothing"
                    ));
                } else if drawn < sent {
                    fails.push(format!(
                        "show: {drawn} of {sent} shows drawn (a shown window froze)"
                    ));
                } else if p95 > limit {
                    let front = row["show_front_ms_p95"].as_f64().map_or(String::new(), |f| {
                        format!("; the order-front call itself (the window server's fence) took {f:.0} ms at p95")
                    });
                    fails.push(format!(
                        "show: a hidden window showed its next frame in {:.0} ms at p95 (limit {limit} ms, {SHOW_LIMIT_FRAMES} frames of {}){front}",
                        p95.ceil(),
                        row["max_fps"]
                    ));
                }
            }
            _ => {
                if rate > IDLE_LIMIT {
                    fails.push(format!(
                        "{kind}: {rate:.1} wakeups/s at rest (limit {IDLE_LIMIT})"
                    ));
                }
                match row["frames"].as_u64() {
                    Some(frames) if frames > IDLE_FRAMES => fails.push(format!(
                        "{kind}: drew {frames} GPUI frames at rest (limit {IDLE_FRAMES})"
                    )),
                    Some(_) => {}
                    None => fails.push(format!("{kind}: no frame count")),
                }
            }
        }
    }
    let result = if !fails.is_empty() {
        "FAIL"
    } else if !invalid.is_empty() {
        "INVALID"
    } else if !blocked.is_empty() {
        "BLOCKED"
    } else {
        "PASS"
    };
    (result, fails, blocked, invalid)
}

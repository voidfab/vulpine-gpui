/// The verdict's own cases, run before every measurement: a blind canary is BLOCKED, a busy idle window is a
/// FAIL, a quiet one with a seeing canary is a PASS.
fn judge_selftest() {
    let row = |kind: &str, rate: f64, fps: f64| json!({"kind": kind, "wakeups_per_s": rate, "visible": true, "fps": fps, "frames": 0});
    let quiet = [
        row("gallery", 0.4, 0.0),
        row("bare", 0.2, 0.0),
        row("canary", 120.0, 60.0),
    ];
    assert_eq!(judge(&quiet, false).0, "PASS");
    let busy = [
        row("gallery", 61.5, 0.0),
        row("bare", 0.2, 0.0),
        row("canary", 120.0, 60.0),
    ];
    assert_eq!(judge(&busy, false).0, "FAIL");
    let blind = [
        row("gallery", 0.4, 0.0),
        row("bare", 0.2, 0.0),
        row("canary", 0.5, 0.0),
    ];
    assert_eq!(judge(&blind, false).0, "BLOCKED");
    let slow = [
        row("gallery", 0.4, 0.0),
        row("bare", 0.2, 0.0),
        row("canary", 90.0, 22.0),
    ];
    assert_eq!(judge(&slow, false).0, "FAIL");
    assert_eq!(judge(&quiet, true).0, "BLOCKED");
    // A settled window that redraws is a FAIL even when its process sleeps, and a quiet one with a frame or two from an
    // occlusion change is not.
    let mut redrawing = quiet.clone();
    redrawing[0]["frames"] = json!(450);
    assert_eq!(judge(&redrawing, false).0, "FAIL");
    let mut nudged = quiet.clone();
    nudged[1]["frames"] = json!(2);
    assert_eq!(judge(&nudged, false).0, "PASS");
    let mut uncounted = quiet.clone();
    uncounted[0]["frames"] = Value::Null;
    assert_eq!(judge(&uncounted, false).0, "FAIL");
    let wake = |sent: u64, drawn: u64, ms: f64| {
        json!({"kind": "wake", "wakeups_per_s": 3.0, "visible": true,
               "notifies": sent, "drawn": drawn, "wake_ms_max": ms})
    };
    assert_eq!(judge(&[wake(6, 6, 24.0)], false).0, "PASS");
    assert_eq!(judge(&[wake(6, 5, 24.0)], false).0, "FAIL");
    assert_eq!(judge(&[wake(6, 6, 400.0)], false).0, "FAIL");
    assert_eq!(judge(&[wake(0, 0, 0.0)], false).0, "FAIL");
    let stream = |fps: f64, gap: f64| json!({"kind": "stream", "wakeups_per_s": 250.0, "visible": true, "fps": fps, "gap_ms_max": gap});
    assert_eq!(judge(&[stream(60.0, 24.0)], false).0, "PASS");
    assert_eq!(judge(&[stream(47.0, 24.0)], false).0, "FAIL");
    assert_eq!(judge(&[stream(59.0, 120.0)], false).0, "FAIL");
    // A 70 ms gap passes under the load that stretched the limit; a 200 ms stall never.
    let loaded = |gap: f64| json!({"kind": "stream", "wakeups_per_s": 250.0, "visible": true, "fps": 113.2, "gap_ms_max": gap, "gap_limit_ms": 75.0});
    assert_eq!(judge(&[loaded(70.0)], false).0, "PASS");
    assert_eq!(judge(&[loaded(200.0)], false).0, "FAIL");
    // Sweep 15's 70 ms gap over its 59 ms limit on a host perf-pins calls not quiet is INVALID, its line kept apart
    // from the FAILs; the same gap on a quiet host (or one not observed) fails; the fps floor fails on any host; and a
    // FAIL elsewhere outranks it.
    let busy = |fps: f64, gap: f64, quiet: Value| json!({"kind": "stream", "wakeups_per_s": 250.0, "visible": true, "fps": fps, "gap_ms_max": gap, "gap_limit_ms": 59.0, "host_quiet": quiet, "host_noise": "load 1.18 per core, the bar 0.35"});
    let (verdict, fails, _, invalid) = judge(&[busy(59.6, 70.0, json!(false))], false);
    assert_eq!((verdict, fails.len(), invalid.len()), ("INVALID", 0, 1));
    assert!(
        invalid[0].contains("70 ms gap") && invalid[0].contains("load 1.18"),
        "{invalid:?}"
    );
    assert_eq!(judge(&[busy(59.6, 70.0, json!(true))], false).0, "FAIL");
    assert_eq!(judge(&[busy(59.6, 70.0, Value::Null)], false).0, "FAIL");
    assert_eq!(judge(&[busy(47.0, 70.0, json!(false))], false).0, "FAIL");
    assert_eq!(judge(&[busy(59.6, 40.0, json!(false))], false).0, "PASS");
    assert_eq!(
        judge(&[busy(59.6, 70.0, json!(false)), wake(6, 5, 24.0)], false).0,
        "FAIL"
    );
    assert_eq!(judge(&[busy(59.6, 70.0, json!(false))], true).0, "INVALID");
    super::stream_gap::selftest();
    // A refused start the window recovers from passes; a frozen window fails; an injector that never fired, or a dud
    // that did not stop the link, sees nothing.
    let recover = |refused: u64, sent: u64, drawn: u64, ms: f64| {
        json!({"kind": "recover", "wakeups_per_s": 2.0, "visible": true, "refused": refused,
               "link_starts": 20, "notifies": sent, "drawn": drawn, "wake_ms_max": ms})
    };
    assert_eq!(judge(&[recover(14, 7, 7, 170.0)], false).0, "PASS");
    assert_eq!(judge(&[recover(8, 7, 0, 0.0)], false).0, "FAIL");
    assert_eq!(judge(&[recover(14, 7, 7, 900.0)], false).0, "FAIL");
    assert_eq!(judge(&[recover(0, 7, 7, 30.0)], false).0, "BLOCKED");
    let session = |duds: u64, sent: u64, held: u64, drawn: u64, ms: f64| {
        json!({"kind": "session", "wakeups_per_s": 2.0, "visible": true, "duds": duds, "link_starts": 9,
               "notifies": sent, "held": held, "drawn": drawn, "wake_ms_max": ms})
    };
    assert_eq!(judge(&[session(4, 4, 4, 4, 40.0)], false).0, "PASS");
    assert_eq!(judge(&[session(4, 4, 4, 0, 0.0)], false).0, "FAIL");
    assert_eq!(judge(&[session(4, 4, 4, 4, 700.0)], false).0, "FAIL");
    assert_eq!(judge(&[session(4, 4, 1, 4, 20.0)], false).0, "BLOCKED");
    assert_eq!(judge(&[session(0, 4, 4, 4, 20.0)], false).0, "BLOCKED");
    // A show drawn at the link's next vsync passes; one that waits for the occlusion notification, or a show never
    // drawn, fails; a child that never hid its window saw nothing.
    let show = |sent: u64, drawn: u64, p95: f64| {
        json!({"kind": "show", "wakeups_per_s": 9.0, "visible": true,
               "notifies": sent, "drawn": drawn, "show_ms_p95": p95, "max_fps": 60})
    };
    assert_eq!(judge(&[show(20, 20, 24.0)], false).0, "PASS");
    assert_eq!(judge(&[show(20, 20, 70.0)], false).0, "FAIL");
    assert_eq!(judge(&[show(20, 19, 24.0)], false).0, "FAIL");
    assert_eq!(judge(&[show(2, 2, 24.0)], false).0, "BLOCKED");
    // On a 120 Hz display the limit halves: the 30 ms that pass at 60 Hz are a FAIL there.
    let mut fast = show(20, 20, 30.0);
    fast["max_fps"] = json!(120);
    assert_eq!(judge(&[fast], false).0, "FAIL");
    let mut boundary = show(20, 20, 20.0);
    boundary["max_fps"] = json!(120);
    assert_eq!(judge(std::slice::from_ref(&boundary), false).0, "PASS");
    boundary["show_ms_p95"] = json!(20.07);
    let (verdict, reasons, _, _) = judge(std::slice::from_ref(&boundary), false);
    assert_eq!(verdict, "FAIL");
    assert!(reasons[0].contains("21 ms at p95"), "{reasons:?}");
    assert_eq!(boundary["show_ms_p95"], json!(20.07));
    assert_eq!(show_limit_ms(None), SHOW_LIMIT_MS);
    assert_eq!(show_limit_ms(Some(60.0)), 40.0);
}

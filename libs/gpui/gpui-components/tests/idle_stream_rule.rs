//! The idle row's stream rule and the quiet-host rule it reads, headless: the idle row itself (`idle_wakeups`, its own
//! main) needs a display, so the decision is tested here, in every test step.
//!
//! Sweep 15: "stream: a steady stream drew 59.6 fps with a 70 ms gap (limits 55.0 fps, 59 ms)" on a host the same
//! sweep's perf-pins row called not quiet. That gap is INVALID there, never a FAIL or a PASS; on a quiet host it stays
//! a FAIL, and an fps under the floor is a FAIL at any load.

#![cfg(target_os = "macos")]

#[path = "idle/host_quiet.rs"]
#[allow(dead_code)]
mod host_quiet;
#[path = "idle/stream_gap.rs"]
#[allow(dead_code)]
mod stream_gap;

use host_quiet::{build_processes_from_ps, host_over, why_not_quiet, Observation};
use stream_gap::{stream_verdict, Host, Stream};

const MIN_FPS: f64 = 55.0;

#[test]
fn a_long_gap_on_a_busy_host_is_invalid_and_on_a_quiet_one_a_fail() {
    let busy = Host::Busy("load 1.18 per core (bar 0.35)".into());
    match stream_verdict(59.6, 70.0, 59.0, MIN_FPS, &busy) {
        Stream::Invalid(why) => {
            assert!(
                why.contains("59.6 fps with a 70 ms gap (limits 55.0 fps, 59 ms)"),
                "{why}"
            );
            assert!(
                why.contains("not quiet") && why.contains("load 1.18 per core"),
                "{why}"
            );
        }
        other => panic!("sweep 15's gap on a busy host: {other:?}"),
    }
    for host in [Host::Quiet, Host::Unread] {
        assert!(
            matches!(
                stream_verdict(59.6, 70.0, 59.0, MIN_FPS, &host),
                Stream::Fail(_)
            ),
            "{host:?}"
        );
    }
}

#[test]
fn the_fps_floor_fails_at_any_load_and_a_missing_gap_is_never_excused() {
    let busy = Host::Busy("rustc at 98%".into());
    assert!(matches!(
        stream_verdict(47.0, 30.0, 59.0, MIN_FPS, &busy),
        Stream::Fail(_)
    ));
    assert!(matches!(
        stream_verdict(47.0, 300.0, 59.0, MIN_FPS, &busy),
        Stream::Fail(_)
    ));
    assert!(matches!(
        stream_verdict(60.0, f64::INFINITY, 59.0, MIN_FPS, &busy),
        Stream::Fail(_)
    ));
    assert!(matches!(
        stream_verdict(60.0, f64::NAN, 59.0, MIN_FPS, &busy),
        Stream::Fail(_)
    ));
}

#[test]
fn a_stream_within_its_limits_passes_on_any_host() {
    for host in [Host::Quiet, Host::Busy("load".into()), Host::Unread] {
        assert_eq!(
            stream_verdict(60.0, 40.0, 50.0, MIN_FPS, &host),
            Stream::Pass
        );
    }
}

#[test]
fn the_quiet_rule_is_perf_pins_own() {
    let ps = "  0.0 /usr/bin/rustc\n 98.2 /Users/x/.rustup/toolchains/1.98.1/bin/rustc\n  1.0 ld\n  0.9 cargo\n\
              12.0 WindowServer\n  5.0 swift-frontend\n nope\n";
    assert_eq!(
        build_processes_from_ps(ps),
        vec![
            ("rustc".to_string(), 98.2),
            ("ld".to_string(), 1.0),
            ("swift-frontend".to_string(), 5.0)
        ]
    );
    let quiet = Observation {
        load_per_core: Some(0.34),
        builds: vec![],
    };
    assert_eq!(why_not_quiet(&quiet), None);
    let loaded = Observation {
        load_per_core: Some(0.35),
        builds: vec![],
    };
    assert!(
        why_not_quiet(&loaded).is_some_and(|why| why.contains("0.35")),
        "quiet means strictly below the bar"
    );
    let building = Observation {
        load_per_core: Some(0.1),
        builds: vec![("rustc".into(), 98.2)],
    };
    assert!(why_not_quiet(&building).is_some_and(|why| why.contains("rustc")));
    assert_eq!(host_over(&[]), Host::Unread);
    assert_eq!(host_over(&[quiet.clone(), quiet.clone()]), Host::Quiet);
    match host_over(&[quiet.clone(), loaded, quiet]) {
        Host::Busy(why) => assert!(why.contains("0.35"), "{why}"),
        other => panic!("one loaded second in the window: {other:?}"),
    }
}

//! A process panel's program run through the std half alone, as a host runs it: started lazily, its lines parsed, a
//! declared view's frame decoded, everything else it sent applied or ignored by the protocol's rules, and its exit
//! turned into a cleared panel (a crash into one notice with stderr's last line).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use std::ffi::OsString;

use serde_json::json;
use vulpine_gpui_panel_kit::process::{self, wire, Event, Out, ProcessManifest, RunState, Shown};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/process")
        .join(name)
}

/// The events until `done` says stop, or a panic after 10 s.
fn events_until(
    rx: &async_channel::Receiver<Event>,
    mut done: impl FnMut(&Event) -> bool,
) -> Vec<Event> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut out = Vec::new();
    while Instant::now() < deadline {
        match rx.try_recv() {
            Ok(event) => {
                let stop = done(&event);
                out.push(event);
                if stop {
                    return out;
                }
            }
            Err(async_channel::TryRecvError::Empty) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(async_channel::TryRecvError::Closed) => break,
        }
    }
    panic!("the program did not finish in time: {out:#?}");
}

fn hello() -> String {
    wire::initialize("Test host", "beacon", Path::new("/x"), false, &[])
}

#[test]
fn a_program_starts_lazily_speaks_json_lines_and_exits_when_stdin_closes() {
    let dir = fixture("beacon");
    let manifest = ProcessManifest::read(&dir).expect("the fixture's manifest");
    let mut handle = process::spawn_lazy(&manifest, &dir);
    assert!(!handle.is_running(), "nothing runs before the first open");
    assert!(handle.send("{}".into()).is_err());
    let rx = handle.start(hello()).unwrap().expect("a fresh start");
    assert!(
        handle.start(hello()).unwrap().is_none(),
        "a running program is not started twice"
    );
    let mut shown: Shown<process::Picture> = Shown::new(&manifest);
    shown.started();
    let first = events_until(&rx, |e| matches!(e, Event::Frame { .. }));
    let mut malformed = 0;
    for event in first {
        match event {
            Event::Out(out) => {
                shown.apply(out);
            }
            Event::Frame { view_id } => {
                let picture = handle
                    .take_frame(&view_id)
                    .expect("its mailbox")
                    .expect("the dot decodes");
                assert_eq!((picture.width, picture.height), (1, 1));
                assert!(handle.take_frame(&view_id).is_none(), "taken once");
                assert!(shown.set_frame(&view_id, picture).unwrap().is_none());
            }
            Event::Malformed(line) => {
                malformed += 1;
                assert!(line.contains("this line is not JSON"), "{line}");
            }
            Event::Exited { .. } => panic!("it runs until its stdin closes"),
            Event::Limit(over) => panic!("a beacon is far under its limits: {over:?}"),
        }
    }
    assert_eq!(malformed, 1);
    assert_eq!(
        shown.statuses("beacon").next().unwrap().text.as_deref(),
        Some("initialized")
    );
    // The undeclared view's frame never reached the host (dropped before its decode).
    handle
        .send(wire::feed("greetings", &json!({"items": ["hi"]})))
        .unwrap();
    for event in events_until(
        &rx,
        |e| matches!(e, Event::Out(Out::Status { id, .. }) if id == "fed"),
    ) {
        if let Event::Out(out) = event {
            shown.apply(out);
        }
    }
    assert_eq!(
        shown.statuses("beacon").nth(1).unwrap().text.as_deref(),
        Some("a feed came")
    );
    handle.stop();
    let last = events_until(&rx, |e| matches!(e, Event::Exited { .. }));
    let Some(Event::Exited { success, code, .. }) = last.last() else {
        panic!()
    };
    assert!(*success, "a clean exit when stdin closed ({code:?})");
    let freed = shown.on_exit_clear(*success, *code, "");
    assert_eq!(freed.len(), 1, "the dot is handed back to be freed");
    assert_eq!(shown.run, RunState::Stopped);
    assert!(shown.statuses("beacon").all(|s| s.text.is_none()));
}

#[test]
fn a_crash_becomes_one_notice_with_stderrs_last_line() {
    let dir = fixture("crash");
    let manifest = ProcessManifest::read(&dir).unwrap();
    let mut handle = process::spawn_lazy(&manifest, &dir);
    let rx = handle.start(hello()).unwrap().unwrap();
    let mut shown: Shown<()> = Shown::new(&manifest);
    shown.started();
    for event in events_until(&rx, |e| matches!(e, Event::Exited { .. })) {
        match event {
            Event::Out(out) => {
                shown.apply(out);
            }
            Event::Exited {
                success,
                code,
                stderr_tail,
            } => {
                assert!(!success);
                assert_eq!(code, Some(3));
                handle.exited();
                shown.on_exit_clear(success, code, &stderr_tail);
            }
            other => panic!("{other:?}"),
        }
    }
    assert!(!handle.is_running());
    assert_eq!(shown.run, RunState::Crashed);
    assert_eq!(
        shown.notice().unwrap().text,
        "Crash stopped with an error (exit 3): boom: the sky fell"
    );
    assert_eq!(
        shown.statuses("crash").next().unwrap().text,
        None,
        "what it showed is gone"
    );
    // Opened again, it starts again.
    assert!(handle.start(hello()).unwrap().is_some());
}

#[test]
fn a_program_that_cannot_start_says_why() {
    let manifest = ProcessManifest::parse(
        &json!({"id": "gone", "name": "Gone", "protocol": 1, "run": ["./no-such-program"],
                "contributes": {"panels": [{"id": "gone", "label": "Gone", "line": "Nothing to run"}]}})
        .to_string(),
    )
    .unwrap();
    let mut handle = process::spawn_lazy(&manifest, &fixture("beacon"));
    let why = handle.start(hello()).unwrap_err();
    assert!(
        why.starts_with("could not start ./no-such-program"),
        "{why}"
    );
    assert!(!handle.is_running());
}

/// Whether process group `pgid` has any process left.
fn group_alive(pgid: i32) -> bool {
    // SAFETY: killpg with signal 0 only checks the group exists.
    unsafe { libc::killpg(pgid, 0) == 0 }
}

#[test]
fn a_program_gets_only_the_allowed_environment() {
    let dir = fixture("envcheck");
    let manifest = ProcessManifest::read(&dir).unwrap();
    let mut handle = process::spawn_lazy(&manifest, &dir);
    let env: Vec<(OsString, OsString)> = vec![
        ("PATH".into(), "/usr/bin:/bin".into()),
        ("HOME".into(), "/nowhere".into()),
    ];
    let rx = handle.start_with(hello(), &env).unwrap().unwrap();
    let got = events_until(&rx, |e| matches!(e, Event::Out(Out::Status { .. })));
    let Some(Event::Out(Out::Status { text, .. })) = got.last() else {
        panic!("{got:?}")
    };
    // The shell adds its own (SHLVL, _); nothing of the host's but what it was given, and the sandbox's own: HOME and
    // TMPDIR its temp folder, PWD its folder.
    for name in text.split_whitespace() {
        assert!(
            ["PATH", "HOME", "TMPDIR", "PWD", "SHLVL", "_", "OLDPWD"].contains(&name),
            "{name} reached the program: {text}"
        );
    }
    assert!(text.contains("HOME") && text.contains("TMPDIR"), "{text}");
    // And the default start gives the host's allowed names alone.
    assert!(process::allowed_env()
        .iter()
        .all(|(n, _)| process::ENV_ALLOWED.iter().any(|a| n == a)));
}

#[test]
fn a_stop_kills_the_whole_process_group_after_the_grace() {
    let dir = fixture("linger");
    let manifest = ProcessManifest::read(&dir).unwrap();
    let mut handle = process::spawn_lazy(&manifest, &dir);
    let rx = handle.start(hello()).unwrap().unwrap();
    let pgid = handle.pid().expect("running");
    events_until(&rx, |e| matches!(e, Event::Out(Out::Status { .. })));
    assert!(group_alive(pgid));
    let stopping = handle.begin_stop().expect("it ran");
    assert!(!handle.is_running());
    let started = Instant::now();
    process::finish_stopping(vec![stopping], Duration::from_millis(300));
    assert!(started.elapsed() < Duration::from_secs(2));
    let deadline = Instant::now() + Duration::from_secs(5);
    while group_alive(pgid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!group_alive(pgid), "the program and its child are gone");
    let last = events_until(&rx, |e| matches!(e, Event::Exited { .. }));
    assert!(matches!(
        last.last(),
        Some(Event::Exited { success: false, .. })
    ));
}

#[test]
fn a_line_over_the_cap_is_dropped_and_the_next_message_still_comes() {
    let dir = fixture("bigline");
    let manifest = ProcessManifest::read(&dir).unwrap();
    let mut handle = process::spawn_lazy(&manifest, &dir);
    let rx = handle.start(hello()).unwrap().unwrap();
    let got = events_until(&rx, |e| matches!(e, Event::Out(Out::Status { .. })));
    assert!(
        got.iter()
            .any(|e| matches!(e, Event::Malformed(m) if m.starts_with("a line over"))),
        "{got:?}"
    );
    handle.stop();
    let last = events_until(&rx, |e| matches!(e, Event::Exited { .. }));
    let Some(Event::Exited { stderr_tail, .. }) = last.last() else {
        panic!()
    };
    assert!(
        stderr_tail.len() <= process::MAX_STDERR_LINE + 8,
        "{} bytes; the lines that are not the long one: {:?}",
        stderr_tail.len(),
        stderr_tail
            .lines()
            .filter(|l| !l.starts_with("eee"))
            .collect::<Vec<_>>()
    );
}

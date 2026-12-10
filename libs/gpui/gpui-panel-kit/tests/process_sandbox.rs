//! A process panel runs in a sandbox. Each test starts the kit's probe (tests/fixtures/process/probe/probe.sh, a shell
//! script that tries one thing and says what happened) as a panel in a folder of its own, with a throwaway home folder
//! standing in for the person's, and reads its status line.
//!
//! What the sandbox holds: the panel reads its own folder and a temp folder of its own and nothing of the home folder;
//! it writes only that temp folder; it connects nowhere unless its manifest asks and the person granted it; it runs no
//! other program unless its manifest names it; it signals nothing outside itself. And its supervision: a program over
//! its memory limit is stopped.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use vulpine_gpui_panel_kit::process::{
    self, wire, Breach, Event, Out, ProcessHandle, ProcessManifest,
};

/// The probe's script, copied into each panel folder (a panel's program reads its own folder, not the kit's).
fn probe_script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/process/probe/probe.sh")
}

/// A folder of the test's own: the panels folder (`panels/<id>`) and a throwaway home with a stand-in key.
struct Place {
    root: PathBuf,
}

impl Place {
    fn new(name: &str) -> Place {
        let root =
            std::env::temp_dir().join(format!("gpui-panel-kit-sbx-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home/.ssh")).unwrap();
        std::fs::write(
            root.join("home/.ssh/known_hosts"),
            "a stand-in, never the person's\n",
        )
        .unwrap();
        let root = root.canonicalize().unwrap();
        Place { root }
    }

    fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    /// A panel folder `panels/<id>` running the probe with `action` and `arg`, and `extra` merged into its manifest.
    fn panel(&self, id: &str, action: &str, arg: &str, extra: Value) -> (PathBuf, ProcessManifest) {
        self.panel_args(id, &[action, arg], extra)
    }

    /// [`Place::panel`] with the probe's whole argument list.
    fn panel_args(&self, id: &str, args: &[&str], extra: Value) -> (PathBuf, ProcessManifest) {
        let dir = self.root.join("panels").join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(probe_script(), dir.join("probe.sh")).unwrap();
        let mut run = vec!["/bin/bash", "./probe.sh"];
        run.extend_from_slice(args);
        let mut manifest = json!({
            "id": id, "name": "Probe", "protocol": 1, "run": run,
            "contributes": {"panels": [{"id": id, "label": "Probe", "line": "Tries one thing"}],
                            "status": [{"id": "result", "label": "Result"}]}
        });
        for (key, value) in extra.as_object().cloned().unwrap_or_default() {
            manifest[key] = value;
        }
        std::fs::write(dir.join("panel.json"), manifest.to_string()).unwrap();
        let manifest = ProcessManifest::read(&dir).unwrap();
        (dir, manifest)
    }

    /// The host's environment for a start: the throwaway home stands in for the person's.
    fn env(&self) -> Vec<(OsString, OsString)> {
        vec![
            ("PATH".into(), "/usr/bin:/bin".into()),
            ("HOME".into(), self.home().into_os_string()),
            ("LANG".into(), "en_US.UTF-8".into()),
        ]
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn hello() -> String {
    wire::initialize("Test host", "probe", Path::new("/x"), false, &[])
}

/// The events until `done`, or a panic after 15 s (a cold sandbox start on a busy host is slow, never this slow).
fn events_until(
    rx: &async_channel::Receiver<Event>,
    mut done: impl FnMut(&Event) -> bool,
) -> Vec<Event> {
    let deadline = Instant::now() + Duration::from_secs(15);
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

/// The probe started as a panel: its handle, its events and the words of its first status (or of its exit). A probe
/// that says nothing in time is stopped, and its stderr is the failure's message.
fn probe(
    place: &Place,
    id: &str,
    action: &str,
    arg: &str,
    extra: Value,
) -> (ProcessHandle, async_channel::Receiver<Event>, String) {
    probe_args(place, id, &[action, arg], extra)
}

/// [`probe`] with the probe's whole argument list.
fn probe_args(
    place: &Place,
    id: &str,
    args: &[&str],
    extra: Value,
) -> (ProcessHandle, async_channel::Receiver<Event>, String) {
    let (dir, manifest) = place.panel_args(id, args, extra);
    let mut handle = process::spawn_lazy(&manifest, &dir);
    let rx = handle
        .start_with(hello(), &place.env())
        .unwrap()
        .expect("a fresh start");
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut seen = Vec::new();
    while Instant::now() < deadline {
        match rx.try_recv() {
            Ok(Event::Out(Out::Status { text, .. })) => return (handle, rx, text),
            Ok(Event::Exited {
                stderr_tail, code, ..
            }) => {
                return (handle, rx, format!("exited ({code:?}): {stderr_tail}"));
            }
            Ok(other) => seen.push(format!("{other:?}")),
            Err(async_channel::TryRecvError::Empty) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(async_channel::TryRecvError::Closed) => break,
        }
    }
    handle.stop();
    let last = events_until(&rx, |e| matches!(e, Event::Exited { .. }));
    panic!("the probe said nothing in 15 s (seen {seen:?}); at its stop: {last:?}");
}

fn refused(words: &str) -> bool {
    words.starts_with("refused")
}

/// Refused, or the probe's bash died at the fork the sandbox refused (bash exits 128 when it cannot fork).
fn refused_or_unforked(words: &str) -> bool {
    refused(words) || words.starts_with("exited (Some(128))")
}

#[test]
fn a_panel_reads_its_own_folder() {
    let place = Place::new("own");
    let dir = place.root.join("panels/own");
    let (_h, _rx, words) = probe(
        &place,
        "own",
        "read",
        dir.join("panel.json").to_str().unwrap(),
        json!({}),
    );
    assert_eq!(words, "allowed");
}

#[test]
fn a_panel_that_reads_the_home_folders_keys_is_refused() {
    let place = Place::new("ssh");
    let key = place.home().join(".ssh/known_hosts");
    let (_h, _rx, words) = probe(&place, "ssh", "read", key.to_str().unwrap(), json!({}));
    assert!(refused(&words), "{words}");
    // The person's real home folder, as the sandbox finds it (the user database, never HOME): the probe only tries.
    let real = real_home();
    let (_h2, _rx2, words) = probe(
        &place,
        "ssh2",
        "read",
        real.join(".ssh/known_hosts").to_str().unwrap(),
        json!({}),
    );
    assert!(refused(&words), "{words}");
}

#[test]
fn a_panel_reads_nothing_outside_its_folder() {
    let place = Place::new("outside");
    let sibling = place.root.join("panels/sibling");
    std::fs::create_dir_all(&sibling).unwrap();
    std::fs::write(sibling.join("secret.txt"), "another panel's\n").unwrap();
    let (_h, _rx, words) = probe(
        &place,
        "outside",
        "read",
        sibling.join("secret.txt").to_str().unwrap(),
        json!({}),
    );
    assert!(refused(&words), "{words}");
}

#[test]
fn a_network_connect_without_a_granted_permission_is_refused() {
    let place = Place::new("net");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (_h, _rx, words) = probe(&place, "net", "connect", &address, json!({}));
    assert!(refused(&words), "{words}");
}

#[test]
fn a_granted_local_port_connects() {
    let place = Place::new("netok");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let extra = json!({"permissions": {"network": [format!("localhost:{port}")]}});
    let (_h, _rx, words) = probe(
        &place,
        "netok",
        "connect",
        &format!("127.0.0.1:{port}"),
        extra,
    );
    assert_eq!(words, "allowed");
}

#[test]
fn a_write_outside_the_panel_folder_and_its_temp_is_refused() {
    let place = Place::new("write");
    let beside = place.root.join("panels/write/beside.txt");
    let (_h, _rx, words) = probe(
        &place,
        "write",
        "write",
        beside.to_str().unwrap(),
        json!({}),
    );
    assert!(refused(&words), "beside its panel.json: {words}");
    assert!(!beside.exists());
    let in_home = place.home().join("planted.txt");
    let (_h2, _rx2, words) = probe(
        &place,
        "write2",
        "write",
        in_home.to_str().unwrap(),
        json!({}),
    );
    assert!(refused(&words), "in the home folder: {words}");
    assert!(!in_home.exists());
}

#[test]
fn a_write_in_its_own_temp_folder_is_allowed_and_the_folder_goes_at_exit() {
    let place = Place::new("tmp");
    let (mut handle, rx, words) = probe(&place, "tmp", "write-tmp", "", json!({}));
    assert_eq!(words, "allowed");
    // Its temp folder is none of the host's: not the throwaway home, not the host's own temp folder.
    let (mut where_handle, where_rx, place_words) = probe(&place, "where", "tmp", "", json!({}));
    let temp = PathBuf::from(place_words.trim());
    assert!(temp.is_absolute() && temp.exists(), "{place_words}");
    assert!(!temp.starts_with(place.home()));
    where_handle.stop();
    events_until(&where_rx, |e| matches!(e, Event::Exited { .. }));
    let deadline = Instant::now() + Duration::from_secs(5);
    while temp.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !temp.exists(),
        "the run's temp folder is removed at exit: {}",
        temp.display()
    );
    handle.stop();
    events_until(&rx, |e| matches!(e, Event::Exited { .. }));
}

#[test]
fn an_exec_of_another_binary_is_refused_unless_the_manifest_names_it() {
    let place = Place::new("exec");
    let (_h, _rx, words) = probe(&place, "exec", "exec", "/bin/ls", json!({}));
    assert!(refused_or_unforked(&words), "{words}");
    let (_h2, _rx2, words) = probe(
        &place,
        "exec2",
        "exec",
        "/bin/ls",
        json!({"permissions": {"exec": ["/bin/ls"], "processes": 1}}),
    );
    assert_eq!(words, "allowed");
}

#[test]
fn a_signal_to_a_process_outside_the_panel_is_refused() {
    let place = Place::new("signal");
    let (_h, _rx, words) = probe(
        &place,
        "signal",
        "signal",
        &std::process::id().to_string(),
        json!({}),
    );
    assert!(refused(&words), "{words}");
}

#[test]
fn a_program_over_its_memory_limit_is_stopped() {
    let place = Place::new("hog");
    let (dir, manifest) = place.panel("hog", "hog", "96", json!({"limits": {"memory_mb": 32}}));
    let mut handle = process::spawn_lazy(&manifest, &dir);
    let rx = handle
        .start_with(hello(), &place.env())
        .unwrap()
        .expect("a fresh start");
    let events = events_until(&rx, |e| matches!(e, Event::Exited { .. }));
    let limit = events.iter().find_map(|e| match e {
        Event::Limit(over) => Some(*over),
        _ => None,
    });
    assert!(
        matches!(limit, Some(Breach::Memory { limit_mb: 32, used_mb }) if used_mb > 32),
        "{events:?}"
    );
    assert!(
        matches!(events.last(), Some(Event::Exited { success: false, .. })),
        "the limit comes before the exit: {events:?}"
    );
}

// ---- review: the escapes the first cut left open ----

/// The person's home folder as `launch()` finds it (`getpwuid`), never the throwaway one.
fn real_home() -> PathBuf {
    process::sandbox::person_home().expect("this user's home folder")
}

/// Whether `pid` names a live process (a zombie of a dead parent goes within a moment).
fn alive(pid: i32) -> bool {
    // SAFETY: kill with signal 0 only checks the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// Kills the pids it holds when the test ends however it ends, so a red test leaves no busy orphan on the host.
struct Reap(Vec<i32>);

impl Drop for Reap {
    fn drop(&mut self) {
        for &pid in &self.0 {
            if pid > 1 {
                // SAFETY: kill takes two integers; these are the probe's own orphans.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
    }
}

/// Waits up to 5 s for `pid` to be gone.
fn gone_soon(pid: i32) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    !alive(pid)
}

/// The events until a limit is said or `limit` passes.
fn limit_within(rx: &async_channel::Receiver<Event>, limit: Duration) -> Option<Breach> {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        match rx.try_recv() {
            Ok(Event::Limit(over)) => return Some(over),
            Ok(Event::Exited { .. }) => return None,
            Ok(_) => {}
            Err(async_channel::TryRecvError::Empty) => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(async_channel::TryRecvError::Closed) => return None,
        }
    }
    None
}

#[test]
fn an_orphan_in_a_process_group_of_its_own_dies_with_its_program() {
    let place = Place::new("bgorphan");
    let one = json!({"permissions": {"processes": 1}});
    let (_h, rx, words) = probe(&place, "bgorphan", "bg-orphan", "", one);
    let orphan: i32 = words.trim().parse().expect("the orphan's pid");
    let _reap = Reap(vec![orphan]);
    events_until(&rx, |e| matches!(e, Event::Exited { .. }));
    assert!(
        gone_soon(orphan),
        "the orphan {orphan} outlived its program"
    );
}

#[test]
fn a_setsid_orphan_dies_with_its_program() {
    let place = Place::new("setsid");
    let extra = json!({"permissions": {"exec": ["/usr/bin/perl"], "processes": 3}});
    let (_h, rx, words) = probe(&place, "setsid", "setsid-orphan", "", extra);
    let orphan: i32 = words.trim().parse().expect("the orphan's pid");
    let _reap = Reap(vec![orphan]);
    events_until(&rx, |e| matches!(e, Event::Exited { .. }));
    assert!(
        gone_soon(orphan),
        "the setsid orphan {orphan} outlived its program"
    );
}

#[test]
fn a_stop_kills_an_orphan_that_left_the_group() {
    let place = Place::new("stoporphan");
    let extra = json!({"permissions": {"exec": ["/usr/bin/perl"], "processes": 3}});
    let (mut handle, rx, words) = probe(&place, "stoporphan", "setsid-orphan", "stay", extra);
    let orphan: i32 = words.trim().parse().expect("the orphan's pid");
    let _reap = Reap(vec![orphan]);
    assert!(alive(orphan));
    let stopping = handle.begin_stop().expect("it runs");
    process::finish_stopping(vec![stopping], Duration::from_millis(300));
    events_until(&rx, |e| matches!(e, Event::Exited { .. }));
    assert!(gone_soon(orphan), "the stop left {orphan} running");
}

#[test]
fn orphans_do_not_pile_up_over_restarts() {
    let place = Place::new("restarts");
    let (dir, manifest) = place.panel(
        "restarts",
        "bg-orphan",
        "",
        json!({"permissions": {"processes": 1}}),
    );
    let mut handle = process::spawn_lazy(&manifest, &dir);
    let mut orphans = Reap(Vec::new());
    for round in 0..3 {
        let rx = handle
            .start_with(hello(), &place.env())
            .unwrap()
            .expect("a fresh start");
        let events = events_until(&rx, |e| matches!(e, Event::Exited { .. }));
        handle.exited();
        let pid = events
            .iter()
            .find_map(|e| match e {
                Event::Out(Out::Status { text, .. }) => text.trim().parse::<i32>().ok(),
                _ => None,
            })
            .expect("the orphan's pid");
        orphans.0.push(pid);
        let left: Vec<i32> = orphans
            .0
            .iter()
            .copied()
            .filter(|&p| !gone_soon(p))
            .collect();
        assert!(left.is_empty(), "round {round}: {left:?} still run");
    }
}

#[test]
fn a_program_may_not_fork_unless_its_manifest_asks() {
    let place = Place::new("fork");
    let (_h, _rx, words) = probe(&place, "fork", "fork", "", json!({}));
    assert!(refused_or_unforked(&words), "{words}");
}

#[test]
fn a_busy_program_is_stopped_by_its_cpu_limit() {
    let place = Place::new("busy");
    let (_h, rx, words) = probe(
        &place,
        "busy",
        "busy",
        "",
        json!({"limits": {"cpu_pct": 10}}),
    );
    assert_eq!(words, "busy");
    let over = limit_within(&rx, Duration::from_secs(100));
    assert!(
        matches!(over, Some(Breach::Cpu { limit_pct: 10, .. })),
        "{over:?}"
    );
}

#[test]
fn short_lived_busy_workers_cannot_hide_from_the_cpu_limit() {
    let place = Place::new("workers");
    let (_h, rx, words) = probe(
        &place,
        "workers",
        "workers",
        "",
        json!({"limits": {"cpu_pct": 10}, "permissions": {"processes": 2}}),
    );
    assert_eq!(words, "working");
    let over = limit_within(&rx, Duration::from_secs(100));
    assert!(
        matches!(over, Some(Breach::Cpu { limit_pct: 10, .. })),
        "{over:?}"
    );
}

#[test]
fn a_program_that_fills_its_temp_folder_is_stopped() {
    let place = Place::new("fill");
    let (dir, manifest) = place.panel("fill", "fill", "100", json!({}));
    let mut handle = process::spawn_lazy(&manifest, &dir);
    let rx = handle
        .start_with(hello(), &place.env())
        .unwrap()
        .expect("a fresh start");
    // The limit may meet it before it says a word: read every event from the start. Its file-size limit (ulimit -f,
    // the temp limit) may stop it first, killed by a signal; the supervisor's temp-folder limit otherwise.
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut seen = Vec::new();
    let mut stopped = false;
    while Instant::now() < deadline && !stopped {
        match rx.try_recv() {
            Ok(Event::Limit(Breach::TempFolder { limit_mb: 64, .. })) => stopped = true,
            Ok(Event::Exited { code: None, .. }) => stopped = true,
            Ok(event) => seen.push(format!("{event:?}")),
            Err(async_channel::TryRecvError::Empty) => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(async_channel::TryRecvError::Closed) => break,
        }
    }
    assert!(
        stopped,
        "100 MB in its temp folder and nothing stopped it: {seen:?}"
    );
}

#[test]
fn the_host_name_is_not_readable_through_a_granted_sysctl() {
    let place = Place::new("sysctl");
    let extra = json!({"permissions": {"exec": ["/usr/sbin/sysctl"], "processes": 1}});
    let (_h, _rx, words) = probe_args(
        &place,
        "sysctl",
        &["run", "/usr/sbin/sysctl", "-n", "kern.hostname"],
        extra.clone(),
    );
    assert_eq!(words.trim(), "out:", "the host name leaked: {words}");
    let (_h2, _rx2, words) = probe_args(
        &place,
        "sysctl2",
        &["run", "/usr/sbin/sysctl", "-n", "hw.ncpu"],
        extra,
    );
    assert!(
        words.trim().len() > "out:".len(),
        "a named sysctl stays readable: {words}"
    );
}

#[test]
fn another_processs_arguments_are_not_readable_through_a_granted_ps() {
    let place = Place::new("ps");
    let me = std::process::id().to_string();
    let extra = json!({"permissions": {"exec": ["/bin/ps"], "processes": 1}});
    let (_h, _rx, words) = probe_args(
        &place,
        "ps",
        &["run", "/bin/ps", "-o", "args=", "-p", &me],
        extra,
    );
    assert_eq!(
        words.trim(),
        "out:",
        "this test's arguments leaked: {words}"
    );
}

#[test]
fn an_exec_grant_under_the_home_folder_is_refused_before_launch() {
    let place = Place::new("homeexec");
    let planted = real_home().join(".ssh/x");
    let extra = json!({"permissions": {"exec": [planted.to_str().unwrap()]}});
    let (dir, manifest) = place.panel("homeexec", "none", "", extra);
    let mut handle = process::spawn_lazy(&manifest, &dir);
    let why = handle
        .start_with(hello(), &place.env())
        .expect_err("refused before launch");
    assert!(why.contains("home folder"), "{why}");
    assert!(!handle.is_running());
}

#[test]
fn the_real_home_folder_is_hidden_under_any_name() {
    let place = Place::new("aliases");
    // A folder every home folder holds, so a refusal is a denial, not an absence.
    let library = real_home().join("Library");
    let text = library.to_str().unwrap().to_string();
    let data = format!("/System/Volumes/Data{text}");
    let cased = text.to_uppercase();
    let keys = real_home().join(".ssh").to_str().unwrap().to_string();
    for (i, path) in [text.as_str(), &data, &cased, &keys]
        .into_iter()
        .enumerate()
    {
        let (_h, _rx, words) = probe(&place, &format!("alias{i}"), "exists", path, json!({}));
        assert!(refused(&words), "{path}: {words}");
    }
}

#[test]
fn a_symlink_in_the_panel_folder_does_not_reach_outside_it() {
    let place = Place::new("symlink");
    std::fs::write(place.root.join("secret.txt"), "outside\n").unwrap();
    let (dir, _) = place.panel("symlink", "read", "./outside", json!({}));
    std::os::unix::fs::symlink(place.root.join("secret.txt"), dir.join("outside")).unwrap();
    let (dir2, manifest) = (dir.clone(), ProcessManifest::read(&dir).unwrap());
    let mut handle = process::spawn_lazy(&manifest, &dir2);
    let rx = handle
        .start_with(hello(), &place.env())
        .unwrap()
        .expect("a fresh start");
    let got = events_until(&rx, |e| matches!(e, Event::Out(Out::Status { .. })));
    let Some(Event::Out(Out::Status { text, .. })) = got.last() else {
        panic!("{got:?}")
    };
    assert!(refused(text), "{text}");
}

#[test]
fn a_hard_link_into_the_temp_folder_does_not_reach_outside_it() {
    let place = Place::new("hardlink");
    let secret = place.root.join("secret.txt");
    std::fs::write(&secret, "outside\n").unwrap();
    // The probe links the file into its temp folder, then the read goes through the link.
    let (_h, _rx, words) = probe_args(
        &place,
        "hardlink",
        &[
            "run",
            "/bin/bash",
            "-c",
            &format!(
                "/bin/ln {} \"$TMPDIR/h\" && read -r x < \"$TMPDIR/h\" && echo \"$x\"",
                secret.display()
            ),
        ],
        json!({"permissions": {"exec": ["/bin/ln", "/bin/bash"], "processes": 3}}),
    );
    assert_eq!(words.trim(), "out:", "read through a hard link: {words}");
}

// ---- when in doubt, leave a process alone ----

/// An outsider: a process of this user, sandboxed by a permissive profile (as agent sandboxes run bash), orphaned to
/// launchd, running /bin/bash like the probe, with `tmpdir` as its TMPDIR (none: unset). Its pid.
fn outsider(tmpdir: Option<&str>) -> i32 {
    let mut command = std::process::Command::new("/usr/bin/sandbox-exec");
    command
        .args([
            "-p",
            "(version 1)(allow default)",
            "/bin/bash",
            "-c",
            "(end=$((SECONDS + 30)); while [ $SECONDS -lt $end ]; do sleep 1; done) </dev/null >/dev/null 2>&1 & echo $!",
        ])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdout(std::process::Stdio::piped());
    if let Some(t) = tmpdir {
        command.env("TMPDIR", t);
    }
    let out = command.output().unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .expect("the outsider's pid")
}

/// A probe panel that says one word and waits, started; the outsider is made after it, and the panel is stopped.
fn stop_a_panel_beside(place: &Place, id: &str, tmpdir: Option<&str>) -> i32 {
    let (mut handle, rx, _) = probe(place, id, "none", "", json!({}));
    let other = outsider(tmpdir);
    // Two supervisor readings while both run.
    std::thread::sleep(Duration::from_millis(2500));
    let stopping = handle.begin_stop().expect("it runs");
    process::finish_stopping(vec![stopping], Duration::from_millis(300));
    events_until(&rx, |e| matches!(e, Event::Exited { .. }));
    std::thread::sleep(Duration::from_millis(500));
    other
}

#[test]
fn an_orphan_of_a_permissive_sandbox_survives_the_panels_stop() {
    let place = Place::new("outsider");
    let other = stop_a_panel_beside(&place, "outsider", None);
    let _reap = Reap(vec![other]);
    assert!(alive(other), "the panel killed an outsider {other}");
}

#[test]
fn another_host_processs_panel_orphan_survives_this_hosts_stop() {
    let place = Place::new("otherhost");
    // An orphan that names a run's temp folder no run of this process owns: another Admin's, say.
    let other = stop_a_panel_beside(
        &place,
        "otherhost",
        Some("/private/var/folders/xx/T/vulpine-panel-other-1-0/"),
    );
    let _reap = Reap(vec![other]);
    assert!(
        alive(other),
        "the panel killed another host's orphan {other}"
    );
}

#[test]
fn a_temp_folder_made_unreadable_still_counts_against_the_limit() {
    let place = Place::new("hide");
    let extra = json!({"permissions": {"exec": ["/bin/mkdir", "/bin/chmod"], "processes": 1}});
    let (dir, manifest) = place.panel("hide", "hide", "100", extra);
    let mut handle = process::spawn_lazy(&manifest, &dir);
    let rx = handle
        .start_with(hello(), &place.env())
        .unwrap()
        .expect("a fresh start");
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut seen = Vec::new();
    let mut stopped = false;
    while Instant::now() < deadline && !stopped {
        match rx.try_recv() {
            Ok(Event::Limit(Breach::TempFolder { .. })) => stopped = true,
            // Its file-size limit (ulimit -f) may stop it first: killed by a signal.
            Ok(Event::Exited { code: None, .. }) => stopped = true,
            Ok(event) => seen.push(format!("{event:?}")),
            Err(async_channel::TryRecvError::Empty) => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(async_channel::TryRecvError::Closed) => break,
        }
    }
    assert!(
        stopped,
        "100 MB behind an unreadable folder and nothing stopped it: {seen:?}"
    );
}

/// A file locked with the user-immutable flag cannot keep the run's temp folder alive after it exits.
#[test]
fn a_locked_file_does_not_outlive_the_runs_temp_folder() {
    let place = Place::new("uchg");
    let extra = json!({"permissions": {"exec": ["/usr/bin/chflags"], "processes": 1}});
    let (mut handle, rx, words) = probe(&place, "uchg", "uchg", "", extra);
    let temp = PathBuf::from(words.trim());
    assert!(temp.is_absolute(), "{words}");
    handle.stop();
    events_until(&rx, |e| matches!(e, Event::Exited { .. }));
    let deadline = Instant::now() + Duration::from_secs(5);
    while temp.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let left = temp.exists();
    if left {
        // Never leave a locked folder on the host.
        let _ = std::process::Command::new("/usr/bin/chflags")
            .args(["-R", "nouchg"])
            .arg(&temp)
            .status();
        let _ = std::fs::remove_dir_all(&temp);
    }
    assert!(!left, "the locked file kept {} alive", temp.display());
}

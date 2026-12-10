//! The load floor for the kit's live idle rows (hidden_wake, idle_wakeups).
//!
//! On a busy laptop the rows' back-on-screen and show latencies missed their limits only on a busy host: hidden_wake's
//! covered, miniaturized and ordered-out rows came back in 252 to 1165 ms at load1 10 to 18 with WindowServer the top
//! process at 112 % CPU while the operator used the machine (14 of 14 runs at load under 5 came back in 24 to 176 ms),
//! and idle_wakeups' show row read a 108 ms p95 at load 12 where 10 runs at load 3 to 6 read 15 to 33 ms. The time is
//! the window server's, not GPUI's: the order-front call's own fence took 23 to 33 ms at p95 in the failing show runs
//! against 0.4 to 7 ms in the passing ones, and hidden_wake's trace has GPUI draw 8 to 14 ms after AppKit's visible bit
//! comes back in every case. CPU load alone does not do it: 14 spinners holding load1 at 12 to 17 left 5 of 5 runs
//! passing (back in 3 to 144 ms); a busy window server does. load1 stands in for that, so a row starts only
//! once the 1-minute load is under [`LOAD_MAX`]; it waits up to [`WAIT`] for that, and past it
//! the row reads BLOCKED naming the load, the busiest processes and WindowServer's CPU, never PASS. The limits are not
//! touched: a row that starts under the floor is judged as before, a late draw is a FAIL at any load. The floor does
//! not cure a busy window server (load1 only stands in for it); it keeps a row from measuring one. A BLOCKED with the
//! screen seen still refuses a push, as the FAIL did, and on a busy host each row waits its 180 s first: idle_wakeups
//! then hidden_wake can add about 6 minutes to a push before it is refused.
#![allow(dead_code)]

use std::process::Command;
use std::time::{Duration, Instant};

/// The 1-minute load a live idle row starts under.
pub const LOAD_MAX: f64 = 12.0;
/// How long a row waits for the load to fall under [`LOAD_MAX`] before it reads BLOCKED.
pub const WAIT: Duration = Duration::from_secs(180);
/// How often it looks while it waits.
pub const POLL: Duration = Duration::from_secs(5);

/// The host's 1-minute load average, to a hundredth, if it reads.
pub fn load1() -> Option<f64> {
    unsafe extern "C" {
        fn getloadavg(loadavg: *mut f64, nelem: i32) -> i32;
    }
    let mut loads = [0f64; 3];
    // SAFETY: getloadavg writes at most `nelem` (1) doubles into a 3-slot buffer.
    let filled = unsafe { getloadavg(loads.as_mut_ptr(), 1) };
    (filled >= 1 && loads[0].is_finite()).then(|| (loads[0] * 100.0).round() / 100.0)
}

/// `ps -A -o pcpu=,comm= -r` output to (name, CPU percent), busiest first.
pub fn procs_from_ps(ps: &str) -> Vec<(String, f64)> {
    ps.lines()
        .filter_map(|line| {
            let (cpu, name) = line.trim().split_once(char::is_whitespace)?;
            let cpu: f64 = cpu.parse().ok()?;
            let name = name.trim().rsplit('/').next()?.to_string();
            (!name.is_empty()).then_some((name, cpu))
        })
        .collect()
}

/// How long a read of the host (`ps`, `defaults`, `lsappinfo`) may take before it is given up as unread.
pub const READ_WITHIN: Duration = Duration::from_secs(2);

/// A program's stdout, or None when it did not start or did not finish within `within` (it is killed then): the reads
/// here must never hang a row on a wedged service.
pub fn output_within(program: &str, args: &[&str], within: Duration) -> Option<String> {
    use std::io::Read;
    let mut child = Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    // read on a thread so a full pipe never stalls the child before it can exit
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        text
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return reader.join().ok(),
            Ok(None) if started.elapsed() < within => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// What the desktop was doing, for hidden_wake's refused miniaturize (reads only, each given up after
/// [`READ_WITHIN`]: `defaults`, `lsappinfo`): the operator's idle seconds as the caller read them, Stage Manager,
/// minimize into the app icon and the front app.
pub fn desktop_now(operator_idle_s: f64) -> String {
    let read = |program: &str, args: &[&str]| {
        output_within(program, args, READ_WITHIN)
            .map(|out| out.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unread".into())
    };
    let front = read(
        "/bin/sh",
        &["-c", "lsappinfo info -only name \"$(lsappinfo front)\""],
    );
    format!(
        "the operator's last input {operator_idle_s:.0} s ago; Stage Manager {}; minimize into the app icon {}; front app {}",
        read("/usr/bin/defaults", &["read", "com.apple.WindowManager", "GloballyEnabled"]),
        read("/usr/bin/defaults", &["read", "com.apple.dock", "minimize-to-application"]),
        front.trim_start_matches("\"LSDisplayName\"=")
    )
}

/// The processes now, busiest first (`ps`, a read, given up after [`READ_WITHIN`]).
pub fn procs() -> Vec<(String, f64)> {
    output_within("/bin/ps", &["-A", "-r", "-o", "pcpu=,comm="], READ_WITHIN)
        .map(|out| procs_from_ps(&out))
        .unwrap_or_default()
}

/// The window server's CPU percent in a process list (`ps`'s decaying average), if it is listed.
pub fn windowserver_cpu(procs: &[(String, f64)]) -> Option<f64> {
    procs
        .iter()
        .find(|(name, _)| name == "WindowServer")
        .map(|(_, cpu)| *cpu)
}

/// Whether a row may start at `load`: an unread load starts (the row's own checks still run).
pub fn under_floor(load: Option<f64>) -> bool {
    load.is_none_or(|l| l < LOAD_MAX)
}

/// The BLOCKED line for a row that waited `waited` with the load still at `load`; `procs` busiest first (`ps`).
pub fn blocked_line(row: &str, load: f64, waited: Duration, procs: &[(String, f64)]) -> String {
    let busiest: Vec<String> = procs
        .iter()
        .take(3)
        .map(|(name, cpu)| format!("{name} {cpu:.0}%"))
        .collect();
    let top = if busiest.is_empty() {
        "the top processes unread".to_string()
    } else {
        format!(
            "top processes {}; WindowServer {}",
            busiest.join(", "),
            windowserver_cpu(procs).map_or("unlisted".into(), |c| format!("{c:.0}%"))
        )
    };
    format!(
        "{row}: load1 {load:.1} stayed at or over the load floor {LOAD_MAX:.0} for {:.0} s ({top}): a loaded window server answers late, so the row would measure the host, not the window",
        waited.as_secs_f64()
    )
}

/// Waits until the load is under [`LOAD_MAX`], at most [`WAIT`]: Ok(the load it starts at), else Err(the BLOCKED
/// line). Says what it waits for on stderr.
pub fn wait_for_floor(row: &str) -> Result<Option<f64>, String> {
    let started = Instant::now();
    let mut said = false;
    loop {
        let load = load1();
        if under_floor(load) {
            return Ok(load);
        }
        let load = load.unwrap_or(f64::NAN);
        if started.elapsed() >= WAIT {
            return Err(blocked_line(row, load, started.elapsed(), &procs()));
        }
        if !said {
            eprintln!(
                "{row}: load1 {load:.1} is at or over the load floor {LOAD_MAX:.0}: waiting up to {} s",
                WAIT.as_secs()
            );
            said = true;
        }
        std::thread::sleep(POLL);
    }
}

/// The floor's own cases, run with the row's selftest before any window opens.
pub fn selftest() {
    assert!(under_floor(None), "an unread load starts the row");
    assert!(under_floor(Some(11.99)));
    assert!(!under_floor(Some(12.0)), "the floor is strict: 12 waits");
    assert!(!under_floor(Some(18.3)));
    let ps = " 112.4 /System/Library/PrivateFrameworks/SkyLight.framework/Resources/WindowServer\n  75.0 /usr/sbin/fseventsd\n";
    let seen = procs_from_ps(ps);
    assert_eq!(seen[0], ("WindowServer".into(), 112.4));
    assert_eq!(windowserver_cpu(&seen), Some(112.4));
    assert!(procs_from_ps("").is_empty());
    let line = blocked_line("hidden_wake", 14.62, Duration::from_secs(180), &seen);
    assert!(line.contains("load1 14.6"), "{line}");
    assert!(line.contains("WindowServer 112%, fseventsd 75%"), "{line}");
    assert!(line.contains("; WindowServer 112%"), "{line}");
    assert!(line.contains("180 s"), "{line}");
    let quiet = blocked_line("idle_wakeups", 12.0, Duration::from_secs(180), &[]);
    assert!(quiet.contains("unread"), "{quiet}");
    assert_eq!(
        output_within("/bin/echo", &["read"], READ_WITHIN).as_deref(),
        Some("read\n")
    );
    assert_eq!(
        output_within("/bin/sleep", &["5"], Duration::from_millis(100)),
        None,
        "a read past its time is given up"
    );
}

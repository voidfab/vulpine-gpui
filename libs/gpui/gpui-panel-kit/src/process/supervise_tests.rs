//! The supervisor's arithmetic on a made-up clock and made-up processes, and real readings of this test's own process.

use super::*;

const LIMITS: Limits = Limits {
    memory_mb: 100,
    cpu_pct: 20,
    temp_mb: 8,
};

fn usage(cpu_ns: u64, footprint_bytes: u64) -> Usage {
    Usage {
        cpu_ns,
        footprint_bytes,
        processes: 1,
    }
}

#[test]
fn memory_over_the_limit_is_a_breach_at_once() {
    let mut meter = UsageMeter::new(LIMITS, 0);
    let now = Instant::now();
    assert_eq!(
        meter.feed(now, usage(0, 100 << 20)),
        None,
        "at the limit is fine"
    );
    assert_eq!(
        meter.feed(now, usage(0, 101 << 20)),
        Some(Breach::Memory {
            used_mb: 101,
            limit_mb: 100
        })
    );
}

#[test]
fn more_processes_than_asked_is_a_breach() {
    let mut meter = UsageMeter::new(LIMITS, 2);
    let now = Instant::now();
    let mut u = usage(0, 0);
    u.processes = 3;
    assert_eq!(
        meter.feed(now, u),
        None,
        "the program and the 2 it asked for"
    );
    u.processes = 4;
    assert_eq!(
        meter.feed(now, u),
        Some(Breach::Processes {
            running: 3,
            limit: 2
        })
    );
}

#[test]
fn cpu_is_a_breach_only_when_a_minutes_average_is_over() {
    let mut meter = UsageMeter::new(LIMITS, 0);
    let start = Instant::now();
    let second = 1_000_000_000u64;
    let mut cpu = 0u64;
    assert_eq!(meter.feed(start, Usage::default()), None);
    // Five busy samples (50% of a core) are not yet a minute.
    for i in 1..=5u32 {
        cpu += 5 * second;
        assert_eq!(
            meter.feed(start + CPU_EVERY * i, usage(cpu, 0)),
            None,
            "sample {i}"
        );
    }
    // A reading between samples changes nothing.
    assert_eq!(
        meter.feed(
            start + CPU_EVERY * 5 + Duration::from_secs(1),
            usage(cpu, 0)
        ),
        None
    );
    cpu += 5 * second;
    assert_eq!(
        meter.feed(start + CPU_EVERY * 6, usage(cpu, 0)),
        Some(Breach::Cpu {
            used_pct: 50,
            limit_pct: 20
        })
    );
}

#[test]
fn a_short_burst_inside_a_quiet_minute_is_no_breach() {
    let mut meter = UsageMeter::new(LIMITS, 0);
    let start = Instant::now();
    let second = 1_000_000_000u64;
    let mut cpu = 0u64;
    meter.feed(start, Usage::default());
    for i in 1..=12u32 {
        // One sample at 90%, the rest at 1%: the average stays under 20%.
        cpu += if i == 7 { 9 * second } else { second / 10 };
        assert_eq!(
            meter.feed(start + CPU_EVERY * i, usage(cpu, 0)),
            None,
            "sample {i}"
        );
    }
}

fn sample(pid: i32, ppid: i32, own_ns: u64, child_ns: u64) -> Sample {
    Sample {
        pid,
        zombie: false,
        start: u64::try_from(pid).unwrap() * 1000,
        ppid,
        own_ns,
        child_ns,
        footprint_bytes: 0,
    }
}

/// A worker's time stays counted after it exits, once, whether its parent reaped it or it was seen alive.
#[test]
fn a_workers_time_outlives_the_worker_and_counts_once() {
    let s = 1_000_000_000u64;
    let mut ledger = CpuLedger::default();
    // The program (10) and its first worker (11), 3 s in.
    assert_eq!(
        ledger.update(&[sample(10, 1, 0, 0), sample(11, 10, 3 * s, 0)]),
        3 * s
    );
    // The worker ended at 4 s and the program reaped it; a second worker (12) is 2 s in.
    assert_eq!(
        ledger.update(&[sample(10, 1, 0, 4 * s), sample(12, 10, 2 * s, 0)]),
        6 * s
    );
    // The second worker ended at 3 s and was reaped.
    assert_eq!(ledger.update(&[sample(10, 1, 0, 7 * s)]), 7 * s);
    // A worker the readings never saw alive (5 s between two of them) still counts, through the reaped time.
    assert_eq!(ledger.update(&[sample(10, 1, 0, 12 * s)]), 12 * s);
    // An orphan (13) whose parent is gone keeps its own time when it ends; nothing drops the total.
    assert_eq!(
        ledger.update(&[sample(10, 1, 0, 12 * s), sample(13, 1, 5 * s, 0)]),
        17 * s
    );
    assert_eq!(ledger.update(&[sample(10, 1, 0, 12 * s)]), 17 * s);
    // A reused pid with a new start is a new process.
    let mut reused = sample(11, 10, s, 0);
    reused.start = 99;
    assert_eq!(ledger.update(&[sample(10, 1, 0, 12 * s), reused]), 18 * s);
}

#[test]
fn restarts_rest_longer_each_time_and_stop_at_the_cap() {
    let mut restarts = Restarts::default();
    let rests: Vec<Duration> = std::iter::from_fn(|| restarts.next_rest()).collect();
    assert_eq!(rests, [FIRST_REST, FIRST_REST * 2, FIRST_REST * 4]);
    assert_eq!(rests.len() as u32, MAX_RESTARTS);
    assert_eq!(restarts.next_rest(), None);
    restarts.reset();
    assert_eq!(restarts.next_rest(), Some(FIRST_REST));
}

/// The restart decision reads how the program ended, never what it wrote.
#[test]
fn a_restart_follows_a_crash_or_a_limit_and_nothing_the_program_says() {
    assert!(restarts_after(false, false));
    assert!(restarts_after(true, true));
    assert!(!restarts_after(true, false), "a clean exit stays stopped");
}

#[test]
fn the_window_wakes_at_most_four_times_a_second() {
    let mut gate = WakeGate::default();
    let start = Instant::now();
    assert_eq!(
        gate.wait(start),
        Duration::ZERO,
        "the first message is applied at once"
    );
    // A program that floods: each wake waits out the rest of its quarter second.
    let mut now = start;
    let mut wakes = 0;
    while now < start + Duration::from_secs(1) {
        now += gate.wait(now);
        if now >= start + Duration::from_secs(1) {
            break;
        }
        gate.woke(now);
        wakes += 1;
        now += Duration::from_millis(1);
    }
    assert_eq!(wakes, MAX_WAKES_PER_SECOND);
}

#[test]
fn a_breach_says_what_it_used_against_its_limit() {
    assert_eq!(
        Breach::Memory {
            used_mb: 300,
            limit_mb: 256
        }
        .words("Night sky"),
        "Night sky was stopped: it used 300 MB of memory, over its 256 MB."
    );
    assert_eq!(
        Breach::Cpu {
            used_pct: 80,
            limit_pct: 25
        }
        .words("Night sky"),
        "Night sky was stopped: it used 80% of a core for a minute, over its 25%."
    );
    assert_eq!(
        Breach::TempFolder {
            used_mb: 70,
            limit_mb: 64
        }
        .words("Night sky"),
        "Night sky was stopped: its temp folder held 70 MB, over its 64 MB."
    );
}

#[test]
fn a_folders_size_is_counted_on_disk_and_stops_past_the_cap() {
    let root = std::env::temp_dir().join(format!("gpui-panel-kit-size-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("a/b")).unwrap();
    std::fs::write(root.join("a/b/one"), vec![1u8; 300_000]).unwrap();
    std::fs::write(root.join("two"), vec![2u8; 300_000]).unwrap();
    let all = folder_bytes(&root, u64::MAX);
    assert!(all >= 600_000, "{all}");
    assert!(
        folder_bytes(&root, 100_000) > 100_000,
        "past the cap it is over"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(target_os = "macos")]
#[test]
fn a_program_and_the_children_it_started_are_members_with_their_footprint() {
    let me = std::process::id() as i32;
    let mut child = std::process::Command::new("/bin/sleep")
        .arg("5")
        .spawn()
        .unwrap();
    let kid = child.id() as i32;
    let members = Mutex::new(Members::new(me, Arc::default(), Arc::default(), None));
    let found = census(&members);
    let _ = child.kill();
    let _ = child.wait();
    let mine = found
        .iter()
        .find(|s| s.pid == me)
        .expect("the program itself");
    assert!(mine.footprint_bytes > 1 << 20, "{mine:?}");
    assert!(mine.own_ns > 0, "{mine:?}");
    assert!(
        found.iter().any(|s| s.pid == kid && s.ppid == me),
        "its child: {found:?}"
    );
    let none = Mutex::new(Members::new(i32::MAX, Arc::default(), Arc::default(), None));
    assert!(
        census(&none).is_empty(),
        "no process is a member of a program that is none"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn the_process_limit_is_this_users_count_and_the_ask() {
    let none = process_limit(0).unwrap();
    let four = process_limit(4).unwrap();
    assert!(none > 1);
    assert!(four >= none, "{four} {none}");
}

/// A parent that never reaps its finished workers (zombies, then gone) still pays for them.
#[test]
fn workers_a_parent_never_reaps_still_count() {
    let s = 1_000_000_000u64;
    let mut ledger = CpuLedger::default();
    ledger.update(&[sample(10, 1, 0, 0), sample(11, 10, 3 * s, 0)]);
    // 11 ended; the parent has reaped nothing (its reaped time stays 0); 12 runs.
    ledger.update(&[sample(10, 1, 0, 0), sample(12, 10, 3 * s, 0)]);
    let total = ledger.update(&[sample(10, 1, 0, 0), sample(13, 10, 3 * s, 0)]);
    assert_eq!(total, 9 * s, "three workers of 3 s each");
}

/// The per-user process limit leaves the user's other programs real room.
#[cfg(target_os = "macos")]
#[test]
fn the_process_limit_leaves_this_user_room() {
    let mine = user_processes().unwrap();
    let limit = process_limit(0).unwrap();
    let mut hard = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: hard is a valid rlimit for getrlimit to fill.
    unsafe { libc::getrlimit(libc::RLIMIT_NPROC, &raw mut hard) };
    let room = (mine / 4).max(256);
    assert!(
        limit >= (mine + 1 + room).min(hard.rlim_max),
        "{limit} for {mine} processes"
    );
}

/// A dead worker brings what it reaped with it (a double fork hides nothing), and a parent's largest
/// reaped time is kept.
#[test]
fn a_dead_workers_own_children_count_too() {
    let s = 1_000_000_000u64;
    let mut ledger = CpuLedger::default();
    // 11 ran 2 s itself and reaped 3 s of its own children; then it ended, unreaped by 10.
    ledger.update(&[sample(10, 1, 0, 0), sample(11, 10, 2 * s, 3 * s)]);
    let total = ledger.update(&[sample(10, 1, 0, 0)]);
    assert_eq!(total, 5 * s, "the worker's 2 s and its children's 3 s");
}

/// A file deleted while the folder is measured is no size; a folder that is gone holds nothing.
#[test]
fn a_folder_that_is_gone_holds_nothing() {
    let gone = std::env::temp_dir().join(format!("gpui-panel-kit-gone-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&gone);
    assert_eq!(folder_bytes(&gone, 1 << 20), 0);
}

/// Responsibility proves only an orphan (adopted by launchd) that is sandboxed and started after the
/// program; an unsandboxed daemon a stale responsibility pid points at is left alone.
#[cfg(target_os = "macos")]
#[test]
fn a_stale_responsibility_never_makes_a_daemon_a_member() {
    // The program: a sleep this test started.
    let mut program = std::process::Command::new("/bin/sleep")
        .arg("10")
        .spawn()
        .unwrap();
    let leader = program.id() as i32;
    std::thread::sleep(Duration::from_millis(50));
    let mut members = Members::new(leader, Arc::default(), Arc::default(), None);
    // A daemon: adopted by launchd, not sandboxed, started after the program.
    let out = std::process::Command::new("/bin/sh")
        .args([
            "-c",
            "(/bin/sleep 10 </dev/null >/dev/null 2>&1 &) ; sleep 0.2; pgrep -n -f 'sleep 10'",
        ])
        .output()
        .unwrap();
    let daemon: i32 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
    let lookup = move |pid: i32| if pid == daemon { leader } else { -1 };
    let found: Vec<i32> = members
        .scan_with(Some(&lookup))
        .into_iter()
        .map(|(pid, ..)| pid)
        .collect();
    // SAFETY: kill takes two integers; both are this test's own sleeps.
    unsafe { libc::kill(daemon, libc::SIGKILL) };
    let _ = program.kill();
    let _ = program.wait();
    assert!(found.contains(&leader), "{found:?}");
    assert!(
        !found.contains(&daemon),
        "a stale responsibility made {daemon} a member: {found:?}"
    );
}

/// A zombie's CPU time is read (its parent has not reaped it, so nobody else counts it).
#[cfg(target_os = "macos")]
#[test]
fn a_zombie_is_read_for_its_cpu() {
    let me = std::process::id() as i32;
    let mut child = std::process::Command::new("/usr/bin/true").spawn().unwrap();
    let kid = child.id() as i32;
    // Let it exit without reaping it.
    std::thread::sleep(Duration::from_millis(300));
    let members = Mutex::new(Members::new(me, Arc::default(), Arc::default(), None));
    let found = census(&members);
    let _ = child.wait();
    assert!(
        found.iter().any(|s| s.pid == kid),
        "the zombie {kid}: {found:?}"
    );
}

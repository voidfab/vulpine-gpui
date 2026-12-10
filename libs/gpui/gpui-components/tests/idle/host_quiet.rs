//! The quiet-host rule of the perf-pins row, for the idle row's stream gap.
//!
//! Sweep 15 failed the stream row on one 70 ms frame gap (its load-stretched limit 59 ms) while the same sweep's
//! perf-pins row read INVALID: host not quiet. One long gap between two frames is the load-sensitive half of the row:
//! the window server and the child share the cores with whatever else runs. So a gap over its limit on a host that is
//! not quiet by perf-pins' own rule is INVALID (it proves nothing either way), never a FAIL and never a PASS; the
//! limits are not loosened, and the fps floor stays a FAIL at any load (a parked link drops whole seconds).
//!
//! The rule, mirrored (a Python twin of this rule is held to the same numbers): an observation is quiet
//! when the 1-minute load per core is under [`LOAD_PER_CORE_MAX`] (perf_gate's `--max-load-per-core` default, the
//! trace host's bar) and no build tool ([`BUILD_PROCESSES`]) runs at [`BUILD_CPU_MIN`] % CPU or more (`ps`).
//! perf-pins waits for five quiet one-second observations before it measures; the idle row observes once a second
//! over its whole measured window instead, and the window is quiet only when every observation was.

use std::process::Command;
use std::time::{Duration, Instant};

/// `host_quiet.TRACE_HOST_LOAD_PER_CORE_MAX`, perf_gate's bar: quiet means strictly below.
pub const LOAD_PER_CORE_MAX: f64 = 0.35;
/// `host_quiet.BUILD_CPU_MIN`: a build tool at this CPU percent or more makes the host not quiet.
pub const BUILD_CPU_MIN: f64 = 1.0;
/// `host_quiet.BUILD_PROCESSES`.
pub const BUILD_PROCESSES: [&str; 6] =
    ["rustc", "cargo", "swift-frontend", "clang", "swiftc", "ld"];

/// One look at the host.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Observation {
    /// The 1-minute load average over the core count, if it read.
    pub load_per_core: Option<f64>,
    /// The build tools at work: (name, CPU percent).
    pub builds: Vec<(String, f64)>,
}

/// `ps -A -o pcpu=,comm=` lines to the build tools at [`BUILD_CPU_MIN`] % or more.
pub fn build_processes_from_ps(ps: &str) -> Vec<(String, f64)> {
    ps.lines()
        .filter_map(|line| {
            let (cpu, name) = line.trim().split_once(char::is_whitespace)?;
            let cpu: f64 = cpu.parse().ok()?;
            let name = name.trim_end().rsplit('/').next()?;
            (BUILD_PROCESSES.contains(&name) && cpu >= BUILD_CPU_MIN)
                .then(|| (name.to_string(), cpu))
        })
        .collect()
}

/// Why one observation is not quiet, or None when it is.
pub fn why_not_quiet(obs: &Observation) -> Option<String> {
    let mut why = Vec::new();
    if let Some(load) = obs.load_per_core
        && (load.is_nan() || load >= LOAD_PER_CORE_MAX)
    {
        why.push(format!(
            "load {load:.2} per core, the bar {LOAD_PER_CORE_MAX}"
        ));
    }
    why.extend(
        obs.builds
            .iter()
            .map(|(name, cpu)| format!("{name} at {cpu:.0}% CPU")),
    );
    (!why.is_empty()).then(|| why.join(", "))
}

/// Whether the window was quiet: [`super::stream_gap::Host`] over every observation.
pub fn host_over(observations: &[Observation]) -> super::stream_gap::Host {
    if observations.is_empty() {
        return super::stream_gap::Host::Unread;
    }
    let busy: Vec<String> = observations.iter().filter_map(why_not_quiet).collect();
    match busy.first() {
        None => super::stream_gap::Host::Quiet,
        Some(first) => super::stream_gap::Host::Busy(format!(
            "{} of {} one-second looks not quiet, first: {first}",
            busy.len(),
            observations.len()
        )),
    }
}

/// One observation of this host now.
pub fn observe() -> Observation {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let ps = Command::new("/bin/ps")
        .args(["-A", "-o", "pcpu=,comm="])
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
        .unwrap_or_default();
    Observation {
        load_per_core: super::stream_gap::load_now()
            .map(|load| (load / cores * 1000.0).round() / 1000.0),
        builds: build_processes_from_ps(&ps),
    }
}

/// Observes once a second for `window` (the first at once, the last at its end) and returns every observation.
pub fn watch(window: Duration) -> Vec<Observation> {
    let started = Instant::now();
    let mut seen = vec![observe()];
    loop {
        let left = window.saturating_sub(started.elapsed());
        if left.is_zero() {
            return seen;
        }
        std::thread::sleep(left.min(Duration::from_secs(1)));
        seen.push(observe());
    }
}

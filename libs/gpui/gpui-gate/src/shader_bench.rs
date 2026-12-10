//! Not for windows.
//!
//! [`main`] runs the example's `build` (it makes a window's modules and pipelines on a headless device and draws a
//! frame) in child processes of itself, with [`vulpine_gpui_looks::passes::shaders`]'s `VULPINE_SHADER_TIMING` on, N rounds:
//!
//! - `cold`: a nonce no earlier run used (`VULPINE_SHADER_NONCE`), so Metal's compiler service sees new source;
//! - `warm`: the same nonce again in a new process, so Metal serves it from its system cache (a later launch);
//! - `shipped`: no nonce, the source a shipped window compiles, after one unrecorded run that warms it.
//!
//! Each child's `shader_timing` lines are summed per run; the rows are the medians over the rounds. The size of
//! Metal's cache folder (`getconf DARWIN_USER_CACHE_DIR`/com.apple.metal) is read before and after each run, the
//! proof that a cold run missed the cache: it grows on the cold run and not on the warm one. Nothing in it is
//! removed or written by this code. One JSON object goes to stdout.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const CHILD: &str = "VULPINE_SHADER_BENCH_CHILD";

/// The example's `main`: `build` in a child, the rounds and the JSON in the parent (`--rounds N`, 5 unless named).
pub fn main(window: &str, build: impl FnOnce()) {
    if std::env::var_os(CHILD).is_some() {
        build();
        return;
    }
    let args: Vec<String> = std::env::args().collect();
    let rounds = args
        .iter()
        .position(|a| a == "--rounds")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(5usize);
    let base = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
        % 1_000_000_000
        * 1000
        + u64::from(std::process::id() % 1000);
    let cache = metal_cache();
    let mut runs: BTreeMap<&str, Vec<Run>> = BTreeMap::new();
    let _ = child(None, cache.as_deref()); // the shipped source, warmed once
    for round in 0..rounds {
        let nonce = base * 100 + round as u64;
        runs.entry("cold")
            .or_default()
            .push(child(Some(nonce), cache.as_deref()));
        runs.entry("warm")
            .or_default()
            .push(child(Some(nonce), cache.as_deref()));
        runs.entry("shipped")
            .or_default()
            .push(child(None, cache.as_deref()));
    }
    let summary: serde_json::Map<String, serde_json::Value> = runs
        .iter()
        .map(|(name, runs)| (name.to_string(), summarize(runs)))
        .collect();
    let out = serde_json::json!({
        "window": window,
        "host": host(),
        "rounds": rounds,
        "metal_cache": cache.map(|p| p.display().to_string()),
        "runs": summary,
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
}

/// One child run: its timing lines, its wall time and how much Metal's cache folder grew.
struct Run {
    lines: Vec<serde_json::Value>,
    wall_ms: f64,
    cache_growth: Option<i64>,
}

fn child(nonce: Option<u64>, cache: Option<&Path>) -> Run {
    let before = cache.map(folder_bytes);
    let exe = std::env::current_exe().expect("this example's path");
    let mut cmd = Command::new(exe);
    cmd.env(CHILD, "1").env("VULPINE_SHADER_TIMING", "1");
    match nonce {
        Some(n) => cmd.env("VULPINE_SHADER_NONCE", n.to_string()),
        None => cmd.env_remove("VULPINE_SHADER_NONCE"),
    };
    let started = Instant::now();
    let output = cmd.output().expect("the child runs");
    let wall_ms = started.elapsed().as_secs_f64() * 1e3;
    assert!(
        output.status.success(),
        "the child failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let after = cache.map(folder_bytes);
    let lines = String::from_utf8_lossy(&output.stderr)
        .lines()
        .filter_map(|l| l.strip_prefix("shader_timing "))
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    Run {
        lines,
        wall_ms,
        cache_growth: before.zip(after).map(|(b, a)| a as i64 - b as i64),
    }
}

fn num(line: &serde_json::Value, key: &str) -> f64 {
    line.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0)
}

fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2.0
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// The medians over a kind's runs: per line (a module, a pipeline, a front end, by label and order) and the run's
/// totals. naga's share is what an MSL cache would remove: the WGSL parse, wgpu's validation, a front end wgpu does
/// not run, and the per-stage MSL write inside each pipeline.
fn summarize(runs: &[Run]) -> serde_json::Value {
    let mut rows: BTreeMap<(usize, String, String), Vec<(f64, f64)>> = BTreeMap::new();
    let mut totals: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    let mut nonce_held = true;
    for run in runs {
        let (mut naga, mut build) = (0.0, 0.0);
        for (at, line) in run.lines.iter().enumerate() {
            let kind = line.get("kind").and_then(|v| v.as_str()).unwrap_or("?");
            let label = line.get("label").and_then(|v| v.as_str()).unwrap_or("?");
            let (naga_ms, build_ms) = match kind {
                "module" => {
                    let front = num(line, "parse_ms") + num(line, "create_ms");
                    (front, front)
                }
                "pipeline" => {
                    if line.get("nonce_in_msl") == Some(&serde_json::Value::Bool(false)) {
                        nonce_held = false;
                    }
                    (num(line, "msl_ms"), num(line, "ms"))
                }
                _ => (num(line, "ms"), num(line, "ms")),
            };
            naga += naga_ms;
            build += build_ms;
            rows.entry((at, kind.to_string(), label.to_string()))
                .or_default()
                .push((naga_ms, build_ms));
        }
        totals.entry("naga_ms").or_default().push(naga);
        totals.entry("build_ms").or_default().push(build);
        totals.entry("metal_ms").or_default().push(build - naga);
        totals
            .entry("process_wall_ms")
            .or_default()
            .push(run.wall_ms);
        if let Some(growth) = run.cache_growth {
            totals
                .entry("metal_cache_growth_bytes")
                .or_default()
                .push(growth as f64);
        }
    }
    let lines: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|((_, kind, label), values)| {
            let naga = median(values.iter().map(|v| v.0).collect());
            let build = median(values.iter().map(|v| v.1).collect());
            serde_json::json!({
                "kind": kind,
                "label": label,
                "naga_ms": round3(naga),
                "build_ms": round3(build),
                "metal_ms": round3(build - naga),
            })
        })
        .collect();
    let mut out: serde_json::Map<String, serde_json::Value> = totals
        .into_iter()
        .map(|(k, v)| (k.to_string(), serde_json::json!(round3(median(v)))))
        .collect();
    out.insert("samples".into(), serde_json::json!(runs.len()));
    out.insert("nonce_in_every_msl".into(), serde_json::json!(nonce_held));
    out.insert("lines".into(), serde_json::json!(lines));
    serde_json::Value::Object(out)
}

/// Metal's system shader cache folder for this user (read only: its size, never its contents).
fn metal_cache() -> Option<PathBuf> {
    let out = Command::new("/usr/bin/getconf")
        .arg("DARWIN_USER_CACHE_DIR")
        .output()
        .ok()?;
    let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()).join("com.apple.metal");
    dir.is_dir().then_some(dir)
}

fn folder_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => folder_bytes(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

fn host() -> serde_json::Value {
    let read = |program: &str, args: &[&str]| {
        Command::new(program)
            .args(args)
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    serde_json::json!({
        "cpu": read("/usr/sbin/sysctl", &["-n", "machdep.cpu.brand_string"]),
        "model": read("/usr/sbin/sysctl", &["-n", "hw.model"]),
        "macos": read("/usr/bin/sw_vers", &["-productVersion"]),
    })
}

//! The surface3d gate: a 3D view stays on its element through window resizes, and its frames make no picture copy.
//!
//! The test is its own `main` (`harness = false`, AppKit wants the main thread). It takes the copy counter from the
//! runner (`VULPINE_SURFACE3D_COPYWATCH`, the one build) and starts copies of itself, each one GPUI app with one window
//! that floats without focus (an Accessory app, never activated, the mouse passes through). The window holds two
//! surface3d views on one `Gpu`: `fixed`, a 240x180 pt view that never moves inside the window, and `fill`, a view that
//! takes the rest of the window and so changes size with it. The window then takes seven sizes (height-only, width-only
//! and both changes); after each, the child reads back from AppKit and Core Animation where each picture is
//! (`View3d::alignment`: the host view's frame against the element's bounds, the layer's frame in its host, the
//! drawable against the bounds in pixels, the layer's scale).
//!
//! The cases, each its own child with copywatch injected:
//!
//! * `canary`: the views draw every frame and ALSO read a small texture back each frame (`copy_texture_to_buffer`).
//!   copywatch must count those readbacks on the producer's thread; a counter that sees none would let `top` pass
//!   for the wrong reason (BLOCKED).
//! * `top`: the gate's subject. Every readback on its element (within 0.5 pt, the drawable within a pixel), no frame
//!   start with the picture moved off an element that did not move (`drifted`), frames flowing on both views, and 0
//!   picture copies: no texture-to-texture, buffer-to-texture or texture-to-buffer blit, no `replaceRegion` and no
//!   `getBytes`, on the producer's thread for the whole run and on GPUI's thread from the first readback on.
//! * `rest`: the views draw one frame and answer `Wake::Idle`. Every frame presented must be one a new size asked for
//!   (presents == configures): nothing at rest; and the readbacks stay aligned (a resize at rest still redraws).
//! * `platform`: the mutant, gpui-fast's own placement (`Anchor::Platform`: the container keeps its distance from the
//!   window's bottom). It must FAIL alignment on the fixed view, or the gate is blind to the anchor.
//! * `survive`: the window keeps drawing through faults. `fixed` holds a scene that panics on its 30th frame: its view
//!   must stop itself (`Stats::stopped`) while the window and `fill` go on. `fill` then takes an injected `Lost`
//!   surface (it holds, as wgpu's does, until the surface is made again), an injected `Suboptimal` drawable (it holds
//!   until the surface is configured again) and a destroyed device (`Device::destroy`, wgpu's own loss): after each,
//!   `fill` must present again (10 frames or more in the next 500 ms, 1 s after the device) and count the fix
//!   (`recreated`, `dropped` with a configure after it, `device_lost`). The `Gpu` is opened with
//!   `DeviceWish::renderer()` plus a feature Metal never offers: `SHADER_F16` must be a cap (and on the device) when
//!   the adapter offers it, the absent feature a cap of false, and the device opened.
//!
//! A view's `fps` is its steady rate: the frames it presented from the first readback (the window opened and settled)
//! to the end, over that time. The whole run's average, start-up included, is kept beside it as `fps_whole_run`.
//!
//! The show: the views draw the kit's low-poly fox (tests/show/fox.rs), lighting off in `fixed` and on in `fill`,
//! framed to its silhouette at every size; the window glides from size to size (an eased resize over
//! [`macos::GLIDE_MS`]) and holds each one while it is read back; a HUD window of its own process beside it names each
//! case and step, what each live number means and the stamp. Before the cases the fox is drawn off screen at every
//! size, in both looks and through its sway, and held to `modelCentred`, `modelFillsView` and `shaderOnOffShown`; the
//! HUD holds its own words to the text properties (tests/show/checks.rs). Each property's planted canary must be
//! reported, or the run is BLOCKED (INVALID). `--plain` / `VULPINE_SHOW=plain` runs the old pulsing clears and pacing
//! with no HUD (the rollback for one release); `--reel` / `VULPINE_SHOW=reel` is the show without verdicts.
//!
//! Verdict: exit 0 PASS, 1 FAIL, 3 BLOCKED; without the runner's counter (a plain `cargo test`) it prints SKIPPED and
//! exits 0. `VULPINE_SURFACE3D_OUT=<file>` writes the receipt as JSON. Nothing audible, no network, no focus taken.
//! Needs a display (the native gate).

#[cfg(target_os = "macos")]
#[path = "show/mod.rs"]
mod show;

#[cfg(target_os = "macos")]
fn main() {
    show::hud::run_if_asked();
    match std::env::var("VULPINE_SURFACE3D_CHILD") {
        Ok(case) => macos::child(&case),
        Err(_) => std::process::exit(macos::parent()),
    }
}

#[cfg(not(target_os = "macos"))]
fn main() {
    println!("surface3d: macOS only, skipped");
}

#[cfg(target_os = "macos")]
mod macos {
    use std::io::{BufRead, BufReader};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use serde_json::{json, Value};
    use vulpine_gpui_components::gpui::{
        div, point, px, rgb, size, App, AppContext, Bounds, Context, IntoElement, ParentElement,
        Render, Styled, Window, WindowBounds, WindowOptions,
    };
    use vulpine_gpui_components::view3d::View3d;
    use vulpine_gpui_surface::{
        Alignment, Anchor, DeviceWish, Fault, Frame, Gpu, Options, Scene3d, Wake,
    };

    use super::show;

    /// The window's sizes, points: the first is where it opens; the rest are height-only, width-only and both.
    const SIZES: [(f32, f32); 7] = [
        (720.0, 560.0),
        (720.0, 660.0),
        (840.0, 660.0),
        (640.0, 480.0),
        (640.0, 600.0),
        (760.0, 520.0),
        (560.0, 500.0),
    ];
    const HEADER: f32 = 48.0;
    const MARGIN: f32 = 24.0;
    const FIXED: (f32, f32) = (240.0, 180.0);
    const CASES: [&str; 5] = ["canary", "top", "rest", "platform", "survive"];
    /// `survive`: frames `fill` must present after each fault (500 ms after the surface faults, 1 s after the device).
    const SURVIVE_MIN_FRAMES: u64 = 10;
    /// `survive`: the frame `fixed`'s scene panics on.
    const PANIC_AT: u64 = 30;
    /// Below this a running view proves nothing about copies: no frames flowed.
    const MIN_FPS: f64 = 20.0;
    /// The variable naming the copy counter's dylib (the runner builds it).
    const COPYWATCH_ENV: &str = "VULPINE_SURFACE3D_COPYWATCH";

    fn epoch_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    // ---------------------------------------------------------------- the parent

    /// The copy counter's dylib the runner names in `VULPINE_SURFACE3D_COPYWATCH` (the one build); the kit reads
    /// nothing outside its folder. Unset: `Ok(None)`, a run without the runner (a plain `cargo test`), which skips;
    /// named but absent: the runner's own refusal, BLOCKED.
    fn copywatch() -> Result<Option<PathBuf>, String> {
        let Some(lib) = std::env::var_os(COPYWATCH_ENV).map(PathBuf::from) else {
            return Ok(None);
        };
        if !lib.is_file() {
            return Err(format!("{COPYWATCH_ENV}={}: no such file", lib.display()));
        }
        Ok(Some(lib))
    }

    fn rows(path: &Path) -> Vec<Value> {
        std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    const PICTURE_COPIES: [&str; 5] = [
        "tex_to_tex",
        "buf_to_tex",
        "tex_to_buf",
        "replace_region",
        "get_bytes",
    ];

    /// Picture copies by thread ("main" GPUI's, "other" the producers'), over copywatch rows from `since_ms` on.
    fn copies(rows: &[Value], thread: &str, since_ms: u64) -> u64 {
        rows.iter()
            .filter(|r| r["at_ms"].as_u64().unwrap_or(0) >= since_ms)
            .map(|r| {
                PICTURE_COPIES
                    .iter()
                    .map(|k| r[thread][k].as_u64().unwrap_or(0))
                    .sum::<u64>()
            })
            .sum()
    }

    fn command_buffers(rows: &[Value], thread: &str) -> u64 {
        rows.iter()
            .map(|r| r[thread]["cbs"].as_u64().unwrap_or(0))
            .sum()
    }

    struct Case {
        name: &'static str,
        steps: Vec<Value>,
        done: Value,
        watch: Vec<Value>,
        first_step_ms: u64,
    }

    /// What each case does, for the HUD.
    fn case_words(name: &str) -> &'static str {
        match name {
            "canary" => "The canary: every frame also reads a picture back. The copy counter must count those copies, or it is blind.",
            "top" => "The subject: both views draw every frame through 7 sizes. Each must stay on its slot and copy no picture.",
            "rest" => "At rest: each view draws one frame for each new size and nothing in between.",
            "platform" => "The mutant: gpui-fast's own placement. The left view must fall off its slot, or the gate cannot see the anchor.",
            "survive" => "Faults: the left scene panics on frame 30; the right one loses its surface, gets a stale drawable and loses its device, and must draw again after each.",
            _ => "",
        }
    }

    /// One readback as the HUD's live numbers.
    fn readback_measures(v: &Value) -> Vec<(&'static str, String)> {
        let off = |view: &str| {
            v[view]["off_pt"]
                .as_f64()
                .map_or_else(|| "not placed".to_string(), show::checks::pt)
        };
        vec![(
            "off its slot",
            format!("left {} · right {}", off("fixed"), off("fill")),
        )]
    }

    fn run_case(
        exe: &Path,
        lib: &Path,
        out: &Path,
        name: &'static str,
        mode: show::Mode,
        hud: &mut show::Hud,
    ) -> Case {
        let dir = out.join(name);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let mut command = Command::new(exe);
        command
            .env("VULPINE_SURFACE3D_CHILD", name)
            .env("DYLD_INSERT_LIBRARIES", lib)
            .arg("--frames-dir")
            .arg(&dir)
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        mode.export(&mut command);
        let mut child = command.spawn().expect("start a child window");
        let mut steps = Vec::new();
        let mut done = Value::Null;
        if let Some(stdout) = child.stdout.take() {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if v["done"].as_bool() == Some(true) {
                    done = v;
                } else if v.get("step").is_some() {
                    hud.measures(&readback_measures(&v));
                    steps.push(v);
                } else if let Some(s) = v.get("show") {
                    hud.step(
                        s["n"].as_u64().unwrap_or(0) as usize,
                        s["of"].as_u64().unwrap_or(0) as usize,
                        s["words"].as_str().unwrap_or(""),
                        s["hold_s"].as_f64().unwrap_or(0.0),
                    );
                }
            }
        }
        let _ = child.wait();
        // copywatch writes once a second: give it its last row
        std::thread::sleep(Duration::from_millis(1100));
        let watch = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("copywatch-"))
            .flat_map(|e| rows(&e.path()))
            .collect();
        let first_step_ms = steps
            .first()
            .and_then(|s| s["at_ms"].as_u64())
            .unwrap_or(u64::MAX);
        Case {
            name,
            steps,
            done,
            watch,
            first_step_ms,
        }
    }

    fn aligned(step: &Value, view: &str) -> bool {
        step[view]["aligned"].as_bool() == Some(true)
    }

    /// The verdict over the four cases: (result, fails, blocked).
    pub fn judge(cases: &[Value]) -> (&'static str, Vec<String>, Vec<String>) {
        let mut fails = Vec::new();
        let mut blocked = Vec::new();
        let get = |n: &str| {
            cases
                .iter()
                .find(|c| c["case"] == n)
                .cloned()
                .unwrap_or(Value::Null)
        };
        let canary = get("canary");
        if canary["producer_command_buffers"].as_u64().unwrap_or(0) == 0 {
            blocked.push("canary: copywatch saw no command buffer on the producer's thread".into());
        } else if canary["producer_copies"].as_u64().unwrap_or(0) == 0 {
            blocked.push(
                "canary: copywatch counted none of the readbacks: the copy counter is blind".into(),
            );
        }
        for name in ["top", "rest"] {
            let c = get(name);
            let steps = c["steps"].as_u64().unwrap_or(0);
            if steps < SIZES.len() as u64 {
                blocked.push(format!("{name}: {steps} of {} readbacks", SIZES.len()));
                continue;
            }
            let off = c["misaligned"].as_u64().unwrap_or(u64::MAX);
            if off > 0 {
                fails.push(format!(
                    "{name}: {off} readbacks off their element (worst {} pt)",
                    c["worst_pt"]
                ));
            }
            let drifted = c["drifted"].as_u64().unwrap_or(u64::MAX);
            if drifted > 0 {
                fails.push(format!("{name}: {drifted} frame starts with the picture off an element that had not moved"));
            }
            let producer = c["producer_copies"].as_u64().unwrap_or(u64::MAX);
            let gpui = c["gpui_copies_after_start"].as_u64().unwrap_or(u64::MAX);
            if producer > 0 || gpui > 0 {
                fails.push(format!(
                    "{name}: picture copies, producer {producer}, GPUI {gpui} (want 0)"
                ));
            }
        }
        let top = get("top");
        for view in ["fixed", "fill"] {
            let fps = top[view]["fps"].as_f64().unwrap_or(0.0);
            if fps < MIN_FPS {
                fails.push(format!(
                    "top: {view} drew {fps:.1} frames a second (want {MIN_FPS} or more)"
                ));
            }
        }
        let rest = get("rest");
        for view in ["fixed", "fill"] {
            let (p, c) = (
                rest[view]["presents"].as_u64().unwrap_or(u64::MAX),
                rest[view]["configures"].as_u64().unwrap_or(0),
            );
            if p != c || c == 0 {
                fails.push(format!("rest: {view} presented {p} frames for {c} sizes (want one a size, nothing at rest)"));
            }
        }
        judge_survive(&get("survive"), &mut fails, &mut blocked);
        let platform = get("platform");
        if platform["steps"].as_u64().unwrap_or(0) < SIZES.len() as u64 {
            blocked.push("platform: the mutant did not finish".into());
        } else if platform["misaligned"].as_u64().unwrap_or(0) == 0
            && platform["drifted"].as_u64().unwrap_or(0) == 0
        {
            fails.push(
                "platform: gpui-fast's own placement passed: the gate cannot see the anchor".into(),
            );
        }
        let result = if !fails.is_empty() {
            "FAIL"
        } else if !blocked.is_empty() {
            "BLOCKED"
        } else {
            "PASS"
        };
        (result, fails, blocked)
    }

    /// The `survive` case's verdict: a panicking scene stops only its view, and `fill` presents again after a lost
    /// surface, a suboptimal drawable and a destroyed device; the device's caps hold what the adapter offers.
    fn judge_survive(s: &Value, fails: &mut Vec<String>, blocked: &mut Vec<String>) {
        let report = &s["survive"];
        if report.is_null() {
            blocked.push("survive: no report (the child ended before its last read)".into());
            return;
        }
        let n = |v: &Value| v.as_u64().unwrap_or(0);
        if n(&report["fixed"]["presents"]) < PANIC_AT - 1 {
            blocked.push(format!(
                "survive: the panicking scene drew {} frames, never reaching its panic",
                report["fixed"]["presents"]
            ));
        } else if report["fixed"]["stopped"] != json!(true) {
            fails.push("survive: a scene that panicked did not stop its view".into());
        }
        let fill = &report["fill"];
        if fill["stopped"] == json!(true) {
            fails.push("survive: fill stopped itself".into());
        }
        if n(&fill["after_lost"]) < SURVIVE_MIN_FRAMES || n(&fill["recreated"]) == 0 {
            fails.push(format!(
                "survive: after a lost surface fill presented {} frames and made {} surfaces (want {SURVIVE_MIN_FRAMES}+ and 1+)",
                fill["after_lost"], fill["recreated"]
            ));
        }
        if n(&fill["after_suboptimal"]) < SURVIVE_MIN_FRAMES
            || n(&fill["dropped"]) == 0
            || n(&fill["configures_after_suboptimal"]) == 0
        {
            fails.push(format!(
                "survive: after a suboptimal drawable fill presented {} frames, dropped {} and configured {} times (want {SURVIVE_MIN_FRAMES}+, 1+, 1+)",
                fill["after_suboptimal"], fill["dropped"], fill["configures_after_suboptimal"]
            ));
        }
        if n(&fill["after_device"]) < SURVIVE_MIN_FRAMES || n(&fill["device_lost"]) == 0 {
            fails.push(format!(
                "survive: after a destroyed device fill presented {} frames and handled {} losses (want {SURVIVE_MIN_FRAMES}+ and 1+)",
                fill["after_device"], fill["device_lost"]
            ));
        }
        let caps = &report["caps"];
        if caps["adapter_f16"] == json!(true)
            && (caps["caps_f16"] != json!(true) || caps["device_f16"] != json!(true))
        {
            fails.push(format!(
                "survive: the adapter offers SHADER_F16 and the device did not get it (caps {}, device {})",
                caps["caps_f16"], caps["device_f16"]
            ));
        }
        if caps["absent"].is_null() {
            blocked.push(
                "survive: the adapter offers every candidate feature: no absent one to ask for"
                    .into(),
            );
        } else if caps["caps_absent"] != json!(false) {
            fails.push(format!(
                "survive: {} is absent on the adapter but the caps say {}",
                caps["absent"], caps["caps_absent"]
            ));
        }
    }

    fn summarize(case: &Case) -> Value {
        let mut misaligned = 0u64;
        let mut worst = 0.0f64;
        for step in &case.steps {
            for view in ["fixed", "fill"] {
                if !aligned(step, view) {
                    misaligned += 1;
                }
                worst = worst.max(step[view]["off_pt"].as_f64().unwrap_or(f64::MAX));
            }
        }
        let fixed = &case.done["fixed"];
        let fill = &case.done["fill"];
        json!({
            "case": case.name,
            "steps": case.steps.len(),
            "misaligned": misaligned,
            "worst_pt": (worst * 100.0).round() / 100.0,
            "drifted": fixed["drifted"].as_u64().unwrap_or(0) + fill["drifted"].as_u64().unwrap_or(0),
            "fixed": fixed,
            "fill": fill,
            "producer_copies": copies(&case.watch, "other", 0),
            "gpui_copies_after_start": copies(&case.watch, "main", case.first_step_ms),
            "gpui_copies_at_start": copies(&case.watch, "main", 0) - copies(&case.watch, "main", case.first_step_ms),
            "producer_command_buffers": command_buffers(&case.watch, "other"),
            "gpui_command_buffers": command_buffers(&case.watch, "main"),
            "copywatch_rows": case.watch.len(),
            "readbacks": case.steps,
            "survive": case.done["survive"],
        })
    }

    /// The pixel sizes of the two views at each window size (a 2x display): `fixed` keeps its size; `fill` takes
    /// the window less the header, the margins and `fixed`.
    fn view_sizes_px() -> Vec<(u32, u32)> {
        let mut sizes = vec![((FIXED.0 * 2.0) as u32, (FIXED.1 * 2.0) as u32)];
        for (w, h) in SIZES {
            let fw = w - FIXED.0 - 3.0 * MARGIN;
            let fh = h - HEADER - 2.0 * MARGIN;
            sizes.push(((fw * 2.0) as u32, (fh * 2.0) as u32));
        }
        sizes
    }

    /// The case's own numbers when it is done, for the HUD.
    fn case_measures(c: &Value) -> Vec<(&'static str, String)> {
        let num = |v: &Value| v.as_f64().unwrap_or(0.0);
        let int = |v: &Value| v.as_u64().unwrap_or(0);
        let mut m = vec![(
            "picture copies",
            format!(
                "producer {} · GPUI {}",
                int(&c["producer_copies"]),
                int(&c["gpui_copies_after_start"])
            ),
        )];
        if c["case"] != "survive" {
            m.push((
                "frame rate",
                format!(
                    "left {} · right {}",
                    show::checks::fps(num(&c["fixed"]["fps"])),
                    show::checks::fps(num(&c["fill"]["fps"]))
                ),
            ));
        }
        if c["case"] == "rest" {
            m.push((
                "frames at rest",
                format!(
                    "left {} · right {}",
                    show::checks::count(int(&c["fixed"]["presents"]), "frame", "frames"),
                    show::checks::count(int(&c["fill"]["presents"]), "frame", "frames"),
                ),
            ));
        }
        m
    }

    /// The stamp stays on the HUD this long before the row exits.
    const STAMP_HOLD_MS: u64 = 1600;

    pub fn parent() -> i32 {
        let started = Instant::now();
        let (mode, mut hud) = show::begin("surface3d");
        judge_selftest();
        rate_selftest();
        if mode.shows() {
            show::checks::selftest();
        }
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("surface3d");
        let _ = std::fs::create_dir_all(&out);
        let lib = match copywatch() {
            Ok(Some(lib)) => lib,
            Ok(None) => {
                // Without the runner no copy can be counted, so there is nothing to judge: a plain `cargo test`
                // passes this target. A runner that builds the counter (its source is not shipped with this library)
                // and names it in the variable runs it whole.
                println!(
                    "surface3d: SKIPPED: {COPYWATCH_ENV} is unset, so no copy counter: set it to a copy-counting \
                     dylib (not shipped with this library) to run the row whole"
                );
                return 0;
            }
            Err(e) => {
                println!("surface3d: BLOCKED: no copy counter: {e}");
                return 3;
            }
        };
        let exe = std::env::current_exe().expect("the test's own path");
        let of = CASES.len() + 1;
        // the show: the fox framed off screen at every size, in both looks, through its sway
        let model = mode.shows().then(|| {
            hud.case(
                1,
                of,
                "framing",
                "Off screen first: the fox at every size, lighting off and on, through its sway. It must sit centred and fill the view without touching an edge.",
            );
            show::model_framing(&view_sizes_px())
        });
        let model_verdict = match &model {
            Some(Ok((run, canary))) => {
                show::checks::verdict(&show::checks::MODEL_PROPERTIES, run, canary)
            }
            Some(Err(e)) => (
                "INVALID",
                vec![format!("the framing check did not draw: {e}")],
            ),
            None => ("PASS", Vec::new()),
        };
        let cases: Vec<Value> = CASES
            .iter()
            .enumerate()
            .map(|(i, name)| {
                hud.case(i + 2, of, name, case_words(name));
                let c = summarize(&run_case(&exe, &lib, &out, name, mode, &mut hud));
                hud.measures(&case_measures(&c));
                c
            })
            .collect();
        let (own, fails, blocked) = judge(&cases);
        let end = show::end_row(
            mode,
            hud,
            own,
            fails,
            blocked,
            mode.shows().then(|| model_verdict.clone()),
            None,
            Duration::from_millis(STAMP_HOLD_MS),
        );
        let text_record = end.text_record;
        let (result, fails, blocked, late_verdict) =
            (end.result, end.fails, end.blocked, end.text_verdict);
        for c in &cases {
            println!(
                "surface3d: {:<8} readbacks {} misaligned {} (worst {} pt) drifted {}  fps fixed {} fill {}  presents/configures fixed {}/{} fill {}/{}  copies producer {} GPUI {} (start {})",
                c["case"].as_str().unwrap_or("?"),
                c["steps"],
                c["misaligned"],
                c["worst_pt"],
                c["drifted"],
                c["fixed"]["fps"],
                c["fill"]["fps"],
                c["fixed"]["presents"],
                c["fixed"]["configures"],
                c["fill"]["presents"],
                c["fill"]["configures"],
                c["producer_copies"],
                c["gpui_copies_after_start"],
                c["gpui_copies_at_start"],
            );
        }
        if let Some(s) = cases.iter().find(|c| c["case"] == "survive") {
            println!("surface3d: survive  {}", s["survive"]);
        }
        for line in fails.iter().chain(blocked.iter()) {
            println!("  {line}");
        }
        println!("surface3d: {result}");
        let record = |p: Option<&(show::checks::Props, show::checks::Props)>| {
            p.map_or(
                Value::Null,
                |(run, canary)| json!({"run": run.to_json(), "canary": canary.to_json()}),
            )
        };
        let model_record = match &model {
            Some(Ok(pair)) => record(Some(pair)),
            Some(Err(e)) => json!({ "error": e }),
            None => Value::Null,
        };
        let elapsed_s = started.elapsed().as_secs_f64();
        println!("surface3d: {} mode, {elapsed_s:.1} s", mode.word());
        let receipt = json!({
            "schema": "vulpine.native-gate.surface3d.v1",
            "result": result,
            "show": {
                "mode": mode.word(),
                "elapsed_s": (elapsed_s * 10.0).round() / 10.0,
                "glide_ms": GLIDE_MS,
                "model": model_record,
                "model_verdict": model_verdict.0,
                "text": record(text_record.as_ref()),
                "text_verdict": late_verdict,
            },
            "tolerance_pt": vulpine_gpui_surface::TOLERANCE_PT,
            "sizes": SIZES.iter().map(|(w, h)| json!([w, h])).collect::<Vec<_>>(),
            "cases": cases,
            "fails": fails,
            "blocked": blocked,
        });
        if let Ok(path) = std::env::var("VULPINE_SURFACE3D_OUT")
            && let Err(err) = std::fs::write(&path, format!("{receipt:#}\n"))
        {
            eprintln!("surface3d: VULPINE_SURFACE3D_OUT {path}: {err}");
        }
        show::exit_code(mode, result)
    }

    /// The verdict's own cases: a clean run passes, a blind counter is BLOCKED, a copy, a drift, a frame at rest or
    /// a mutant that passes is a FAIL.
    fn judge_selftest() {
        let view = |presents: u64, configures: u64, fps: f64| json!({"presents": presents, "configures": configures, "fps": fps, "drifted": 0});
        let case = |name: &str, misaligned: u64, copies: u64, rest: bool| {
            let (p, c, fps) = if rest { (3, 3, 0.0) } else { (300, 3, 60.0) };
            json!({"case": name, "steps": SIZES.len(), "misaligned": misaligned, "drifted": 0,
                   "worst_pt": 0.0, "producer_copies": copies, "gpui_copies_after_start": 0,
                   "producer_command_buffers": 900, "fixed": view(p, c, fps), "fill": view(p, c, fps)})
        };
        let survive = json!({"case": "survive", "steps": SIZES.len(), "misaligned": 0, "drifted": 0,
            "producer_copies": 0, "gpui_copies_after_start": 0, "survive": {
            "fixed": {"presents": 29, "stopped": true},
            "fill": {"stopped": false, "after_lost": 30, "recreated": 1, "after_suboptimal": 30, "dropped": 1,
                     "configures_after_suboptimal": 1, "after_device": 55, "device_lost": 1},
            "caps": {"adapter_f16": true, "caps_f16": true, "device_f16": true, "absent": "SHADER_F64",
                     "caps_absent": false}}});
        let clean = [
            case("canary", 0, 600, false),
            case("top", 0, 0, false),
            case("rest", 0, 0, true),
            case("platform", 4, 0, false),
            survive,
        ];
        assert_eq!(judge(&clean).0, "PASS");
        // Each survive fault that the view does not come back from is a FAIL; a scene that never reached its panic, or
        // no absent feature to ask for, is BLOCKED.
        for (path, value, want) in [
            (["fixed", "stopped"], json!(false), "FAIL"),
            (["fill", "after_lost"], json!(0), "FAIL"),
            (["fill", "recreated"], json!(0), "FAIL"),
            (["fill", "dropped"], json!(0), "FAIL"),
            (["fill", "configures_after_suboptimal"], json!(0), "FAIL"),
            (["fill", "after_device"], json!(0), "FAIL"),
            (["fill", "device_lost"], json!(0), "FAIL"),
            (["fill", "stopped"], json!(true), "FAIL"),
            (["caps", "caps_f16"], json!(false), "FAIL"),
            (["caps", "caps_absent"], json!(true), "FAIL"),
            (["fixed", "presents"], json!(3), "BLOCKED"),
            (["caps", "absent"], Value::Null, "BLOCKED"),
        ] {
            let mut c = clean.clone();
            c[4]["survive"][path[0]][path[1]] = value;
            assert_eq!(judge(&c).0, want, "{path:?}");
        }
        let mut gone = clean.clone();
        gone[4]["survive"] = Value::Null;
        assert_eq!(judge(&gone).0, "BLOCKED");
        let mut blind = clean.clone();
        blind[0]["producer_copies"] = json!(0);
        assert_eq!(judge(&blind).0, "BLOCKED");
        let mut copying = clean.clone();
        copying[1]["producer_copies"] = json!(60);
        assert_eq!(judge(&copying).0, "FAIL");
        let mut off = clean.clone();
        off[1]["misaligned"] = json!(2);
        assert_eq!(judge(&off).0, "FAIL");
        let mut busy = clean.clone();
        busy[2]["fixed"]["presents"] = json!(40);
        assert_eq!(judge(&busy).0, "FAIL");
        let mut seeing_nothing = clean.clone();
        seeing_nothing[3]["misaligned"] = json!(0);
        assert_eq!(judge(&seeing_nothing).0, "FAIL");
        let mut stalled = clean.clone();
        stalled[1]["fill"]["fps"] = json!(4.0);
        assert_eq!(judge(&stalled).0, "FAIL");
    }

    // ---------------------------------------------------------------- the child

    /// A scene that clears its picture to a color that moves with time (no texture, no upload), and in the canary
    /// also reads a small texture back every frame.
    struct Pulse {
        case: String,
        rest: bool,
        /// The show: the fox in this look instead of the pulsing clear.
        look: Option<show::fox::Look>,
        fox: Option<show::fox::FoxScene>,
        canary: Option<(
            vulpine_gpui_surface::wgpu::Texture,
            vulpine_gpui_surface::wgpu::Buffer,
        )>,
        hue: f64,
    }

    impl Pulse {
        fn new(gpu: &Gpu, case: &str, hue: f64, look: Option<show::fox::Look>) -> Pulse {
            use vulpine_gpui_surface::wgpu;
            let fox = look.map(|look| {
                show::fox::FoxScene::new(
                    gpu,
                    vulpine_gpui_surface::FORMAT,
                    look,
                    case == "rest",
                    hue,
                )
            });
            let canary = (case == "canary").then(|| {
                let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("canary"),
                    size: wgpu::Extent3d {
                        width: 64,
                        height: 64,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("canary readback"),
                    size: 64 * 64 * 4,
                    usage: wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                (texture, buffer)
            });
            Pulse {
                case: case.to_string(),
                rest: case == "rest",
                look,
                fox,
                canary,
                hue,
            }
        }

        fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
            use vulpine_gpui_surface::wgpu;
            let t = f.now + self.hue;
            let color = wgpu::Color {
                r: 0.25 + 0.2 * t.sin(),
                g: 0.3 + 0.2 * (t * 1.3).cos(),
                b: 0.5,
                a: 1.0,
            };
            let clear = |enc: &mut wgpu::CommandEncoder, view: &wgpu::TextureView| {
                enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("pulse"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(color),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
            };
            match self.fox.as_mut() {
                Some(fox) => fox.paint(f),
                None => clear(f.encoder, f.target),
            }
            if let Some((texture, buffer)) = &self.canary {
                let view = texture.create_view(&Default::default());
                clear(f.encoder, &view);
                f.encoder.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(64 * 4),
                            rows_per_image: Some(64),
                        },
                    },
                    wgpu::Extent3d {
                        width: 64,
                        height: 64,
                        depth_or_array_layers: 1,
                    },
                );
            }
            if self.rest {
                Wake::Idle
            } else {
                Wake::Frame
            }
        }
    }

    /// A lost device's new one gets the scene's resources made again (the canary's texture and buffer).
    impl Scene3d for Pulse {
        fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
            Pulse::draw(self, frame)
        }

        fn rebuild(&mut self, gpu: &Gpu, _: vulpine_gpui_surface::wgpu::TextureFormat) -> bool {
            *self = Pulse::new(gpu, &self.case.clone(), self.hue, self.look);
            true
        }
    }

    /// A scene that panics on its `PANIC_AT`th frame.
    struct Panicky {
        inner: Pulse,
        frames: u64,
    }

    impl Scene3d for Panicky {
        fn draw(&mut self, frame: &mut Frame<'_>) -> Wake {
            self.frames += 1;
            if self.frames == PANIC_AT {
                panic!("the survive case's scene panics on frame {PANIC_AT}, as planned");
            }
            self.inner.draw(frame)
        }
    }

    /// Features Metal never offers on wgpu 30.0.1 (`wgpu-hal`'s Metal adapter has none of them); the first the adapter
    /// lacks is the survive case's absent wish.
    fn absent_feature(gpu: &Gpu) -> Option<vulpine_gpui_surface::wgpu::Features> {
        use vulpine_gpui_surface::wgpu::Features as F;
        let offered = gpu.adapter.features();
        [
            F::SHADER_F64,
            F::PIPELINE_STATISTICS_QUERY,
            F::CONSERVATIVE_RASTERIZATION,
        ]
        .into_iter()
        .find(|f| !offered.contains(*f))
    }

    struct GateView {
        fixed: View3d,
        fill: View3d,
    }

    impl Render for GateView {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .flex()
                .flex_col()
                .bg(rgb(0x0b1220))
                .child(div().h(px(HEADER)).w_full().bg(rgb(0x1e293b)))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_row()
                        .gap(px(MARGIN))
                        .p(px(MARGIN))
                        .child(
                            self.fixed
                                .element("fixed", "Fixed 3D view")
                                .w(px(FIXED.0))
                                .h(px(FIXED.1))
                                .flex_none(),
                        )
                        .child(
                            self.fill
                                .element("fill", "Filling 3D view")
                                .flex_1()
                                .h_full(),
                        ),
                )
        }
    }

    /// Frames a second between two (presents, seconds since the window opened) reads, one decimal.
    pub fn rate(first: (u64, f64), last: (u64, f64)) -> f64 {
        let (frames, secs) = (last.0.saturating_sub(first.0), last.1 - first.1);
        if secs <= 0.0 {
            return 0.0;
        }
        ((frames as f64 / secs) * 10.0).round() / 10.0
    }

    /// The view's numbers at the end; `steady_from` is its (presents, seconds) at the first readback.
    fn report(view: &View3d, elapsed: f64, steady_from: (u64, f64)) -> Value {
        let s = view.stats();
        json!({
            "presents": s.presents,
            "configures": s.configures,
            "skipped": s.skipped,
            "placements": s.placements,
            "drifted": s.drifted,
            "drawable": [s.drawable.0, s.drawable.1],
            "fps": rate(steady_from, (s.presents, elapsed)),
            "fps_whole_run": rate((0, 0.0), (s.presents, elapsed)),
            "steady_from_s": (steady_from.1 * 100.0).round() / 100.0,
        })
    }

    /// The case: a window that presented 6 frames while it opened (0.9 s), then 60 a second for 3.6 s, averaged 49.3
    /// over the whole run; its steady rate is 60.
    fn rate_selftest() {
        assert_eq!(rate((6, 0.9), (222, 4.5)), 60.0);
        assert_eq!(rate((0, 0.0), (222, 4.5)), 49.3);
        assert_eq!(rate((5, 1.0), (5, 1.0)), 0.0, "no time, no rate");
    }

    fn readback(a: Option<Alignment>) -> Value {
        match a {
            Some(a) => json!({
                "aligned": a.aligned(),
                "off_pt": (a.misalignment() * 100.0).round() / 100.0,
                "element": a.element,
                "view": a.view,
                "layer": a.layer,
                "drawable": a.drawable,
                "contents_scale": a.contents_scale,
                "scale": a.scale,
            }),
            None => json!({"aligned": false, "off_pt": null, "error": "not placed"}),
        }
    }

    /// The show's glide between two sizes: an eased resize over [`GLIDE_MS`], a frame's worth a step, landing
    /// exactly on `to`. The readback after it waits the same hold as after the old jump.
    pub const GLIDE_MS: u64 = 240;
    const GLIDE_STEP_MS: u64 = 16;

    async fn glide(
        handle: &vulpine_gpui_components::gpui::WindowHandle<GateView>,
        from: (f32, f32),
        to: (f32, f32),
        cx: &mut vulpine_gpui_components::gpui::AsyncApp,
    ) {
        let steps = (GLIDE_MS / GLIDE_STEP_MS).max(1);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            // ease in and out (cubic)
            let e = if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
            };
            let (w, h) = if i == steps {
                to
            } else {
                (
                    (from.0 + (to.0 - from.0) * e).round(),
                    (from.1 + (to.1 - from.1) * e).round(),
                )
            };
            let _ = handle.update(cx, |_, window, _| window.resize(size(px(w), px(h))));
            if i < steps {
                cx.background_executor()
                    .timer(Duration::from_millis(GLIDE_STEP_MS))
                    .await;
            }
        }
    }

    /// A line the parent passes to the HUD: step `n` of the case's [`SIZES`] and how long it holds.
    fn say(n: usize, words: &str, hold_ms: u64) {
        println!(
            "{}",
            json!({"show": {"n": n, "of": SIZES.len(), "words": words, "hold_s": hold_ms as f64 / 1000.0}})
        );
    }

    /// The survive case's steps for the HUD.
    fn say_fault(n: usize, words: &str, hold_ms: u64) {
        println!(
            "{}",
            json!({"show": {"n": n, "of": 4, "words": words, "hold_s": hold_ms as f64 / 1000.0}})
        );
    }

    /// The `survive` sequence: a lost surface, a suboptimal drawable, a destroyed device, each 500 ms apart (the device
    /// 1 s), with `fill`'s presents read around each; `fixed`'s scene panics on its own.
    async fn survive_run(
        handle: vulpine_gpui_components::gpui::WindowHandle<GateView>,
        caps: Rc<std::cell::RefCell<Value>>,
        shows: bool,
        cx: &mut vulpine_gpui_components::gpui::AsyncApp,
    ) {
        let tell = |n: usize, words: &str, hold_ms: u64| {
            if shows {
                say_fault(n, words, hold_ms);
            }
        };
        let read = |cx: &mut vulpine_gpui_components::gpui::AsyncApp| {
            handle
                .update(cx, |view, _, _| view.fill.stats())
                .ok()
                .unwrap_or_default()
        };
        let ms = Duration::from_millis;
        tell(
            1,
            "Both foxes drawing; the left scene panics on its frame 30",
            900,
        );
        cx.background_executor().timer(ms(900)).await;
        let s0 = read(cx);
        tell(2, "The right surface is lost: it must make a new one", 500);
        let _ = handle.update(cx, |view, _, _| view.fill.inject(Fault::SurfaceLost));
        cx.background_executor().timer(ms(500)).await;
        let s1 = read(cx);
        tell(3, "A stale drawable: it must configure again", 500);
        let _ = handle.update(cx, |view, _, _| view.fill.inject(Fault::Suboptimal));
        cx.background_executor().timer(ms(500)).await;
        let s2 = read(cx);
        tell(
            4,
            "The GPU device is destroyed: it must open a new one",
            1000,
        );
        let _ = handle.update(cx, |view, _, _| view.fill.gpu().device.destroy());
        cx.background_executor().timer(ms(1000)).await;
        let s3 = read(cx);
        let _ = handle.update(cx, |view, _, _| {
            let fixed = view.fixed.stats();
            let row = json!({
                "done": true,
                "survive": {
                    "fixed": {"presents": fixed.presents, "stopped": fixed.stopped},
                    "fill": {
                        "stopped": s3.stopped,
                        "presents": [s0.presents, s1.presents, s2.presents, s3.presents],
                        "after_lost": s1.presents - s0.presents,
                        "recreated": s1.recreated,
                        "after_suboptimal": s2.presents - s1.presents,
                        "dropped": s2.dropped - s1.dropped,
                        "configures_after_suboptimal": s2.configures - s1.configures,
                        "after_device": s3.presents - s2.presents,
                        "device_lost": s3.device_lost,
                        "skipped": s3.skipped,
                        "features": format!("{:?}", s3.features),
                    },
                    "caps": caps.borrow().clone(),
                },
            });
            println!("{row}");
        });
        cx.update(|cx| cx.quit());
    }

    pub fn child(case: &str) {
        let case = case.to_string();
        let anchor = if case == "platform" {
            Anchor::Platform
        } else {
            Anchor::Top
        };
        let shows = show::Mode::get().shows();
        vulpine_gpui_mac_shell::appkit::accessory_application().run(move |cx: &mut App| {
            vulpine_gpui_components::init(cx);
            #[cfg(target_os = "macos")]
            vulpine_gpui_mac_shell::close::install(cx);
            vulpine_gpui_mac_shell::appkit::accessory();
            let (w0, h0) = SIZES[0];
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(80.0), px(80.0)),
                    size: size(px(w0), px(h0)),
                })),
                focus: false,
                show: true,
                ..Default::default()
            };
            let built_case = case.clone();
            let survive = case == "survive";
            let caps_slot = Rc::new(std::cell::RefCell::new(Value::Null));
            let caps_out = caps_slot.clone();
            let opened = cx.open_window(options, move |window, cx| {
                let _ = vulpine_gpui_mac_shell::appkit::window_number(window, true);
                let fail = |e: vulpine_gpui_surface::Surface3dError| -> ! {
                    eprintln!("surface3d child: {e}");
                    std::process::exit(4);
                };
                // The renderer's wish plus a feature this adapter lacks, read from a first device.
                let absent = if survive {
                    absent_feature(&Gpu::for_window(window).unwrap_or_else(|e| fail(e)))
                } else {
                    None
                };
                let wish = if survive {
                    let mut wish = DeviceWish::renderer();
                    wish.features |= absent.unwrap_or_default();
                    wish
                } else {
                    DeviceWish::default()
                };
                let gpu = Arc::new(Gpu::for_window_with(window, &wish).unwrap_or_else(|e| fail(e)));
                if survive {
                    use vulpine_gpui_surface::wgpu::Features as F;
                    *caps_out.borrow_mut() = json!({
                        "asked": format!("{:?}", gpu.caps.asked),
                        "granted": format!("{:?}", gpu.caps.features),
                        "adapter_f16": gpu.adapter.features().contains(F::SHADER_F16),
                        "caps_f16": gpu.caps.has(F::SHADER_F16),
                        "device_f16": gpu.device.features().contains(F::SHADER_F16),
                        "absent": absent.map(|f| format!("{f:?}")),
                        "caps_absent": absent.map(|f| gpu.caps.has(f)),
                        "max_buffer_size": gpu.caps.limits.max_buffer_size,
                    });
                }
                // the show: lighting off on the left, on at the right; the rollback keeps the pulsing clears
                let look_of = |name: &str| {
                    shows.then_some(if name == "fixed" {
                        show::fox::Look::Off
                    } else {
                        show::fox::Look::On
                    })
                };
                let open = |window: &mut Window, name: &str, hue: f64| {
                    let c = built_case.clone();
                    let look = look_of(name);
                    let options = Options {
                        anchor,
                        max_fps: Some(60.0),
                        name: format!("surface3d-{name}"),
                        ..Options::default()
                    };
                    if survive && name == "fixed" {
                        return View3d::open_with(window, gpu.clone(), options, move |gpu, _| {
                            Panicky {
                                inner: Pulse::new(gpu, &c, hue, look),
                                frames: 0,
                            }
                        });
                    }
                    View3d::open_with(window, gpu.clone(), options, move |gpu, _| {
                        Pulse::new(gpu, &c, hue, look)
                    })
                };
                let (fixed, fill) = match (open(window, "fixed", 0.0), open(window, "fill", 1.7)) {
                    (Ok(a), Ok(b)) => (a, b),
                    (Err(e), _) | (_, Err(e)) => {
                        eprintln!("surface3d child: {e}");
                        std::process::exit(4);
                    }
                };
                cx.new(|_| GateView { fixed, fill })
            });
            let handle = match opened {
                Ok(h) => h,
                Err(e) => {
                    eprintln!("surface3d child: open_window: {e}");
                    std::process::exit(4);
                }
            };
            if survive {
                cx.spawn(async move |cx| survive_run(handle, caps_slot, shows, cx).await)
                    .detach();
                return;
            }
            let started = Rc::new(Instant::now());
            // Each view's (presents, seconds) at the first readback: where its steady rate starts.
            let steady_from = Rc::new(std::cell::Cell::new(((0u64, 0.0f64), (0u64, 0.0f64))));
            cx.spawn(async move |cx| {
                for (step, (w, h)) in SIZES.iter().enumerate() {
                    let settle = if step == 0 { 900 } else { 450 };
                    if shows {
                        say(
                            step + 1,
                            &format!(
                                "Holding {}; reading where each picture sits",
                                show::checks::size_pt(f64::from(*w), f64::from(*h))
                            ),
                            settle,
                        );
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(settle))
                        .await;
                    let _ = handle.update(cx, |view, _, _| {
                        if step == 0 {
                            let at = started.elapsed().as_secs_f64();
                            steady_from.set((
                                (view.fixed.stats().presents, at),
                                (view.fill.stats().presents, at),
                            ));
                        }
                        let row = json!({
                            "step": step,
                            "at_ms": epoch_ms(),
                            "size": [w, h],
                            "fixed": readback(view.fixed.alignment()),
                            "fill": readback(view.fill.alignment()),
                        });
                        println!("{row}");
                    });
                    if let Some((nw, nh)) = SIZES.get(step + 1) {
                        if shows {
                            say(
                                step + 2,
                                &format!(
                                    "Gliding to {}",
                                    show::checks::size_pt(f64::from(*nw), f64::from(*nh))
                                ),
                                GLIDE_MS,
                            );
                            glide(&handle, (*w, *h), (*nw, *nh), cx).await;
                        } else {
                            let _ = handle.update(cx, |_, window, _| {
                                window.resize(size(px(*nw), px(*nh)));
                            });
                        }
                    }
                }
                let elapsed = started.elapsed().as_secs_f64();
                let _ = handle.update(cx, |view, _, _| {
                    let row = json!({
                        "done": true,
                        "elapsed_s": (elapsed * 100.0).round() / 100.0,
                        "fixed": report(&view.fixed, elapsed, steady_from.get().0),
                        "fill": report(&view.fill, elapsed, steady_from.get().1),
                    });
                    println!("{row}");
                });
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    }
}

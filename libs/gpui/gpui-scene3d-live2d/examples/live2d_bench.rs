//! The Live2D scene's cost and stills, off screen on a headless Metal device, nothing on screen, nothing heard. For
//! each case, every pass's GPU ms (its own time's median and 95th percentile over the frames read back,
//! `profile_bench::rows`), the scene's draw on the CPU (posing, its own life and the encoding: `Counts::frame_us`,
//! median and 95th percentile) and its posing alone (`Counts::pose_us`), and the model's load ms; then one JSON line.
//! The cases: `still` (the scene: nothing of its own moves, so a frame poses nothing new) and `alive` (the idle motion,
//! blinks, breath and physics, so every frame poses).
//!
//! `cargo run --release --features profile --example live2d_bench -- [--frames N] [--model x.model3.json]
//! [--shots DIR]` (300 frames unless named). Without `--model`, the CC0 fox (`FoxModel::alive`); a model is read in
//! place (never copied) and reported in counts only. `--shots DIR` writes PNG stills of the case's states at
//! 2560 x 1600 px (1280 x 800 at 2x) into DIR: rest before (still), the idle motion under way, physics mid-swing after
//! a head turn, the happy pick (its exp3 where the model has one), and (the fox) the pose3 switch.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;

use vulpine_gpui_scene3d_gltf_vrm::avatar::{Command, Expression, Pick};
use vulpine_gpui_scene3d_live2d::fixture::{FoxModel, PART_MOON, PART_STAR};
use vulpine_gpui_scene3d_live2d::life::OwnMotions;
use vulpine_gpui_scene3d_live2d::moc::{LoadOptions, MocModel};
use vulpine_gpui_scene3d_live2d::model::Model;
use vulpine_gpui_scene3d_live2d::{Framing, Link, Live2d, Staging};
use vulpine_gpui_surface::offscreen::{render, Offscreen};
use vulpine_gpui_surface::profile::{FrameProfile, Profiler};
use vulpine_gpui_surface::{Gpu, FORMAT};

/// The size every case draws at: a showcase stage (840 x 520 pt) at scale 2 (`profile_bench::SIZE`).
const SIZE: (u32, u32) = (1680, 1040);

/// One pass's GPU ms over the frames read back: its path, its own time's median and 95th percentile.
struct Row {
    path: String,
    median_ms: f64,
    p95_ms: f64,
}

/// The rows of `frames`: each pass of the last frame, over every frame that drew it.
fn rows(frames: &[FrameProfile]) -> Vec<Row> {
    let Some(last) = frames.last() else {
        return Vec::new();
    };
    last.passes
        .iter()
        .filter(|p| p.leaf)
        .map(|p| {
            let mut own: Vec<f64> = frames
                .iter()
                .filter_map(|f| f.passes.iter().find(|q| q.path == p.path))
                .map(|q| q.own_ms)
                .collect();
            Row {
                path: p.path.clone(),
                median_ms: quantile(&mut own, 0.5),
                p95_ms: quantile(&mut own, 0.95),
            }
        })
        .collect()
}

/// A model and what reading it cost.
fn model(path: Option<&Path>) -> (Box<dyn Model>, f64) {
    match path {
        Some(p) => {
            let m = MocModel::load(p, LoadOptions::default()).expect("the model reads");
            let ms = m.info.load_ms;
            (Box::new(m), ms)
        }
        None => {
            let start = std::time::Instant::now();
            let m = FoxModel::alive();
            (Box::new(m), start.elapsed().as_secs_f64() * 1e3)
        }
    }
}

fn scene(gpu: &Gpu, path: Option<&Path>, life: OwnMotions) -> (Live2d, Arc<Link>, f64) {
    let (m, load_ms) = model(path);
    let look = Staging {
        framing: Framing::Whole,
        life,
        ..Staging::default()
    };
    let s = Live2d::new(gpu, FORMAT, m, look).expect("the scene");
    let link = s.link();
    (s, link, load_ms)
}

fn quantile(v: &mut [f64], q: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(((v.len().max(1) - 1) as f64 * q).round() as usize)
        .copied()
        .unwrap_or(f64::NAN)
}

fn write_png(dir: &Path, name: &str, gpu: &Gpu, s: &mut Live2d, now: f64) {
    let size = (2560, 1600);
    let p = render(gpu, s, size, 2.0, now).expect("a still");
    let file = dir.join(format!("{name}.png"));
    image::save_buffer(&file, &p.rgba, size.0, size.1, image::ColorType::Rgba8).expect("a png");
    println!("still {}", file.display());
}

/// Draws `s` at 60 fps from `from` to `to` seconds without reading back (the stills' clock).
fn advance(gpu: &Gpu, s: &mut Live2d, from: f64, to: f64) {
    let target = Offscreen::new(gpu, (320, 200));
    let mut now = from;
    while now < to {
        target.draw(gpu, s, now, 1.0);
        now += 1.0 / 60.0;
    }
}

fn shots(gpu: &Gpu, path: Option<&Path>, dir: &Path) {
    std::fs::create_dir_all(dir).expect("the shots folder");
    let (mut s, _, _) = scene(gpu, path, OwnMotions::STILL);
    write_png(dir, "1-rest-still", gpu, &mut s, 0.0);
    let (mut s, _, _) = scene(gpu, path, OwnMotions::default());
    advance(gpu, &mut s, 0.0, 1.0);
    write_png(dir, "2-idle-motion-1s", gpu, &mut s, 1.0);
    let (mut s, link, _) = scene(gpu, path, OwnMotions::REACTIVE);
    advance(gpu, &mut s, 0.0, 0.5);
    let angle = s
        .drives()
        .param(vulpine_gpui_scene3d_live2d::drive::FaceControl::AngleX)
        .map(|i| s.model().params()[i].clone());
    if let Some(p) = angle {
        link.set(&p.id, p.max);
        advance(gpu, &mut s, 0.5, 0.75);
        write_png(dir, "3-physics-swing", gpu, &mut s, 0.75);
    }
    let (mut s, link, _) = scene(gpu, path, OwnMotions::STILL);
    link.command(Command::Pick(Pick {
        expression: Expression::Happy,
        weight: 1.0,
        hold: None,
    }));
    advance(gpu, &mut s, 0.0, 1.5);
    write_png(dir, "4-happy-pick", gpu, &mut s, 1.5);
    if path.is_none() {
        let (mut s, link, _) = scene(gpu, path, OwnMotions::STILL);
        link.set(PART_STAR, 0.0);
        link.set(PART_MOON, 1.0);
        advance(gpu, &mut s, 0.0, 1.0);
        write_png(dir, "5-pose3-moon", gpu, &mut s, 1.0);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let flag = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let frames = flag("--frames")
        .and_then(|n| n.parse().ok())
        .unwrap_or(300usize);
    let path = flag("--model").map(PathBuf::from);
    let gpu = Gpu::headless().expect("a Metal device");
    if let Some(dir) = flag("--shots") {
        shots(&gpu, path.as_deref(), Path::new(&dir));
    }
    let profiler = Profiler::new(&gpu).expect("the device has timestamps");
    let mut json = Vec::new();
    for (name, life) in [
        ("still", OwnMotions::STILL),
        ("alive", OwnMotions::default()),
    ] {
        let (mut s, link, load_ms) = scene(&gpu, path.as_deref(), life);
        let target = Offscreen::new(&gpu, SIZE);
        let (mut profiles, mut frame_us, mut pose_us) = (Vec::new(), Vec::new(), Vec::new());
        for n in 0..frames {
            let now = n as f64 / 60.0;
            let poses = link.counts.poses.load(Relaxed);
            let (_, profile) = target.draw_profiled(&gpu, &mut s, now, 2.0, &profiler);
            profiles.extend(profile);
            frame_us.push(link.counts.frame_us.load(Relaxed) as f64);
            if link.counts.poses.load(Relaxed) > poses {
                pose_us.push(link.counts.pose_us.load(Relaxed) as f64);
            }
        }
        let rows = rows(&profiles);
        let gpu_median: f64 = rows.iter().map(|r| r.median_ms).sum();
        let gpu_p95: f64 = rows.iter().map(|r| r.p95_ms).sum();
        let posed = pose_us.len();
        let (cpu50, cpu95) = (
            quantile(&mut frame_us, 0.5) / 1e3,
            quantile(&mut frame_us, 0.95) / 1e3,
        );
        let (pose50, pose95) = (
            quantile(&mut pose_us, 0.5) / 1e3,
            quantile(&mut pose_us, 0.95) / 1e3,
        );
        println!(
            "\n{name} ({}x{} px, {} of {frames} frames read back, {posed} posed; load {load_ms:.1} ms; {} physics \
             steps)",
            SIZE.0,
            SIZE.1,
            profiles.len(),
            link.counts.physics_steps.load(Relaxed)
        );
        println!("{:<34} {:>10} {:>10}", "pass", "own median", "own p95");
        for r in &rows {
            println!("{:<34} {:>10.3} {:>10.3}", r.path, r.median_ms, r.p95_ms);
        }
        println!("gpu total median {gpu_median:.3} ms, p95 {gpu_p95:.3} ms");
        println!("cpu draw median {cpu50:.3} ms, p95 {cpu95:.3} ms; posing median {pose50:.3} ms, p95 {pose95:.3} ms");
        json.push(serde_json::json!({
            "case": name,
            "size": [SIZE.0, SIZE.1],
            "frames": frames,
            "read_back": profiles.len(),
            "posed": posed,
            "load_ms": load_ms,
            "gpu_median_ms": gpu_median,
            "gpu_p95_ms": gpu_p95,
            "cpu_draw_median_ms": cpu50,
            "cpu_draw_p95_ms": cpu95,
            "pose_median_ms": pose50,
            "pose_p95_ms": pose95,
            "physics_steps": link.counts.physics_steps.load(Relaxed),
            "passes": rows.iter().map(|r| serde_json::json!({
                "pass": r.path, "median_ms": r.median_ms, "p95_ms": r.p95_ms
            })).collect::<Vec<_>>(),
        }));
    }
    println!("{}", serde_json::json!({ "live2d_bench": json }));
}

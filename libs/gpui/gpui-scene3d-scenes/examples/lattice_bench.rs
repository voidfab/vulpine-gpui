//! The thinking lattice's GPU time a frame, full against half resolution.
//!
//! `cargo run --release --example lattice_bench [-- --frames N]` draws the lattice off screen
//! (`vulpine_gpui_scene3d_scenes::lattice::Renderer`, the same passes a window's view encodes, the blit up included at
//! half resolution) on a wgpu device of its own, with no window, one submit a frame waited on, and reads the GPU time
//! the driver accounted to this process over each run: IOAccelerator's `accumulatedGPUTime` by pid
//! (`ioreg -r -c IOAccelerator -l -w 0`), so the numbers sit beside the showcase's. Two sizes:
//!
//! - `showcase`: a showcase stage, 1680 x 1300 px, where a host measured the lattice at 6.31 ms a
//!   frame at full resolution;
//! - `band`: the conversation window's band, 440 x 48 pt at 2x (880 x 96 px).
//!
//! Each size draws each working state ([`lattice::states`] but rest) for N frames (240 unless named) on an advancing
//! clock, at resolution 1.0 and at [`lattice::RESOLUTION`], after 30 warm-up frames. It prints one JSON object: per
//! size and resolution the GPU ms a frame per state and over all three. Nothing is shown, nothing is audible; exit 3
//! when the driver's account cannot be read (BLOCKED, never a number).

use std::process::Command;

use vulpine_gpui_scene3d_scenes::lattice::{self, Drive, LatticeColors, Renderer, RESOLUTION};
use vulpine_gpui_surface::wgpu;

const WARM: u32 = 30;

fn frames_arg() -> u32 {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == "--frames")
        .and_then(|i| args.get(i + 1))
        .and_then(|n| n.parse().ok())
        .unwrap_or(240)
}

/// The GPU ns the driver accounted to `pid` so far: every IOAccelerator user client's `accumulatedGPUTime` whose
/// creator is `pid`.
fn gpu_ns(pid: u32) -> Option<u64> {
    let out = Command::new("/usr/sbin/ioreg")
        .args(["-r", "-c", "IOAccelerator", "-l", "-w", "0"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (mut total, mut seen) = (0u64, false);
    let (mut owner, mut usage) = (None::<u32>, 0u64);
    let mut flush = |owner: Option<u32>, usage: u64| {
        if owner == Some(pid) {
            total += usage;
            seen = true;
        }
    };
    for line in text.lines() {
        if line.contains("+-o ") {
            flush(owner, usage);
            (owner, usage) = (None, 0);
        } else if let Some(rest) = line.split("\"IOUserClientCreator\" = \"pid ").nth(1) {
            owner = rest.split(',').next().and_then(|p| p.trim().parse().ok());
        } else if line.contains("\"accumulatedGPUTime\"=") {
            usage += line
                .split("\"accumulatedGPUTime\"=")
                .skip(1)
                .filter_map(|part| {
                    part.split(['}', ','])
                        .next()
                        .and_then(|n| n.trim().parse::<u64>().ok())
                })
                .sum::<u64>();
        }
    }
    flush(owner, usage);
    seen.then_some(total)
}

/// The GPU ms a frame of `n` frames of `look` (its clock advancing a 60th a second a frame), one submit each.
#[allow(clippy::too_many_arguments)]
fn run(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut Renderer,
    size: (u32, u32),
    look: Drive,
    resolution: f32,
    n: u32,
) -> Option<f64> {
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bench target"),
        size: wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut frame = |i: u32| {
        let at = Drive {
            time: look.time + i as f32 / 60.0,
            ..look
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("bench"),
        });
        renderer.encode(
            device,
            queue,
            &mut encoder,
            &view,
            size,
            2.0,
            &at,
            &LatticeColors::signal(),
            resolution,
        );
        queue.submit([encoder.finish()]);
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
    };
    for i in 0..WARM {
        frame(i);
    }
    let pid = std::process::id();
    let before = gpu_ns(pid)?;
    for i in WARM..WARM + n {
        frame(i);
    }
    let after = gpu_ns(pid)?;
    Some(after.saturating_sub(before) as f64 / 1e6 / f64::from(n))
}

fn main() {
    let n = frames_arg();
    let (device, queue) = match lattice::offscreen_gpu() {
        Ok(gpu) => gpu,
        Err(why) => {
            eprintln!("lattice_bench: BLOCKED: {why}");
            std::process::exit(3);
        }
    };
    let mut renderer = Renderer::new(&device, wgpu::TextureFormat::Bgra8Unorm);
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    let mut sizes = serde_json::Map::new();
    for (name, size) in [("showcase", (1680, 1300)), ("band", (880, 96))] {
        let mut rows = serde_json::Map::new();
        for (word, resolution) in [("full", 1.0), ("half", RESOLUTION)] {
            let mut states = serde_json::Map::new();
            let mut all = Vec::new();
            for (state, look) in lattice::states().into_iter().skip(1) {
                let Some(ms) = run(&device, &queue, &mut renderer, size, look, resolution, n)
                else {
                    eprintln!("lattice_bench: BLOCKED: the driver's GPU time for this process is not readable");
                    std::process::exit(3);
                };
                all.push(ms);
                states.insert(state.into(), serde_json::json!(round(ms)));
            }
            let mean = all.iter().sum::<f64>() / all.len().max(1) as f64;
            rows.insert(
                word.into(),
                serde_json::json!({
                    "gpu_ms_per_frame": round(mean),
                    "states": states,
                    "drawn_px": lattice::low_size(size, resolution),
                }),
            );
        }
        rows.insert("px".into(), serde_json::json!([size.0, size.1]));
        sizes.insert(name.into(), serde_json::Value::Object(rows));
    }
    let report = serde_json::json!({
        "bench": "lattice_bench",
        "frames_per_state": n,
        "warm_up": WARM,
        "method": "IOAccelerator accumulatedGPUTime by pid over N frames, one submit a frame waited on",
        "sizes": sizes,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_default()
    );
}

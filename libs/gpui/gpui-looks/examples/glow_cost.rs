//! The glow's GPU cost per frame, headless on a Metal device with timestamps: the many-line look
//! ([`vulpine_gpui_looks::passes::glow::MANY`], 250 strands) summed into the accumulate target and resolved, cut at
//! white and hue-kept, at a 320 pt panel and a 1440 x 900 pt desktop, both at 2x. Each line: the pass's own GPU ms p50
//! and p90 over the timed frames after a warm-up, and the frame's busy total.
//!
//!     cargo run --release --features profile --example glow_cost -- [--frames 120]

use vulpine_gpui_looks::glow::{GlowResolve, Resolve};
use vulpine_gpui_looks::passes::glow::{GlowControl, GlowPass, Strands, ACCUM_FORMAT, MANY};
use vulpine_gpui_looks::passes::profile::Profiler;
use vulpine_gpui_looks::passes::{wgpu, Gpu, FORMAT};
use vulpine_gpui_surface::offscreen::Offscreen;

const WARM: usize = 30;

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let frames: usize = args
        .iter()
        .position(|a| a == "--frames")
        .and_then(|i| args.get(i + 1))
        .map_or(Ok(120), |v| v.parse())
        .map_err(|_| "--frames N")?;
    let gpu = Gpu::headless_with(&vulpine_gpui_surface::DeviceWish {
        features: wgpu::Features::TIMESTAMP_QUERY,
        ..Default::default()
    })
    .map_err(|e| e.to_string())?;
    let profiler = Profiler::new(&gpu).ok_or("the device has no GPU timestamps")?;
    for (name, size) in [
        ("panel-320@2x", (640, 640)),
        ("desktop-1440x900@2x", (2880, 1800)),
    ] {
        for resolve in [Resolve::Clip, Resolve::Glow(GlowResolve::MAPS)] {
            let strands = Strands::new(&gpu, ACCUM_FORMAT, &MANY);
            let mut pass = GlowPass::new(&gpu, FORMAT, strands, GlowControl::new(resolve));
            let target = Offscreen::new(&gpu, size);
            let (mut sum, mut fold, mut total) = (Vec::new(), Vec::new(), Vec::new());
            let mut drawn = 0;
            while sum.len() < frames && drawn < frames + WARM + 64 {
                let (_, profile) =
                    target.draw_profiled(&gpu, &mut pass, drawn as f64 / 60.0, 2.0, &profiler);
                drawn += 1;
                let Some(p) = profile else { continue };
                if drawn <= WARM {
                    continue;
                }
                if let (Some(s), Some(r)) = (p.pass("glow strands"), p.pass("glow resolve")) {
                    sum.push(s.own_ms);
                    fold.push(r.own_ms);
                    total.push(p.total_ms());
                }
            }
            if sum.is_empty() {
                return Err(format!("{name}: no frame read back a time"));
            }
            println!(
                "glow-cost {name} {}: strands p50 {:.3} p90 {:.3} ms; resolve p50 {:.3} p90 {:.3} ms; frame p50 {:.3} p90 {:.3} ms; samples {} after {WARM} warm-up; accumulate {:.1} MB",
                resolve.id(),
                pct(&mut sum.clone(), 0.5),
                pct(&mut sum, 0.9),
                pct(&mut fold.clone(), 0.5),
                pct(&mut fold, 0.9),
                pct(&mut total.clone(), 0.5),
                pct(&mut total, 0.9),
                total.len(),
                f64::from(size.0) * f64::from(size.1) * 8.0 / 1e6,
            );
        }
    }
    println!("adapter: {}", gpu.adapter.get_info().name);
    Ok(())
}

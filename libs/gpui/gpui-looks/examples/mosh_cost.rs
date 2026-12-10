//! The datamosh hand-over's GPU cost per frame, headless on a Metal device with timestamps: the test card handed over
//! to the same card under the dither look, again and again, at a 320 pt panel, a 1280 x 800 pt window and a 1440 x 900
//! pt desktop, all at 2x. Each line: the motion search's (`mosh me`) and the decode's (`mosh decode`) own GPU ms p50
//! and p90 over the timed frames after a warm-up, and the frame's busy total.
//!
//!     cargo run --release --features profile --example mosh_cost -- [--frames 120]

use vulpine_gpui_looks::dither::Dither;
use vulpine_gpui_looks::mosh::{Mosh, DURATION};
use vulpine_gpui_looks::passes::dither_pass::{DitherControl, DitherPass};
use vulpine_gpui_looks::passes::mosh::{MoshControl, MoshPass};
use vulpine_gpui_looks::passes::profile::Profiler;
use vulpine_gpui_looks::passes::test_card::TestCard;
use vulpine_gpui_looks::passes::{wgpu, Frame, Gpu, Scene3d, Wake, FORMAT};
use vulpine_gpui_surface::offscreen::Offscreen;

const WARM: usize = 30;

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

/// The card plain or under the dither look, as one type.
struct Card(Box<dyn Scene3d>);

impl Scene3d for Card {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        self.0.draw(f)
    }
}

fn card(gpu: &Gpu, dithered: bool) -> Card {
    let plain = TestCard::new(gpu, FORMAT);
    if dithered {
        Card(Box::new(DitherPass::new(
            gpu,
            FORMAT,
            plain,
            DitherControl::new(Some(Dither::new())),
        )))
    } else {
        Card(Box::new(plain))
    }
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
        ("window-1280x800@2x", (2560, 1600)),
        ("desktop-1440x900@2x", (2880, 1800)),
    ] {
        let control = MoshControl::new(Some((Mosh::HANDOVER, DURATION)));
        let mut pass = MoshPass::new(&gpu, FORMAT, card(&gpu, false), control);
        let target = Offscreen::new(&gpu, size);
        let (mut me, mut decode, mut total) = (Vec::new(), Vec::new(), Vec::new());
        let mut drawn = 0;
        let mut dithered = false;
        while me.len() < frames && drawn < frames + WARM + 256 {
            if !pass.running() {
                dithered = !dithered;
                pass.hand_over(card(&gpu, dithered));
            }
            let (_, profile) =
                target.draw_profiled(&gpu, &mut pass, drawn as f64 / 60.0, 2.0, &profiler);
            drawn += 1;
            let Some(p) = profile else { continue };
            if drawn <= WARM {
                continue;
            }
            if let (Some(m), Some(d)) = (p.pass("mosh me"), p.pass("mosh decode")) {
                me.push(m.own_ms);
                decode.push(d.own_ms);
                total.push(p.total_ms());
            }
        }
        if me.is_empty() {
            return Err(format!("{name}: no frame read back a time"));
        }
        let blocks = Mosh::HANDOVER.blocks(size);
        println!(
            "mosh-cost {name}: me p50 {:.3} p90 {:.3} ms; decode p50 {:.3} p90 {:.3} ms; frame p50 {:.3} p90 {:.3} ms; samples {} after {WARM} warm-up; {} x {} blocks, {} candidates of 9 taps",
            pct(&mut me.clone(), 0.5),
            pct(&mut me, 0.9),
            pct(&mut decode.clone(), 0.5),
            pct(&mut decode, 0.9),
            pct(&mut total.clone(), 0.5),
            pct(&mut total, 0.9),
            total.len(),
            blocks.0,
            blocks.1,
            (2 * Mosh::HANDOVER.search + 1).pow(2),
        );
    }
    println!("adapter: {}", gpu.adapter.get_info().name);
    Ok(())
}

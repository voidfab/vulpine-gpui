//! Every style's GPU cost and its picture in each state, headless.
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example style_cost -- \
//!         --out DIR [--frames 120] [--size 256] [--batches 5] [--only ID,ID] [--faces] [--set KEY=V,KEY=V]
//!
//! For each style: its face (`vulpine_gpui_orb_styles::OrbFace`, the one every host steps) is stepped 3 s into each of
//! the four states at 60 Hz (the two signals from a speech-shaped level, never audio), that frame is drawn at `size` x
//! `size` and written as `DIR/<style>-<state>.png`; then the speaking frame is drawn `frames` times in one submission
//! and timed to the device's idle, at `size` and at twice it. The GPU time per frame is that wall time over `frames`
//! (submission overhead amortized, including pass setup). With `--timestamp`, require TIMESTAMP_QUERY
//! and measure isolated passes instead (`--frames 1 --batches 61`). A sequence of passes
//! can overlap on Metal and its mean interval is not the cost of an isolated draw.
//! One JSON line per style goes
//! to stdout and to `DIR/style-cost.jsonl`, and a contact sheet (rows: styles, columns: states) to
//! `DIR/contact-sheet.png`. `--batches N` times N batches (`gpu_ms` is their median, `p95` the batch at that rank, each
//! per frame, so `--frames 10 --batches 40` is 400 frames), and `--only` draws just the styles named. `--per-state`
//! also times each state's own frame at `size` (`states`: each state's word to `[p50, p95]` ms per frame), a cost per
//! state rather than the speaking frame's alone.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

use vulpine_gpui_orb_styles::render::{picture, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::{FaceInputs, OrbFace, OrbState, Phase, Uniforms, STYLES};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png, Gpu};
#[path = "common/style_stamps.rs"]
mod style_stamps;
use style_stamps::Stamps;

const FORMAT: wgpu::TextureFormat = PICTURE_FORMAT;
const HZ: f64 = 60.0;

/// A speech-shaped level `t` seconds in: syllables on a phrase contour (the showcase's scripted sentence's shape).
fn level(t: f64) -> f32 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    let phrase = 0.6 + 0.4 * (t * 0.9).sin().abs();
    (syllable * phrase) as f32
}

fn target(gpu: &Gpu, size: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("style-cost"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

/// Milliseconds per frame at the 50th and 95th percentile of `batches` batches: `frames` draws of `u` in one
/// submission, wall time to device idle or the sum of GPU pass times, over `frames`.
fn cost(
    gpu: &Gpu,
    r: &StyleRenderer,
    u: &Uniforms,
    size: u32,
    frames: u32,
    batches: usize,
) -> Result<(f64, f64), String> {
    let stamps = gpu
        .device
        .features()
        .contains(wgpu::Features::TIMESTAMP_QUERY)
        .then(|| Stamps::new(gpu));
    let (_texture, view) = target(gpu, size);
    let mut u = *u;
    u.set_resolution([size as f32, size as f32]);
    // Warm-up batches for at least half a second (Metal compiles lazily, and the GPU's clock ramps up: after a
    // single warm-up batch of 10 frames the first style reads 3x slow), then `batches` timed batches.
    let batch = || {
        let started = Instant::now();
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        if let Some(s) = &stamps {
            r.draw_timed(&mut encoder, &gpu.queue, &view, &u, Some(s.pass()));
            return s.measure(gpu, encoder);
        }
        for _ in 0..frames {
            r.draw(&mut encoder, &gpu.queue, &view, &u);
        }
        gpu.queue.submit([encoder.finish()]);
        gpu.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        Ok(started.elapsed().as_secs_f64() * 1e3 / f64::from(frames))
    };
    let warm = Instant::now();
    while warm.elapsed().as_secs_f64() < 0.5 {
        batch()?;
    }
    let mut runs: Vec<f64> = (0..batches).map(|_| batch()).collect::<Result<_, _>>()?;
    runs.sort_by(f64::total_cmp);
    let rank = |q: f64| runs[((runs.len() - 1) as f64 * q).round() as usize];
    Ok((rank(0.5), rank(0.95)))
}

/// The Liquid finishes, two rows of six per state, on identical clocks.
fn liquid_sheet(gpu: &Gpu, out: &std::path::Path) -> Result<(), String> {
    use vulpine_gpui_orb_styles::{OrbDriver, Signals, Step, LIQUID, LIQUID_FINISHES};
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FORMAT, &LIQUID);
    let mut pixels = vec![0; 384 * 256 * 4];
    for (index, finish) in LIQUID_FINISHES.iter().enumerate() {
        for (band, state) in [OrbState::Idle, OrbState::Thinking].into_iter().enumerate() {
            let mut driver = OrbDriver::new(&LIQUID, state, 0.);
            finish.apply(driver.overrides_mut());
            let mut request = Step {
                state,
                resolution: [64.; 2],
                reduced_motion: true,
                signals: Signals::default(),
            };
            let mut frame = driver.step(&request, 0.);
            request.reduced_motion = false;
            for i in 1..=120 {
                frame = driver.step(&request, f64::from(i) / HZ);
            }
            let shot = picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &frame.uniforms,
                (64, 64),
            );
            for (y, line) in shot.as_chunks::<{ 64 * 4 }>().0.iter().enumerate() {
                let row = 128 * band + 64 * (index / 6) + y;
                let start = (row * 384 + (index % 6) * 64) * 4;
                pixels[start..start + line.len()].copy_from_slice(line);
            }
        }
    }
    png(&out.join("liquid-finishes.png"), 384, 256, &pixels).map_err(|e| e.to_string())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let out = PathBuf::from(value("--out").ok_or("--out DIR")?);
    let timestamp = args.iter().any(|a| a == "--timestamp");
    let frames: u32 = value("--frames")
        .map_or(Ok(if timestamp { 1 } else { 120 }), |v| v.parse())
        .map_err(|_| "--frames N")?;
    let size: u32 = value("--size")
        .map_or(Ok(256), |v| v.parse())
        .map_err(|_| "--size N")?;
    let batches: usize = value("--batches")
        .map_or(Ok(5), |v| v.parse())
        .map_err(|_| "--batches N")?;
    let per_state = args.iter().any(|a| a == "--per-state");
    let only: Option<Vec<String>> =
        value("--only").map(|v| v.split(',').map(|s| s.trim().to_string()).collect());
    // `--faces` draws the faces (`vulpine_gpui_orb_styles::faces`: the Glyph's LED, SVG and Cast faces) in place of the
    // orbs; a face's id (`scanner/scanner`) is written with a hyphen in its file names.
    let faces = args.iter().any(|a| a == "--faces");
    // `--set key=value,key=value` holds those params of every drawn style at those values in every state (a param's
    // stills, e.g. Orbital's chrome finish).
    let sets: Vec<(String, f32)> = value("--set")
        .map(|v| {
            v.split(',')
                .filter_map(|kv| kv.split_once('='))
                .filter_map(|(k, v)| v.trim().parse().ok().map(|v| (k.trim().to_string(), v)))
                .collect()
        })
        .unwrap_or_default();
    let all: Vec<&'static vulpine_gpui_orb_styles::OrbStyle> = if faces {
        vulpine_gpui_orb_styles::faces::FACES
            .iter()
            .map(|f| f.style)
            .collect()
    } else {
        STYLES.to_vec()
    };
    let styles: Vec<&'static vulpine_gpui_orb_styles::OrbStyle> = all
        .into_iter()
        .filter(|s| only.as_ref().is_none_or(|o| o.iter().any(|id| id == s.id)))
        .collect();
    if styles.is_empty() {
        return Err("--only names no registry style (a face needs --faces)".into());
    }
    if frames == 0 || batches == 0 || size == 0 || !size.is_multiple_of(64) {
        return Err(
            "positive --frames and --batches required; --size must be a positive multiple of 64"
                .into(),
        );
    }
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    if timestamp && frames != 1 {
        return Err(
            "use --frames 1 with --timestamp; increase --batches for independent samples".into(),
        );
    }
    let gpu = if timestamp {
        common::gpu_with(wgpu::Features::TIMESTAMP_QUERY)?
    } else {
        gpu()?
    };
    let clock = if timestamp {
        "timestamp_query"
    } else {
        "submit_to_idle"
    };
    if args.iter().any(|a| a == "--liquid-sheet") {
        liquid_sheet(&gpu, &out)?;
    }
    let mut jsonl = fs::File::create(out.join("style-cost.jsonl")).map_err(|e| e.to_string())?;
    let (cols, rows) = (OrbState::ALL.len() as u32, styles.len() as u32);
    let mut sheet = vec![0u8; (cols * size * rows * size * 4) as usize];
    for (row, style) in styles.iter().copied().enumerate() {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, FORMAT, style);
        // The face every host steps (the classic disc on its port of the Glyph's drive, any other style on the
        // registry's driver), so these pictures and the stills packed from them are what a window draws.
        let mut inputs = FaceInputs {
            style,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&inputs, 0.0);
        let mut now = 0.0;
        let mut speaking = Uniforms::default();
        let mut states = Vec::new();
        for (col, state) in OrbState::ALL.into_iter().enumerate() {
            let mut u = Uniforms::default();
            for _ in 0..(3.0 * HZ) as usize {
                now += 1.0 / HZ;
                let voice = f64::from(level(now));
                (inputs.phase, inputs.input, inputs.output) = match state {
                    OrbState::Idle => (Phase::Idle, 0.0, 0.0),
                    OrbState::Listening => (Phase::Listening, voice, 0.0),
                    OrbState::Thinking => (Phase::Thinking, 0.0, 0.0),
                    OrbState::Speaking => (Phase::Speaking, 0.0, voice),
                };
                u = face.step(&inputs, now, [size as f32, size as f32]).uniforms;
                for (key, v) in &sets {
                    if let Some(i) = style.params.iter().position(|p| p.key == key.as_str()) {
                        u.set_param(i, *v);
                    }
                }
            }
            if state == OrbState::Speaking {
                speaking = u;
            }
            if per_state {
                let (p50, p95) = cost(&gpu, &renderer, &u, size, frames, batches)?;
                states.push(format!("\"{}\":[{p50:.4},{p95:.4}]", state.word()));
            }
            let rgba = picture(&gpu.device, &gpu.queue, &renderer, &u, (size, size));
            png(
                &out.join(format!(
                    "{}-{}.png",
                    style.id.replace('/', "-"),
                    state.word()
                )),
                size,
                size,
                &rgba,
            )
            .map_err(|e| e.to_string())?;
            for y in 0..size {
                let src = (y * size * 4) as usize;
                let dst =
                    (((row as u32 * size + y) * cols * size + col as u32 * size) * 4) as usize;
                sheet[dst..dst + (size * 4) as usize]
                    .copy_from_slice(&rgba[src..src + (size * 4) as usize]);
            }
        }
        let (ms, p95) = cost(&gpu, &renderer, &speaking, size, frames, batches)?;
        let (ms2, p95_2) = cost(&gpu, &renderer, &speaking, size * 2, frames, batches)?;
        let line = format!(
            "{{\"style\":\"{}\",\"adapter\":\"{}\",\"clock\":\"{clock}\",\"frames\":{frames},\"batches\":{batches},\"size\":{size},\"gpu_ms\":{ms:.4},\"p95\":{p95:.4},\"size2\":{},\"gpu_ms2\":{ms2:.4},\"p95_2\":{p95_2:.4},\"states\":{{{}}}}}",
            style.id,
            gpu.adapter,
            size * 2,
            states.join(",")
        );
        println!("{line}");
        writeln!(jsonl, "{line}").map_err(|e| e.to_string())?;
    }
    png(
        &out.join("contact-sheet.png"),
        cols * size,
        rows * size,
        &sheet,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

//! The Iris's reel: the Iris waking through the hex iris shutter, each voice state, the speaking pulse on a replayed
//! level, and sleep, drawn headless on a fixed 60 Hz clock exactly as a host composes them (the face's style, then the
//! shutter over it, `render::picture_with`); then each state's GPU time per frame and the frames a host draws at rest.
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example iris_reel -- \
//!         --out DIR [--size 640] [--bench 360] [--bench-size 320]
//!
//! Writes `DIR/frames/NNNN.png` (every frame, over the showcase's near-black ground, for a clip), `DIR/strip-<part>.png`
//! (six frames of each part side by side), `DIR/strips.png` (every strip, one part a row), `DIR/reel.jsonl` (one line
//! per frame: time, part, whether face and shutter rest) and `DIR/bench.jsonl` (per state: GPU ms per frame p50/p95
//! over `--bench` frames at `--bench-size` and twice it, the face and shutter's CPU step, the frames drawn at rest).
//! No audio: the levels are a scripted speech envelope (syllables on a phrase contour), never a microphone.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

use vulpine_gpui_orb_styles::face::{FaceInputs, Phase};
use vulpine_gpui_orb_styles::render::{picture_with, ShutterPass, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::shutter::ShutterUniforms;
use vulpine_gpui_orb_styles::{HexShutter, OrbFace, Uniforms, IRIS};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png, Gpu};

const HZ: f64 = 60.0;
/// The ground the frames are shown on (the showcase's page).
const GROUND: [f32; 3] = [
    0x05 as f32 / 255.0,
    0x07 as f32 / 255.0,
    0x0d as f32 / 255.0,
];

/// A speech-shaped level `t` seconds in: syllables (about 4.3 a second) on a phrase contour, with a breath gap.
fn level(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    let phrase = 0.6 + 0.4 * (t * 0.9).sin().abs();
    let gap = if (t % 2.2) > 1.9 { 0.05 } else { 1.0 };
    syllable * phrase * gap
}

/// One part of the reel: a name, its length, the phase, the mic switch, whether the shutter is open.
struct Part {
    name: &'static str,
    seconds: f64,
    phase: Phase,
    audio: bool,
    awake: bool,
}

const PARTS: [Part; 8] = [
    Part {
        name: "asleep",
        seconds: 0.4,
        phase: Phase::Idle,
        audio: false,
        awake: false,
    },
    Part {
        name: "wake",
        seconds: 1.4,
        phase: Phase::Idle,
        audio: true,
        awake: true,
    },
    Part {
        name: "listening",
        seconds: 2.2,
        phase: Phase::Listening,
        audio: true,
        awake: true,
    },
    Part {
        name: "thinking",
        seconds: 2.4,
        phase: Phase::Thinking,
        audio: true,
        awake: true,
    },
    Part {
        name: "speaking",
        seconds: 3.0,
        phase: Phase::Speaking,
        audio: true,
        awake: true,
    },
    Part {
        name: "idle",
        seconds: 1.4,
        phase: Phase::Idle,
        audio: true,
        awake: true,
    },
    Part {
        name: "sleep",
        seconds: 1.2,
        phase: Phase::Idle,
        audio: false,
        awake: false,
    },
    Part {
        name: "rest",
        seconds: 0.4,
        phase: Phase::Idle,
        audio: false,
        awake: false,
    },
];

/// The part `t` seconds into the reel, and how far into it.
fn part_at(t: f64) -> (usize, f64) {
    let mut start = 0.0;
    for (i, p) in PARTS.iter().enumerate() {
        if t < start + p.seconds {
            return (i, t - start);
        }
        start += p.seconds;
    }
    (PARTS.len() - 1, t - start)
}

fn inputs(part: &Part, into: f64) -> FaceInputs {
    let voice = level(into);
    let (input, output) = match part.phase {
        Phase::Listening | Phase::Armed => (voice * 0.8, 0.0),
        Phase::Speaking => (0.0, voice),
        Phase::Idle | Phase::Thinking => (0.0, 0.0),
    };
    FaceInputs {
        phase: part.phase,
        audio_enabled: part.audio,
        input,
        output,
        style: IRIS,
        ..FaceInputs::default()
    }
}

/// A host: the face and the shutter stepped side by side, the wake handed to the face.
struct Host {
    face: OrbFace,
    shutter: HexShutter,
}

impl Host {
    fn new(part: &Part) -> Host {
        Host {
            face: OrbFace::new(&inputs(part, 0.0), 0.0),
            shutter: HexShutter::for_style(IRIS, part.awake),
        }
    }

    /// One frame: the face's block, the shutter's (when it draws), and whether both rest.
    fn step(
        &mut self,
        part: &Part,
        into: f64,
        now: f64,
        res: [f32; 2],
    ) -> (Uniforms, Option<ShutterUniforms>, bool) {
        if self.shutter.set_awake(part.awake, now, false) {
            self.face.wake(now, self.shutter.reflex_delay());
        }
        let out = self.face.step(&inputs(part, into), now, res);
        let sh = self.shutter.frame(now, res);
        (
            out.uniforms,
            sh.draw.then_some(sh.uniforms),
            out.settled && sh.settled,
        )
    }
}

/// Premultiplied RGBA over the ground, opaque.
fn on_ground(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks(4)
        .flat_map(|p| {
            let a = f32::from(p[3]) / 255.0;
            let c = |i: usize| {
                let v = f32::from(p[i]) / 255.0 + GROUND[i] * (1.0 - a);
                (v.clamp(0.0, 1.0) * 255.0).round() as u8
            };
            [c(0), c(1), c(2), 255]
        })
        .collect()
}

/// A square RGBA picture at half its side (each pixel the mean of four).
fn half(rgba: &[u8], side: u32) -> Vec<u8> {
    let h = side / 2;
    let mut out = Vec::with_capacity((h * h * 4) as usize);
    for y in 0..h {
        for x in 0..h {
            for c in 0..4 {
                let at = |dx: u32, dy: u32| ((2 * y + dy) * side + 2 * x + dx) as usize * 4 + c;
                let sum: u32 = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)]
                    .iter()
                    .map(|a| u32::from(rgba[*a]))
                    .sum();
                out.push((sum / 4) as u8);
            }
        }
    }
    out
}

/// `tiles` square pictures of side `side` in a row.
fn row(tiles: &[Vec<u8>], side: u32) -> Vec<u8> {
    let w = side as usize * tiles.len();
    let mut out = vec![0u8; w * side as usize * 4];
    for (i, t) in tiles.iter().enumerate() {
        for y in 0..side as usize {
            let src = y * side as usize * 4;
            let dst = (y * w + i * side as usize) * 4;
            out[dst..dst + side as usize * 4].copy_from_slice(&t[src..src + side as usize * 4]);
        }
    }
    out
}

fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

/// GPU ms of one frame: the style and the shutter (when drawn) into `view`, submitted, waited for.
fn time_frame(
    gpu: &Gpu,
    renderer: &StyleRenderer,
    pass: &ShutterPass,
    view: &wgpu::TextureView,
    u: &Uniforms,
    sh: Option<&ShutterUniforms>,
) -> f64 {
    let started = Instant::now();
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    renderer.draw(&mut encoder, &gpu.queue, view, u);
    if let Some(sh) = sh {
        pass.draw(&mut encoder, &gpu.queue, view, sh);
    }
    gpu.queue.submit([encoder.finish()]);
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    started.elapsed().as_secs_f64() * 1e3
}

fn target(gpu: &Gpu, side: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("iris-reel"),
        size: wgpu::Extent3d {
            width: side,
            height: side,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: PICTURE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

/// One state's frame times: `frames` live frames of `part` (a wake or a sleep replayed from its start every time it
/// rests), each timed alone; the CPU step of face and shutter; then the frames a host draws in 5 s once it rests.
fn bench(
    gpu: &Gpu,
    renderer: &StyleRenderer,
    pass: &ShutterPass,
    part: &Part,
    from: &Part,
    frames: usize,
    side: u32,
) -> String {
    let (_texture, view) = target(gpu, side);
    let res = [side as f32, side as f32];
    let mut gpu_ms = Vec::with_capacity(frames);
    let mut cpu_ms = Vec::with_capacity(frames);
    let mut host = Host::new(from);
    let mut now = 1.0;
    host.step(from, 0.0, now, res);
    let mut began = now;
    let mut drawn_moving = 0usize;
    for _ in 0..frames {
        now += 1.0 / HZ;
        let started = Instant::now();
        let (u, sh, rested) = host.step(part, now - began, now, res);
        cpu_ms.push(started.elapsed().as_secs_f64() * 1e3);
        gpu_ms.push(time_frame(gpu, renderer, pass, &view, &u, sh.as_ref()));
        drawn_moving += 1;
        if rested && part.awake != from.awake {
            // A transition replays from its start.
            host = Host::new(from);
            host.step(from, 0.0, now, res);
            began = now;
        }
    }
    // At rest: settle, then 5 s of a host that draws only while the face or the shutter moves.
    let mut rested = false;
    for _ in 0..(10.0 * HZ) as usize {
        now += 1.0 / HZ;
        rested = host.step(part, now - began, now, res).2;
        if rested {
            break;
        }
    }
    let mut at_rest = 0usize;
    if rested {
        for _ in 0..(5.0 * HZ) as usize {
            now += 1.0 / HZ;
            // Nothing changed: a host asks for no frame, and the face would answer at rest if asked.
            let (_, _, still) = host.step(part, now - began, now, res);
            if !still {
                at_rest += 1;
            }
        }
    }
    gpu_ms.sort_by(f64::total_cmp);
    cpu_ms.sort_by(f64::total_cmp);
    format!(
        "{{\"state\":\"{}\",\"adapter\":\"{}\",\"side\":{side},\"frames\":{drawn_moving},\"gpu_ms_p50\":{:.4},\"gpu_ms_p95\":{:.4},\"cpu_step_ms_p50\":{:.4},\"cpu_step_ms_p95\":{:.4},\"rests\":{rested},\"frames_at_rest_5s\":{at_rest}}}",
        part.name,
        gpu.adapter,
        percentile(&gpu_ms, 0.5),
        percentile(&gpu_ms, 0.95),
        percentile(&cpu_ms, 0.5),
        percentile(&cpu_ms, 0.95),
    )
}

fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    png(path, w, h, rgba).map_err(|e| format!("{}: {e}", path.display()))
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let number = |name: &str, default: u32| -> Result<u32, String> {
        value(name).map_or(Ok(default), |v| v.parse().map_err(|_| format!("{name} N")))
    };
    let out = PathBuf::from(value("--out").ok_or("--out DIR")?);
    let side = number("--size", 640)?;
    let frames = number("--bench", 360)? as usize;
    let bench_side = number("--bench-size", 320)?;
    fs::create_dir_all(out.join("frames")).map_err(|e| e.to_string())?;
    let gpu = gpu()?;
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, IRIS);
    let pass = ShutterPass::new(&gpu.device, PICTURE_FORMAT);

    // The reel, and six frames of each part kept at half size for its strip.
    let total: f64 = PARTS.iter().map(|p| p.seconds).sum();
    let count = (total * HZ).round() as usize;
    let res = [side as f32, side as f32];
    let mut by_part: Vec<Vec<usize>> = vec![Vec::new(); PARTS.len()];
    for k in 0..count {
        by_part[part_at(k as f64 / HZ).0].push(k);
    }
    let picks: Vec<Vec<usize>> = by_part
        .iter()
        .map(|ks| {
            if ks.is_empty() {
                Vec::new()
            } else {
                (0..6).map(|j| ks[(ks.len() - 1) * j / 5]).collect()
            }
        })
        .collect();
    let thumb = side / 2;
    let mut tiles: Vec<Vec<Vec<u8>>> = vec![Vec::new(); PARTS.len()];
    let mut host = Host::new(&PARTS[0]);
    let mut log = fs::File::create(out.join("reel.jsonl")).map_err(|e| e.to_string())?;
    for k in 0..count {
        let now = k as f64 / HZ;
        let (i, into) = part_at(now);
        let (u, sh, rested) = host.step(&PARTS[i], into, now, res);
        let rgba = on_ground(&picture_with(
            &gpu.device,
            &gpu.queue,
            &renderer,
            &u,
            sh.as_ref().map(|s| (&pass, s)),
            (side, side),
        ));
        write_png(
            &out.join("frames").join(format!("{k:04}.png")),
            side,
            side,
            &rgba,
        )?;
        for _ in picks[i].iter().filter(|p| **p == k) {
            tiles[i].push(half(&rgba, side));
        }
        writeln!(
            log,
            "{{\"frame\":{k},\"t\":{now:.4},\"part\":\"{}\",\"shutter\":{},\"rests\":{rested}}}",
            PARTS[i].name,
            sh.is_some()
        )
        .map_err(|e| e.to_string())?;
    }
    let mut sheet = Vec::new();
    let mut rows = 0;
    for (i, part) in PARTS.iter().enumerate() {
        if tiles[i].is_empty() {
            continue;
        }
        let strip = row(&tiles[i], thumb);
        write_png(
            &out.join(format!("strip-{}.png", part.name)),
            thumb * tiles[i].len() as u32,
            thumb,
            &strip,
        )?;
        sheet.extend(strip);
        rows += 1;
    }
    write_png(&out.join("strips.png"), thumb * 6, thumb * rows, &sheet)?;

    // The bench: each state live, then at rest.
    let mut jsonl = fs::File::create(out.join("bench.jsonl")).map_err(|e| e.to_string())?;
    let awake_idle = &PARTS[5];
    let cases: [(&Part, &Part); 6] = [
        (&PARTS[1], &PARTS[0]),
        (&PARTS[2], awake_idle),
        (&PARTS[3], awake_idle),
        (&PARTS[4], awake_idle),
        (&PARTS[5], &PARTS[4]),
        (&PARTS[6], awake_idle),
    ];
    for s in [bench_side, bench_side * 2] {
        for (part, from) in cases {
            let line = bench(&gpu, &renderer, &pass, part, from, frames, s);
            println!("{line}");
            writeln!(jsonl, "{line}").map_err(|e| e.to_string())?;
        }
    }
    println!(
        "{count} frames, {} parts, out {}",
        PARTS.len(),
        out.display()
    );
    Ok(())
}

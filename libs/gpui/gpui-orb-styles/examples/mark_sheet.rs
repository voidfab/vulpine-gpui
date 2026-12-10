//! The marks' stills and reel, headless on wgpu:
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example mark_sheet -- \
//!         --out DIR [--reel]
//!
//! Writes `DIR/mark-<form>-<state>-<points>.png` (the ring and the gem, each state's still, at 96 and 24 points, 2x,
//! premultiplied over the Admin's dark ground), `DIR/mark-sheet.png` (rows: form and size, columns: states) and one
//! JSON line per size with the GPU time a frame (`DIR/mark-cost.jsonl`), and `DIR/still-<form>-<state>.png`, each state's
//! still at 24 points 2x (48 px) in straight alpha, what `vulpine_gpui_orb_styles::marks::still_png` packs (`stills/marks/`). `--reel` also films a gem at 96 points through
//! a turn (idle, thinking, speaking on a speech-shaped level, done, idle) at 60 fps into `DIR/reel/frame-%05d.png`, for
//! an encoder; the reel ends once the driver asks for no frame.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use vulpine_gpui_orb_styles::marks::{mark, Mark, MarkDriver, MarkPhase, MarkState, MARK_STYLE};
use vulpine_gpui_orb_styles::render::{picture, StyleRenderer, PICTURE_FORMAT};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png};

/// The Admin's dark ground the stills are shown over.
const GROUND: [u8; 3] = [0x0b, 0x0d, 0x12];

/// Premultiplied to straight alpha.
fn straight(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = u16::from(p[3]);
            let un = |c: u8| {
                if a == 0 {
                    0
                } else {
                    (u16::from(c) * 255 / a).min(255) as u8
                }
            };
            [un(p[0]), un(p[1]), un(p[2]), p[3]]
        })
        .collect()
}

fn over_ground(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let a = u16::from(p[3]);
            let mix = |c: u8, g: u8| (u16::from(c) + u16::from(g) * (255 - a) / 255).min(255) as u8;
            [
                mix(p[0], GROUND[0]),
                mix(p[1], GROUND[1]),
                mix(p[2], GROUND[2]),
                255,
            ]
        })
        .collect()
}

/// A speech-shaped level (syllables on a phrase), never audio.
fn level(t: f32) -> f32 {
    let syllable = 0.5 - 0.5 * (t * std::f32::consts::TAU * 4.3).cos();
    syllable * (0.6 + 0.4 * (t * 0.9).sin().abs())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args
        .iter()
        .position(|a| a == "--out")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .ok_or("--out DIR")?;
    let reel = args.iter().any(|a| a == "--reel");
    fs::create_dir_all(&out)?;
    let gpu = gpu()?;
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, &MARK_STYLE);
    let scale = 2.0_f32;
    let mut rows: Vec<(u32, Vec<Vec<u8>>)> = Vec::new();
    let mut costs = String::new();
    for which in [Mark::Gem, Mark::Ring] {
        for points in [96.0_f32, 24.0] {
            let px = (points * scale) as u32;
            let mut row = Vec::new();
            for phase in MarkPhase::ALL {
                let st = MarkState::still(which, phase);
                let u = mark(which, points, scale, &st).ok_or("not drawn")?;
                let raw = picture(&gpu.device, &gpu.queue, &renderer, &u, (px, px));
                if points == 24.0 {
                    png(
                        &out.join(format!("still-{}-{}.png", which.word(), phase.word())),
                        px,
                        px,
                        &straight(&raw),
                    )?;
                }
                let rgba = over_ground(&raw);
                png(
                    &out.join(format!(
                        "mark-{}-{}-{}.png",
                        which.word(),
                        phase.word(),
                        points as u32
                    )),
                    px,
                    px,
                    &rgba,
                )?;
                row.push(rgba);
            }
            // the GPU time a frame: 20 frames of the speaking still, wall time to idle
            let st = MarkState::still(which, MarkPhase::Speaking);
            let u = mark(which, points, scale, &st).ok_or("not drawn")?;
            let start = Instant::now();
            for _ in 0..20 {
                let _ = picture(&gpu.device, &gpu.queue, &renderer, &u, (px, px));
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0 / 20.0;
            costs.push_str(&format!(
                "{{\"form\":\"{}\",\"points\":{},\"px\":{px},\"ms_with_readback\":{ms:.3}}}\n",
                which.word(),
                points as u32
            ));
            rows.push((px, row));
        }
    }
    fs::write(out.join("mark-cost.jsonl"), &costs)?;
    print!("{costs}");
    // the sheet: each row's four states side by side, rows stacked, each cell padded to the widest
    let cell = rows.iter().map(|(px, _)| *px).max().unwrap_or(1);
    let (w, h) = (cell * 4, cell * rows.len() as u32);
    let mut sheet = vec![0u8; (w * h * 4) as usize];
    for px in sheet.as_chunks_mut::<4>().0 {
        *px = [GROUND[0], GROUND[1], GROUND[2], 255];
    }
    for (r, (px, row)) in rows.iter().enumerate() {
        for (c, rgba) in row.iter().enumerate() {
            let (x0, y0) = (
                c as u32 * cell + (cell - px) / 2,
                r as u32 * cell + (cell - px) / 2,
            );
            for y in 0..*px {
                for x in 0..*px {
                    let from = ((y * px + x) * 4) as usize;
                    let to = (((y0 + y) * w + x0 + x) * 4) as usize;
                    sheet[to..to + 4].copy_from_slice(&rgba[from..from + 4]);
                }
            }
        }
    }
    png(&out.join("mark-sheet.png"), w, h, &sheet)?;
    if reel {
        let dir = out.join("reel");
        fs::create_dir_all(&dir)?;
        let mut driver = MarkDriver::new(Mark::Gem);
        let script = [
            (0.5, MarkPhase::Idle),
            (2.0, MarkPhase::Thinking),
            (3.0, MarkPhase::Speaking),
            (1.6, MarkPhase::Done),
            (4.0, MarkPhase::Idle),
        ];
        let (points, dt) = (96.0_f32, 1.0 / 60.0_f32);
        let px = (points * scale) as u32;
        let mut frame = 0u32;
        let mut t = 0.0_f32;
        for (seconds, phase) in script {
            driver.set(phase);
            let steps = (seconds / dt).round() as u32;
            for k in 0..steps {
                driver.step(dt, level(t));
                t += dt;
                let u =
                    mark(Mark::Gem, points, scale, &driver.state([0.0; 4])).ok_or("not drawn")?;
                let rgba = over_ground(&picture(&gpu.device, &gpu.queue, &renderer, &u, (px, px)));
                png(&dir.join(format!("frame-{frame:05}.png")), px, px, &rgba)?;
                frame += 1;
                // the last idle segment ends once the mark rests
                if phase == MarkPhase::Idle && k > 0 && !driver.needs_frame() && t > 1.0 {
                    break;
                }
            }
        }
        println!("reel: {frame} frames at 60 fps, {px} px");
    }
    Ok(())
}

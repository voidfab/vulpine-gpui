//! The beckon's pictures: "Fox raises a hand", stepped through the face every host steps
//! (`vulpine_gpui_orb_styles::OrbFace`) on a fixed 60 Hz clock and drawn headless, as a contact sheet.
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example beckon_strip -- \
//!         --out DIR [--style classic,dither,...] [--size 120]
//!
//! One row per style and mode: the face resting at idle, then the cue at the seconds in [`AT`], then the face settled.
//! The first row of each style is the cue with motion (two nods); the second is Reduce Motion (the attentive pose held
//! still, no pulse). A third row, per style, is the face LISTENING for the same seconds, so the cue can be read apart
//! from it. The frames are drawn over a dark ground so the transparent orb reads; `DIR/beckon-strip.png` is the sheet
//! and `DIR/beckon-strip.json` names the rows and the seconds. No audio, no window.

use std::fs;
use std::path::PathBuf;

use vulpine_gpui_orb_styles::render::{picture, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::{find, FaceInputs, OrbFace, Phase};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png};

/// Seconds after the ask the cue is drawn at (the last is past the cue, settled).
const AT: [f64; 7] = [0.0, 0.15, 0.3, 0.5, 0.85, 1.1, 2.6];
const DT: f64 = 1.0 / 60.0;
const GROUND: [u8; 3] = [0x1b, 0x1d, 0x24];

/// A premultiplied RGBA frame over the ground, as opaque RGBA.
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

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let out = PathBuf::from(value("--out").ok_or("--out DIR")?);
    let ids = value("--style").unwrap_or_else(|| "classic".into());
    let size: u32 = value("--size")
        .map_or(Ok(120), |v| v.parse())
        .map_err(|_| "--size N")?;
    if size == 0 || size > 512 {
        return Err("--size 1 to 512".into());
    }
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let gpu = gpu()?;
    let res = [size as f32, size as f32];
    let side = size as usize;
    let cols = AT.len() + 1;
    let mut rows: Vec<(String, Vec<Vec<u8>>)> = Vec::new();
    for id in ids.split(',') {
        let style = find(id).ok_or_else(|| format!("no style {id}"))?;
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        for (mode, reduced, phase, ask) in [
            ("beckon", false, Phase::Idle, true),
            ("beckon-still", true, Phase::Idle, true),
            ("listening", false, Phase::Listening, false),
        ] {
            let rest = FaceInputs {
                style,
                reduced_motion: reduced,
                phase,
                input: if phase == Phase::Listening { 0.45 } else { 0.0 },
                ..FaceInputs::default()
            };
            let mut face = OrbFace::new(&rest, 0.0);
            let mut now = 0.0;
            let step = |face: &mut OrbFace, inputs: &FaceInputs, until: f64, now: &mut f64| {
                while *now < until {
                    *now += DT;
                    face.step(inputs, *now, res);
                }
            };
            step(&mut face, &rest, 1.0, &mut now);
            let draw = |face: &mut OrbFace, inputs: &FaceInputs, now: f64| {
                let u = face.step(inputs, now, res).uniforms;
                over_ground(&picture(
                    &gpu.device,
                    &gpu.queue,
                    &renderer,
                    &u,
                    (size, size),
                ))
            };
            let mut frames = vec![draw(&mut face, &rest, now + DT)];
            let asked = FaceInputs {
                beckon: u64::from(ask),
                ..rest
            };
            let from = now;
            for at in AT {
                step(&mut face, &asked, from + at, &mut now);
                frames.push(draw(&mut face, &asked, now + DT));
            }
            rows.push((format!("{} {mode}", style.id), frames));
        }
    }
    let (w, h) = (cols * side, rows.len() * side);
    let mut sheet = vec![0u8; w * h * 4];
    for (r, (_, frames)) in rows.iter().enumerate() {
        for (c, frame) in frames.iter().enumerate() {
            for y in 0..side {
                let dst = ((r * side + y) * w + c * side) * 4;
                sheet[dst..dst + side * 4]
                    .copy_from_slice(&frame[y * side * 4..(y + 1) * side * 4]);
            }
        }
    }
    png(&out.join("beckon-strip.png"), w as u32, h as u32, &sheet).map_err(|e| e.to_string())?;
    let names: Vec<&str> = rows.iter().map(|(n, _)| n.as_str()).collect();
    fs::write(
        out.join("beckon-strip.json"),
        format!(
            "{{\"rows\":{names:?},\"columns\":[\"rest\",{}],\"size\":{size},\"adapter\":{:?}}}\n",
            AT.map(|a| format!("\"{a}s\"")).join(","),
            gpu.adapter
        ),
    )
    .map_err(|e| e.to_string())?;
    println!("{}", out.join("beckon-strip.png").display());
    Ok(())
}

//! Looks side by side in a quiet room, a film to judge by eye: each look from rest at idle into listening with
//! the mic on and nobody talking (the mic level 0), stepped through the face every host steps
//! (`vulpine_gpui_orb_styles::OrbFace`) on a fixed clock and drawn headless, the looks laid out in a grid over the
//! capture kit's ground.
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example quiet_room -- \
//!         --styles ID,ID,... --out DIR [--size 200] [--cols 2] [--seconds 10] [--fps 30]

use std::fs;
use std::path::PathBuf;

use vulpine_gpui_orb_styles::render::{picture, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::{find, FaceInputs, OrbFace, OrbStyle, Phase};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png};

/// The films' ground, #0b0d12.
const GROUND: [u8; 3] = [0x0b, 0x0d, 0x12];

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let number = |name: &str, default: f64| -> Result<f64, String> {
        value(name).map_or(Ok(default), |v| v.parse().map_err(|_| format!("{name} N")))
    };
    let styles: Vec<&'static OrbStyle> = value("--styles")
        .ok_or("--styles ID,ID,...")?
        .split(',')
        .map(|id| find(id.trim()).ok_or_else(|| format!("no style {id}")))
        .collect::<Result<_, _>>()?;
    let out = PathBuf::from(value("--out").ok_or("--out DIR")?);
    let size = number("--size", 200.0)? as u32;
    let cols = (number("--cols", 2.0)? as usize).clamp(1, styles.len().max(1));
    let seconds = number("--seconds", 10.0)?;
    let fps = number("--fps", 30.0)?;
    if size == 0 || size > 1024 || !(1.0..=60.0).contains(&fps) || !(0.5..=60.0).contains(&seconds)
    {
        return Err("--size 1 to 1024, --fps 1 to 60, --seconds 0.5 to 60".into());
    }
    let rows = styles.len().div_ceil(cols);
    let (width, height) = (size * cols as u32, size * rows as u32);
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let gpu = gpu()?;
    let res = [size as f32; 2];
    let mut faces: Vec<(StyleRenderer, OrbFace, FaceInputs)> = styles
        .iter()
        .map(|&style| {
            let idle = FaceInputs {
                style,
                phase: Phase::Idle,
                audio_enabled: true,
                ..FaceInputs::default()
            };
            let mut face = OrbFace::new(&idle, 0.0);
            // a second at rest first, as the window shows it before the session opens
            for k in 1..=60 {
                face.step(&idle, f64::from(k) / 60.0, res);
            }
            let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
            (
                renderer,
                face,
                FaceInputs {
                    phase: Phase::Listening,
                    ..idle
                },
            )
        })
        .collect();
    let count = (seconds * fps).round() as usize;
    for frame in 0..count {
        let now = 1.0 + (frame + 1) as f64 / fps;
        let mut grid: Vec<u8> = GROUND
            .iter()
            .copied()
            .chain([255])
            .cycle()
            .take((width * height * 4) as usize)
            .collect();
        for (i, (renderer, face, quiet)) in faces.iter_mut().enumerate() {
            let u = face.step(quiet, now, res).uniforms;
            let rgba = picture(&gpu.device, &gpu.queue, renderer, &u, (size, size));
            let (x0, y0) = ((i % cols) as u32 * size, (i / cols) as u32 * size);
            for y in 0..size {
                for x in 0..size {
                    let s = ((y * size + x) * 4) as usize;
                    let d = (((y0 + y) * width + x0 + x) * 4) as usize;
                    let a = u32::from(rgba[s + 3]);
                    // premultiplied over the ground
                    for c in 0..3 {
                        let over = u32::from(rgba[s + c]) + u32::from(GROUND[c]) * (255 - a) / 255;
                        grid[d + c] = over.min(255) as u8;
                    }
                }
            }
        }
        png(
            &out.join(format!("frame-{frame:05}.png")),
            width,
            height,
            &grid,
        )
        .map_err(|e| e.to_string())?;
    }
    let ids: Vec<String> = styles.iter().map(|s| format!("\"{}\"", s.id)).collect();
    fs::write(
        out.join("reel.json"),
        format!(
            "{{\"fps\":{fps},\"width\":{width},\"height\":{height},\"frames\":{count},\"looks\":[{}],\"cols\":{cols},\"segments\":[{{\"label\":\"quiet listening\",\"start\":0,\"frames\":{count}}}]}}\n",
            ids.join(",")
        ),
    )
    .map_err(|e| e.to_string())?;
    println!(
        "{{\"adapter\":\"{}\",\"frames\":{count},\"fps\":{fps},\"width\":{width},\"height\":{height}}}",
        gpu.adapter
    );
    Ok(())
}

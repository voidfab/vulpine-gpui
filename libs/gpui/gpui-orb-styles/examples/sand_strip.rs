//! The Chladni sand look drawn headless from a synthetic level and pitch track, never audio.
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example sand_strip -- --out DIR
//!
//! Writes into DIR (premultiplied RGBA PNGs, stored):
//!
//! - `sand-still-64.png`: the idle face at 64 px (the picker's still, before it is packed to straight alpha);
//! - `sand-pitches.png`: the settled sand (silence) at six pitches, 80 Hz to 2.4 kHz, left to right: the figure the
//!   pitch picks;
//! - `sand-strip.png`: twelve frames, 0.4 s apart, of a speaking face on a replayed track (syllables about four a
//!   second, a pitch gliding 120 to 1300 Hz, the voice stopping at 4.4 s so the last frames are the sand settling).
//!
//! The track is a function of the clock and nothing else, so a run is reproducible byte for byte.

use std::fs;
use std::path::PathBuf;

use vulpine_gpui_orb_styles::render::{picture, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::{find, FaceInputs, OrbFace, Phase};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png};

const HZ: f64 = 60.0;
/// The voice speaks until here (s); after it the track is silence and the phase goes idle.
const VOICE_ENDS: f64 = 4.4;

/// The synthetic voice at `t`: its level (0..1, syllables about four a second) and its pitch (Hz, a glide).
fn track(t: f64) -> (f64, f64) {
    if t >= VOICE_ENDS {
        return (0.0, 1300.0);
    }
    let syllable = (t * 4.0).fract();
    let level = if syllable < 0.7 {
        (std::f64::consts::PI * syllable / 0.7).sin().powf(0.7) * 0.95
    } else {
        0.0
    };
    (level, 120.0 * (1300.0f64 / 120.0).powf(t / VOICE_ENDS))
}

fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut out = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out = args.next().map(PathBuf::from),
            other => return Err(format!("unknown flag {other}")),
        }
    }
    let out = out.ok_or("--out DIR")?;
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let style = find("sand").ok_or("no sand style")?;
    let gpu = gpu()?;
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let draw = |face: &mut OrbFace, inputs: &FaceInputs, now: f64, side: u32| {
        let u = face.step(inputs, now, [side as f32; 2]).uniforms;
        picture(&gpu.device, &gpu.queue, &renderer, &u, (side, side))
    };
    let base = FaceInputs {
        style,
        ..FaceInputs::default()
    };

    // The still: the idle face at 64 px.
    let mut face = OrbFace::new(&base, 0.0);
    let mut still = Vec::new();
    for k in 1..=120 {
        still = draw(&mut face, &base, f64::from(k) / HZ, 64);
    }
    png(&out.join("sand-still-64.png"), 64, 64, &still).map_err(|e| e.to_string())?;

    // The figure each pitch picks, at silence (the sand settled on the lines).
    let side = 128u32;
    let pitches = [80.0, 160.0, 320.0, 640.0, 1280.0, 2400.0];
    let mut sheet = vec![0u8; (side as usize * pitches.len()) * side as usize * 4];
    for (col, hz) in pitches.iter().enumerate() {
        let mut face = OrbFace::new(&base, 0.0);
        let inputs = FaceInputs {
            phase: Phase::Speaking,
            ..base
        };
        let mut pic = Vec::new();
        for k in 1..=180 {
            face.set_pitch(Some(*hz));
            pic = draw(&mut face, &inputs, f64::from(k) / HZ, side);
        }
        paste(
            &mut sheet,
            pitches.len() as u32 * side,
            &pic,
            side,
            col as u32,
        );
    }
    png(
        &out.join("sand-pitches.png"),
        side * pitches.len() as u32,
        side,
        &sheet,
    )
    .map_err(|e| e.to_string())?;

    // The strip: a speaking face on the replayed track, a frame every 0.4 s.
    let frames = 12usize;
    let mut sheet = vec![0u8; (side as usize * frames) * side as usize * 4];
    let mut face = OrbFace::new(&base, 0.0);
    let total = (frames as f64 * 0.4 * HZ) as usize;
    let mut col = 0u32;
    for k in 1..=total {
        let t = k as f64 / HZ;
        let (level, hz) = track(t);
        let inputs = FaceInputs {
            phase: if t < VOICE_ENDS {
                Phase::Speaking
            } else {
                Phase::Idle
            },
            output: level,
            ..base
        };
        face.set_pitch(Some(hz));
        let sampled = k % 24 == 12;
        if sampled && (col as usize) < frames {
            let pic = draw(&mut face, &inputs, t, side);
            paste(&mut sheet, frames as u32 * side, &pic, side, col);
            col += 1;
        } else {
            face.step(&inputs, t, [side as f32; 2]);
        }
    }
    png(
        &out.join("sand-strip.png"),
        side * frames as u32,
        side,
        &sheet,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "{{\"style\":\"sand\",\"adapter\":\"{}\",\"still\":64,\"strip_frames\":{frames},\"pitches\":{}}}",
        gpu.adapter,
        pitches.len()
    );
    Ok(())
}

/// Pastes a `side` square picture into column `col` of a sheet `width` wide.
fn paste(sheet: &mut [u8], width: u32, pic: &[u8], side: u32, col: u32) {
    for row in 0..side as usize {
        let src = row * side as usize * 4;
        let dst = (row * width as usize + (col * side) as usize) * 4;
        sheet[dst..dst + side as usize * 4].copy_from_slice(&pic[src..src + side as usize * 4]);
    }
}

fn main() {
    if let Err(e) = run() {
        eprintln!("sand_strip: {e}");
        std::process::exit(1);
    }
}

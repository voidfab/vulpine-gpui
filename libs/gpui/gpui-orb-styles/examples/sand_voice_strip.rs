//! The sand orb dancing to a reply's own audio, drawn headless from a SYNTHETIC reply clip, never played: a gliding
//! tone and then a voiced vowel (generated here, nobody's recording), read the way the Glyph reads what plays: a level
//! and an `f0::estimate` every 20 ms hop from the newest samples, handed to `OrbFace` (`output` and `set_pitch`).
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example sand_voice_strip -- --out DIR
//!
//! Writes into DIR (premultiplied RGBA PNGs, stored) and prints one JSON line:
//!
//! - `sand-voice-strip.png`: twelve frames 0.4 s apart over the 4.8 s clip (the tone glides 110 to 900 Hz over the first
//!   2.4 s, the vowel then glides 120 to 240 Hz), the figure the voice picks at that moment;
//! - the JSON line: for each frame its time, the clip's true pitch, the estimate, and how far the picture moved from the
//!   frame before it.

use std::f64::consts::TAU;
use std::fs;
use std::path::PathBuf;

use vulpine_gpui_orb_styles::f0;
use vulpine_gpui_orb_styles::render::{picture, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::{find, FaceInputs, OrbFace, Phase};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png};

const RATE: f64 = 24_000.0;
const HZ: f64 = 60.0;
const HOP: f64 = 0.02;
const SECONDS: f64 = 4.8;
const TONE_ENDS: f64 = 2.4;

/// The clip's true pitch at `t`.
fn truth(t: f64) -> f64 {
    if t < TONE_ENDS {
        110.0 * (900.0f64 / 110.0).powf(t / TONE_ENDS)
    } else {
        120.0 + 120.0 * (t - TONE_ENDS) / (SECONDS - TONE_ENDS)
    }
}

/// The synthetic reply: a pure gliding tone, then a voiced vowel (harmonics under two formants, the fundamental weak).
fn clip() -> Vec<f32> {
    let n = (SECONDS * RATE) as usize;
    let mut phase = 0.0f64;
    let mut seed = 7u32;
    (0..n)
        .map(|i| {
            let t = i as f64 / RATE;
            phase += TAU * truth(t) / RATE;
            if t < TONE_ENDS {
                return (0.4 * phase.sin()) as f32;
            }
            let mut s = 0.0;
            for h in 1..=20 {
                let g = f64::from(h);
                let gain = (-((truth(t) * g - 700.0) / 400.0).powi(2)).exp()
                    + 0.6 * (-((truth(t) * g - 1200.0) / 500.0).powi(2)).exp();
                let gain = if h == 1 { gain.max(0.05) * 0.2 } else { gain };
                s += gain * (g * phase).sin() / g.sqrt();
            }
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = f64::from(seed >> 8) / f64::from(1u32 << 24) - 0.5;
            (0.15 * s + 0.004 * noise) as f32
        })
        .collect()
}

/// The reply's loudness in the newest 20 ms, 0..1 (RMS in dB, -50 to -6, the played-audio tap's own mapping).
fn level(pcm: &[f32]) -> f64 {
    let tail = &pcm[pcm.len().saturating_sub(480)..];
    let rms = (tail.iter().map(|s| f64::from(s * s)).sum::<f64>() / tail.len() as f64).sqrt();
    ((20.0 * rms.max(1e-9).log10() + 50.0) / 44.0).clamp(0.0, 1.0)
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
    let pcm = clip();
    let side = 128u32;
    let frames = 12usize;
    let mut sheet = vec![0u8; side as usize * frames * side as usize * 4];
    let base = FaceInputs {
        style,
        phase: Phase::Speaking,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&base, 0.0);
    let total = (SECONDS * HZ) as usize;
    let (mut heard, mut hop_at) = ((0.0, None), -1.0f64);
    let (mut col, mut last) = (0usize, Vec::<u8>::new());
    let mut rows = Vec::new();
    for k in 1..=total {
        let t = k as f64 / HZ;
        if t - hop_at >= HOP {
            // the tap: the samples played up to now, read every hop
            let upto = (t * RATE) as usize;
            let window = &pcm[upto.saturating_sub(2048)..upto];
            heard = (level(window), f0::estimate(window, RATE as f32));
            hop_at = t;
        }
        let inputs = FaceInputs {
            output: heard.0,
            pitch: heard.1,
            ..base
        };
        face.set_pitch(inputs.pitch);
        let u = face.step(&inputs, t, [side as f32; 2]).uniforms;
        if k % 24 == 12 && col < frames {
            let pic = picture(&gpu.device, &gpu.queue, &renderer, &u, (side, side));
            let moved = if last.is_empty() {
                0.0
            } else {
                pic.iter()
                    .zip(&last)
                    .map(|(a, b)| f64::from(a.abs_diff(*b)))
                    .sum::<f64>()
                    / (pic.len() as f64 * 255.0)
            };
            for row in 0..side as usize {
                let src = row * side as usize * 4;
                let dst = (row * side as usize * frames + col * side as usize) * 4;
                sheet[dst..dst + side as usize * 4]
                    .copy_from_slice(&pic[src..src + side as usize * 4]);
            }
            rows.push(format!(
                "{{\"t\":{t:.1},\"true_hz\":{:.0},\"heard_hz\":{},\"level\":{:.2},\"moved\":{moved:.4}}}",
                truth(t - 0.02),
                heard.1.map_or("null".to_string(), |h| format!("{h:.0}")),
                heard.0
            ));
            last = pic;
            col += 1;
        }
    }
    png(
        &out.join("sand-voice-strip.png"),
        side * frames as u32,
        side,
        &sheet,
    )
    .map_err(|e| e.to_string())?;
    println!(
        "{{\"style\":\"sand\",\"adapter\":\"{}\",\"clip\":\"synthetic: glide 110-900 Hz then a voiced vowel 120-240 Hz\",\"frames\":[{}]}}",
        gpu.adapter,
        rows.join(",")
    );
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("sand_voice_strip: {e}");
        std::process::exit(1);
    }
}

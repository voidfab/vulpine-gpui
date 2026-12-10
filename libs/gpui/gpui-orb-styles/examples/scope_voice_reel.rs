//! The Scope look drawing the reply's real voice, before and after, drawn headless from a SYNTHETIC reply (a voiced
//! vowel in syllables, its pitch gliding; nobody's recording, nothing played), read the way the Glyph's native meter
//! reads what plays: the newest 2048 samples every 33 ms through `f0::estimate` and `wave::capture`, handed to the
//! renderer's `set_wave` (the after) or withheld (the before: the synthesized trace).
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example scope_voice_reel -- --out DIR
//!
//! Writes into DIR `before/frame-00001.png` and `after/frame-00001.png` (the 60 fps reel, opaque on a dark ground),
//! `still-before.png` and `still-after.png` (512 px, a held syllable), and prints one JSON line: the adapter, the
//! frames, each look's mean ms a frame (draw plus readback) and the seconds from the reply's end to the face's rest (it
//! draws no frame after that).

use std::f64::consts::TAU;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use vulpine_gpui_orb_styles::render::{picture, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::wave::{self, Wave};
use vulpine_gpui_orb_styles::{f0, find, FaceInputs, OrbFace, Phase};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png};

const RATE: f64 = 24_000.0;
const HZ: f64 = 60.0;
const TAP: f64 = 0.033;
const SIDE: u32 = 256;
const GROUND: [u8; 3] = [0x0c, 0x0d, 0x12];
const IDLE_BEFORE: f64 = 0.5;
const SPEAKS: f64 = 5.0;
const IDLE_AFTER: f64 = 4.0;

/// The reply's true pitch at `t` seconds into the speech: a slow glide with a lift on each syllable.
fn pitch(t: f64) -> f64 {
    150.0 + 40.0 * (t * 0.6).sin() + 25.0 * (1.0 - (t * 3.0).fract())
}

/// The syllable envelope: three a second, the voice open for two thirds of each.
fn envelope(t: f64) -> f64 {
    let s = (t * 3.0).fract();
    if s < 0.7 {
        (std::f64::consts::PI * s / 0.7).sin().powf(0.6)
    } else {
        0.0
    }
}

/// The synthetic reply: a voiced vowel (harmonics under two formants that move with each syllable), a little breath.
fn clip() -> Vec<f32> {
    let n = ((IDLE_BEFORE + SPEAKS + IDLE_AFTER) * RATE) as usize;
    let mut phase = 0.0f64;
    let mut seed = 11u32;
    (0..n)
        .map(|i| {
            let t = i as f64 / RATE - IDLE_BEFORE;
            if !(0.0..SPEAKS).contains(&t) {
                return 0.0;
            }
            let f0 = pitch(t);
            phase += TAU * f0 / RATE;
            let (f1, f2) = (
                600.0 + 250.0 * (t * 3.0 * TAU).sin(),
                1_300.0 + 400.0 * (t * 1.5 * TAU).cos(),
            );
            let mut s = 0.0;
            for h in 1..=18 {
                let g = f64::from(h);
                // a sung vowel: a strong fundamental, the harmonics falling away, the two formants lifting theirs
                let lift = 1.0
                    + 2.0 * (-((f0 * g - f1) / 300.0).powi(2)).exp()
                    + 1.0 * (-((f0 * g - f2) / 450.0).powi(2)).exp();
                s += lift * (g * phase + 1.7 * g * g).sin() / g.powf(2.2);
            }
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let breath = f64::from(seed >> 8) / f64::from(1u32 << 24) - 0.5;
            ((0.22 * s + 0.01 * breath) * envelope(t)) as f32
        })
        .collect()
}

/// The reply's loudness in the newest 20 ms, 0..1 (RMS in dB, -50 to -6, the played-audio tap's own mapping).
fn level(pcm: &[f32]) -> f64 {
    let tail = &pcm[pcm.len().saturating_sub(480)..];
    let rms = (tail.iter().map(|s| f64::from(s * s)).sum::<f64>() / tail.len() as f64).sqrt();
    ((20.0 * rms.max(1e-9).log10() + 50.0) / 44.0).clamp(0.0, 1.0)
}

/// A premultiplied picture over the dark ground, opaque.
fn over_ground(pic: &[u8]) -> Vec<u8> {
    pic.chunks(4)
        .flat_map(|p| {
            let k = 255 - u32::from(p[3]);
            let c = |i: usize| (u32::from(p[i]) + u32::from(GROUND[i]) * k / 255).min(255) as u8;
            [c(0), c(1), c(2), 255]
        })
        .collect()
}

/// A number or JSON null.
fn json_num(v: Option<f64>) -> String {
    v.map_or("null".to_string(), |x| format!("{x:.2}"))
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
    for dir in ["before", "after"] {
        fs::create_dir_all(out.join(dir)).map_err(|e| e.to_string())?;
    }
    let style = find("scope").ok_or("no scope style")?;
    let gpu = gpu()?;
    let pcm = clip();
    let total = ((IDLE_BEFORE + SPEAKS + IDLE_AFTER) * HZ) as usize;
    let still_at = ((IDLE_BEFORE + 1.55) * HZ) as usize;
    let mut ms = [0.0f64; 2];
    let mut to_rest = [None::<f64>; 2];
    for (which, name) in ["before", "after"].into_iter().enumerate() {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let base = FaceInputs {
            style,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&base, 0.0);
        let (mut heard, mut wave_now, mut tap_at): ((f64, Option<f64>), Option<Wave>, f64) =
            ((0.0, None), None, -1.0);
        let mut spent = 0.0;
        for k in 1..=total {
            let t = k as f64 / HZ;
            if t - tap_at >= TAP {
                let upto = (t * RATE) as usize;
                let window = &pcm[upto.saturating_sub(2048)..upto];
                let hz = f0::estimate(window, RATE as f32);
                heard = (level(window), hz);
                wave_now = wave::capture(window, RATE as f32, hz);
                tap_at = t;
            }
            let speaking = (IDLE_BEFORE..IDLE_BEFORE + SPEAKS).contains(&t);
            let inputs = FaceInputs {
                phase: if speaking {
                    Phase::Speaking
                } else {
                    Phase::Idle
                },
                output: if speaking { heard.0 } else { 0.0 },
                ..base
            };
            let step = face.step(&inputs, t, [SIDE as f32; 2]);
            // the host feeds the wave while the reply plays and clears it after; the before never feeds it
            let feed = (which == 1 && speaking)
                .then_some(wave_now.as_ref())
                .flatten();
            renderer.set_wave(&gpu.queue, feed);
            if t > IDLE_BEFORE + SPEAKS && step.settled && to_rest[which].is_none() {
                to_rest[which] = Some(t - IDLE_BEFORE - SPEAKS);
            }
            let started = Instant::now();
            let pic = picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &step.uniforms,
                (SIDE, SIDE),
            );
            spent += started.elapsed().as_secs_f64() * 1000.0;
            let flat = over_ground(&pic);
            png(
                &out.join(name).join(format!("frame-{k:05}.png")),
                SIDE,
                SIDE,
                &flat,
            )
            .map_err(|e| e.to_string())?;
            if k == still_at {
                let tall = face.step(&inputs, t, [512.0; 2]);
                let big = picture(
                    &gpu.device,
                    &gpu.queue,
                    &renderer,
                    &tall.uniforms,
                    (512, 512),
                );
                png(
                    &out.join(format!("still-{name}.png")),
                    512,
                    512,
                    &over_ground(&big),
                )
                .map_err(|e| e.to_string())?;
            }
        }
        ms[which] = spent / total as f64;
    }
    println!(
        "{{\"style\":\"scope\",\"adapter\":\"{}\",\"clip\":\"synthetic: a voiced vowel in syllables, 150 Hz gliding\",\"frames\":{total},\"ms_per_frame\":{{\"before\":{:.3},\"after\":{:.3}}},\"seconds_from_reply_end_to_rest\":{{\"before\":{},\"after\":{}}}}}",
        gpu.adapter,
        ms[0],
        ms[1],
        json_num(to_rest[0]),
        json_num(to_rest[1])
    );
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("scope_voice_reel: {e}");
        std::process::exit(1);
    }
}

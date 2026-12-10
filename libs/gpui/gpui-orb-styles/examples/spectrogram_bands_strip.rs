//! The Spectrogram look drawn headless from a REAL band tap of synthetic reply audio. Nothing is played: each fixture
//! is a synthetic clip rendered to samples in memory, read the way the Glyph reads what plays (the newest 2048 samples
//! every 40 ms through `bands::estimate`, the Rust twin of the page's `estimateBands`).
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example spectrogram_bands_strip \
//!         -- --out DIR
//!
//! Writes into DIR (premultiplied RGBA PNGs, stored), 480 px, two seconds into each fixture (the strip full):
//!
//! - `two-tone.png`: 440 Hz and 2.2 kHz together, steady: two rows;
//! - `sweep.png`: a tone rising 120 Hz to 4 kHz over two seconds: a diagonal;
//! - `voice-tap.png`: a voiced reply (syllables three a second, a vowel's formants, a pitch gliding) through the tap;
//! - `voice-model.png`: the same voice through the earlier model (its level and pitch painted as a voiced spectrum);
//! - `sheet.png`: the four side by side;
//! - `cost.json`: the tap's cost a frame on this machine.
//!
//! A fixture is a function of the clock and nothing else, so a run is reproducible byte for byte.

use std::fs;
use std::path::PathBuf;

use vulpine_gpui_orb_styles::bands::{estimate, BANDS, WINDOW};
use vulpine_gpui_orb_styles::render::{picture, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::{find, FaceInputs, OrbFace, Phase};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png};

const RATE: f64 = 48_000.0;
const HZ: f64 = 60.0;
const HOP: f64 = 0.04;
const SECONDS: f64 = 2.1;

/// A clip: its sample at time `t` seconds.
type Clip = fn(f64) -> f64;

fn two_tone(t: f64) -> f64 {
    0.25 * (std::f64::consts::TAU * 440.0 * t).sin()
        + 0.25 * (std::f64::consts::TAU * 2200.0 * t).sin()
}

/// A tone gliding 120 Hz to 4 kHz over two seconds, phase integrated (so the instantaneous frequency is exact).
fn sweep(t: f64) -> f64 {
    let (a, b, d) = (120.0f64, 4000.0f64, 2.0f64);
    let k = (b / a).ln() / d;
    let phase = std::f64::consts::TAU * a * ((k * t.min(d)).exp() - 1.0) / k;
    0.3 * phase.sin()
}

/// The pitch of the voice at `t`, Hz, and its loudness (syllables three a second, each a swell).
fn voice_shape(t: f64) -> (f64, f64) {
    let syl = (t * 3.0).fract();
    let word = (t * 0.75).floor();
    let loud = 0.55 + 0.4 * ((word * 2.3).sin() * 0.5 + 0.5);
    let env = if syl < 0.7 {
        (std::f64::consts::PI * syl / 0.7).sin().powf(0.7) * loud
    } else {
        0.0
    };
    let f0 = 120.0 * (3.0f64).powf(t / 2.5);
    (f0, env)
}

/// A voiced vowel under two formants (700 Hz and 1.2 kHz, the second a ridge higher on the open syllables), its
/// harmonics summed for the sample at `t`. The phase is integrated by a closed form of the glide so the clip is a
/// function of the clock.
fn voice(t: f64) -> f64 {
    let (f0, env) = voice_shape(t);
    if env <= 0.0 {
        return 0.0;
    }
    let phase0 =
        std::f64::consts::TAU * 120.0 * 2.5 / (3.0f64).ln() * ((3.0f64).powf(t / 2.5) - 1.0);
    let mut s = 0.0;
    for h in 1..=24 {
        let f = f0 * f64::from(h);
        if f > 5500.0 {
            break;
        }
        let gain = (-((f - 700.0) / 400.0).powi(2)).exp()
            + 0.6 * (-((f - 1250.0) / 500.0).powi(2)).exp()
            + 0.15 * (-((f - 2800.0) / 600.0).powi(2)).exp();
        s += gain * (f64::from(h) * phase0).sin() / f64::from(h).sqrt();
    }
    0.05 * env * s
}

/// The newest `WINDOW` samples of `clip` ending at `t`.
fn frame(clip: Clip, t: f64) -> Vec<f32> {
    (0..WINDOW)
        .map(|i| clip(t - (WINDOW - 1 - i) as f64 / RATE) as f32)
        .collect()
}

/// The face on `style` after `SECONDS` of `clip`: through the tap (`tapped`) or the level and pitch model.
fn draw(gpu: &common::Gpu, clip: Clip, tapped: bool, side: u32) -> Vec<u8> {
    let style = find("spectrogram").expect("the look is in the registry");
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let mut face = OrbFace::new(
        &FaceInputs {
            style,
            ..FaceInputs::default()
        },
        0.0,
    );
    let mut bands: Option<[f32; BANDS]> = None;
    let mut next = 0.0;
    let mut pic = Vec::new();
    for k in 1..=(SECONDS * HZ) as usize {
        let t = k as f64 / HZ;
        if t >= next {
            next += HOP;
            bands = estimate(&frame(clip, t), RATE as f32);
        }
        let pcm = frame(clip, t);
        let rms =
            (pcm.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt();
        let level = (rms * 30.0).min(1.0);
        let inputs = FaceInputs {
            style,
            phase: Phase::Speaking,
            output: level,
            ..FaceInputs::default()
        };
        if tapped {
            face.set_bands(bands);
            face.set_pitch(None);
        } else {
            // the earlier model: a pitch where the voice is voiced, none for the tones (their level alone)
            face.set_bands(None);
            face.set_pitch(if level > 0.02 {
                Some(voice_shape(t).0.clamp(80.0, 1000.0))
            } else {
                None
            });
        }
        let out = face.step(&inputs, t, [side as f32; 2]);
        pic = picture(
            &gpu.device,
            &gpu.queue,
            &renderer,
            &out.uniforms,
            (side, side),
        );
    }
    pic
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
    let gpu = gpu()?;
    let side = 480u32;
    let shots: [(&str, Clip, bool); 4] = [
        ("two-tone", two_tone, true),
        ("sweep", sweep, true),
        ("voice-tap", voice, true),
        ("voice-model", voice, false),
    ];
    let mut sheet = vec![0u8; (side as usize * shots.len()) * side as usize * 4];
    for (col, (name, clip, tapped)) in shots.into_iter().enumerate() {
        let pic = draw(&gpu, clip, tapped, side);
        png(&out.join(format!("{name}.png")), side, side, &pic).map_err(|e| e.to_string())?;
        for row in 0..side as usize {
            let src = row * side as usize * 4;
            let dst = (row * side as usize * shots.len() + col * side as usize) * 4;
            sheet[dst..dst + side as usize * 4].copy_from_slice(&pic[src..src + side as usize * 4]);
        }
    }
    png(
        &out.join("sheet.png"),
        side * shots.len() as u32,
        side,
        &sheet,
    )
    .map_err(|e| e.to_string())?;
    // the tap's cost a frame (CPU, release build): one `estimate` on a voiced frame
    let f = frame(voice, 0.35);
    for _ in 0..200 {
        std::hint::black_box(estimate(&f, RATE as f32));
    }
    let runs = 2000;
    let start = std::time::Instant::now();
    for _ in 0..runs {
        std::hint::black_box(estimate(std::hint::black_box(&f), RATE as f32));
    }
    let ms = start.elapsed().as_secs_f64() * 1e3 / f64::from(runs);
    let cost = format!(
        "{{\"estimate_ms_per_frame\":{ms:.4},\"hop_ms\":{},\"adapter\":\"{}\"}}\n",
        HOP * 1e3,
        gpu.adapter
    );
    fs::write(out.join("cost.json"), &cost).map_err(|e| e.to_string())?;
    print!("{cost}");
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("spectrogram_bands_strip: {e}");
        std::process::exit(1);
    }
}

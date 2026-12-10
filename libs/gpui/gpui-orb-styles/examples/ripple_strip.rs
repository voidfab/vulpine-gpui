//! The Ripple and Spectrogram looks drawn headless from a synthetic voice, never audio.
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example ripple_strip -- --out DIR
//!
//! Writes into DIR (premultiplied RGBA PNGs, stored), for each of `ripple` and `spectrogram`:
//!
//! - `<id>-still-64.png`: the idle face at 64 px (the picker's still, before it is packed to straight alpha);
//! - `<id>-strip.png`: twelve 128 px frames, 0.4 s apart, of a speaking face on a replayed track (syllables three a
//!   second, a pitch gliding 110 to 1100 Hz, the voice stopping at 4.4 s so the last frames are the face emptying);
//! - `<id>-large-<n>.png`: 480 px stills at 1.3 s, 2.6 s and 4.0 s of that track, for a person to look at;
//! - `<id>-low-high.png` (ripple only): a 480 px syllable at 110 Hz beside the same syllable at 1800 Hz, the spacing.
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
const VOICE_ENDS: f64 = 4.4;

/// The synthetic voice at `t`: its level (0..1, syllables three a second, each a swell) and its pitch (Hz, a glide with
/// a lilt).
fn track(t: f64) -> (f64, f64) {
    if t >= VOICE_ENDS {
        return (0.0, 0.0);
    }
    let syllable = (t * 3.0).fract();
    let word = (t * 0.75).floor();
    let loud = 0.55 + 0.4 * ((word * 2.3).sin() * 0.5 + 0.5);
    let level = if syllable < 0.7 {
        (std::f64::consts::PI * syllable / 0.7).sin().powf(0.7) * loud
    } else {
        0.0
    };
    let glide = 110.0 * (1100.0f64 / 110.0).powf(t / VOICE_ENDS);
    (level, glide * (1.0 + 0.12 * (t * 9.0).sin()))
}

struct Run<'a> {
    gpu: &'a common::Gpu,
    renderer: StyleRenderer,
    face: OrbFace,
}

impl Run<'_> {
    fn step(&mut self, t: f64, level: f64, hz: f64, side: u32) -> Vec<u8> {
        let style = self.face.style();
        let inputs = FaceInputs {
            style,
            phase: if level > 0.0 || t < VOICE_ENDS {
                Phase::Speaking
            } else {
                Phase::Idle
            },
            output: level,
            ..FaceInputs::default()
        };
        self.face
            .set_pitch(if level > 0.0 { Some(hz) } else { None });
        let u = self.face.step(&inputs, t, [side as f32; 2]).uniforms;
        picture(
            &self.gpu.device,
            &self.gpu.queue,
            &self.renderer,
            &u,
            (side, side),
        )
    }
}

fn new_run<'a>(gpu: &'a common::Gpu, style: &'static vulpine_gpui_orb_styles::OrbStyle) -> Run<'a> {
    Run {
        gpu,
        renderer: StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style),
        face: OrbFace::new(
            &FaceInputs {
                style,
                ..FaceInputs::default()
            },
            0.0,
        ),
    }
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
    let side = 128u32;
    let big = 480u32;
    for id in ["ripple", "spectrogram"] {
        let style = find(id).ok_or("no such style")?;

        // The still: the idle face at 64 px.
        let mut r = new_run(&gpu, style);
        let mut still = Vec::new();
        for k in 1..=120 {
            still = r.step(f64::from(k) / HZ, 0.0, 0.0, 64);
        }
        png(&out.join(format!("{id}-still-64.png")), 64, 64, &still).map_err(|e| e.to_string())?;

        // The strip and the large stills in one pass over the track.
        let frames = 12usize;
        let mut sheet = vec![0u8; (side as usize * frames) * side as usize * 4];
        let mut r = new_run(&gpu, style);
        let total = (frames as f64 * 0.4 * HZ) as usize;
        let mut col = 0u32;
        let large_at = [78usize, 156, 240];
        let mut n = 0;
        for k in 1..=total {
            let t = k as f64 / HZ;
            let (level, hz) = track(t);
            if large_at.contains(&k) {
                n += 1;
                let pic = r.step(t, level, hz, big);
                png(&out.join(format!("{id}-large-{n}.png")), big, big, &pic)
                    .map_err(|e| e.to_string())?;
            } else if k % 24 == 12 && (col as usize) < frames {
                let pic = r.step(t, level, hz, side);
                paste(&mut sheet, frames as u32 * side, &pic, side, col);
                col += 1;
            } else {
                r.step(t, level, hz, 64);
            }
        }
        png(
            &out.join(format!("{id}-strip.png")),
            side * frames as u32,
            side,
            &sheet,
        )
        .map_err(|e| e.to_string())?;

        if id == "ripple" {
            // The same syllable at two pitches, a little after its onset.
            let mut sheet = vec![0u8; (big as usize * 2) * big as usize * 4];
            for (col, hz) in [110.0, 1800.0].into_iter().enumerate() {
                let mut r = new_run(&gpu, style);
                let mut pic = Vec::new();
                for k in 1..=66 {
                    let t = f64::from(k) / HZ;
                    let level = if t < 0.3 { 0.9 } else { 0.0 };
                    pic = r.step(t, level, hz, big);
                }
                paste(&mut sheet, 2 * big, &pic, big, col as u32);
            }
            png(&out.join("ripple-low-high.png"), 2 * big, big, &sheet)
                .map_err(|e| e.to_string())?;
        }
        println!(
            "{{\"style\":\"{id}\",\"adapter\":\"{}\",\"still\":64,\"strip_frames\":{frames}}}",
            gpu.adapter
        );
    }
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
        eprintln!("ripple_strip: {e}");
        std::process::exit(1);
    }
}

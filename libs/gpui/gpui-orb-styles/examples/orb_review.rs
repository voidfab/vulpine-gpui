//! The orb review: every registry style walked through every state a person sees, as a host composes it (the face, and
//! the hex shutter for a style that sleeps behind it), on a fixed 60 Hz clock, every frame drawn headless. Out come a
//! contact sheet (a row per style, a column per state, the Iris twice: its three arcs and its target lock) and the
//! motion per state measured on the pictures, so a verdict rests on numbers as well as eyes:
//!
//! - `change`: each frame's mean absolute change over the frame before (every channel of every pixel, 0..1), its p50,
//!   p95 and largest per state;
//! - `holds`: the frames in a moving state that barely change (under a tenth of the state's median change), the
//!   signature of a stepped clock or a beat that holds still;
//! - `entry`: the largest change in the first 20 frames of a state over that state's own p95, where a pop at a
//!   transition shows.
//!
//! ```text
//! cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example orb_review -- \
//!     --out DIR [--size 160] [--styles a,b]
//! ```
//!
//! `DIR/review-sheet.png` is the sheet, `DIR/review.jsonl` a line per style and state, and `DIR/tiles/<row>-<state>.png`
//! each still. The levels are a scripted speech envelope, never audio.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use vulpine_gpui_orb_styles::render::{picture_with, ShutterPass, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::{
    sleeps_behind_shutter, FaceInputs, HexShutter, OrbFace, OrbStyle, Phase, IRIS, STYLES,
};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png};

const HZ: f64 = 60.0;
const GROUND: [u8; 3] = [5, 7, 13];

/// One stretch of the walk: its word, seconds, the phase, the mic switch, the level it feeds (`input` the mic, `output`
/// the voice), and whether the face is drawn small.
struct Seg {
    word: &'static str,
    seconds: f64,
    phase: Phase,
    audio: bool,
    input: bool,
    output: bool,
    small: bool,
}

const fn seg(
    word: &'static str,
    seconds: f64,
    phase: Phase,
    audio: bool,
    input: bool,
    output: bool,
) -> Seg {
    Seg {
        word,
        seconds,
        phase,
        audio,
        input,
        output,
        small: false,
    }
}

/// The walk: asleep, the wake through the shutter, the wake word, listening, thinking, speaking, idle again, the mic
/// off again, and speaking drawn small.
const WALK: [Seg; 9] = [
    seg("asleep", 1.0, Phase::Idle, false, false, false),
    seg("wake", 1.4, Phase::Idle, true, false, false),
    seg("armed", 0.6, Phase::Armed, true, true, false),
    seg("listening", 2.6, Phase::Listening, true, true, false),
    seg("thinking", 3.0, Phase::Thinking, true, false, false),
    seg("speaking", 3.2, Phase::Speaking, true, false, true),
    seg("idle", 1.6, Phase::Idle, true, false, false),
    seg("mic-off", 1.6, Phase::Idle, false, false, false),
    Seg {
        word: "small",
        seconds: 1.6,
        phase: Phase::Speaking,
        audio: true,
        input: false,
        output: true,
        small: true,
    },
];

/// A speech-shaped level (4.3 syllables a second under a slow swell): numbers, never audio.
fn level(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    syllable * (0.6 + 0.4 * (t * 0.9).sin().abs())
}

fn change(a: &[u8], b: &[u8]) -> f64 {
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    sum as f64 / (a.len() as f64 * 255.0)
}

fn quantile(xs: &[f64], q: f64) -> f64 {
    if xs.is_empty() {
        return 0.0;
    }
    let mut v = xs.to_vec();
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * q).round() as usize]
}

/// The premultiplied picture over the sheet's ground.
fn over_ground(rgba: &[u8]) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let (pixels, _) = out.as_chunks_mut::<4>();
    for px in pixels {
        let a = u32::from(px[3]);
        for c in 0..3 {
            px[c] = (u32::from(px[c]) + u32::from(GROUND[c]) * (255 - a) / 255).min(255) as u8;
        }
        px[3] = 255;
    }
    out
}

struct Row {
    label: String,
    style: &'static OrbStyle,
    splines: bool,
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let out = PathBuf::from(value("--out").ok_or("--out DIR")?);
    let size: u32 = value("--size")
        .map_or(Ok(160), |v| v.parse())
        .map_err(|_| "--size N")?;
    if !(32..=1024).contains(&size) {
        return Err("--size 32 to 1024".into());
    }
    let only: Option<Vec<String>> =
        value("--styles").map(|v| v.split(',').map(str::to_owned).collect());
    fs::create_dir_all(out.join("tiles")).map_err(|e| e.to_string())?;
    let gpu = gpu()?;
    let pass = ShutterPass::new(&gpu.device, PICTURE_FORMAT);
    let mut rows = Vec::new();
    for style in STYLES.iter() {
        if only
            .as_ref()
            .is_some_and(|o| !o.iter().any(|s| s == style.id))
        {
            continue;
        }
        rows.push(Row {
            label: style.id.to_owned(),
            style,
            splines: false,
        });
        if std::ptr::eq(*style, IRIS) {
            rows.push(Row {
                label: "iris-target-lock".to_owned(),
                style,
                splines: true,
            });
        }
    }
    let cols = WALK.len() as u32;
    let mut sheet = vec![0u8; (cols * size * rows.len() as u32 * size * 4) as usize];
    let mut jsonl = fs::File::create(out.join("review.jsonl")).map_err(|e| e.to_string())?;
    let res = [size as f32, size as f32];
    for (r, row) in rows.iter().enumerate() {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, row.style);
        let ret_style = row.style.param_index("ret_style");
        let inputs = |s: &Seg, t: f64| FaceInputs {
            phase: s.phase,
            audio_enabled: s.audio,
            input: if s.input { 0.8 * level(t) } else { 0.0 },
            output: if s.output { level(t) } else { 0.0 },
            small: s.small,
            style: row.style,
            ..FaceInputs::default()
        };
        let first = inputs(&WALK[0], 0.0);
        let mut face = OrbFace::new(&first, 0.0);
        let mut shutter = HexShutter::for_style(
            row.style,
            !sleeps_behind_shutter(row.style) || first.audio_enabled,
        );
        let mut t = 0.0;
        let mut last: Option<Vec<u8>> = None;
        for (c, s) in WALK.iter().enumerate() {
            let n = (s.seconds * HZ).round() as usize;
            let mut changes = Vec::with_capacity(n);
            let mut drawn = 0usize;
            for k in 0..n {
                let now = t + k as f64 / HZ;
                let fi = inputs(s, now);
                if shutter.set_awake(
                    !sleeps_behind_shutter(row.style) || fi.audio_enabled,
                    now,
                    false,
                ) {
                    face.wake(now, shutter.reflex_delay());
                }
                let mut f = face.step(&fi, now, res);
                if let (true, Some(i)) = (row.splines, ret_style) {
                    f.uniforms.set_param(i, 1.0);
                }
                let sh = shutter.frame(now, res);
                if !(f.settled && sh.settled) {
                    drawn += 1;
                }
                let rgba = picture_with(
                    &gpu.device,
                    &gpu.queue,
                    &renderer,
                    &f.uniforms,
                    sh.draw.then_some((&pass, &sh.uniforms)),
                    (size, size),
                );
                if let Some(prev) = &last {
                    changes.push(change(prev, &rgba));
                }
                if k == n * 2 / 3 {
                    let tile = over_ground(&rgba);
                    png(
                        &out.join(format!("tiles/{}-{}.png", row.label, s.word)),
                        size,
                        size,
                        &tile,
                    )
                    .map_err(|e| e.to_string())?;
                    for y in 0..size {
                        let src = (y * size * 4) as usize;
                        let dst =
                            (((r as u32 * size + y) * cols * size + c as u32 * size) * 4) as usize;
                        sheet[dst..dst + (size * 4) as usize]
                            .copy_from_slice(&tile[src..src + (size * 4) as usize]);
                    }
                }
                last = Some(rgba);
            }
            t += n as f64 / HZ;
            let p50 = quantile(&changes, 0.5);
            let p95 = quantile(&changes, 0.95);
            let max = changes.iter().copied().fold(0.0, f64::max);
            let settle = changes.len().saturating_sub(20);
            let steady = &changes[20.min(changes.len())..];
            let median = quantile(steady, 0.5);
            let holds = if median > 2e-4 {
                steady.iter().filter(|x| **x < 0.1 * median).count()
            } else {
                0
            };
            let entry = changes[..20.min(changes.len())]
                .iter()
                .copied()
                .fold(0.0, f64::max);
            let entry_over = if quantile(steady, 0.95) > 0.0 {
                entry / quantile(steady, 0.95)
            } else {
                0.0
            };
            writeln!(
                jsonl,
                "{{\"style\":\"{}\",\"state\":\"{}\",\"frames\":{n},\"drawn\":{drawn},\"change_p50\":{p50:.5},\"change_p95\":{p95:.5},\"change_max\":{max:.5},\"steady_median\":{median:.5},\"holds\":{holds},\"steady_frames\":{settle},\"entry_max\":{entry:.5},\"entry_over_p95\":{entry_over:.2}}}",
                row.label, s.word
            )
            .map_err(|e| e.to_string())?;
        }
        println!("{}: {} states", row.label, WALK.len());
    }
    png(
        &out.join("review-sheet.png"),
        cols * size,
        rows.len() as u32 * size,
        &sheet,
    )
    .map_err(|e| e.to_string())?;
    let words: Vec<String> = WALK.iter().map(|s| format!("\"{}\"", s.word)).collect();
    let labels: Vec<String> = rows.iter().map(|r| format!("\"{}\"", r.label)).collect();
    fs::write(
        out.join("review-sheet.json"),
        format!(
            "{{\"adapter\":\"{}\",\"size\":{size},\"columns\":[{}],\"rows\":[{}]}}\n",
            gpu.adapter,
            words.join(","),
            labels.join(",")
        ),
    )
    .map_err(|e| e.to_string())
}

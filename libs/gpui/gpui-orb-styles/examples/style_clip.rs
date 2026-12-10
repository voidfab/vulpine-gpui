//! A style's clip: one style stepped through the face every host steps (`vulpine_gpui_orb_styles::OrbFace`) on a fixed
//! 60 Hz clock along a scripted timeline, every frame drawn headless and written as a PNG. The levels are replayed
//! numbers (a speech-shaped curve), never audio.
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example style_clip -- \
//!         --style ID --out DIR [--size 260] [--fps 60] [--hover] [--quiet SECONDS] [--every N] [--levels TRACK] [--set KEY=VALUE]... [--then ...]
//!
//! The timeline (`TIMELINE`): idle 2 s, listening 3 s on a replayed mic level, thinking 3 s, speaking 5 s on a replayed
//! voice level, then the mic off 2 s. Each frame is `DIR/frame-NNNN.png` (premultiplied RGBA, stored, `size` px square)
//! and one JSON line in `DIR/timeline.jsonl` (the frame, the clock, the segment, the phase, the mic switch and the two
//! levels the face was given). `--quiet S` films S seconds of a live, quiet orb instead (listening, the mic on, nobody
//! talking: a look's own motion with no voice in it). `--every N` writes every Nth frame (the face is still stepped on
//! every one: a 30 fps film off the 60 Hz clock is `--every 2`), and `--levels TRACK` replays a recorded reply's levels
//! into the speaking stretch in place of the speech-shaped curve, the stretch as long as the track. A track is a text
//! file of JSON lines, one level each 1/60 s: every line holding an `"out"` number (0 to 1) is a level, any other line
//! (a header) is skipped. `--set KEY=VALUE` (repeatable) holds one of the style's knobs at a value on every frame, over
//! whatever the face gave it (a before-and-after from one build: Aura as it was is
//! `--set veil=0 --set lift=1 --set zoom=0.17`), and `--then` starts another reel with its own arguments in the same
//! run.

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use vulpine_gpui_orb_styles::render::{picture, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::{find, FaceInputs, OrbFace, Phase};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png};

/// One stretch of the clip: its word, its length in seconds, the phase, the mic switch, and whether the replayed level
/// feeds the mic (`input`) or the voice (`output`).
struct Segment {
    word: &'static str,
    seconds: f64,
    phase: Phase,
    audio: bool,
    input: bool,
    output: bool,
}

const TIMELINE: [Segment; 5] = [
    Segment {
        word: "idle",
        seconds: 2.0,
        phase: Phase::Idle,
        audio: true,
        input: false,
        output: false,
    },
    Segment {
        word: "listening",
        seconds: 3.0,
        phase: Phase::Listening,
        audio: true,
        input: true,
        output: false,
    },
    Segment {
        word: "thinking",
        seconds: 3.0,
        phase: Phase::Thinking,
        audio: true,
        input: false,
        output: false,
    },
    Segment {
        word: "speaking",
        seconds: 5.0,
        phase: Phase::Speaking,
        audio: true,
        input: false,
        output: true,
    },
    Segment {
        word: "mic-off",
        seconds: 2.0,
        phase: Phase::Idle,
        audio: false,
        input: false,
        output: false,
    },
];

/// A speech-shaped level `t` seconds in: syllables on a phrase contour, with short pauses between phrases (the
/// showcase's scripted sentence's shape, as `style_cost` replays it, plus the gaps a sentence has).
fn level(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    let phrase = 0.6 + 0.4 * (t * 0.9).sin().abs();
    let gap = if (t * 0.55).fract() > 0.82 { 0.15 } else { 1.0 };
    syllable * phrase * gap
}

/// A level track's levels in order: every line's `"out"` number (a line without one, such as a header, is skipped).
fn track(text: &str) -> Vec<f64> {
    text.lines()
        .filter_map(|line| {
            let rest = line.split_once("\"out\":")?.1;
            rest.trim().trim_end_matches('}').trim().parse::<f64>().ok()
        })
        .collect()
}

/// Several reels from one run (one build, one GPU): `--then` starts the next reel's own arguments.
fn main() -> Result<(), String> {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let gpu = gpu()?;
    for args in all.split(|a| a == "--then") {
        reel(args, &gpu)?;
    }
    Ok(())
}

fn reel(args: &[String], gpu: &common::Gpu) -> Result<(), String> {
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let id = value("--style").ok_or("--style ID")?;
    let style = find(&id).ok_or_else(|| format!("no style {id}"))?;
    let out = PathBuf::from(value("--out").ok_or("--out DIR")?);
    let size: u32 = value("--size")
        .map_or(Ok(260), |v| v.parse())
        .map_err(|_| "--size N")?;
    let quiet: Option<f64> = value("--quiet")
        .map(|v| v.parse::<f64>())
        .transpose()
        .map_err(|_| "--quiet SECONDS")?;
    let hover = args.iter().any(|a| a == "--hover");
    let sets: Vec<(usize, f32)> = args
        .windows(2)
        .filter(|w| w[0] == "--set")
        .map(|w| {
            let (key, value) = w[1].split_once('=').ok_or("--set KEY=VALUE")?;
            let index = style
                .param_index(key)
                .ok_or_else(|| format!("{id} has no knob {key}"))?;
            let value: f32 = value.parse().map_err(|_| "--set KEY=VALUE")?;
            Ok((index, value))
        })
        .collect::<Result<_, String>>()?;
    let quiet: Option<f64> = value("--quiet")
        .map(|v| v.parse::<f64>())
        .transpose()
        .map_err(|_| "--quiet SECONDS")?;
    let fps: f64 = value("--fps")
        .map_or(Ok(60.0), |v| v.parse())
        .map_err(|_| "--fps N")?;
    let every: usize = value("--every")
        .map_or(Ok(1), |v| v.parse())
        .map_err(|_| "--every N")?;
    let levels: Option<Vec<f64>> = match value("--levels") {
        Some(path) => Some(track(
            &fs::read_to_string(&path).map_err(|e| e.to_string())?,
        )),
        None => None,
    };
    if size == 0 || size > 2048 || !(1.0..=240.0).contains(&fps) || every == 0 {
        return Err("--size 1 to 2048, --fps 1 to 240, --every 1 or more".into());
    }
    if levels.as_ref().is_some_and(Vec::is_empty) {
        return Err("--levels: no level in the track".into());
    }
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let mut lines = fs::File::create(out.join("timeline.jsonl")).map_err(|e| e.to_string())?;
    let res = [size as f32, size as f32];
    let mut inputs = FaceInputs {
        style,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let mut frame = 0usize;
    let mut stepped = 0usize;
    let mut start = 0.0;
    let quiet_timeline = quiet.map(|seconds| {
        [Segment {
            word: "live, quiet",
            seconds,
            phase: Phase::Listening,
            audio: true,
            input: false,
            output: false,
        }]
    });
    let timeline: &[Segment] = match &quiet_timeline {
        Some(one) => one,
        None => &TIMELINE,
    };
    for seg in timeline {
        // a recorded reply sets the speaking stretch's length (its levels are 1/60 s apart)
        let replay = levels.as_ref().filter(|_| seg.output);
        let seconds = replay.map_or(seg.seconds, |l| l.len() as f64 / 60.0);
        let count = (seconds * fps).round() as usize;
        for k in 0..count {
            let now = start + (k + 1) as f64 / fps;
            let voice = match replay {
                Some(l) => l[(((k as f64 / fps) * 60.0) as usize).min(l.len() - 1)],
                None => level(now),
            };
            inputs.phase = seg.phase;
            inputs.audio_enabled = seg.audio;
            inputs.input = if seg.input { 0.9 * voice } else { 0.0 };
            inputs.output = if seg.output { voice } else { 0.0 };
            let mut u = face.step(&inputs, now, res).uniforms;
            for &(index, value) in &sets {
                u.set_param(index, value);
            }
            stepped += 1;
            if !(stepped - 1).is_multiple_of(every) {
                continue;
            }
            let rgba = picture(&gpu.device, &gpu.queue, &renderer, &u, (size, size));
            png(
                &out.join(format!("frame-{frame:04}.png")),
                size,
                size,
                &rgba,
            )
            .map_err(|e| e.to_string())?;
            writeln!(
                lines,
                "{{\"frame\":{frame},\"t\":{now:.4},\"segment\":\"{}\",\"phase\":\"{}\",\"audio\":{},\"input\":{:.4},\"output\":{:.4}}}",
                seg.word,
                seg.phase.word(),
                seg.audio,
                inputs.input,
                inputs.output
            )
            .map_err(|e| e.to_string())?;
            frame += 1;
        }
        start += seconds;
    }
    // `--hover`: the face waiting 4 s more, the pointer circling just outside the ring (0.85 of the stage) for 3 s,
    // then gone for 1 s; a style that declares the hover bend (Aura) bulges toward it.
    if hover {
        for k in 0..(4.0 * fps).round() as usize {
            let s = (k + 1) as f64 / fps;
            let now = start + s;
            let pointer = (s < 3.0).then(|| {
                let a = 0.3 + 1.2 * s;
                [(0.85 * a.cos()) as f32, (0.85 * a.sin()) as f32]
            });
            face.set_pointer(pointer);
            inputs.phase = Phase::Idle;
            inputs.audio_enabled = true;
            (inputs.input, inputs.output) = (0.0, 0.0);
            let mut u = face.step(&inputs, now, res).uniforms;
            for &(index, value) in &sets {
                u.set_param(index, value);
            }
            let rgba = picture(&gpu.device, &gpu.queue, &renderer, &u, (size, size));
            png(
                &out.join(format!("frame-{frame:04}.png")),
                size,
                size,
                &rgba,
            )
            .map_err(|e| e.to_string())?;
            writeln!(
                lines,
                "{{\"frame\":{frame},\"t\":{now:.4},\"segment\":\"hover\",\"phase\":\"idle\",\"audio\":true,\"input\":0.0000,\"output\":0.0000}}"
            )
            .map_err(|e| e.to_string())?;
            frame += 1;
        }
    }
    println!(
        "{{\"style\":\"{}\",\"adapter\":\"{}\",\"frames\":{frame},\"fps\":{},\"size\":{size}}}",
        style.id,
        gpu.adapter,
        fps / every as f64
    );
    Ok(())
}

//! A look beside what it was, a film to judge by eye, and a sheet of looks side by side. Each look is stepped
//! through the face every host steps (`vulpine_gpui_orb_styles::OrbFace`) on a fixed clock and drawn headless: a second
//! at rest, a quiet room (listening, the mic on, nobody talking), then listening to a voice, thinking, speaking and
//! rest again, the levels a replayed speech-shaped curve (style_clip's; numbers, never audio).
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example look_film -- \
//!         --out DIR [--look iris] [--paced] [--size 512] [--fps 30] [--quiet 20] [--levels TRACK] [--sheet ID,ID,...] [--sheet-size 256] [--cost ID,ID,...]
//!
//! `--levels TRACK` replays a recorded reply's levels (a `vulpine.level.v1` file) in place of the speech-shaped curve:
//! the speaking stretch is the reply's own length and the listening stretch hears the same track.
//!
//! `--paced` films a look against itself in place of its base: `today` drawn on every display frame, `new` on its quiet
//! step while a quiet room asks for it (`crate::quiet`), as the Glyph's window now draws it (film it at `--fps 60` so
//! each display frame is in the film).
//!
//! `--look` writes, for each look, `DIR/ID/today/frame-NNNNN.png` (the look as it was originally: its base shader from
//! `src/fixtures/iris_before_motion/`) and `DIR/ID/new/frame-NNNNN.png` (the registered look), opaque over the capture
//! kit's ground, a `reel.json` in each naming the rate, the size and the segments, and eight named stills of each in
//! `DIR/ID/today-stills` and `DIR/ID/new-stills`. `--sheet` writes each look's quiet-listening and speaking pictures as
//! `DIR/sheet/NN-ID-STATE.png`.

use std::fs;
use std::path::{Path, PathBuf};

use vulpine_gpui_orb_styles::render::{picture, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::{find, FaceInputs, OrbFace, OrbStyle, Phase};

#[path = "common/mod.rs"]
mod common;
#[path = "common/glass_base.rs"]
mod glass_base;
use common::{gpu, png, Gpu};

// The breathing four as they were (their whole definitions: shader, schema and presets), kept under
// src/fixtures/breathing_four_before_quiet as written; their `crate::` paths name these.
#[allow(unused_imports)]
use vulpine_gpui_orb_styles::{ColorDef, OrbState, ParamDef, Provenance, StatePreset};
#[path = "../src/fixtures/breathing_four_before_quiet/shdr_21.rs"]
mod base_cloud;
#[path = "../src/fixtures/breathing_four_before_quiet/shdr_29_ink.rs"]
mod base_inkblot;
#[path = "../src/fixtures/breathing_four_before_quiet/shdr_11.rs"]
mod base_orbital;
#[path = "../src/fixtures/breathing_four_before_quiet/shdr_13.rs"]
mod base_plasma;

/// The films' ground, #0b0d12.
const GROUND: [u8; 3] = [0x0b, 0x0d, 0x12];

/// The look as it was: the Iris's base shader under today's schema (the base shader reads none of the ember's params,
/// so it draws the Iris of before under the same face). A change that redraws another look keeps its base here.
fn base_of(now: &'static OrbStyle) -> Result<&'static OrbStyle, String> {
    match now.id {
        "iris" => Ok(Box::leak(Box::new(OrbStyle {
            id: now.id,
            label: now.label,
            name: now.name,
            note: now.note,
            provenance: now.provenance,
            labs: now.labs,
            frag: include_str!("../src/fixtures/iris_before_motion/iris.wgsl"),
            params: now.params,
            colors: now.colors,
            presets: now.presets,
        }))),
        // Glass's base has its own schema (the turning studio's params), kept whole
        "glass" => Ok(&glass_base::GLASS),
        "orbital" => Ok(&base_orbital::STYLE),
        "plasma" => Ok(&base_plasma::STYLE),
        "cloud" => Ok(&base_cloud::STYLE),
        "inkblot" => Ok(&base_inkblot::STYLE),
        // Signal as it was (the base shader reads none of the params; its base presets are today's with the brightness
        // and the swell it had).
        "signal" => Ok(classic_signal_before_quiet(now)),
        // The classic disc as it was before the Fold: the vellum leaves under today's schema (the base shader reads
        // none of the params), filmed in the pale pair it wore (`base_colors`).
        "classic" => Ok(Box::leak(Box::new(OrbStyle {
            id: now.id,
            label: now.label,
            name: now.name,
            note: now.note,
            provenance: now.provenance,
            labs: now.labs,
            frag: include_str!("../src/fixtures/classic_before_fold/classic.wgsl"),
            params: now.params,
            colors: now.colors,
            presets: now.presets,
        }))),
        other => Err(format!("no base kept for {other}")),
    }
}

/// The tint pair a look's base is filmed in, when it wore another than today's: the classic disc's pale pair before the
/// change (the web Glyph's fallback colours).
fn base_colors(id: &str) -> Option<[[u8; 3]; 2]> {
    (id == "classic").then_some([[0xca, 0xdc, 0xfc], [0xa0, 0xb9, 0xd1]])
}

/// Signal of before (and the classic disc of before the change), under today's schema.
fn classic_signal_before_quiet(now: &'static OrbStyle) -> &'static OrbStyle {
    use vulpine_gpui_orb_styles::{OrbState, ParamDef, StatePreset};
    let signal = now.id == "signal";
    let frag = if signal {
        include_str!("../src/fixtures/classic_signal_before_quiet/signal.wgsl")
    } else {
        include_str!("../src/fixtures/classic_signal_before_quiet/classic.wgsl")
    };
    let params: Vec<ParamDef> = now
        .params
        .iter()
        .map(|p| {
            if signal && p.key == "swell" {
                ParamDef {
                    default: 0.05,
                    ..*p
                }
            } else {
                *p
            }
        })
        .collect();
    let presets: Vec<StatePreset> = now
        .presets
        .iter()
        .map(|p| {
            if !signal {
                return *p;
            }
            let energy = match p.state {
                OrbState::Idle => 0.85,
                OrbState::Listening => 1.0,
                OrbState::Thinking => 0.9,
                OrbState::Speaking => 1.1,
            };
            let params: Vec<(&'static str, f32)> = p
                .params
                .iter()
                .map(|&(k, v)| (k, if k == "energy" { energy } else { v }))
                .collect();
            StatePreset {
                params: Box::leak(params.into_boxed_slice()),
                ..*p
            }
        })
        .collect();
    Box::leak(Box::new(OrbStyle {
        id: now.id,
        label: now.label,
        name: now.name,
        note: now.note,
        provenance: now.provenance,
        labs: now.labs,
        frag,
        params: Box::leak(params.into_boxed_slice()),
        colors: now.colors,
        presets: Box::leak(presets.into_boxed_slice()),
    }))
}

/// A speech-shaped level `t` seconds in (style_clip's replayed curve).
fn level(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    let phrase = 0.6 + 0.4 * (t * 0.9).sin().abs();
    let gap = if (t * 0.55).fract() > 0.82 { 0.15 } else { 1.0 };
    syllable * phrase * gap
}

/// One stretch of the film: its label, its length, the phase and which side the replayed level feeds.
struct Segment {
    label: &'static str,
    seconds: f64,
    phase: Phase,
    input: bool,
    output: bool,
}

/// The `out` levels of a `vulpine.level.v1` track (one JSON object a line; lines without the key are skipped).
fn track(text: &str) -> Vec<f64> {
    text.lines()
        .filter_map(|line| line.split_once("\"out\":"))
        .filter_map(|(_, rest)| rest.trim().trim_end_matches('}').trim().parse::<f64>().ok())
        .collect()
}

fn timeline(quiet: f64, speaking: f64) -> Vec<Segment> {
    let seg = |label, seconds, phase, input, output| Segment {
        label,
        seconds,
        phase,
        input,
        output,
    };
    vec![
        seg("at rest", 1.0, Phase::Idle, false, false),
        seg("quiet listening", quiet, Phase::Listening, false, false),
        seg("listening to a voice", 4.0, Phase::Listening, true, false),
        seg("thinking", 4.0, Phase::Thinking, false, false),
        seg("speaking", speaking, Phase::Speaking, false, true),
        seg("at rest again", 2.0, Phase::Idle, false, false),
    ]
}

/// A premultiplied picture over the ground, opaque.
fn over_ground(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for p in rgba.as_chunks::<4>().0 {
        let a = u32::from(p[3]);
        for c in 0..3 {
            out.push((u32::from(p[c]) + u32::from(GROUND[c]) * (255 - a) / 255).min(255) as u8);
        }
        out.push(255);
    }
    out
}

/// How a film is cut: its size and rate, the quiet stretch's seconds, whether the face's own slow step is honoured, and
/// a recorded reply's levels (a sixtieth of a second apart) in place of the speech-shaped curve.
#[derive(Clone, Copy)]
struct Cut<'a> {
    size: u32,
    fps: f64,
    quiet: f64,
    stepped: bool,
    levels: Option<&'a [f64]>,
    /// The tint pair the look is filmed in (`None`: the face's own).
    colors: Option<[[u8; 3]; 2]>,
}

/// Films `style` along the timeline into `dir` (frames and reel.json) and its named stills into `stills`.
fn film(
    gpu: &Gpu,
    style: &'static OrbStyle,
    dir: &Path,
    stills: &Path,
    cut: Cut<'_>,
) -> Result<usize, String> {
    let Cut {
        size,
        fps,
        quiet,
        stepped,
        levels,
        colors,
    } = cut;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(stills).map_err(|e| e.to_string())?;
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let res = [size as f32; 2];
    let mut inputs = FaceInputs {
        style,
        phase: Phase::Idle,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    if let Some(pair) = colors {
        inputs.colors = pair;
    }
    let mut face = OrbFace::new(&inputs, 0.0);
    // the stills: (segment, seconds into it, name)
    let wanted: [(usize, f64, &str); 8] = [
        (1, 2.0, "1-quiet-2s"),
        (1, 8.0, "2-quiet-8s"),
        (1, 14.0, "3-quiet-14s"),
        (2, 2.0, "4-listening-to-a-voice"),
        (3, 2.0, "5-thinking"),
        (4, 2.0, "6-speaking-2s"),
        (4, 5.0, "7-speaking-5s"),
        (5, 1.9, "8-at-rest-again"),
    ];
    let segments = timeline(quiet, levels.map_or(8.0, |l| l.len() as f64 / 60.0));
    let (mut frame, mut start) = (0usize, 0.0);
    let mut marks = Vec::new();
    // the face is stepped at 60 Hz or the film's rate, whichever is finer, so a 30 fps film moves as the window does
    // (and on the face's own slow step when it asks for one, as the window draws it: the Iris's ember)
    let sub = (60.0 / fps).round().max(1.0) as usize;
    let (mut due, mut held) = (0.0, None);
    for (index, seg) in segments.iter().enumerate() {
        let count = (seg.seconds * fps).round() as usize;
        marks.push(format!(
            "{{\"label\":\"{}\",\"start\":{frame},\"frames\":{count}}}",
            seg.label
        ));
        for k in 0..count {
            let mut u = None;
            for j in 1..=sub {
                let now = start + (k as f64 + j as f64 / sub as f64) / fps;
                // a recorded reply is read from the stretch's own start, a sixtieth of a second a level
                let voice = match levels {
                    Some(l) => l[((((now - start) * 60.0) as usize) % l.len()).min(l.len() - 1)],
                    None => level(now),
                };
                inputs.phase = seg.phase;
                inputs.input = if seg.input { 0.9 * voice } else { 0.0 };
                inputs.output = if seg.output { voice } else { 0.0 };
                if now + 1e-9 >= due || held.is_none() {
                    held = Some(face.step(&inputs, now, res).uniforms);
                    due = now + face.slow_step().filter(|_| stepped).unwrap_or(0.0);
                }
                u = held;
            }
            let u = u.ok_or("no step")?;
            let shot = over_ground(&picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &u,
                (size, size),
            ));
            png(
                &dir.join(format!("frame-{frame:05}.png")),
                size,
                size,
                &shot,
            )
            .map_err(|e| e.to_string())?;
            for (at, seconds, name) in wanted {
                if at == index && k == ((seconds * fps).round() as usize).min(count - 1) {
                    png(&stills.join(format!("{name}.png")), size, size, &shot)
                        .map_err(|e| e.to_string())?;
                }
            }
            frame += 1;
        }
        start += seg.seconds;
    }
    fs::write(
        dir.join("reel.json"),
        format!(
            "{{\"fps\":{fps},\"width\":{size},\"height\":{size},\"frames\":{frame},\"looks\":[\"{}\"],\"cols\":1,\"segments\":[{}]}}\n",
            style.id,
            marks.join(",")
        ),
    )
    .map_err(|e| e.to_string())?;
    Ok(frame)
}

/// Each look's quiet-listening picture (6 s in) and its speaking picture (4 s into a reply), over the ground.
fn sheet(gpu: &Gpu, ids: &str, out: &Path, size: u32) -> Result<usize, String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let res = [size as f32; 2];
    let mut count = 0;
    for (n, id) in ids.split(',').map(str::trim).enumerate() {
        let style = find(id).ok_or_else(|| format!("no style {id}"))?;
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        for (state, phase, seconds) in [
            ("listening", Phase::Listening, 6.0),
            ("speaking", Phase::Speaking, 4.0),
        ] {
            let mut inputs = FaceInputs {
                style,
                phase: Phase::Idle,
                audio_enabled: true,
                ..FaceInputs::default()
            };
            let mut face = OrbFace::new(&inputs, 0.0);
            let mut u = None;
            for k in 1..=((1.0 + seconds) * 60.0) as usize {
                let now = k as f64 / 60.0;
                if now > 1.0 {
                    inputs.phase = phase;
                    inputs.output = if phase == Phase::Speaking {
                        level(now)
                    } else {
                        0.0
                    };
                }
                u = Some(face.step(&inputs, now, res).uniforms);
            }
            let u = u.ok_or("no step")?;
            let shot = over_ground(&picture(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &u,
                (size, size),
            ));
            png(
                &out.join(format!("{n:02}-{id}-{state}.png")),
                size,
                size,
                &shot,
            )
            .map_err(|e| e.to_string())?;
            count += 1;
        }
    }
    Ok(count)
}

/// Milliseconds a frame for `style` speaking, at `size` px: 120 draws of one frame in a submission, wall time to the
/// device's idle, the median of five batches after half a second of warm-up (style_cost's measure).
fn cost(gpu: &Gpu, style: &'static OrbStyle, size: u32) -> f64 {
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    let mut inputs = FaceInputs {
        style,
        phase: Phase::Speaking,
        audio_enabled: true,
        ..FaceInputs::default()
    };
    let mut face = OrbFace::new(&inputs, 0.0);
    let mut u = None;
    for k in 1..=180 {
        let now = f64::from(k) / 60.0;
        inputs.output = level(now);
        u = Some(face.step(&inputs, now, [size as f32; 2]).uniforms);
    }
    let Some(u) = u else { return 0.0 };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("look-film-cost"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: PICTURE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let batch = || {
        let started = std::time::Instant::now();
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        for _ in 0..120 {
            renderer.draw(&mut encoder, &gpu.queue, &view, &u);
        }
        gpu.queue.submit([encoder.finish()]);
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        started.elapsed().as_secs_f64() * 1e3 / 120.0
    };
    let warm = std::time::Instant::now();
    while warm.elapsed().as_secs_f64() < 0.5 {
        batch();
    }
    let mut runs: Vec<f64> = (0..5).map(|_| batch()).collect();
    runs.sort_by(f64::total_cmp);
    runs[2]
}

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
    let out = PathBuf::from(value("--out").ok_or("--out DIR")?);
    let (looks, ids) = (value("--look"), value("--sheet"));
    let costs = value("--cost");
    if looks.is_none() && ids.is_none() && costs.is_none() {
        return Err("--look iris and/or --sheet ID,ID,... and/or --cost ID,ID,...".into());
    }
    let gpu = gpu()?;
    // `--cost ID,ID`: each look's GPU time a frame beside its base's, speaking, at 128 and 256 px
    for id in costs.iter().flat_map(|l| l.split(',')).map(str::trim) {
        let now = find(id).ok_or_else(|| format!("no style {id}"))?;
        let was = base_of(now)?;
        println!(
            "{{\"cost\":\"{id}\",\"adapter\":\"{}\",\"today_128\":{:.4},\"new_128\":{:.4},\"today_256\":{:.4},\"new_256\":{:.4}}}",
            gpu.adapter,
            cost(&gpu, was, 128),
            cost(&gpu, now, 128),
            cost(&gpu, was, 256),
            cost(&gpu, now, 256)
        );
    }
    if let Some(ids) = ids {
        let size = number("--sheet-size", 256.0)? as u32;
        if size == 0 || size > 1024 {
            return Err("--sheet-size 1 to 1024".into());
        }
        let count = sheet(&gpu, &ids, &out.join("sheet"), size)?;
        println!(
            "{{\"adapter\":\"{}\",\"pictures\":{count},\"size\":{size}}}",
            gpu.adapter
        );
    }
    let size = number("--size", 512.0)? as u32;
    let fps = number("--fps", 30.0)?;
    let quiet = number("--quiet", 20.0)?;
    if size == 0 || size > 1024 || !(1.0..=60.0).contains(&fps) || !(15.0..=60.0).contains(&quiet) {
        return Err("--size 1 to 1024, --fps 1 to 60, --quiet 15 to 60".into());
    }
    let paced = args.iter().any(|a| a == "--paced");
    let levels: Option<Vec<f64>> = match value("--levels") {
        Some(path) => Some(track(
            &fs::read_to_string(&path).map_err(|e| e.to_string())?,
        )),
        None => None,
    };
    if levels.as_ref().is_some_and(Vec::is_empty) {
        return Err("--levels: no level in the track".into());
    }
    for id in looks.iter().flat_map(|l| l.split(',')).map(str::trim) {
        let now = find(id).ok_or_else(|| format!("no style {id}"))?;
        // --Paced films the look on every display frame as "today"; else its base, stepped as a host steps it
        let was = if paced { now } else { base_of(now)? };
        let dir = out.join(id);
        let frames = film(
            &gpu,
            was,
            &dir.join("today"),
            &dir.join("today-stills"),
            Cut {
                size,
                fps,
                quiet,
                stepped: !paced,
                levels: levels.as_deref(),
                colors: if paced { None } else { base_colors(id) },
            },
        )?;
        film(
            &gpu,
            now,
            &dir.join("new"),
            &dir.join("new-stills"),
            Cut {
                size,
                fps,
                quiet,
                stepped: true,
                levels: levels.as_deref(),
                colors: None,
            },
        )?;
        println!(
            "{{\"look\":\"{id}\",\"adapter\":\"{}\",\"frames\":{frames},\"fps\":{fps},\"size\":{size}}}",
            gpu.adapter
        );
    }
    Ok(())
}

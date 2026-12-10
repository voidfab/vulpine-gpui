//! A look's knobs, swept. One look is drawn in four states for each of several knob sets, as one sheet (rows: the sets,
//! in the order given; columns: quiet listening 6 s in, thinking, speaking 4 s into a reply, idle); or, with
//! `--measure`, each set's quiet-listening light is read over 40 s at 128 px (the mean light's largest step a tenth of
//! a second and where the six largest fall, its deepest periodic part between 0.1 and 1 Hz, and the together-ness of
//! the picture's change at blob scale), the numbers `breathing_four_tests` holds a look to.
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example look_sweep -- \
//!         --out DIR [--size 192] --look ID [--frag FILE --name NAME] [--measure] --row "key=v,key=v" --row "..." \
//!         [--then --look ID2 --row ...]
//!
//! A row's knobs are held over the face's own values in every state (as `style_cost --set` holds them); `--frag`
//! draws the look's schema and presets over another fragment read at run time (a candidate shader); a `--measure`
//! row's `side=256` reads at that size.
use std::path::PathBuf;

use vulpine_gpui_orb_styles::render::{picture, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::{find, FaceInputs, OrbFace, Phase};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png};

fn level(t: f64) -> f64 {
    let syllable = 0.5 - 0.5 * (t * std::f64::consts::TAU * 4.3).cos();
    let phrase = 0.6 + 0.4 * (t * 0.9).sin().abs();
    syllable * phrase
}

/// The deepest periodic part of `series` (10 a second) between 0.1 and 1 Hz, a share of its mean (the test kit's
/// `deepest_period`: trend off, Hann window, every whole number of cycles in the band).
fn breath(series: &[f64]) -> (f64, f64) {
    let n = series.len() as f64;
    let mean = series.iter().sum::<f64>() / n;
    let mid = (n - 1.0) / 2.0;
    let (mut num, mut den) = (0.0, 0.0);
    for (i, v) in series.iter().enumerate() {
        num += (i as f64 - mid) * (v - mean);
        den += (i as f64 - mid) * (i as f64 - mid);
    }
    let slope = num / den;
    let tau = std::f64::consts::TAU;
    let (mut best, mut at) = (0.0, 0.0);
    let mut cycles = 1.0;
    while cycles * 10.0 / n <= 1.0 {
        let hz = cycles * 10.0 / n;
        if hz >= 0.1 {
            let (mut re, mut im, mut weight) = (0.0, 0.0, 0.0);
            for (i, v) in series.iter().enumerate() {
                let i = i as f64;
                let hann = 0.5 - 0.5 * (tau * i / (n - 1.0)).cos();
                let x = v - mean - slope * (i - mid);
                re += hann * x * (tau * cycles * i / n).cos();
                im += hann * x * (tau * cycles * i / n).sin();
                weight += hann;
            }
            let depth = 2.0 * (re * re + im * im).sqrt() / weight / mean;
            if depth > best {
                (best, at) = (depth, hz);
            }
        }
        cycles += 1.0;
    }
    (best, at)
}

/// `--measure`: each row's quiet-listening light at 128 px over 40 s (a picture every tenth of a second, from 2 s
/// in): the mean luma inside 56 px of the centre, its largest step a tenth of a second and its deepest periodic part.
fn measure(
    gpu: &common::Gpu,
    style: &'static vulpine_gpui_orb_styles::OrbStyle,
    name: &str,
    rows: &[Vec<(String, f32)>],
) {
    let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
    for sets in rows {
        // a row's `side=256` measures at that size (a size is not a knob)
        let side = sets
            .iter()
            .find(|(k, _)| k == "side")
            .map_or(128, |(_, v)| *v as u32);
        let (mid, reach) = (f64::from(side) / 2.0 - 0.5, f64::from(side) * 56.0 / 128.0);
        let mut inputs = FaceInputs {
            style,
            phase: Phase::Idle,
            audio_enabled: true,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&inputs, 0.0);
        let mut lights = Vec::new();
        // the picture in 8 px blocks of luma (the kit's blob scale, near enough), for the together-ness of its change
        let mut blocks: Vec<Vec<f64>> = Vec::new();
        for k in 1..=(43 * 60) {
            let now = f64::from(k) / 60.0;
            if now > 1.0 {
                inputs.phase = Phase::Listening;
            }
            let mut u = face.step(&inputs, now, [side as f32; 2]).uniforms;
            if k < 180 || k % 6 != 0 {
                continue;
            }
            for (key, v) in sets {
                if let Some(i) = style.params.iter().position(|p| p.key == key.as_str()) {
                    u.set_param(i, *v);
                }
            }
            let rgba = picture(&gpu.device, &gpu.queue, &renderer, &u, (side, side));
            let (mut sum, mut count) = (0.0, 0.0);
            for (i, p) in rgba.chunks_exact(4).enumerate() {
                let (x, y) = (
                    (i as u32 % side) as f64 - mid,
                    (i as u32 / side) as f64 - mid,
                );
                if x * x + y * y <= reach * reach {
                    sum += 0.2126 * f64::from(p[0])
                        + 0.7152 * f64::from(p[1])
                        + 0.0722 * f64::from(p[2]);
                    count += 1.0;
                }
            }
            lights.push(sum / count);
            let cells = (side / 16) as usize;
            let mut grid = vec![0.0; cells * cells];
            for (i, p) in rgba.chunks_exact(4).enumerate() {
                let (x, y) = (i % side as usize, i / side as usize);
                let (cx, cy) = ((x / 16).min(cells - 1), (y / 16).min(cells - 1));
                // the blocks inside the disc only (their centres within 48 px of the middle at 128 px)
                let (bx, by) = (cx as f64 * 16.0 + 8.0 - 64.0, cy as f64 * 16.0 + 8.0 - 64.0);
                if bx * bx + by * by <= 48.0 * 48.0 {
                    grid[cy * cells + cx] += 0.2126 * f64::from(p[0])
                        + 0.7152 * f64::from(p[1])
                        + 0.0722 * f64::from(p[2]);
                }
            }
            blocks.push(grid);
        }
        let (mut tog, mut spans) = (0.0, 0.0);
        for pair in blocks.windows(6).step_by(5) {
            let signed: f64 = pair[0].iter().zip(&pair[5]).map(|(a, b)| b - a).sum();
            let absolute: f64 = pair[0]
                .iter()
                .zip(&pair[5])
                .map(|(a, b)| (b - a).abs())
                .sum();
            if absolute > 0.0 {
                tog += signed.abs() / absolute;
                spans += 1.0;
            }
        }
        println!("  together-ness {:.3}", tog / f64::max(spans, 1.0));
        let mean = lights.iter().sum::<f64>() / lights.len() as f64;
        let step = lights
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f64::max)
            / mean;
        let (depth, hz) = breath(&lights);
        let mut steps: Vec<(f64, usize)> = lights
            .windows(2)
            .enumerate()
            .map(|(i, w)| ((w[1] - w[0]).abs() / mean, i))
            .collect();
        steps.sort_by(|a, b| b.0.total_cmp(&a.0));
        let top: Vec<String> = steps
            .iter()
            .take(6)
            .map(|(s, i)| format!("{:.1}%@{:.1}s", s * 100.0, 3.0 + *i as f64 / 10.0))
            .collect();
        let p90 = steps[steps.len() / 10].0;
        println!(
            "  steps: top {} ; 90th percentile {:.2} %",
            top.join(" "),
            p90 * 100.0
        );
        let label: Vec<String> = sets.iter().map(|(k, v)| format!("{k}={v}")).collect();
        println!(
            "measure {name} [{}]: mean {mean:.1}, largest step {:.2} %, breath {:.2} % at {hz:.3} Hz",
            label.join(","),
            step * 100.0,
            depth * 100.0
        );
    }
}

fn main() -> Result<(), String> {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let gpu = gpu()?;
    println!("{{\"adapter\":\"{}\"}}", gpu.adapter);
    let mut out = PathBuf::from(".");
    let mut size = 192u32;
    for args in all.split(|a| a == "--then") {
        let value = |name: &str| {
            args.iter()
                .position(|a| a == name)
                .and_then(|i| args.get(i + 1).cloned())
        };
        if let Some(o) = value("--out") {
            out = PathBuf::from(o);
        }
        if let Some(s) = value("--size") {
            size = s.parse().map_err(|_| "--size N")?;
        }
        let id = value("--look").ok_or("--look ID")?;
        let mut style = find(&id).ok_or_else(|| format!("no style {id}"))?;
        // --frag FILE: the look's schema and presets over another fragment (a candidate shader, read at run time)
        let mut name = id.clone();
        if let Some(path) = value("--frag") {
            let frag = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
            name = value("--name").unwrap_or_else(|| format!("{id}-frag"));
            style = Box::leak(Box::new(vulpine_gpui_orb_styles::OrbStyle {
                id: style.id,
                label: style.label,
                name: style.name,
                note: style.note,
                provenance: style.provenance,
                labs: style.labs,
                frag: Box::leak(frag.into_boxed_str()),
                params: style.params,
                colors: style.colors,
                presets: style.presets,
            }));
        }
        let rows: Vec<Vec<(String, f32)>> = args
            .iter()
            .enumerate()
            .filter(|(_, a)| *a == "--row")
            .filter_map(|(i, _)| args.get(i + 1))
            .map(|row| {
                row.split(',')
                    .filter_map(|kv| kv.split_once('='))
                    .filter_map(|(k, v)| v.trim().parse().ok().map(|v| (k.trim().to_string(), v)))
                    .collect()
            })
            .collect();
        if args.iter().any(|a| a == "--measure") {
            measure(&gpu, style, &name, &rows);
            continue;
        }
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        let res = [size as f32; 2];
        let states = [
            (Phase::Listening, 6.0),
            (Phase::Thinking, 3.0),
            (Phase::Speaking, 4.0),
            (Phase::Idle, 2.0),
        ];
        let cols = states.len() as u32;
        let mut sheet = vec![0u8; (cols * size * rows.len() as u32 * size * 4) as usize];
        for (col, (phase, seconds)) in states.into_iter().enumerate() {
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
            let base = u.ok_or("no step")?;
            for (row, sets) in rows.iter().enumerate() {
                let mut u = base;
                for (key, v) in sets {
                    if let Some(i) = style.params.iter().position(|p| p.key == key.as_str()) {
                        u.set_param(i, *v);
                    }
                }
                let rgba = picture(&gpu.device, &gpu.queue, &renderer, &u, (size, size));
                for y in 0..size {
                    let src = (y * size * 4) as usize;
                    let dst =
                        (((row as u32 * size + y) * cols * size + col as u32 * size) * 4) as usize;
                    for x in 0..size as usize {
                        let p = &rgba[src + x * 4..src + x * 4 + 4];
                        let a = u32::from(p[3]);
                        let ground = [0x0bu32, 0x0d, 0x12];
                        for c in 0..3 {
                            sheet[dst + x * 4 + c] =
                                (u32::from(p[c]) + ground[c] * (255 - a) / 255).min(255) as u8;
                        }
                        sheet[dst + x * 4 + 3] = 255;
                    }
                }
            }
        }
        png(
            &out.join(format!("{name}.png")),
            cols * size,
            rows.len() as u32 * size,
            &sheet,
        )
        .map_err(|e| e.to_string())?;
        println!("{{\"look\":\"{name}\",\"rows\":{}}}", rows.len());
    }
    Ok(())
}

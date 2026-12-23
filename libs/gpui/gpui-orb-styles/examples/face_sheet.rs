//! The face sheet: every style in every face, drawn headless through the face every host steps
//! (`vulpine_gpui_orb_styles::OrbFace`) under Reduce Motion, where a face is a pure function of its inputs. These are
//! the reference pictures a host's own capture is compared with.
//!
//!     cargo run --release --features wgpu --manifest-path libs/gpui/gpui-orb-styles/Cargo.toml --example face_sheet -- \
//!         --out DIR [--size 520] [--picker]
//!
//! `--picker` takes stills from a moving turn instead. A frozen zero-level
//! waveform is the right reference for Reduce Motion but a poor voice preview.
//!
//! The faces: `idle`, `listening`, `armed`, `thinking`, `speaking` (the mic on) and `muted` (the mic off). The inputs
//! are the ones the orb app's reduced-motion capture sends its window: the tint pair `#cadcfc` /
//! `#a0b9d1`, the mic at 0.6 while listening or armed, the voice at 0.7 while speaking (Reduce Motion reads no level,
//! so the levels change nothing). Each picture is `DIR/<style>-<face>.png`, `size` x `size`, premultiplied RGBA as the
//! GPU wrote it; `DIR/face-sheet.png` puts them on one sheet (rows: styles, columns: faces) and `DIR/face-sheet.json`
//! names the inputs and the adapter.

use std::fs;
use std::path::PathBuf;

use vulpine_gpui_orb_styles::render::{picture_with, ShutterPass, StyleRenderer, PICTURE_FORMAT};
use vulpine_gpui_orb_styles::{
    sleeps_behind_shutter, FaceInputs, HexShutter, OrbFace, Phase, STYLES,
};

#[path = "common/mod.rs"]
mod common;
use common::{gpu, png};

/// The faces, in the sheet's column order: a phase and the mic switch.
pub const FACES: [(&str, Phase, bool); 6] = [
    ("idle", Phase::Idle, true),
    ("listening", Phase::Listening, true),
    ("armed", Phase::Armed, true),
    ("thinking", Phase::Thinking, true),
    ("speaking", Phase::Speaking, true),
    ("muted", Phase::Idle, false),
];

fn inputs(
    style: &'static vulpine_gpui_orb_styles::OrbStyle,
    phase: Phase,
    audio: bool,
) -> FaceInputs {
    let (input, output) = match phase {
        Phase::Listening | Phase::Armed => (0.6, 0.0),
        Phase::Speaking => (0.1, 0.7),
        Phase::Idle | Phase::Thinking => (0.0, 0.0),
    };
    FaceInputs {
        phase,
        audio_enabled: audio,
        reduced_motion: true,
        input,
        output,
        style,
        ..FaceInputs::default()
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1).cloned())
    };
    let out = PathBuf::from(value("--out").ok_or("--out DIR")?);
    let picker = args.iter().any(|a| a == "--picker");
    let size: u32 = value("--size")
        .map_or(Ok(520), |v| v.parse())
        .map_err(|_| "--size N")?;
    if size == 0 || size > 2048 {
        return Err("--size 1 to 2048".into());
    }
    fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let gpu = gpu()?;
    let pass = ShutterPass::new(&gpu.device, PICTURE_FORMAT);
    let (cols, rows) = (FACES.len() as u32, STYLES.len() as u32);
    let mut sheet = vec![0u8; (cols * size * rows * size * 4) as usize];
    for (row, style) in STYLES.iter().enumerate() {
        let renderer = StyleRenderer::new(&gpu.device, &gpu.queue, PICTURE_FORMAT, style);
        for (col, (word, phase, audio)) in FACES.into_iter().enumerate() {
            let mut face_inputs = inputs(style, phase, audio);
            let res = [size as f32, size as f32];
            face_inputs.reduced_motion = !picker;
            let mut face = OrbFace::new(&face_inputs, 0.0);
            let frame = if picker {
                // One synthetic syllable, rising to its crest in the last
                // quarter second. Keep the same inputs across styles.
                for tick in 0..75 {
                    let t = f64::from(tick) / 60.;
                    let level = 0.12 + 0.88 * (1. - (1.25 - t) * 4.).max(0.);
                    let mut beat = face_inputs;
                    beat.input *= level;
                    beat.output *= level;
                    face.step(&beat, t, res);
                }
                face.step(&face_inputs, 1.25, res)
            } else {
                face.step(&face_inputs, 0.0, res);
                let frame = face.step(&face_inputs, 1.0, res);
                if !frame.settled {
                    return Err(format!("{} {word}: a reduced face did not rest", style.id));
                }
                frame
            };
            // A style that sleeps behind the shutter wears it shut with the mic off, as every host draws it.
            let shut = HexShutter::for_style(style, !sleeps_behind_shutter(style) || audio)
                .frame(0.0, res);
            let rgba = picture_with(
                &gpu.device,
                &gpu.queue,
                &renderer,
                &frame.uniforms,
                shut.draw.then_some((&pass, &shut.uniforms)),
                (size, size),
            );
            png(
                &out.join(format!("{}-{word}.png", style.id)),
                size,
                size,
                &rgba,
            )
            .map_err(|e| e.to_string())?;
            for y in 0..size {
                let src = (y * size * 4) as usize;
                let dst =
                    (((row as u32 * size + y) * cols * size + col as u32 * size) * 4) as usize;
                sheet[dst..dst + (size * 4) as usize]
                    .copy_from_slice(&rgba[src..src + (size * 4) as usize]);
            }
        }
        println!("{}: {} faces", style.id, FACES.len());
    }
    png(
        &out.join("face-sheet.png"),
        cols * size,
        rows * size,
        &sheet,
    )
    .map_err(|e| e.to_string())?;
    let faces: Vec<String> = FACES.iter().map(|(w, _, _)| format!("\"{w}\"")).collect();
    let styles: Vec<String> = STYLES.iter().map(|s| format!("\"{}\"", s.id)).collect();
    fs::write(
        out.join("face-sheet.json"),
        format!(
            "{{\"adapter\":\"{}\",\"size\":{size},\"reduced_motion\":{},\"colors\":[\"#cadcfc\",\"#a0b9d1\"],\"faces\":[{}],\"styles\":[{}]}}\n",
            gpu.adapter,
            !picker,
            faces.join(","),
            styles.join(",")
        ),
    )
    .map_err(|e| e.to_string())
}

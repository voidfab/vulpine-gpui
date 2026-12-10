//! Auto-tune on vulpi's own voice. Short TTS lines and a longer hook line, each pitch-tracked
//! (vulpine_gpui_music::pitch) and retuned by TD-PSOLA (vulpine_gpui_music::tune) so the voice stays vulpi's: (a) the
//! lines dry, (b) hard-tuned to A minor with retune 0, (c) gently tuned, (d) the hook line sung on an A minor hook with
//! a third above (b to d each dry and with a light reverb), (f, g) the lines tidied as speech, steady and lively, (e) a
//! 70 BPM witch-house track with the sung hook on top and the sine-wave chirp choir under it. Each to 48 kHz 24-bit
//! WAV, with a per-clip contact-sheet row and pitch panel (input, target and measured pitch), a stats table with
//! loudness, peak and on-note numbers. An example, never a runtime path: it writes files and plays nothing.
//!
//!     cargo run --release --example render_autotune -- <out dir> [<line.wav> ...]
//!
//! Each line is a PCM WAV from vulpine's own TTS (voice audio never enters git); the last one is the hook line.
//! Without any, the synthetic vowel line of render_voice_textures stands in. Exits 1 when a render is not finite,
//! peaks over the -1 dBFS ceiling or lands outside its loudness bounds.

mod genres;
mod plot;
#[path = "../render_genres/png.rs"]
mod png;
#[path = "../render_genres/sheet.rs"]
mod sheet;
#[path = "../render_voice_textures/voice.rs"]
mod voice;

use std::fmt::Write as _;
use std::path::PathBuf;

use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_audio_io::wav::{self, BitDepth};
use vulpine_gpui_music::analysis::fnv1a;
use vulpine_gpui_music::mix::{gain_to_db, Stereo};

pub const RATE: u32 = 48_000;

fn hash(s: &Stereo) -> u64 {
    fnv1a(&s.left) ^ fnv1a(&s.right).rotate_left(1)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().unwrap_or_else(|| "autotune-out".to_string()));
    let mut lines = Vec::new();
    for path in args {
        let bytes = std::fs::read(&path).expect("read a line WAV");
        lines.push(voice::read_wav(&bytes).unwrap_or_else(|e| {
            eprintln!("render_autotune: {path}: {e}");
            std::process::exit(2);
        }));
    }
    if lines.is_empty() {
        lines.push(voice::synthetic_line());
    }
    std::fs::create_dir_all(out.join("rows")).expect("create the output folder");
    let started = std::time::Instant::now();
    let n_lines = lines.len();
    let synthetic = lines.iter().all(|l| l.synthetic);
    let material = genres::Material::new(lines);
    // every tuned clip dry (the default) and with the light reverb; the witch-house track keeps its own rooms
    let songs = [
        genres::dry(&material),
        genres::hard(&material, false),
        genres::hard(&material, true),
        genres::gentle(&material, false),
        genres::gentle(&material, true),
        genres::sung(&material, false),
        genres::sung(&material, true),
        genres::speech(&material, false),
        genres::speech(&material, true),
        genres::witch_house(&material),
    ];
    let render_s = started.elapsed().as_secs_f32();
    let mut report = String::new();
    writeln!(
        report,
        "voice: {} ({} line{}, the last the hook) at {} Hz; hook voice median f0 {:.1} Hz; A minor (C major's notes)\n",
        if synthetic { "the synthetic vowel line" } else { "vulpine TTS lines" },
        n_lines,
        if n_lines == 1 { "" } else { "s" },
        material.hook_rate,
        material.voice_hz
    )
    .unwrap();
    writeln!(
        report,
        "| file | clip | BPM | seconds | peak dBFS | LUFS | bounds | fnv1a |"
    )
    .unwrap();
    writeln!(report, "|---|---|---|---|---|---|---|---|").unwrap();
    let mut failed = Vec::new();
    for (k, s) in songs.iter().enumerate() {
        std::fs::write(
            out.join(s.file),
            wav::encode(&[&s.mix.left, &s.mix.right], RATE, BitDepth::Pcm24),
        )
        .expect("write a WAV");
        let peak = s.mix.peak();
        let lufs = loudness::integrated(&[&s.mix.left, &s.mix.right], RATE) as f32;
        let finite = s.mix.left.iter().chain(&s.mix.right).all(|v| v.is_finite());
        let (lo, hi) = s.lufs_bounds;
        if !finite || peak > genres::CEILING + 1e-6 || !(lo..=hi).contains(&lufs) {
            failed.push(format!(
                "{}: finite {finite}, peak {peak}, {lufs} LUFS outside {lo}..{hi}",
                s.file
            ));
        }
        writeln!(
            report,
            "| {} | {} | {} | {:.2} | {:.2} | {:.1} | {lo}..{hi} | {:016x} |",
            s.file,
            s.name,
            s.bpm,
            s.mix.frames() as f32 / RATE as f32,
            gain_to_db(peak),
            lufs,
            hash(&s.mix)
        )
        .unwrap();
        let id = (b'a' + k as u8) as char;
        std::fs::write(
            out.join("rows").join(format!("{id}-sheet.png")),
            sheet::contact_sheet(std::slice::from_ref(s), RATE),
        )
        .expect("write a sheet row");
        std::fs::write(
            out.join("rows").join(format!("{id}-pitch.png")),
            plot::pitch_panel(s, RATE),
        )
        .expect("write a pitch panel");
    }
    writeln!(
        report,
        "\nOn note: the pitch measured on each result against the note it was pulled to (the dry lines: against the \
         nearest A minor note), over the frames voiced in both.\n"
    )
    .unwrap();
    writeln!(
        report,
        "| clip | line | frames | median cents | p90 cents | within 20 cents |"
    )
    .unwrap();
    writeln!(report, "|---|---|---|---|---|---|").unwrap();
    for s in songs.iter().filter(|s| s.bpm == 0.0) {
        for (k, v) in s.vocals.iter().enumerate() {
            let (frames, med, p90, within) = genres::on_note(v);
            writeln!(
                report,
                "| {} | {} | {frames} | {med:.1} | {p90:.1} | {:.0}% |",
                s.name,
                k + 1,
                within * 100.0
            )
            .unwrap();
        }
    }
    writeln!(
        report,
        "\nReverb: dry clips have none; \"light reverb\" is Freeverb at room 0.35, damp 0.5, wet 0.05 beside the full dry \
         signal (the first clips had room 0.6 to 0.82, wet 0.12 to 0.22 over dry 0.75).\n\nrendered in {render_s:.1} s at {RATE} Hz, 24-bit stereo; master ceiling -1 dBFS. Pitch panels: grey the \
         input's pitch, orange the target note, cyan the pitch measured on the result; faint lines the A minor notes, \
         A brighter."
    )
    .unwrap();
    std::fs::write(out.join("autotune-stats.md"), &report).expect("write the stats");
    print!("{report}");
    if !failed.is_empty() {
        eprintln!("render_autotune: out of bounds:\n{}", failed.join("\n"));
        std::process::exit(1);
    }
}

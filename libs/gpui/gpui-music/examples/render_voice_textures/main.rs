//! Vulpi's own words as music. A witch-house track whose hook is a TTS line sung as a four-sine pentatonic choir over
//! chopped 16th-note textures of the same line, an ambient variant on a vowel-filtered pad, and the line beside its
//! choirs; each to 48 kHz 24-bit WAV, with a reel of all three, a waveform and spectrogram contact sheet and a stats
//! table. An example, never a runtime path: it writes files and plays nothing.
//!
//!     cargo run --release --example render_voice_textures -- <out dir> [<voice.wav>]
//!
//! The voice is a PCM WAV of one spoken line from vulpine's own TTS; voice audio never enters git. Without one, a
//! synthetic vowel line stands in. Exits 1 when a render is not finite, peaks over the -1 dBFS ceiling or lands
//! outside its loudness bounds.

mod genres;
#[path = "../render_genres/png.rs"]
mod png;
#[path = "../render_genres/sheet.rs"]
mod sheet;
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
    let out = PathBuf::from(
        args.next()
            .unwrap_or_else(|| "voice-textures-out".to_string()),
    );
    let voice = match args.next() {
        Some(path) => {
            let bytes = std::fs::read(&path).expect("read the voice WAV");
            voice::read_wav(&bytes).unwrap_or_else(|e| {
                eprintln!("render_voice_textures: {path}: {e}");
                std::process::exit(2);
            })
        }
        None => voice::synthetic_line(),
    };
    std::fs::create_dir_all(&out).expect("create the output folder");
    let started = std::time::Instant::now();
    let material = genres::Material::new(&voice);
    let songs = [
        genres::witch_house(&material),
        genres::ambient(&material),
        genres::stems(&material),
    ];
    let render_s = started.elapsed().as_secs_f32();
    let mut report = String::new();
    writeln!(
        report,
        "voice: {} at {} Hz, {:.2} s; choir: 4 sines, C major pentatonic, {} frames of {:.2} ms\n",
        if voice.synthetic {
            "the synthetic vowel line"
        } else {
            "a vulpine TTS line"
        },
        voice.rate,
        voice.samples.len() as f32 / voice.rate as f32,
        material.tracks.frames(),
        material.tracks.hop_s * 1000.0
    )
    .unwrap();
    writeln!(
        report,
        "| file | track | BPM | bars | seconds | peak dBFS | LUFS | bounds | fnv1a |"
    )
    .unwrap();
    writeln!(report, "|---|---|---|---|---|---|---|---|---|").unwrap();
    let mut failed = Vec::new();
    for s in &songs {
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
            "| {} | {} | {} | {} | {:.2} | {:.2} | {:.1} | {lo}..{hi} | {:016x} |",
            s.file,
            s.name,
            s.bpm,
            s.bars,
            s.mix.frames() as f32 / RATE as f32,
            gain_to_db(peak),
            lufs,
            hash(&s.mix)
        )
        .unwrap();
    }
    let reel = Stereo::concat(&songs.iter().map(|s| &s.mix).collect::<Vec<_>>(), 1.0);
    std::fs::write(
        out.join("voice-textures-reel.wav"),
        wav::encode(&[&reel.left, &reel.right], RATE, BitDepth::Pcm24),
    )
    .expect("write the reel");
    writeln!(
        report,
        "| voice-textures-reel.wav | all three, 1 s apart | | | {:.2} | {:.2} | {:.1} | | {:016x} |",
        reel.frames() as f32 / RATE as f32,
        gain_to_db(reel.peak()),
        loudness::integrated(&[&reel.left, &reel.right], RATE) as f32,
        hash(&reel)
    )
    .unwrap();
    std::fs::write(
        out.join("voice-textures-contact-sheet.png"),
        sheet::contact_sheet(&songs, RATE),
    )
    .expect("write the contact sheet");
    writeln!(
        report,
        "\nrendered in {render_s:.1} s at {RATE} Hz, 24-bit stereo; master ceiling -1 dBFS"
    )
    .unwrap();
    std::fs::write(out.join("voice-textures-stats.md"), &report).expect("write the stats");
    print!("{report}");
    if !failed.is_empty() {
        eprintln!(
            "render_voice_textures: out of bounds:\n{}",
            failed.join("\n")
        );
        std::process::exit(1);
    }
}

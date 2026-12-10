//! Eight bars per genre rendered to 48 kHz WAV for listening, the four in one reel with a second of silence between
//! them, a waveform and spectrogram contact sheet, and a stats table. The patterns are written here; nothing is copied
//! from any song. An example, never a runtime path: it writes files and plays nothing.
//!
//!     cargo run --release --example render_genres -- <out dir>
//!
//! Exits 1 when a render is not finite, peaks over the -1 dBFS ceiling or lands outside its loudness bounds.

mod genres;
mod png;
mod sheet;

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
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "genres-out".to_string()),
    );
    std::fs::create_dir_all(&out).expect("create the output folder");
    let started = std::time::Instant::now();
    let songs = [
        genres::dubstep(),
        genres::witch_house(),
        genres::dark_ambient(),
        genres::chip(),
    ];
    let render_s = started.elapsed().as_secs_f32();
    let mut report = String::new();
    let mut failed = Vec::new();
    writeln!(
        report,
        "| file | genre | BPM | bars | seconds | peak dBFS | LUFS | bounds | fnv1a |"
    )
    .unwrap();
    writeln!(report, "|---|---|---|---|---|---|---|---|---|").unwrap();
    for s in &songs {
        let bytes = wav::encode(&[&s.mix.left, &s.mix.right], RATE, BitDepth::Pcm24);
        std::fs::write(out.join(s.file), bytes).expect("write a WAV");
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
        out.join("genres-reel.wav"),
        wav::encode(&[&reel.left, &reel.right], RATE, BitDepth::Pcm24),
    )
    .expect("write the reel");
    writeln!(
        report,
        "| genres-reel.wav | all four, 1 s apart | | | {:.2} | {:.2} | {:.1} | | {:016x} |",
        reel.frames() as f32 / RATE as f32,
        gain_to_db(reel.peak()),
        loudness::integrated(&[&reel.left, &reel.right], RATE) as f32,
        hash(&reel)
    )
    .unwrap();
    let png = sheet::contact_sheet(&songs, RATE);
    std::fs::write(out.join("genres-contact-sheet.png"), png).expect("write the contact sheet");
    writeln!(
        report,
        "\nrendered in {render_s:.1} s at {RATE} Hz, 24-bit stereo; master ceiling -1 dBFS"
    )
    .unwrap();
    std::fs::write(out.join("genres-stats.md"), &report).expect("write the stats");
    print!("{report}");
    if !failed.is_empty() {
        eprintln!("render_genres: out of bounds:\n{}", failed.join("\n"));
        std::process::exit(1);
    }
}

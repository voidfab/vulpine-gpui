//! The ear test: every cue of the default palette and the bubble theme at three emphases, rendered to files for a
//! person's ears. Nothing here plays a sound.
//!
//!     cargo run --release --manifest-path libs/gpui/gpui-cues/Cargo.toml --example reel -- <out dir>
//!
//! Writes, under <out dir>:
//! - `wav/<theme>/<nn>-<cue>-<emphasis>.wav`: one play each, exact (no strike), 48 kHz 16-bit stereo;
//! - `reel.wav`: all of them in order, each followed by 600 ms of silence (a second between themes), and
//!   `reel-index.txt` beside it: when each sound starts, with no spoken word in the reel;
//! - `sheet-<theme>/<nn>-<cue>.png`: each cue at normal emphasis as a waveform over a spectrogram (50 Hz to 16 kHz,
//!   log), on one 1.8 s time scale so lengths compare.

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_audio_io::wav::{self, BitDepth};
use vulpine_gpui_cues::{Cue, Emphasis, Play, Renderer, SoundTheme, LEVEL_WINDOW_SECONDS};

#[path = "common/bands.rs"]
mod bands;
#[path = "common/sheet.rs"]
mod sheet;

const RATE: u32 = 48_000;
const THEMES: [&str; 2] = ["default", "bubble"];
const GAP_SECONDS: f64 = 0.6;
const THEME_GAP_SECONDS: f64 = 1.0;

const SHEET_SECONDS: f64 = 1.8;
/// Where a voice talks (telephone band): how much of each cue lands there is in the index.
const SPEECH_BAND: (f64, f64) = (300.0, 3400.0);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "gpui-cues-reel".into()),
    );
    let renderer = Renderer::new(RATE);
    let mut reel: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
    let mut index = String::from(
        "vulpine-gpui-cues ear-test reel: 48 kHz 16-bit stereo, each sound followed by 600 ms of silence, one second between \
         themes. Exact plays (no per-play strike). Start time, theme, cue, emphasis, length, K-weighted level, the share \
         of its energy below 300 Hz, in 300 Hz-3.4 kHz (where a voice talks) and above, its centroid and the band \
         holding the middle 80 % of it.\n\n",
    );
    for (t, name) in THEMES.iter().enumerate() {
        let theme = SoundTheme::builtin(name).ok_or("a built-in theme")?;
        if t > 0 {
            silence(&mut reel, THEME_GAP_SECONDS);
        }
        let folder = out.join("wav").join(name);
        fs::create_dir_all(&folder)?;
        for (n, cue) in Cue::ALL.into_iter().enumerate() {
            for emphasis in Emphasis::ALL {
                let [left, right] =
                    renderer.render_stereo(&theme, cue, &Play::new(emphasis).exact());
                let file = folder.join(format!("{:02}-{cue}-{emphasis}.wav", n + 1));
                fs::write(&file, wav::encode(&[&left, &right], RATE, BitDepth::Pcm16))?;
                let start = reel[0].len() as f64 / f64::from(RATE);
                let bands = bands::bands(&left, RATE, SPEECH_BAND);
                writeln!(
                    index,
                    "{}  {name:<8} {cue:<10} {emphasis:<7} {:.3} s  {:6.1} LUFS  below {:3.0}% speech {:3.0}% above {:3.0}%  centroid {:5.0} Hz  80% in {:.0}-{:.0} Hz",
                    clock(start),
                    left.len() as f64 / f64::from(RATE),
                    loudness::loudest(&left, RATE, LEVEL_WINDOW_SECONDS),
                    bands.below * 100.0,
                    bands.inside * 100.0,
                    bands.above * 100.0,
                    bands.centroid,
                    bands.low,
                    bands.high,
                )?;
                reel[0].extend_from_slice(&left);
                reel[1].extend_from_slice(&right);
                silence(&mut reel, GAP_SECONDS);
            }
            let sheet_dir = out.join(format!("sheet-{name}"));
            fs::create_dir_all(&sheet_dir)?;
            let mono = renderer.render(&theme, cue, &Play::new(Emphasis::Normal).exact());
            sheet::write_png(
                &sheet_dir.join(format!("{:02}-{cue}.png", n + 1)),
                &sheet::picture(&mono, RATE, SHEET_SECONDS, &[]),
            )?;
        }
    }
    fs::write(
        out.join("reel.wav"),
        wav::encode(&[&reel[0], &reel[1]], RATE, BitDepth::Pcm16),
    )?;
    fs::write(out.join("reel-index.txt"), index)?;
    println!(
        "wrote {} cues x {} emphases x {} themes and a {:.1} s reel to {}",
        Cue::ALL.len(),
        Emphasis::ALL.len(),
        THEMES.len(),
        reel[0].len() as f64 / f64::from(RATE),
        out.display()
    );
    Ok(())
}

fn silence(reel: &mut [Vec<f32>; 2], seconds: f64) {
    let samples = (seconds * f64::from(RATE)).round() as usize;
    for channel in reel {
        channel.resize(channel.len() + samples, 0.0);
    }
}

fn clock(seconds: f64) -> String {
    let millis = (seconds * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}.{:03}",
        millis / 60_000,
        (millis / 1000) % 60,
        millis % 1000
    )
}

//! A theme heard in a scripted sequence: a plain-text score places cues on a timeline, each at the level it should
//! play at, optionally over a speech-shaped stand-in for a voice (shaped noise and tones; no voice, no speech model),
//! and the example renders the mix, one file per sound, a picture of each and an index of where every sound starts,
//! how loud it is and where its energy sits against the speech band. Writes files only; nothing here plays a sound.
//!
//!     cargo run --release --manifest-path libs/gpui/gpui-cues/Cargo.toml --example score -- <score.txt> <out dir> <theme.json>...
//!
//! Several scores may be given at once, joined by commas (`a.txt,b.txt`); each renders against every theme.
//!
//! A score is one item per line (`#` starts a comment):
//!
//!     title <words>                       the index's first line
//!     section <words>                     a heading in the index
//!     <when> <cue> <emphasis> <level> [back] [on|on-hiss] | <label>
//!     <when> bed <seconds> <level> [seed] | <label>
//!
//! `<when>` is `@12.5` (seconds from the start), `+0.6` (after the previous item ends) or `^0.12` (after the previous
//! item starts). `<level>` is the K-weighted level of the item's loudest 100 ms in LUFS (each sound is scaled to it),
//! or `=` for as rendered. `back` plays the cue going back. A `bed` is the voice stand-in (examples/common/stand_in.rs).
//! `on` moves a cue so its energy lands on the loudest syllable of the latest bed within 0.35 s of where it was
//! written (or the nearest syllable when none is that close); `on-hiss` on the loudest consonant (an `s`, `sh` or
//! `f`) there instead, the hardest place for a cue above the voice to be heard.
//!
//! Writes, under <out dir>/<theme name>/ for each theme (files named after the score file's stem):
//! - `<stem>.wav`: the mix, 48 kHz 16-bit stereo, and `<stem>-small-speaker.wav`, the mix through a 200 Hz high-pass
//!   (what a small speaker keeps);
//! - `<stem>-index.txt` and `<stem>-index.tsv`: per item its start, label, cue, emphasis, length, level, peak and
//!   crest, its bands, its share in 3.5-6 kHz, how much quieter a small speaker plays it, its centroid early and late
//!   (which way its pitch moves) and, for a cue placed on a bed, how far it sits over the bed in the octave where it
//!   gets out most;
//! - `<stem>-sounds/<nn>-<label>.wav` and `.png`: each item alone at its level, and its waveform over its spectrogram with
//!   the speech band's edges (300 Hz and 3.4 kHz) dotted across it.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use vulpine_gpui_audio_io::loudness;
use vulpine_gpui_audio_io::wav::{self, BitDepth};
use vulpine_gpui_cues::{Cue, Emphasis, Play, Renderer, SoundTheme, LEVEL_WINDOW_SECONDS};

#[path = "common/bands.rs"]
mod bands;
#[path = "common/measure.rs"]
mod measure;
#[path = "common/sheet.rs"]
mod sheet;
#[path = "common/stand_in.rs"]
mod stand_in;

use measure::{energy_centre, over_bed, snapped, window, Snap, MARGIN_SECONDS};

const RATE: u32 = 48_000;
/// Where a voice talks (the telephone band).
const SPEECH_BAND: (f64, f64) = (300.0, 3400.0);
/// Where a small speaker still plays a sound that is felt more than heard: its upper anchor.
const ANCHOR_BAND: (f64, f64) = (3500.0, 6000.0);
/// The shortest picture, so short sounds compare on one scale.
const SHEET_SECONDS: f64 = 0.6;

#[derive(Clone, Debug)]
enum What {
    Cue {
        cue: Cue,
        emphasis: Emphasis,
        back: bool,
        on: Option<Snap>,
    },
    Bed {
        seconds: f64,
        seed: u32,
    },
}

#[derive(Clone, Debug)]
struct Item {
    start: f64,
    what: What,
    level: Option<f64>,
    label: String,
}

enum Line {
    Title(String),
    Section(String),
    Item(Item),
}

/// One item's measures, for the index.
struct Measures {
    seconds: f64,
    level: f64,
    peak: f64,
    bands: bands::Bands,
    anchor: f64,
    small_drop: f64,
    early: f64,
    late: f64,
    /// The best octave band over the bed (dB and the band's center), as played and through a small speaker.
    margin: Option<((f64, f64), (f64, f64))>,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [score_paths, out, themes @ ..] = args.as_slice() else {
        return Err("usage: score <score.txt>[,<score.txt>...] <out dir> <theme.json>...".into());
    };
    if themes.is_empty() {
        return Err("usage: score <score.txt>[,<score.txt>...] <out dir> <theme.json>...".into());
    }
    for score_path in score_paths.split(',') {
        let score_text = fs::read_to_string(score_path)?;
        let stem = Path::new(score_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("score")
            .to_string();
        for theme_path in themes {
            let theme = SoundTheme::from_json(&fs::read_to_string(theme_path)?)
                .map_err(|e| format!("{theme_path}: {e}"))?;
            let lines = parse(&score_text, &theme).map_err(|e| format!("{score_path}: {e}"))?;
            render_score(
                &theme,
                &lines,
                &stem,
                &PathBuf::from(out).join(theme.name()),
            )?;
        }
    }
    Ok(())
}

/// One theme through the score: the mix, the index and each sound alone, under `out`.
fn render_score(
    theme: &SoundTheme,
    lines: &[Line],
    stem: &str,
    out: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let sounds = out.join(format!("{stem}-sounds"));
    fs::create_dir_all(&sounds)?;

    let renderer = Renderer::new(RATE);
    let mut mix: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
    let mut index = String::new();
    let mut tsv = String::from(
        "start_s\tlabel\tcue\temphasis\tback\tlength_s\tlufs_loudest_100ms\tpeak_dbfs\tcrest_db\tbelow_300\tspeech_300_3400\tabove_3400\tanchor_3500_6000\tsmall_speaker_drop_db\tcentroid_hz\tp10_hz\tp90_hz\tcentroid_early_hz\tcentroid_late_hz\tover_bed_db\n",
    );
    writeln!(index, "theme: {} ({})", theme.name(), theme.about())?;
    writeln!(
        index,
        "48 kHz 16-bit stereo. Per item: start, label, cue/emphasis, length, level (K-weighted, loudest 100 ms), sample \
         peak and crest (peak over level), the share of energy below 300 Hz / in 300 Hz-3.4 kHz (where a voice talks) / \
         above 3.4 kHz, the share in 3.5-6 kHz (the upper anchor a small speaker keeps), how much quieter it plays \
         through a 200 Hz high-pass (a small speaker), the band holding the middle 80 % of its energy, its centroid in \
         its first 20 ms and at 30-70 ms (which way it moves) and, for a cue placed on the voice stand-in, how far its \
         first 150 ms sit over the stand-in in the octave band where the cue gets out most, as played and \
         through the 200 Hz high-pass.\n"
    )?;
    let mut bed: Option<(f64, Vec<f32>)> = None;
    let mut n = 0;
    for line in lines {
        let item = match line {
            Line::Title(words) => {
                index.insert_str(0, &format!("{words}\n"));
                continue;
            }
            Line::Section(words) => {
                writeln!(index, "\n-- {words}")?;
                continue;
            }
            Line::Item(item) => item,
        };
        n += 1;
        let [mut left, mut right] = match &item.what {
            What::Cue {
                cue,
                emphasis,
                back,
                ..
            } => {
                let mut play = Play::new(*emphasis).seed(n);
                if *back {
                    play = play.back();
                }
                renderer.render_stereo(theme, *cue, &play)
            }
            What::Bed { seconds, seed } => {
                let samples = stand_in::stand_in(*seconds, *seed, RATE).samples;
                [samples.clone(), samples]
            }
        };
        let rendered = loudness::loudest(&left, RATE, LEVEL_WINDOW_SECONDS);
        if let Some(target) = item.level {
            let gain = 10f64.powf((target - rendered) / 20.0) as f32;
            for sample in left.iter_mut().chain(right.iter_mut()) {
                *sample *= gain;
            }
        }
        let on_bed = matches!(&item.what, What::Cue { on: Some(_), .. });
        let measures = measure(&left, &right, item.start, bed.as_ref().filter(|_| on_bed));
        if let What::Bed { .. } = item.what {
            bed = Some((item.start, left.clone()));
        }
        write_index_row(&mut index, &mut tsv, item, &measures)?;
        let name = format!("{n:02}-{}", slug(&item.label));
        fs::write(
            sounds.join(format!("{name}.wav")),
            wav::encode(&[&left, &right], RATE, BitDepth::Pcm16),
        )?;
        sheet::write_png(
            &sounds.join(format!("{name}.png")),
            &sheet::picture(
                &left,
                RATE,
                measures.seconds.max(SHEET_SECONDS),
                &[SPEECH_BAND.0, SPEECH_BAND.1],
            ),
        )?;
        let at = (item.start * f64::from(RATE)).round() as usize;
        for (channel, samples) in mix.iter_mut().zip([&left, &right]) {
            if channel.len() < at + samples.len() {
                channel.resize(at + samples.len(), 0.0);
            }
            for (out, sample) in channel[at..].iter_mut().zip(samples.iter()) {
                *out += sample;
            }
        }
    }
    let peak = loudness::peak(&mix[0]).max(loudness::peak(&mix[1]));
    if peak > 0.98 {
        let gain = 0.98 / peak;
        for sample in mix.iter_mut().flatten() {
            *sample *= gain;
        }
        writeln!(
            index,
            "\nthe mix peaked at {peak:.3}; scaled by {gain:.3} to stay under full scale"
        )?;
    }
    for channel in &mut mix {
        channel.resize(channel.len() + RATE as usize / 2, 0.0);
    }
    fs::write(
        out.join(format!("{stem}.wav")),
        wav::encode(&[&mix[0], &mix[1]], RATE, BitDepth::Pcm16),
    )?;
    let small = [
        stand_in::small_speaker(&mix[0], RATE),
        stand_in::small_speaker(&mix[1], RATE),
    ];
    fs::write(
        out.join(format!("{stem}-small-speaker.wav")),
        wav::encode(&[&small[0], &small[1]], RATE, BitDepth::Pcm16),
    )?;
    fs::write(out.join(format!("{stem}-index.txt")), index)?;
    fs::write(out.join(format!("{stem}-index.tsv")), tsv)?;
    println!(
        "wrote {n} items, a {:.1} s mix, to {}",
        mix[0].len() as f64 / f64::from(RATE),
        out.display()
    );
    Ok(())
}

/// An item's measures; `bed` is the latest bed (its start and samples at their level) when the item is a cue placed
/// on it.
fn measure(left: &[f32], right: &[f32], start: f64, bed: Option<&(f64, Vec<f32>)>) -> Measures {
    let level = loudness::loudest(left, RATE, LEVEL_WINDOW_SECONDS);
    let peak = 20.0
        * f64::from(loudness::peak(left).max(loudness::peak(right)))
            .max(1e-9)
            .log10();
    let bands = bands::bands(left, RATE, SPEECH_BAND);
    let anchor = bands::bands(left, RATE, ANCHOR_BAND).inside;
    let small = stand_in::small_speaker(left, RATE);
    let small_drop = level - loudness::loudest(&small, RATE, LEVEL_WINDOW_SECONDS);
    let early = bands::bands(window(left, RATE, 0.0, 0.02), RATE, SPEECH_BAND).centroid;
    let late = bands::bands(window(left, RATE, 0.03, 0.07), RATE, SPEECH_BAND).centroid;
    let margin = bed.map(|(bed_start, bed)| {
        let heard = window(left, RATE, 0.0, MARGIN_SECONDS);
        let offset = start - bed_start;
        let under = window(bed, RATE, offset, offset + MARGIN_SECONDS);
        let full = over_bed(heard, under, RATE);
        let small = over_bed(
            &stand_in::small_speaker(heard, RATE),
            &stand_in::small_speaker(under, RATE),
            RATE,
        );
        (full, small)
    });
    Measures {
        seconds: left.len() as f64 / f64::from(RATE),
        level,
        peak,
        bands,
        anchor,
        small_drop,
        early,
        late,
        margin,
    }
}

/// The item's line in the index and its row in the TSV.
fn write_index_row(
    index: &mut String,
    tsv: &mut String,
    item: &Item,
    m: &Measures,
) -> std::fmt::Result {
    let (kind, emphasis, back) = match &item.what {
        What::Cue {
            cue,
            emphasis,
            back,
            ..
        } => (cue.name().to_string(), emphasis.name(), *back),
        What::Bed { .. } => ("bed".to_string(), "-", false),
    };
    let cue_column = if back {
        format!("{kind}/{emphasis}/back")
    } else if emphasis == "-" {
        kind.clone()
    } else {
        format!("{kind}/{emphasis}")
    };
    let margin_words = m.margin.map_or(String::new(), |((db, centre), (small, small_centre))| {
        format!(
            "  over the bed: {db:+5.1} dB in the {centre:.0} Hz octave (small speaker {small:+5.1} dB at {small_centre:.0} Hz)"
        )
    });
    writeln!(
        index,
        "{}  {:<34} {:<22} {:.3} s {:6.1} LUFS  peak {:6.1} dBFS (crest {:4.1})  below {:3.0}% speech {:3.0}% above {:3.0}%  3.5-6k {:3.0}%  small speaker -{:4.1} dB  80% in {:.0}-{:.0} Hz  moves {:.0}->{:.0} Hz{margin_words}",
        clock(item.start),
        item.label,
        cue_column,
        m.seconds,
        m.level,
        m.peak,
        m.peak - m.level,
        m.bands.below * 100.0,
        m.bands.inside * 100.0,
        m.bands.above * 100.0,
        m.anchor * 100.0,
        m.small_drop,
        m.bands.low,
        m.bands.high,
        m.early,
        m.late,
    )?;
    writeln!(
        tsv,
        "{:.3}\t{}\t{kind}\t{emphasis}\t{back}\t{:.3}\t{:.2}\t{:.2}\t{:.2}\t{:.4}\t{:.4}\t{:.4}\t{:.4}\t{:.2}\t{:.0}\t{:.0}\t{:.0}\t{:.0}\t{:.0}\t{}",
        item.start,
        item.label,
        m.seconds,
        m.level,
        m.peak,
        m.peak - m.level,
        m.bands.below,
        m.bands.inside,
        m.bands.above,
        m.anchor,
        m.small_drop,
        m.bands.centroid,
        m.bands.low,
        m.bands.high,
        m.early,
        m.late,
        m.margin.map_or(String::new(), |((db, centre), (small, small_centre))| format!(
            "{db:.2} at {centre:.0} Hz; small speaker {small:.2} at {small_centre:.0} Hz"
        )),
    )
}

fn parse(text: &str, theme: &SoundTheme) -> Result<Vec<Line>, String> {
    let mut lines = Vec::new();
    let (mut last_start, mut last_end) = (0.0f64, 0.0f64);
    let mut bed: Option<(f64, stand_in::StandIn)> = None;
    let renderer = Renderer::new(RATE);
    for (number, raw) in text.lines().enumerate() {
        let at = |problem: String| format!("line {}: {problem}", number + 1);
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(words) = line.strip_prefix("title ") {
            lines.push(Line::Title(words.trim().to_string()));
            continue;
        }
        if let Some(words) = line.strip_prefix("section ") {
            lines.push(Line::Section(words.trim().to_string()));
            continue;
        }
        let (fields, label) = match line.split_once('|') {
            Some((fields, label)) => (fields, label.trim().to_string()),
            None => (line, String::new()),
        };
        let fields: Vec<&str> = fields.split_whitespace().collect();
        let [when, kind, rest @ ..] = fields.as_slice() else {
            return Err(at(format!("{raw:?} is not an item")));
        };
        let number_of = |text: &str, what: &str| -> Result<f64, String> {
            text.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or_else(|| at(format!("{what} {text:?} is not a number")))
        };
        let offset = number_of(&when[1..], "time")?;
        let mut start = match when.chars().next() {
            Some('@') => offset,
            Some('+') => last_end + offset,
            Some('^') => last_start + offset,
            _ => return Err(at(format!("time {when:?} starts with @, + or ^"))),
        };
        let level_of = |text: &str| -> Result<Option<f64>, String> {
            if text == "=" {
                Ok(None)
            } else {
                number_of(text, "level").map(Some)
            }
        };
        let (what, level, seconds) = if *kind == "bed" {
            let [seconds, level, seed @ ..] = rest else {
                return Err(at("a bed is `bed <seconds> <level> [seed]`".into()));
            };
            let seconds = number_of(seconds, "bed length")?;
            if !(0.1..=120.0).contains(&seconds) {
                return Err(at(format!("a bed of {seconds} s is outside 0.1 to 120 s")));
            }
            let seed = match seed {
                [] => 1,
                [seed] => seed.parse().map_err(|_| at(format!("seed {seed:?}")))?,
                _ => return Err(at("a bed takes one seed at most".into())),
            };
            bed = Some((start, stand_in::stand_in(seconds, seed, RATE)));
            (What::Bed { seconds, seed }, level_of(level)?, seconds)
        } else {
            let cue = Cue::from_name(kind).ok_or_else(|| at(format!("{kind:?} is not a cue")))?;
            let [emphasis, level, flags @ ..] = rest else {
                return Err(at(
                    "a cue is `<cue> <emphasis> <level> [back] [on|on-hiss]`".into(),
                ));
            };
            let emphasis = Emphasis::from_name(emphasis)
                .ok_or_else(|| at(format!("{emphasis:?} is not an emphasis")))?;
            let (mut back, mut on) = (false, None);
            for flag in flags {
                match *flag {
                    "back" => back = true,
                    "on" => on = Some(Snap::Loud),
                    "on-hiss" => on = Some(Snap::Hiss),
                    other => return Err(at(format!("unknown flag {other:?}"))),
                }
            }
            let mut play = Play::new(emphasis).exact();
            if back {
                play = play.back();
            }
            // the exact play's length: a varied play rings a little longer or shorter
            let exact = renderer.render(theme, cue, &play);
            if let Some(snap) = on {
                let (bed_start, stand) = bed
                    .as_ref()
                    .ok_or_else(|| at("`on` needs a bed before it".into()))?;
                let centre = energy_centre(&exact, RATE);
                start = snapped(stand, *bed_start, start + centre, snap)
                    .ok_or_else(|| at("the bed has nothing to put it on".to_string()))?
                    - centre;
            }
            let seconds = exact.len() as f64 / f64::from(RATE);
            (
                What::Cue {
                    cue,
                    emphasis,
                    back,
                    on,
                },
                level_of(level)?,
                seconds,
            )
        };
        last_start = start;
        last_end = start + seconds;
        lines.push(Line::Item(Item {
            start,
            what,
            level,
            label,
        }));
    }
    Ok(lines)
}

fn slug(label: &str) -> String {
    let mut out = String::new();
    for c in label.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "item".into()
    } else {
        out.chars().take(40).collect()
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

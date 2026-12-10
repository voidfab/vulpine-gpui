//! The speech polish on a folder of TTS lines, through the stream (the path a device would run). For each WAV: the line
//! tidied by Polish::steady, :clean and ::lively (16-bit mono WAVs beside a pitch CSV), and one JSON row of what
//! changed: the contour's frame-to-frame roughness, pitch breaks and octave slips before and after (as measured, and as
//! the whole-signal plan asks), how far the pitch was moved, the level, and the stream's cost in milliseconds per
//! second of audio. An example, never a runtime path: it reads and writes files and plays nothing.
//!
//!     cargo run --release --example polish_lines -- <out dir> <line.wav> [<line.wav> ...]

#[path = "../render_genres/png.rs"]
mod png;

use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use vulpine_gpui_music::pitch::{cents, track, PitchParams, PitchTrack};
use vulpine_gpui_music::stream::TuneStream;
use vulpine_gpui_music::tune::{tune, Polish, TuneParams};

/// What a pitch track says about a line's contour.
struct Contour {
    voiced: usize,
    median_hz: f32,
    /// The mean |second difference| of the pitch over three neighbouring voiced frames, in cents.
    roughness: f32,
    /// Frame-to-frame moves over 200 cents inside a voiced run (and of those, the ones over 900: octave slips).
    breaks: usize,
    slips: usize,
    /// Unvoiced gaps under 30 ms between voiced frames.
    dropouts: usize,
    /// The spread of the pitch in cents (standard deviation around the mean).
    spread: f32,
}

fn contour(t: &PitchTrack) -> Contour {
    let f = &t.frames;
    let hz: Vec<f32> = f.iter().filter(|f| f.voiced).map(|f| f.hz).collect();
    let mut sorted = hz.clone();
    sorted.sort_by(f32::total_cmp);
    let median_hz = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    let (mut rough, mut triples, mut breaks, mut slips, mut dropouts) = (0.0f32, 0usize, 0, 0, 0);
    for i in 1..f.len() {
        if f[i].voiced && f[i - 1].voiced {
            let step = cents(f[i].hz, f[i - 1].hz).abs();
            if step > 200.0 {
                breaks += 1;
            }
            if step > 900.0 {
                slips += 1;
            }
            if i + 1 < f.len() && f[i + 1].voiced && step <= 200.0 {
                let next = cents(f[i + 1].hz, f[i].hz);
                if next.abs() <= 200.0 {
                    rough += (next - cents(f[i].hz, f[i - 1].hz)).abs();
                    triples += 1;
                }
            }
        }
    }
    for run in t.voiced_runs().windows(2) {
        if run[1].start - run[0].end < 6 {
            dropouts += 1;
        }
    }
    let mean = hz.iter().map(|h| cents(*h, 100.0)).sum::<f32>() / hz.len().max(1) as f32;
    let spread = (hz
        .iter()
        .map(|h| (cents(*h, 100.0) - mean).powi(2))
        .sum::<f32>()
        / hz.len().max(1) as f32)
        .sqrt();
    Contour {
        voiced: hz.len(),
        median_hz,
        roughness: rough / triples.max(1) as f32,
        breaks,
        slips,
        dropouts,
        spread,
    }
}

fn json(c: &Contour) -> String {
    format!(
        "{{\"voiced\":{},\"median_hz\":{:.1},\"roughness_cents\":{:.2},\"breaks\":{},\"slips\":{},\"dropouts\":{},\"spread_cents\":{:.1}}}",
        c.voiced, c.median_hz, c.roughness, c.breaks, c.slips, c.dropouts, c.spread
    )
}

/// x through the stream in 20 ms pushes; (output, wall milliseconds).
fn stream(x: &[f32], rate: u32, params: &TuneParams) -> (Vec<f32>, f64, f32) {
    let mut s = TuneStream::new(rate, params);
    let latency = s.latency_ms();
    let block = (rate / 50) as usize;
    let mut out = vec![0.0f32; x.len()];
    let (mut fed, mut got) = (0usize, 0usize);
    let started = Instant::now();
    while fed < x.len() {
        fed += s.push(&x[fed..(fed + block).min(x.len())]);
        got += s.pull(&mut out[got..]);
    }
    s.finish();
    got += s.pull(&mut out[got..]);
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(got, x.len());
    (out, ms, latency)
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

/// A line read to mono.
struct Line {
    samples: Vec<f32>,
    rate: u32,
}

/// A RIFF WAV of 16- or 24-bit PCM or 32-bit float, averaged to mono (vulpine-gpui-audio-io's reader).
fn read_line(bytes: &[u8]) -> Line {
    let wav = vulpine_gpui_audio_io::wav::decode(bytes).expect("a PCM WAV");
    Line {
        samples: wav.mono(),
        rate: wav.sample_rate,
    }
}

/// How far b's pitch sits from a's over the frames voiced in both: (median, 90th percentile) |cents|.
fn moved(a: &PitchTrack, b: &PitchTrack) -> (f32, f32) {
    let mut d: Vec<f32> = a
        .frames
        .iter()
        .zip(&b.frames)
        .filter(|(a, b)| a.voiced && b.voiced)
        .map(|(a, b)| cents(b.hz, a.hz).abs())
        .collect();
    if d.is_empty() {
        return (0.0, 0.0);
    }
    d.sort_by(f32::total_cmp);
    (d[d.len() / 2], d[d.len() * 9 / 10])
}

/// A pitch panel, 1200 × 240: time across, log frequency up, a faint line every semitone; the raw line's pitch in
/// grey (thick), the steady polish in cyan and the lively one in orange, as measured on each.
fn panel(curves: &[Vec<f32>]) -> Vec<u8> {
    const W: usize = 1200;
    const H: usize = 240;
    let mut rgb = [14u8, 12, 20].repeat(W * H);
    let all: Vec<f32> = curves
        .iter()
        .flatten()
        .copied()
        .filter(|h| *h > 0.0)
        .collect();
    let lo = all.iter().copied().fold(f32::MAX, f32::min).min(400.0) * 0.9;
    let hi = (all.iter().copied().fold(0.0f32, f32::max) * 1.1).max(lo * 1.5);
    let y_of =
        |hz: f32| ((1.0 - (hz / lo).ln() / (hi / lo).ln()) * (H - 1) as f32).round() as isize;
    let mut set = |x: isize, y: isize, c: [u8; 3]| {
        if x >= 0 && (x as usize) < W && y >= 0 && (y as usize) < H {
            let i = (y as usize * W + x as usize) * 3;
            rgb[i..i + 3].copy_from_slice(&c);
        }
    };
    for midi in 24..108 {
        let y = y_of(440.0 * 2f32.powf((midi as f32 - 69.0) / 12.0));
        for x in 0..W as isize {
            set(x, y, [34, 30, 44]);
        }
    }
    let n = curves.iter().map(Vec::len).max().unwrap_or(1).max(1);
    for (curve, colour, half) in [
        (&curves[0], [150u8, 150, 160], 2isize),
        (&curves[1], [80, 220, 240], 1),
        (&curves[3], [240, 128, 48], 0),
    ] {
        for (k, hz) in curve.iter().enumerate() {
            if *hz <= 0.0 {
                continue;
            }
            let x = (k * W / n) as isize;
            let y = y_of(*hz);
            for dy in -half..=half {
                for dx in 0..(W / n).max(2) as isize {
                    set(x + dx, y + dy, colour);
                }
            }
        }
    }
    png::encode_rgb(W as u32, H as u32, &rgb)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = std::path::PathBuf::from(
        args.next()
            .expect("usage: polish_lines <out dir> <line.wav> ..."),
    );
    std::fs::create_dir_all(&out).expect("create the output folder");
    let mut rows = String::new();
    for path in args {
        let bytes = std::fs::read(&path).expect("read a line WAV");
        let v = read_line(&bytes);
        let stem = Path::new(&path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let pitch = PitchParams::voice(v.rate);
        let raw = track(&v.samples, v.rate, &pitch);
        let secs = v.samples.len() as f64 / v.rate as f64;
        let mut row = format!(
            "{{\"id\":\"{stem}\",\"rate\":{},\"seconds\":{secs:.3},\"raw\":{}",
            v.rate,
            json(&contour(&raw))
        );
        let hz_of = |t: &PitchTrack| -> Vec<f32> {
            t.frames
                .iter()
                .map(|f| if f.voiced { f.hz } else { 0.0 })
                .collect()
        };
        let mut curves = vec![hz_of(&raw)];
        let mut csv = vec![String::new(); raw.frames.len()];
        for (k, f) in raw.frames.iter().enumerate() {
            write!(csv[k], "{k},{:.2}", if f.voiced { f.hz } else { 0.0 }).unwrap();
        }
        for (name, polish) in [
            ("steady", Polish::steady()),
            ("clean", Polish::clean()),
            ("lively", Polish::lively()),
        ] {
            let (y, ms, latency) = stream(&v.samples, v.rate, &TuneParams::speech(polish));
            let t = track(&y, v.rate, &pitch);
            let (med, p90) = moved(&raw, &t);
            // the contour the whole-signal tune asks for: what the polish means to do, before PSOLA does it
            let asked = tune(&v.samples, v.rate, &TuneParams::speech(polish));
            let mut plan = asked.track.clone();
            for (f, hz) in plan.frames.iter_mut().zip(&asked.output_hz) {
                f.voiced = *hz > 0.0;
                f.hz = *hz;
            }
            let err: Vec<f32> = v.samples.iter().zip(&y).map(|(a, b)| a - b).collect();
            write!(
                row,
                ",\"{name}\":{{\"contour\":{},\"plan\":{},\"moved_median_cents\":{med:.1},\"moved_p90_cents\":{p90:.1},\"level_db\":{:.2},\"change_snr_db\":{:.1},\"stream_ms_per_s\":{:.2},\"latency_ms\":{latency:.2}}}",
                json(&contour(&t)),
                json(&contour(&plan)),
                20.0 * (rms(&y) / rms(&v.samples).max(1e-12)).log10(),
                20.0 * (rms(&v.samples) / rms(&err).max(1e-12)).log10(),
                ms / secs
            )
            .unwrap();
            std::fs::write(
                out.join(format!("{stem}.{name}.wav")),
                vulpine_gpui_audio_io::wav::encode(
                    &[&y],
                    v.rate,
                    vulpine_gpui_audio_io::wav::BitDepth::Pcm16,
                ),
            )
            .expect("write a WAV");
            for (k, f) in t.frames.iter().enumerate() {
                let asked_hz = asked.output_hz.get(k).copied().unwrap_or(0.0);
                write!(
                    csv[k],
                    ",{:.2},{asked_hz:.2}",
                    if f.voiced { f.hz } else { 0.0 }
                )
                .unwrap();
            }
            curves.push(hz_of(&t));
        }
        row.push('}');
        std::fs::write(
            out.join(format!("{stem}.f0.csv")),
            format!(
                "frame,raw_hz,steady_hz,steady_plan_hz,clean_hz,clean_plan_hz,lively_hz,lively_plan_hz\n{}\n",
                csv.join("\n")
            ),
        )
        .expect("write the pitch CSV");
        std::fs::write(out.join(format!("{stem}.pitch.png")), panel(&curves))
            .expect("write the pitch panel");
        println!("{row}");
        rows.push_str(&row);
        rows.push('\n');
    }
    std::fs::write(out.join("polish.jsonl"), rows).expect("write the rows");
}

//! The choppiness probe. For each voice line and each tune (unity: the plan held on the voice's own pitch; hard;
//! gentle; sung), what the tune did to the level around every syllable's ends and to the waveform: the energy of each
//! voiced run's tail and head against the dry line, envelope dips, clicks, the plan's pitch steps and, for unity, the
//! signal-to-noise ratio against the dry line. An example, never a runtime path: it reads WAVs, writes one Markdown
//! table and plays nothing. Every tune is run twice: by the tune as left it (before.rs, the control: what was heard) and
//! by today's.
//!
//!     cargo run --release --example tune_probe -- <out.md> <line.wav> [<line.wav> ...]

mod before;

use std::fmt::Write as _;

use vulpine_gpui_music::pitch::{cents, track, PitchParams, PitchTrack};
use vulpine_gpui_music::sws::Scale;
use vulpine_gpui_music::tune::{notes_per_syllable, tune, TuneParams, TuneTarget, Tuned};

/// What a tune did to one line, against the dry line.
#[derive(Default)]
pub struct Chop {
    /// Voiced runs of at least 60 ms.
    pub runs: usize,
    /// Tail energy (the last 30 ms of a run and the 15 ms after it), tuned over dry, in dB: mean and worst.
    pub tail_mean_db: f32,
    pub tail_worst_db: f32,
    /// Runs whose tail lost more than 3 dB.
    pub tails_cut: usize,
    /// The same for each run's first 30 ms (and the 10 ms before it).
    pub head_mean_db: f32,
    pub head_worst_db: f32,
    /// 10 ms envelope frames (every 2.5 ms, where the dry line is above -40 dB of its peak) more than 3 dB under the
    /// dry line's, per second of such frames; and the deepest dip in dB.
    pub dips_per_s: f32,
    pub dip_worst_db: f32,
    /// Where the deepest dip starts, in seconds.
    pub dip_worst_s: f32,
    /// Samples whose second difference is over 2.5 times the dry line's largest within 4 ms, per second.
    pub clicks_per_s: f32,
    /// Plan steps over 60 cents between neighbouring voiced frames, per second of voiced frames.
    pub steps_per_s: f32,
    /// 20 log10(rms(dry) / rms(tuned - dry)) over the whole line.
    pub snr_db: f32,
}

fn energy(x: &[f32], from: isize, to: isize) -> f64 {
    let a = from.clamp(0, x.len() as isize) as usize;
    let b = to.clamp(0, x.len() as isize) as usize;
    x[a..b]
        .iter()
        .map(|v| (*v as f64) * (*v as f64))
        .sum::<f64>()
        + 1e-12
}

pub fn chop(dry: &[f32], out: &[f32], tr: &PitchTrack, plan_hz: &[f32]) -> Chop {
    let rate = tr.rate as f64;
    let ms = |m: f64| (m * rate / 1000.0) as isize;
    let mut c = Chop {
        tail_worst_db: f32::INFINITY,
        head_worst_db: f32::INFINITY,
        ..Chop::default()
    };
    let (mut tails, mut heads) = (0.0f64, 0.0f64);
    for run in tr.voiced_runs() {
        if ((run.end - run.start) * tr.hop) as f64 / rate < 0.06 {
            continue;
        }
        let s = (run.start * tr.hop) as isize;
        let e = ((run.end - 1) * tr.hop) as isize;
        let tail = 10.0
            * (energy(out, e - ms(30.0), e + ms(15.0)) / energy(dry, e - ms(30.0), e + ms(15.0)))
                .log10();
        let head = 10.0
            * (energy(out, s - ms(10.0), s + ms(30.0)) / energy(dry, s - ms(10.0), s + ms(30.0)))
                .log10();
        c.runs += 1;
        tails += tail;
        heads += head;
        c.tail_worst_db = c.tail_worst_db.min(tail as f32);
        c.head_worst_db = c.head_worst_db.min(head as f32);
        if tail < -3.0 {
            c.tails_cut += 1;
        }
    }
    if c.runs > 0 {
        c.tail_mean_db = (tails / c.runs as f64) as f32;
        c.head_mean_db = (heads / c.runs as f64) as f32;
    }
    // envelope dips
    let peak = dry.iter().fold(0.0f32, |m, v| m.max(v.abs())) as f64;
    let floor = (peak * 0.01).powi(2) * ms(10.0) as f64;
    let (mut judged, mut dips) = (0usize, 0usize);
    let mut at = 0isize;
    while at + ms(10.0) <= dry.len() as isize {
        let d = energy(dry, at, at + ms(10.0));
        if d > floor {
            judged += 1;
            let db = 10.0 * (energy(out, at, at + ms(10.0)) / d).log10();
            if db < -3.0 {
                dips += 1;
            }
            if (db as f32) < c.dip_worst_db {
                c.dip_worst_db = db as f32;
                c.dip_worst_s = (at as f64 / rate) as f32;
            }
        }
        at += ms(2.5);
    }
    c.dips_per_s = dips as f32 / (judged.max(1) as f32 * 0.0025);
    // clicks
    let d2 = |x: &[f32], i: usize| (x[i + 1] - 2.0 * x[i] + x[i - 1]).abs();
    let w = ms(4.0) as usize;
    let n = dry.len().min(out.len());
    let dry_d2: Vec<f32> = (0..n)
        .map(|i| {
            if i == 0 || i + 1 >= n {
                0.0
            } else {
                d2(dry, i)
            }
        })
        .collect();
    let mut clicks = 0usize;
    for i in 1..n.saturating_sub(1) {
        let v = d2(out, i);
        if v < 2e-3 {
            continue;
        }
        let lo = i.saturating_sub(w);
        let hi = (i + w).min(n);
        let local = dry_d2[lo..hi].iter().fold(0.0f32, |m, v| m.max(*v));
        if v > 2.5 * local + 2e-3 {
            clicks += 1;
        }
    }
    c.clicks_per_s = clicks as f32 / (n as f32 / rate as f32);
    // plan steps
    let (mut voiced, mut steps) = (0usize, 0usize);
    for i in 1..plan_hz.len() {
        if plan_hz[i] > 0.0 && plan_hz[i - 1] > 0.0 {
            voiced += 1;
            if cents(plan_hz[i], plan_hz[i - 1]).abs() > 60.0 {
                steps += 1;
            }
        }
    }
    c.steps_per_s = steps as f32 / (voiced.max(1) as f32 * tr.hop as f32 / rate as f32);
    let err: f64 = dry
        .iter()
        .zip(out)
        .map(|(a, b)| ((a - b) as f64).powi(2))
        .sum::<f64>()
        + 1e-18;
    c.snr_db = (10.0 * (energy(dry, 0, dry.len() as isize) / err).log10()) as f32;
    c
}

pub const HEADER: &str = "| line | tune | runs | tail mean dB | tail worst dB | tails cut | head mean dB | head worst dB | dips /s | worst dip dB | at s | clicks /s | plan steps /s | SNR dB |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|";

pub fn row(line: &str, name: &str, c: &Chop) -> String {
    format!(
        "| {line} | {name} | {} | {:.2} | {:.2} | {} | {:.2} | {:.2} | {:.1} | {:.1} | {:.2} | {:.1} | {:.1} | {:.1} |",
        c.runs,
        c.tail_mean_db,
        c.tail_worst_db,
        c.tails_cut,
        c.head_mean_db,
        c.head_worst_db,
        c.dips_per_s,
        c.dip_worst_db,
        c.dip_worst_s,
        c.clicks_per_s,
        c.steps_per_s,
        c.snr_db
    )
}

/// A minor around A3, one note per syllable in turn.
const HOOK: [f32; 8] = [220.0, 261.63, 329.63, 293.66, 261.63, 246.94, 220.0, 196.0];

/// A line read to mono.
struct Line {
    samples: Vec<f32>,
    rate: u32,
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // --trace prints the frames around each tune's deepest dip
    let trace = args.iter().any(|a| a == "--trace");
    args.retain(|a| a != "--trace");
    let mut args = args.into_iter();
    let out = args
        .next()
        .expect("usage: tune_probe [--trace] <out.md> <line.wav> ...");
    let mut report = String::from(HEADER);
    report.push('\n');
    for path in args {
        let bytes = std::fs::read(&path).expect("read a line WAV");
        let wav = vulpine_gpui_audio_io::wav::decode(&bytes).expect("a PCM WAV");
        let v = Line {
            samples: wav.mono(),
            rate: wav.sample_rate,
        };
        let name = std::path::Path::new(&path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let tr = track(&v.samples, v.rate, &PitchParams::voice(v.rate));
        let unity = TuneParams {
            retune_ms: 1e12,
            ..TuneParams::hard(Scale::Diatonic)
        };
        let hard = TuneParams::hard(Scale::Diatonic);
        let gentle = TuneParams::gentle(Scale::Diatonic);
        let sung = TuneParams::melody(notes_per_syllable(&tr, &HOOK, 0.06));
        let was = |p: &TuneParams| before::TuneParams {
            target: match &p.target {
                TuneTarget::Melody(notes) => before::Target::Melody(
                    notes
                        .iter()
                        .map(|n| before::Note {
                            start_s: n.start_s,
                            secs: n.secs,
                            hz: n.hz,
                        })
                        .collect(),
                ),
                _ => before::Target::Scale(Scale::Diatonic),
            },
            retune_ms: p.retune_ms,
            humanize_cents: p.humanize_cents,
            vibrato_hz: p.vibrato_hz,
            vibrato_cents: p.vibrato_cents,
            seed: p.seed,
        };
        for (tune_name, p) in [
            ("unity", &unity),
            ("hard", &hard),
            ("gentle", &gentle),
            ("sung", &sung),
        ] {
            let b = before::tune(&v.samples, v.rate, &was(p));
            let c = chop(&v.samples, &b.audio, &b.track, &b.output_hz);
            writeln!(
                report,
                "{}",
                row(&name, &format!("{tune_name}, before"), &c)
            )
            .unwrap();
            let t: Tuned = tune(&v.samples, v.rate, p);
            let c = chop(&v.samples, &t.audio, &b.track, &t.output_hz);
            if trace {
                let f = (c.dip_worst_s * v.rate as f32) as usize / t.track.hop;
                for i in f.saturating_sub(10)..(f + 12).min(t.track.frames.len()) {
                    let fr = &t.track.frames[i];
                    let at = i * t.track.hop;
                    let e = |x: &[f32]| energy(x, at as isize, (at + t.track.hop) as isize).sqrt();
                    eprintln!(
                        "{name} {tune_name} frame {i} {:.3}s voiced {} hz {:.1} conf {:.2} plan {:.1} dry {:.4} out {:.4}",
                        at as f32 / v.rate as f32,
                        fr.voiced,
                        fr.hz,
                        fr.confidence,
                        t.output_hz[i],
                        e(&v.samples),
                        e(&t.audio)
                    );
                }
            }
            writeln!(report, "{}", row(&name, &format!("{tune_name}, now"), &c)).unwrap();
        }
    }
    std::fs::write(&out, &report).expect("write the table");
    print!("{report}");
}

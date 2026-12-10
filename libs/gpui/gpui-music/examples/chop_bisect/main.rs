//! The choppiness bisect. A listener still hears a chop in the hard and the gentle tune and none in the sung hook, so this
//! splits the tune in half, by ear and by numbers: the PSOLA engine asked for no move, for a constant move and for the
//! tunes' own plans; the same plans smoothed; and every plan again through a second engine that shares nothing with
//! PSOLA (vocoder.rs). All renders are dry and unmastered, so a render differs from the dry line by the tune alone. An
//! example, never a runtime path: it reads WAVs, writes WAVs and one Markdown table (files.md) and plays nothing.
//!
//!     cargo run --release --example chop_bisect -- <out dir> <line.wav> [<line.wav> ...]

mod measure;
mod vocoder;

use std::fmt::Write as _;
use std::path::Path;

use vulpine_gpui_music::pitch::PitchTrack;
use vulpine_gpui_music::sws::Scale;
use vulpine_gpui_music::tune::{notes_per_syllable, tune, tune_by, TuneParams};

/// A minor around A3, one note per syllable in turn (the sung hook's notes).
const HOOK: [f32; 8] = [220.0, 261.63, 329.63, 293.66, 261.63, 246.94, 220.0, 196.0];

/// curve (Hz, 0 where unvoiced) smoothed inside each voiced run: the median of nine frames (45 ms), then their
/// mean, in cents.
fn smoothed(curve: &[f32], tr: &PitchTrack) -> Vec<f32> {
    let mut out = curve.to_vec();
    for run in tr.voiced_runs() {
        let c: Vec<f32> = curve[run.clone()]
            .iter()
            .map(|h| 1200.0 * h.max(1.0).log2())
            .collect();
        let pass = |v: &[f32], median: bool| -> Vec<f32> {
            (0..v.len())
                .map(|i| {
                    let (a, b) = (i.saturating_sub(4), (i + 5).min(v.len()));
                    let mut w = v[a..b].to_vec();
                    if median {
                        w.sort_by(f32::total_cmp);
                        w[w.len() / 2]
                    } else {
                        w.iter().sum::<f32>() / w.len() as f32
                    }
                })
                .collect()
        };
        let s = pass(&pass(&c, true), false);
        for (k, i) in run.enumerate() {
            if curve[i] > 0.0 {
                out[i] = 2f32.powf(s[k] / 1200.0);
            }
        }
    }
    out
}

struct Render {
    file: &'static str,
    what: &'static str,
    audio: Vec<f32>,
    plan: Vec<f32>,
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args
        .next()
        .expect("usage: chop_bisect <out dir> <line.wav> ...");
    let out = Path::new(&out);
    std::fs::create_dir_all(out).expect("make the out dir");
    // the lines end to end, 350 ms of silence between
    let (mut x, mut rate) = (Vec::<f32>::new(), 0u32);
    for path in args {
        let bytes = std::fs::read(&path).expect("read a line WAV");
        let wav = vulpine_gpui_audio_io::wav::decode(&bytes).expect("a PCM WAV");
        assert!(
            rate == 0 || rate == wav.sample_rate,
            "the lines share one rate"
        );
        rate = wav.sample_rate;
        if !x.is_empty() {
            x.extend(std::iter::repeat_n(0.0, rate as usize * 35 / 100));
        }
        x.extend(wav.mono());
    }
    assert!(rate > 0, "no line given");

    let hard = tune(&x, rate, &TuneParams::hard(Scale::Diatonic));
    let gentle = tune(&x, rate, &TuneParams::gentle(Scale::Diatonic));
    let tr = hard.track.clone();
    let sung = tune(
        &x,
        rate,
        &TuneParams::melody(notes_per_syllable(&tr, &HOOK, 0.06)),
    );
    let dry_hz: Vec<f32> = tr
        .frames
        .iter()
        .map(|f| if f.voiced { f.hz } else { 0.0 })
        .collect();
    let by = |st: f32| -> Vec<f32> { dry_hz.iter().map(|h| h * 2f32.powf(st / 12.0)).collect() };
    let psola = |plan: &[f32], exact: bool| tune_by(&x, rate, exact, |i, _| plan[i]).audio;
    let reference = |plan: &[f32]| vocoder::shift(&x, tr.hop, &dry_hz, plan);
    let hard_smooth = smoothed(&hard.output_hz, &tr);
    let gentle_smooth = smoothed(&gentle.output_hz, &tr);
    let (cents6, up1, down2) = (by(0.06), by(1.0), by(-2.0));

    let r = |file, what, audio, plan: &[f32]| Render {
        file,
        what,
        audio,
        plan: plan.to_vec(),
    };
    let renders = vec![
        r("00-dry", "the lines as recorded", x.clone(), &dry_hz),
        r(
            "01-psola-identity",
            "PSOLA asked for no move: every grain cut, windowed and overlap-added where it came from",
            psola(&dry_hz, false),
            &dry_hz,
        ),
        r(
            "02-psola-up-6-cents",
            "PSOLA, everything 6 cents up: the smallest move that goes through the moving path",
            psola(&cents6, false),
            &cents6,
        ),
        r(
            "03-psola-up-1-semitone",
            "PSOLA, a constant semitone up, the voice's own periods scaled (no contour)",
            psola(&up1, false),
            &up1,
        ),
        r(
            "04-psola-down-2-semitones",
            "PSOLA, a constant two semitones down, the voice's own periods scaled (no contour)",
            psola(&down2, false),
            &down2,
        ),
        r(
            "05-psola-up-1-semitone-exact",
            "PSOLA, a constant semitone up, each period placed at the tracker's reading (as the hard tune places)",
            psola(&up1, true),
            &up1,
        ),
        r(
            "06-psola-down-2-semitones-exact",
            "PSOLA, a constant two semitones down, each period placed at the tracker's reading",
            psola(&down2, true),
            &down2,
        ),
        r(
            "07-psola-hard",
            "the hard tune as shipped (snap to the scale)",
            hard.audio.clone(),
            &hard.output_hz,
        ),
        r(
            "08-psola-hard-smoothed",
            "the hard tune's plan smoothed over 45 ms, through PSOLA",
            psola(&hard_smooth, true),
            &hard_smooth,
        ),
        r(
            "09-psola-hard-scaled",
            "the hard tune's plan as shipped, but the voice's own periods scaled instead of placed",
            psola(&hard.output_hz, false),
            &hard.output_hz,
        ),
        r(
            "10-psola-gentle",
            "the gentle tune as shipped (120 ms pull, 6 cents of drift)",
            gentle.audio.clone(),
            &gentle.output_hz,
        ),
        r(
            "11-psola-gentle-smoothed",
            "the gentle tune's plan smoothed over 45 ms, through PSOLA",
            psola(&gentle_smooth, false),
            &gentle_smooth,
        ),
        r(
            "12-psola-sung",
            "the sung hook's tune (the one that sounds fine), dry, for scale",
            sung.audio.clone(),
            &sung.output_hz,
        ),
        r(
            "13-ref-up-1-semitone",
            "the reference engine (phase vocoder), a constant semitone up",
            reference(&up1),
            &up1,
        ),
        r(
            "14-ref-down-2-semitones",
            "the reference engine, a constant two semitones down",
            reference(&down2),
            &down2,
        ),
        r(
            "15-ref-hard",
            "the reference engine on the hard tune's plan as shipped",
            reference(&hard.output_hz),
            &hard.output_hz,
        ),
        r(
            "16-ref-hard-smoothed",
            "the reference engine on the hard tune's plan smoothed",
            reference(&hard_smooth),
            &hard_smooth,
        ),
        r(
            "17-ref-gentle",
            "the reference engine on the gentle tune's plan as shipped",
            reference(&gentle.output_hz),
            &gentle.output_hz,
        ),
        r(
            "18-ref-sung",
            "the reference engine on the sung hook's plan",
            reference(&sung.output_hz),
            &sung.output_hz,
        ),
    ];

    let mut md = String::from(
        "| file | what it is | null dB | level flutter 10-40 Hz, dB: dry / render / added | added near plan steps / near move on-off / elsewhere | period level change dB | period spacing change %, by peaks | by best match | plan steps /s | move on-off /s |\n|---|---|---|---|---|---|---|---|---|---|\n",
    );
    for v in &renders {
        std::fs::write(
            out.join(format!("{}.wav", v.file)),
            vulpine_gpui_audio_io::wav::encode(
                &[&v.audio],
                rate,
                vulpine_gpui_audio_io::wav::BitDepth::Pcm16,
            ),
        )
        .expect("write a WAV");
        let f = measure::flutter(&x, &v.audio, &tr, &v.plan);
        writeln!(
            md,
            "| {}.wav | {} | {:.1} | {:.2} / {:.2} / {:.2} | {:.2} / {:.2} / {:.2} | {:.2} | {:.2} | {:.2} | {:.1} | {:.1} |",
            v.file,
            v.what,
            f.null_db,
            f.dry_db,
            f.own_db,
            f.added_db,
            f.near_steps_db,
            f.near_toggles_db,
            f.elsewhere_db,
            f.shimmer_db,
            f.jitter_pct,
            f.cycle_jitter_pct,
            f.steps_per_s,
            f.toggles_per_s
        )
        .unwrap();
    }
    // the plans, frame by frame, for whoever wants to plot them
    let mut csv = String::from(
        "frame,s,voiced,dry_hz,hard_hz,hard_smoothed_hz,gentle_hz,gentle_smoothed_hz,sung_hz\n",
    );
    for (i, f) in tr.frames.iter().enumerate() {
        writeln!(
            csv,
            "{i},{:.4},{},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2}",
            tr.time_s(i),
            f.voiced as u8,
            dry_hz[i],
            hard.output_hz[i],
            hard_smooth[i],
            gentle.output_hz[i],
            gentle_smooth[i],
            sung.output_hz[i]
        )
        .unwrap();
    }
    std::fs::write(out.join("plans.csv"), csv).expect("write the plans");
    let runs = measure::interiors(&tr);
    let judged: usize = runs.iter().map(|(a, b)| b - a).sum();
    writeln!(
        md,
        "\n{} voiced runs of 80 ms or more judged, {:.1} s of voice in {:.1} s of audio at {} Hz.",
        runs.len(),
        judged as f32 / rate as f32,
        x.len() as f32 / rate as f32,
        rate
    )
    .unwrap();
    let (noise, period, marks) = measure::mark_noise(&x, &tr);
    writeln!(
        md,
        "\nPitch marks set the engine's way (the largest sample within a fifth of a period of the predicted place) against the waveform's own cycle (the best-matching lag from the same mark), over {marks} marks of the dry line: the two spacings differ by {noise:.2} samples RMS, {:.2} % of the mean period of {period:.1} samples.",
        100.0 * noise / period.max(1.0)
    )
    .unwrap();
    std::fs::write(out.join("files.md"), &md).expect("write the table");
    print!("{md}");
}

//! Contact Call (themes/contact-call.json), the direction picked for vulpine's interface sounds, held to every
//! claim its measures make:
//!
//! - every moment of the usage map plays at its designed level as rendered (the levels are baked into the theme's
//!   `trimDb`, so an app plays the samples as they are);
//! - every moment that can sound over speech keeps out of the voice band (300 Hz-3.4 kHz);
//! - mute on stands over a talking voice, and mute off over a hiss (an earlier score sat level with the voice and under it);
//! - the frequent pips rise like a fox's bark, not a click; the rare calls scoop up like its cry;
//! - a day of cues at the usage map's rates stays far under the voice they sit beside.
//!
//! The fox features are measured from recordings kept privately (never in git, never played); only the numbers were
//! taken. Nothing here plays a sound: every test renders to memory.

use vulpine_gpui_audio_io::loudness::{self, KWeighting};
use vulpine_gpui_cues::{Cue, Emphasis, Play, Renderer, SoundTheme, LEVEL_WINDOW_SECONDS};

#[path = "../examples/common/bands.rs"]
mod bands;
#[path = "../examples/common/measure.rs"]
mod measure;
#[path = "../examples/common/stand_in.rs"]
mod stand_in;

use measure::{energy_centre, over_bed, snapped, window, Snap, MARGIN_SECONDS};

const RATE: u32 = 48_000;
const SPEECH_BAND: (f64, f64) = (300.0, 3400.0);
/// The voice stand-in plays at this level (a reply's loudest syllables at the desk).
const VOICE_LUFS: f64 = -16.0;
/// A designed level is met within this many LU.
const LEVEL_LU: f64 = 0.5;

/// The theme as the apps load it (`SoundTheme::contact_call`, the file built in).
fn theme() -> SoundTheme {
    SoundTheme::contact_call()
}

fn play(cue: Cue, emphasis: Emphasis, back: bool) -> Vec<f32> {
    let mut play = Play::new(emphasis).exact();
    if back {
        play = play.back();
    }
    Renderer::new(RATE).render(&theme(), cue, &play)
}

fn level(samples: &[f32]) -> f64 {
    loudness::loudest(samples, RATE, LEVEL_WINDOW_SECONDS)
}

/// The usage map's moments with a level (examples/scores/moments.txt, the items not placed on the stand-in).
fn moments() -> Vec<(String, Cue, Emphasis, bool, f64)> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/scores/moments.txt");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let (fields, label) = line.split_once('|').unwrap_or((line, ""));
        let fields: Vec<&str> = fields.split_whitespace().collect();
        let [_, kind, emphasis, level, flags @ ..] = fields.as_slice() else {
            continue;
        };
        let (Some(cue), Some(emphasis), Ok(level)) = (
            Cue::from_name(kind),
            Emphasis::from_name(emphasis),
            level.parse::<f64>(),
        ) else {
            continue;
        };
        if flags.iter().any(|f| f.starts_with("on")) {
            continue;
        }
        out.push((
            label.trim().to_string(),
            cue,
            emphasis,
            flags.contains(&"back"),
            level,
        ));
    }
    assert!(
        out.len() >= 16,
        "the usage map's moments read ({})",
        out.len()
    );
    out
}

#[test]
fn every_moment_plays_at_its_designed_level_as_rendered() {
    let mut off = Vec::new();
    for (label, cue, emphasis, back, designed) in moments() {
        let measured = level(&play(cue, emphasis, back));
        if (measured - designed).abs() > LEVEL_LU {
            off.push(format!("{label}: {measured:.1} LUFS, designed {designed}"));
        }
    }
    assert!(
        off.is_empty(),
        "moments off their level:\n{}",
        off.join("\n")
    );
}

/// The moments that can fall while vulpine or the person talks (the usage map's "over speech" column).
const OVER_SPEECH: [(&str, Cue, Emphasis, bool); 10] = [
    ("wake heard", Cue::Open, Emphasis::Normal, false),
    ("turn committed", Cue::Tap, Emphasis::Normal, false),
    ("thinking long", Cue::Loading, Emphasis::Normal, false),
    ("barge-in", Cue::Close, Emphasis::Normal, false),
    ("house action done", Cue::Success, Emphasis::Normal, false),
    ("confirm window opens", Cue::Count, Emphasis::Normal, false),
    ("confirm: last warning", Cue::Count, Emphasis::Strong, false),
    ("mute on", Cue::Toggle, Emphasis::Normal, false),
    ("mute off", Cue::Toggle, Emphasis::Normal, true),
    ("link back", Cue::Success, Emphasis::Subtle, false),
];

#[test]
fn every_over_speech_moment_keeps_out_of_the_voice_band() {
    let mut inside = Vec::new();
    for (label, cue, emphasis, back) in OVER_SPEECH {
        let b = bands::bands(&play(cue, emphasis, back), RATE, SPEECH_BAND);
        assert!((b.below + b.inside + b.above - 1.0).abs() < 1e-6);
        if b.inside > 0.005 {
            inside.push(format!(
                "{label}: {:.1} % in 300 Hz-3.4 kHz (80 % in {:.0}-{:.0} Hz, centroid {:.0})",
                b.inside * 100.0,
                b.low,
                b.high,
                b.centroid
            ));
        }
    }
    assert!(
        inside.is_empty(),
        "in the voice band:\n{}",
        inside.join("\n")
    );
}

/// A cue placed on the stand-in as the score's section 2 places it (`^0.6` into a 1.8 s bed of `seed`, snapped to
/// the loudest syllable or hiss), played as rendered: how far its first 150 ms stand over the voice, as played and
/// through a small speaker (a 200 Hz high-pass).
fn over_voice(
    cue: Cue,
    emphasis: Emphasis,
    back: bool,
    seed: u32,
    snap: Snap,
) -> ((f64, f64), (f64, f64)) {
    let stand = stand_in::stand_in(1.8, seed, RATE);
    let gain = 10f64.powf((VOICE_LUFS - level(&stand.samples)) / 20.0) as f32;
    let bed: Vec<f32> = stand.samples.iter().map(|v| v * gain).collect();
    let sound = play(cue, emphasis, back);
    let centre = energy_centre(&sound, RATE);
    let start = snapped(&stand, 0.0, 0.6 + centre, snap).expect("a syllable to land on") - centre;
    let heard = window(&sound, RATE, 0.0, MARGIN_SECONDS);
    let under = window(&bed, RATE, start, start + MARGIN_SECONDS);
    let full = over_bed(heard, under, RATE);
    let small = over_bed(
        &stand_in::small_speaker(heard, RATE),
        &stand_in::small_speaker(under, RATE),
        RATE,
    );
    (full, small)
}

#[test]
fn mute_on_stands_over_a_voice_and_mute_off_over_a_hiss() {
    // an earlier score: mute on +0.1 dB on a loud syllable, mute off -1.5 dB on a hiss (the same bed seeds as the score);
    // a later grained, breathy toggle reached +15.0 and +0.4, its pure held 7040 Hz note +19.0 and +4.4
    let ((on, on_at), (on_small, _)) =
        over_voice(Cue::Toggle, Emphasis::Normal, false, 4, Snap::Loud);
    let ((off, off_at), (off_small, _)) =
        over_voice(Cue::Toggle, Emphasis::Normal, true, 7, Snap::Hiss);
    eprintln!("mute on {on:+.1} dB at {on_at:.0} Hz (small {on_small:+.1}); mute off on a hiss {off:+.1} dB at {off_at:.0} Hz (small {off_small:+.1})");
    assert!(
        on >= 6.0 && on_small >= 6.0,
        "mute on over a voice: {on:.1} dB (small speaker {on_small:.1})"
    );
    assert!(
        off >= 3.0 && off_small >= 3.0,
        "mute off over a hiss: {off:.1} dB (small speaker {off_small:.1})"
    );
}

/// The 10-90 % rise of a sound's first loud swell (a 2 ms RMS envelope against the sound's own peak), in ms.
fn rise_ms(samples: &[f32]) -> f64 {
    let n = (RATE / 500) as usize;
    let env: Vec<f64> = (0..samples.len())
        .map(|i| {
            let from = i.saturating_sub(n / 2);
            let to = (i + n / 2).min(samples.len());
            let sum: f64 = samples[from..to]
                .iter()
                .map(|v| f64::from(*v).powi(2))
                .sum();
            (sum / (to - from) as f64).sqrt()
        })
        .collect();
    let peak = env.iter().copied().fold(0.0, f64::max);
    let at = |share: f64| env.iter().position(|v| *v >= share * peak).unwrap_or(0);
    (at(0.9) - at(0.1)) as f64 * 1000.0 / f64::from(RATE)
}

#[test]
fn the_frequent_pips_rise_like_a_bark_not_a_click() {
    // a fox's bark rises 36-59 ms over a 140-205 ms call (about a quarter of it); a pip heard for about 45 ms takes
    // the same share: 8-20 ms. Earlier pips rose in 3-5 ms, a click's edge.
    let frequent = [
        ("wake heard", Cue::Open, false),
        ("turn committed", Cue::Tap, false),
        ("barge-in", Cue::Close, false),
        ("mute on", Cue::Toggle, false),
        ("mute off", Cue::Toggle, true),
    ];
    let mut sharp = Vec::new();
    for (label, cue, back) in frequent {
        let rise = rise_ms(&play(cue, Emphasis::Normal, back));
        if !(8.0..=20.0).contains(&rise) {
            sharp.push(format!("{label}: rises in {rise:.1} ms"));
        }
    }
    assert!(sharp.is_empty(), "not a bark's rise:\n{}", sharp.join("\n"));
}

/// The strongest frequency in `lo`-`hi` Hz of a 40 ms Hann window centered at `at` seconds.
fn pitch_at(samples: &[f32], at: f64, lo: f64, hi: f64) -> f64 {
    let n = 16_384;
    let half = (0.02 * f64::from(RATE)) as usize;
    let centre = (at * f64::from(RATE)) as usize;
    let mut re = vec![0.0; n];
    let mut im = vec![0.0; n];
    for (i, slot) in re.iter_mut().enumerate().take(2 * half) {
        let hann = 0.5 - 0.5 * (std::f64::consts::PI * i as f64 / half as f64).cos();
        *slot = samples
            .get(centre + i - half)
            .map_or(0.0, |v| f64::from(*v))
            * hann;
    }
    bands::fft(&mut re, &mut im);
    let hz = f64::from(RATE) / n as f64;
    let power = |k: usize| re[k].hypot(im[k]);
    let (from, to) = ((lo / hz) as usize, (hi / hz) as usize);
    let k = (from..to)
        .max_by(|a, b| power(*a).total_cmp(&power(*b)))
        .expect("a band");
    let (a, b, c) = (power(k - 1).ln(), power(k).ln(), power(k + 1).ln());
    (k as f64 + 0.5 * (a - c) / (a - 2.0 * b + c)) * hz
}

#[test]
fn the_rare_calls_scoop_up_like_a_fox_cry() {
    // a fox's cry rises x1.10-1.17 in 150-200 ms before it settles (four calls); the rare middle-register calls,
    // which sound only when nothing speaks, take the same scoop: from about 25 ms in to 170 ms, x1.08-1.20
    let calls = [
        ("needs you", Cue::Attention, Emphasis::Normal),
        ("before an announcement", Cue::Navigate, Emphasis::Normal),
    ];
    let mut flat = Vec::new();
    for (label, cue, emphasis) in calls {
        let sound = play(cue, emphasis, false);
        let (early, late) = (
            pitch_at(&sound, 0.025, 300.0, 1600.0),
            pitch_at(&sound, 0.17, 300.0, 1600.0),
        );
        let scoop = late / early;
        if !(1.08..=1.20).contains(&scoop) {
            flat.push(format!("{label}: {early:.0} -> {late:.0} Hz (x{scoop:.3})"));
        }
    }
    assert!(flat.is_empty(), "no cry's scoop:\n{}", flat.join("\n"));
}

/// The usage map's rates per hour, after its silent rules (turn committed is silent when the reply starts within
/// 350 ms: about half the turns are counted; link back only after an audible link lost), at the middle of each range.
const PER_HOUR: [(&str, Cue, Emphasis, bool, f64); 16] = [
    ("wake heard", Cue::Open, Emphasis::Normal, false, 6.5),
    ("turn committed", Cue::Tap, Emphasis::Normal, false, 10.0),
    ("thinking long", Cue::Loading, Emphasis::Normal, false, 3.5),
    ("barge-in", Cue::Close, Emphasis::Normal, false, 3.0),
    (
        "house action done",
        Cue::Success,
        Emphasis::Normal,
        false,
        6.5,
    ),
    (
        "confirm window opens",
        Cue::Count,
        Emphasis::Normal,
        false,
        0.5,
    ),
    (
        "confirm: last warning",
        Cue::Count,
        Emphasis::Strong,
        false,
        0.5,
    ),
    ("mute on", Cue::Toggle, Emphasis::Normal, false, 0.5),
    ("mute off", Cue::Toggle, Emphasis::Normal, true, 0.5),
    ("fleet agent done", Cue::Ready, Emphasis::Normal, false, 3.5),
    (
        "before an announcement",
        Cue::Navigate,
        Emphasis::Normal,
        false,
        2.5,
    ),
    ("needs you", Cue::Attention, Emphasis::Normal, false, 0.5),
    ("link lost", Cue::Warning, Emphasis::Normal, false, 0.1),
    ("link back", Cue::Success, Emphasis::Subtle, false, 0.1),
    ("error", Cue::Error, Emphasis::Normal, false, 0.5),
    (
        "alarm (one round)",
        Cue::Attention,
        Emphasis::Strong,
        false,
        0.1,
    ),
];
/// Seconds of reply voice in an hour of that use: 20 turns of about 5 s.
const VOICE_SECONDS_PER_HOUR: f64 = 100.0;

/// K-weighted energy (mean square x seconds) of `samples`.
fn k_energy(samples: &[f32]) -> f64 {
    let weighted = KWeighting::at(RATE).apply(samples);
    weighted.iter().map(|v| v * v).sum::<f64>() / f64::from(RATE)
}

/// A dose (K-weighted energy over an hour) as an hour's equivalent level, LUFS-like.
fn hour_level(energy: f64) -> f64 {
    -0.691 + 10.0 * (energy / 3600.0).max(1e-30).log10()
}

#[test]
fn a_day_of_cues_stays_far_under_the_voice() {
    // A risk: high pips that tire over a day. The usage map's rates times each cue's energy, against
    // the reply voice it sits beside (the stand-in at -16 LUFS for 100 s an hour).
    let mut cues = 0.0;
    let mut high = 0.0;
    let mut plays = 0.0;
    let mut seconds = 0.0;
    for (label, cue, emphasis, back, rate) in PER_HOUR {
        let sound = play(cue, emphasis, back);
        let energy = k_energy(&sound);
        let share = bands::bands(&sound, RATE, (5000.0, 24_000.0)).inside;
        cues += rate * energy;
        high += rate * energy * share;
        plays += rate;
        // audible seconds: the span within 40 dB of the sound's peak
        let peak = loudness::peak(&sound);
        let heard = sound.iter().filter(|v| v.abs() > peak * 0.01).count();
        seconds += rate * heard as f64 / f64::from(RATE);
        eprintln!(
            "  {label:<24} {rate:4.1}/h  {:6.1} LUFS loudest 100 ms",
            level(&sound)
        );
    }
    let stand = stand_in::stand_in(1.8, 3, RATE);
    let gain = 10f64.powf((VOICE_LUFS - level(&stand.samples)) / 20.0) as f32;
    let voice: Vec<f32> = stand.samples.iter().map(|v| v * gain).collect();
    let voice_energy =
        k_energy(&voice) / (voice.len() as f64 / f64::from(RATE)) * VOICE_SECONDS_PER_HOUR;
    let (cue_hour, high_hour, voice_hour) =
        (hour_level(cues), hour_level(high), hour_level(voice_energy));
    eprintln!(
        "an hour: {plays:.1} cues, {seconds:.1} s of sound; cues {cue_hour:.1}, of it above 5 kHz {high_hour:.1}, the voice {voice_hour:.1} (LUFS-hour)"
    );
    assert!(
        cue_hour <= voice_hour - 20.0,
        "an hour of cues ({cue_hour:.1}) within 20 dB of the voice ({voice_hour:.1})"
    );
    assert!(
        high_hour <= voice_hour - 25.0,
        "an hour of high pips ({high_hour:.1}) within 25 dB of the voice ({voice_hour:.1})"
    );
    assert!(seconds <= 30.0, "{seconds:.1} s of cue sound an hour");
}

//! The onset detector. The test's input is a real reply: a CC0 sample voice, as the Glyph's meter reads it while it
//! plays (`tests/fixtures/onsets/sample-voice-bands.txt`, held to the meter's tap by vulpine-gpui-orb-styles), against
//! its syllable onsets labelled by eye (`sample-voice-onsets.txt`).

use super::*;

const BANDS: &str = include_str!("../tests/fixtures/onsets/sample-voice-bands.txt");
const LABELS: &str = include_str!("../tests/fixtures/onsets/sample-voice-onsets.txt");
/// The host meter's hop, seconds.
const HOP: f32 = 0.033;
/// How early and how late a pulse may come against a labelled onset, seconds: a label is good to about 20 ms, and the
/// meter reads the newest 2048 samples at 24 kHz (85 ms, Hann-weighted toward its middle) every 33 ms, so a syllable's
/// rise is seen up to a window after it starts.
const EARLY: f32 = 0.035;
const LATE: f32 = 0.100;
/// Fires closer than this, in any group, are one event.
const MERGE: f32 = 0.100;

/// The band tap's centres (vulpine_gpui_orb_styles::bands: 16 log-spaced bands, 80 Hz to 5 kHz).
fn centres() -> Vec<f32> {
    (0..16)
        .map(|i| 80.0 * (5_000.0f32 / 80.0).powf((i as f32 + 0.5) / 16.0))
        .collect()
}

fn readings() -> Vec<Vec<f32>> {
    BANDS
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            l.split_ascii_whitespace()
                .map(|p| p.parse::<f32>().expect("a percent") / 100.0)
                .collect()
        })
        .collect()
}

fn labels(kind: &str) -> Vec<f32> {
    LABELS
        .lines()
        .filter_map(|l| l.strip_prefix(kind)?.strip_prefix(' '))
        .map(|rest| {
            rest.split_ascii_whitespace()
                .next()
                .expect("a time")
                .parse()
                .expect("seconds")
        })
        .collect()
}

/// The clip through the detector at the meter's hop: each event's time (fires merged across groups).
fn events() -> Vec<f32> {
    let mut onsets = Onsets::with_centres(&centres());
    let mut events: Vec<f32> = Vec::new();
    for (k, bins) in readings().iter().enumerate() {
        let p = onsets.push(bins, HOP);
        let t = k as f32 * HOP;
        // the trace the still plots (seen with --nocapture)
        let f = onsets.fired();
        eprintln!(
            "onset-trace {t:.3} {:.4} {:.4} {:.4} {} {} {}",
            p.low, p.mid, p.high, f[0] as u8, f[1] as u8, f[2] as u8
        );
        if onsets.fired().iter().any(|f| *f) && events.last().is_none_or(|last| t - last > MERGE) {
            events.push(t);
        }
    }
    events
}

/// Events matched to labels one to one: each label, onsets first then soft marks, in time order, claims the nearest
/// unclaimed event within -[`EARLY`]..+[`LATE`] of it. Returns the onsets found, the soft marks met and the events no
/// label claimed.
fn match_one_to_one(events: &[f32], onsets: &[f32], soft: &[f32]) -> (Vec<f32>, usize, Vec<f32>) {
    let mut claimed = vec![false; events.len()];
    let mut claim = |label: f32| {
        let best = events
            .iter()
            .enumerate()
            .filter(|(i, e)| !claimed[*i] && **e - label >= -EARLY && **e - label <= LATE)
            .min_by(|a, b| (a.1 - label).abs().total_cmp(&(b.1 - label).abs()))
            .map(|(i, _)| i);
        if let Some(i) = best {
            claimed[i] = true;
        }
        best.is_some()
    };
    let found: Vec<f32> = onsets.iter().copied().filter(|o| claim(*o)).collect();
    let met = soft.iter().filter(|s| claim(**s)).count();
    let stray = events
        .iter()
        .zip(&claimed)
        .filter(|(_, c)| !**c)
        .map(|(e, _)| *e)
        .collect();
    (found, met, stray)
}

/// Recall and precision on the real reply, one event to one label (finding 2). On the fixture: 22 events, 13 of the 16
/// onsets found, 8 events on soft marks (neither hit nor stray), 1 stray: recall 13/16, precision 13/14 (events on soft
/// marks left out).
#[test]
fn a_real_reply_pulses_at_its_syllable_onsets() {
    let readings = readings();
    assert_eq!(readings.len(), 151, "the fixture's readings");
    assert!(readings.iter().all(|r| r.len() == 16), "16 bands a reading");
    let events = events();
    let onsets = labels("onset");
    let soft = labels("soft");
    assert_eq!(onsets.len(), 16);
    let (found, met, stray) = match_one_to_one(&events, &onsets, &soft);
    let precision = found.len() as f32 / (events.len() - met) as f32;
    eprintln!(
        "onsets one to one within -{EARLY}..+{LATE} s: {} events, recall {}/{}, {met} on soft marks, {} stray, precision {precision:.3}",
        events.len(),
        found.len(),
        onsets.len(),
        stray.len()
    );
    assert!(
        found.len() >= 13,
        "at least 13 of the 16 labelled onsets each claim a pulse: found {found:?} of {onsets:?}; events {events:?}"
    );
    assert!(
        precision >= 0.9,
        "at least 9 in 10 pulses off the soft marks land on a labelled onset: {precision} (stray {stray:?})"
    );
}

#[test]
fn silence_never_fires_and_a_pulse_comes_to_exact_rest() {
    let mut onsets = Onsets::with_centres(&centres());
    let quiet = vec![0.0; 16];
    for _ in 0..120 {
        assert_eq!(onsets.push(&quiet, HOP), Pulses::REST);
    }
    assert!(onsets.at_rest());
    let voiced: Vec<f32> = (0..16).map(|i| if i < 12 { 0.7 } else { 0.4 }).collect();
    let fired = onsets.push(&voiced, HOP);
    assert_eq!(
        onsets.fired(),
        [true; 3],
        "a voice out of silence fires every group"
    );
    assert_eq!(fired, Pulses::from_array([1.0; 3]));
    let later = onsets.after(0.2);
    assert!(
        later.max() < 0.5 && later.max() > 0.0,
        "decaying: {later:?}"
    );
    assert_eq!(onsets.after(2.0), Pulses::REST, "spent pulses are exact 0");
    // a held voice decays the pulse and does not fire again
    let mut last = fired;
    for _ in 0..60 {
        let now = onsets.push(&voiced, HOP);
        assert!(
            now.max() <= last.max(),
            "a held voice only decays: {now:?} after {last:?}"
        );
        last = now;
    }
    assert!(onsets.at_rest(), "a held voice comes to exact rest");
}

/// One rise, then quiet frames at `rate` a second: the pulses at 0.1 s steps after the rise.
fn decay_at(rate: f32) -> Vec<[f32; GROUPS]> {
    let mut onsets = Onsets::with_centres(&centres());
    let dt = 1.0 / rate;
    onsets.push(&[0.0; 16], dt);
    onsets.push(&[0.8; 16], dt);
    let mut out = Vec::new();
    let mut t = 0.0;
    let mut next = 0.1;
    while out.len() < 5 {
        // read each 0.1 s mark off the last push before it, then push on
        if t + dt > next + 1e-5 {
            out.push(onsets.after(next - t).to_array());
            next += 0.1;
            continue;
        }
        onsets.push(&[0.8; 16], dt);
        t += dt;
    }
    out
}

#[test]
fn the_decay_keeps_time_at_any_frame_rate() {
    let at60 = decay_at(60.0);
    for rate in [30.0, 120.0, 24.0] {
        for (a, b) in at60.iter().zip(decay_at(rate)) {
            for g in 0..GROUPS {
                assert!(
                    (a[g] - b[g]).abs() < 1e-4,
                    "{rate}/s: {b:?} against 60/s {a:?}"
                );
            }
        }
    }
    // the source's per-frame decays as time constants: 0.90, 0.88 and 0.84 a 60th of a second
    let one = decay_at(60.0)[0];
    assert!((one[0] - 0.9f32.powi(6)).abs() < 1e-4, "{one:?}");
    assert!((one[2] - 0.84f32.powi(6)).abs() < 1e-4, "{one:?}");
}

/// audio-viz-1's `analyze()` (src/audio.js:84-130) transliterated, per frame, on bins already over 255: its kick,
/// snare and hat after the frame.
struct Source {
    prev: Vec<f32>,
    flux: [f32; 3],
    ema: [f32; 3],
    beat: [f32; 3],
}

impl Source {
    fn frame(&mut self, v: &[f32], bass_end: usize, mid_end: usize) -> [f32; 3] {
        let n = v.len();
        let (mut b, mut m, mut tr) = (0.0, 0.0, 0.0);
        let mut f = [0.0f32; 3];
        for (i, (x, prev)) in v.iter().zip(&self.prev).enumerate() {
            let d = x - prev;
            let g = if i < bass_end {
                b += x;
                0
            } else if i < mid_end {
                m += x;
                1
            } else {
                tr += x;
                2
            };
            if d > 0.0 {
                f[g] += d;
            }
        }
        self.prev = v.to_vec();
        let counts = [
            bass_end.max(1),
            (mid_end - bass_end).max(1),
            (n - mid_end).max(1),
        ];
        let means = [b, m, tr];
        let floors = [0.020, 0.015, 0.010];
        let ratios = [1.6, 1.6, 1.7];
        let decays = [0.90, 0.88, 0.84];
        for g in 0..3 {
            f[g] /= counts[g] as f32;
            self.ema[g] = self.ema[g] * 0.97 + means[g] / counts[g] as f32 * 0.03;
            f[g] *= (0.4 / (self.ema[g] + 0.03)).clamp(0.6, 5.0);
            self.flux[g] = self.flux[g] * 0.94 + f[g] * 0.06;
            if f[g] > self.flux[g] * ratios[g] && f[g] > floors[g] {
                self.beat[g] = 1.0;
            }
            self.beat[g] *= decays[g];
        }
        self.beat
    }
}

/// Finding 5: a detector that starts over (a reset, the Pulse toggled on mid-reply, a new bin count) reads its first
/// frame as the previous one, so a voice already playing is no rise; the next real rise fires.
#[test]
fn a_fresh_start_primes_on_its_first_frame_without_firing() {
    let voiced: Vec<f32> = (0..16).map(|i| if i < 12 { 0.7 } else { 0.4 }).collect();
    let louder: Vec<f32> = voiced.iter().map(|v| (v + 0.25f32).min(1.0)).collect();
    let mut onsets = Onsets::with_centres(&centres());
    assert_eq!(
        onsets.push(&voiced, HOP),
        Pulses::REST,
        "a new detector mid-voice"
    );
    assert_eq!(onsets.fired(), [false; 3]);
    onsets.push(&voiced, HOP);
    onsets.reset();
    assert_eq!(
        onsets.push(&voiced, HOP),
        Pulses::REST,
        "after a reset, mid-voice"
    );
    let eight: Vec<f32> = voiced[..8].to_vec();
    assert_eq!(
        onsets.push(&eight, HOP),
        Pulses::REST,
        "a new bin count, mid-voice"
    );
    onsets.push(&voiced, HOP);
    assert_eq!(onsets.fired(), [false; 3], "back to 16 bins: primed again");
    onsets.push(&louder, HOP);
    assert!(
        onsets.fired().iter().any(|f| *f),
        "the next real rise fires"
    );
}

#[test]
fn at_sixty_frames_a_second_it_is_the_sources_analysis() {
    // a browser analyser's 1024 bins at 44.1 kHz: the source splits them at bins 12 and 93
    let n = 1024;
    let rate = 44_100.0;
    // a syllable-like train: bursts that land in different groups, with a slow drift under them
    let frame_at = |k: usize| -> Vec<f32> {
        let t = k as f32 / 60.0;
        (0..n)
            .map(|i| {
                let burst = ((t * 3.0 + i as f32 * 0.001).fract() < 0.25) as u8 as f32;
                let tilt = 1.0 - i as f32 / n as f32;
                (0.1 + 0.5 * burst * tilt + 0.05 * (t * 1.3 + i as f32 * 0.01).sin())
                    .clamp(0.0, 1.0)
            })
            .collect()
    };
    let mut ours = Onsets::new(rate);
    // ours primes on its first frame (no rise from silence); the source is started on the same frame
    let mut source = Source {
        prev: frame_at(0),
        flux: [1e-4; 3],
        ema: [0.05; 3],
        beat: [0.0; 3],
    };
    let bin_hz = rate / 2048.0;
    let (bass_end, mid_end) = (
        (250.0 / bin_hz).round() as usize,
        (2000.0 / bin_hz).round() as usize,
    );
    assert_eq!((bass_end, mid_end), (12, 93));
    for k in 0..240 {
        let frame = frame_at(k);
        ours.push(&frame, 1.0 / 60.0);
        let theirs = source.frame(&frame, bass_end, mid_end);
        // the source decays the frame it fires on; here the decay is the next frame's, so read ours a frame on
        let ahead = ours.after(1.0 / 60.0).to_array();
        for g in 0..3 {
            assert!(
                (ahead[g] - theirs[g]).abs() < 1e-3,
                "frame {k} group {g}: ours {ahead:?}, the source's {theirs:?}"
            );
        }
    }
}

#[test]
fn an_fft_splits_its_bins_as_the_source_does() {
    let n = 1024;
    let quiet = vec![0.1f32; n];
    for (bin, group) in [
        (5, 0),
        (11, 0),
        (12, 1),
        (50, 1),
        (92, 1),
        (93, 2),
        (500, 2),
    ] {
        let mut onsets = Onsets::new(44_100.0);
        onsets.push(&quiet, 1.0 / 60.0);
        onsets.push(&quiet, 1.0 / 60.0);
        let mut rise = quiet.clone();
        rise[bin] = 1.0;
        onsets.push(&rise, 1.0 / 60.0);
        assert_eq!(usize::from(onsets.groups[bin]), group, "bin {bin}");
    }
}

#[test]
fn bad_input_is_no_rise() {
    let mut onsets = Onsets::with_centres(&centres());
    let mut bad = vec![f32::NAN; 16];
    bad[3] = f32::INFINITY;
    assert_eq!(onsets.push(&bad, HOP), Pulses::REST);
    assert_eq!(onsets.push(&[0.0; 16], f32::NAN), Pulses::REST);
    // a change of bin count starts the history over instead of reading past it: primed, no rise
    onsets.push(&[0.5; 8], HOP);
    assert_eq!(
        onsets.push(&[0.5; 16], HOP),
        Pulses::REST,
        "a new layout's first frame is its own history"
    );
    onsets.reset();
    assert!(onsets.at_rest());
}

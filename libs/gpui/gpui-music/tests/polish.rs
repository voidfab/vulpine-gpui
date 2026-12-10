//! tune's speech target: a spoken contour is never snapped to notes; "steady" smooths a wobbling one; a steady voice is
//! left as it is; "lively" widens the contour's excursions and lets the phrase fall. Synthetic voices only.
#[path = "common/glottal.rs"]
mod glottal;

use glottal::{rms, voiced, FORMANTS, RATE};
use vulpine_gpui_music::pitch::{cents, track, PitchParams};
use vulpine_gpui_music::tune::{tune, Polish, TuneParams};

/// The tracked pitch of x in cents above 100 Hz, for frames voiced and 40 ms from a voicing edge.
fn contour(x: &[f32]) -> Vec<(usize, f32)> {
    let p = PitchParams::voice(RATE);
    let t = track(x, RATE, &p);
    let edge = 8;
    (edge..t.frames.len().saturating_sub(edge))
        .filter(|i| (i - edge..=i + edge).all(|k| t.frames[k].voiced))
        .map(|i| (i, cents(t.frames[i].hz, 100.0)))
        .collect()
}

/// The mean |second difference| of a contour over runs of neighbouring frames: its frame-to-frame roughness.
fn roughness(c: &[(usize, f32)]) -> f32 {
    let v: Vec<f32> = c
        .windows(3)
        .filter(|w| w[2].0 - w[0].0 == 2)
        .map(|w| (w[2].1 - 2.0 * w[1].1 + w[0].1).abs())
        .collect();
    v.iter().sum::<f32>() / v.len().max(1) as f32
}

fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

/// A falling spoken glide from 220 to 170 Hz over secs, with a wobble of depth cents at rate Hz on top.
fn wobbly(secs: f64, depth: f64, rate: f64) -> Vec<f32> {
    voiced(
        move |t| {
            220.0
                * (170.0f64 / 220.0).powf(t / secs)
                * 2f64.powf(depth / 1200.0 * (std::f64::consts::TAU * rate * t).sin())
        },
        secs,
        &FORMANTS,
        0.5,
    )
}

#[test]
fn jitter_is_smoothed_and_the_glide_is_kept() {
    let x = wobbly(1.2, 30.0, 31.0);
    let tuned = tune(&x, RATE, &TuneParams::speech(Polish::steady()));
    let (dry, wet) = (contour(&x), contour(&tuned.audio));
    assert!(dry.len() > 150 && wet.len() > 150);
    let (r_dry, r_wet) = (roughness(&dry), roughness(&wet));
    assert!(
        r_wet <= 0.5 * r_dry,
        "roughness {r_dry} cents before, {r_wet} after"
    );
    // the glide itself is where it was: against the clean glide's own contour
    let glide = contour(&wobbly(1.2, 0.0, 31.0));
    let off: Vec<f32> = wet
        .iter()
        .filter_map(|(i, c)| {
            glide
                .iter()
                .find(|(k, _)| k == i)
                .map(|(_, g)| (c - g).abs())
        })
        .collect();
    assert!(off.len() > 150);
    assert!(
        median(off.clone()) <= 15.0,
        "median {} cents off the glide",
        median(off)
    );
}

#[test]
fn speech_is_not_snapped_to_notes() {
    // a glide through four semitones spends as long between notes as on them, before and after
    let x = wobbly(1.2, 0.0, 1.0);
    let tuned = tune(&x, RATE, &TuneParams::speech(Polish::clean()));
    let between = |c: &[(usize, f32)]| {
        median(
            c.iter()
                .map(|(_, v)| {
                    let semis = (v + 1200.0 * (100.0f32 / 440.0).log2()) / 100.0;
                    (semis - semis.round()).abs() * 100.0
                })
                .collect(),
        )
    };
    let (dry, wet) = (between(&contour(&x)), between(&contour(&tuned.audio)));
    assert!(
        dry > 15.0 && wet > 15.0,
        "median distance to a note: {dry} cents dry, {wet} tuned"
    );
}

#[test]
fn a_steady_voice_is_left_as_it_is() {
    let x = voiced(|_| 205.0, 0.8, &FORMANTS, 0.5);
    let tuned = tune(&x, RATE, &TuneParams::speech(Polish::clean()));
    let (from, to) = (RATE as usize / 10, x.len() - RATE as usize / 10);
    let err: Vec<f32> = (from..to).map(|i| tuned.audio[i] - x[i]).collect();
    let snr = 20.0 * (rms(&x[from..to]) / rms(&err).max(1e-12)).log10();
    assert!(
        snr >= 30.0,
        "a steady voice came back {snr} dB above the change"
    );
}

#[test]
fn lively_widens_the_contour_and_lets_the_phrase_fall() {
    // two sentences' worth of intonation: 150 cents either side of 200 Hz, twice a second, for 2.4 s
    let x = voiced(
        |t| 200.0 * 2f64.powf(150.0 / 1200.0 * (std::f64::consts::TAU * 2.0 * t).sin()),
        2.4,
        &FORMANTS,
        0.5,
    );
    let clean = contour(&tune(&x, RATE, &TuneParams::speech(Polish::clean())).audio);
    let lively = contour(&tune(&x, RATE, &TuneParams::speech(Polish::lively())).audio);
    let late = |c: &[(usize, f32)]| -> Vec<f32> {
        c.iter()
            .filter(|(i, _)| *i >= 280)
            .map(|(_, v)| *v)
            .collect()
    };
    let swing = |v: &[f32]| {
        let m = v.iter().sum::<f32>() / v.len() as f32;
        (v.iter().map(|c| (c - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
    };
    let (c, l) = (late(&clean), late(&lively));
    assert!(c.len() > 100 && l.len() > 100);
    assert!(
        swing(&l) >= 1.1 * swing(&c),
        "swing {} cents clean, {} lively",
        swing(&c),
        swing(&l)
    );
    let fall = median(c) - median(l);
    assert!(
        (40.0..=160.0).contains(&fall),
        "the phrase fell {fall} cents"
    );
}

//! The audio-reactive looks (Chladni sand, spectrogram strip, ripple) as profile cases, each fed a scripted voice
//! instead of a device: a syllable envelope (about 4 a second) on a gliding pitch for the sand and the ripple, a
//! two-tone with a rising sweep for the strip. Shared by a profiling run and the stills example. Not for
//! windows.

use crate::profile_bench::{Case, SIZE};
use vulpine_gpui_scene3d_scenes::chladni::{Chladni, ChladniControl};
use vulpine_gpui_scene3d_scenes::ripple::{RippleControl, RippleField};
use vulpine_gpui_scene3d_scenes::spectro::{Spectro, SpectroControl, RATE};
use vulpine_gpui_surface::{Frame, Gpu, OutputColor, Scene3d, Wake, FORMAT};

/// A voice envelope, 0..1: syllables about four a second with a breath between phrases.
pub fn envelope(t: f64) -> f32 {
    let syl = (0.5 - 0.5 * (t * std::f64::consts::TAU * 4.0).cos()).powf(0.7);
    let phrase = if (t % 3.0) < 2.2 { 1.0 } else { 0.0 };
    (syl * phrase) as f32
}

/// A pitch glide, Hz, over 3 s phrases.
pub fn pitch(t: f64) -> f32 {
    let p = ((t % 3.0) / 3.0) as f32;
    180.0 + 1100.0 * (0.5 - 0.5 * (p * std::f32::consts::TAU).cos())
}

/// A scene that runs `feed(now)` before every frame.
struct Fed<S: Scene3d> {
    scene: S,
    feed: Box<dyn FnMut(f64)>,
}

impl<S: Scene3d> Scene3d for Fed<S> {
    fn draw(&mut self, f: &mut Frame<'_>) -> Wake {
        (self.feed)(f.now);
        self.scene.draw(f)
    }
}

/// One syllable-modulated tone with a rising companion, `n` samples from sample `at`.
pub fn voice_samples(at: usize, n: usize) -> Vec<f32> {
    (at..at + n)
        .map(|i| {
            let t = i as f64 / f64::from(RATE);
            let f1 = f64::from(pitch(t));
            let tone = (std::f64::consts::TAU * f1 * t).sin() * 0.5
                + (std::f64::consts::TAU * f1 * 3.0 * t).sin() * 0.2;
            (tone * f64::from(envelope(t)) * 0.6) as f32
        })
        .collect()
}

pub fn cases(gpu: &Gpu) -> Vec<Case> {
    cases_with(gpu, vulpine_gpui_scene3d_scenes::chladni::GRAINS)
}

fn cases_with(gpu: &Gpu, grains: u32) -> Vec<Case> {
    let case = |name, scene: Box<dyn Scene3d>| Case {
        name,
        scene,
        size: SIZE,
        scale: 2.0,
        color: OutputColor::Srgb,
    };
    let sand = ChladniControl::new();
    let sand_feed = sand.clone();
    let ripple = RippleControl::new();
    let ripple_feed = ripple.clone();
    let strip = SpectroControl::new();
    let strip_feed = strip.clone();
    let mut sent = 0usize;
    vec![
        case(
            "chladni 100k grains",
            Box::new(Fed {
                scene: Chladni::with_grains(gpu, FORMAT, sand, grains),
                feed: Box::new(move |t| {
                    sand_feed.set_level(envelope(t));
                    sand_feed.set_frequency(pitch(t));
                }),
            }),
        ),
        case(
            "spectrogram strip",
            Box::new(Fed {
                scene: Spectro::new(gpu, FORMAT, strip),
                feed: Box::new(move |_| {
                    // The mic's 1/60 s: 267 samples a frame.
                    let n = (RATE / 60.0) as usize;
                    strip_feed.push(&voice_samples(sent, n));
                    sent += n;
                }),
            }),
        ),
        case(
            "ripple 64x64",
            Box::new(Fed {
                scene: RippleField::new(gpu, FORMAT, ripple),
                feed: Box::new(move |t| ripple_feed.set_level(envelope(t))),
            }),
        ),
    ]
}

/// Each look at a loud moment of the scripted voice (1.87 s in), `size` px square: its name and RGBA rows.
pub fn stills(gpu: &Gpu, size: u32, grains: u32) -> Vec<(&'static str, Vec<u8>)> {
    cases_with(gpu, grains)
        .into_iter()
        .map(|mut case| {
            let target = vulpine_gpui_surface::offscreen::Offscreen::new(gpu, (size, size));
            for n in 0..=112 {
                target.draw(gpu, case.scene.as_mut(), f64::from(n) / 60.0, 1.0);
            }
            (case.name, target.read_rgba(gpu))
        })
        .collect()
}

/// The strip's CPU cost: milliseconds for one column (Welch over [`vulpine_gpui_scene3d_scenes::spectro::WINDOWS`] windows, the rows, the
/// palette) over `columns` columns of the scripted voice: median and worst.
pub fn spectro_cpu_ms(columns: usize) -> (f64, f64) {
    use vulpine_gpui_scene3d_scenes::spectro::{rows_of, OklabRamp, Spectro, Welch};
    let (welch, palette) = (Welch::new(), OklabRamp::new());
    let hop = (RATE / vulpine_gpui_scene3d_scenes::spectro::COLUMNS_PER_S) as usize;
    let voice = voice_samples(0, hop * columns + Spectro::interval());
    let mut ms: Vec<f64> = (0..columns)
        .map(|c| {
            let started = std::time::Instant::now();
            let rows = rows_of(&welch.column_db(&voice[c * hop..c * hop + Spectro::interval()]));
            let colors: Vec<[u8; 4]> = rows.iter().map(|&db| palette.color(db)).collect();
            std::hint::black_box(colors);
            started.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    (ms[ms.len() / 2], ms[ms.len() - 1])
}

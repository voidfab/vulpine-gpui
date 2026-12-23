//! What an app holds once it turns interface sounds on: a [`Bank`] of every play it may make, rendered once at start
//! (never on a frame, never on the turn), and a [`Sink`] the samples are handed to. Nothing here plays: the app gives
//! the bank its own device sink. Tests and examples hand it a [`NullSink`] (counts, keeps nothing) or a [`FileSink`]
//! (one numbered WAV per play, for an offline film), so no test can reach a speaker.

use std::path::{Path, PathBuf};

use vulpine_gpui_audio_io::wav::{self, BitDepth};

use crate::policy::Sound;
use crate::render::{Play, Renderer};
use crate::theme::SoundTheme;

/// Where a play's samples go. An app's sink plays them on its device; a test's sink never does.
pub trait Sink {
    /// One play: mono samples at `sample_rate`, at the level the theme bakes in (play them as they are).
    fn play(&mut self, samples: &[f32], sample_rate: u32);
}

/// A sink that plays nothing and keeps nothing: it counts plays and their samples (what a test asks of it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NullSink {
    pub plays: usize,
    pub samples: usize,
}

impl Sink for NullSink {
    fn play(&mut self, samples: &[f32], _sample_rate: u32) {
        self.plays += 1;
        self.samples += samples.len();
    }
}

/// A sink that writes each play as `<folder>/<nnn>.wav` (16-bit mono), for an offline film or an ear test. Nothing is
/// played; a write that fails is counted, not raised (a sink never stops the app).
#[derive(Clone, Debug)]
pub struct FileSink {
    folder: PathBuf,
    written: Vec<PathBuf>,
    failed: usize,
}

impl FileSink {
    pub fn new(folder: impl Into<PathBuf>) -> FileSink {
        FileSink {
            folder: folder.into(),
            written: Vec::new(),
            failed: 0,
        }
    }

    /// The files written so far, in play order.
    pub fn written(&self) -> &[PathBuf] {
        &self.written
    }

    /// Plays whose file could not be written.
    pub fn failed(&self) -> usize {
        self.failed
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

impl Sink for FileSink {
    fn play(&mut self, samples: &[f32], sample_rate: u32) {
        let path = self
            .folder
            .join(format!("{:03}.wav", self.written.len() + self.failed));
        let bytes = wav::encode(&[samples], sample_rate, BitDepth::Pcm16);
        match std::fs::create_dir_all(&self.folder).and_then(|()| std::fs::write(&path, bytes)) {
            Ok(()) => self.written.push(path),
            Err(_) => self.failed += 1,
        }
    }
}

/// Every play an app may make, rendered once: each [`Sound`] in `variants` takes (seeds 0 on), so repeats are not
/// identical, at the level the theme bakes in.
#[derive(Clone, Debug)]
pub struct Bank {
    sample_rate: u32,
    sounds: Vec<(Sound, Vec<Vec<f32>>, usize)>,
}

impl Bank {
    /// Renders `sounds` from `theme` at `sample_rate`, `variants` takes each (at least one).
    pub fn render(theme: &SoundTheme, sample_rate: u32, sounds: &[Sound], variants: u32) -> Bank {
        let renderer = Renderer::new(sample_rate);
        let mut out: Vec<(Sound, Vec<Vec<f32>>, usize)> = Vec::with_capacity(sounds.len());
        for sound in sounds {
            if out.iter().any(|(held, _, _)| held == sound) {
                continue;
            }
            let takes = (0..variants.max(1))
                .map(|seed| {
                    let mut play = Play::new(sound.emphasis).seed(seed);
                    if sound.back {
                        play = play.back();
                    }
                    renderer.render(theme, sound.cue, &play)
                })
                .collect();
            out.push((*sound, takes, 0));
        }
        Bank {
            sample_rate,
            sounds: out,
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The bank's size in bytes of samples (what an app holds in memory).
    pub fn bytes(&self) -> usize {
        self.sounds
            .iter()
            .flat_map(|(_, takes, _)| takes)
            .map(|take| take.len() * std::mem::size_of::<f32>())
            .sum()
    }

    /// Whether the bank holds `sound`.
    pub fn holds(&self, sound: Sound) -> bool {
        self.sounds.iter().any(|(held, _, _)| *held == sound)
    }

    /// Plays `sound` into `sink` (its next take); false when the bank does not hold it.
    pub fn play(&mut self, sound: Sound, sink: &mut dyn Sink) -> bool {
        let rate = self.sample_rate;
        let Some((_, takes, next)) = self.sounds.iter_mut().find(|(held, _, _)| *held == sound)
        else {
            return false;
        };
        sink.play(&takes[*next], rate);
        *next = (*next + 1) % takes.len();
        true
    }
}

#[cfg(test)]
#[path = "bank_tests.rs"]
mod tests;

//! Seekable word highlighting. The caller owns the playhead and the shaped
//! glyphs; a clock sample can never change the text or its layout.

use std::time::Duration;

/// A timed token. `text` can be an owned string or a byte range into a
/// paragraph the host has already laid out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimedWord<T = String> {
    pub text: T,
    pub start: Duration,
    pub end: Duration,
}

/// Fraction of the word's width to illuminate, independent of its glyph
/// count. A zero-length token lands at its start.
pub fn progress(start: Duration, end: Duration, position: Duration) -> f32 {
    if position < start {
        0.
    } else if position >= end {
        1.
    } else {
        (position - start).div_duration_f64(end - start) as f32
    }
}

/// Completed words keep their ink. Only `Filling` needs a moving mask.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WordPhase {
    /// Hold the previous reading until the next onset.
    Gap { completed: usize, until: Duration },
    /// Every word before `index` is complete.
    Filling { index: usize, fraction: f32 },
    /// No more frames, including for an empty line.
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Karaoke<T = String> {
    words: Vec<TimedWord<T>>,
}

impl<T> Karaoke<T> {
    /// Keep text order; never sort a clock error into a different sentence.
    ///
    /// # Errors
    /// Returns the first index whose time goes backwards or overlaps a word.
    pub fn new(words: Vec<TimedWord<T>>) -> Result<Self, usize> {
        let mut edge = Duration::ZERO;
        for (i, word) in words.iter().enumerate() {
            if word.start < edge || word.end < word.start {
                return Err(i);
            }
            edge = word.end;
        }
        Ok(Self { words })
    }

    pub fn words(&self) -> &[TimedWord<T>] {
        &self.words
    }

    /// Mask the prefix through this token and fraction. A breath holds
    /// the last word; before onset and after completion show ordinary text.
    pub fn highlight(&self, position: Duration) -> Option<(&T, f32)> {
        let (index, fraction) = match self.at(position) {
            WordPhase::Filling { index, fraction } => (index, fraction),
            WordPhase::Gap { completed, .. } => (completed.checked_sub(1)?, 1.),
            WordPhase::Done => return None,
        };
        Some((&self.words[index].text, fraction))
    }

    /// Read the actual playback position. Skipped paints, pauses and seeks
    /// need no corrective animation or replay of preceding ticks.
    pub fn at(&self, position: Duration) -> WordPhase {
        let index = self.words.partition_point(|word| word.end <= position);
        let Some(word) = self.words.get(index) else {
            return WordPhase::Done;
        };
        if position < word.start {
            WordPhase::Gap {
                completed: index,
                until: word.start,
            }
        } else {
            WordPhase::Filling {
                index,
                fraction: progress(word.start, word.end, position),
            }
        }
    }
}

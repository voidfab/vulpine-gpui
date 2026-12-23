//! One voice line on the host's clocks. Feed it the same readings as `AuraView`.
//! It never requests a frame, reveals invented letters, or advances the audio cursor.

use std::ops::Range;

use gpui::{
    canvas, div, px, App, ElementId, FontWeight, HighlightStyle, ParentElement, Rgba, Role,
    SharedString, Styled, StyledText,
};
use vulpine_gpui_motion::voice_env;

use crate::a11y::{labeled, Node};
use crate::presence::blend;
use crate::text_fx::Typewriter;
use crate::theme::{self, ink, Tone};

#[path = "aura_caption.rs"]
mod caption;
#[path = "aura_turn_paint.rs"]
mod paint;
pub use caption::CaptionInk;

#[derive(Clone, Debug, Default)]
enum Phase {
    #[default]
    Quiet,
    Listening {
        from: usize,
        changed: f64,
    },
    Thinking,
    Speaking {
        spoken: usize,
        active: Option<(Range<usize>, f32)>,
    },
}

/// A partial, its correction, and the reply's moving highlight. Keep one per conversation input.
/// Call `listen` as each sample or partial arrives, using elapsed seconds from the start of listening.
/// A reply uses only its playback position, including on a pause or seek.
#[derive(Debug, Default)]
pub struct TurnLine {
    words: SharedString,
    phase: Phase,
    seconds: f64,
    energy: f32,
}

fn energy(rms: f32) -> f32 {
    if !rms.is_finite() {
        return 0.;
    }
    voice_env::shape((rms * 4.).clamp(0., 1.), 0.024)
}

// Return the first revised *word*, not the first differing byte in a UTF-8 sequence.
fn revision(old: &str, new: &str) -> usize {
    let mut start = 0;
    for ((i, ch), previous) in new.char_indices().zip(old.chars()) {
        if ch != previous {
            break;
        }
        if ch.is_whitespace() {
            start = i + ch.len_utf8();
        }
    }
    if new
        .strip_prefix(old)
        .is_some_and(|rest| rest.starts_with(char::is_whitespace))
    {
        return old.len();
    }
    start
}

impl TurnLine {
    /// The full current hypothesis. An empty hypothesis shows the listening state, not the last turn.
    pub fn listen(&mut self, partial: impl Into<SharedString>, rms: f32, seconds: f64) {
        let partial = partial.into();
        let seconds = if seconds.is_finite() {
            seconds.max(0.)
        } else {
            0.
        };
        let restart = !matches!(self.phase, Phase::Listening { .. }) || seconds < self.seconds;
        if restart || partial != self.words {
            self.phase = Phase::Listening {
                from: if restart {
                    0
                } else {
                    revision(&self.words, &partial)
                },
                changed: seconds,
            };
            self.words = partial;
        }
        self.seconds = seconds;
        self.energy = energy(rms);
    }

    /// Pin the final transcript while the existing aura beam takes over.
    pub fn think(&mut self, words: impl Into<SharedString>) {
        self.quiet(words);
        self.phase = Phase::Thinking;
    }

    /// Keep the whole reply readable. Highlight only a word covered by an audio mark.
    pub fn speak(&mut self, reply: &Typewriter, cursor_ms: Option<f64>, rms: f32) {
        let cursor = cursor_ms.filter(|t| t.is_finite() && *t >= 0.);
        if self.words.as_ref() != reply.text() {
            self.words = reply.text().to_owned().into();
        }
        let (spoken, active) = reply.spoken(cursor);
        self.phase = Phase::Speaking { spoken, active };
        self.seconds = cursor.unwrap_or_default() / 1000.;
        self.energy = if cursor.is_some() { energy(rms) } else { 0. };
    }

    /// A prompt or the last answer at rest. Drops any active word and mic energy.
    pub fn quiet(&mut self, words: impl Into<SharedString>) {
        self.words = words.into();
        self.phase = Phase::Quiet;
        self.seconds = 0.;
        self.energy = 0.;
    }

    /// A single accessible label. Pass the demo's design scale, or 1 on a normal GPUI surface.
    pub fn draw(&self, id: impl Into<ElementId>, scale: f32, reduced: bool, cx: &App) -> Node {
        let still = reduced || cx.reduce_motion();
        let scale = if scale.is_finite() && scale > 0. {
            scale
        } else {
            1.
        };
        let (phase, accent) = match self.phase {
            Phase::Quiet => ("", Tone::Soft),
            Phase::Listening { .. } => ("Listening", Tone::Info),
            Phase::Thinking => ("Thinking", Tone::Accent),
            Phase::Speaking { .. } => ("Speaking", Tone::Warn),
        };
        let accent = ink(accent);
        let text = if self.words.is_empty() {
            SharedString::from(if phase.is_empty() { "Ready" } else { phase })
        } else {
            self.words.clone()
        };
        let mut runs = Vec::with_capacity(2);
        let mut trace = None;
        let color = |c: Rgba| HighlightStyle {
            color: Some(c.into()),
            ..Default::default()
        };
        if !still {
            match &self.phase {
                Phase::Listening { from, changed } if !self.words.is_empty() => {
                    let flash = (1. - (self.seconds - changed) as f32 / 0.42).clamp(0., 1.);
                    if flash > 0. && *from < text.len() {
                        runs.push((
                            *from..text.len(),
                            color(blend(ink(Tone::Strong), accent, flash)),
                        ));
                        trace = Some(paint::Trace::Arrival {
                            end: text.len(),
                            flash,
                        });
                    }
                }
                Phase::Speaking {
                    spoken,
                    active: Some((range, t)),
                } if !range.is_empty() => {
                    runs.push((range.clone(), color(accent)));
                    if range.end < text.len() {
                        runs.push((range.end..text.len(), color(ink(Tone::Soft))));
                    }
                    debug_assert!(*spoken <= range.start);
                    trace = Some(paint::Trace::Word {
                        bytes: range.clone(),
                        progress: *t,
                    });
                }
                Phase::Speaking { spoken, .. } if *spoken > 0 && *spoken < text.len() => {
                    runs.push((*spoken..text.len(), color(ink(Tone::Soft))));
                }
                _ => {}
            }
        }
        let styled = StyledText::new(text.clone()).with_highlights(runs);
        let layout = styled.layout().clone();
        let mut copy = div()
            .relative()
            .text_size(px(20. * scale))
            .line_height(px(28. * scale))
            .text_color(ink(Tone::Strong))
            .child(styled);
        if let Some(trace) = trace {
            copy = copy.child(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, _| {
                        trace.paint(&layout, scale, accent, window);
                    },
                )
                .absolute()
                .inset_0(),
            );
        }
        let mut column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(4. * scale));
        if !phase.is_empty() && !self.words.is_empty() {
            column = column.child(
                div()
                    .font_family(theme::MONO)
                    .text_size(px(11. * scale))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(accent)
                    .child(phase.to_uppercase()),
            );
        }
        let level = if still { 0. } else { self.energy };
        labeled(id, Role::Label, text)
            .flex()
            .w_full()
            .items_center()
            .gap(px(16. * scale))
            .child(paint::iris(scale, accent, level, self.seconds as f32))
            .child(column.child(copy))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turn_ink_changes_whole_words_and_restarts_on_clock_rewind() {
        for (old, new, want) in [
            ("a café", "a cafés", "cafés"),
            ("a café", "a cañon", "cañon"),
            ("hello", "hello there", " there"),
            ("東", "東京", "東京"),
        ] {
            assert_eq!(&new[revision(old, new)..], want);
        }
        let mut line = TurnLine::default();
        line.listen("hello", 0., 1.);
        line.listen("hello", 0.2, 1.3);
        assert!(matches!(line.phase, Phase::Listening { changed: 1., .. }));
        line.listen("hello", 0., 0.);
        assert!(matches!(line.phase, Phase::Listening { changed: 0., .. }));
    }

    #[test]
    fn turn_iris_does_not_turn_noise_or_bad_samples_into_speech() {
        for rms in [-1., 0., 0.003, f32::NAN, f32::INFINITY] {
            assert_eq!(energy(rms), 0.);
        }
        assert!(energy(0.03) < energy(0.2));
    }
}

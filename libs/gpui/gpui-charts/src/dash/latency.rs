//! After reference #51 (a latency histogram with a percentile marker over a shaded tail).
//!
//! [`Latency`]: a set of timings (ms) binned on one axis from zero, the bins past a limit in the warn color over a
//! faint band (the slow tail), the p50 a dashed marker and the p95 the lit one, the p95 big over the chart and the
//! counts in a stat row. Light: the p95 marker's glow and the figure (the one number the card is about). Motion: the
//! bins rise left to right (`rise`, 400 ms, settle), then the markers drop in with a small overshoot (`mark`, 260 ms,
//! pop, 180 ms in) while the figure rolls from the old p95 (`count`, 360 ms, out-expo).

use gpui::{div, px, AnyElement, IntoElement, ParentElement, SharedString, Styled};

use super::budget::seconds;
use super::chrome::{self, hero, mono, roll, slot, stats, Light, Stat};
use super::{ease, CardColors, Cue, DashBody, Phase};
use crate::chart::histo::Histo;
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_looks::paint::PaintMode;

/// The bins across the axis.
pub const BINS: usize = 28;

#[derive(Clone, Debug, PartialEq)]
pub struct Latency {
    pub title: SharedString,
    pub subtitle: SharedString,
    /// The timings (ms), any order; a figure that is not a number is left out.
    pub samples_ms: Vec<f32>,
    /// Past this a timing is slow (ms).
    pub limit_ms: f32,
    /// What one timing is ("call", "turn"): the stat row's words.
    pub noun: SharedString,
}

/// The `p` quantile (0..1) of `values` by nearest rank; `NaN` for none.
pub fn quantile(values: &[f32], p: f32) -> f32 {
    let mut v: Vec<f32> = values.iter().copied().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return f32::NAN;
    }
    v.sort_by(f32::total_cmp);
    let i = ((v.len() - 1) as f32 * p.clamp(0.0, 1.0)).round() as usize;
    v[i.min(v.len() - 1)]
}

impl Latency {
    fn finite(&self) -> Vec<f32> {
        self.samples_ms
            .iter()
            .copied()
            .filter(|x| x.is_finite() && *x >= 0.0)
            .collect()
    }

    /// The axis's end (ms): past the slowest timing and past the limit, so the tail always has room.
    pub fn span(&self) -> f32 {
        let slowest = self.finite().into_iter().fold(0.0_f32, f32::max);
        let limit = if self.limit_ms.is_finite() && self.limit_ms > 0.0 {
            self.limit_ms * 1.6
        } else {
            1.0
        };
        (slowest * 1.05).max(limit).max(1.0)
    }

    /// The timings in [`BINS`] bins over `0..span`.
    pub fn bins(&self) -> Vec<f32> {
        let span = self.span();
        let mut bins = vec![0.0; BINS];
        for ms in self.finite() {
            let i = ((ms / span) * BINS as f32) as usize;
            bins[i.min(BINS - 1)] += 1.0;
        }
        bins
    }

    /// How many timings are past the limit.
    pub fn slow(&self) -> usize {
        self.finite()
            .iter()
            .filter(|ms| **ms > self.limit_ms)
            .count()
    }

    pub fn p50(&self) -> f32 {
        quantile(&self.samples_ms, 0.5)
    }

    pub fn p95(&self) -> f32 {
        quantile(&self.samples_ms, 0.95)
    }
}

impl DashBody for Latency {
    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        400.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        if old.is_some_and(|o| o.samples_ms == self.samples_ms && o.limit_ms == self.limit_ms) {
            return Vec::new();
        }
        vec![
            Cue::new("rise", ease::SWEEP, ease::SETTLE),
            Cue::new("mark", ease::POP_IN, ease::POP).after(0.18),
            Cue::new("count", ease::COUNT, ease::OUT_EXPO),
        ]
    }

    fn draw(
        &self,
        old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> AnyElement {
        let span = self.span();
        let (p50, p95) = (self.p50(), self.p95());
        let at = |ms: f32| if ms.is_finite() { ms / span } else { 0.0 };
        let limit_bin = ((self.limit_ms / span) * BINS as f32).ceil() as usize;
        let mut histo = Histo::new(self.bins(), with_alpha(ink.text, 0.78), ink.rule)
            .tail(limit_bin, ink.warn)
            .rise(phase.get("rise"), phase.get("mark"));
        if p50.is_finite() {
            histo = histo.marker(at(p50), ink.muted, false);
        }
        if p95.is_finite() {
            histo = histo.marker(at(p95), ink.lit, true);
        }
        let n = self.finite().len();
        let slow = self.slow();
        let from = old.map_or(p95, Latency::p95);
        let shown = if p95.is_finite() {
            roll(from, p95, phase.get("count"))
        } else {
            f32::NAN
        };
        let says = format!(
            "{n} timings, p50 {}, p95 {}, {slow} past {}",
            seconds(p50),
            seconds(p95),
            seconds(self.limit_ms)
        );
        let mut axis = div().flex().justify_between();
        for word in ["0".to_string(), seconds(span / 2.0), seconds(span)] {
            axis = axis.child(mono(word, chrome::SMALL, ink.muted));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(chrome::header(
                &self.title,
                mono(self.subtitle.clone(), chrome::SMALL, ink.muted),
                ink,
            ))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(10.0))
                    .child(hero(
                        seconds(shown),
                        "p95",
                        26.0,
                        ink.white,
                        Light::PHOSPHOR.rolling(phase, "count", &format!("{}-hero", self.title)),
                        look,
                        ink,
                    ))
                    .child(mono(
                        format!("limit {}", seconds(self.limit_ms)),
                        chrome::BODY,
                        if slow > 0 { ink.warn } else { ink.muted },
                    )),
            )
            .child(slot(
                format!("{}-histo", self.title),
                format!("{} distribution", self.title),
                says,
                120.0,
                look,
                histo,
            ))
            .child(axis)
            .child(stats(
                &[
                    Stat::new(format!("{}s", self.noun), n.to_string()),
                    Stat::new("p50", seconds(p50)),
                    Stat::new("slow", slow.to_string()).warn(slow > 0),
                ],
                ink,
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calls(ms: &[f32]) -> Latency {
        Latency {
            title: "Tool latency".into(),
            subtitle: "the last calls".into(),
            samples_ms: ms.to_vec(),
            limit_ms: 1500.0,
            noun: "call".into(),
        }
    }

    #[test]
    fn the_bins_hold_every_timing_and_the_tail_counts_the_slow_ones() {
        let l = calls(&[35.0, 420.0, 640.0, 910.0, 2140.0, f32::NAN, -3.0]);
        assert_eq!(l.bins().iter().sum::<f32>(), 5.0);
        assert_eq!(l.slow(), 1);
        assert!(l.span() >= 2140.0 && l.span() >= 2400.0);
        assert_eq!(l.p50(), 640.0);
        assert!(quantile(&[], 0.5).is_nan());
    }

    #[test]
    fn the_same_timings_play_nothing() {
        let l = calls(&[100.0, 200.0]);
        assert_eq!(l.cues(None).len(), 3);
        assert!(l.cues(Some(&l)).is_empty());
        assert_eq!(l.cues(Some(&calls(&[100.0]))).len(), 3);
    }
}

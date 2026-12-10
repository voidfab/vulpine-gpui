//! After reference #48 (a traffic clock: a ring of hour bars round a big total).
//!
//! [`Hours`]: counts per period round a dial ([`crate::chart::dial`]), the latest period at 12 o'clock and the day
//! running clockwise from a day ago, the total big in the hub, a dot on each period that held a flagged count, and a
//! stat row (the busiest period, the latest, how many periods were flagged). Light: the latest period's bar and the
//! hub's figure. Motion: the bars sweep in clockwise (`sweep`, 400 ms, settle) while the total rolls (`count`, 360
//! ms, out-expo).

use gpui::{div, px, AnyElement, IntoElement, ParentElement, SharedString, Styled};

use super::chrome::{self, hero, mono, roll, slot, stats, Light, Stat};
use super::{ease, CardColors, Cue, DashBody, Phase};
use crate::chart::dial::Dial;
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_looks::paint::PaintMode;

#[derive(Clone, Debug, PartialEq)]
pub struct Hours {
    pub title: SharedString,
    pub subtitle: SharedString,
    /// Counts per period, oldest first; the last is the one ending now.
    pub counts: Vec<u32>,
    /// Flagged counts per period (errors), the same length or shorter.
    pub flagged: Vec<u32>,
    /// What one count is ("event"), and what a period is called from now ("h ago").
    pub noun: SharedString,
    pub ago: SharedString,
}

impl Hours {
    pub fn total(&self) -> u64 {
        self.counts.iter().map(|&c| u64::from(c)).sum()
    }

    /// The busiest period's index (the latest of equals) and count; `None` when every period is empty.
    pub fn peak(&self) -> Option<(usize, u32)> {
        self.counts
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, c)| *c > 0)
            .max_by_key(|(i, c)| (*c, *i))
    }

    /// Period `i` in words from now: "now", "3 h ago".
    pub fn when(&self, i: usize) -> String {
        let back = self.counts.len().saturating_sub(i + 1);
        if back == 0 {
            "now".into()
        } else {
            format!("{back} {}", self.ago)
        }
    }

    fn shares(&self) -> Vec<f32> {
        let top = self.counts.iter().copied().max().unwrap_or(0).max(1) as f32;
        self.counts.iter().map(|&c| c as f32 / top).collect()
    }
}

impl DashBody for Hours {
    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        380.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        if old.is_some_and(|o| o.counts == self.counts && o.flagged == self.flagged) {
            return Vec::new();
        }
        vec![
            Cue::new("sweep", ease::SWEEP, ease::SETTLE),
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
        let flagged: Vec<bool> = (0..self.counts.len())
            .map(|i| self.flagged.get(i).copied().unwrap_or(0) > 0)
            .collect();
        let flagged_hours = flagged.iter().filter(|f| **f).count();
        let dial = Dial::new(self.shares(), with_alpha(ink.text, 0.62), ink.lit, ink.dim)
            .flagged(flagged, ink.alert)
            .sweep(phase.get("sweep"));
        let total = self.total();
        let from = old.map_or(total, Hours::total) as f32;
        let shown = roll(from, total as f32, phase.get("count"));
        let peak = self.peak();
        let latest = self.counts.last().copied().unwrap_or(0);
        let says = match peak {
            Some((i, c)) => format!(
                "{total} {}s; busiest {} with {c}; {latest} {}",
                self.noun,
                self.when(i),
                self.when(self.counts.len().saturating_sub(1))
            ),
            None => format!("no {}s", self.noun),
        };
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
                    .relative()
                    .h(px(220.0))
                    .w_full()
                    .child(slot(
                        format!("{}-dial", self.title),
                        format!("{} by period", self.title),
                        says,
                        220.0,
                        look,
                        dial,
                    ))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .child(hero(
                                format!("{shown:.0}"),
                                "",
                                34.0,
                                ink.white,
                                Light::PHOSPHOR.rolling(
                                    phase,
                                    "count",
                                    &format!("{}-hero", self.title),
                                ),
                                look,
                                ink,
                            ))
                            .child(mono(format!("{}s", self.noun), chrome::SMALL, ink.muted)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(mono(self.when(0), chrome::SMALL, ink.muted))
                    .child(mono("now ↑", chrome::SMALL, ink.lit)),
            )
            .child(stats(
                &[
                    // The peak's when in the label, its count alone in the value (a value as long as "37 · 4 h ago" ran
                    // into the next column).
                    Stat::new(
                        peak.map_or("busiest".to_string(), |(i, _)| {
                            format!("busiest · {}", self.when(i))
                        }),
                        peak.map_or("–".to_string(), |(_, c)| c.to_string()),
                    ),
                    // Two columns: "busiest · 4 h ago" needs the room (the dial already shows now's bar).
                    Stat::new("flagged hours", flagged_hours.to_string()).warn(flagged_hours > 0),
                ],
                ink,
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(counts: Vec<u32>) -> Hours {
        Hours {
            title: "Events by hour".into(),
            subtitle: "last 24 h".into(),
            flagged: vec![0; counts.len()],
            counts,
            noun: "event".into(),
            ago: "h ago".into(),
        }
    }

    #[test]
    fn the_peak_and_the_words_read_from_now() {
        let mut counts = vec![0; 24];
        counts[20] = 9;
        counts[23] = 3;
        let h = day(counts);
        assert_eq!(h.total(), 12);
        assert_eq!(h.peak(), Some((20, 9)));
        assert_eq!(h.when(20), "3 h ago");
        assert_eq!(h.when(23), "now");
        assert_eq!(day(vec![0; 24]).peak(), None);
        assert!(h.cues(Some(&h)).is_empty());
    }
}

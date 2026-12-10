//! After reference #43 (a sensitivity panel: a threshold track with what falls either side).
//!
//! [`Address`]: a model's score (0..1) for each recent item on one track ([`crate::chart::split`]), the items acted on
//! standing above the line and the dropped ones hanging below, so the band where the two sides overlap (or the clean
//! gap between them) reads at a glance; items a label calls wrong wear the flag color. A stat row counts each side
//! and the flagged. Light: the newest item's tick and the figure. Motion: the ticks drop in from the line, oldest
//! first (`drop`, 400 ms, settle), the figure rolls (`count`, 360 ms, out-expo).

use gpui::{div, px, AnyElement, IntoElement, ParentElement, SharedString, Styled};

use super::chrome::{self, hero, mono, roll, slot, stats, Light, Stat};
use super::{ease, CardColors, Cue, DashBody, Phase};
use crate::chart::split::{Notch, Split};
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_looks::paint::PaintMode;

/// One item: its score, whether it was acted on, whether a label calls the call wrong.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub score: f32,
    pub acted: bool,
    pub flagged: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub title: SharedString,
    pub subtitle: SharedString,
    /// Oldest first.
    pub items: Vec<Item>,
    /// The two sides' words ("acted", "dropped") and the score's ("is a command").
    pub yes: SharedString,
    pub no: SharedString,
    pub score: SharedString,
}

impl Address {
    fn split(&self, ink: &CardColors) -> Split {
        Split::new(
            self.items
                .iter()
                .map(|i| Notch {
                    at: i.score,
                    above: i.acted,
                    flagged: i.flagged,
                })
                .collect(),
            ink.lit,
            with_alpha(ink.muted, 0.9),
            ink.warn,
            ink.rule,
        )
    }

    /// The share of items acted on (0..1); 0 for none.
    pub fn acted_share(&self) -> f32 {
        if self.items.is_empty() {
            return 0.0;
        }
        self.items.iter().filter(|i| i.acted).count() as f32 / self.items.len() as f32
    }

    /// The split in words: "overlap 0.34–0.61" or "clean gap 0.34–0.72".
    pub fn verdict(&self, ink: &CardColors) -> (String, bool) {
        let split = self.split(ink);
        match (split.overlap(), split.gap()) {
            (Some((lo, hi)), _) => (format!("overlap {lo:.2}–{hi:.2}"), true),
            (None, Some((lo, hi))) => (format!("clean gap {lo:.2}–{hi:.2}"), false),
            _ => ("one side only".into(), false),
        }
    }
}

impl DashBody for Address {
    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        400.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        if old.is_some_and(|o| o.items == self.items) {
            return Vec::new();
        }
        vec![
            Cue::new("drop", ease::SWEEP, ease::SETTLE),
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
        let split = self.split(ink).drop(phase.get("drop"));
        let (verdict, crossed) = self.verdict(ink);
        let share = self.acted_share();
        let from = old.map_or(share, Address::acted_share);
        let shown = roll(from, share, phase.get("count"));
        let acted = self.items.iter().filter(|i| i.acted).count();
        let flagged = self.items.iter().filter(|i| i.flagged).count();
        let says = format!(
            "{} items, {acted} {}, {} {}; {verdict}",
            self.items.len(),
            self.yes,
            self.items.len() - acted,
            self.no
        );
        let mut scale = div().flex().justify_between();
        for word in ["0", "0.5", "1"] {
            scale = scale.child(mono(word, chrome::SMALL, ink.muted));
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
                        format!("{:.0}%", shown * 100.0),
                        self.yes.clone(),
                        26.0,
                        ink.white,
                        Light::PHOSPHOR.rolling(phase, "count", &format!("{}-hero", self.title)),
                        look,
                        ink,
                    ))
                    .child(mono(
                        verdict,
                        chrome::BODY,
                        if crossed { ink.warn } else { ink.muted },
                    )),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(mono(format!("↑ {}", self.yes), chrome::SMALL, ink.lit))
                    .child(mono(self.score.clone(), chrome::SMALL, ink.muted)),
            )
            .child(slot(
                format!("{}-split", self.title),
                format!("{} by {}", self.title, self.score),
                says,
                96.0,
                look,
                split,
            ))
            // The scale under the whole track (its 0 and 1 are the track's ends), the lower side's word under it.
            .child(scale.px(px(4.0)))
            .child(mono(format!("↓ {}", self.no), chrome::SMALL, ink.muted))
            .child(stats(
                &[
                    Stat::new(self.yes.clone(), acted.to_string()),
                    Stat::new(self.no.clone(), (self.items.len() - acted).to_string()),
                    Stat::new("labeled wrong", flagged.to_string()).warn(flagged > 0),
                ],
                ink,
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(score: f32, acted: bool) -> Item {
        Item {
            score,
            acted,
            flagged: false,
        }
    }

    #[test]
    fn the_verdict_names_an_overlap_or_a_clean_gap() {
        let mut a = Address {
            title: "Addressed".into(),
            subtitle: "".into(),
            items: vec![
                item(0.94, true),
                item(0.61, true),
                item(0.34, false),
                item(0.08, false),
            ],
            yes: "acted".into(),
            no: "dropped".into(),
            score: "is a command".into(),
        };
        let ink = CardColors::PHOSPHOR;
        assert_eq!(a.verdict(&ink), ("clean gap 0.34–0.61".to_string(), false));
        a.items.push(item(0.7, false));
        assert!(a.verdict(&ink).1);
        assert!((a.acted_share() - 0.4).abs() < 1e-6);
        assert!(a.cues(Some(&a)).is_empty());
    }
}

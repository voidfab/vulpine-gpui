//! After reference #108 (a latency budget ring beside a latency beeswarm).
//!
//! [`Budget`]: one leg's p50 as a share of its budget on a ring of 72 ticks, the p90 (and p99) marked as longer ticks,
//! the share big in the middle, a legend row per figure. Light: the lit ticks (a halo; the run's head brightest, its
//! tail a touch dimmer, as a phosphor trace) and the middle figure. Motion: the run sweeps round from 12 o'clock and the
//! middle figure counts with it (`sweep`, 400 ms, settle).
//!
//! [`Legs`]: a beeswarm per leg, every sample drawn as its share of that leg's budget, so one dashed line at 1x is
//! every leg's budget and the dots past it are grey. Light: none but the median ticks (white); the point is the
//! spread. Motion: the dots settle out of each row's median (`settle`, 400 ms linear master; each dot eases out,
//! the median's neighbours first).

use gpui::{div, px, AnyElement, IntoElement, ParentElement, Rgba, SharedString, Styled};

use super::chrome::{self, hero, mono, roll, slot, Light};
use super::{ease, CardColors, Cue, DashBody, Phase};
use crate::chart::swarm::{Swarm, SwarmRow};
use crate::chart::ticks::TickRing;
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_looks::paint::PaintMode;

/// The legs card's name column (px).
const NAMES: f32 = 150.0;

/// Seconds in words: "1.42 s" (or "840 ms" under a second).
pub fn seconds(ms: f32) -> String {
    if !ms.is_finite() {
        return "–".into();
    }
    if ms < 1000.0 {
        format!("{ms:.0} ms")
    } else {
        format!("{:.2} s", ms / 1000.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Budget {
    pub title: SharedString,
    pub subtitle: SharedString,
    pub leg: SharedString,
    pub p50_ms: f32,
    pub p90_ms: f32,
    pub p99_ms: Option<f32>,
    pub budget_ms: f32,
}

impl Budget {
    fn share(&self, ms: f32) -> f32 {
        if self.budget_ms > 0.0 && ms.is_finite() {
            ms / self.budget_ms
        } else {
            0.0
        }
    }
}

impl DashBody for Budget {
    fn draw_compact(
        &self,
        old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> Option<AnyElement> {
        Some(super::compact::budget(self, old, phase, look, ink))
    }

    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        360.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        if old.is_some_and(|o| o.p50_ms == self.p50_ms && o.budget_ms == self.budget_ms) {
            return Vec::new();
        }
        vec![Cue::new("sweep", ease::SWEEP, ease::SETTLE)]
    }

    fn draw(
        &self,
        old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> AnyElement {
        let sweep = phase.get("sweep");
        let from = old.map_or(0.0, |o| o.share(o.p50_ms));
        let share = roll(from, self.share(self.p50_ms), sweep);
        let mut ring = TickRing::new(share, ink.cool, with_alpha(ink.muted, 0.55))
            .mark(self.share(self.p90_ms).min(1.0), ink.text);
        if let Some(p99) = self.p99_ms {
            ring = ring.mark(self.share(p99).min(1.0), with_alpha(ink.muted, 0.9));
        }
        let mut figures = vec![
            ("p50", self.p50_ms, ink.cool),
            ("p90", self.p90_ms, ink.text),
        ];
        if let Some(p99) = self.p99_ms {
            figures.push(("p99", p99, with_alpha(ink.muted, 0.9)));
        }
        let mut legend = div().flex().flex_col().gap(px(8.0));
        for (word, ms, color) in &figures {
            let pct = self.share(*ms) * 100.0;
            let over = pct > 100.0;
            legend = legend.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().size(px(8.0)).rounded(px(2.0)).bg(*color))
                    .child(
                        mono(format!("{word} · {}", seconds(*ms)), chrome::BODY, ink.text).flex_1(),
                    )
                    .child(mono(
                        if over {
                            format!("{pct:.0}% · over")
                        } else {
                            format!("{pct:.0}%")
                        },
                        chrome::BODY,
                        if over { ink.warn } else { ink.text },
                    )),
            );
        }
        let says = format!(
            "{} p50 {} of a {} budget, {:.0}%",
            self.leg,
            seconds(self.p50_ms),
            seconds(self.budget_ms),
            self.share(self.p50_ms) * 100.0
        );
        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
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
                        seconds(self.p50_ms),
                        "p50",
                        26.0,
                        ink.white,
                        Light::NONE,
                        look,
                        ink,
                    ))
                    .child(mono(
                        format!("p90 {}", seconds(self.p90_ms)),
                        chrome::BODY,
                        ink.cool,
                    )),
            )
            .child(
                div()
                    .relative()
                    .h(px(210.0))
                    .w_full()
                    .child(slot(
                        format!("{}-ring", self.title),
                        format!("{} budget used", self.leg),
                        says,
                        210.0,
                        look,
                        ring,
                    ))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(2.0))
                            .child(hero(
                                format!("{:.0}%", share * 100.0),
                                "",
                                40.0,
                                ink.white,
                                Light::PHOSPHOR.rolling(
                                    phase,
                                    "sweep",
                                    &format!("{}-hero", self.title),
                                ),
                                look,
                                ink,
                            ))
                            .child(mono(
                                format!("of {} at p50", seconds(self.budget_ms)),
                                chrome::SMALL,
                                ink.muted,
                            )),
                    ),
            )
            .child(legend)
            .into_any_element()
    }
}

/// One leg's samples (ms) and its budget (ms).
#[derive(Clone, Debug, PartialEq)]
pub struct LegSamples {
    pub name: SharedString,
    pub samples_ms: Vec<f32>,
    pub budget_ms: f32,
    /// Legs fix: over budget by the host's own rule (the gateway's `over`: p50 or p90); `None`: its latest sample over
    /// its budget.
    pub over: Option<bool>,
}

impl LegSamples {
    /// The latest reading (ms), `NaN` for none.
    pub fn latest(&self) -> f32 {
        self.samples_ms.last().copied().unwrap_or(f32::NAN)
    }

    /// Whether the leg is over its budget: the host's rule when given, else its latest reading past the budget.
    pub fn is_over(&self) -> bool {
        self.over
            .unwrap_or_else(|| self.latest().is_finite() && self.latest() > self.budget_ms)
    }

    /// Each sample as a share of the budget.
    pub fn shares(&self) -> Vec<f32> {
        if self.budget_ms <= 0.0 {
            return Vec::new();
        }
        self.samples_ms
            .iter()
            .map(|ms| ms / self.budget_ms)
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Legs {
    pub title: SharedString,
    pub subtitle: SharedString,
    pub headline: SharedString,
    pub delta: SharedString,
    pub legs: Vec<LegSamples>,
    /// The legs over budget by the host's own rule, in words ("1 of 7 legs over budget · p50 or p90"); drawn in
    /// place of the samples' shares when given, so the card says what the page's other counts say.
    pub over_line: Option<SharedString>,
}

impl Legs {
    /// The share of every sample within its budget (0..1).
    pub fn within(&self) -> f32 {
        let all: Vec<f32> = self.legs.iter().flat_map(LegSamples::shares).collect();
        if all.is_empty() {
            return 0.0;
        }
        all.iter().filter(|s| **s <= 1.0).count() as f32 / all.len() as f32
    }
}

/// The swarm's axis: 0 to twice the budget.
pub const AXIS: (f32, f32) = (0.0, 2.0);

impl DashBody for Legs {
    fn draw_compact(
        &self,
        old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> Option<AnyElement> {
        let _ = old;
        Some(super::compact::legs(self, phase, look, ink))
    }

    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        420.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        if old.is_some_and(|o| o.legs == self.legs) {
            return Vec::new();
        }
        vec![Cue::new("settle", ease::SWEEP, ease::LINEAR)]
    }

    fn draw(
        &self,
        _old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> AnyElement {
        let grey: Rgba = with_alpha(ink.muted, 0.85);
        let rows: Vec<SwarmRow> = self
            .legs
            .iter()
            .map(|l| SwarmRow {
                samples: l.shares(),
                within: ink.cool,
                over: grey,
            })
            .collect();
        let row_h = 34.0;
        let h = row_h * rows.len().max(1) as f32;
        let swarm = Swarm::new(rows, AXIS, ink.white)
            .objective(1.0, grey)
            .settle(phase.get("settle"));
        // A name longer than its column ends in an ellipsis (the Admin's legs are sentences: "first text to the first
        // audio chunk" ran into the dots), with a gap before the swarm.
        let mut names = div()
            .flex()
            .flex_col()
            .w(px(NAMES))
            .flex_none()
            .pr(px(10.0));
        for l in &self.legs {
            names = names.child(
                div().h(px(row_h)).w_full().flex().items_center().child(
                    mono(l.name.clone(), chrome::BODY, ink.text)
                        .w_full()
                        .min_w_0()
                        .truncate(),
                ),
            );
        }
        let within = self.within();
        let mut axis = div().flex().justify_between().pl(px(NAMES));
        for word in ["0", "½", "budget", "1½", "2×"] {
            axis = axis.child(mono(word, chrome::SMALL, ink.muted));
        }
        let legend_row = |color: Rgba, word: String, pct: f32| {
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().size(px(8.0)).rounded(px(2.0)).bg(color))
                .child(mono(word, chrome::BODY, ink.text).flex_1())
                .child(mono(format!("{:.0}%", pct * 100.0), chrome::BODY, ink.text))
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
                    .flex()
                    .items_end()
                    .gap(px(10.0))
                    .child(hero(
                        self.headline.clone(),
                        "",
                        26.0,
                        ink.white,
                        Light::NONE,
                        look,
                        ink,
                    ))
                    .child(mono(self.delta.clone(), chrome::BODY, ink.cool)),
            )
            .child(div().flex().child(names).child(div().flex_1().child(slot(
                format!("{}-swarm", self.title),
                format!("{} per leg", self.title),
                format!("{:.0}% of samples within budget", within * 100.0),
                h,
                look,
                swarm,
            ))))
            .child(axis)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(ink.rule)
                    .children(
                        self.over_line
                            .clone()
                            .map(|line| mono(line, chrome::BODY, ink.text)),
                    )
                    .child(legend_row(
                        ink.cool,
                        "p50 readings within budget".into(),
                        within,
                    ))
                    .child(legend_row(
                        grey,
                        "p50 readings over budget".into(),
                        1.0 - within,
                    )),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::fixtures;

    #[test]
    fn seconds_read_as_people_say_them() {
        assert_eq!(seconds(840.0), "840 ms");
        assert_eq!(seconds(1420.0), "1.42 s");
        assert_eq!(seconds(f32::NAN), "–");
    }

    #[test]
    fn the_ring_sweeps_only_when_the_share_moves() {
        let b = fixtures::budget(0);
        assert_eq!(b.cues(None).len(), 1);
        assert!(b.cues(Some(&b)).is_empty());
        let legs = fixtures::legs(0);
        let w = legs.within();
        assert!(w > 0.5 && w < 1.0, "{w}");
    }
}

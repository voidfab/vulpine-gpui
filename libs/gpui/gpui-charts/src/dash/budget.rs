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

/// The words the budget ring and the legs card say for their figures. The defaults are percentile shorthand ("p50",
/// "p90", "p99"); a host whose readers say it in words passes its own ("usually", "when slow").
#[derive(Clone, Debug, PartialEq)]
pub struct FigureWords {
    /// The middle reading: the legend row's label, the hero's unit and the read-aloud line ("p50").
    pub usual: SharedString,
    /// The slow reading: its legend row and the line beside the hero ("p90").
    pub slow: SharedString,
    /// The rarest reading's legend row ("p99").
    pub rare: SharedString,
    /// After the budget under the ring's middle share: "of 1.30 s at p50" ("at p50").
    pub budget_at: SharedString,
    /// The legs card's readings in its legend: "p50 readings within budget" ("p50 readings").
    pub readings: SharedString,
}

impl Default for FigureWords {
    fn default() -> Self {
        FigureWords {
            usual: "p50".into(),
            slow: "p90".into(),
            rare: "p99".into(),
            budget_at: "at p50".into(),
            readings: "p50 readings".into(),
        }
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
    /// What the card calls its figures ([`FigureWords::default`]: "p50", "p90", "p99").
    pub words: FigureWords,
}

/// Which ink a legend row's swatch takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Figure {
    Usual,
    Slow,
    Rare,
}

impl Budget {
    fn share(&self, ms: f32) -> f32 {
        if self.budget_ms > 0.0 && ms.is_finite() {
            ms / self.budget_ms
        } else {
            0.0
        }
    }

    /// The legend's rows: each figure's label, its reading (ms) and its ink.
    fn figures(&self) -> Vec<(SharedString, f32, Figure)> {
        let mut figures = vec![
            (self.words.usual.clone(), self.p50_ms, Figure::Usual),
            (self.words.slow.clone(), self.p90_ms, Figure::Slow),
        ];
        if let Some(p99) = self.p99_ms {
            figures.push((self.words.rare.clone(), p99, Figure::Rare));
        }
        figures
    }

    /// The ring's read-aloud line: "commit to first text p50 1.12 s of a 1.30 s budget, 86%".
    pub fn says(&self) -> String {
        format!(
            "{} {} {} of a {} budget, {:.0}%",
            self.leg,
            self.words.usual,
            seconds(self.p50_ms),
            seconds(self.budget_ms),
            self.share(self.p50_ms) * 100.0
        )
    }

    /// The compact body's read-aloud line (no share: the ring's middle says it).
    pub fn compact_says(&self) -> String {
        format!(
            "{} {} {} of a {} budget",
            self.leg,
            self.words.usual,
            seconds(self.p50_ms),
            seconds(self.budget_ms)
        )
    }

    /// The slow figure beside the hero: "p90 1.58 s".
    pub fn slow_line(&self) -> String {
        format!("{} {}", self.words.slow, seconds(self.p90_ms))
    }

    /// The compact body's line under its hero: "p90 1.58 s · budget 1.30 s".
    pub fn compact_slow_line(&self) -> String {
        format!(
            "{} {} · budget {}",
            self.words.slow,
            seconds(self.p90_ms),
            seconds(self.budget_ms)
        )
    }

    /// Under the ring's middle share: "of 1.30 s at p50".
    pub fn budget_line(&self) -> String {
        format!("of {} {}", seconds(self.budget_ms), self.words.budget_at)
    }

    /// Every word either body draws for its figures and both read-aloud lines, so a host's copy lint can read them.
    pub fn words(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .figures()
            .iter()
            .map(|(word, ms, _)| format!("{word} · {}", seconds(*ms)))
            .collect();
        out.extend([
            self.words.usual.to_string(),
            self.slow_line(),
            self.budget_line(),
            self.compact_slow_line(),
            self.says(),
            self.compact_says(),
        ]);
        out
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
        let figures = self.figures();
        let mut legend = div().flex().flex_col().gap(px(8.0));
        for (word, ms, figure) in &figures {
            let color = match figure {
                Figure::Usual => ink.cool,
                Figure::Slow => ink.text,
                Figure::Rare => with_alpha(ink.muted, 0.9),
            };
            let pct = self.share(*ms) * 100.0;
            let over = pct > 100.0;
            legend = legend.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().size(px(8.0)).rounded(px(2.0)).bg(color))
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
        let says = self.says();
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
                        self.words.usual.clone(),
                        26.0,
                        ink.white,
                        Light::NONE,
                        look,
                        ink,
                    ))
                    .child(mono(self.slow_line(), chrome::BODY, ink.cool)),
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
                            .child(mono(self.budget_line(), chrome::SMALL, ink.muted)),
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
    /// What the legend calls the readings ([`FigureWords::readings`]: "p50 readings").
    pub words: FigureWords,
}

impl Legs {
    /// The legend's two rows: "p50 readings within budget", "p50 readings over budget".
    pub fn legend_words(&self) -> [String; 2] {
        [
            format!("{} within budget", self.words.readings),
            format!("{} over budget", self.words.readings),
        ]
    }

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
        let [within_words, over_words] = self.legend_words();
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
                    .child(legend_row(ink.cool, within_words, within))
                    .child(legend_row(grey, over_words, 1.0 - within)),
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

    /// The cards say their host's words for their figures. With "usually" and "when slow" passed, neither body's
    /// figures nor the ring's read-aloud line say "p50" or "p90", and the legs' legend says the host's readings; with
    /// nothing passed both say the percentile shorthand as before (the words used to be fixed in the drawing).
    #[test]
    fn the_cards_say_the_hosts_words_for_their_figures() {
        let plain = fixtures::budget(0);
        assert_eq!(
            plain.says(),
            "commit to first text p50 1.12 s of a 1.30 s budget, 86%"
        );
        assert!(plain.words().iter().any(|w| w == "p90 1.58 s"));
        let host = FigureWords {
            usual: "usually".into(),
            slow: "when slow".into(),
            budget_at: "usually".into(),
            readings: "usual times".into(),
            ..FigureWords::default()
        };
        let worded = Budget {
            words: host.clone(),
            p99_ms: None,
            ..fixtures::budget(0)
        };
        let said = worded.words();
        for word in &said {
            assert!(
                !word.contains("p50") && !word.contains("p90"),
                "{word:?} in {said:#?}"
            );
        }
        for want in [
            "usually · 1.12 s",
            "when slow · 1.58 s",
            "usually",
            "when slow 1.58 s",
            "of 1.30 s usually",
            "when slow 1.58 s · budget 1.30 s",
        ] {
            assert!(said.iter().any(|w| w == want), "{want:?} in {said:#?}");
        }
        assert_eq!(
            worded.says(),
            "commit to first text usually 1.12 s of a 1.30 s budget, 86%"
        );
        assert_eq!(
            worded.compact_says(),
            "commit to first text usually 1.12 s of a 1.30 s budget"
        );
        assert_eq!(
            fixtures::legs(0).legend_words(),
            ["p50 readings within budget", "p50 readings over budget"]
        );
        let legs = Legs {
            words: host,
            ..fixtures::legs(0)
        };
        assert_eq!(
            legs.legend_words(),
            ["usual times within budget", "usual times over budget"]
        );
    }
}

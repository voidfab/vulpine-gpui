//! After reference #78 (a dependency radar: each hop on a polar plot, a latency ring, the hop past it called out).
//!
//! [`Peers`]: the caller's own point at the centre and each peer on its spoke ([`crate::chart::orbit`]), as far out
//! as its answer took on a log axis, a dashed ring at the slow limit, the dot sized by load; a row per peer under the
//! orbit (a dot in its state's color, the name, the time). Light: the peers past the ring (the warn glow) and the
//! figure, the slowest answer. Motion: the dots fly out along their spokes one after another (`fly`, 400 ms,
//! out-expo) while the figure rolls (`count`, 360 ms, out-expo).

use gpui::{div, px, AnyElement, IntoElement, ParentElement, SharedString, Styled};

use super::budget::seconds;
use super::chrome::{self, hero, mono, roll, slot, Light};
use super::{ease, CardColors, Cue, DashBody, Phase};
use crate::chart::orbit::{Orbit, Orbiter as Point};
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_looks::paint::PaintMode;

/// The rows under the orbit; the rest are dots only (a "+N more" line says so).
pub const ROWS: usize = 8;

/// One peer: its name, its answer time (`None`: it did not answer) and its load (0..1).
#[derive(Clone, Debug, PartialEq)]
pub struct Peer {
    pub name: SharedString,
    pub ms: Option<f32>,
    pub load: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Peers {
    pub title: SharedString,
    pub subtitle: SharedString,
    pub peers: Vec<Peer>,
    /// Past this an answer is slow (ms).
    pub limit_ms: f32,
}

impl Peers {
    /// The slowest answer (ms) among those that answered; `NaN` for none.
    pub fn slowest(&self) -> f32 {
        self.peers
            .iter()
            .filter_map(|p| p.ms)
            .filter(|ms| ms.is_finite())
            .fold(f32::NAN, f32::max)
    }

    fn orbit(&self, ink: &CardColors) -> Orbit {
        let points = self
            .peers
            .iter()
            .map(|p| Point {
                ms: p.ms,
                load: p.load,
            })
            .collect();
        Orbit::new(
            points,
            self.limit_ms,
            ink.cool,
            ink.warn,
            ink.alert,
            ink.muted,
        )
    }
}

impl DashBody for Peers {
    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        380.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        if old.is_some_and(|o| o.peers == self.peers && o.limit_ms == self.limit_ms) {
            return Vec::new();
        }
        vec![
            Cue::new("fly", ease::SWEEP, ease::OUT_EXPO),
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
        let mut orbit = self.orbit(ink).fly(phase.get("fly"));
        orbit.centre = ink.lit;
        let slowest = self.slowest();
        let from = old.map_or(slowest, Peers::slowest);
        let shown = if slowest.is_finite() {
            roll(
                if from.is_finite() { from } else { slowest },
                slowest,
                phase.get("count"),
            )
        } else {
            f32::NAN
        };
        let down = self.peers.iter().filter(|p| p.ms.is_none()).count();
        let slow = (0..self.peers.len())
            .filter(|i| self.peers[*i].ms.is_some() && orbit.slow(*i))
            .count();
        let says = format!(
            "{} peers, {slow} slower than {}, {down} not answering",
            self.peers.len(),
            seconds(self.limit_ms)
        );
        let mut rows = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .pt(px(10.0))
            .border_t_1()
            .border_color(ink.rule);
        for (i, p) in self.peers.iter().enumerate().take(ROWS) {
            let (color, word) = match p.ms {
                None => (ink.alert, "no answer".to_string()),
                Some(ms) if orbit.slow(i) => (ink.warn, seconds(ms)),
                Some(ms) => (ink.cool, seconds(ms)),
            };
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(div().size(px(7.0)).rounded(px(4.0)).bg(color))
                    .child(
                        mono(p.name.clone(), chrome::BODY, ink.text)
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(mono(
                        format!("load {:.0}%", (p.load.clamp(0.0, 9.99)) * 100.0),
                        chrome::SMALL,
                        ink.muted,
                    ))
                    .child(div().w(px(84.0)).flex().justify_end().child(mono(
                        word,
                        chrome::BODY,
                        color,
                    ))),
            );
        }
        if self.peers.len() > ROWS {
            rows = rows.child(mono(
                format!("+{} more on the orbit", self.peers.len() - ROWS),
                chrome::SMALL,
                ink.muted,
            ));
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
                        "slowest",
                        26.0,
                        ink.white,
                        Light::PHOSPHOR.rolling(phase, "count", &format!("{}-hero", self.title)),
                        look,
                        ink,
                    ))
                    .child(mono(
                        format!("ring {}", seconds(self.limit_ms)),
                        chrome::BODY,
                        with_alpha(ink.muted, 0.9),
                    )),
            )
            .child(slot(
                format!("{}-orbit", self.title),
                format!("{} answer times", self.title),
                says,
                200.0,
                look,
                orbit,
            ))
            .child(rows)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slowest_answer_skips_the_silent_ones() {
        let p = Peers {
            title: "Reach".into(),
            subtitle: "".into(),
            peers: vec![
                Peer {
                    name: "a".into(),
                    ms: Some(820.0),
                    load: 0.2,
                },
                Peer {
                    name: "b".into(),
                    ms: None,
                    load: 0.0,
                },
                Peer {
                    name: "c".into(),
                    ms: Some(1400.0),
                    load: 0.9,
                },
            ],
            limit_ms: 1000.0,
        };
        assert_eq!(p.slowest(), 1400.0);
        assert!(p.cues(Some(&p)).is_empty());
        let none = Peers {
            peers: Vec::new(),
            ..p
        };
        assert!(none.slowest().is_nan());
    }
}

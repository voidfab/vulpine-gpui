//! After reference #12 (a fleet health score on an arc, capacity rows, agent rows).
//!
//! [`Fleet`]: a composite score (0..100) on an arc ramped red to green, its word under it, capacity rows as segmented
//! LED rows (warning color past a share) and a row per host (a state dot, a name, a detail, a state word). Light: the
//! arc's painted run (a soft halo in its own ramp), the score figure, the lit cells. Motion: the needle sweeps from
//! the low end to the score while the figure counts up (`sweep`, 400 ms, out-expo); the capacity rows fill cell by
//! cell after it (`fill0..`, 320 ms, steps, 50 ms apart).

use gpui::{div, px, AnyElement, IntoElement, ParentElement, Rgba, SharedString, Styled};

use super::chrome::{self, hero, mono, roll, slot, Light};
use super::{ease, CardColors, Cue, DashBody, Phase};
use crate::chart::arc::ArcGauge;
use crate::chart::fx::Lit;
use crate::chart::pips::Pips;
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_looks::paint::PaintMode;

/// A host's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ok,
    Slow,
    Down,
}

impl State {
    pub fn word(self) -> &'static str {
        match self {
            State::Ok => "ok",
            State::Slow => "slow",
            State::Down => "down",
        }
    }
}

/// A capacity row: its label, its value in words and its share (0..1).
#[derive(Clone, Debug, PartialEq)]
pub struct Capacity {
    pub label: SharedString,
    pub value: SharedString,
    pub share: f32,
    /// Cells past this share take the warning color.
    pub warn_from: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Host {
    pub name: SharedString,
    pub detail: SharedString,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fleet {
    pub title: SharedString,
    pub count: SharedString,
    pub windows: Vec<SharedString>,
    pub window: usize,
    pub score: f32,
    pub caption: SharedString,
    pub capacity: Vec<Capacity>,
    pub hosts: Vec<Host>,
    pub updated: SharedString,
}

/// The score's word.
pub fn verdict(score: f32) -> &'static str {
    match score {
        s if s >= 85.0 => "Healthy",
        s if s >= 60.0 => "Strained",
        _ => "Failing",
    }
}

/// The host rows drawn; the rest are counted in a "+N more" line (a fleet of hundreds stays one card tall).
pub const HOST_ROWS: usize = 8;

const FILLS: [&str; 6] = ["fill0", "fill1", "fill2", "fill3", "fill4", "fill5"];

/// The arc's ramp: red, amber, green (the phosphor ink's; a card draws its own ink's `ramp`).
pub const RAMP: [Rgba; 3] = CardColors::PHOSPHOR.ramp;

impl DashBody for Fleet {
    fn draw_compact(
        &self,
        old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> Option<AnyElement> {
        Some(super::compact::fleet(self, old, phase, look, ink))
    }

    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        400.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        let mut cues = Vec::new();
        if old.is_none_or(|o| o.score != self.score) {
            cues.push(Cue::new("sweep", ease::SWEEP, ease::OUT_EXPO));
        }
        if old.is_none_or(|o| o.capacity != self.capacity) {
            for (i, key) in FILLS.iter().enumerate().take(self.capacity.len()) {
                cues.push(
                    Cue::new(key, ease::FILL, ease::cells(32))
                        .after(0.12 + i as f64 * ease::ROW_STAGGER),
                );
            }
        }
        cues
    }

    fn draw(
        &self,
        old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> AnyElement {
        let sweep = phase.get("sweep");
        let from = old.map_or(0.0, |o| o.score);
        let shown = roll(from, self.score, sweep);
        // The arc (chart::arc), the needle's sweep as its value. A painted halo raises raster plus
        // readback from 12.5 to 16.2 ms at p50, so this gives it one in its own ramp, painted or on
        // the GPU (`ink.light.arc`), after cutting the arc's own cost (its strokes now one path batch).
        let arc = ArcGauge::new(shown / 100.0, ink.ramp.to_vec(), ink.dim)
            .knob(ink.white)
            .width(16.0)
            .glow(1.0, ink.light.arc);
        let windows: Vec<&str> = self.windows.iter().map(|w| w.as_ref()).collect();
        let mut rows = div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .pt(px(12.0))
            .border_t_1()
            .border_color(ink.rule);
        for (i, c) in self.capacity.iter().enumerate() {
            // The pips (chart::pips), lit pip by pip as `fill` steps, wearing the lit-cell glow.
            let fill = FILLS.get(i).map_or(1.0, |k| phase.get(k));
            let mut pips = Pips::new(c.share * fill, 32, with_alpha(ink.text, 0.85), ink.dim);
            if let Some(from) = c.warn_from {
                pips = pips.warn(from, ink.amber);
            }
            let seg = Lit::new(pips, 2.0, 0.18).fx(ink.light.cells);
            rows = rows.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(mono(c.label.to_uppercase(), chrome::SMALL, ink.muted))
                            .child(mono(c.value.clone(), chrome::BODY, ink.text)),
                    )
                    .child(slot(
                        format!("{}-cap-{i}", self.title),
                        c.label.clone(),
                        c.value.to_string(),
                        9.0,
                        look,
                        seg,
                    )),
            );
        }
        let mut hosts = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .pt(px(12.0))
            .border_t_1()
            .border_color(ink.rule);
        for h in self.hosts.iter().take(HOST_ROWS) {
            let color = match h.state {
                State::Ok => ink.cool,
                State::Slow => ink.amber,
                State::Down => ink.alert,
            };
            hosts = hosts.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py(px(7.0))
                    .bg(with_alpha(ink.dim, 0.7))
                    .child(div().size(px(7.0)).rounded(px(4.0)).bg(color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(mono(h.name.clone(), chrome::BODY, ink.text).truncate())
                            .child(mono(h.detail.clone(), chrome::SMALL, ink.muted).truncate()),
                    )
                    .child(mono(
                        h.state.word(),
                        chrome::BODY,
                        if h.state == State::Ok {
                            ink.text
                        } else {
                            color
                        },
                    )),
            );
        }
        if self.hosts.len() > HOST_ROWS {
            hosts = hosts.child(mono(
                format!("+{} more hosts", self.hosts.len() - HOST_ROWS),
                chrome::SMALL,
                ink.muted,
            ));
        }
        let says = format!("{:.0} of 100, {}", self.score, verdict(self.score));
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(chrome::header(
                &self.title,
                mono(self.count.clone(), chrome::SMALL, ink.muted),
                ink,
            ))
            .child(chrome::chips(&windows, self.window, ink))
            .child(
                div()
                    .relative()
                    .h(px(150.0))
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(div().w(px(250.0)).child(slot(
                        format!("{}-arc", self.title),
                        format!("{} score", self.title),
                        says,
                        150.0,
                        look,
                        arc,
                    )))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(px(52.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(hero(
                                format!("{shown:.0}"),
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
                            .child(mono(verdict(self.score), chrome::BODY, ink.text))
                            .child(mono(self.caption.clone(), chrome::SMALL, ink.muted)),
                    ),
            )
            .child(rows)
            .child(hosts)
            .child(mono(self.updated.to_uppercase(), chrome::SMALL, ink.muted))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::fixtures;

    #[test]
    fn the_score_has_a_word_and_capacity_fills_after_the_sweep() {
        assert_eq!(verdict(93.0), "Healthy");
        assert_eq!(verdict(70.0), "Strained");
        assert_eq!(verdict(10.0), "Failing");
        let f = fixtures::fleet(0);
        let cues = f.cues(None);
        assert_eq!(cues[0].key, "sweep");
        assert!(cues[1..].iter().all(|c| c.delay >= 0.12));
        assert!(f.cues(Some(&f)).is_empty());
    }
}

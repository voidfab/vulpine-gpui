//! After reference #59 (a tracks timeline: lanes of segments under a time ruler and a playhead).
//!
//! [`Run`]: one run's stages as lanes (a name and a detail per lane, its spans in ms), a ruler of time labels, the
//! playhead at a moment, and chips at the top right. Light: the span under the playhead glows; everything else is
//! matte. Motion: the playhead scrubs from the start to its moment and the spans draw in behind it (`scrub`, 400 ms,
//! settle), so the run plays out once, left to right.

use gpui::{div, px, AnyElement, IntoElement, ParentElement, SharedString, Styled};

use super::chrome::{self, mono, slot};
use super::{ease, CardColors, Cue, DashBody, Phase};
use crate::chart::tracks::{Lane, Swimlanes};
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_looks::paint::PaintMode;

/// A lane: its name, its detail (quiet), its spans (ms) and whether it is muted; its color is the card's `palette`
/// pick by index.
#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    pub name: SharedString,
    pub detail: SharedString,
    pub spans_ms: Vec<(f32, f32)>,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub title: SharedString,
    pub subtitle: SharedString,
    pub chips: Vec<SharedString>,
    pub stages: Vec<Stage>,
    pub length_ms: f32,
    pub playhead_ms: f32,
}

/// Time on the ruler: "0.0 s", "1.5 s".
fn tick(ms: f32) -> String {
    format!("{:.1} s", ms / 1000.0)
}

impl DashBody for Run {
    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        640.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        if old.is_some_and(|o| o.stages == self.stages && o.playhead_ms == self.playhead_ms) {
            return Vec::new();
        }
        vec![Cue::new("scrub", ease::SWEEP, ease::SETTLE)]
    }

    fn draw(
        &self,
        _old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> AnyElement {
        let colors = [ink.cool, ink.violet, ink.pink, ink.lit, ink.amber, ink.warn];
        let k = phase.get("scrub");
        let head = self.playhead_ms * k;
        // Before the scrub ends the spans show up to the playhead; at rest, the whole run.
        let reveal = if k >= 1.0 { self.length_ms } else { head };
        let lanes: Vec<Lane> = self
            .stages
            .iter()
            .enumerate()
            .map(|(i, s)| Lane {
                spans: s.spans_ms.clone(),
                color: colors[i % colors.len()],
                muted: s.muted,
            })
            .collect();
        let row_h = 40.0;
        let h = row_h * lanes.len().max(1) as f32;
        let tracks = Swimlanes::new(
            lanes,
            (0.0, self.length_ms),
            with_alpha(ink.dim, 1.0),
            with_alpha(ink.muted, 0.8),
        )
        .playhead(head, ink.white)
        .reveal(reveal);
        let mut names = div().flex().flex_col().w(px(150.0)).flex_none();
        for s in &self.stages {
            names = names.child(
                div()
                    .h(px(row_h))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .child(mono(
                        s.name.clone(),
                        chrome::BODY,
                        if s.muted { ink.muted } else { ink.text },
                    ))
                    .child(mono(
                        s.detail.clone(),
                        chrome::SMALL,
                        with_alpha(ink.muted, 0.8),
                    )),
            );
        }
        let mut ruler = div().flex().justify_between().pl(px(150.0));
        for i in 0..=3 {
            ruler = ruler.child(mono(
                tick(self.length_ms * i as f32 / 3.0),
                chrome::SMALL,
                ink.muted,
            ));
        }
        let mut chips = div().flex().gap(px(6.0));
        for c in &self.chips {
            chips = chips.child(
                div()
                    .px(px(8.0))
                    .py(px(3.0))
                    .border_1()
                    .border_color(ink.rule)
                    .child(mono(c.clone(), chrome::SMALL, ink.muted)),
            );
        }
        let says = format!(
            "{} stages over {}, playhead at {}",
            self.stages.len(),
            tick(self.length_ms),
            tick(self.playhead_ms)
        );
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(chrome::header(&self.title, chips, ink))
            .child(mono(self.subtitle.clone(), chrome::SMALL, ink.muted))
            .child(ruler)
            .child(div().flex().child(names).child(div().flex_1().child(slot(
                format!("{}-tracks", self.title),
                format!("{} timeline", self.title),
                says,
                h,
                look,
                tracks,
            ))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::fixtures;

    #[test]
    fn the_scrub_plays_once_per_new_run() {
        let r = fixtures::run(0);
        assert_eq!(r.cues(None).len(), 1);
        assert!(r.cues(Some(&r)).is_empty());
        assert_eq!(tick(1500.0), "1.5 s");
    }
}

//! After reference #14 (a week x hours traffic grid of lit cells with a peak readout).
//!
//! [`TrafficWeek`]: a total for the week (rolled) and its change, a 7 x 24 dot grid quantized to five levels with the peak
//! ringed, weekday and hour labels, a less-to-more key and a stat row. Light: only the top level's cells glow (the
//! busiest hours carry light). Motion: the week washes in from the top left (`wash`, 400 ms, settle), the total rolls
//! (`count`, 360 ms, out-expo), and the peak's ring lands last.

use gpui::{div, px, AnyElement, IntoElement, ParentElement, SharedString, Styled};

use super::chrome::{self, hero, mono, roll, slot, stats, Light, Stat};
use super::{ease, CardColors, Cue, DashBody, Phase};
use crate::chart::dots::DotGrid;
use crate::chart::fx::mix;
use vulpine_gpui_looks::paint::PaintMode;

#[derive(Clone, Debug, PartialEq)]
pub struct TrafficWeek {
    pub title: SharedString,
    pub span: SharedString,
    pub zone: SharedString,
    pub total_label: SharedString,
    pub total: f32,
    pub change: SharedString,
    pub dates: SharedString,
    /// Seven rows of 24 counts, Monday first.
    pub counts: Vec<f32>,
    pub days: [&'static str; 7],
    pub stats: Vec<Stat>,
}

impl TrafficWeek {
    /// The busiest (day, hour).
    pub fn peak(&self) -> Option<(usize, usize)> {
        self.grid().hottest()
    }

    fn grid(&self) -> DotGrid {
        let top = self.counts.iter().copied().fold(0.0_f32, f32::max).max(1.0);
        DotGrid::new(
            7,
            24,
            self.counts.iter().map(|c| c / top).collect(),
            super::hex(0x000000),
            super::hex(0xffffff),
        )
    }
}

impl DashBody for TrafficWeek {
    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        560.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        if old.is_some_and(|o| o.counts == self.counts && o.total == self.total) {
            return Vec::new();
        }
        vec![
            Cue::new("wash", ease::SWEEP, ease::SETTLE),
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
        let mut grid = self.grid();
        grid.empty = ink.dim;
        grid.hot = ink.lit;
        let peak = grid.hottest();
        if let Some((r, c)) = peak {
            grid = grid.peak(r, c, ink.white);
        }
        let grid = grid.reveal(phase.get("wash"));
        let total = roll(old.map_or(0.0, |o| o.total), self.total, phase.get("count"));
        let peak_words = peak.map_or(String::from("no turns"), |(r, c)| {
            format!("peak · {} {c:02}:00", self.days[r].to_lowercase())
        });
        let row_h = 20.0;
        let mut days = div().flex().flex_col().w(px(40.0)).flex_none();
        for d in self.days {
            days = days.child(div().h(px(row_h)).flex().items_center().child(mono(
                d,
                chrome::SMALL,
                ink.muted,
            )));
        }
        let mut hours = div().flex().justify_between().pl(px(40.0));
        for h in ["00", "06", "12", "18", "23"] {
            hours = hours.child(mono(h, chrome::SMALL, ink.muted));
        }
        let mut key =
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(mono("LESS", chrome::SMALL, ink.muted));
        for i in 0..5 {
            key = key.child(div().size(px(10.0)).rounded(px(2.0)).bg(mix(
                ink.dim,
                ink.lit,
                i as f32 / 4.0,
            )));
        }
        let key = key.child(mono("MORE", chrome::SMALL, ink.muted));
        let mut chips = div().flex().gap(px(6.0));
        chips = chips.child(
            div()
                .px(px(8.0))
                .py(px(3.0))
                .border_1()
                .border_color(ink.rule)
                .child(mono(self.zone.clone(), chrome::SMALL, ink.muted)),
        );
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(chrome::header(&self.title, chips, ink))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(mono(
                        self.total_label.to_uppercase(),
                        chrome::SMALL,
                        ink.muted,
                    ))
                    .child(mono(self.dates.clone(), chrome::SMALL, ink.muted)),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(10.0))
                    .child(hero(
                        format!("{total:.0}"),
                        "",
                        36.0,
                        ink.white,
                        Light::PHOSPHOR.rolling(phase, "count", &format!("{}-hero", self.title)),
                        look,
                        ink,
                    ))
                    .child(mono(self.change.clone(), chrome::BODY, ink.lit)),
            )
            .child(div().flex().child(days).child(div().flex_1().child(slot(
                format!("{}-grid", self.title),
                format!("{} by day and hour", self.title),
                format!("{total:.0} this week, {peak_words}", total = self.total),
                row_h * 7.0,
                look,
                grid,
            ))))
            .child(hours)
            .child(div().flex().justify_between().child(key).child(mono(
                peak_words,
                chrome::SMALL,
                ink.text,
            )))
            .child(stats(&self.stats, ink))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::fixtures;

    #[test]
    fn the_peak_is_the_busiest_hour_and_a_new_week_washes_in() {
        let w = fixtures::week(0);
        let (r, c) = w.peak().expect("a peak");
        let top = w.counts.iter().copied().fold(0.0_f32, f32::max);
        assert_eq!(w.counts[r * 24 + c], top);
        assert_eq!(w.cues(None).len(), 2);
        assert!(w.cues(Some(&w)).is_empty());
    }
}

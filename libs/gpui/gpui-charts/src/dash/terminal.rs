//! After reference #134 (a phosphor terminal metrics and routes pair): the hero of the set.
//!
//! [`Console`]: a window picker, a hero figure over spike bars (a run called out with a callout box and a marker), a
//! stepped area against a dashed limit, and a stat row. Light: the hero figure (halo and raster) and the spike's bars
//! (glow, then a phosphor afterglow of their overshoot); the area is dithered inside its fill only.
//! Motion: the figure rolls from its old value (`count`, 360 ms, out-expo); the spike pops past its height and settles
//! (`pop`, 260 ms, a 10 % back-out, 80 ms in) while its afterglow fades (`afterglow`, 400 ms); the callout lands with
//! the same overshoot (`callout`); the area draws in from the left (`reveal`, 400 ms, settle).
//!
//! [`RouteTable`]: rows of a name, a rate and a time over a segmented LED row per route, the slow one in the warning
//! color, then bracketed toggles and a note. Light: the lit cells only. Motion: each row's cells come on one at a
//! time (`fill`, 320 ms, steps, rows 50 ms apart).

use gpui::{div, px, AnyElement, IntoElement, ParentElement, Rgba, SharedString, Styled};

use super::chrome::{self, hero, mono, roll, slot, stats, Light, Stat};
use super::{ease, CardColors, Cue, DashBody, Phase};
use crate::chart::fx::Lit;
use crate::chart::pips::Pips;
use crate::chart::spike::SpikeBars;
use crate::chart::step_area::{Fill, StepArea};
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_looks::paint::PaintMode;

/// A callout over a spike: its two lines.
#[derive(Clone, Debug, PartialEq)]
pub struct Callout {
    pub title: SharedString,
    pub detail: SharedString,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Console {
    pub title: SharedString,
    /// The status beside the title, and whether it is good.
    pub status: SharedString,
    pub status_ok: bool,
    pub windows: Vec<SharedString>,
    pub window: usize,
    /// The hero's label, value (as a number, rolled), its decimals and what it is out of.
    pub label: SharedString,
    pub value: f32,
    pub decimals: usize,
    pub of: SharedString,
    pub bars: Vec<f32>,
    pub bars_top: f32,
    pub spike: Option<(usize, usize, Callout)>,
    pub threshold: Option<f32>,
    pub area_label: SharedString,
    pub area_value: f32,
    pub area_of: SharedString,
    pub area: Vec<f32>,
    pub area_range: (f32, f32),
    pub limit: Option<(f32, SharedString)>,
    pub stats: Vec<Stat>,
}

fn fixed(v: f32, decimals: usize) -> String {
    format!("{v:.decimals$}")
}

impl DashBody for Console {
    fn draw_compact(
        &self,
        old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> Option<AnyElement> {
        Some(super::compact::metrics(self, old, phase, look, ink))
    }

    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        380.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        let mut cues = Vec::new();
        if old.is_none_or(|o| o.value != self.value || o.area_value != self.area_value) {
            cues.push(Cue::new("count", ease::COUNT, ease::OUT_EXPO));
        }
        if old.is_none_or(|o| o.spike != self.spike || o.bars != self.bars) && self.spike.is_some()
        {
            cues.push(Cue::new("pop", ease::POP_IN, ease::POP).after(0.08));
            cues.push(Cue::new("callout", ease::POP_IN, ease::POP).after(0.14));
            cues.push(
                Cue::new("afterglow", ease::GLOW_OUT, ease::OUT)
                    .after(0.12)
                    .down(),
            );
        }
        if old.is_none_or(|o| o.area != self.area) {
            cues.push(Cue::new("reveal", ease::SWEEP, ease::SETTLE));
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
        let count = phase.get("count");
        let value = roll(old.map_or(0.0, |o| o.value), self.value, count);
        let area_value = roll(old.map_or(0.0, |o| o.area_value), self.area_value, count);
        let status = chrome::led(
            self.status.clone(),
            if self.status_ok { ink.lit } else { ink.warn },
        );
        let windows: Vec<&str> = self.windows.iter().map(|w| w.as_ref()).collect();

        let mut bars = SpikeBars::new(self.bars.clone(), self.bars_top, with_alpha(ink.lit, 0.82));
        if let Some((a, b, _)) = &self.spike {
            bars = bars
                .spike(*a, *b, ink.warn)
                .pop(phase.get("pop"))
                .afterglow(phase.fading("afterglow"))
                .fx(ink.light.spike);
            // While the spike pops and its afterglow runs, the GPU keeps a phosphor trail of its bars.
            if phase.running("pop") || phase.running("afterglow") {
                bars = bars.trail(super::key(&format!("{}-spike", self.title)), phase.now);
            }
        }
        if let Some(t) = self.threshold {
            bars = bars.threshold(t, with_alpha(ink.alert, 0.85));
        }
        let callout = self.spike.as_ref().map(|(_, _, c)| {
            let k = phase.get("callout");
            div()
                .absolute()
                .top(px(-4.0 + 6.0 * (1.0 - k)))
                .right(px(0.0))
                .opacity(k.clamp(0.0, 1.0))
                .px(px(8.0))
                .py(px(4.0))
                .border_1()
                .border_color(ink.warn)
                .bg(ink.card)
                .child(mono(c.title.clone(), chrome::BODY, ink.warn))
                .child(mono(c.detail.clone(), chrome::BODY, ink.text))
        });
        let spike_says = self.spike.as_ref().map_or(String::new(), |(_, _, c)| {
            format!(", {} {}", c.title, c.detail)
        });

        let mut area = StepArea::new(self.area.clone(), self.area_range, ink.cool)
            .fill(Fill::Dither(with_alpha(ink.cool, 0.9)))
            .reveal(phase.get("reveal"));
        if let Some((v, _)) = &self.limit {
            area = area.limit(*v, ink.amber);
        }

        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(chrome::header(&self.title, status, ink))
            .child(chrome::chips(&windows, self.window, ink))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(mono(self.label.to_uppercase(), chrome::SMALL, ink.muted))
                    .child(hero(
                        fixed(value, self.decimals),
                        self.of.clone(),
                        40.0,
                        ink.white,
                        Light::PHOSPHOR.rolling(phase, "count", &format!("{}-hero", self.title)),
                        look,
                        ink,
                    ))
                    .children(callout),
            )
            .child(slot(
                format!("{}-bars", self.title),
                format!("{} over time", self.label),
                format!(
                    "{} {}{spike_says}",
                    fixed(self.value, self.decimals),
                    self.of
                ),
                96.0,
                look,
                bars,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(mono(
                        self.area_label.to_uppercase(),
                        chrome::SMALL,
                        ink.muted,
                    ))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_end()
                            .child(hero(
                                fixed(area_value, 0),
                                self.area_of.clone(),
                                30.0,
                                ink.white,
                                Light::NONE,
                                look,
                                ink,
                            ))
                            .children(
                                self.limit
                                    .as_ref()
                                    .map(|(_, word)| mono(word.clone(), chrome::BODY, ink.amber)),
                            ),
                    ),
            )
            .child(slot(
                format!("{}-area", self.title),
                format!("{} over time", self.area_label),
                format!("{} {}", fixed(self.area_value, 0), self.area_of),
                72.0,
                look,
                area,
            ))
            .child(stats(&self.stats, ink))
            .into_any_element()
    }
}

/// One route: its name, its rate and time in words, its share of the busiest, and whether it is slow.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteRow {
    pub name: SharedString,
    pub rate: SharedString,
    pub time: SharedString,
    pub share: f32,
    pub slow: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RouteTable {
    pub title: SharedString,
    /// The figure the times are (p50, p95).
    pub figure: SharedString,
    pub routes: Vec<RouteRow>,
    pub toggles: Vec<(SharedString, bool)>,
    pub note: Option<SharedString>,
}

impl DashBody for RouteTable {
    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        380.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        let changed = old.is_none_or(|o| o.routes != self.routes);
        if !changed {
            return Vec::new();
        }
        const KEYS: [&str; 6] = ["fill0", "fill1", "fill2", "fill3", "fill4", "fill5"];
        KEYS.iter()
            .enumerate()
            .take(self.routes.len())
            .map(|(i, key)| {
                Cue::new(key, ease::FILL, ease::cells(24)).after(i as f64 * ease::ROW_STAGGER)
            })
            .collect()
    }

    fn draw(
        &self,
        _old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> AnyElement {
        const KEYS: [&str; 6] = ["fill0", "fill1", "fill2", "fill3", "fill4", "fill5"];
        let mut rows = div().flex().flex_col().gap(px(12.0));
        for (i, r) in self.routes.iter().enumerate() {
            let color: Rgba = if r.slow { ink.warn } else { ink.lit };
            let fill = KEYS.get(i).map_or(1.0, |k| phase.get(k));
            rows = rows.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            // A long name ends in an ellipsis; the rate keeps its words (it grows past 70 px rather
                            // than running into the time).
                            .child(
                                mono(r.name.clone(), chrome::BODY, ink.text)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            )
                            .child(
                                mono(r.rate.clone(), chrome::BODY, ink.muted)
                                    .flex_none()
                                    .min_w(px(70.0)),
                            )
                            .child(div().w(px(64.0)).flex().justify_end().child(mono(
                                r.time.clone(),
                                chrome::BODY,
                                if r.slow { ink.warn } else { ink.text },
                            ))),
                    )
                    .child(slot(
                        format!("{}-route-{i}", self.title),
                        r.name.clone(),
                        format!("{}, {} {}", r.rate, self.figure, r.time),
                        9.0,
                        look,
                        Lit::new(Pips::new(r.share * fill, 28, color, ink.dim), 2.5, 0.35)
                            .fx(ink.light.cells),
                    )),
            );
        }
        let mut toggles = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .pt(px(10.0))
            .border_t_1()
            .border_color(ink.rule);
        for (label, on) in &self.toggles {
            toggles = toggles.child(chrome::toggle(label, *on, ink));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(chrome::header(
                &self.title,
                mono(self.figure.clone(), chrome::BODY, ink.muted),
                ink,
            ))
            .child(rows)
            .child(toggles)
            .children(
                self.note
                    .as_ref()
                    .map(|n| mono(n.clone(), chrome::BODY, ink.amber)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::fixtures;

    #[test]
    fn a_new_value_rolls_and_the_same_data_plays_nothing() {
        let a = fixtures::metrics(0);
        let mut b = a.clone();
        b.value += 0.4;
        let cues = b.cues(Some(&a));
        assert!(cues.iter().any(|c| c.key == "count"));
        assert!(!cues.iter().any(|c| c.key == "reveal"));
        assert!(a.cues(Some(&a)).is_empty());
        let entrance: Vec<&str> = a.cues(None).iter().map(|c| c.key).collect();
        assert_eq!(entrance, ["count", "pop", "callout", "afterglow", "reveal"]);
    }

    #[test]
    fn route_rows_fill_one_after_another() {
        let r = fixtures::routes(0);
        let cues = r.cues(None);
        assert_eq!(cues.len(), r.routes.len());
        assert!(cues.windows(2).all(|c| c[1].delay > c[0].delay));
        assert!(r.cues(Some(&r)).is_empty());
    }
}

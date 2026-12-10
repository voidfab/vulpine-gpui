//! The compact forms of the four Overview cards. The Overview holds its tiles, these four cards and its health
//! line on one 1280 x 860 screen, so each card shows its one figure and its one chart in about 80 px of body: the
//! budget ring beside its p50, the legs' swarm with the count of legs over budget, the gateway's load beside its bars,
//! the fleet's arc beside its capacity rows. The motions are the full forms' (same keys), the light the same element's;
//! legends and host rows stay on the pages the cards open.

use gpui::{div, px, AnyElement, IntoElement, ParentElement, Role, Styled};

use super::budget::{seconds, Budget, Legs};
use super::chrome::{self, hero, mono, roll, slot, Light};
use super::fleet::Fleet;
use super::terminal::Console;
use super::{CardColors, Phase};
use crate::chart::arc::ArcGauge;
use crate::chart::fx::Lit;
use crate::chart::pips::Pips;
use crate::chart::spike::SpikeBars;
use crate::chart::ticks::TickRing;
use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_looks::paint::PaintMode;

/// A compact body's chart height (px).
pub const CHART: f32 = 76.0;

const FILLS: [&str; 6] = ["fill0", "fill1", "fill2", "fill3", "fill4", "fill5"];

fn share(b: &Budget, ms: f32) -> f32 {
    if b.budget_ms > 0.0 && ms.is_finite() {
        ms / b.budget_ms
    } else {
        0.0
    }
}

/// The card's header (its title, a hatched rule, its status) over a compact body.
fn headed(title: &str, status: impl IntoElement, ink: &CardColors, body: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(chrome::header(title, status, ink))
        .child(body)
        .into_any_element()
}

/// Bars a compact chart keeps room for: fewer readings sit at the right at this width, not stretched (one reading
/// was one bar the width of the chart).
pub const MIN_BARS: usize = 24;

/// The budget ring (its used share in the middle) beside the p50, the p90 and the budget.
pub fn budget(
    b: &Budget,
    old: Option<&Budget>,
    phase: &Phase,
    look: PaintMode,
    ink: &CardColors,
) -> AnyElement {
    let sweep = phase.get("sweep");
    let from = old.map_or(0.0, |o| share(o, o.p50_ms));
    let used = roll(from, share(b, b.p50_ms), sweep);
    let ring = TickRing::new(used, ink.cool, with_alpha(ink.muted, 0.55))
        .mark(share(b, b.p90_ms).min(1.0), ink.text)
        .ticks(48);
    let over90 = share(b, b.p90_ms) > 1.0;
    let says = format!(
        "{} p50 {} of a {} budget",
        b.leg,
        seconds(b.p50_ms),
        seconds(b.budget_ms)
    );
    let body = div()
        .flex()
        .items_center()
        .gap(px(16.0))
        .child(
            div()
                .relative()
                .size(px(CHART))
                .flex_none()
                .child(slot(
                    format!("{}-ring", b.title),
                    format!("{} budget used", b.leg),
                    says,
                    CHART,
                    look,
                    ring,
                ))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(mono(
                            format!("{:.0}%", used * 100.0),
                            chrome::BODY,
                            ink.white,
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .min_w_0()
                .child(hero(
                    seconds(b.p50_ms),
                    "p50",
                    22.0,
                    ink.white,
                    Light::PHOSPHOR.rolling(phase, "sweep", &format!("{}-hero", b.title)),
                    look,
                    ink,
                ))
                .child(
                    mono(
                        format!(
                            "p90 {} · budget {}",
                            seconds(b.p90_ms),
                            seconds(b.budget_ms)
                        ),
                        chrome::SMALL,
                        if over90 { ink.warn } else { ink.muted },
                    )
                    .truncate(),
                ),
        )
        .into_any_element();
    headed(
        &b.title,
        mono(b.leg.clone(), chrome::SMALL, ink.muted),
        ink,
        body,
    )
}

/// A compact leg row's height (px): seven legs fit the cell the other compact cards take.
pub const LEG_ROW: f32 = 13.0;

/// One row of the compact Legs card: the leg's name, its latest p50 as a share of twice its budget (the budget mark
/// at the middle), its value in words, and whether it is over budget (the host's rule).
#[derive(Clone, Debug, PartialEq)]
pub struct LegRow {
    pub name: gpui::SharedString,
    pub value: String,
    pub share: f32,
    pub over: bool,
}

/// The compact Legs card's rows, in the card's order.
pub fn leg_rows(l: &Legs) -> Vec<LegRow> {
    l.legs
        .iter()
        .map(|leg| {
            let ms = leg.latest();
            let share = if leg.budget_ms > 0.0 && ms.is_finite() {
                (ms / (2.0 * leg.budget_ms)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            LegRow {
                name: leg.name.clone(),
                value: format!("{} / {}", seconds(ms), seconds(leg.budget_ms)),
                share,
                over: leg.is_over(),
            }
        })
        .collect()
}

/// The legs as labelled rows (legs fix, the swarm in a compact cell was noise): each leg's short name, its p50 as a bar
/// against its own budget mark (the dashed tick at the middle of the track), its value at the right; a leg over budget
/// in the warning role. The swarm stays on the full card. A row is a list item named for its leg, valued "over budget"
/// or "within budget".
pub fn legs(l: &Legs, phase: &Phase, _look: PaintMode, ink: &CardColors) -> AnyElement {
    let grow = phase.get("settle");
    let mut rows = div().flex().flex_col().gap(px(1.0));
    for (i, row) in leg_rows(l).into_iter().enumerate() {
        let color = if row.over { ink.warn } else { ink.cool };
        let text = if row.over { ink.warn } else { ink.text };
        let state = if row.over {
            "over budget"
        } else {
            "within budget"
        };
        rows = rows.child(
            labeled(("compact-leg", i), Role::ListItem, row.name.clone())
                .value(format!("{}, {state}", row.value))
                .h(px(LEG_ROW))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    mono(row.name.clone(), chrome::SMALL, text)
                        .w(px(150.0))
                        .flex_none()
                        .truncate(),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h(px(5.0))
                        .bg(ink.dim)
                        .child(
                            div()
                                .absolute()
                                .left_0()
                                .top_0()
                                .h_full()
                                .w(gpui::relative(row.share * grow))
                                .bg(color),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(gpui::relative(0.5))
                                .top(px(-2.0))
                                .w(px(1.0))
                                .h(px(9.0))
                                .bg(ink.text),
                        ),
                )
                .child(
                    mono(row.value, chrome::SMALL, text)
                        .w(px(124.0))
                        .flex_none()
                        .flex()
                        .justify_end(),
                ),
        );
    }
    let status = l.over_line.clone().unwrap_or_else(|| l.subtitle.clone());
    let warn = leg_rows(l).iter().any(|r| r.over);
    headed(
        &l.title,
        mono(
            status,
            chrome::SMALL,
            if warn { ink.warn } else { ink.muted },
        ),
        ink,
        rows.into_any_element(),
    )
}

/// The gateway's load (its figure, cores and the stats in a line) beside the bars.
pub fn metrics(
    m: &Console,
    old: Option<&Console>,
    phase: &Phase,
    look: PaintMode,
    ink: &CardColors,
) -> AnyElement {
    let value = roll(old.map_or(0.0, |o| o.value), m.value, phase.get("count"));
    let pad = MIN_BARS.saturating_sub(m.bars.len());
    let mut values = vec![0.0; pad];
    values.extend(&m.bars);
    let mut bars = SpikeBars::new(values, m.bars_top, with_alpha(ink.lit, 0.82));
    if let Some((a, b, _)) = &m.spike {
        bars = bars
            .spike(a + pad, b + pad, ink.warn)
            .pop(phase.get("pop"))
            .afterglow(phase.fading("afterglow"))
            .fx(ink.light.spike);
    }
    if let Some(t) = m.threshold {
        bars = bars.threshold(t, with_alpha(ink.alert, 0.85));
    }
    let line = m
        .stats
        .iter()
        .map(|s| format!("{} {}", s.label, s.value))
        .collect::<Vec<_>>()
        .join(" · ");
    let decimals = m.decimals;
    let body = div()
        .flex()
        .items_end()
        .gap(px(16.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .flex_none()
                .max_w(px(260.0))
                .child(mono(m.label.to_uppercase(), chrome::SMALL, ink.muted))
                .child(hero(
                    format!("{value:.decimals$}"),
                    m.of.clone(),
                    22.0,
                    ink.white,
                    Light::PHOSPHOR.rolling(phase, "count", &format!("{}-hero", m.title)),
                    look,
                    ink,
                ))
                .child(mono(line.clone(), chrome::SMALL, ink.text).truncate()),
        )
        .child(div().flex_1().min_w_0().child(slot(
            format!("{}-bars", m.title),
            format!("{} readings", m.title),
            line,
            CHART - 8.0,
            look,
            bars,
        )))
        .into_any_element();
    headed(
        &m.title,
        chrome::led(
            m.status.clone(),
            if m.status_ok { ink.lit } else { ink.warn },
        ),
        ink,
        body,
    )
}

/// The fleet's arc (its score in the mouth) beside its capacity rows.
pub fn fleet(
    f: &Fleet,
    old: Option<&Fleet>,
    phase: &Phase,
    look: PaintMode,
    ink: &CardColors,
) -> AnyElement {
    let sweep = phase.get("sweep");
    let shown = roll(old.map_or(0.0, |o| o.score), f.score, sweep);
    let arc = ArcGauge::new(shown / 100.0, ink.ramp.to_vec(), ink.dim)
        .knob(ink.white)
        .width(9.0)
        .glow(1.0, ink.light.arc);
    let mut rows = div().flex().flex_col().gap(px(5.0)).flex_1().min_w_0();
    for (i, c) in f.capacity.iter().enumerate() {
        let fill = FILLS.get(i).map_or(1.0, |k| phase.get(k));
        let mut pips = Pips::new(c.share * fill, 24, with_alpha(ink.text, 0.85), ink.dim);
        if let Some(from) = c.warn_from {
            pips = pips.warn(from, ink.warn);
        }
        rows = rows.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(mono(c.label.to_uppercase(), chrome::SMALL, ink.muted).w(px(58.0)))
                .child(div().flex_1().min_w_0().child(slot(
                    format!("{}-cap-{i}", f.title),
                    c.label.clone(),
                    c.value.to_string(),
                    9.0,
                    look,
                    Lit::new(pips, 2.0, 0.18).fx(ink.light.cells),
                )))
                .child(mono(c.value.clone(), chrome::SMALL, ink.text).w(px(36.0))),
        );
    }
    let body = div()
        .flex()
        .items_center()
        .gap(px(16.0))
        .child(
            div()
                .relative()
                .w(px(120.0))
                .h(px(CHART))
                .flex_none()
                .child(slot(
                    format!("{}-arc", f.title),
                    format!("{} score", f.title),
                    format!("{:.0} of 100", f.score),
                    CHART,
                    look,
                    arc,
                ))
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(4.0))
                        .flex()
                        .justify_center()
                        .child(mono(format!("{shown:.0}"), 18.0, ink.white)),
                ),
        )
        .child(rows)
        .into_any_element();
    headed(
        &f.title,
        mono(f.count.clone(), chrome::SMALL, ink.muted),
        ink,
        body,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::fixtures;

    /// Legs fix: the compact Legs card names every leg and marks the one over budget by the host's rule.
    #[test]
    fn the_compact_legs_rows_name_every_leg_and_mark_the_over_one() {
        let mut l = fixtures::legs(0);
        for leg in &mut l.legs {
            leg.over = Some(false);
        }
        l.legs[3].over = Some(true);
        let rows = leg_rows(&l);
        assert_eq!(rows.len(), l.legs.len());
        for (row, leg) in rows.iter().zip(&l.legs) {
            assert_eq!(row.name, leg.name);
            assert!((0.0..=1.0).contains(&row.share));
        }
        assert_eq!(
            rows.iter()
                .filter(|r| r.over)
                .map(|r| r.name.clone())
                .collect::<Vec<_>>(),
            vec![l.legs[3].name.clone()]
        );
    }
}

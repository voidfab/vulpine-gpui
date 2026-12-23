//! A measured duration against a budget. A stopped clock and an absent
//! reading are different: zero has a lit origin, absence has no trace.

use crate::gpui::{div, px, Div, FontWeight, ParentElement, Styled};
use crate::look::{color, faded, PanelTokens};
use crate::paint::{at, circle, fill_rect, mono, painted, sub, wh};

#[derive(Clone, Copy, Debug)]
pub struct DurationMark {
    pub elapsed_ms: Option<u32>,
    pub budget_ms: u32,
}

impl DurationMark {
    pub fn excess(self) -> Option<u32> {
        self.elapsed_ms?
            .checked_sub(self.budget_ms)
            .filter(|&n| n > 0)
    }

    pub fn words(self) -> String {
        let value = self
            .elapsed_ms
            .map_or_else(|| "not measured".into(), |n| format!("{n} ms"));
        let excess = self
            .excess()
            .map_or_else(String::new, |n| format!("{n} ms over "));
        format!("{value}, {excess}budget of {} ms", self.budget_ms)
    }

    // A fifth of each lane is headroom. A larger overrun moves the budget
    // notch back rather than pinning the observed time to a false maximum.
    fn positions(self) -> (f32, Option<f32>) {
        let limit = self.budget_ms as f32;
        let elapsed = self.elapsed_ms.map(|n| n as f32);
        let span = (1.25 * limit).max(elapsed.unwrap_or(0.)).max(1.);
        (limit / span, elapsed.map(|n| n / span))
    }

    /// Draw with a shared “time / budget (ms)” header. The notch is the
    /// budget, the bead is actual time; only the excess glows past the notch.
    pub fn lane(self, look: PanelTokens) -> Div {
        let (limit, observed) = self.positions();
        let ink = if self.excess().is_some() {
            look.bad
        } else {
            look.good
        };
        let rail = painted(None, 12., move |b, window| {
            let (w, _) = wh(b);
            let span = (w - 10.).max(0.);
            let stop = 5. + span * limit;
            fill_rect(window, sub(b, 5., 5., span, 2.), 1., color(look.mark_soft));
            if let Some(value) = observed {
                let x = 5. + span * value;
                let run = x.min(stop) - 5.;
                if run > 0. {
                    fill_rect(
                        window,
                        sub(b, 5., 4.5, run, 3.),
                        1.5,
                        faded(look.good, 0.78),
                    );
                }
                if x > stop {
                    for (r, alpha) in [(5., 0.09), (3., 0.25), (1.5, 1.)] {
                        fill_rect(
                            window,
                            sub(b, stop, 6. - r, x - stop, 2. * r),
                            r,
                            faded(ink, alpha),
                        );
                    }
                }
                let tip = at(b, x, 6.);
                circle(window, tip, 5., faded(ink, 0.17));
                circle(window, tip, 3., color(ink));
                circle(window, tip, 1.25, color(look.well));
            }
            // The two halves leave the endpoint legible even at exactly 100%.
            for y in [0., 9.] {
                fill_rect(
                    window,
                    sub(b, stop - 0.75, y, 1.5, 3.),
                    0.5,
                    color(look.ink_soft),
                );
            }
        });
        let value = self
            .elapsed_ms
            .map_or_else(|| "—".into(), |n| n.to_string());
        let value_ink = if self.excess().is_some() {
            ink
        } else {
            look.ink
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(4.))
                    .child(mono(value, 13., color(value_ink)).font_weight(FontWeight::SEMIBOLD))
                    .child(mono(
                        format!("/ {}", self.budget_ms),
                        13.,
                        color(look.quiet),
                    )),
            )
            .child(rail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_mark_keeps_absence_zero_and_excess_distinct() {
        let mut mark = DurationMark {
            elapsed_ms: None,
            budget_ms: 0,
        };
        assert_eq!(mark.positions(), (0., None));
        mark.elapsed_ms = Some(0);
        assert_eq!(mark.positions(), (0., Some(0.)));
        assert_eq!(mark.excess(), None);
        mark.elapsed_ms = Some(6200);
        mark.budget_ms = 5500;
        let (limit, value) = mark.positions();
        assert_eq!(limit, 0.8);
        assert!(limit < value.unwrap() && value.unwrap() < 1.);
        assert_eq!(mark.excess(), Some(700));
        mark.elapsed_ms = Some(u32::MAX);
        assert_eq!(mark.positions().1, Some(1.));
        assert!(mark.positions().0 > 0.);
    }
}

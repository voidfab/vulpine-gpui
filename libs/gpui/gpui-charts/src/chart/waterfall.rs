//! A turn-leg waterfall: one row a step, each bar starting where the last one ended, so a turn reads left to right as
//! the time it spent; each step's ceiling is a tick at its own start plus its budget, and what runs past the tick is
//! red. An optional total row runs from zero to the sum. The cascade follows generativecharts' waterfall (MIT,
//! Copyright (c) 2026 Kasturi Khanke; packages/chartkit/src/advanced-charts.tsx `WaterfallChartContent`: a running
//! start, each step from it to start plus value, totals from zero), written from the MIT logic and laid on its side so
//! a step's words sit in a column; no React or d3.
//!
//! A step whose time is missing or not a number follows the chart's [`Missing`] rule (a gap by default: an empty row,
//! the cascade going on from where it stood) and is named by [`Waterfall::diagnostics`] ([`super::diag`]), so the
//! chart says what it did not draw.
//!
//! A static chart: drawn once a data change, 0 frames at rest.
//!
//! Library-shaped: labeled milliseconds and ceilings in ([`Allowance`], the budget lanes' type), colors the caller's;
//! no vulpine type.

use gpui::Rgba;

use super::budget::Allowance;
use super::diag::{diagnose, Datum, Diagnostic, Missing, RowFields};
use super::{fx, Chart};
use vulpine_gpui_components::look::{with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

impl RowFields for Allowance {
    /// `label`, `ms` (the step's time) and `ceiling` (its budget).
    fn field(&self, key: &str) -> Datum {
        match key {
            "label" => Datum::Text(self.label.clone()),
            "ms" => Datum::Num(f64::from(self.tail_ms)),
            "ceiling" => Datum::Num(f64::from(self.ceiling_ms)),
            _ => Datum::Empty,
        }
    }
}

/// The waterfall's colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaterfallInk {
    /// A step within its ceiling.
    pub bar: Rgba,
    /// The part of a step past its ceiling.
    pub over: Rgba,
    /// The ceiling tick.
    pub tick: Rgba,
    /// The total row.
    pub total: Rgba,
    /// A row's faint track, and a gap's outline.
    pub track: Rgba,
}

/// One row as laid out: where the step starts and ends (ms), its ceiling tick (ms from zero) and its verdict.
#[derive(Clone, Debug, PartialEq)]
pub struct WaterRow {
    pub label: String,
    pub start_ms: f32,
    /// `None`: a gap (the time is missing).
    pub end_ms: Option<f32>,
    /// Where the tick falls (start + ceiling); `None` for an unbudgeted step.
    pub tick_ms: Option<f32>,
    pub over: bool,
    pub total: bool,
}

/// Steps in order, cascading.
#[derive(Clone, Debug, PartialEq)]
pub struct Waterfall {
    pub steps: Vec<Allowance>,
    pub total: bool,
    pub missing: Missing,
    pub ink: WaterfallInk,
}

impl Waterfall {
    pub fn new(steps: Vec<Allowance>, ink: WaterfallInk) -> Waterfall {
        Waterfall {
            steps,
            total: false,
            missing: Missing::Gap,
            ink,
        }
    }

    /// A total row from zero to the sum (its tick at the sum of the ceilings).
    pub fn total(mut self, on: bool) -> Waterfall {
        self.total = on;
        self
    }

    /// What a missing step does.
    pub fn missing(mut self, rule: Missing) -> Waterfall {
        self.missing = rule;
        self
    }

    /// The rows: each step from the running start, a missing one by the [`Missing`] rule, then the total.
    pub fn rows(&self) -> Vec<WaterRow> {
        let column: Vec<Option<f64>> = self
            .steps
            .iter()
            .map(|s| s.tail_ms.is_finite().then_some(f64::from(s.tail_ms)))
            .collect();
        let mut out = Vec::new();
        let mut at = 0.0_f32;
        let mut ceilings = 0.0_f32;
        for (i, v) in self.missing.apply(&column) {
            let step = &self.steps[i];
            let tick_ms = step.budgeted().then_some(at + step.ceiling_ms);
            if step.budgeted() {
                ceilings += step.ceiling_ms;
            }
            let end = v.map(|v| at + v as f32);
            out.push(WaterRow {
                label: step.label.clone(),
                start_ms: at,
                end_ms: end,
                tick_ms,
                over: v.is_some_and(|v| step.budgeted() && v as f32 > step.ceiling_ms),
                total: false,
            });
            if let Some(e) = end {
                at = e;
            }
        }
        if self.total {
            out.push(WaterRow {
                label: "total".into(),
                start_ms: 0.0,
                end_ms: Some(at),
                tick_ms: (ceilings > 0.0).then_some(ceilings),
                over: ceilings > 0.0 && at > ceilings,
                total: true,
            });
        }
        out
    }

    /// The axis: zero to a little past the furthest end or tick.
    pub fn axis_ms(&self) -> f32 {
        let far = self
            .rows()
            .iter()
            .flat_map(|r| [r.end_ms.unwrap_or(r.start_ms), r.tick_ms.unwrap_or(0.0)])
            .fold(0.0_f32, f32::max);
        if far > 0.0 {
            far * 1.04
        } else {
            1.0
        }
    }

    /// What the chart could not draw: a step whose time is missing or not a number, a step with no label.
    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        diagnose(&self.steps, &["ms"], &["label"], None)
    }

    /// The chart's point in words: "2.94 s in 6 steps, 1 over its ceiling, 1 not measured".
    pub fn says(&self) -> String {
        let rows = self.rows();
        let steps: Vec<&WaterRow> = rows.iter().filter(|r| !r.total).collect();
        let total = steps
            .iter()
            .filter_map(|r| r.end_ms.map(|e| e - r.start_ms))
            .sum::<f32>();
        let over = steps.iter().filter(|r| r.over).count();
        let gaps = steps.iter().filter(|r| r.end_ms.is_none()).count();
        let ceilings = match over {
            0 => "all within their ceilings".to_owned(),
            1 => "1 over its ceiling".to_owned(),
            n => format!("{n} over their ceilings"),
        };
        let mut s = format!(
            "{} in {} steps, {ceilings}",
            super::budget::seconds(total),
            steps.len(),
        );
        if gaps > 0 {
            s.push_str(&format!(", {gaps} not measured"));
        }
        s
    }
}

impl Chart for Waterfall {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let rows = self.rows();
        if w <= 0.0 || h <= 0.0 || rows.is_empty() {
            return Vec::new();
        }
        let axis = self.axis_ms();
        let x = |ms: f32| (ms / axis * w).clamp(0.0, w);
        let row_h = h / rows.len() as f32;
        let bar_h = (row_h * 0.56).max(1.0);
        let mut flat = Vec::new();
        for (r, row) in rows.iter().enumerate() {
            let y = r as f32 * row_h + (row_h - bar_h) / 2.0;
            flat.push(Figure::Rect {
                x: 0.0,
                y,
                w,
                h: bar_h,
                color: self.ink.track,
                radius: 0.0,
            });
            let x0 = x(row.start_ms);
            match row.end_ms {
                None => {
                    // A gap: a dashed outline where the step would start, nothing filled.
                    let gw = (w * 0.06).max(6.0).min(w - x0);
                    let pts = vec![
                        (x0, y),
                        (x0 + gw, y),
                        (x0 + gw, y + bar_h),
                        (x0, y + bar_h),
                        (x0, y),
                    ];
                    flat.push(Figure::Line {
                        points: pts,
                        width: 1.0,
                        color: with_alpha(self.ink.over, 0.9),
                        dashed: true,
                    });
                }
                Some(end) => {
                    let x1 = x(end).max(x0 + 1.0).min(w);
                    let within_end = match (row.over, row.tick_ms) {
                        (true, Some(t)) => x(t).clamp(x0, x1),
                        _ => x1,
                    };
                    let base = if row.total {
                        self.ink.total
                    } else {
                        self.ink.bar
                    };
                    if within_end > x0 {
                        flat.push(Figure::Rect {
                            x: x0,
                            y,
                            w: within_end - x0,
                            h: bar_h,
                            color: base,
                            radius: 0.0,
                        });
                    }
                    if row.over && x1 > within_end {
                        flat.push(Figure::Rect {
                            x: within_end,
                            y,
                            w: x1 - within_end,
                            h: bar_h,
                            color: self.ink.over,
                            radius: 0.0,
                        });
                    }
                }
            }
            if let Some(t) = row.tick_ms {
                let tx = x(t);
                flat.push(Figure::Line {
                    points: vec![(tx, (y - 2.0).max(0.0)), (tx, (y + bar_h + 2.0).min(h))],
                    width: 1.5,
                    color: self.ink.tick,
                    dashed: false,
                });
            }
        }
        fx::relook(flat, look, w, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn ink() -> WaterfallInk {
        WaterfallInk {
            bar: rgb(0x6ec1ff),
            over: rgb(0xff4d4d),
            tick: rgb(0xe8eaee),
            total: rgb(0xff7a3d),
            track: rgb(0x1c2129),
        }
    }

    fn legs() -> Vec<Allowance> {
        vec![
            Allowance::new("speech end to commit", 960.0, 1000.0),
            Allowance::new("commit to first text", 1450.0, 1300.0),
            Allowance::new("first text to first audio", 370.0, 400.0),
            Allowance::new("first audio to audible", 300.0, 350.0),
            Allowance::new("tool round", f32::NAN, 50.0),
            Allowance::new("render to drawn", 9.0, 50.0),
        ]
    }

    #[test]
    fn steps_cascade_and_the_one_past_its_ceiling_is_over() {
        let w = Waterfall::new(legs(), ink()).total(true);
        let rows = w.rows();
        assert_eq!(rows.len(), 7, "six steps and the total");
        assert_eq!((rows[0].start_ms, rows[0].end_ms), (0.0, Some(960.0)));
        assert_eq!((rows[1].start_ms, rows[1].end_ms), (960.0, Some(2410.0)));
        assert_eq!(rows[1].tick_ms, Some(960.0 + 1300.0));
        assert!(rows[1].over && !rows[0].over && !rows[2].over);
        // The missing tool round is a gap; the cascade goes on from where it stood.
        assert_eq!((rows[4].start_ms, rows[4].end_ms), (3080.0, None));
        assert_eq!(rows[5].start_ms, 3080.0);
        let total = &rows[6];
        assert!(total.total);
        assert_eq!(total.end_ms, Some(3089.0));
        assert_eq!(total.tick_ms, Some(3150.0));
        assert!(!total.over, "the sum is within the summed ceilings");
        assert_eq!(
            w.says(),
            "3.09 s in 6 steps, 1 over its ceiling, 1 not measured"
        );
        let calm: Vec<Allowance> = legs()
            .into_iter()
            .map(|a| Allowance::new(a.label, a.tail_ms.min(a.ceiling_ms), a.ceiling_ms))
            .collect();
        assert!(
            Waterfall::new(calm, ink())
                .says()
                .ends_with("6 steps, all within their ceilings"),
            "no \"0 over its ceiling\""
        );
        let hot: Vec<Allowance> = legs()
            .into_iter()
            .map(|a| Allowance::new(a.label, a.ceiling_ms * 1.5, a.ceiling_ms))
            .collect();
        assert!(Waterfall::new(hot, ink())
            .says()
            .ends_with("6 steps, 6 over their ceilings"));
    }

    #[test]
    fn the_missing_rules_change_the_cascade() {
        let zero = Waterfall::new(legs(), ink()).missing(Missing::Zero).rows();
        assert_eq!(zero[4].end_ms, Some(zero[4].start_ms));
        let filtered = Waterfall::new(legs(), ink())
            .missing(Missing::Filter)
            .rows();
        assert_eq!(filtered.len(), 5);
        assert!(filtered.iter().all(|r| r.label != "tool round"));
    }

    #[test]
    fn the_broken_step_is_named_by_a_diagnostic() {
        let mut steps = legs();
        steps.push(Allowance::new("", 12.0, 50.0));
        let found = Waterfall::new(steps, ink()).diagnostics();
        let codes: Vec<_> = found.iter().map(|d| (d.code, d.rows.clone())).collect();
        assert_eq!(
            codes,
            vec![
                (super::super::diag::DiagCode::InvalidNumber, vec![4]),
                (super::super::diag::DiagCode::InvalidCategory, vec![6]),
            ]
        );
    }

    #[test]
    fn the_over_part_is_red_and_everything_stays_in_the_box() {
        let w = Waterfall::new(legs(), ink()).total(true);
        let flat = w.shapes(PaintMode::Flat, 400.0, 210.0);
        let reds = flat
            .iter()
            .filter(|s| matches!(s, Figure::Rect { color, .. } if *color == ink().over))
            .count();
        assert_eq!(reds, 1, "one step runs past its tick");
        for s in &flat {
            match s {
                Figure::Rect { x, y, w, h, .. } => {
                    assert!(
                        *x >= 0.0 && *y >= 0.0 && x + w <= 400.01 && y + h <= 210.01,
                        "{s:?}"
                    )
                }
                Figure::Line { points, .. } => {
                    for (x, y) in points {
                        assert!((0.0..=400.01).contains(x) && (0.0..=210.01).contains(y));
                    }
                }
                _ => {}
            }
        }
        for look in PaintMode::ALL {
            assert!(!w.shapes(look, 400.0, 210.0).is_empty(), "{look:?}");
        }
        assert!(Waterfall::new(vec![], ink())
            .shapes(PaintMode::Flat, 10.0, 10.0)
            .is_empty());
    }
}

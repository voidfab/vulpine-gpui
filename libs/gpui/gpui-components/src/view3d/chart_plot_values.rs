//! A plot whose value domain can move. Interpolate in data space, then normalize once for the shader.
//! Keeping the unrounded sample alongside the unit box also makes an interrupted move a new valid origin.

use super::super::chart::{Mark, UnitPlot};
use super::{hairlines, pick_value, same_plot_shape};

/// The data represented by a unit plot. The series contain individual values, not stack totals.
#[derive(Clone, Debug, PartialEq)]
pub struct PlotValues {
    pub domain: [f64; 2],
    pub series: Vec<Vec<f64>>,
    pub threshold: Option<f64>,
    pub band: Option<[f64; 2]>,
}

impl PlotValues {
    /// A shared sample for the marks, axis and readouts. This must not interpolate two unit heights:
    /// 18 on a 0–30 axis and 74 on a 0–80 axis meet at 46 on a 0–55 axis, not 76.25%.
    pub fn between(
        &self,
        from: &UnitPlot,
        other: &Self,
        to: &UnitPlot,
        t: f32,
    ) -> Option<(UnitPlot, Self)> {
        if !same_plot_shape(from, to)
            || from.count == 0
            || from.tops.len() != from.floors.len()
            || from.tops.len() != from.series() * from.count
            || self.series.len() != from.series()
            || other.series.len() != to.series()
        {
            return None;
        }
        if t <= 0. {
            return Some((from.clone(), self.clone()));
        }
        if t >= 1. || !t.is_finite() {
            return Some((to.clone(), other.clone()));
        }
        let blend = |a: f64, b: f64| {
            let u = f64::from(t);
            a * (1. - u) + b * u
        };
        let pair = |a: [f64; 2], b: [f64; 2]| [blend(a[0], b[0]), blend(a[1], b[1])];
        let domain = pair(self.domain, other.domain);
        let series = self
            .series
            .iter()
            .zip(&other.series)
            .map(|(a, b)| {
                (0..a.len().max(b.len()))
                    .map(|i| {
                        blend(
                            a.get(i).copied().unwrap_or(0.),
                            b.get(i).copied().unwrap_or(0.),
                        )
                    })
                    .collect()
            })
            .collect();
        let threshold = match (self.threshold, other.threshold) {
            (Some(a), Some(b)) => Some(blend(a, b)),
            (a, b) => pick_value(a, b, t >= 0.5),
        };
        let band = match (self.band, other.band) {
            (Some(a), Some(b)) => Some(pair(a, b)),
            (a, b) => pick_value(a, b, t >= 0.5),
        };
        let sample = Self {
            domain,
            series,
            threshold,
            band,
        };
        let mut plot = if t < 0.5 { from.clone() } else { to.clone() };
        let [lo, hi] = domain;
        let unit = |v: f64| {
            if hi > lo {
                ((v - lo) / (hi - lo)).clamp(0., 1.) as f32
            } else {
                0.
            }
        };
        for i in 0..plot.count {
            let mut base = 0.;
            for (s, data) in sample.series.iter().enumerate() {
                let k = s * plot.count + i;
                let top = base + data.get(i).copied().unwrap_or(0.);
                plot.tops[k] = unit(top);
                if matches!(plot.mark, Mark::Bar | Mark::Area) {
                    plot.floors[k] = unit(base);
                }
                if plot.stacked {
                    base = top;
                }
            }
        }
        plot.threshold = threshold.map(unit);
        plot.band = band.map(|[a, b]| (unit(a), unit(b)));
        plot.ticks.clear();
        plot.ticks
            .extend(hairlines(&from.ticks, &to.ticks, t).map(|line| line.y));
        Some((plot, sample))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bars(domain: [f64; 2], values: Vec<Vec<f64>>) -> (UnitPlot, PlotValues) {
        let count = values[0].len();
        let n = count * values.len();
        let plot = UnitPlot {
            mark: Mark::Bar,
            count,
            tops: vec![0.; n],
            floors: vec![0.; n],
            stacked: values.len() > 1,
            highlight: None,
            forecast: None,
            threshold: None,
            band: None,
            ticks: vec![0., 1.],
        };
        let raw = PlotValues {
            domain,
            series: values,
            threshold: Some(domain[1] / 2.),
            band: Some(domain),
        };
        raw.between(&plot, &raw, &plot, 0.5).unwrap()
    }

    #[test]
    fn readouts_and_bars_use_the_same_domain_even_after_an_interruption() {
        let (a, old) = bars([0., 30.], vec![vec![18., 29.]]);
        let (b, new) = bars([0., 80.], vec![vec![74., 49.]]);
        let (mid, sample) = old.between(&a, &new, &b, 0.5).unwrap();
        assert_eq!(sample.domain, [0., 55.]);
        assert_eq!(sample.series[0], [46., 39.]);
        assert!((mid.tops[0] - 46. / 55.).abs() < 1e-6);
        assert_eq!(
            sample.between(&mid, &old, &a, 0.),
            Some((mid.clone(), sample.clone()))
        );
        let (back, values) = sample.between(&mid, &old, &a, 0.5).unwrap();
        assert_eq!(values.series[0], [32., 34.]);
        assert!((back.tops[0] - 32. / 42.5).abs() < 1e-6);
        assert_eq!(sample.between(&mid, &old, &a, 1.), Some((a, old)));
    }

    #[test]
    fn nonzero_baseline_stack_rule_and_band_are_projected_together() {
        let (a, old) = bars([-10., 30.], vec![vec![10.], vec![5.]]);
        let (b, new) = bars([-30., 90.], vec![vec![30.], vec![25.]]);
        let (mid, data) = old.between(&a, &new, &b, 0.5).unwrap();
        assert_eq!(data.domain, [-20., 60.]);
        assert_eq!(mid.floors, [0.25, 0.5]);
        assert_eq!(mid.tops, [0.5, 0.6875]);
        assert_eq!(mid.threshold, Some(0.625));
        assert_eq!(mid.band, Some((0., 1.)));
    }
}

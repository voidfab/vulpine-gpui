//! A chart's body replaced in place, moved once (a 0.9 s morph of new data):
//! [`between`] mixes two bodies of one shape value by value, so a refreshed forecast's band, rings and rain slide from
//! the old numbers to the new instead of snapping. [`super::chart_frame::Reveal`] steps it.
//!
//! - **Mixed on the way in, drawn by the one program.** The mix is of the data the chart program reads (a forecast's
//!   highs, lows and rain, a heatmap's cells, a plot's tops, floors and ticks); the axis follows the mixed days, so
//!   every in-between frame is a picture the chart program draws as it draws any body. At either end it is that body
//!   exactly, so a picture at rest is the new body's whole picture.
//! - **One shape, or none.** A forecast of another length, a heatmap of other dimensions, a plot of another mark,
//!   value count, series or stacking, or another kind cannot slide: [`between`] answers `None` and the host wipes the
//!   new body in afresh.
//! - **An axis may change under a plot.** New data often rescales the axis (0 to 30 becomes 5 to 25: four ticks become
//!   five). Matched ticks and their labels travel together, with any unpaired ticks handed over halfway.
//! - **Indices step at half way.** What is an index, not an amount (a heatmap's peak, a plot's highlighted or first
//!   forecast value), is the old body's for the first half and the new body's after.

use super::chart::{ChartBody, Day, UnitPlot};

#[path = "chart_plot_values.rs"]
mod values;
pub use values::PlotValues;

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_all(a: &[f32], b: &[f32], t: f32) -> Vec<f32> {
    a.iter().zip(b).map(|(a, b)| lerp(*a, *b, t)).collect()
}

/// One visible grid line and the indices of the labels to cross-fade at its height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hairline {
    /// Source label, absent for a newly added tick.
    pub from: Option<usize>,
    /// Destination label, absent for a departing tick.
    pub to: Option<usize>,
    /// Unit height, measured from the bottom of the plot.
    pub y: f32,
}

/// Pair ticks by fractional rank, preserving both ends and the order even when the density changes.
/// The shader keeps the source count until halfway, then the target count. Only surplus lines enter
/// or leave at that point; the paired lines follow one continuous path.
pub fn hairlines<'a>(
    from: &'a [f32],
    to: &'a [f32],
    t: f32,
) -> impl Iterator<Item = Hairline> + 'a {
    let t = if t.is_finite() { t.clamp(0., 1.) } else { 1. };
    let (a, b) = (from.len(), to.len());
    let count = if t < 0.5 { a } else { b };
    let project = |i: usize, n: usize, m: usize| {
        let span = n.saturating_sub(1).max(1);
        (i * m.saturating_sub(1) + span / 2) / span
    };
    let partner = move |i, n, m| {
        let j = project(i, n, m);
        (m > 0 && (n <= m || project(j, m, n) == i)).then_some(j)
    };
    (0..count).map(move |i| {
        let (start, end) = if t < 0.5 {
            (Some(i), partner(i, a, b))
        } else {
            (partner(i, b, a), Some(i))
        };
        let y = match (start, end) {
            (Some(j), Some(k)) if t < 1. => lerp(from[j], to[k], t),
            (_, Some(k)) => to[k],
            _ => from[i],
        };
        Hairline {
            from: start,
            to: end,
            y,
        }
    })
}

/// For already normalized plots with a fixed domain. When the domain changes, use
/// [`PlotValues::between`] so marks and numeric readouts share one sample.
///
/// `from` moved `t` (0..=1, clamped) of the way to `to`, or `None` when the two do not share a shape. `t` 0 is
/// `from` and 1 is `to`, exactly.
pub fn between(from: &ChartBody, to: &ChartBody, t: f32) -> Option<ChartBody> {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let mixed = mix(from, to, t)?;
    Some(if t <= 0.0 {
        from.clone()
    } else if t >= 1.0 {
        to.clone()
    } else {
        mixed
    })
}

fn mix(from: &ChartBody, to: &ChartBody, t: f32) -> Option<ChartBody> {
    let late = t >= 0.5;
    match (from, to) {
        (ChartBody::Forecast(a), ChartBody::Forecast(b)) if a.len() == b.len() => {
            Some(ChartBody::Forecast(
                a.iter()
                    .zip(b)
                    .map(|(a, b)| Day {
                        high: lerp(a.high, b.high, t),
                        low: lerp(a.low, b.low, t),
                        rain: lerp(a.rain, b.rain, t),
                    })
                    .collect(),
            ))
        }
        (
            ChartBody::Heatmap {
                rows,
                cols,
                values: a,
                peak: pa,
            },
            ChartBody::Heatmap {
                rows: rb,
                cols: cb,
                values: b,
                peak: pb,
            },
        ) if rows == rb && cols == cb && a.len() == b.len() => Some(ChartBody::Heatmap {
            rows: *rows,
            cols: *cols,
            values: lerp_all(a, b, t),
            peak: if late { *pb } else { *pa },
        }),
        (ChartBody::Plot(a), ChartBody::Plot(b)) if same_plot_shape(a, b) => {
            let pick = |x: Option<usize>, y: Option<usize>| if late { y } else { x };
            Some(ChartBody::Plot(UnitPlot {
                mark: b.mark,
                count: b.count,
                tops: lerp_all(&a.tops, &b.tops, t),
                floors: lerp_all(&a.floors, &b.floors, t),
                stacked: b.stacked,
                highlight: pick(a.highlight, b.highlight),
                forecast: pick(a.forecast, b.forecast),
                threshold: match (a.threshold, b.threshold) {
                    (Some(x), Some(y)) => Some(lerp(x, y, t)),
                    (x, y) => pick_value(x, y, late),
                },
                band: match (a.band, b.band) {
                    (Some(x), Some(y)) => Some((lerp(x.0, y.0, t), lerp(x.1, y.1, t))),
                    (x, y) => pick_value(x, y, late),
                },
                ticks: hairlines(&a.ticks, &b.ticks, t)
                    .map(|line| line.y)
                    .collect(),
            }))
        }
        _ => None,
    }
}

fn pick_value<T>(from: Option<T>, to: Option<T>, late: bool) -> Option<T> {
    if late {
        to
    } else {
        from
    }
}

fn same_plot_shape(a: &UnitPlot, b: &UnitPlot) -> bool {
    a.mark == b.mark
        && a.count == b.count
        && a.stacked == b.stacked
        && a.tops.len() == b.tops.len()
        && a.floors.len() == b.floors.len()
}

#[cfg(test)]
mod tests {
    use super::super::chart::{pack, ChartBody, Day, Mark, UnitPlot};
    use super::between;

    fn week(shift: f32) -> ChartBody {
        ChartBody::Forecast(
            (0..5)
                .map(|i| Day {
                    high: 18.0 + i as f32 + shift,
                    low: 7.0 + shift * 0.5,
                    rain: (0.2 * i as f32 + shift * 0.01).min(1.0),
                })
                .collect(),
        )
    }

    #[test]
    fn half_way_every_forecast_value_lies_between_the_old_and_the_new() {
        let (old, new) = (week(0.0), week(6.0));
        let mid = between(&old, &new, 0.5).expect("one shape");
        let (o, n, m) = (pack(&old), pack(&new), pack(&mid));
        assert_ne!(m, o, "not the old body");
        assert_ne!(m, n, "not the new body");
        for ((o, n), m) in o.iter().zip(&n).zip(&m) {
            assert!((m - (o + n) / 2.0).abs() < 1e-5, "{o} .. {n}: {m}");
        }
    }

    #[test]
    fn either_end_is_that_body_exactly() {
        let (old, new) = (week(0.0), week(6.0));
        assert_eq!(between(&old, &new, 0.0), Some(old.clone()));
        assert_eq!(between(&old, &new, 1.0), Some(new.clone()));
        assert_eq!(between(&old, &new, 7.0), Some(new.clone()), "clamped");
        assert_eq!(between(&old, &new, f32::NAN), Some(new), "a bad step lands");
    }

    #[test]
    fn bodies_of_another_shape_do_not_slide() {
        let five = week(0.0);
        let ChartBody::Forecast(mut days) = week(1.0) else {
            unreachable!()
        };
        days.pop();
        assert_eq!(
            between(&five, &ChartBody::Forecast(days), 0.5),
            None,
            "four days"
        );
        let heat = |rows, cols| ChartBody::Heatmap {
            rows,
            cols,
            values: vec![0.5; rows * cols],
            peak: None,
        };
        assert_eq!(
            between(&heat(2, 3), &heat(3, 2), 0.5),
            None,
            "other dimensions"
        );
        assert_eq!(between(&five, &heat(1, 5), 0.5), None, "another kind");
    }

    #[test]
    fn a_heatmap_mixes_its_cells_and_steps_its_peak_half_way() {
        let a = ChartBody::Heatmap {
            rows: 1,
            cols: 2,
            values: vec![0.0, 1.0],
            peak: Some(1),
        };
        let b = ChartBody::Heatmap {
            rows: 1,
            cols: 2,
            values: vec![1.0, 0.0],
            peak: Some(0),
        };
        let early = between(&a, &b, 0.25).unwrap();
        assert_eq!(pack(&early), vec![0.25, 0.75]);
        assert!(matches!(early, ChartBody::Heatmap { peak: Some(1), .. }));
        assert!(matches!(
            between(&a, &b, 0.75).unwrap(),
            ChartBody::Heatmap { peak: Some(0), .. }
        ));
    }

    #[test]
    fn a_plot_of_one_shape_mixes_its_marks() {
        let plot = |v: f32, mark| {
            ChartBody::Plot(UnitPlot {
                mark,
                count: 3,
                tops: vec![v, v * 0.5, 1.0],
                floors: vec![0.0; 3],
                stacked: false,
                highlight: None,
                forecast: None,
                threshold: Some(v),
                band: None,
                ticks: vec![0.0, 0.5, 1.0],
            })
        };
        let mid = between(&plot(0.0, Mark::Bar), &plot(1.0, Mark::Bar), 0.5).unwrap();
        let ChartBody::Plot(p) = mid else {
            unreachable!()
        };
        assert_eq!(p.tops, vec![0.5, 0.25, 1.0]);
        assert_eq!(p.threshold, Some(0.5));
        assert_eq!(
            between(&plot(0.0, Mark::Bar), &plot(1.0, Mark::Line), 0.5),
            None,
            "another mark"
        );
    }

    fn rescaled() -> (ChartBody, ChartBody) {
        let plot = |v: f32, ticks: &[f32]| {
            ChartBody::Plot(UnitPlot {
                mark: Mark::Line,
                count: 2,
                tops: vec![v, 1.0 - v],
                floors: vec![0.0; 2],
                stacked: false,
                highlight: None,
                forecast: None,
                threshold: None,
                band: None,
                ticks: ticks.to_vec(),
            })
        };
        (
            plot(0.2, &[0.0, 0.33, 0.67, 1.0]),
            plot(0.8, &[0.0, 0.25, 0.5, 0.75, 1.0]),
        )
    }

    #[test]
    fn scale_change_moves_the_label_hairlines_without_a_jump() {
        let (old, new) = rescaled();
        let tick = |t| match between(&old, &new, t) {
            Some(ChartBody::Plot(p)) => p.ticks[1],
            other => panic!("the plot slides: {other:?}"),
        };
        for n in 0..=100 {
            let t = n as f32 / 100.0;
            assert!(
                (tick(t) - (0.33 - 0.08 * t)).abs() < 1e-6,
                "second hairline should travel with its label, t={t}: {}",
                tick(t)
            );
        }
    }

    #[test]
    fn a_plot_slides_when_its_axis_gains_a_tick() {
        let (old, new) = rescaled();
        let ticks_at = |t| match between(&old, &new, t) {
            Some(ChartBody::Plot(p)) => (p.tops, p.ticks.len()),
            other => panic!("the plot slides: {other:?}"),
        };
        let (early, four) = ticks_at(0.25);
        assert!((early[0] - 0.35).abs() < 1e-6 && four == 4, "the old axis");
        let (late, five) = ticks_at(0.75);
        assert!((late[0] - 0.65).abs() < 1e-6 && five == 5, "the new axis");
        assert_eq!(between(&old, &new, 1.0), Some(new.clone()));
    }

    #[test]
    fn every_tick_count_pairs_symmetrically_and_keeps_the_outer_anchors() {
        for a in 0..=8 {
            for b in 0..=8 {
                let ticks = |n: usize| {
                    (0..n)
                        .map(|i| i as f32 / n.saturating_sub(1).max(1) as f32)
                        .collect::<Vec<_>>()
                };
                let (from, to) = (ticks(a), ticks(b));
                for t in [0., 0.25, 0.49, 0.51, 0.75, 1.] {
                    let lines = super::hairlines(&from, &to, t).collect::<Vec<_>>();
                    assert_eq!(lines.len(), if t < 0.5 { a } else { b });
                    assert_eq!(
                        lines
                            .iter()
                            .filter(|l| l.from.is_some() && l.to.is_some())
                            .count(),
                        a.min(b)
                    );
                    assert!(
                        lines.windows(2).all(|w| w[0].y < w[1].y),
                        "{a}->{b}: {lines:?}"
                    );
                    if a.min(b) > 1 {
                        assert_eq!(lines[0].y, 0.);
                        assert_eq!(lines.last().unwrap().y, 1.);
                    }
                    for (l, r) in lines.iter().zip(super::hairlines(&to, &from, 1. - t)) {
                        assert_eq!((l.from, l.to), (r.to, r.from));
                        assert!((l.y - r.y).abs() < 1e-6);
                    }
                }
            }
        }
    }
}

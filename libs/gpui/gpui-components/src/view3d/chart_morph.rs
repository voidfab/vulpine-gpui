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
//!   five). The marks still slide; ticks of one count slide with them, and ticks of another count are the old axis' for
//!   the first half and the new one's after. Before, another tick count was "another shape" and a live update blanked
//!   the plot and wiped it in again.
//! - **Indices step at half way.** What is an index, not an amount (a heatmap's peak, a plot's highlighted or first
//!   forecast value), is the old body's for the first half and the new body's after.

use super::chart::{ChartBody, Day, UnitPlot};

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_all(a: &[f32], b: &[f32], t: f32) -> Vec<f32> {
    a.iter().zip(b).map(|(a, b)| lerp(*a, *b, t)).collect()
}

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
                ticks: if a.ticks.len() == b.ticks.len() {
                    lerp_all(&a.ticks, &b.ticks, t)
                } else if late {
                    b.ticks.clone()
                } else {
                    a.ticks.clone()
                },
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

    /// New data that rescales the axis (another count of ticks) still slides the marks; the ticks are the old axis' for
    /// the first half and the new one's after. Before, the plot blanked and wiped in again.
    #[test]
    fn a_plot_slides_when_its_axis_gains_a_tick() {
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
        let (old, new) = (
            plot(0.2, &[0.0, 0.33, 0.67, 1.0]),
            plot(0.8, &[0.0, 0.25, 0.5, 0.75, 1.0]),
        );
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
}

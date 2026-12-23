//! The properties [`super::lift`] holds: flat is the flat chart, painter's order holds, and a frame of 48 rows of 128
//! points costs under 2 ms.

use super::lift::*;
use crate::ridgeline::{Ridgeline, BINS, ROWS};

const PLOT: PlotRect = PlotRect {
    x: 20.0,
    y: 40.0,
    w: 800.0,
    h: 380.0,
};

/// A seeded history: `depth` rows of `width` points, each a few drifting bumps, newest pushed last.
fn history(width: usize, depth: usize, seed: u64) -> Rows {
    let mut s = seed.max(1);
    let mut next = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 40) as f32 / (1u64 << 24) as f32
    };
    let mut rows = Rows::new(width, depth);
    for r in 0..depth {
        let (c1, c2) = (next(), next());
        let series: Vec<f32> = (0..width)
            .map(|i| {
                let u = i as f32 / (width - 1) as f32;
                let bump = |c: f32, k: f32| (-((u - c) * k).powi(2)).exp();
                0.08 + 0.6 * bump(c1, 9.0) + 0.3 * bump(c2, 22.0) + 0.06 * next() + 0.002 * r as f32
            })
            .collect();
        rows.push(&series);
    }
    rows
}

/// The y of a polyline (x increasing) at `x`, if `x` is within it.
fn y_at(line: &[[f32; 2]], x: f32) -> Option<f32> {
    let first = line.first()?;
    let last = line.last()?;
    if x < first[0] || x > last[0] {
        return None;
    }
    let i = line.partition_point(|p| p[0] < x).clamp(1, line.len() - 1);
    let (a, b) = (line[i - 1], line[i]);
    if b[0] <= a[0] {
        return Some(a[1].min(b[1]));
    }
    let t = (x - a[0]) / (b[0] - a[0]);
    Some(a[1] + (b[1] - a[1]) * t)
}

/// The y of a nearer row's line at `x`, strictly inside its ends. At a line's very end its row stops (no fill, no
/// wall below it), so a farther line may reach that x under it: the horizon steps there, and a piece of the farther
/// line ends exactly at the step.
fn y_inside(line: &[[f32; 2]], x: f32) -> Option<f32> {
    let (first, last) = (line.first()?, line.last()?);
    if x <= first[0] + 1e-3 || x >= last[0] - 1e-3 {
        return None;
    }
    y_at(line, x)
}

#[test]
fn rows_keep_the_newest_first_and_clamp_to_unit() {
    let mut rows = Rows::new(4, 3);
    assert_eq!(rows.len(), 0);
    for i in 1..=5 {
        rows.push(&[i as f32 / 10.0; 4]);
    }
    assert_eq!(rows.len(), 3);
    assert_eq!(rows.row(0), &[0.5; 4]);
    assert_eq!(rows.row(2), &[0.3; 4]);
    rows.push(&[f32::NAN, -1.0, 2.0, 0.25]);
    assert_eq!(rows.row(0), &[0.0, 0.0, 1.0, 0.25]);
    // a series of another length is resampled to the rows' width, its ends kept
    rows.push(&[0.0, 1.0]);
    let r = rows.row(0);
    assert_eq!((r[0], r[3]), (0.0, 1.0));
    assert!((r[1] - 1.0 / 3.0).abs() < 1e-6 && (r[2] - 2.0 / 3.0).abs() < 1e-6);
}

#[test]
fn a_chart_series_feeds_the_ridgeline_and_the_ridgeline_feeds_lift() {
    let mut ridge = Ridgeline::new();
    let series: Vec<f32> = (0..128).map(|i| i as f32 / 127.0).collect();
    ridge.push_series(&series);
    let row = ridge.row(0);
    assert_eq!((row[0], row[BINS - 1]), (0.0, 1.0));
    for (b, v) in row.iter().enumerate() {
        assert!(
            (v - b as f32 / (BINS - 1) as f32).abs() < 1e-5,
            "bin {b}: {v}"
        );
    }
    let rows = Rows::from_ridgeline(&ridge);
    assert_eq!((rows.width(), rows.depth(), rows.len()), (BINS, ROWS, ROWS));
    for age in 0..ROWS {
        assert_eq!(rows.row(age), &ridge.row(age)[..]);
    }
}

#[test]
fn every_row_starts_flat_and_ends_raised_exactly() {
    let t = Stance::DEFAULT;
    for d in [0.0, 0.1, 0.5, 0.97, 1.0] {
        assert_eq!(t.row_progress(0.0, d), 0.0);
        assert_eq!(t.row_progress(1.0, d), 1.0);
        let mut last = 0.0;
        for i in 0..=100 {
            let e = t.row_progress(i as f32 / 100.0, d);
            assert!(e >= last, "progress runs one way: {e} < {last} at d {d}");
            last = e;
        }
    }
    // the front row leads the rise
    assert!(t.row_progress(0.3, 0.0) > t.row_progress(0.3, 1.0));
}

/// (1) At progress 0 every row's line is the flat chart's polyline, to the bit; at 1 it is the relief's.
#[test]
fn flat_is_the_flat_chart_and_raised_is_the_relief_exactly() {
    let rows = history(128, 48, 7);
    let lift = Lift::new(PLOT, Stance::DEFAULT);
    let (mut line, mut flat) = (Vec::new(), Vec::new());
    for age in 0..rows.len() {
        lift.line(&rows, age, Rise::FLAT, &mut line);
        lift.flat(rows.row(age), &mut flat);
        assert_eq!(line, flat, "row {age} at progress 0");
        lift.line(&rows, age, Rise::RAISED, &mut line);
        let d = lift.depth_of(&rows, age, 1.0);
        let relief: Vec<[f32; 2]> = rows
            .row(age)
            .iter()
            .enumerate()
            .map(|(i, v)| lift.place(i as f32 / 127.0, d, *v, 1.0))
            .collect();
        assert_eq!(line, relief, "row {age} at progress 1");
    }
    // the flat chart is the plot's own mapping: u across, the value up
    lift.flat(&[0.0, 1.0], &mut flat);
    assert_eq!(flat, vec![[20.0, 420.0], [820.0, 40.0]]);
    // and a whole frame at progress 0 draws every row whole (shown or behind), each of its points on the flat line
    let mut relief = Landscape::default();
    lift.frame(&rows, Rise::FLAT, None, &[], &mut relief);
    for age in 0..rows.len() {
        lift.flat(rows.row(age), &mut flat);
        let mut drawn = 0;
        for run in relief
            .runs
            .iter()
            .filter(|r| r.kind == RunKind::Line && r.age == age)
        {
            for p in &relief.points[run.start..run.end] {
                let y = y_at(&flat, p[0]).expect("on the plot");
                assert!(
                    (p[1] - y).abs() < 1e-3,
                    "row {age}: {p:?} off the flat line ({y})"
                );
                drawn += 1;
            }
        }
        assert!(
            drawn >= flat.len(),
            "row {age}: {drawn} points drawn of {}",
            flat.len()
        );
    }
}

/// (2) Painter's order. Runs come farthest first, and no shown point of a line lies in front of (below, on
/// screen) a nearer row's line, at any progress.
#[test]
fn no_line_shows_in_front_of_a_nearer_one() {
    let rows = history(128, 48, 11);
    let lift = Lift::new(PLOT, Stance::DEFAULT);
    let mut relief = Landscape::default();
    let ring = GroundRing {
        radius: 0.45,
        band: 0.05,
    };
    for (p, arrive) in [(0.25, 1.0), (0.5, 0.4), (0.8, 1.0), (1.0, 1.0), (1.0, 0.0)] {
        let pose = Rise {
            progress: p,
            arrive,
        };
        lift.frame(&rows, pose, Some(ring), &[0.3, 0.55], &mut relief);
        let near: Vec<Vec<[f32; 2]>> = (0..rows.len())
            .map(|age| {
                let mut l = Vec::new();
                lift.line(&rows, age, pose, &mut l);
                l
            })
            .collect();
        let ages: Vec<usize> = relief
            .runs
            .iter()
            .filter(|r| r.kind == RunKind::Line)
            .map(|r| r.age)
            .collect();
        assert!(
            ages.windows(2).all(|w| w[0] >= w[1]),
            "farthest first at {p}"
        );
        let mut shown = 0;
        for run in relief
            .runs
            .iter()
            .filter(|r| r.kind == RunKind::Line && !r.hidden)
        {
            let pts = &relief.points[run.start..run.end];
            let mids = pts
                .windows(2)
                .map(|w| [(w[0][0] + w[1][0]) * 0.5, (w[0][1] + w[1][1]) * 0.5]);
            for q in pts.iter().copied().chain(mids) {
                for (a, l) in near.iter().enumerate().take(run.age) {
                    if let Some(y) = y_inside(l, q[0]) {
                        assert!(
                            q[1] <= y + 1e-2,
                            "p {p}: row {} at {q:?} in front of row {a} ({y})",
                            run.age
                        );
                    }
                }
                shown += 1;
            }
        }
        assert!(shown > 128, "p {p}: something shows ({shown})");
        // the ring lights pieces of shown lines only, and iso lines stay behind the rows in front of them too
        for run in relief.runs.iter().filter(|r| r.kind != RunKind::Line) {
            for q in &relief.points[run.start..run.end] {
                let nearer = if run.kind == RunKind::Lit {
                    run.age
                } else {
                    run.age + 1
                };
                for (a, l) in near.iter().enumerate().take(nearer) {
                    if let Some(y) = y_inside(l, q[0]) {
                        assert!(
                            q[1] <= y + 1e-2,
                            "p {p}: {:?} of row {} in front of row {a}",
                            run.kind,
                            run.age
                        );
                    }
                }
            }
        }
    }
    let lit = relief
        .runs
        .iter()
        .filter(|r| r.kind == RunKind::Lit)
        .count();
    let iso = relief
        .runs
        .iter()
        .filter(|r| r.kind == RunKind::Iso(0))
        .count();
    assert!(
        lit > 0 && iso > 0,
        "the ring lights something ({lit}) and the contours draw ({iso})"
    );
}

/// The ring lights what it crosses: a point on the ground lights fully on the ring, not at all past its band.
#[test]
fn the_ring_lights_its_band_only() {
    let lift = Lift::new(PLOT, Stance::DEFAULT);
    let ring = GroundRing {
        radius: 0.5,
        band: 0.1,
    };
    assert_eq!(lift.light(ring, 0.5, 0.5 / Stance::DEFAULT.deep), 1.0);
    assert_eq!(lift.light(ring, 1.0, 0.0), 1.0);
    assert_eq!(lift.light(ring, 0.5, 0.0), 0.0);
    assert!(lift.light(ring, 1.04, 0.0) > 0.5);
}

/// (3) A frame of 48 rows of 128 points, with the ring and three contour heights, under 2 ms (median of 200).
#[test]
#[cfg_attr(debug_assertions, ignore = "timed: run with --release")]
fn a_frame_of_48_rows_of_128_points_costs_under_2_ms() {
    let rows = history(128, 48, 5);
    let lift = Lift::new(PLOT, Stance::DEFAULT);
    let mut relief = Landscape::default();
    let ring = GroundRing {
        radius: 0.4,
        band: 0.05,
    };
    let mut ms = Vec::new();
    for i in 0..240 {
        let pose = Rise {
            progress: (i % 60) as f32 / 59.0,
            arrive: 1.0,
        };
        let t = std::time::Instant::now();
        lift.frame(&rows, pose, Some(ring), &[0.25, 0.45, 0.65], &mut relief);
        if i >= 40 {
            ms.push(t.elapsed().as_secs_f64() * 1e3);
        }
    }
    ms.sort_by(f64::total_cmp);
    let (median, p95) = (ms[ms.len() / 2], ms[ms.len() * 95 / 100]);
    println!(
        "lift frame 48 x 128: median {median:.3} ms, p95 {p95:.3} ms (n {})",
        ms.len()
    );
    assert!(median < 2.0, "median {median:.3} ms");
}

//! The contour's pure properties: it rests when the voice stops (a later frame is the same frame and no frame or wake
//! is asked), a long pause folds to the settle, every look stays inside its box, and no look flashes more than three
//! times a second (WCAG 2.3.1, counted by `hex_voice::flash` over the luminance the shapes paint, per quarter of the
//! box and over the whole box), with a canary painter that follows the level to prove the count can fail.
//!
//! The dot strip's halo is full at mid levels, a level-only feed draws a mirrored envelope that no pitch moves, and the
//! strip steps by columns (`Trace::next_step`). The properties run over every look fed a pitch and the dot strip fed
//! the level only.

use gpui::Rgba;

use super::fixtures::{self, Fixture};
use super::paint::{board_grid, ContourChart, Feed, Variant, DOTS};
use super::speech::{StripSpec, STRIP};
use super::trace::{ContourTune, Sample, Trace, MAX_SAMPLES};
use super::week::{semitones, Week};
use crate::chart::Chart;
use crate::hex_voice::flash;
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_components::theme::rgb;
use vulpine_gpui_looks::paint::PaintMode;

const W: f32 = 640.0;
const H: f32 = 150.0;
const FPS: f64 = 30.0;

fn ground() -> Rgba {
    rgb(0x171b21)
}

fn trace_of(samples: &[Sample]) -> Trace {
    let mut t = Trace::new(ContourTune::DEFAULT);
    for s in samples {
        t.push(*s);
    }
    t
}

fn shapes(trace: &Trace, variant: Variant, now: f64) -> Vec<Figure> {
    fed(trace, variant, Feed::PitchAndLevel, now)
}

fn fed(trace: &Trace, variant: Variant, feed: Feed, now: f64) -> Vec<Figure> {
    ContourChart::new(trace.frame(now), variant, variant.default_ink(), ground())
        .with_feed(feed)
        .shapes(PaintMode::Flat, W, H)
}

/// Every look fed a pitch, and the dot strip fed the level only.
const LOOKS: [(Variant, Feed); 4] = [
    (Variant::Dots, Feed::PitchAndLevel),
    (Variant::Phosphor, Feed::PitchAndLevel),
    (Variant::Ribbon, Feed::PitchAndLevel),
    (Variant::Dots, Feed::LevelOnly),
];

/// The streams every property runs over: the fixtures, strobes from 1 to 12 Hz and random utterances.
fn streams() -> Vec<(String, Vec<Sample>)> {
    let mut out: Vec<(String, Vec<Sample>)> = Fixture::ALL
        .into_iter()
        .map(|f| (f.key().to_string(), f.samples()))
        .collect();
    for hz in [1.0, 2.0, 3.0, 4.0, 6.0, 12.0] {
        out.push((format!("strobe-{hz}"), fixtures::strobe(hz, 3.0)));
    }
    for seed in 0..8 {
        out.push((format!("random-{seed}"), fixtures::random(seed)));
    }
    out
}

// ------------------------------------------------------------------------------------------------ the luminance

/// `poly` clipped to `x0 <= x <= x1` (Sutherland-Hodgman against the two edges).
fn clip_x(poly: &[(f32, f32)], x0: f32, x1: f32) -> Vec<(f32, f32)> {
    let mut out = poly.to_vec();
    for (edge, keep_greater) in [(x0, true), (x1, false)] {
        let inside = |p: (f32, f32)| {
            if keep_greater {
                p.0 >= edge
            } else {
                p.0 <= edge
            }
        };
        let input = std::mem::take(&mut out);
        for (i, &cur) in input.iter().enumerate() {
            let prev = input[(i + input.len() - 1) % input.len()];
            let cross = || {
                let t = (edge - prev.0) / (cur.0 - prev.0);
                (edge, prev.1 + t * (cur.1 - prev.1))
            };
            match (inside(prev), inside(cur)) {
                (true, true) => out.push(cur),
                (true, false) => out.push(cross()),
                (false, true) => {
                    out.push(cross());
                    out.push(cur);
                }
                (false, false) => {}
            }
        }
    }
    out
}

fn poly_area(poly: &[(f32, f32)]) -> f32 {
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            a.0 * b.1 - b.0 * a.1
        })
        .sum::<f32>()
        .abs()
        / 2.0
}

/// The px a shape paints between `x0` and `x1`, and its colour.
fn coverage(shape: &Figure, x0: f32, x1: f32) -> Option<(f32, Rgba)> {
    let overlap = |a: f32, b: f32| (b.min(x1) - a.max(x0)).max(0.0);
    match shape {
        Figure::Rect { x, w, h, color, .. } => Some((overlap(*x, x + w) * h, *color)),
        Figure::Dot { x, r, color, .. } => {
            let share = overlap(x - r, x + r) / (2.0 * r).max(1e-3);
            Some((std::f32::consts::PI * r * r * share, *color))
        }
        Figure::Line {
            points,
            width,
            color,
            dashed,
        } => {
            let len: f32 = points
                .windows(2)
                .filter(|s| (x0..x1).contains(&((s[0].0 + s[1].0) / 2.0)))
                .map(|s| ((s[1].0 - s[0].0).powi(2) + (s[1].1 - s[0].1).powi(2)).sqrt())
                .sum();
            let dash = if *dashed { 0.5 } else { 1.0 };
            Some((len * width * dash, *color))
        }
        Figure::Area { points, color } => Some((poly_area(&clip_x(points, x0, x1)), *color)),
        Figure::Text { .. } => None,
    }
}

/// The mean relative luminance the shapes paint over the ground between `x0` and `x1` (overlaps add: a cautious
/// reading that over-counts a change).
fn tile_luminance(shapes: &[Figure], x0: f32, x1: f32) -> f32 {
    let g = ground();
    let lg = flash::luminance(g, g);
    let area = (x1 - x0) * H;
    let mut l = lg;
    for s in shapes {
        if let Some((a, color)) = coverage(s, x0, x1) {
            l += a / area * (flash::luminance(color, g) - lg);
        }
    }
    l.clamp(0.0, 1.0)
}

const TILES: [(f32, f32); 5] = [
    (0.0, W),
    (0.0, W / 4.0),
    (W / 4.0, W / 2.0),
    (W / 2.0, 3.0 * W / 4.0),
    (3.0 * W / 4.0, W),
];

/// The most flashes a second over any tile while `paint(now)` plays from before the stream to after it rests.
fn worst_flashes(samples: &[Sample], paint: impl Fn(f64) -> Vec<Figure>) -> (usize, usize) {
    let last = samples.last().map_or(0.0, |s| s.t);
    let frames = ((last + ContourTune::DEFAULT.settle + 0.5 + 0.2) * FPS) as usize;
    let mut series = vec![Vec::with_capacity(frames); TILES.len()];
    for i in 0..frames {
        let now = -0.2 + i as f64 / FPS;
        let shapes = paint(now);
        for (k, (x0, x1)) in TILES.iter().enumerate() {
            series[k].push(tile_luminance(&shapes, *x0, *x1));
        }
    }
    series
        .iter()
        .enumerate()
        .map(|(k, s)| (flash::max_per_second(s, FPS as f32), k))
        .max()
        .unwrap_or((0, 0))
}

// ------------------------------------------------------------------------------------------------ the properties

#[test]
fn the_contour_rests_when_the_voice_stops() {
    for (name, samples) in streams() {
        let trace = trace_of(&samples);
        let Some(last) = trace.samples().last().copied() else {
            assert!(
                trace.resting(0.0) && trace.resting(10.0),
                "{name}: empty but not resting"
            );
            continue;
        };
        let settle = trace.tune().settle;
        assert!(trace.moving(last.t), "{name}: still at its last sample");
        assert_eq!(trace.settles_at(last.t), Some(last.t + settle), "{name}");
        for after in [0.0, 0.01, 0.5, 7.0] {
            let now = last.t + settle + after;
            assert!(
                !trace.moving(now),
                "{name}: moving {after} s after the settle"
            );
            assert!(trace.resting(now), "{name}: a wake pending at rest");
            assert!(trace.frame(now).settled, "{name}");
        }
        for (variant, feed) in LOOKS {
            let rest = fed(&trace, variant, feed, last.t + settle);
            assert_eq!(
                rest,
                fed(&trace, variant, feed, last.t + settle + 5.0),
                "{name} {variant:?} {feed:?}: the frame at rest changes later"
            );
            assert_ne!(
                fed(&trace, variant, feed, last.t - 0.3),
                rest,
                "{name} {variant:?} {feed:?}: a moving frame equals the rest frame"
            );
        }
    }
}

#[test]
fn silence_keeps_nothing_and_asks_nothing() {
    let trace = trace_of(&fixtures::silence(3.0));
    assert!(trace.is_empty());
    for now in [-1.0, 0.0, 1.5, 3.0, 9.0] {
        assert!(trace.resting(now));
        assert_eq!(trace.frame(now).samples, vec![]);
    }
    // Each look still draws its ground: the board, the graticule, the fade.
    for variant in Variant::ALL {
        assert!(
            !shapes(&trace, variant, 1.0).is_empty(),
            "{variant:?} draws nothing on silence"
        );
    }
}

#[test]
fn a_long_pause_folds_to_the_settle_and_a_queued_sample_wakes_once() {
    let mut a = fixtures::question();
    let gap = 3.0;
    let end = a.last().unwrap().t;
    a.extend(fixtures::statement().into_iter().map(|s| Sample {
        t: s.t + end + gap,
        ..s
    }));
    let trace = trace_of(&a);
    let at = trace.samples().partition_point(|p| p.t <= end);
    let (before, after) = (trace.samples()[at - 1], trace.samples()[at]);
    assert!(after.t - before.t >= gap - 0.02);
    assert!(
        (after.s - before.s - trace.tune().settle).abs() < 1e-9,
        "the pause folds to the settle"
    );
    // In the pause the strip rests, and the next words are the one wake.
    let mid = end + gap / 2.0;
    assert!(!trace.moving(mid));
    assert_eq!(trace.next_after(mid), Some(after.t));
    assert!(!trace.resting(mid));
    // The rest frame of the pause is the frame the next words start from.
    assert_eq!(trace.frame(mid).end, trace.frame(after.t).end);
}

#[test]
fn the_trace_keeps_only_active_samples_in_order() {
    let mut t = Trace::new(ContourTune::DEFAULT);
    assert!(t.push(Sample::new(1.0, Some(150.0), 0.5)));
    assert!(!t.push(Sample::new(0.5, Some(150.0), 0.5)), "out of order");
    assert!(!t.push(Sample::new(1.0, Some(150.0), 0.5)), "same time");
    assert!(!t.push(Sample::new(1.01, None, 0.01)), "silence");
    assert!(!t.push(Sample::new(f64::NAN, Some(150.0), 0.5)), "no time");
    assert!(
        t.push(Sample::new(1.02, Some(f32::NAN), 0.3)),
        "a level over the floor, unvoiced"
    );
    assert_eq!(t.samples()[1].pitch_hz, None);
    assert!(t.push(Sample::new(1.03, Some(160.0), 7.0)));
    assert_eq!(t.samples()[2].level, 1.0, "a level is clamped");
    for i in 0..(MAX_SAMPLES + 100) {
        t.push(Sample::new(2.0 + i as f64 * 0.01, Some(150.0), 0.5));
    }
    assert!(t.samples().len() <= MAX_SAMPLES);
}

#[test]
fn every_look_paints_inside_its_box() {
    for (name, samples) in streams() {
        let trace = trace_of(&samples);
        let last = samples.last().map_or(0.0, |s| s.t);
        for now in [last * 0.3, last * 0.7, last + 1.0] {
            for (variant, feed) in LOOKS {
                for shape in fed(&trace, variant, feed, now) {
                    let pts = match &shape {
                        Figure::Line { points, .. } | Figure::Area { points, .. } => points.clone(),
                        Figure::Rect { x, y, w, h, .. } => vec![(*x, *y), (x + w, y + h)],
                        Figure::Dot { x, y, .. } | Figure::Text { x, y, .. } => vec![(*x, *y)],
                    };
                    for (x, y) in pts {
                        assert!(
                            (-0.6..=W + 0.6).contains(&x) && (-0.6..=H + 0.6).contains(&y),
                            "{name} {variant:?} {feed:?} at {now}: ({x}, {y})"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn the_contour_never_flashes_more_than_three_times_a_second() {
    for (name, samples) in streams() {
        let trace = trace_of(&samples);
        for (variant, feed) in LOOKS {
            let (most, tile) = worst_flashes(&samples, |now| fed(&trace, variant, feed, now));
            assert!(
                most <= 3,
                "{name} {variant:?} {feed:?}: {most} flashes a second in tile {tile}"
            );
        }
    }
}

#[test]
fn a_painter_that_follows_the_level_flashes_and_the_count_sees_it() {
    let samples = fixtures::strobe(6.0, 3.0);
    let trace = trace_of(&samples);
    let ink = rgb(0xff7a3d);
    let (most, _) = worst_flashes(&samples, |now| {
        let level = trace.seen(now).map_or(0.0, |p| p.level);
        vec![Figure::Rect {
            x: 0.0,
            y: 0.0,
            w: W,
            h: H,
            color: vulpine_gpui_components::look::with_alpha(ink, level),
            radius: 0.0,
        }]
    });
    assert!(most > 3, "the canary flashed only {most} times a second");
}

#[test]
fn pitch_sits_on_a_semitone_scale() {
    let frame = Trace::new(ContourTune::DEFAULT).frame(0.0);
    let (lo, hi) = ContourTune::DEFAULT.pitch;
    assert_eq!(frame.pitch_share(lo), 0.0);
    assert_eq!(frame.pitch_share(hi), 1.0);
    assert!((frame.pitch_share((lo * hi).sqrt()) - 0.5).abs() < 1e-5);
    assert_eq!(frame.pitch_share(lo / 2.0), 0.0);
    assert_eq!(frame.pitch_share(f32::NAN), 0.5);
}

#[test]
fn the_head_follows_the_level_and_dims_at_rest() {
    let samples = Fixture::Lively.samples();
    let trace = trace_of(&samples);
    assert!(
        trace.frame(0.8).head > 0.4,
        "head {}",
        trace.frame(0.8).head
    );
    let last = trace.samples().last().unwrap().t;
    let rest = trace.frame(last + ContourTune::DEFAULT.settle).head;
    assert!(rest < 0.15, "head at rest {rest}");
    assert_eq!(Trace::new(ContourTune::DEFAULT).frame(1.0).head, 0.0);
}

#[test]
fn a_frame_holds_the_span_and_splits_runs_at_unvoiced_samples() {
    let trace = trace_of(&Fixture::Lively.samples());
    let frame = trace.frame(4.0);
    let first = frame.samples.first().unwrap().s;
    assert!(frame.end - first <= ContourTune::DEFAULT.span + 0.05);
    let runs = frame.runs();
    assert!(
        runs.len() > 3,
        "the consonants split the line: {} runs",
        runs.len()
    );
    assert!(runs
        .iter()
        .flat_map(|r| r.iter())
        .all(|p| p.pitch_hz.is_some()));
}

#[test]
fn the_week_says_rates_and_ranges() {
    let week = Week::sample();
    assert_eq!(week.busiest_hour(), Some(10));
    assert_eq!(week.pace_median(), Some(148.0));
    assert!((semitones(100.0, 200.0) - 12.0).abs() < 1e-4);
    assert_eq!(semitones(0.0, 200.0), 0.0);
    assert!(week.widest_semitones() > week.range_median_semitones());
    let silent = Week {
        hours: [0.0; 24],
        pace_wpm: [0.0; 7],
        ..Week::sample()
    };
    assert_eq!(silent.busiest_hour(), None);
    assert_eq!(silent.pace_median(), None);
}

// ------------------------------------------------------------------------------------------------: the dot strip

/// The dot strip's LEDs on the board: (column, row from the top) and alpha, for the cores (bloom dots dropped).
fn leds(shapes: &[Figure]) -> Vec<((i64, i64), f32)> {
    let (_, _, ox, oy) = board_grid(&DOTS, W, H).expect("a board");
    shapes
        .iter()
        .filter_map(|s| match s {
            Figure::Dot { x, y, r, color } if (*r - DOTS.radius).abs() < 1e-4 => Some((
                (
                    ((x - ox) / DOTS.pitch - 0.5).round() as i64,
                    ((y - oy) / DOTS.pitch - 0.5).round() as i64,
                ),
                color.a,
            )),
            _ => None,
        })
        .collect()
}

/// The halo once read sparse at mid levels: a steady voice at half level must light at least 40 % of the cells its halo
/// reaches (the lit row's neighbours within the reach), and a louder one more.
#[test]
fn the_halo_is_full_at_mid_levels() {
    let share = |level: f32| {
        let samples: Vec<Sample> = (0..400)
            .map(|i| Sample::new(i as f64 * 0.01, Some(150.0), level))
            .collect();
        let trace = trace_of(&samples);
        let lit = leds(&shapes(&trace, Variant::Dots, 3.99));
        let reach = (1.0 + 4.0 * level).floor() as i64;
        let mut rows = std::collections::BTreeMap::<i64, (i64, Vec<i64>)>::new();
        for ((c, r), a) in &lit {
            let e = rows.entry(*c).or_insert((-1, Vec::new()));
            if *a >= 0.5 {
                e.0 = *r;
            } else if *a > DOTS.off + 0.01 {
                e.1.push(*r);
            }
        }
        let (mut cells, mut halo) = (0usize, 0usize);
        for (lit_row, glow) in rows.values().filter(|(row, _)| *row >= 0) {
            cells += 2 * reach as usize;
            halo += glow
                .iter()
                .filter(|r| (1..=reach).contains(&(*r - lit_row).abs()))
                .count();
        }
        assert!(cells > 0, "level {level}: no lit row");
        halo as f32 / cells as f32
    };
    let mid = share(0.5);
    assert!(
        mid >= 0.4,
        "the halo at half level lights {mid:.2} of its reach"
    );
    assert!(
        share(0.9) >= mid - 0.02,
        "the halo thins as the voice grows"
    );
    assert!(
        share(0.15) < mid,
        "a quiet voice's halo is as full as a mid one's"
    );
}

/// Fed the level only, the dot strip draws a mirrored envelope about its middle: the same LEDs above and below, and
/// nothing a pitch could move (the same levels at any pitch, or none, draw the same picture). Never a faked pitch.
#[test]
fn a_level_only_feed_draws_a_mirrored_envelope_no_pitch_moves() {
    let (_, rows, ..) = board_grid(&DOTS, W, H).expect("a board");
    for (name, samples) in streams() {
        let trace = trace_of(&samples);
        let flat: Vec<Sample> = samples
            .iter()
            .map(|s| Sample::new(s.t, s.pitch_hz.map(|_| 400.0), s.level))
            .collect();
        let none: Vec<Sample> = samples
            .iter()
            .map(|s| Sample::new(s.t, None, s.level))
            .collect();
        let last = samples.last().map_or(0.0, |s| s.t);
        for now in [last * 0.4, last * 0.8, last + 1.0] {
            let picture = fed(&trace, Variant::Dots, Feed::LevelOnly, now);
            for other in [&flat, &none] {
                let t = trace_of(other);
                // The kept samples may differ (an unvoiced sample under the floor is dropped), so compare where both
                // keep the same samples.
                if t.samples().len() == trace.samples().len() {
                    assert_eq!(
                        picture,
                        fed(&t, Variant::Dots, Feed::LevelOnly, now),
                        "{name} at {now}: a pitch moved the level-only strip"
                    );
                }
            }
            let lit: std::collections::BTreeMap<(i64, i64), f32> = leds(&picture)
                .into_iter()
                .filter(|(_, a)| *a > DOTS.off + 0.01)
                .collect();
            for ((c, r), a) in &lit {
                let mirror = (*c, rows as i64 - 1 - r);
                let other = lit.get(&mirror).copied();
                assert!(
                    other.is_some_and(|b| (b - a).abs() < 1e-4),
                    "{name} at {now}: LED ({c}, {r}) at {a} has no mirror (got {other:?})"
                );
            }
        }
    }
}

/// While the strip moves its next step is under one column ahead, the column the edge is in holds until then, and it
/// changes at the step; at rest there is none.
#[test]
fn the_strip_steps_by_columns() {
    let (cols, ..) = board_grid(&DOTS, W, H).expect("a board");
    let dt = ContourTune::DEFAULT.span / cols as f64;
    for (name, samples) in streams() {
        let trace = trace_of(&samples);
        let Some(last) = trace.samples().last().copied() else {
            assert_eq!(trace.next_step(1.0, dt), None);
            continue;
        };
        let mut now = trace.samples()[0].t;
        let mut steps = 0;
        while now < last.t + ContourTune::DEFAULT.settle + 1.0 {
            match trace.next_step(now, dt) {
                Some(at) => {
                    assert!(
                        at > now && at <= now + dt + 1e-9,
                        "{name}: a step at {at} after {now}"
                    );
                    let column = |t: f64| (trace.frame(t).end / dt).floor();
                    assert_eq!(
                        column(now),
                        column(at - 1e-6),
                        "{name}: the column moved before its step"
                    );
                    if at < trace.settles_at(now).unwrap_or(f64::INFINITY) {
                        assert_eq!(
                            column(at + 1e-6),
                            column(now) + 1.0,
                            "{name}: the step at {at} moved no column"
                        );
                    }
                    steps += 1;
                    now = at + 1e-6;
                }
                None => {
                    assert!(!trace.moving(now), "{name}: moving at {now} with no step");
                    now = trace.next_after(now).unwrap_or(f64::INFINITY);
                }
            }
        }
        assert!(steps > 0 || trace.is_empty(), "{name}: never stepped");
        assert_eq!(
            trace.next_step(last.t + ContourTune::DEFAULT.settle + 0.1, dt),
            None
        );
        assert_eq!(trace.next_step(last.t, 0.0), None);
    }
}

// ------------------------------------------------------------------------------------------------: shaped as speech

/// A meter's readings through `spec` (its scale, its clock) as a level-only trace, drawn at the end of the readings
/// plus `after` s in `spec`'s box: the shapes.
fn strip_picture(spec: &StripSpec, readings: &[(f64, f32)], after: f64) -> Vec<Figure> {
    let mut trace = Trace::new(spec.tune);
    for (t, raw) in readings {
        trace.push(Sample::new(*t, None, spec.scale.level(*raw)));
    }
    let end = readings.last().map_or(0.0, |r| r.0) + after;
    let (w, h) = spec.size;
    ContourChart::new(
        trace.frame(end),
        Variant::Dots,
        Variant::Dots.default_ink(),
        ground(),
    )
    .with_feed(Feed::LevelOnly)
    .with_dots(spec.dots)
    .with_level(spec.look)
    .shapes(PaintMode::Flat, w, h)
}

/// Each column's lit LEDs (cores lit over the unlit alpha), left to right.
fn lit_heights(spec: &StripSpec, shapes: &[Figure]) -> Vec<usize> {
    let (w, h) = spec.size;
    let (cols, _, ox, _) = board_grid(&spec.dots, w, h).expect("a board");
    let mut heights = vec![0usize; cols as usize];
    for s in shapes {
        if let Figure::Dot { x, r, color, .. } = s
            && (*r - spec.dots.radius).abs() < 1e-4
            && color.a > spec.dots.off + 0.01
        {
            let c = ((x - ox) / spec.dots.pitch - 0.5).round() as usize;
            if let Some(n) = heights.get_mut(c) {
                *n += 1;
            }
        }
    }
    heights
}

/// The speech in a strip's columns: the longest run of dark columns between the first and the last lit one (a pause)
/// and how many different heights the lit columns have.
fn speech_shape(heights: &[usize]) -> (usize, usize) {
    let lit: Vec<usize> = (0..heights.len()).filter(|&c| heights[c] > 0).collect();
    let (Some(&first), Some(&last)) = (lit.first(), lit.last()) else {
        return (0, 0);
    };
    let mut pause = 0;
    let mut run = 0;
    for &n in &heights[first..=last] {
        run = if n == 0 { run + 1 } else { 0 };
        pause = pause.max(run);
    }
    let distinct: std::collections::BTreeSet<usize> = lit.iter().map(|&c| heights[c]).collect();
    (pause, distinct.len())
}

/// The conversation window's strip draws a synthetic sentence (three syllables, a 0.45 s pause, two syllables, then
/// four more) as speech: the pause is dark for at least three columns and the lit columns stand at four heights or
/// more.
#[test]
fn a_spoken_sentence_reads_as_speech() {
    let heights = lit_heights(&STRIP, &strip_picture(&STRIP, &fixtures::sentence(), 0.1));
    let (pause, distinct) = speech_shape(&heights);
    assert!(
        pause >= 3 && distinct >= 4,
        "the sentence: a pause of {pause} dark columns, {distinct} heights; columns {heights:?}"
    );
}

/// The check can fail: a steady tone (one level held) has no pause and one height.
#[test]
fn a_held_tone_fails_the_speech_check() {
    let tone: Vec<(f64, f32)> = (0..90)
        .map(|i| (i as f64 * fixtures::METER_HOP, 0.3))
        .collect();
    let heights = lit_heights(&STRIP, &strip_picture(&STRIP, &tone, 0.1));
    let (pause, distinct) = speech_shape(&heights);
    assert!(
        pause < 3 && distinct < 4,
        "a held tone read as speech: {heights:?}"
    );
}

/// A normal voice sits mid-scale and only a shout fills it; a quiet room is nothing.
#[test]
fn the_meter_scale_is_compressive() {
    let s = STRIP.scale;
    assert_eq!(s.level(0.02), 0.0, "a quiet room");
    assert_eq!(s.level(f32::NAN), 0.0);
    let (low, high) = (s.level(0.1), s.level(0.22));
    assert!(
        (0.2..=0.8).contains(&low) && (0.2..=0.8).contains(&high),
        "a voice is mid-scale: {low} .. {high}"
    );
    assert!(s.level(0.45) >= 0.99, "a shout fills it");
    assert!(s.level(0.1) < s.level(0.22), "louder is taller");
}

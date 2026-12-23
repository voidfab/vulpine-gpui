//! The height lines' four rules (each vertex where the field crosses its level; every line closed or ending on the
//! border, and no two levels crossing; the sixteen cells and both saddles against a fixture; the build's and the live
//! level's time) and the ladder's heavy lines and where their heights are written.

use std::collections::HashMap;

use super::*;

/// A test field: (name, w, h, values, cell, levels).
type Field = (&'static str, usize, usize, Vec<f32>, f64, Vec<f32>);
/// A grid edge: the two samples' grid indices and how far along.
type EdgeAt = ((usize, usize), (usize, usize), f64);
/// Segments filed by the cell they lie in: (level, from, to).
type ByCell = HashMap<(i64, i64), Vec<(f32, P2, P2)>>;

/// A smooth field: hills and hollows, a few saddles.
fn smooth(w: usize, h: usize) -> Vec<f32> {
    (0..w * h)
        .map(|k| {
            let (x, y) = ((k % w) as f64, (k / w) as f64);
            ((x * 0.11).sin() * (y * 0.07).cos() + 0.5 * ((x + y) * 0.05).sin()) as f32
        })
        .collect()
}

/// Seeded white noise in 0..1: saddles everywhere.
fn noisy(w: usize, h: usize, seed: u64) -> Vec<f32> {
    (0..w * h)
        .map(|k| {
            let mut z = (k as u64 ^ seed.wrapping_mul(0x9e37_79b9_7f4a_7c15))
                .wrapping_add(0x9e37_79b9_7f4a_7c15);
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
        })
        .collect()
}

/// A checkerboard of 0 and 1: every inner cell a saddle.
fn checker(w: usize, h: usize) -> Vec<f32> {
    (0..w * h).map(|k| ((k % w + k / w) % 2) as f32).collect()
}

/// A cone: concentric rings, highest at the middle.
fn cone(w: usize, h: usize) -> Vec<f32> {
    let (cx, cy) = ((w - 1) as f64 * 0.5, (h - 1) as f64 * 0.5);
    (0..w * h)
        .map(|k| {
            let (x, y) = ((k % w) as f64 - cx, (k / w) as f64 - cy);
            (1.0 - (x * x + y * y).sqrt() / cx) as f32
        })
        .collect()
}

/// The fields every rule is checked on: (name, w, h, values, cell, levels).
fn fields() -> Vec<Field> {
    vec![
        (
            "smooth",
            96,
            64,
            smooth(96, 64),
            2.5,
            vec![-1.0, -0.6, -0.2, 0.0, 0.3, 0.7, 1.1],
        ),
        (
            "noisy",
            40,
            30,
            noisy(40, 30, 7),
            1.0,
            vec![0.1, 0.25, 0.5, 0.75, 0.9],
        ),
        ("checker", 9, 7, checker(9, 7), 3.0, vec![0.2, 0.5, 0.8]),
        (
            "cone",
            33,
            33,
            cone(33, 33),
            1.0,
            vec![0.1, 0.3, 0.5, 0.7, 0.9],
        ),
    ]
}

/// The edge a vertex sits on: the two samples' grid indices and how far along, or `None` off every edge.
fn on_edge(g: &HeightGrid, p: P2) -> Option<EdgeAt> {
    let (fx, fy) = (p[0] / g.cell, p[1] / g.cell);
    let near = |v: f64| (v - v.round()).abs() < 1e-9;
    if near(fy) {
        let j = fy.round() as usize;
        let i = (fx.floor() as usize).min(g.w - 2);
        Some(((i, j), (i + 1, j), fx - i as f64))
    } else if near(fx) {
        let i = fx.round() as usize;
        let j = (fy.floor() as usize).min(g.h - 2);
        Some(((i, j), (i, j + 1), fy - j as f64))
    } else {
        None
    }
}

/// Whether the grid sample at `p` (a vertex on a grid corner) equals the level and a neighbor lies above it: the
/// field crosses the level there, at the corner itself.
fn corner_crossing(g: &HeightGrid, p: P2, level: f32) -> bool {
    let (fx, fy) = (p[0] / g.cell, p[1] / g.cell);
    if (fx - fx.round()).abs() > 1e-9 || (fy - fy.round()).abs() > 1e-9 {
        return false;
    }
    let (i, j) = (fx.round() as i64, fy.round() as i64);
    let at = |i: i64, j: i64| {
        (i >= 0 && j >= 0 && (i as usize) < g.w && (j as usize) < g.h)
            .then(|| g.at(i as usize, j as usize))
    };
    at(i, j).is_some_and(|v| (v - level).abs() < 1e-4)
        && [(1, 0), (-1, 0), (0, 1), (0, -1)]
            .iter()
            .any(|(di, dj)| at(i + di, j + dj).is_some_and(|v| v > level))
}

/// (1) Every vertex of every line lies on a cell edge, at the place the field (read linearly along the edge) equals
/// the line's level, within 0.0001; the edge's two samples lie either side of the level.
#[test]
fn every_vertex_lies_where_the_field_crosses_its_level() {
    let mut checked = 0;
    for (name, w, h, values, cell, levels) in fields() {
        let g = HeightGrid::new(w, h, &values, cell).expect("a grid");
        for level in levels {
            let lines = trace(&g, level);
            for l in &lines {
                assert_eq!(l.level, level);
                for p in &l.points {
                    if corner_crossing(&g, *p, level) {
                        checked += 1;
                        continue;
                    }
                    let ((i0, j0), (i1, j1), t) = on_edge(&g, *p)
                        .unwrap_or_else(|| panic!("{name} level {level}: {p:?} on no cell edge"));
                    assert!((0.0..=1.0).contains(&t), "{name}: {p:?} past its edge");
                    let (a, b) = (f64::from(g.at(i0, j0)), f64::from(g.at(i1, j1)));
                    let v = a + (b - a) * t;
                    assert!(
                        (v - f64::from(level)).abs() < 1e-4,
                        "{name} level {level}: the field is {v} at {p:?}"
                    );
                    let (lo, hi) = (a.min(b), a.max(b));
                    assert!(
                        lo <= f64::from(level) && f64::from(level) < hi,
                        "{name} level {level}: {p:?}'s edge runs {a}..{b}, which does not cross it"
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 2000, "{checked} vertices checked");
}

fn cross(o: P2, a: P2, b: P2) -> f64 {
    (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
}

/// Whether segments ab and cd cross at a point inside both (touching ends do not count).
fn crosses(a: P2, b: P2, c: P2, d: P2) -> bool {
    let (d1, d2) = (cross(a, b, c), cross(a, b, d));
    let (d3, d4) = (cross(c, d, a), cross(c, d, b));
    d1 * d2 < -1e-18 && d3 * d4 < -1e-18
}

/// (2) Every line is closed (its last point is its first) or ends on the grid's border at both ends; the lines use
/// every crossed edge exactly once (nothing left unstitched); and no line of one level crosses a line of another (nor
/// of its own).
#[test]
fn every_line_closes_or_ends_on_the_border_and_no_two_cross() {
    let mut pairs = 0usize;
    for (name, w, h, values, cell, levels) in fields() {
        let g = HeightGrid::new(w, h, &values, cell).expect("a grid");
        let ext = g.extent();
        let border = |p: P2| {
            p[0].abs() < 1e-9
                || p[1].abs() < 1e-9
                || (p[0] - ext[0]).abs() < 1e-9
                || (p[1] - ext[1]).abs() < 1e-9
        };
        // the segments of every level, filed by the cell they lie in
        let mut by_cell: ByCell = HashMap::new();
        for &level in &levels {
            let lines = trace(&g, level);
            let mut vertices = 0;
            for l in &lines {
                assert!(
                    l.points.len() >= 2,
                    "{name} level {level}: a line of one point"
                );
                let (first, last) = (l.points[0], l.points[l.points.len() - 1]);
                if l.closed {
                    assert_eq!(
                        first, last,
                        "{name} level {level}: a closed line ends where it began"
                    );
                    assert!(
                        l.points.len() >= 4,
                        "{name}: a ring of {} points",
                        l.points.len()
                    );
                    vertices += l.points.len() - 1;
                } else {
                    assert!(
                        border(first) && border(last),
                        "{name} level {level}: an open line from {first:?} to {last:?} stops inside the grid"
                    );
                    vertices += l.points.len();
                }
                for s in l.points.windows(2) {
                    let mid = [(s[0][0] + s[1][0]) * 0.5, (s[0][1] + s[1][1]) * 0.5];
                    let key = (
                        (mid[0] / cell).floor() as i64,
                        (mid[1] / cell).floor() as i64,
                    );
                    by_cell.entry(key).or_default().push((level, s[0], s[1]));
                }
            }
            // every edge whose two samples lie either side of the level carries exactly one vertex
            let mut crossed = 0;
            for j in 0..h {
                for i in 0..w {
                    let a = g.at(i, j) > level;
                    if i + 1 < w && a != (g.at(i + 1, j) > level) {
                        crossed += 1;
                    }
                    if j + 1 < h && a != (g.at(i, j + 1) > level) {
                        crossed += 1;
                    }
                }
            }
            assert_eq!(
                vertices, crossed,
                "{name} level {level}: vertices and crossed edges"
            );
        }
        for segs in by_cell.values() {
            for (x, a) in segs.iter().enumerate() {
                for b in &segs[x + 1..] {
                    pairs += 1;
                    assert!(
                        !crosses(a.1, a.2, b.1, b.2),
                        "{name}: level {} crosses level {} at {:?}-{:?} / {:?}-{:?}",
                        a.0,
                        b.0,
                        a.1,
                        a.2,
                        b.1,
                        b.2
                    );
                }
            }
        }
    }
    assert!(pairs > 1000, "{pairs} segment pairs compared");
}

/// One cell's corners: top left, top right, bottom right, bottom left.
fn one_cell(corners: [f32; 4]) -> Vec<Isoline> {
    let values = [corners[0], corners[1], corners[3], corners[2]];
    let g = HeightGrid::new(2, 2, &values, 1.0).expect("one cell");
    trace(&g, 0.5)
}

/// The side of the cell a vertex sits on.
fn side(p: P2) -> char {
    match p {
        [_, y] if y.abs() < 1e-9 => 'T',
        [x, _] if (x - 1.0).abs() < 1e-9 => 'R',
        [_, y] if (y - 1.0).abs() < 1e-9 => 'B',
        _ => 'L',
    }
}

/// (3) All sixteen cases of one cell (bit 1 top left, 2 top right, 4 bottom right, 8 bottom left above the level),
/// and both saddles with their middle above and below the level, give the fixture's pieces, each running with the
/// higher corners on its right.
#[test]
fn all_sixteen_cells_and_both_saddles_match_the_fixture() {
    // (case, middle above the level, pieces as from-side to-side)
    let fixture: [(u8, bool, &[&str]); 18] = [
        (0, false, &[]),
        (1, false, &["TL"]),
        (2, false, &["RT"]),
        (3, false, &["RL"]),
        (4, false, &["BR"]),
        (5, true, &["BL", "TR"]),
        (5, false, &["BR", "TL"]),
        (6, false, &["BT"]),
        (7, false, &["BL"]),
        (8, false, &["LB"]),
        (9, false, &["TB"]),
        (10, true, &["LT", "RB"]),
        (10, false, &["LB", "RT"]),
        (11, false, &["RB"]),
        (12, false, &["LR"]),
        (13, false, &["TR"]),
        (14, false, &["LT"]),
        (15, false, &[]),
    ];
    for (case, middle_high, want) in fixture {
        // a saddle's middle is the corners' mean: high corners at 1, the low ones at 0.2 (mean 0.6) or 0 (mean 0.5,
        // not above the level)
        let low = if middle_high { 0.2 } else { 0.0 };
        let corners: [f32; 4] =
            std::array::from_fn(|k| if case & (1 << k) != 0 { 1.0 } else { low });
        let lines = one_cell(corners);
        let mut got: Vec<String> = lines
            .iter()
            .map(|l| {
                assert!(
                    !l.closed,
                    "case {case}: a piece of one cell runs border to border"
                );
                assert_eq!(l.points.len(), 2, "case {case}: one piece, two points");
                [side(l.points[0]), side(l.points[1])].iter().collect()
            })
            .collect();
        got.sort();
        assert_eq!(got, want, "case {case} (middle above: {middle_high})");
    }
}

/// The host and its load, for the timing lines.
fn host() -> String {
    let read = |k: &str| {
        std::process::Command::new("/usr/sbin/sysctl")
            .args(["-n", k])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    };
    format!("{} load {}", read("hw.model"), read("vm.loadavg"))
}

fn percentile(v: &mut [f64], q: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * q).round() as usize]
}

/// (4) A 128 by 128 field at 12 levels builds under 4 ms (median of 60 builds) and one live level traces under
/// 0.3 ms (median of 300); release builds, the host and its load printed.
#[test]
fn a_ladder_builds_under_4_ms_and_a_live_level_under_0_3_ms() {
    let (w, h) = (128, 128);
    let values: Vec<f32> = (0..w * h)
        .map(|k| {
            let (x, y) = ((k % w) as f64, (k / w) as f64);
            ((x * 0.09).sin() * (y * 0.06).cos()
                + 0.35 * ((x - y) * 0.13).sin()
                + 0.2 * ((x * y) * 0.002).cos()) as f32
        })
        .collect();
    let g = HeightGrid::new(w, h, &values, 4.0).expect("a grid");
    let (lo, hi) = g.range();
    let ladder = LevelLadder {
        base: lo,
        step: (hi - lo) / 12.5,
        heavy_every: 5,
    };
    let mut builds: Vec<f64> = (0..60)
        .map(|_| {
            let t0 = std::time::Instant::now();
            let set = LevelSet::build(&g, &ladder);
            std::hint::black_box(&set);
            t0.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    let set = LevelSet::build(&g, &ladder);
    assert_eq!(set.levels.len(), 12, "twelve levels inside the range");
    let mid = set.levels[6].value;
    let mut live: Vec<f64> = (0..300)
        .map(|k| {
            let level = mid + (k % 7) as f32 * 1e-3;
            let t0 = std::time::Instant::now();
            let lines = trace(&g, level);
            std::hint::black_box(&lines);
            t0.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    let (b50, b95) = (percentile(&mut builds, 0.5), percentile(&mut builds, 0.95));
    let (l50, l95) = (percentile(&mut live, 0.5), percentile(&mut live, 0.95));
    println!(
        "isolines 128x128: 12 levels build median {b50:.3} ms p95 {b95:.3} ms (n 60); one level median {l50:.4} ms \
         p95 {l95:.4} ms (n 300); {} lines; {}",
        set.lines.len(),
        host()
    );
    assert!(!set.lines.is_empty());
    if !cfg!(debug_assertions) {
        assert!(b50 < 4.0, "12 levels: median {b50} ms");
        assert!(l50 < 0.3, "one level: median {l50} ms");
    }
}

/// The ladder: the rungs strictly inside the field's range, every fifth heavy, each traced once and the same as a
/// live trace of its level.
#[test]
fn the_ladder_marks_every_fifth_level_heavy_and_keeps_each_trace() {
    let values = cone(41, 41);
    let g = HeightGrid::new(41, 41, &values, 2.0).expect("a grid");
    let ladder = LevelLadder {
        base: 0.0,
        step: 0.05,
        heavy_every: 5,
    };
    let set = LevelSet::build(&g, &ladder);
    let rungs: Vec<i64> = set.levels.iter().map(|l| l.rung).collect();
    let (lo, hi) = g.range();
    let want: Vec<i64> = ladder.rungs(lo, hi).collect();
    assert_eq!(rungs, want);
    assert!(rungs.len() >= 15, "{} rungs", rungs.len());
    for l in &set.levels {
        assert!(lo < l.value && l.value < hi);
        assert_eq!(l.heavy, l.rung % 5 == 0, "rung {}", l.rung);
        assert_eq!(l.value, ladder.level(l.rung));
    }
    for (k, level) in set.levels.iter().enumerate() {
        let kept: Vec<&Isoline> = set
            .lines
            .iter()
            .filter(|s| s.level == k as u32)
            .map(|s| &s.line)
            .collect();
        let fresh = trace(&g, level.value);
        assert_eq!(kept, fresh.iter().collect::<Vec<_>>(), "level {k}");
    }
    let order: Vec<u32> = set.lines.iter().map(|s| s.level).collect();
    assert!(order.windows(2).all(|w| w[0] <= w[1]), "lowest first");
}

/// A set built between two heights (a map's land above its sea) holds those levels only, each line the whole set's.
#[test]
fn a_set_built_between_two_heights_keeps_only_their_levels() {
    let values: Vec<f32> = cone(41, 41).iter().map(|v| v - 0.3).collect();
    let g = HeightGrid::new(41, 41, &values, 2.0).expect("a grid");
    let ladder = LevelLadder {
        base: 0.0,
        step: 0.05,
        heavy_every: 5,
    };
    let whole = LevelSet::build(&g, &ladder);
    let land = LevelSet::build_between(&g, &ladder, 0.0, f32::INFINITY);
    assert!(
        whole.levels.iter().any(|l| l.value <= 0.0),
        "the field runs below 0"
    );
    let above: Vec<&IsoLevel> = whole.levels.iter().filter(|l| l.value > 0.0).collect();
    assert_eq!(land.levels.iter().collect::<Vec<_>>(), above);
    let first = whole.levels.len() - above.len();
    let kept: Vec<(u32, &Isoline)> = whole
        .lines
        .iter()
        .filter(|s| s.level as usize >= first)
        .map(|s| (s.level - first as u32, &s.line))
        .collect();
    let built: Vec<(u32, &Isoline)> = land.lines.iter().map(|s| (s.level, &s.line)).collect();
    assert_eq!(built, kept);
    let none = LevelSet::build_between(&g, &ladder, 2.0, 3.0);
    assert!(
        none.levels.is_empty() && none.lines.is_empty(),
        "nothing above the field"
    );
}

/// The distance from `p` to the polyline.
fn off_line(points: &[P2], p: P2) -> f64 {
    points
        .windows(2)
        .map(|s| {
            let (a, b) = (s[0], s[1]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = (dx * dx + dy * dy).max(1e-18);
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
            dist(p, [a[0] + dx * t, a[1] + dy * t])
        })
        .fold(f64::INFINITY, f64::min)
}

/// A height is written on the straightest stretch: on a line straight for 200 units and zigzag for the next 200, the
/// spot is on the straight half, the text runs along it upright, and uphill is on the line's right.
#[test]
fn a_height_is_written_where_the_line_is_straightest() {
    // running right to left along y = 50, then zigzagging on: the higher ground on its right is up the screen
    let mut points: Vec<P2> = (0..=20)
        .map(|k| [400.0 - 10.0 * f64::from(k), 50.0])
        .collect();
    points.extend((1..=20).map(|k| {
        [
            200.0 - 10.0 * f64::from(k),
            if k % 2 == 1 { 62.0 } else { 50.0 },
        ]
    }));
    let rule = LabelRule {
        span: 60.0,
        spacing: 1000.0,
        ..LabelRule::default()
    };
    let spots = place_along(&points, false, &rule);
    assert_eq!(spots.len(), 1, "{spots:?}");
    let s = spots[0];
    assert!(
        s.at[0] > 200.0 + 30.0 && s.at[0] < 400.0 - 30.0,
        "on the straight half: {:?}",
        s.at
    );
    assert!(off_line(&points, s.at) < 1e-9, "on the line");
    assert!(s.straightness > 0.99, "{}", s.straightness);
    assert!(
        s.angle.abs() < 1e-6,
        "the text runs along it, upright: {}",
        s.angle
    );
    assert!(
        s.uphill[1] < -0.99,
        "uphill is up the screen: {:?}",
        s.uphill
    );
    // a line too short or too bent for the text carries none
    let short = [[0.0, 0.0], [30.0, 0.0]];
    assert!(place_along(&short, false, &rule).is_empty());
    let zig: Vec<P2> = (0..40)
        .map(|k| [5.0 * f64::from(k), if k % 2 == 0 { 0.0 } else { 9.0 }])
        .collect();
    assert!(place_along(&zig, false, &rule).is_empty());
}

/// On a cone's rings, heights are written on the heavy lines only, on their lines, apart from each other, upright,
/// and facing uphill toward the top.
#[test]
fn heights_sit_on_heavy_lines_apart_and_facing_uphill() {
    let values = cone(81, 81);
    let g = HeightGrid::new(81, 81, &values, 5.0).expect("a grid");
    let ladder = LevelLadder {
        base: 0.0,
        step: 0.04,
        heavy_every: 5,
    };
    let set = LevelSet::build(&g, &ladder);
    let rule = LabelRule {
        span: 30.0,
        spacing: 150.0,
        clear: 50.0,
        min_straightness: 0.9,
        max_per_line: 3,
    };
    let anchors = set.anchors(&rule);
    assert!(anchors.len() >= 4, "{} anchors", anchors.len());
    let top = [200.0, 200.0];
    let mut per_line: HashMap<u32, usize> = HashMap::new();
    for (x, a) in anchors.iter().enumerate() {
        let line = &set.lines[a.line as usize];
        assert_eq!(line.level, a.level);
        assert!(
            set.levels[a.level as usize].heavy,
            "anchor {x} on a light line"
        );
        assert!(
            off_line(&line.line.points, a.spot.at) < 1e-6,
            "anchor {x} off its line"
        );
        assert!(
            a.spot.angle > -std::f32::consts::FRAC_PI_2 - 1e-6
                && a.spot.angle <= std::f32::consts::FRAC_PI_2 + 1e-6,
            "upright: {}",
            a.spot.angle
        );
        let to_top = [top[0] - a.spot.at[0], top[1] - a.spot.at[1]];
        let d = f64::from(a.spot.uphill[0]) * to_top[0] + f64::from(a.spot.uphill[1]) * to_top[1];
        assert!(
            d > 0.0,
            "anchor {x}: uphill {:?} points away from the top",
            a.spot.uphill
        );
        for b in &anchors[x + 1..] {
            assert!(
                dist(a.spot.at, b.spot.at) >= rule.clear,
                "two anchors closer than {}",
                rule.clear
            );
        }
        *per_line.entry(a.line).or_default() += 1;
    }
    assert!(per_line.values().all(|n| *n <= rule.max_per_line));
}

/// The island's terrain cuts its contours through `trace` (one marching squares in the library).
#[test]
fn the_island_terrain_cuts_through_trace() {
    let island = crate::map_view::island::Island::generate(23);
    let t = &island.height;
    let g = HeightGrid::new(t.nx, t.ny, &t.h, t.cell).expect("the island's grid");
    for level in [0.0, 0.35, 0.6] {
        let want: Vec<Vec<P2>> = trace(&g, level).into_iter().map(|l| l.points).collect();
        assert!(!want.is_empty());
        assert_eq!(t.contours(level), want, "level {level}");
    }
}

/// Runs `what` on a thread of its own: a loop that never ends fails the test instead of holding it.
fn within<T: Send + 'static>(what: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(what());
    });
    rx.recv_timeout(std::time::Duration::from_secs(10))
        .expect("it returned")
}

#[test]
fn a_ladder_too_fine_for_its_heights_has_no_rungs_and_a_fine_one_is_capped() {
    let rungs = |base: f32, step: f32, lo: f32, hi: f32| {
        within(move || {
            LevelLadder {
                base,
                step,
                heavy_every: 5,
            }
            .rungs(lo, hi)
        })
    };
    // a step the numbers cannot hold: base + k steps is the base
    assert!(rungs(1e30, 1.0, 0.0, 2e30).is_empty());
    assert!(rungs(0.0, 1.0, 1e30, 2e30).is_empty());
    assert!(rungs(0.0, f32::MIN_POSITIVE, 1.0, 2.0).is_empty());
    assert!(rungs(f32::NAN, 1.0, 0.0, 9.0).is_empty());
    let fine = rungs(0.0, 1e-4, 0.0, 1000.0);
    assert_eq!((*fine.start(), fine.count()), (1, 10_000));
    // an ordinary ladder is as it was
    assert_eq!(rungs(0.0, 0.1, 0.0, 1.0), 1..=9);
    assert_eq!(rungs(5.0, 10.0, -20.0, 30.0), -2..=2);
}

#[test]
fn a_grid_built_by_hand_that_does_not_add_up_traces_nothing() {
    let values = [0.0, 1.0, 2.0];
    for (w, h) in [(0, 0), (1, 3), (3, 1), (2, 2), (usize::MAX, 2)] {
        let g = HeightGrid {
            w,
            h,
            values: &values,
            cell: 1.0,
        };
        assert!(trace(&g, 0.5).is_empty(), "{w} x {h}");
        assert_eq!(g.sample([0.0, 0.0]), None, "{w} x {h}");
        let _ = g.extent();
    }
}

/// A line that runs to infinity carries no height, and a text far smaller than its line is still placed in good time.
#[test]
fn labels_along_a_line_without_end_are_none() {
    let ends = |points: Vec<P2>, span: f64| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let rule = LabelRule {
                span,
                ..LabelRule::default()
            };
            let _ = tx.send(place_along(&points, false, &rule).len());
        });
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .expect("the search ends")
    };
    assert_eq!(ends(vec![[0.0, 0.0], [f64::INFINITY, 0.0]], 40.0), 0);
    assert!(ends(vec![[0.0, 0.0], [1000.0, 0.0]], 1e-6) > 0);
    assert_eq!(ends(vec![[0.0, 0.0], [1000.0, 0.0]], f64::NAN), 0);
}

#[test]
fn a_rung_settles_in_as_many_moves_as_it_may_take() {
    assert_eq!(nudge(0, 1, |k| k < 64), Some(64));
    assert_eq!(nudge(0, 1, |k| k < 65), None);
}

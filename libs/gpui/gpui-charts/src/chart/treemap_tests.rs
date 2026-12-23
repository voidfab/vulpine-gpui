use super::*;
use vulpine_gpui_components::theme::rgb;

/// The paper's own example: 24 units of area, seven values, a 6 x 4 box.
const PAPER: [f32; 7] = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];

/// Memory-shaped value sets (MB): a few big holders, a long tail, one dominant; the shapes a map of a machine takes.
fn fixtures() -> Vec<Vec<f32>> {
    vec![
        PAPER.to_vec(),
        vec![
            4100.0, 2600.0, 1800.0, 1200.0, 950.0, 600.0, 410.0, 250.0, 120.0, 60.0,
        ],
        vec![9000.0, 300.0, 280.0, 250.0, 90.0, 40.0, 40.0, 12.0],
        vec![500.0; 12],
        (1..=16).map(|i| 1600.0 / i as f32).collect(),
        vec![7.0, 5.0, 5.0, 3.0, 3.0, 3.0, 2.0, 2.0, 1.0],
    ]
}

fn overlap(a: Rect, b: Rect) -> f32 {
    let w = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let h = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    w.max(0.0) * h.max(0.0)
}

/// The worst aspect ratio of one slice-and-dice layout: the baseline the squarified one must beat.
fn slice_and_dice(values: &[f32], w: f32, h: f32) -> Vec<Rect> {
    let total: f32 = values.iter().sum();
    let mut x = 0.0;
    values
        .iter()
        .map(|v| {
            let cw = w * v / total;
            let r = Rect {
                x,
                y: 0.0,
                w: cw,
                h,
            };
            x += cw;
            r
        })
        .collect()
}

#[test]
fn the_papers_example_is_laid_the_papers_way() {
    let (rects, rows) = squarify_rows(&PAPER, 6.0, 4.0);
    // The first column holds the two 6s, 3 wide and 2 tall each (aspect 1.5); the rest follow the same rule.
    assert_eq!(
        rects[0],
        Rect {
            x: 0.0,
            y: 0.0,
            w: 3.0,
            h: 2.0
        }
    );
    assert_eq!(
        rects[1],
        Rect {
            x: 0.0,
            y: 2.0,
            w: 3.0,
            h: 2.0
        }
    );
    assert_eq!(rows[0].items, vec![0, 1]);
    for (r, v) in rects.iter().zip(PAPER) {
        assert!((r.area() - v).abs() < 1e-4, "{r:?} for {v}");
    }
}

#[test]
fn every_row_keeps_the_papers_bound_and_the_tiles_tile_the_box() {
    for (n, values) in fixtures().into_iter().enumerate() {
        for (w, h) in [(300.0, 200.0), (200.0, 300.0), (640.0, 96.0), (96.0, 96.0)] {
            let (rects, rows) = squarify_rows(&values, w, h);
            // The paper's rule: a value joins a row only while the row's worst ratio does not get worse, so no
            // row is ever worse than its first value alone.
            for row in &rows {
                assert!(
                    row.worst <= row.first_worst + 1e-3,
                    "fixture {n} in {w}x{h}: row {row:?}"
                );
            }
            let total: f32 = values.iter().sum();
            let mut area = 0.0;
            for (i, (r, v)) in rects.iter().zip(&values).enumerate() {
                let want = v / total * w * h;
                assert!(
                    (r.area() - want).abs() <= want * 1e-3 + 1e-3,
                    "fixture {n} {w}x{h}: tile {i} has {} for {want}",
                    r.area()
                );
                assert!(
                    r.x >= -1e-3 && r.y >= -1e-3 && r.x + r.w <= w + 1e-2 && r.y + r.h <= h + 1e-2,
                    "fixture {n} {w}x{h}: tile {i} {r:?} outside the box"
                );
                area += r.area();
                for (j, q) in rects.iter().enumerate().skip(i + 1) {
                    assert!(
                        overlap(*r, *q) < want * 1e-3 + 1e-2,
                        "fixture {n}: {i} and {j} overlap"
                    );
                }
            }
            assert!(
                (area - w * h).abs() < w * h * 1e-3,
                "fixture {n}: {area} of {}",
                w * h
            );
        }
    }
}

#[test]
fn squarified_tiles_are_squarer_than_slicing_and_stay_within_a_bound() {
    for (n, values) in fixtures().into_iter().enumerate() {
        let (w, h) = (300.0, 200.0);
        let worst = |rs: &[Rect]| rs.iter().map(Rect::aspect).fold(0.0_f32, f32::max);
        let mean = |rs: &[Rect]| rs.iter().map(Rect::aspect).sum::<f32>() / rs.len() as f32;
        let squared = squarify(&values, w, h);
        let sliced = slice_and_dice(&values, w, h);
        assert!(
            mean(&squared) <= mean(&sliced),
            "fixture {n}: {} against {}",
            mean(&squared),
            mean(&sliced)
        );
        // A bound the fixtures meet (the paper's example peaks at 2.78): no sliver in a memory map.
        assert!(
            worst(&squared) <= 6.0,
            "fixture {n}: worst aspect {}",
            worst(&squared)
        );
    }
    let paper = squarify(&PAPER, 6.0, 4.0);
    assert!(paper.iter().map(Rect::aspect).fold(0.0_f32, f32::max) < 3.0);
}

#[test]
fn nothing_usable_takes_no_room_and_one_value_takes_the_box() {
    assert!(squarify(&[], 100.0, 50.0).is_empty());
    let r = squarify(&[0.0, f32::NAN, -3.0, f32::INFINITY], 100.0, 50.0);
    assert!(r.iter().all(|r| *r == Rect::default()));
    assert_eq!(
        squarify(&[5.0], 100.0, 50.0),
        vec![Rect {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 50.0
        }]
    );
    assert!(squarify(&[1.0, 2.0], 0.0, 50.0)
        .iter()
        .all(|r| *r == Rect::default()));
    let mixed = squarify(&[2.0, f32::NAN, 2.0], 80.0, 40.0);
    assert_eq!(mixed[1], Rect::default());
    assert!((mixed[0].area() + mixed[2].area() - 3200.0).abs() < 1e-2);
}

fn items(pairs: &[(&str, f32)]) -> Vec<Item> {
    pairs
        .iter()
        .map(|(k, v)| Item::new(*k, k.to_uppercase(), *v, rgb(0xff7a3d)).detail(format!("{v} MB")))
        .collect()
}

fn rect_of(tiles: &[Parcel], key: &str) -> Option<Rect> {
    tiles.iter().find(|t| t.item.key == key).map(|t| t.rect)
}

fn map(pairs: &[(&str, f32)]) -> Treemap {
    Treemap::new(items(pairs), rgb(0xffffff))
}

#[test]
fn tide_signature_follows_the_key_not_the_slot() {
    let draw = |key| Tide::new(map(&[(key, 5.)]).labels(false)).shapes(PaintMode::Flat, 240., 180.);
    let a = draw("voice");
    assert!(a.iter().any(|f| matches!(f, Figure::Line { .. })));
    assert_eq!(a, draw("voice"));
    assert_ne!(a, draw("ears"));
    let pairs = [("voice", 3.), ("ears", 2.)];
    let reversed = [pairs[1], pairs[0]];
    for mode in PaintMode::ALL {
        assert_eq!(
            Tide::new(map(&pairs)).shapes(mode, 320., 160.),
            Tide::new(map(&reversed)).shapes(mode, 320., 160.)
        );
    }
}

#[test]
fn tide_crossing_opens_space_and_lands_on_the_exact_data() {
    let a = Tide::new(map(&[("a", 3.), ("b", 1.)]));
    let b = map(&[("b", 3.), ("a", 1.)]);
    let draw = |t| Tide::new(b.clone()).from(a.sample(400., 160.), t);
    let mid = draw(0.5).shapes(PaintMode::Flat, 400., 160.);
    // The two very different sizes would both occupy the same 200pt rectangle
    // if they simply interpolated. Keep their centres distinct during the pass.
    let centres: Vec<_> = mid
        .iter()
        .filter_map(|f| match f {
            Figure::Rect { x, y, w, h, .. } if *w > 100. && *h > 80. => {
                Some((x + w / 2., y + h / 2.))
            }
            _ => None,
        })
        .collect();
    assert!(centres
        .iter()
        .any(|a| centres.iter().any(|b| (a.1 - b.1).abs() > 24.)));
    assert_eq!(
        draw(1.).shapes(PaintMode::Flat, 400., 160.),
        Tide::new(b.clone()).shapes(PaintMode::Flat, 400., 160.)
    );
}

#[test]
fn tide_redirect_keeps_the_visible_frame_even_when_an_exit_reverses() {
    let a = map(&[("a", 3.), ("b", 2.)]);
    let b = map(&[("a", 1.), ("c", 5.)]);
    let mut current = Tide::new(a.clone());
    for next in [b.clone(), a.clone(), b, a] {
        let start = current.sample(400., 200.);
        let draw = |t| Tide::new(next.clone()).from(start.clone(), t);
        assert_eq!(
            draw(0.).shapes(PaintMode::Flat, 400., 200.),
            current.shapes(PaintMode::Flat, 400., 200.)
        );
        current = draw(0.37);
        for f in current.shapes(PaintMode::Flat, 400., 200.) {
            for (x, y) in corners(&f) {
                assert!((0.0..=400.).contains(&x) && (0.0..=200.).contains(&y));
            }
        }
    }
}

#[test]
fn a_keys_tile_does_not_depend_on_the_order_the_items_arrive_in() {
    let a = items(&[
        ("gateway", 4100.0),
        ("tts", 2600.0),
        ("stt", 2600.0),
        ("glyph", 800.0),
        ("other", 300.0),
    ]);
    let mut b = a.clone();
    b.reverse();
    b.swap(1, 3);
    let (ta, tb) = (
        Treemap::new(a, rgb(0xffffff)).tiles(320.0, 180.0),
        Treemap::new(b, rgb(0xffffff)).tiles(320.0, 180.0),
    );
    assert_eq!(ta.len(), 5);
    for t in &ta {
        assert_eq!(rect_of(&tb, &t.item.key), Some(t.rect), "{}", t.item.key);
    }
    // A repeated key and an unusable value are left out.
    let mut c = items(&[("a", 3.0), ("b", 0.0), ("c", f32::NAN)]);
    c.push(Item::new("a", "again", 9.0, rgb(0)));
    let kept = Treemap::new(c, rgb(0xffffff)).tiles(100.0, 100.0);
    assert_eq!(kept.len(), 1);
    // The first item of a repeated key, by input order, is the one kept.
    assert_eq!(kept[0].item.label, "A");
}

#[test]
fn a_reflow_keeps_each_keys_tile_from_where_it_was_to_where_it_goes() {
    let before = items(&[
        ("gateway", 4100.0),
        ("tts", 2600.0),
        ("stt", 1200.0),
        ("old", 900.0),
    ]);
    let after = items(&[
        ("gateway", 3000.0),
        ("tts", 3300.0),
        ("stt", 1200.0),
        ("new", 1500.0),
    ]);
    let (w, h) = (320.0, 180.0);
    let was = Treemap::new(before.clone(), rgb(0xffffff)).tiles(w, h);
    let will = Treemap::new(after.clone(), rgb(0xffffff)).tiles(w, h);
    let at = |p: f32| {
        Treemap::new(after.clone(), rgb(0xffffff))
            .from(before.clone(), p)
            .tiles(w, h)
    };
    // At the start every old tile is where it was; at the end every new tile is where it goes and the old are gone.
    let start = at(0.0);
    for k in ["gateway", "tts", "stt", "old"] {
        assert_eq!(rect_of(&start, k), rect_of(&was, k), "start {k}");
    }
    assert_eq!(
        rect_of(&start, "new").map(|r| r.area()),
        Some(0.0),
        "a new tile starts as a point"
    );
    let end = at(1.0);
    assert_eq!(end, will, "done is the plain layout");
    assert!(rect_of(&end, "old").is_none());
    // Part way: the tiles of both sets move in a straight line, the keys are all different, and the phases say who
    // stays, who enters and who leaves.
    let mid = at(0.5);
    let keys: HashSet<&str> = mid.iter().map(|t| t.item.key.as_str()).collect();
    assert_eq!(keys.len(), mid.len(), "one tile a key");
    assert_eq!(mid.len(), 5);
    let phase = |k: &str| mid.iter().find(|t| t.item.key == k).map(|t| t.phase);
    assert_eq!(phase("tts"), Some(Phase::Staying));
    assert_eq!(phase("new"), Some(Phase::Entering));
    assert_eq!(phase("old"), Some(Phase::Leaving));
    let (a, b, m) = (
        rect_of(&was, "tts").unwrap(),
        rect_of(&will, "tts").unwrap(),
        rect_of(&mid, "tts").unwrap(),
    );
    assert!((m.x - (a.x + b.x) / 2.0).abs() < 1e-3 && (m.w - (a.w + b.w) / 2.0).abs() < 1e-3);
    let fade = |k: &str| {
        mid.iter()
            .find(|t| t.item.key == k)
            .map(|t| t.alpha)
            .unwrap()
    };
    assert!(
        (fade("new") - 0.5).abs() < 1e-6 && (fade("old") - 0.5).abs() < 1e-6 && fade("tts") == 1.0
    );
    // A tile that left shrinks into its own centre, a tile that came grows out of its own.
    let (old_then, old_now) = (rect_of(&was, "old").unwrap(), rect_of(&mid, "old").unwrap());
    assert_eq!(old_now.centre(), old_then.centre());
    assert!((old_now.w - old_then.w / 2.0).abs() < 1e-3);
}

#[test]
fn a_chart_at_rest_or_done_is_not_moving_and_a_first_paint_grows_every_tile() {
    let now = items(&[("a", 5.0), ("b", 3.0)]);
    assert!(!Treemap::new(now.clone(), rgb(0)).moving());
    assert!(!Treemap::new(now.clone(), rgb(0))
        .from(now.clone(), 1.0)
        .moving());
    assert!(Treemap::new(now.clone(), rgb(0))
        .from(Vec::new(), 0.2)
        .moving());
    let first = Treemap::new(now, rgb(0))
        .from(Vec::new(), 0.0)
        .tiles(100.0, 50.0);
    assert!(first
        .iter()
        .all(|t| t.phase == Phase::Entering && t.alpha == 0.0));
    assert_eq!(REFLOW_S, 0.5);
}

fn corners(shape: &Figure) -> Vec<(f32, f32)> {
    match shape {
        Figure::Line { points, .. } | Figure::Area { points, .. } => points.clone(),
        Figure::Rect { x, y, w, h, .. } => vec![(*x, *y), (x + w, y + h)],
        Figure::Dot { x, y, .. } | Figure::Text { x, y, .. } => vec![(*x, *y)],
    }
}

#[test]
fn it_paints_inside_its_box_in_every_look_and_nothing_where_there_is_no_room() {
    let data = items(&[
        ("gateway", 4100.0),
        ("tts", 2600.0),
        ("stt", 1200.0),
        ("glyph", 800.0),
        ("free", 6000.0),
    ]);
    let (w, h) = (360.0, 160.0);
    for look in PaintMode::ALL {
        for map in [
            Treemap::new(data.clone(), rgb(0xe8edf3)),
            Treemap::new(data.clone(), rgb(0xe8edf3))
                .from(items(&[("gateway", 100.0), ("x", 50.0)]), 0.4),
        ] {
            let shapes = map.shapes(look, w, h);
            assert!(!shapes.is_empty(), "{look:?} paints nothing");
            for shape in &shapes {
                for (x, y) in corners(shape) {
                    assert!(
                        (-0.01..=w + 0.01).contains(&x) && (-0.01..=h + 0.01).contains(&y),
                        "{look:?}: ({x}, {y}) {shape:?}"
                    );
                }
            }
            assert!(map.shapes(look, 0.0, h).is_empty() && map.shapes(look, w, -1.0).is_empty());
        }
    }
}

#[test]
fn the_big_tiles_carry_their_words_in_every_look_and_a_small_one_carries_none() {
    let data = items(&[("gateway", 4100.0), ("tiny", 3.0)]);
    for look in PaintMode::ALL {
        let text: Vec<String> = Treemap::new(data.clone(), rgb(0xe8edf3))
            .shapes(look, 360.0, 160.0)
            .into_iter()
            .filter_map(|s| match s {
                Figure::Text { text, .. } => Some(text),
                _ => None,
            })
            .collect();
        assert!(
            text.iter().any(|t| t.contains("GATEWAY")),
            "{look:?}: {text:?}"
        );
        assert!(
            !text.iter().any(|t| t.contains("TINY")),
            "{look:?}: {text:?}"
        );
    }
    let quiet =
        Treemap::new(data, rgb(0xe8edf3))
            .labels(false)
            .shapes(PaintMode::Flat, 360.0, 160.0);
    assert!(!quiet.iter().any(|s| matches!(s, Figure::Text { .. })));
}

#[test]
fn the_dither_is_denser_where_the_level_is_higher_and_the_tiles_read_in_words() {
    let hot = vec![
        Item::new("a", "A", 1.0, rgb(0xffffff)).level(0.9),
        Item::new("b", "B", 1.0, rgb(0xffffff)).level(0.1),
    ];
    let map = Treemap::new(hot, rgb(0xffffff)).labels(false);
    let shapes = map.shapes(PaintMode::Dither, 120.0, 60.0);
    let lit = |x0: f32, x1: f32| {
        shapes
            .iter()
            .filter(|s| matches!(s, Figure::Rect { x, w, .. } if *w < 3.0 && *x >= x0 && *x < x1))
            .count()
    };
    let tiles = map.tiles(120.0, 60.0);
    let (a, b) = (rect_of(&tiles, "a").unwrap(), rect_of(&tiles, "b").unwrap());
    assert!(lit(a.x, a.x + a.w) > 2 * lit(b.x, b.x + b.w));
    let says = Treemap::new(items(&[("small", 1.0), ("big", 9.0)]), rgb(0)).says();
    assert_eq!(says, "BIG 9 MB, SMALL 1 MB");
}

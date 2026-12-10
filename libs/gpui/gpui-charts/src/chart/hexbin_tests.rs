use super::*;

/// A day of events: hours 0..24, latency 200 ms to 5 s, busier and slower in the evening.
fn day(n: usize, shift: f32) -> Vec<(f32, f32)> {
    (0..n)
        .map(|i| {
            let k = i as f32;
            let hour = (k * 0.618_034 * 24.0 + shift).rem_euclid(24.0);
            let ms =
                300.0 + 900.0 * ((k * 1.37).sin() + 1.0) + if hour > 18.0 { 600.0 } else { 0.0 };
            (hour, ms)
        })
        .collect()
}

fn chart(points: Vec<(f32, f32)>) -> HexBin {
    HexBin::points(
        points,
        Axis::linear(0.0, 24.0).ticks([0.0, 12.0, 24.0].map(|h| (h, format!("{h:02.0}:00")))),
        Axis::log(150.0, 8000.0).ticks([(500.0, "500 ms".to_string()), (2000.0, "2 s".into())]),
    )
}

#[test]
fn axes_place_values_linearly_or_by_their_log_and_leave_out_what_falls_off() {
    let x = Axis::linear(0.0, 24.0);
    assert_eq!(x.share(12.0), Some(0.5));
    assert_eq!(x.share(25.0), None);
    let y = Axis::log(10.0, 1000.0);
    assert!((y.share(100.0).unwrap() - 0.5).abs() < 1e-6);
    assert_eq!(y.share(0.0), None);
    assert_eq!(y.share(f32::NAN), None);
}

#[test]
fn counts_bin_like_the_points_they_stand_for() {
    let points = vec![(6.0, 500.0), (6.0, 500.0), (6.0, 500.0), (18.0, 2000.0)];
    let counts = vec![((6.0, 500.0), 3), ((18.0, 2000.0), 1)];
    let a = chart(points);
    let b = HexBin::counts(counts, a.x.clone(), a.y.clone());
    assert_eq!(a.shades(300.0, 120.0), b.shades(300.0, 120.0));
    let shades = a.shades(300.0, 120.0);
    assert_eq!(shades.len(), 2);
    // The fuller cell is 1; the other the square root of its share.
    let mut v: Vec<f32> = shades.iter().map(|(_, v)| *v).collect();
    v.sort_by(f32::total_cmp);
    assert!((v[0] - (1.0f32 / 3.0).sqrt()).abs() < 1e-5 && v[1] == 1.0);
}

#[test]
fn the_sweep_grows_cells_in_from_the_left() {
    let c = chart(day(3000, 0.0)).cell(6.0);
    let (w, h) = (360.0, 140.0);
    let start = c.clone().sweep(0.0).honeycomb(w, h);
    assert!(start.marks.iter().all(|m| m.scale == 0.0));
    let mid = c.clone().sweep(0.5).honeycomb(w, h);
    let layout = c.layout(w, h);
    let (left, right): (Vec<&HexMark>, Vec<&HexMark>) = mid
        .marks
        .iter()
        .partition(|m| layout.center(m.hex).0 < w / 2.0);
    let mean = |v: &[&HexMark]| v.iter().map(|m| m.scale).sum::<f32>() / v.len().max(1) as f32;
    assert!(
        mean(&left) > mean(&right) + 0.3,
        "{} {}",
        mean(&left),
        mean(&right)
    );
    assert!(c.clone().sweep(0.5).moving() && !c.clone().sweep(1.0).moving());
    assert!(c
        .sweep(1.0)
        .honeycomb(w, h)
        .marks
        .iter()
        .all(|m| m.scale == 1.0));
}

#[test]
fn new_data_settles_from_the_old_shades_to_the_new() {
    let (w, h) = (360.0, 140.0);
    let old = chart(day(2000, 0.0));
    let new = chart(day(2000, 6.0));
    let at = |t: f32| new.clone().settle_from(&old, t).shades(w, h);
    assert_eq!(at(0.0), old.shades(w, h));
    assert_eq!(at(1.0), new.shades(w, h));
    assert!(new.clone().settle_from(&old, 0.4).moving());
    // Half way, a cell is between its two shades.
    let (o, n): (BTreeMap<Hex, f32>, BTreeMap<Hex, f32>) = (
        old.shades(w, h).into_iter().collect(),
        new.shades(w, h).into_iter().collect(),
    );
    for (c, v) in at(0.5) {
        let (a, b) = (
            o.get(&c).copied().unwrap_or(0.0),
            n.get(&c).copied().unwrap_or(0.0),
        );
        assert!(v >= a.min(b) - 1e-5 && v <= a.max(b) + 1e-5);
    }
}

#[test]
fn only_the_densest_cells_glow_and_every_look_fits_the_box() {
    let c = chart(day(4000, 0.0)).cell(6.0);
    let (w, h) = (360.0, 140.0);
    let comb = c.honeycomb(w, h);
    let glowing = comb.marks.iter().filter(|m| m.glow > 0.0).count();
    assert!(
        glowing > 0 && glowing * 10 < comb.marks.len(),
        "{glowing} of {}",
        comb.marks.len()
    );
    for look in PaintMode::ALL {
        let shapes = c.shapes(look, w, h);
        assert!(
            shapes.iter().any(|s| matches!(s, Figure::Text { .. })),
            "{look:?} has its words"
        );
        // An edge cell reaches past the plot by up to a cell and a half (its halo); the element clips it.
        crate::chart::hex_cells::within(&shapes, w, h, c.cell * 1.5)
            .unwrap_or_else(|e| panic!("{look:?}: {e}"));
    }
    assert!(c.shapes(PaintMode::Flat, 0.0, 10.0).is_empty());
}

#[test]
fn a_clone_bins_once_per_grid() {
    let c = chart(day(3000, 0.0)).cell(6.0);
    let first = c.clone().sweep(0.3).shades(360.0, 140.0);
    // The clone shares the cache: the same grid gives the same bins; a new grid bins again.
    assert_eq!(c.clone().sweep(0.6).shades(360.0, 140.0), first);
    assert_ne!(c.shades(300.0, 140.0), first);
    assert_eq!(c.shades(360.0, 140.0), first);
}

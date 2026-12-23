//! The map's four rules (a zoom holds the point under the pointer, the round trip, a feature stays once shown at its
//! width, a fling settles and the cap holds) and the island's own.

use super::island::{class, Island};
use super::*;

/// The page's map card, px.
const CARD: P2 = [912.0, 272.0];

fn island_view() -> (Island, DetailLevels, MapView) {
    let island = Island::generate(23);
    let fit = Camera::fit(Island::world(), CARD, 8.0);
    let limits = ViewBounds {
        min_zoom: fit.zoom - 0.25,
        max_zoom: fit.zoom + 5.5,
        bounds: Island::world(),
    };
    let pyramid = DetailLevels::build(
        &island.features,
        limits.min_zoom.floor() as i32,
        limits.max_zoom.ceil() as i32,
    );
    (island, pyramid, MapView::new(fit, limits))
}

fn d(a: P2, b: P2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// (1) Through a whole zoom from the widest to the closest level, made of wheel steps that retarget the spring as it
/// moves, the world point under the pointer stays under the same pixel within 0.5 px at every 60 Hz frame.
#[test]
fn the_point_under_the_pointer_stays_put_through_a_whole_zoom() {
    let (_, _, mut view) = island_view();
    let lim = view.limits();
    for at in [[640.0, 120.0], [37.5, 250.0], [456.0, 136.0], [900.0, 3.0]] {
        view.set(Camera::fit(Island::world(), CARD, 8.0));
        let w0 = view.camera(0.0).to_world(at);
        let mut t = 0.0;
        let mut worst: f64 = 0.0;
        // in: a wheel step every 80 ms until the target is the closest zoom, then out the same way
        for (dir, goal) in [(0.5, lim.max_zoom), (-0.5, lim.min_zoom)] {
            let mut frames = 0;
            while frames < 600 {
                if frames % 5 == 0 && (view.zoom_target() - goal).abs() > 1e-9 {
                    view.scroll(at, dir, t);
                }
                t += 1.0 / 60.0;
                view.step(t);
                let cam = view.camera(t);
                worst = worst.max(d(cam.to_screen(w0), at));
                frames += 1;
                if !view.needs_frame(t) && (view.zoom_target() - goal).abs() < 1e-9 {
                    break;
                }
            }
            assert!(
                (view.camera(t).zoom - goal).abs() < 1e-9,
                "the zoom reached {goal}, at {}",
                view.camera(t).zoom
            );
        }
        assert!(worst <= 0.5, "the point under {at:?} moved {worst} px");
    }
}

/// (2) World to screen and back returns the point within 0.001 units, at every level and far off the center.
#[test]
fn world_to_screen_and_back_returns_the_point() {
    let mut rng = island::SplitMix::new(2);
    for _ in 0..5000 {
        let cam = Camera::new(
            [rng.unit() * 1600.0, rng.unit() * 640.0],
            -3.0 + rng.unit() * 10.0,
            CARD,
        );
        let w = [rng.unit() * 4000.0 - 1200.0, rng.unit() * 2000.0 - 700.0];
        let back = cam.to_world(cam.to_screen(w));
        assert!(
            d(back, w) < 0.001,
            "{w:?} came back as {back:?} at zoom {}",
            cam.zoom
        );
        let s = [rng.unit() * 912.0, rng.unit() * 272.0];
        assert!(d(cam.to_screen(cam.to_world(s)), s) < 0.001);
    }
}

/// (3) A feature shown at one zoom is shown at every closer zoom (zooming about one of its own points), and its stroke
/// keeps its width in pixels at every zoom.
#[test]
fn a_feature_shown_stays_shown_closer_and_keeps_its_width() {
    let (island, pyramid, view) = island_view();
    let lim = view.limits();
    let fit = view.camera(0.0);
    let steps: Vec<f64> = (0..=46)
        .map(|k| lim.min_zoom + (lim.max_zoom - lim.min_zoom) * f64::from(k) / 46.0)
        .collect();
    let mut checked = 0;
    for (fi, f) in island.features.iter().enumerate() {
        let anchor = f.points[f.points.len() / 2];
        let mut shown_at: Option<f64> = None;
        for &z in &steps {
            let cam = Camera::pinned(anchor, [CARD[0] * 0.5, CARD[1] * 0.5], z, fit.size);
            let vis = pyramid.visible(&cam, CAP, None);
            assert_eq!(vis.cut, 0, "the island fits the cap at zoom {z}");
            let lines: Vec<&Polyline> = vis
                .lines
                .iter()
                .filter(|l| l.feature == fi as u32)
                .collect();
            let shown = !lines.is_empty();
            if let Some(first) = shown_at {
                assert!(shown, "feature {fi} shown at zoom {first} but not at {z}");
            } else if shown {
                shown_at = Some(z);
                checked += 1;
            }
            for l in lines {
                assert_eq!(l.width_px, f.width_px, "feature {fi}'s stroke at zoom {z}");
            }
            if pyramid.shows(fi as u32, z) {
                assert!(
                    shown,
                    "feature {fi} reached its first zoom by {z} and is in view, but not drawn"
                );
            }
        }
    }
    assert!(checked >= 15, "{checked} features checked");
}

/// (4) A fling coasts and settles exactly (the camera is the same, bit for bit, at every later time and after the rest
/// is folded in) and then asks no frame.
#[test]
fn a_fling_settles_exactly_and_asks_no_frame() {
    let (_, _, mut view) = island_view();
    view.scroll([456.0, 136.0], 2.0, 0.0);
    let mut t = 0.0;
    while view.needs_frame(t) {
        t += 1.0 / 60.0;
        view.step(t);
    }
    view.grab([400.0, 140.0], t);
    for k in 1..=6 {
        t += 1.0 / 60.0;
        view.drag_to([400.0 - 14.0 * f64::from(k), 140.0 + 3.0 * f64::from(k)], t);
    }
    assert!(view.release(t), "a quick hand throws the map");
    assert!(view.needs_frame(t + 0.05), "it coasts");
    let mut last = view.camera(t);
    let mut frames = 0;
    while view.needs_frame(t) {
        t += 1.0 / 60.0;
        let cam = view.camera(t);
        assert!(cam.centre[0] >= last.centre[0], "the glide runs one way");
        last = cam;
        view.step(t);
        frames += 1;
        assert!(frames < 600, "it settles");
    }
    let rest = view.camera(t);
    assert!(rest.centre[0] > 0.0);
    for later in [0.0, 1.0 / 60.0, 1.0, 30.0] {
        view.step(t + later);
        assert_eq!(view.camera(t + later), rest, "exactly at rest {later} s on");
        assert!(!view.needs_frame(t + later), "no frame {later} s on");
        assert!(view.at_rest(t + later));
    }
    // a still hand lets go with nothing to throw
    view.grab([300.0, 100.0], t + 2.0);
    view.drag_to([310.0, 100.0], t + 2.01);
    assert!(!view.release(t + 2.5), "a hand held still throws nothing");
    assert!(!view.needs_frame(t + 2.5));
}

/// (4) The visible segments never exceed the cap, over random cameras across every zoom and a cap small enough to bite.
#[test]
fn visible_segments_never_exceed_the_cap() {
    let (_, pyramid, view) = island_view();
    let lim = view.limits();
    let mut rng = island::SplitMix::new(9);
    let mut bit = 0;
    for _ in 0..800 {
        let cam = Camera::new(
            [rng.unit() * 1600.0, rng.unit() * 640.0],
            lim.min_zoom + rng.unit() * (lim.max_zoom - lim.min_zoom),
            CARD,
        );
        for cap in [CAP, 300, 40] {
            let vis = pyramid.visible(&cam, cap, None);
            let counted: usize = vis.lines.iter().map(|l| l.points.len() - 1).sum();
            assert_eq!(counted, vis.segments);
            assert!(
                vis.segments <= cap,
                "{} segments over the cap {cap}",
                vis.segments
            );
            bit += usize::from(vis.cut > 0);
        }
    }
    assert!(bit > 0, "the small caps cut something");
    // the cap keeps the earliest features: the coast before anything else
    let whole = view.camera(0.0);
    let vis = pyramid.visible(&whole, 40, None);
    assert!(vis.lines.iter().all(|l| l.class == class::COAST));
}

/// Snapped at rest, every vertex of a 1-px line sits on a pixel center; a moving camera is not snapped.
#[test]
fn lines_snap_to_the_pixel_grid_at_rest_only() {
    let (_, pyramid, view) = island_view();
    let cam = view.camera(0.0);
    let snapped = pyramid.visible(&cam, CAP, Some(2.0));
    for l in &snapped.lines {
        for p in &l.points {
            for v in p {
                let dev = v * 2.0;
                let odd = ((l.width_px * 2.0).round() as i64) % 2 == 1;
                let frac = dev - dev.floor();
                assert!(
                    (frac - if odd { 0.5 } else { 0.0 }).abs() < 1e-3,
                    "{v} on the grid"
                );
            }
        }
    }
    let free = pyramid.visible(&cam, CAP, None);
    assert!(free
        .lines
        .iter()
        .flat_map(|l| &l.points)
        .any(|p| (p[0] * 2.0).fract().abs() > 0.01));
}

/// Placed names never overlap, never leave the view, and arrive as the map nears them.
#[test]
fn names_never_collide_and_arrive_as_the_map_nears() {
    let (island, _, view) = island_view();
    let lim = view.limits();
    let mut seen_counts = Vec::new();
    for k in 0..=20 {
        let z = lim.min_zoom + (lim.max_zoom - lim.min_zoom) * f64::from(k) / 20.0;
        let cam = view.camera(0.0).about([456.0, 136.0], z);
        let placed = place_labels(&cam, &island.places, 64);
        for (i, a) in placed.iter().enumerate() {
            assert!(a.rect[0] >= 0.0 && a.rect[1] >= 0.0 && a.rect[0] + a.rect[2] <= 912.0);
            for b in &placed[i + 1..] {
                assert!(
                    !overlap(a.rect, b.rect, 0.0),
                    "{a:?} and {b:?} overlap at zoom {z}"
                );
            }
            assert!(cam.zoom >= island.places[a.place as usize].first_zoom);
        }
        seen_counts.push(placed.len());
    }
    assert!(seen_counts[0] >= 1, "the island's name at the widest view");
    let names: std::collections::BTreeSet<&str> =
        island.places.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names.len(), island.places.len(), "every name is its own");
}

/// The same seed grows the same island; another seed another; the coast is a closed line round land.
#[test]
fn the_island_is_its_seed() {
    let a = Island::generate(23);
    let b = Island::generate(23);
    let c = Island::generate(24);
    assert_eq!(a.features, b.features);
    assert_eq!(a.name, b.name);
    assert_ne!(a.features, c.features);
    let coast = &a.features[0];
    assert_eq!(coast.class, class::COAST);
    assert_eq!(
        coast.points.first(),
        coast.points.last(),
        "the coast closes"
    );
    let n = |k: u8| a.features.iter().filter(|f| f.class == k).count();
    assert!(n(class::RIVER) >= 2, "rivers {}", n(class::RIVER));
    assert!(n(class::ROAD) >= 2, "roads {}", n(class::ROAD));
    assert!(n(class::CONTOUR) >= 2, "contours {}", n(class::CONTOUR));
    // land inside, sea at the world's edge
    assert!(a.height.sample([800.0, 320.0]) > 0.0);
    assert!(a.height.sample([4.0, 4.0]) < 0.0);
}

/// The map's own work at the cap fits its 2 ms budget (the median of many cameras, release builds).
#[test]
fn the_view_at_the_cap_fits_two_ms() {
    let (_, pyramid, view) = island_view();
    let lim = view.limits();
    let mut rng = island::SplitMix::new(4);
    let mut ms: Vec<f64> = (0..200)
        .map(|_| {
            let cam = Camera::new(
                [400.0 + rng.unit() * 800.0, 160.0 + rng.unit() * 320.0],
                lim.min_zoom + rng.unit() * 3.0,
                CARD,
            );
            let t0 = std::time::Instant::now();
            let vis = pyramid.visible(&cam, CAP, None);
            std::hint::black_box(&vis);
            t0.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    let median = ms[ms.len() / 2];
    println!(
        "map_view visible: median {median:.3} ms, p95 {:.3} ms",
        ms[ms.len() * 95 / 100]
    );
    if !cfg!(debug_assertions) {
        assert!(median < 2.0, "median {median} ms");
    }
}

/// The whole island's zoom and `steps` more, looking at `centre` (world units).
fn view_at(steps: f64, centre: P2) -> Camera {
    let fit = Camera::fit(Island::world(), CARD, 8.0);
    Camera::new(centre, fit.zoom + steps, fit.size)
}

/// A town, a fell, a vale and two hamlets in one view, at the zoom the first hamlets have arrived.
const CROWD: P2 = [1190.0, 320.0];
const NEAR: f64 = 3.2;

/// No two of these boxes touch, and each lies in the view.
fn assert_apart(names: &[NamePlate], what: &str) {
    for (i, a) in names.iter().enumerate() {
        let r = a.rect;
        assert!(
            r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= 912.0 && r[1] + r[3] <= 272.0,
            "{what}: {a:?} in view"
        );
        for b in &names[i + 1..] {
            assert!(!overlap(a.rect, b.rect, 0.0), "{what}: {a:?} on {b:?}");
        }
    }
}

/// Seed 23 looked at all over, a step in from the whole view and nearer still: dodging never shows fewer names than the
/// drop-only placement, shows more in all at each zoom, and more where five names crowd; none touch. (The whole view
/// plus one, looking at the island's middle, shows five either way: its towns are far apart.)
#[test]
fn a_crowded_view_places_more_names_by_dodging() {
    let (island, _, _) = island_view();
    let count = |cam: &Camera| {
        let before = place_labels(cam, &island.places, 64).len();
        let mut d = LabelDodger::new();
        d.step(cam, &island.places, &[], 64, 0.0);
        let names = d.plates(cam, &island.places, 0.0);
        assert_apart(&names, &format!("{cam:?}"));
        assert!(!d.needs_frame(0.0), "the first view is seated at once");
        assert!(
            names.len() >= before,
            "{cam:?}: {} of {before}",
            names.len()
        );
        (before, names.len())
    };
    for steps in [1.0, NEAR] {
        let (mut dropped, mut dodged) = (0, 0);
        for k in 0..30 * 12 {
            let (i, j) = (f64::from(k % 30), f64::from(k / 30));
            let (a, b) = count(&view_at(steps, [220.0 + 40.0 * i, 80.0 + 40.0 * j]));
            dropped += a;
            dodged += b;
        }
        println!("map names whole +{steps}, 360 views: {dropped} dropping, {dodged} dodging");
        assert!(dodged > dropped, "whole +{steps}: {dodged} of {dropped}");
    }
    let (before, after) = count(&view_at(NEAR, CROWD));
    println!("map names in the crowd: {before} dropping, {after} dodging");
    assert!(after > before, "in the crowd: {after} of {before}");
}

/// The shortest way from a box to a point, px.
fn away(r: [f32; 4], at: [f32; 2]) -> f32 {
    let off = |k: usize| (r[k] - at[k]).max(at[k] - r[k] - r[k + 2]).max(0.0);
    off(0).hypot(off(1))
}

/// Names lie on the coast and the rivers only when they have nowhere else, and sit as near their points as they can:
/// on the whole island, a step in and nearer, no name covers a line while a clear seat covers none, and none sits off
/// a corner of its point while a seat beside, over or under it does as well. No name is lost to it.
#[test]
fn names_leave_the_coast_and_rivers_in_sight() {
    let (island, levels, _) = island_view();
    let places = &island.places;
    let line = |c: u8| c == class::COAST || c == class::RIVER;
    let (mut crossed, mut crossing) = (0, 0);
    let mut views = vec![view_at(0.0, [800.0, 320.0]), view_at(0.8, [900.0, 280.0])];
    for k in 0..15 * 6 {
        let (i, j) = (f64::from(k % 15), f64::from(k / 15));
        views.push(view_at(1.0, [220.0 + 80.0 * i, 80.0 + 80.0 * j]));
        views.push(view_at(NEAR, [220.0 + 80.0 * i, 80.0 + 80.0 * j]));
    }
    for cam in &views {
        let under = |r: [f32; 4]| levels.length_under(cam, r, line);
        let before = place_labels(cam, places, 64);
        crossed += before.iter().filter(|n| under(n.rect) > 0.0).count();
        let mut d = LabelDodger::new();
        d.step_over(cam, places, &[], under, 64, 0.0);
        let names = d.plates(cam, places, 0.0);
        assert_apart(&names, &format!("{cam:?}"));
        assert!(names.len() >= before.len(), "{cam:?}: no name is lost");
        crossing += names.iter().filter(|n| under(n.rect) > 0.0).count();
        for n in &names {
            let size = [n.rect[2], n.rect[3]];
            let free = (0..LABEL_SEATS)
                .map(|s| labels::seat_box(n.at, size, s as f32))
                .filter(|r| {
                    let out = r[0] < 0.0
                        || r[1] < 0.0
                        || r[0] + r[2] > cam.size[0] as f32
                        || r[1] + r[3] > cam.size[1] as f32;
                    !out && !names
                        .iter()
                        .any(|o| o.place != n.place && overlap(o.rect, *r, LABEL_GAP))
                });
            let name = &places[n.place as usize].name;
            for r in free {
                assert!(
                    under(n.rect) == 0.0 || under(r) > 0.0,
                    "{cam:?}: {name} lies on a line, and {r:?} is free of any"
                );
                assert!(
                    away(n.rect, n.at) <= away(r, n.at) + 0.01 || under(r) > under(n.rect),
                    "{cam:?}: {name} is off a corner, and {r:?} is nearer and as clear"
                );
            }
        }
    }
    println!(
        "map names on a coast or river, {} views: {crossed} dropping, {crossing} dodging",
        views.len()
    );
    assert!(crossing < crossed / 2, "{crossing} of {crossed}");
}

/// A slow pan at 60 Hz, a px a frame, along the island's thickest row of hamlets: `look` sees each frame's camera,
/// time and dodger.
fn slow_pan(steps: f64, mut look: impl FnMut(&Camera, f64, &LabelDodger, &[Place])) {
    let (island, _, _) = island_view();
    let mut d = LabelDodger::new();
    let scale = view_at(steps, CROWD).scale();
    for k in 0..1400 {
        let (t, moved) = (f64::from(k) / 60.0, f64::from(k) / scale);
        let cam = view_at(steps, [650.0 + moved, 180.0 - 0.1 * moved]);
        d.step(&cam, &island.places, &[], 64, t);
        look(&cam, t, &d, &island.places);
    }
}

/// In a slow pan a name leaves its seat only when it no longer fits there, and then slides: its box never
/// jumps against its point, and no seated name touches another on the way.
#[test]
fn a_name_does_not_hop_during_a_slow_pan() {
    for steps in [1.0, NEAR] {
        let mut last: Vec<NamePlate> = vec![];
        let mut last_drawn: Vec<NamePlate> = vec![];
        let (mut moves, mut kept) = (0, 0);
        slow_pan(steps, |cam, t, d, places| {
            let offset = |n: &NamePlate| [n.rect[0] - n.at[0], n.rect[1] - n.at[1]];
            let seats = d.plates(cam, places, f64::INFINITY);
            for n in &seats {
                let Some(was) = last.iter().find(|l| l.place == n.place) else {
                    continue;
                };
                let (a, b) = (offset(was), offset(n));
                if (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01 {
                    kept += 1;
                    continue;
                }
                moves += 1;
                let old = [n.at[0] + a[0], n.at[1] + a[1], n.rect[2], n.rect[3]];
                let out = old[0] < 0.0
                    || old[1] < 0.0
                    || old[0] + old[2] > 912.0
                    || old[1] + old[3] > 272.0;
                let pushed = seats
                    .iter()
                    .any(|o| o.place != n.place && overlap(o.rect, old, HOLD_GAP));
                assert!(out || pushed, "{n:?} left a seat it fitted at {t:.2} s");
            }
            last = seats;
            let drawn: Vec<NamePlate> = d
                .plates(cam, places, t)
                .into_iter()
                .filter(|n| !n.leaving)
                .collect();
            for (i, n) in drawn.iter().enumerate() {
                for o in &drawn[i + 1..] {
                    assert!(!overlap(n.rect, o.rect, 0.0), "{n:?} on {o:?} at {t:.2} s");
                }
                if let Some(was) = last_drawn.iter().find(|l| l.place == n.place) {
                    let (a, b) = (offset(was), offset(n));
                    let most = (n.rect[2] * 0.5 + LABEL_GAP) * 0.2;
                    assert!(
                        (a[0] - b[0]).abs() <= most && (a[1] - b[1]).abs() <= most,
                        "{n:?} hopped from {a:?} at {t:.2} s"
                    );
                }
            }
            last_drawn = drawn;
        });
        println!("map names pan +{steps}: {moves} slides, {kept} held");
        assert!(kept > 1000, "{kept} names held their seat a frame");
        assert!(moves > 0, "the pan pushed some name round its point");
    }
}

/// A name that loses its place fades out and one that comes back fades in; no name's alpha ever jumps, and
/// a name fading out does not turn back before it has gone unless its own seat is free again.
#[test]
fn a_lost_name_fades_and_never_blinks() {
    let mut last: std::collections::BTreeMap<u32, f32> = Default::default();
    let (mut lost, mut faded) = (0, 0);
    let mut leaving: std::collections::BTreeSet<u32> = Default::default();
    slow_pan(NEAR, |cam, t, d, places| {
        let drawn = d.plates(cam, places, t);
        let now: std::collections::BTreeMap<u32, f32> =
            drawn.iter().map(|n| (n.place, n.alpha)).collect();
        // the first view is seated at once
        if t > 0.0 {
            for i in 0..places.len() as u32 {
                let (a, b) = (
                    last.get(&i).copied().unwrap_or(0.0),
                    now.get(&i).copied().unwrap_or(0.0),
                );
                assert!(
                    (a - b).abs() < 0.16,
                    "name {i} blinked from {a} to {b} at {t:.2} s"
                );
                if a > 0.0 && b == 0.0 {
                    faded += 1;
                }
            }
        }
        for n in drawn.iter().filter(|n| n.leaving) {
            lost += usize::from(leaving.insert(n.place));
        }
        leaving.retain(|p| drawn.iter().any(|n| n.place == *p && n.leaving));
        last = now;
    });
    println!("map names pan: {lost} lost, {faded} faded away");
    assert!(lost > 0 && faded > 0, "the pan took some name's place");
}

/// A view held still settles, asks no frame, and gives the same places for as long as it is held; the same
/// views in the same order give the same places.
#[test]
fn a_view_held_still_keeps_its_names_and_asks_no_frame() {
    let (island, _, _) = island_view();
    let run = || {
        let mut d = LabelDodger::new();
        let mut t = 0.0;
        for k in 0..90 {
            t = f64::from(k) / 60.0;
            let cam = view_at(2.7 + f64::from(k) / 120.0, [750.0 + f64::from(k), 185.0]);
            d.step(&cam, &island.places, &[], 64, t);
        }
        let cam = view_at(2.7 + 89.0 / 120.0, [839.0, 185.0]);
        let mut frames = 0;
        while d.needs_frame(t) {
            t += 1.0 / 60.0;
            d.step(&cam, &island.places, &[], 64, t);
            frames += 1;
            assert!(frames < 240, "the names settle");
        }
        let rest = d.plates(&cam, &island.places, t);
        for later in 1..=20 {
            let t = t + f64::from(later) * 0.7;
            d.step(&cam, &island.places, &[], 64, t);
            assert!(!d.needs_frame(t), "no frame asked at rest");
            assert_eq!(d.plates(&cam, &island.places, t), rest);
        }
        assert!(rest.iter().all(|n| !n.leaving));
        assert_apart(&rest, "at rest");
        rest
    };
    assert_eq!(run(), run());
}

/// Names keep off what they are told to; only a name of a lower rank number may sit on it, and only when it has
/// nowhere else.
#[test]
fn names_keep_off_brackets_leaders_and_figures() {
    let name = |rank: u8| Place {
        name: "Name".into(),
        at: [0.0; 2],
        first_zoom: f64::NEG_INFINITY,
        last_zoom: f64::INFINITY,
        rank,
        size_px: [40.0, 12.0],
    };
    let cam = Camera::new([0.0; 2], 0.0, [200.0, 100.0]);
    let seated = |rank: u8, keep: &[LabelKeepOut]| {
        let mut d = LabelDodger::new();
        let places = [name(rank)];
        d.step(&cam, &places, keep, 8, 0.0);
        d.plates(&cam, &places, 0.0).first().map(|n| n.rect)
    };
    assert_eq!(seated(1, &[]), Some([80.0, 34.0, 40.0, 12.0]), "above it");
    let above = LabelKeepOut {
        rect: [90.0, 30.0, 20.0, 8.0],
        rank: 0,
    };
    let moved = seated(1, &[above]).expect("another seat");
    assert!(!overlap(moved, above.rect, LABEL_GAP), "{moved:?}");
    // everything round the point taken: a name of its rank has no place, a more important one sits on it
    let all = |rank: u8| LabelKeepOut {
        rect: [0.0, 0.0, 200.0, 100.0],
        rank,
    };
    assert_eq!(seated(1, &[all(1)]), None);
    assert_eq!(seated(1, &[all(0)]), None);
    assert!(seated(0, &[all(1)]).is_some());
    // a leader is kept off as a line, not as the rectangle round it
    let leader = LabelKeepOut::along(&[[60.0, 90.0], [190.0, 20.0]], 3.0, 0);
    let r = seated(1, &leader).expect("a seat beside the leader");
    assert!(leader.iter().all(|k| !overlap(k.rect, r, LABEL_GAP)));
    assert!(overlap(r, [60.0, 20.0, 130.0, 70.0], 0.0), "{r:?}");
    for w in leader.windows(2) {
        assert!(overlap(w[0].rect, w[1].rect, 0.01), "no gap in the line");
    }
}

/// At rest an unrelated redraw builds nothing; a camera move, another level, size, place or data builds
/// again, and a moving map keeps nothing.
#[test]
fn an_unrelated_redraw_at_rest_builds_no_paths() {
    let (_, pyramid, view) = island_view();
    let camera = view.camera(0.0);
    let key = StrokedView {
        camera,
        level: pyramid.level_for(camera.zoom),
        origin: [32.0, 576.0],
        scale: 1.0,
        snap: Some(2.0),
        data: 0,
    };
    let mut cache: RestCache<Vec<Polyline>> = RestCache::new();
    let draw = |cache: &mut RestCache<Vec<Polyline>>, key: Option<StrokedView>| {
        let before = cache.builds();
        cache.begin(key);
        for c in [class::ROAD, class::RIVER, class::COAST] {
            let lines = cache.get(u32::from(c), || {
                let mut lines = pyramid.visible(&camera, CAP, Some(2.0)).lines;
                lines.retain(|l| l.class == c);
                (!lines.is_empty()).then_some(lines)
            });
            assert_eq!(lines.is_some(), c != class::ROAD, "class {c}");
        }
        cache.builds() - before
    };
    assert_eq!(draw(&mut cache, Some(key)), 3, "the first rest builds");
    for _ in 0..200 {
        assert_eq!(draw(&mut cache, Some(key)), 0, "a redraw builds nothing");
    }
    let mut moved = key;
    moved.camera.centre[0] += 0.25;
    let mut sized = key;
    sized.camera.size[0] += 1.0;
    let changed = [
        moved,
        sized,
        StrokedView {
            level: key.level + 1,
            ..key
        },
        StrokedView {
            origin: [33.0, 576.0],
            ..key
        },
        StrokedView { data: 1, ..key },
    ];
    for k in changed {
        assert_eq!(draw(&mut cache, Some(k)), 3, "{k:?} builds again");
        assert_eq!(draw(&mut cache, Some(k)), 0);
    }
    for _ in 0..3 {
        assert_eq!(draw(&mut cache, None), 3, "a moving map builds each frame");
        assert!(cache.is_empty(), "and keeps nothing");
    }
}

/// Zoom limits given the wrong way round are put in order, and one that is no number is the other.
#[test]
fn zoom_limits_out_of_order_are_put_in_order() {
    let fit = Camera::fit(Island::world(), CARD, 8.0);
    let view = |min_zoom, max_zoom| {
        let limits = ViewBounds {
            min_zoom,
            max_zoom,
            bounds: Island::world(),
        };
        let mut v = MapView::new(fit, limits);
        v.scroll([10.0, 10.0], 3.0, 0.0);
        (v.limits().min_zoom, v.limits().max_zoom, v.camera(9.0).zoom)
    };
    let (lo, hi, zoom) = view(fit.zoom + 1.0, fit.zoom - 1.0);
    assert_eq!((lo, hi), (fit.zoom - 1.0, fit.zoom + 1.0));
    assert!((zoom - hi).abs() < 0.01, "{zoom}");
    let (lo, hi, _) = view(f64::NAN, 2.0);
    assert_eq!((lo, hi), (2.0, 2.0));
    assert!(view(f64::NAN, f64::NAN).2.is_finite());
}

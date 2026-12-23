//! The follow camera's four rules: a settled follow keeps a target under the speed cap inside the dead zone; the
//! camera's value and velocity never jump (a far fix, a lock-on, a let-go); a grab ends the follow in that frame and
//! nothing pulls against the hand; and the track plot's marks land on the map's projection, with a still target
//! asking for no frame.

use vulpine_gpui_motion::callout::{CalloutSpec, TagBox};
use vulpine_gpui_motion::track_plot::{PlotSpec, TrackPlot};

use super::*;
use crate::map_view::island::Island;

/// The page's map card, px.
const CARD: P2 = [912.0, 272.0];
const DT: f64 = 1.0 / 60.0;

fn fit() -> Camera {
    Camera::fit(Island::world(), CARD, 8.0)
}

fn cam_rig() -> FollowCam {
    let fit = fit();
    let limits = ViewBounds {
        min_zoom: fit.zoom - 0.25,
        max_zoom: fit.zoom + 5.5,
        bounds: Island::world(),
    };
    FollowCam::new(MapView::new(fit, limits), FollowSpec::DEFAULT)
}

/// A deterministic number in 0..1.
fn hash01(x: u64) -> f64 {
    let mut z = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// The target's offset from the view's middle, px.
fn offset(cam: &Camera, at: P2) -> P2 {
    let s = cam.to_screen(at);
    [s[0] - CARD[0] * 0.5, s[1] - CARD[1] * 0.5]
}

/// Steps until nothing moves (at most `secs`); the time it took.
fn settle(f: &mut FollowCam, at: P2, mut t: f64, secs: f64) -> f64 {
    let end = t + secs;
    while t < end {
        t += DT;
        f.fix(at, t);
        f.step(t);
        if !f.needs_frame(t) {
            return t;
        }
    }
    panic!("the follow did not settle in {secs} s");
}

/// (1) Once settled, a target on any path under the speed cap stays inside the dead-zone box, every 60 Hz frame:
/// forty walks of a minute each, turning, stopping and speeding up (the view widening and narrowing as it goes).
#[test]
fn once_settled_the_target_stays_inside_the_dead_zone_under_the_speed_cap() {
    let mut f = cam_rig();
    let spec = f.spec();
    let base = fit().zoom + 2.5;
    let mut p = [800.0, 330.0];
    f.follow(p, Some(base), 0.0);
    let mut t = settle(&mut f, p, 0.0, 30.0);
    let s0 = base.exp2();
    let world = Island::world().grow(-60.0);
    let mut worst = [0.0f64; 2];
    let (mut zmin, mut zmax) = (f64::MAX, f64::MIN);
    for walk in 0..40u64 {
        let mut heading = hash01(walk * 31) * std::f64::consts::TAU;
        let mut speed = 0.0;
        let mut next_turn = t;
        let end = t + 60.0;
        let mut n = 0u64;
        while t < end {
            if t >= next_turn {
                n += 1;
                heading += (hash01(walk * 977 + n) - 0.5) * std::f64::consts::PI * 2.0;
                // a fifth of the legs stand still, the rest anywhere up to the cap
                let r = hash01(walk * 7919 + n * 13);
                speed = if r < 0.2 { 0.0 } else { spec.speed_cap * r };
                next_turn = t + 0.4 + 2.6 * hash01(walk * 104_729 + n * 7);
            }
            t += DT;
            let v = speed / s0;
            let mut q = [p[0] + heading.cos() * v * DT, p[1] + heading.sin() * v * DT];
            // turn back at the island's edge (a turn, never a jump)
            if !world.contains(q) {
                heading += std::f64::consts::PI;
                q = p;
            }
            p = q;
            f.fix(p, t);
            f.step(t);
            let cam = f.camera(t);
            zmin = zmin.min(cam.zoom);
            zmax = zmax.max(cam.zoom);
            let o = offset(&cam, p);
            for i in 0..2 {
                worst[i] = worst[i].max(o[i].abs() / spec.dead_zone[i]);
            }
            assert!(
                o[0].abs() <= spec.dead_zone[0] && o[1].abs() <= spec.dead_zone[1],
                "walk {walk} at {t:.2} s: the target is {o:?} px from the middle, outside the dead zone"
            );
            assert!(f.following(), "still following");
        }
    }
    assert!(
        zmax - zmin > 0.25,
        "the walks widened and narrowed the view ({zmin:.2}..{zmax:.2})"
    );
    assert!(
        zmax <= base + 1e-9,
        "the view never narrows past its lock-on zoom"
    );
    assert!(
        worst[0] > 0.3 || worst[1] > 0.3,
        "the walks reached the box ({worst:?}): the test exercised it"
    );
}

/// The camera's center (px at the camera's zoom) and zoom, and their velocities at `t` had `event` not happened and
/// after it. Both are read forward from `t`: each frame re-aims the springs from `t`, so a backward difference across
/// `t` reads a spring that has not started yet.
fn around(f: &mut FollowCam, t: f64, event: impl FnOnce(&mut FollowCam)) -> ([f64; 3], [f64; 3]) {
    let h = 1e-6;
    let read = |c: Camera, s: f64| [c.centre[0] * s, c.centre[1] * s, c.zoom];
    let s = f.camera(t).scale();
    let untouched = f.clone();
    let at = read(f.camera(t), s);
    let before = read(untouched.camera(t + h), s);
    event(f);
    let at2 = read(f.camera(t), s);
    let after = read(f.camera(t + h), s);
    for i in 0..3 {
        assert!(
            (at[i] - at2[i]).abs() < 1e-6,
            "axis {i}: the value jumped by {} at the event",
            at2[i] - at[i]
        );
    }
    let v0 = [0, 1, 2].map(|i| (before[i] - at[i]) / h);
    let v1 = [0, 1, 2].map(|i| (after[i] - at[i]) / h);
    (v0, v1)
}

fn same_speed(v0: [f64; 3], v1: [f64; 3], what: &str) {
    for i in 0..3 {
        let tol = if i == 2 { 0.01 } else { 1.0 };
        assert!(
            (v0[i] - v1[i]).abs() < tol,
            "{what}: axis {i}'s velocity jumped from {} to {}",
            v0[i],
            v1[i]
        );
    }
}

/// (2) The camera's value and velocity are continuous when the target jumps far, when the follow lets go, when the
/// let-go camera hands over to the map, and when the follow locks on while a fling is in flight; and the catch-up
/// after a jump moves the view on every frame, never cutting.
#[test]
fn the_camera_is_continuous_through_a_jump_and_a_switch() {
    let mut f = cam_rig();
    let base = fit().zoom + 2.5;
    let mut p = [500.0, 300.0];
    f.follow(p, Some(base), 0.0);
    let mut t = 0.0;
    // a target moving along at 40 px a second
    for _ in 0..240 {
        t += DT;
        p[0] += 40.0 / base.exp2() * DT;
        f.fix(p, t);
        f.step(t);
    }
    // a far jump: the next fix lands 700 units away
    let far = [p[0] + 640.0, p[1] - 180.0];
    let (v0, v1) = around(&mut f, t, |f| f.fix(far, t));
    same_speed(v0, v1, "the jump");
    assert!(f.catching_up(), "a far fix is met by the catch-up");
    let mut last = f.camera(t);
    let mut caught = None;
    for n in 0..180 {
        t += DT;
        f.fix(far, t);
        f.step(t);
        let cam = f.camera(t);
        let moved = (cam.to_screen(last.centre)[0] - CARD[0] * 0.5)
            .hypot(cam.to_screen(last.centre)[1] - CARD[1] * 0.5);
        assert!(
            moved < 120.0,
            "frame {n}: the view moved {moved} px in one frame (a cut)"
        );
        let o = offset(&cam, far);
        if caught.is_none() && o[0].abs() < 150.0 && o[1].abs() < 60.0 {
            caught = Some(n);
        }
        last = cam;
    }
    let caught = caught.expect("the catch-up reached the target");
    assert!(caught < 60, "caught up within a second ({caught} frames)");
    // the follow lets go while the camera moves
    let mut q = far;
    for _ in 0..60 {
        t += DT;
        q[1] += 50.0 / base.exp2() * DT;
        f.fix(q, t);
        f.step(t);
    }
    let (v0, v1) = around(&mut f, t, |f| f.let_go(t));
    same_speed(v0, v1, "the let-go");
    assert!(!f.following());
    // it glides to a stop and the map takes it over where it stopped
    let mut handed = false;
    for _ in 0..1200 {
        t += DT;
        let before = f.camera(t);
        f.step(t);
        assert_eq!(f.camera(t), before, "a step never moves the camera");
        if !f.needs_frame(t) {
            handed = true;
            break;
        }
    }
    assert!(handed, "the let-go camera came to rest");
    assert_eq!(f.camera(t), f.map().camera(t), "the map holds the camera");
    // a fling, and the follow locks on mid-glide
    let mid = [CARD[0] * 0.5, CARD[1] * 0.5];
    f.grab(mid, t);
    for i in 1..=6 {
        f.drag_to(
            [mid[0] - 30.0 * f64::from(i), mid[1]],
            t + 0.01 * f64::from(i),
        );
    }
    t += 0.06;
    assert!(f.release(t), "the fling glides");
    t += 0.1;
    let target = f.camera(t).to_world([CARD[0] * 0.8, CARD[1] * 0.5]);
    let (v0, v1) = around(&mut f, t, |f| f.follow(target, None, t));
    assert!(v0[0].abs() > 50.0, "the fling was moving ({} px/s)", v0[0]);
    same_speed(v0, v1, "the lock-on in a fling");
    assert!(f.following());
}

/// (3) A grab ends the follow in that frame: the camera stays where it was, the world point under the hand stays under
/// it while the target goes on moving, and nothing pulls the view toward the target; a lock-on takes it again.
#[test]
fn a_hand_drag_ends_the_follow_that_frame_and_nothing_pulls_against_it() {
    let mut f = cam_rig();
    let base = fit().zoom + 2.0;
    let mut p = [700.0, 280.0];
    f.follow(p, Some(base), 0.0);
    let mut t = 0.0;
    let v = 55.0 / base.exp2();
    for _ in 0..180 {
        t += DT;
        p[0] += v * DT;
        f.fix(p, t);
        f.step(t);
    }
    assert!(f.needs_frame(t), "the follow is moving the camera");
    let hand = [300.0, 140.0];
    let before = f.camera(t);
    let w0 = before.to_world(hand);
    f.grab(hand, t);
    assert!(!f.following(), "the grab ended the follow in its frame");
    let after = f.camera(t);
    assert!(
        after.zoom == before.zoom
            && (after.centre[0] - before.centre[0]).abs() * after.scale() < 1e-9
            && (after.centre[1] - before.centre[1]).abs() * after.scale() < 1e-9,
        "the camera stayed where it was: {before:?} then {after:?}"
    );
    let mut at = hand;
    for n in 0..120 {
        t += DT;
        p[0] += v * DT;
        f.fix(p, t);
        // the hand drifts slowly, and holds still for a while
        if n < 60 {
            at = [at[0] - 1.5, at[1] + 0.5];
        }
        f.drag_to(at, t);
        f.step(t);
        let s = f.camera(t).to_screen(w0);
        assert!(
            (s[0] - at[0]).abs() < 1e-6 && (s[1] - at[1]).abs() < 1e-6,
            "frame {n}: the point under the hand is {s:?}, the hand at {at:?}"
        );
        assert!(!f.following());
    }
    // a still release: nothing moves after it, toward the target or anywhere
    t += 0.2;
    assert!(!f.release(t), "a still hand throws nothing");
    let rest = f.camera(t);
    for _ in 0..120 {
        t += DT;
        p[0] += v * DT;
        f.fix(p, t);
        f.step(t);
        assert_eq!(f.camera(t), rest, "nothing pulls the map after the hand");
        assert!(!f.needs_frame(t));
    }
    f.follow(p, None, t);
    assert!(f.following(), "a lock-on takes the camera again");
    assert!(f.needs_frame(t), "and moves it toward the target");
}

/// The track plot over a camera, three tracks in world units (the last one lost).
fn plot_over(cam: &Camera, now: f64) -> (TrackPlot, Vec<Vec<P2>>) {
    let frame = TagBox::new(0.0, 40.0, CARD[0] as f32, CARD[1] as f32 - 40.0);
    let mut tp = TrackPlot::new(
        PlotSpec {
            persistence: 0.985,
            trail_len: 400,
            ..PlotSpec::new((CARD[0] as f32 * 0.5, CARD[1] as f32 * 0.5), 100.0)
        },
        CalloutSpec::new(frame),
        0.0,
    );
    tp.pause_sweep(0.0);
    let span = cam.view();
    let mut paths = vec![Vec::new(); 3];
    for n in 0..90u32 {
        let u = f64::from(n) / 90.0;
        let t = now - 1.5 + 1.5 * u;
        for (i, path) in paths.iter_mut().enumerate() {
            if i == 2 && n > 60 {
                continue;
            }
            let fi = i as f64;
            let w = [
                span.min[0] + span.width() * (0.2 + 0.25 * fi + 0.2 * u),
                span.min[1] + span.height() * (0.3 + 0.2 * (u * 5.0 + fi).sin()),
            ];
            path.push(w);
            tp.update(i as u32, (w[0] as f32, w[1] as f32), (110.0, 26.0), t);
        }
        if n == 60 {
            tp.lose(2, t);
        }
    }
    tp.set_view(plot_view(cam));
    (tp, paths)
}

fn near(cam: &Camera, w: P2, at: (f32, f32)) -> f64 {
    let s = cam.to_screen(w);
    (s[0] - f64::from(at.0)).hypot(s[1] - f64::from(at.1))
}

/// (4) Every mark (blips, trails, brackets, the lost track's last-known mark and dashes, the leaders' feet) lands within
/// 0.5 px of map_view's projection at five zooms; and a still target, once settled, asks for no frame from the camera or
/// the plot.
#[test]
fn every_mark_lands_on_the_projection_at_five_zooms_and_a_still_target_asks_no_frame() {
    let fz = fit().zoom;
    let now = 3.0;
    for dz in [0.0, 1.25, 2.5, 4.0, 5.5] {
        let cam = Camera::new([731.25, 287.5], fz + dz, CARD);
        let (mut tp, paths) = plot_over(&cam, now);
        tp.pick(Some(0));
        let m = tp.marks(now);
        let mut worst = 0.0f64;
        for b in &m.blips {
            worst = worst.max(near(&cam, *paths[b.id as usize].last().unwrap(), b.at));
        }
        for tr in &m.trails {
            let path = &paths[tr.id as usize];
            let shown = &path[path.len() - tr.points.len()..];
            for (w, (at, _)) in shown.iter().zip(&tr.points) {
                worst = worst.max(near(&cam, *w, *at));
            }
        }
        for l in &m.locks {
            worst = worst.max(near(&cam, *paths[l.id as usize].last().unwrap(), l.at));
        }
        let lost = m.lost.first().expect("the lost track's last-known line");
        worst = worst.max(near(&cam, *paths[2].last().unwrap(), lost.at));
        worst = worst.max(near(&cam, paths[2][paths[2].len() - 61], lost.dashes[0][0]));
        for tag in &m.tags {
            let w = *paths[tag.id as usize].last().unwrap();
            worst = worst.max(near(&cam, w, tag.placed.leader[0]));
        }
        assert!(
            worst <= 0.5,
            "zoom +{dz}: a mark landed {worst} px off the map's projection"
        );
        assert_eq!(m.blips.len(), 2, "two live blips");
    }

    // a still target: the camera settles and asks for nothing more, fixes or not
    let mut f = cam_rig();
    let at = [612.0, 301.0];
    f.follow(at, Some(fz + 3.0), 0.0);
    let t = settle(&mut f, at, 0.0, 30.0);
    for n in 1..=120 {
        let t = t + f64::from(n) * DT;
        f.fix(at, t);
        f.step(t);
        assert!(!f.needs_frame(t), "a still target asks no frame");
    }
    assert!(f.following());
    let o = offset(&f.camera(t), at);
    assert!(
        o[0].abs() < 0.01 && o[1].abs() < 0.01,
        "a still target is centred ({o:?})"
    );
    let mut tp = TrackPlot::new(
        PlotSpec::new((456.0, 136.0), 100.0),
        CalloutSpec::new(TagBox::new(0.0, 40.0, 912.0, 232.0)),
        0.0,
    );
    tp.pause_sweep(0.0);
    tp.update(7, (at[0] as f32, at[1] as f32), (110.0, 26.0), 0.0);
    tp.pick(Some(7));
    let cam = f.camera(t);
    tp.set_view(plot_view(&cam));
    assert!(
        !tp.needs_frame(t),
        "the plot asks nothing of a still, followed track"
    );
}

/// (5) The camera looks ahead of a moving target: the view's middle runs ahead of it, on the side it is heading for; the
/// lead is zero for a still target and capped for a fast one.
#[test]
fn the_camera_leads_a_moving_target_and_not_a_still_one() {
    let mut f = cam_rig();
    let base = fit().zoom + 2.5;
    let mut p = [600.0, 300.0];
    f.follow(p, Some(base), 0.0);
    assert_eq!(f.lead(0.0), [0.0; 2]);
    let mut t = settle(&mut f, p, 0.0, 30.0);
    for dir in [1.0, -1.0] {
        for _ in 0..300 {
            t += DT;
            p[0] += dir * 45.0 / base.exp2() * DT;
            f.fix(p, t);
            f.step(t);
        }
        let o = offset(&f.camera(t), p);
        assert!(
            -dir * o[0] > 15.0,
            "heading {dir}: the target is {} px from the middle, not behind it",
            o[0]
        );
        let l = f.lead(t);
        assert!(
            (l[0] - dir * 54.0).abs() < 4.0 && l[1].abs() < 1e-6,
            "{l:?}"
        );
    }
    // far over the speed cap: the lead stops at its cap
    for _ in 0..40 {
        t += DT;
        p[0] += 900.0 / base.exp2() * DT;
        f.fix(p, t);
        f.step(t);
        let l = f.lead(t);
        assert!(l[0].hypot(l[1]) <= f.spec().lead.max + 1e-9);
    }
    let l = f.lead(t);
    assert!(l[0].hypot(l[1]) > f.spec().lead.max - 1e-6, "at the cap");
    // a jump: no lead along it
    p[1] += 400.0 / base.exp2();
    t += DT;
    f.fix(p, t);
    assert_eq!(f.lead(t), [0.0; 2], "a jump is not a velocity");
    // still: the lead goes, the target is centered, and no frame is asked
    let t = settle(&mut f, p, t, 30.0);
    assert_eq!(f.lead(t), [0.0; 2]);
    let o = offset(&f.camera(t), p);
    assert!(o[0].abs() < 0.01 && o[1].abs() < 0.01, "centred ({o:?})");
}

/// (6) The lead turns sharply (a right angle, then a reversal, at the speed cap) and the camera's value and velocity stay
/// continuous at every frame through it, with the target in the dead zone.
#[test]
fn the_camera_is_continuous_when_the_lead_turns_sharply() {
    let mut f = cam_rig();
    let base = fit().zoom + 2.5;
    let spec = f.spec();
    let mut p = [600.0, 300.0];
    f.follow(p, Some(base), 0.0);
    let mut t = settle(&mut f, p, 0.0, 30.0);
    let v = spec.speed_cap / base.exp2();
    let mut turned = 0.0f64;
    for (dx, dy) in [(1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (-1.0, 0.0), (1.0, 0.0)] {
        let before = f.lead(t);
        for n in 0..150 {
            t += DT;
            p = [p[0] + dx * v * DT, p[1] + dy * v * DT];
            let (v0, v1) = around(&mut f, t, |f| {
                f.fix(p, t);
                f.step(t);
            });
            same_speed(v0, v1, &format!("heading {dx} {dy}, frame {n}"));
            let o = offset(&f.camera(t), p);
            assert!(
                o[0].abs() <= spec.dead_zone[0] && o[1].abs() <= spec.dead_zone[1],
                "heading {dx} {dy}, frame {n}: {o:?} px from the middle"
            );
        }
        let after = f.lead(t);
        turned = turned.max((after[0] - before[0]).hypot(after[1] - before[1]));
    }
    assert!(turned > 100.0, "the lead turned right round ({turned} px)");
}

/// A host that lays out every frame says the same size every frame: that is no resize, and the follow stands. A real
/// one keeps it too, the target still the camera's.
#[test]
fn a_resize_keeps_the_follow() {
    let mut f = cam_rig();
    let at = [800.0, 330.0];
    f.follow(at, Some(fit().zoom + 2.0), 0.0);
    let mut t = 0.0;
    for _ in 0..90 {
        t += DT;
        f.resize(CARD, t);
        f.fix(at, t);
        f.step(t);
        assert!(f.following(), "the same size ended the follow at {t:.2} s");
    }
    let before = f.camera(t);
    let wide = [CARD[0] + 200.0, CARD[1] + 40.0];
    f.resize(wide, t);
    let after = f.camera(t);
    assert!(f.following(), "a wider window ended the follow");
    assert_eq!(after.size, wide);
    assert!(
        (after.centre[0] - before.centre[0]).hypot(after.centre[1] - before.centre[1]) < 1e-6,
        "the middle holds: {before:?} to {after:?}"
    );
    settle(&mut f, at, t, 30.0);
    let end = f.camera(1e3).to_screen(at);
    assert!(
        (end[0] - wide[0] * 0.5).hypot(end[1] - wide[1] * 0.5) < 1.0,
        "the target rests in the new middle: {end:?}"
    );
}

/// A feed's fix that is no number is dropped: no panic, and the camera goes on with the last good one.
#[test]
fn a_fix_that_is_no_number_is_dropped() {
    let mut f = cam_rig();
    f.follow([800.0, 330.0], Some(fit().zoom + 2.0), 0.0);
    for (k, bad) in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY]
        .into_iter()
        .enumerate()
    {
        let t = 0.1 * (k + 1) as f64;
        f.fix([bad, 330.0], t);
        f.fix([800.0, bad], t);
        f.fix([800.0, 330.0], bad);
        f.follow([bad, 330.0], None, t);
        f.step(t);
        let cam = f.camera(t);
        assert!(
            cam.zoom.is_finite() && cam.centre.iter().all(|c| c.is_finite()),
            "{bad}: {cam:?}"
        );
    }
    assert!(f.following());
    f.follow([800.0, 330.0], Some(f64::NAN), 0.5);
    assert!(f.camera(0.6).zoom.is_finite(), "a zoom that is no number");
    settle(&mut f, [800.0, 330.0], 0.6, 30.0);
}

/// A trail or a recentering with no end waits for nothing: a still target asks for no frame.
#[test]
fn an_endless_trail_still_comes_to_rest() {
    for spec in [
        FollowSpec {
            trail_secs: f64::INFINITY,
            ..FollowSpec::DEFAULT
        },
        FollowSpec {
            recentre: f64::INFINITY,
            ..FollowSpec::DEFAULT
        },
    ] {
        let mut f = FollowCam::new(cam_rig().map().clone(), spec);
        f.follow([800.0, 330.0], None, 0.0);
        settle(&mut f, [800.0, 330.0], 0.0, 30.0);
    }
}

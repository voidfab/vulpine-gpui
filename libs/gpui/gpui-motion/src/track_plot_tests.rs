//! The track plot's rules: tags that never overlap and never jitter, a lost track that lets go, and a still plot where
//! only the sweep asks for frames.

use super::lead::DASHES_MAX;
use super::*;
use crate::callout::TagBox;

pub(super) const FRAME: TagBox = TagBox::new(0.0, 0.0, 840.0, 460.0);
pub(super) const TAG: (f32, f32) = (140.0, 22.0);
pub(super) const DT: f64 = 1.0 / 60.0;

pub(super) fn plot(now: f64) -> TrackPlot {
    TrackPlot::new(
        PlotSpec::new((420.0, 230.0), 200.0),
        CalloutSpec::new(FRAME),
        now,
    )
}

/// A deterministic wobble in -1..1 for track `i` at step `n`.
pub(super) fn wobble(i: u32, n: u32, salt: u32) -> f32 {
    hash01(i.wrapping_mul(7919) ^ n.wrapping_mul(104_729) ^ salt) * 2.0 - 1.0
}

fn hash01(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    (x & 0x00ff_ffff) as f32 / 16_777_216.0
}

/// Twelve tracks at step `n`: nine orbiting the center at their own radius and speed, one hovering on the middle line,
/// and two side by side at one height, all wobbling a little (a real feed's noise).
pub(super) fn twelve(n: u32) -> Vec<(u32, (f32, f32))> {
    let t = n as f32 / 60.0;
    let mut out = Vec::new();
    for i in 0..9u32 {
        let r = 50.0 + 17.0 * i as f32;
        let w = (0.25 + 0.05 * i as f32) * if i % 2 == 0 { 1.0 } else { -1.0 };
        let a = w * t + i as f32 * 0.7;
        out.push((
            i,
            (
                420.0 + r * a.sin() + 1.5 * wobble(i, n, 1),
                230.0 - r * a.cos() + 1.5 * wobble(i, n, 2),
            ),
        ));
    }
    // on the middle line, drifting across it and back by a few units
    out.push((
        9,
        (
            420.0 + 4.0 * (t * 2.0).sin() + 3.0 * wobble(9, n, 1),
            90.0 + 3.0 * wobble(9, n, 2),
        ),
    ));
    // two tracks flying together, a hair apart in height
    out.push((10, (300.0, 330.0 + 3.0 * wobble(10, n, 2))));
    out.push((11, (330.0, 330.0 + 3.0 * wobble(11, n, 2))));
    out
}

#[test]
fn twelve_tracks_over_600_steps_never_overlap_their_tags_and_never_jitter() {
    let mut p = plot(0.0);
    let mut last: Vec<Option<(Side, f32)>> = vec![None; 12];
    // per tag: the steps it changed sides at, and its jumps (step, direction)
    let mut flips: Vec<Vec<u32>> = vec![Vec::new(); 12];
    let mut jumps: Vec<Vec<(u32, f32)>> = vec![Vec::new(); 12];
    for n in 0..600u32 {
        let now = f64::from(n) * DT;
        for (id, at) in twelve(n) {
            p.update(id, at, TAG, now);
        }
        let tags = p.marks(now).tags;
        assert_eq!(tags.len(), 12, "step {n}: every track has a tag");
        for (a, ta) in tags.iter().enumerate() {
            assert!(
                FRAME.holds(&ta.placed.tag, p.tags.margin),
                "step {n}: tag {} leaves the frame: {:?}",
                ta.id,
                ta.placed.tag
            );
            for tb in &tags[a + 1..] {
                assert!(
                    !ta.placed.tag.overlaps(&tb.placed.tag),
                    "step {n}: tags {} and {} overlap",
                    ta.id,
                    tb.id
                );
            }
            // the leader starts at the blip itself
            let at = p.position(ta.id).expect("shown");
            assert_eq!(ta.placed.leader[0], at, "step {n}: tag {} leader", ta.id);
            let i = ta.id as usize;
            if let Some((side, y)) = last[i] {
                if side != ta.placed.side {
                    flips[i].push(n);
                }
                let dy = ta.placed.tag.y - y;
                if dy.abs() > TAG.1 * 0.5 {
                    jumps[i].push((n, dy.signum()));
                }
            }
            last[i] = Some((ta.placed.side, ta.placed.tag.y));
        }
    }
    for i in 0..12 {
        for w in flips[i].windows(2) {
            assert!(
                w[1] - w[0] >= 60,
                "tag {i} changed sides at steps {} and {}: it jitters",
                w[0],
                w[1]
            );
        }
        for w in jumps[i].windows(2) {
            assert!(
                !(w[1].1 != w[0].1 && w[1].0 - w[0].0 < 30),
                "tag {i} jumped one way at step {} and back at step {}: it jitters",
                w[0].0,
                w[1].0
            );
        }
    }
}

#[test]
fn a_wobbling_point_keeps_its_tag_still() {
    let mut p = plot(0.0);
    p.update(1, (300.0, 200.0), TAG, 0.0);
    let first = p.tags()[0].placed.tag;
    for n in 1..240u32 {
        let at = (300.0 + 4.0 * wobble(1, n, 1), 200.0 + 4.0 * wobble(1, n, 2));
        p.update(1, at, TAG, f64::from(n) * DT);
        assert_eq!(
            p.tags()[0].placed.tag,
            first,
            "step {n}: a wobble inside the band moved the tag"
        );
    }
    // a real move carries it
    p.update(1, (300.0, 260.0), TAG, 5.0);
    assert!(p.tags()[0].placed.tag.y > first.y + 40.0);
}

#[test]
fn a_lost_track_drops_to_a_dashed_last_known_line_and_asks_no_frame_after_its_fade() {
    let mut p = plot(0.0);
    p.pause_sweep(0.0);
    for n in 0..60u32 {
        let now = f64::from(n) * DT;
        p.update(1, (300.0 + n as f32 * 2.0, 200.0), TAG, now);
        p.update(2, (500.0, 300.0), TAG, now);
    }
    let lost_at = 1.0;
    p.lose(1, lost_at);
    let mid = p.marks(lost_at + p.spec.lost_secs * 0.5);
    let lk = mid
        .lost
        .iter()
        .find(|l| l.id == 1)
        .expect("a last-known line");
    assert!(lk.alpha > 0.0 && lk.alpha < 1.0, "half faded: {}", lk.alpha);
    assert!(
        lk.dashes.len() >= 5,
        "dashed along its path: {}",
        lk.dashes.len()
    );
    assert_eq!(lk.at, (418.0, 200.0), "marked where it was last seen");
    assert!(
        mid.blips.iter().all(|b| b.id != 1),
        "no live blip for a lost track"
    );
    assert!(p.asks(lost_at + p.spec.lost_secs * 0.5).tracks >= 1);
    // the lock and the trails of both tracks have long settled by then
    let after = lost_at + p.spec.lost_secs + 0.01;
    assert_eq!(
        p.asks(after),
        Asks::default(),
        "after its fade nothing asks"
    );
    let m = p.marks(after);
    assert!(m.lost.is_empty() && m.tags.iter().all(|t| t.id != 1));
    assert!(p.step(after), "step forgets it");
    assert_eq!(p.ids(), vec![2]);
    assert_eq!(p.tags().len(), 1);
}

#[test]
fn only_the_sweep_asks_for_frames_when_tracks_are_still_and_it_pauses_to_zero() {
    let mut p = plot(0.0);
    p.draw_rings(0.0);
    let mut n = 0u32;
    // six tracks come in and move for two seconds
    while f64::from(n) * DT < 2.0 {
        let now = f64::from(n) * DT;
        for i in 0..6u32 {
            p.update(
                i,
                (300.0 + 30.0 * i as f32 + n as f32, 150.0 + 25.0 * i as f32),
                TAG,
                now,
            );
        }
        assert!(p.asks(now).tracks > 0, "moving tracks ask");
        n += 1;
    }
    let stopped = f64::from(n - 1) * DT;
    // then sit still (the feed still reports them, in place)
    let settled = stopped + p.spec.trail_secs() + 0.05;
    for k in 0..30 {
        let now = stopped + f64::from(k) * 0.1;
        for i in 0..6u32 {
            let at = p.position(i).expect("shown");
            p.update(i, at, TAG, now);
        }
    }
    let asks = p.asks(settled);
    assert_eq!(
        asks,
        Asks {
            rings: false,
            sweep: true,
            tracks: 0
        },
        "only the sweep asks once the trails have faded"
    );
    // the sweep moves the glow; nothing else moves
    let (a, b) = (p.marks(settled), p.marks(settled + 0.5));
    assert_ne!(a.sweep, b.sweep);
    assert_eq!(
        (&a.trails, &a.locks, &a.tags),
        (&b.trails, &b.locks, &b.tags)
    );
    p.pause_sweep(settled);
    assert!(!p.needs_frame(settled + 0.01), "paused: 0 frames");
    assert_eq!(
        p.marks(settled + 1.0),
        p.marks(settled + 9.0),
        "a paused plot is a still picture"
    );
    p.resume_sweep(settled + 9.0);
    assert!(p.needs_frame(settled + 9.1));
    assert!(
        (p.sweep_angle(settled + 9.0) - p.sweep_angle(settled + 1.0)).abs() < 1e-5,
        "it turns on from where it stopped"
    );
}

#[test]
fn a_new_track_locks_on_with_closing_brackets_then_lets_go() {
    let mut p = plot(0.0);
    p.pause_sweep(0.0);
    p.update(7, (400.0, 200.0), TAG, 0.0);
    let s = p.spec;
    let open = p.marks(0.0).locks[0];
    let shut = p.marks(s.lock_secs + 0.1).locks[0];
    assert!(
        open.half > shut.half * 1.5,
        "the brackets close in: {} -> {}",
        open.half,
        shut.half
    );
    assert!((shut.half - s.lock_half).abs() < 1e-3);
    assert_eq!(shut.segments().len(), 8);
    assert!(p.needs_frame(s.lock_secs + s.lock_hold));
    assert!(
        p.marks(s.lock_end() + 0.01).locks.is_empty(),
        "then lets go"
    );
    assert!(!p.needs_frame(s.lock_end() + 0.01));
    // a picked track keeps its brackets, still
    p.pick(Some(7));
    let a = p.marks(5.0).locks;
    assert_eq!(a.len(), 1);
    assert_eq!(a, p.marks(6.0).locks);
    assert!(!p.needs_frame(6.0));
}

#[test]
fn the_rings_draw_inner_first_then_rest() {
    let mut p = plot(0.0);
    p.pause_sweep(0.0);
    p.draw_rings(0.0);
    let early = p.marks(0.2).rings;
    assert!(early[0].upto > early[3].upto, "inner first: {early:?}");
    assert!(p.needs_frame(0.5));
    let done = p.marks(p.spec.ring_secs).rings;
    assert!(done.iter().all(|r| (r.upto - 1.0).abs() < 1e-6), "{done:?}");
    assert!((done[3].radius - 200.0).abs() < 1e-4);
    assert!(!p.needs_frame(p.spec.ring_secs));
}

#[test]
fn a_trail_fades_by_persistence_and_the_sweep_lights_what_it_passes() {
    let s = PlotSpec::new((0.0, 0.0), 100.0);
    assert!((s.trail_alpha(1.0 / 60.0) - 0.93).abs() < 1e-4);
    assert_eq!(s.trail_alpha(s.trail_secs() + 0.01), 0.0);
    assert!(
        s.trail_secs() > 1.4 && s.trail_secs() < 1.8,
        "{}",
        s.trail_secs()
    );
    let mut p = TrackPlot::new(s, CalloutSpec::new(FRAME), 0.0);
    p.pause_sweep(0.0);
    // a blip straight up is lit as the sweep (paused at up) sits on it; one a half turn behind is cool
    p.update(1, (0.0, -50.0), TAG, 0.0);
    p.update(2, (0.0, 50.0), TAG, 0.0);
    let m = p.marks(0.0);
    let glow = |id| {
        m.blips
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.glow)
            .expect("blip")
    };
    assert!(glow(1) > 0.99, "{}", glow(1));
    assert!(glow(2) < 0.2, "{}", glow(2));
}

#[test]
fn dashes_run_along_the_path_on_and_off() {
    let d = dashes(&[(0.0, 0.0), (20.0, 0.0), (20.0, 20.0)], 6.0, 4.0);
    let on: f32 = d.iter().map(|[a, b]| (b.0 - a.0).hypot(b.1 - a.1)).sum();
    assert!((on - 24.0).abs() < 1e-3, "40 units at 6 on / 4 off: {on}");
    assert_eq!(d[0], [(0.0, 0.0), (6.0, 0.0)]);
    assert!(dashes(&[(1.0, 1.0)], 6.0, 4.0).is_empty());
}

/// A view moves every mark by the same rule, `at * scale + offset`, and keeps the brackets, dashes and tags at
/// their screen size: a scaled plot's marks are the plain plot's points projected, within a hundredth of a unit.
#[test]
fn a_view_projects_every_mark_and_keeps_screen_sizes() {
    let view = PlotView::new(2.75, (-310.5, 47.25));
    let mut plain = plot(0.0);
    let mut seen = plot(0.0);
    seen.set_view(view);
    assert_eq!(seen.view(), view);
    plain.pause_sweep(0.0);
    seen.pause_sweep(0.0);
    for n in 0..90u32 {
        let t = f64::from(n) * DT;
        for (id, at) in twelve(n).into_iter().take(4) {
            if id == 3 && n >= 60 {
                continue;
            }
            plain.update(id, at, TAG, t);
            seen.update(id, at, TAG, t);
        }
        if n == 60 {
            plain.lose(3, t);
            seen.lose(3, t);
        }
    }
    let now = 90.0 * DT;
    let (a, b) = (plain.marks(now), seen.marks(now));
    let near = |p: (f32, f32), q: (f32, f32)| {
        let s = view.show(p);
        (s.0 - q.0).abs() < 0.01 && (s.1 - q.1).abs() < 0.01
    };
    assert_eq!(a.blips.len(), b.blips.len());
    for (p, q) in a.blips.iter().zip(&b.blips) {
        assert!(
            near(p.at, q.at),
            "blip {} at {:?} shows at {:?}",
            p.id,
            p.at,
            q.at
        );
    }
    for (p, q) in a.trails.iter().zip(&b.trails) {
        assert_eq!(p.points.len(), q.points.len());
        for (x, y) in p.points.iter().zip(&q.points) {
            assert!(near(x.0, y.0), "trail point");
            assert_eq!(x.1, y.1, "a trail keeps its light");
        }
    }
    for (p, q) in a.locks.iter().zip(&b.locks) {
        assert!(near(p.at, q.at), "lock");
        assert_eq!(p.half, q.half, "a lock keeps its screen size");
    }
    let lost = &b.lost[0];
    assert!(near(a.lost[0].at, lost.at), "last known");
    // a dash is cut into pieces where the path bends: pieces that touch make one dash, and every whole dash runs the
    // dash's length on screen (a scaled dash would run 2.75 times as long)
    let mut whole: Vec<f32> = Vec::new();
    let mut end: Option<(f32, f32)> = None;
    for d in &lost.dashes {
        let piece = (d[1].0 - d[0].0).hypot(d[1].1 - d[0].1);
        match (end, whole.last_mut()) {
            (Some(e), Some(w)) if (e.0 - d[0].0).hypot(e.1 - d[0].1) < 1e-3 => *w += piece,
            _ => whole.push(piece),
        }
        end = Some(d[1]);
    }
    assert!(
        whole.len() > 2,
        "the lost path is dashed ({} dashes)",
        whole.len()
    );
    for len in &whole[..whole.len() - 1] {
        assert!(
            (len - seen.spec.dash.0).abs() < 0.01,
            "a dash keeps its screen length, {len}"
        );
    }
    for t in &b.tags {
        let blip = b.blips.iter().find(|x| x.id == t.id).map(|x| x.at);
        let at = blip.unwrap_or(lost.at);
        assert_eq!(t.placed.leader[0], at, "a leader starts at its shown point");
        let f = seen.tags.frame;
        assert!(
            t.placed.tag.x >= f.x && t.placed.tag.right() <= f.right(),
            "tags stay in the frame"
        );
    }
    assert_eq!(PlotView::default(), PlotView::IDENTITY);
    assert_eq!(PlotView::IDENTITY.show((3.5, -2.0)), (3.5, -2.0));
}

/// A lost track's line costs what can be seen of it: on a map zoomed far in, only the stretch near the plot and its
/// tags' frame is dashed, and the dashes keep their places along the line.
#[test]
fn a_lost_line_is_dashed_only_where_it_can_be_seen() {
    let lost = |scale: f64| {
        let mut p = plot(0.0);
        for n in 0..5u32 {
            p.update(1, (320.0 + 50.0 * n as f32, 230.0), TAG, f64::from(n) * 0.1);
        }
        // the point (420, 230) stays in the middle
        p.set_view(PlotView::new(
            scale,
            (420.0 * (1.0 - scale), 230.0 * (1.0 - scale)),
        ));
        p.lose(1, 0.5);
        p.marks(0.6).lost.remove(0).dashes
    };
    let plain = lost(1.0);
    let path: Vec<_> = (0..5).map(|n| (320.0 + 50.0 * n as f32, 230.0)).collect();
    assert_eq!(
        plain,
        dashes(&path, 6.0, 4.0),
        "in sight: every dash as ever"
    );
    for scale in [1e3, 1e4, 1e6] {
        let seen = lost(scale);
        assert!(
            (300..500).contains(&seen.len()),
            "{} dashes at {scale}",
            seen.len()
        );
        for [a, b] in &seen {
            assert!((-1600.0..2440.0).contains(&a.0), "{a:?} at {scale}");
            assert!(b.0 > a.0 && b.0 - a.0 < 6.1, "{a:?} to {b:?} at {scale}");
        }
    }
}

/// However long the path, the dashes end. (The second path is one f32 cannot step along: it ran out of memory before
/// there was a limit, so it comes after the first.)
#[test]
fn dashes_have_a_limit() {
    let many = dashes(&[(0.0, 0.0), (1e6, 0.0)], 1.0, 1.0).len();
    assert!(many <= DASHES_MAX, "{many}");
    assert!(dashes(&[(0.0, 0.0), (1e9, 0.0)], 1.0, 1.0).len() <= DASHES_MAX);
    assert!(dashes(&[(0.0, 0.0), (f32::INFINITY, 0.0)], 6.0, 4.0).is_empty());
}

/// The spec's edges: no time to fade is gone at once and never a light that is no number, no rings is no rings, and a
/// frame without end is no endless column of slots.
#[test]
fn a_spec_at_its_edges_draws_nothing_odd() {
    let mut p = plot(0.0);
    p.spec.lost_secs = 0.0;
    p.spec.rings = 0;
    p.update(1, (400.0, 200.0), TAG, 0.0);
    p.update(1, (420.0, 200.0), TAG, 0.1);
    p.lose(1, 0.2);
    let m = p.marks(0.2);
    assert!(m.lost.iter().all(|l| l.alpha.is_finite()), "{:?}", m.lost);
    assert!(
        m.tags.iter().all(|t| t.placed.alpha.is_finite()),
        "{:?}",
        m.tags
    );
    assert!(m.rings.is_empty(), "{:?}", m.rings);
    assert!(p.marks(0.3).lost.is_empty());
    // a tag of no height with no gap: every pitch fits, but the slots end
    let mut tall = TrackPlot::new(
        PlotSpec::new((420.0, 230.0), 200.0),
        CalloutSpec {
            gap: 1e-6,
            ..CalloutSpec::new(TagBox::new(0.0, 0.0, 840.0, 4600.0))
        },
        0.0,
    );
    tall.update(1, (400.0, 200.0), (140.0, 0.0), 0.0);
    assert_eq!(tall.marks(0.1).tags.len(), 1);
}

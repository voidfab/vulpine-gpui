use super::*;

/// Whether `p` is in `r`, its edges included.
fn inside(r: &Rect, p: [f32; 2]) -> bool {
    let (x, y) = (f64::from(p[0]), f64::from(p[1]));
    x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
}

/// The magic page's PULSE layout: the event log (source) and the turns count (target), design px.
const LOG: Rect = Rect::new(32.0, 392.0, 600.0, 460.0);
const TURNS: Rect = Rect::new(656.0, 92.0, 240.0, 136.0);

/// Boxes on every side of each other, near and far, so the facing edge is found each way.
fn layouts() -> Vec<(Rect, Rect)> {
    let mut out = vec![
        (LOG, TURNS),
        (TURNS, LOG),
        (
            Rect::new(0.0, 0.0, 100.0, 80.0),
            Rect::new(900.0, 10.0, 60.0, 60.0),
        ),
        (
            Rect::new(900.0, 10.0, 60.0, 60.0),
            Rect::new(0.0, 0.0, 100.0, 80.0),
        ),
        (
            Rect::new(10.0, 10.0, 200.0, 50.0),
            Rect::new(40.0, 700.0, 120.0, 90.0),
        ),
        (
            Rect::new(40.0, 700.0, 120.0, 90.0),
            Rect::new(10.0, 10.0, 200.0, 50.0),
        ),
    ];
    // and a ring of targets round one source
    for k in 0..12 {
        let a = f64::from(k) / 12.0 * std::f64::consts::TAU;
        out.push((
            Rect::new(600.0, 400.0, 160.0, 90.0),
            Rect::new(
                640.0 + 520.0 * a.cos(),
                420.0 + 360.0 * a.sin(),
                110.0,
                70.0,
            ),
        ));
    }
    out
}

fn times(s: &Skein) -> Vec<f32> {
    let end = s.settles_at();
    (0..=400)
        .map(|i| i as f32 / 400.0 * (end + 0.2) - 0.1)
        .collect()
}

#[test]
fn every_strand_starts_in_the_source_box_and_ends_in_the_target_box() {
    for (n, (src, dst)) in layouts().into_iter().enumerate() {
        for seed in [1u32, 7, 0xdead_beef] {
            let s = Skein::new(src, dst, seed, SkeinShape::THREADS);
            assert_eq!(
                s.len(),
                SkeinShape::THREADS.strands,
                "layout {n}: every strand asked for is made"
            );
            for i in 0..s.len() {
                let a = s.point(i, 0.0);
                let b = s.point(i, 1.0);
                assert!(
                    inside(&src, a),
                    "layout {n} seed {seed} strand {i}: starts at {a:?}, outside {src:?}"
                );
                assert!(
                    inside(&dst, b),
                    "layout {n} seed {seed} strand {i}: ends at {b:?}, outside {dst:?}"
                );
            }
            // and the frames agree: a strand's first vertex at departure is in the source, its head on arrival in the
            // target
            let mut f = StrandFrame::default();
            for t in times(&s) {
                s.frame(t, &mut f);
                for span in &f.spans {
                    let head = f.vertices[span.first + span.len - 1];
                    if span.arrived {
                        assert!(
                            inside(&dst, [head.x, head.y]),
                            "layout {n} t {t}: an arrived head sits in the target"
                        );
                    }
                    if span.head_u <= 1e-6 {
                        assert!(
                            inside(&src, [head.x, head.y]),
                            "layout {n} t {t}: a head at 0 sits in the source"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn strands_leave_the_source_by_the_edge_that_faces_the_target() {
    // the log sits below and left of the turns count, further below than aside: the strands leave its top edge
    let s = Skein::new(LOG, TURNS, 3, SkeinShape::THREADS);
    for i in 0..s.len() {
        let a = s.point(i, 0.0);
        assert!(
            (f64::from(a[1]) - LOG.y).abs() < 1.0,
            "strand {i} leaves the log's top edge, not {a:?}"
        );
        // and moves up, out of the box, at once
        assert!(
            s.point(i, 0.05)[1] < a[1],
            "strand {i} heads out of the box"
        );
    }
}

#[test]
fn the_same_seed_gives_the_same_strands_and_another_seed_others() {
    let a = Skein::new(LOG, TURNS, 42, SkeinShape::THREADS);
    let b = Skein::new(LOG, TURNS, 42, SkeinShape::THREADS);
    let c = Skein::new(LOG, TURNS, 43, SkeinShape::THREADS);
    let (mut fa, mut fb, mut fc) = (
        StrandFrame::default(),
        StrandFrame::default(),
        StrandFrame::default(),
    );
    let mut differs = false;
    for t in times(&a) {
        a.frame(t, &mut fa);
        b.frame(t, &mut fb);
        c.frame(t, &mut fc);
        assert_eq!(fa, fb, "the same seed draws the same frame at {t}");
        differs |= fa != fc;
    }
    assert!(differs, "another seed draws other strands");
    assert_eq!(a.settles_at(), b.settles_at());
    assert_eq!(a.first_arrival(), b.first_arrival());
}

#[test]
fn heads_only_move_forward_along_each_strand() {
    for (src, dst) in layouts() {
        let s = Skein::new(src, dst, 11, SkeinShape::THREADS);
        let ts = times(&s);
        for i in 0..s.len() {
            let mut last = -1.0f32;
            for &t in &ts {
                let u = s.head_u(i, t);
                assert!((0.0..=1.0).contains(&u), "head {i} at {u} off its strand");
                assert!(u >= last, "head {i} went back from {last} to {u} at {t}");
                last = u;
            }
            assert_eq!(last, 1.0, "head {i} reaches the end");
        }
        // inside a frame each strand's vertices run from its tail to its head, the head the last and brightest
        let mut f = StrandFrame::default();
        for &t in &ts {
            s.frame(t, &mut f);
            for span in &f.spans {
                let vs = f.strand(span);
                let head = vs[vs.len() - 1];
                let at = s.point(span.strand, span.head_u);
                assert!(
                    (head.x - at[0]).abs() < 1e-3 && (head.y - at[1]).abs() < 1e-3,
                    "the head is the last vertex"
                );
                assert!(
                    vs.iter().all(|v| v.alpha <= head.alpha + 1e-6),
                    "the head is the brightest"
                );
                assert!(
                    vs.windows(2).all(|w| w[0].alpha <= w[1].alpha + 1e-6),
                    "the tail fades toward its end"
                );
            }
        }
    }
}

#[test]
fn heads_arrive_in_a_ripple_and_the_count_only_rises() {
    let s = Skein::new(LOG, TURNS, 5, SkeinShape::THREADS);
    assert!(s.first_arrival() > 0.0);
    assert!(
        s.last_arrival() - s.first_arrival() > 0.15,
        "the heads arrive over a spell, not at once"
    );
    assert!(s.last_arrival() < s.settles_at());
    let mut last = 0usize;
    for t in times(&s) {
        let n = s.arrived(t);
        assert!(n >= last, "arrivals only rise");
        last = n;
    }
    assert_eq!(s.arrived(s.first_arrival() - 1e-3), 0);
    assert!(s.arrived(s.first_arrival() + 1e-3) >= 1);
    assert_eq!(s.arrived(s.last_arrival()), s.len());
}

#[test]
fn no_frame_is_asked_once_the_last_tail_has_faded() {
    for (src, dst) in layouts() {
        let s = Skein::new(src, dst, 9, SkeinShape::THREADS);
        let end = s.settles_at();
        let mut f = StrandFrame::default();
        // just before the end a tail is still in view, and frames are asked
        assert!(s.needs_frame(end - 0.01));
        s.frame(end - 0.01, &mut f);
        assert!(!f.is_empty(), "a tail is in view just before the end");
        // from the end on: nothing to draw, no frame asked
        for t in [end, end + 1e-4, end + 0.5, end + 60.0] {
            assert!(
                !s.needs_frame(t),
                "no frame asked at {t} (settles at {end})"
            );
            s.frame(t, &mut f);
            assert!(f.is_empty(), "nothing drawn at {t}");
            assert!(f.vertices.is_empty());
        }
        // and frames are asked for the whole flight before it
        assert!(times(&s)
            .into_iter()
            .filter(|t| (0.0..end).contains(t))
            .all(|t| s.needs_frame(t)));
    }
}

#[test]
fn the_cap_holds_however_many_strands_and_segments_are_asked() {
    let greedy = SkeinShape {
        strands: 100_000,
        segments: 10_000,
        ..SkeinShape::THREADS
    };
    let s = Skein::new(LOG, TURNS, 1, greedy);
    assert_eq!(s.len(), MAX_STRANDS, "strands cut at the cap");
    assert_eq!(s.shape().segments, MAX_SEGMENTS, "segments cut at the cap");
    let mut f = StrandFrame::default();
    let mut most = 0usize;
    for t in times(&s) {
        s.frame(t, &mut f);
        assert!(f.spans.len() <= MAX_STRANDS);
        assert!(
            f.spans.iter().all(|sp| sp.len <= MAX_SEGMENTS + 1),
            "a strand's vertices within the cap"
        );
        assert!(
            f.segments() <= MAX_STRANDS * MAX_SEGMENTS,
            "segments within the cap"
        );
        assert!(f.vertices.len() <= MAX_STRANDS * (MAX_SEGMENTS + 1));
        most = most.max(f.segments());
    }
    assert!(
        most > MAX_STRANDS * MAX_SEGMENTS / 2,
        "mid-flight the frame runs near the cap: {most}"
    );
    // and a shape under the cap is kept as asked, never padded; none at all draws nothing and asks nothing
    let small = SkeinShape {
        strands: 12,
        segments: 6,
        ..SkeinShape::THREADS
    };
    let s = Skein::new(LOG, TURNS, 1, small);
    assert_eq!((s.len(), s.shape().segments), (12, 6));
    let none = Skein::new(
        LOG,
        TURNS,
        1,
        SkeinShape {
            strands: 0,
            ..SkeinShape::THREADS
        },
    );
    assert_eq!(none.len(), 0);
    assert!(!none.needs_frame(0.0));
}

#[test]
fn the_bundle_twists_once_in_flight() {
    // half a turn: a strand on one side of the bundle's spine before mid-flight is on the other side after it
    let s = Skein::new(LOG, TURNS, 21, SkeinShape::THREADS);
    let crossed = (0..s.len())
        .filter(|&i| {
            let side = |u: f32| s.offset(i, u).signum();
            side(0.2) != side(0.8)
        })
        .count();
    assert!(
        crossed * 10 >= s.len() * 6,
        "most strands cross the spine once: {crossed} of {}",
        s.len()
    );
    // and the bundle is narrow at both ends and widest in flight
    let width = |u: f32| {
        (0..s.len())
            .map(|i| s.offset(i, u).abs())
            .fold(0.0f32, f32::max)
    };
    assert!(width(0.0) < 1e-3 && width(1.0) < 1e-3);
    assert!(width(0.5) > SkeinShape::THREADS.spread * 0.5);
}

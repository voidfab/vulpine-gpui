//! The feed looks: each is deterministic for a frame and a seed; the heat ramp is monotone in luma and its hot spot
//! sits on the frame's maximum; every look keeps the frame's size and leaves the source untouched; with no look picked
//! the reader does no extra work; each look stays under its 4 ms budget at 640 x 360.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use super::*;
use crate::video_feed::{Decoder, Footage, Timed};

const W: usize = 640;
const H: usize = 360;

/// A seeded test picture: a soft gradient, two warm blobs (the first the brighter) and a bright square with hard
/// edges, plus a little seeded noise, so every look has something to do.
fn picture(seed: u64) -> Nv12 {
    let mut s = seed | 1;
    let mut frame = Nv12::from_luma(W, H, |x, y| {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let noise = (s % 7) as f32 - 3.0;
        let (fx, fy) = (x as f32, y as f32);
        let blob = |cx: f32, cy: f32, r: f32, peak: f32| {
            peak * (-((fx - cx).powi(2) + (fy - cy).powi(2)) / (2.0 * r * r)).exp()
        };
        let ground = 30.0 + 40.0 * fx / W as f32;
        let square = if (420..500).contains(&x) && (60..140).contains(&y) {
            90.0
        } else {
            0.0
        };
        (ground
            + blob(180.0, 200.0, 40.0, 150.0)
            + blob(470.0, 260.0, 30.0, 110.0)
            + square
            + noise)
            .clamp(0.0, 255.0) as u8
    });
    // a little color, so the plain copy and the monitor carry chroma through
    for (i, v) in frame.uv.iter_mut().enumerate() {
        *v = 128 + (i % 17) as u8;
    }
    frame
}

fn develop(looks: &LookSet, pick: LookPick, src: &Nv12, at: Moment) -> (Nv12, LookMarks) {
    let mut out = Nv12::new(src.width, src.height);
    let marks = looks.develop(pick, &src.view(), &mut out.view_mut(), at);
    (out, marks)
}

fn every_pick() -> Vec<LookPick> {
    let mut picks: Vec<LookPick> = LookKind::ALL.iter().map(|k| LookPick::one(*k)).collect();
    picks.push(LookPick::split(LookKind::Heat, LookKind::Night, 0.5));
    picks.push(LookPick::split(LookKind::Plain, LookKind::Edges, 0.37));
    picks.push(LookPick::split(LookKind::Monitor, LookKind::Heat, 0.61));
    picks
}

const AT: Moment = Moment {
    pts: 1.25,
    number: 37,
    seed: 0x5eed,
};

#[test]
fn each_look_is_deterministic_for_a_frame_and_a_seed() {
    let looks = LookSet::default();
    let src = picture(7);
    for pick in every_pick() {
        let (a, ma) = develop(&looks, pick, &src, AT);
        let (b, mb) = develop(&looks, pick, &src, AT);
        assert_eq!(a, b, "{pick:?} drew two different frames");
        assert_eq!(ma, mb, "{pick:?} found two different things");
        if !pick.is_plain() {
            assert_ne!(a, src, "{pick:?} changed nothing");
        } else {
            assert_eq!(a, src, "plain is the picture as it is");
        }
    }
    // the grain follows the seed and the frame number: another seed or frame, another grain
    let night = LookPick::one(LookKind::Night);
    let (a, _) = develop(&looks, night, &src, AT);
    let (b, _) = develop(&looks, night, &src, Moment { seed: 99, ..AT });
    let (c, _) = develop(&looks, night, &src, Moment { number: 38, ..AT });
    assert_ne!(a, b, "the seed moves the grain");
    assert_ne!(a, c, "each frame has its own grain");
    // the monitor's bar moves with the frame's time and comes round again
    let m = MonitorLook::default();
    assert!(m.bar_centre(0.0) < 0.0, "the bar starts above the top");
    assert!(
        (m.bar_centre(m.roll_secs * 0.5) - 0.5).abs() < 0.01,
        "halfway down at half the roll"
    );
    assert!(
        (m.bar_centre(0.3) - m.bar_centre(0.3 + m.roll_secs)).abs() < 1.0e-4,
        "it rolls round"
    );
}

#[test]
fn the_heat_ramp_is_monotone_in_luma_and_its_hot_spot_sits_on_the_maximum() {
    let ramp = HeatRamp::default();
    assert!(ramp.is_monotone(), "the default ramp");
    for l in 0..255u8 {
        assert!(ramp.yuv(l + 1)[0] >= ramp.yuv(l)[0], "luma {l}");
    }
    assert_eq!(ramp.rgb(0), [5, 5, 15], "cold end");
    assert_eq!(ramp.rgb(255), [255, 255, 242], "hot end");
    let grey = HeatRamp::from_fn(|t| [t, t, t]);
    assert!(grey.is_monotone());
    assert_eq!(grey.yuv(200), [200, 128, 128]);
    let reversed = HeatRamp::from_fn(|t| [1.0 - t, 1.0 - t, 1.0 - t]);
    assert!(
        !reversed.is_monotone(),
        "a ramp that darkens as it heats is not"
    );
    let legend = ramp.legend(8);
    assert_eq!(legend.len(), 8);
    assert_eq!(legend[0], ramp.rgb(0));
    assert_eq!(legend[7], ramp.rgb(255));

    let looks = LookSet::default();
    // the hot spot is the frame's maximum, wherever the brightest blob is
    for (cx, cy) in [
        (181.0f32, 200.0f32),
        (500.0, 90.0),
        (64.0, 300.0),
        (611.0, 31.0),
    ] {
        let src = Nv12::from_luma(W, H, |x, y| {
            let d = (x as f32 - cx).powi(2) + (y as f32 - cy).powi(2);
            (20.0 + 220.0 * (-d / (2.0 * 25.0 * 25.0)).exp()) as u8
        });
        let (out, marks) = develop(&looks, LookPick::one(LookKind::Heat), &src, AT);
        let hot = marks.hot.expect("a hot spot");
        let (mut best, mut bx, mut by) = (0u8, 0usize, 0usize);
        for y in 0..H {
            for x in 0..W {
                if src.y[y * W + x] > best {
                    (best, bx, by) = (src.y[y * W + x], x, y);
                }
            }
        }
        assert!(
            (hot.x - bx as f32).abs() <= 1.0 && (hot.y - by as f32).abs() <= 1.0,
            "hot spot {hot:?} vs the maximum at ({bx}, {by})"
        );
        assert!(hot.level >= best - 2, "{hot:?} level vs {best}");
        // the hottest place is drawn in the ramp's hot end, the coldest in its cold end
        assert_eq!(out.y[by * W + bx], ramp.yuv(best)[0]);
        assert_eq!(out.y[0], ramp.yuv(src.y[0])[0]);
    }
    // on a split, the hot spot is the heat side's own
    let src = picture(3);
    let (_, marks) = develop(
        &looks,
        LookPick::split(LookKind::Night, LookKind::Heat, 0.5),
        &src,
        AT,
    );
    let hot = marks.hot.expect("the heat side's hot spot");
    assert!(hot.x >= (W / 2) as f32, "{hot:?} is on the heat side");
    let (_, plain) = develop(&looks, LookPick::one(LookKind::Night), &src, AT);
    assert_eq!(plain.hot, None, "only the heat look finds a hot spot");
}

#[test]
fn every_look_keeps_the_frame_size_and_leaves_the_source_untouched() {
    let looks = LookSet::default();
    for (w, h) in [(W, H), (64, 36), (30, 18)] {
        let src = if w == W {
            picture(11)
        } else {
            Nv12::from_luma(w, h, |x, y| ((x * 7 + y * 3) % 256) as u8)
        };
        let before = src.clone();
        for pick in every_pick() {
            let (out, _) = develop(&looks, pick, &src, AT);
            assert_eq!(src, before, "{pick:?} wrote to its source");
            assert_eq!((out.width, out.height), (w, h), "{pick:?}");
            assert_eq!(
                (out.y.len(), out.uv.len()),
                (before.y.len(), before.uv.len()),
                "{pick:?}"
            );
        }
    }
    // a split is the two looks side by side: each side as its look draws the whole frame
    let src = picture(5);
    let (left, _) = develop(&looks, LookPick::one(LookKind::Edges), &src, AT);
    let (right, _) = develop(&looks, LookPick::one(LookKind::Night), &src, AT);
    let (split, _) = develop(
        &looks,
        LookPick::split(LookKind::Edges, LookKind::Night, 0.5),
        &src,
        AT,
    );
    for y in 0..H {
        for x in [0, 100, 318, 319, 320, 321, 500, 639] {
            let want = if x < W / 2 { &left } else { &right };
            assert_eq!(split.y[y * W + x], want.y[y * W + x], "({x}, {y})");
        }
    }
    assert_eq!(
        LookPick::split(LookKind::Edges, LookKind::Night, 0.5).spans(W),
        vec![(LookKind::Edges, 0..320), (LookKind::Night, 320..640)]
    );
    // the switch carries a pick across threads as it was set
    let switch = LookSwitch::new(LookPick::one(LookKind::Heat));
    assert_eq!(switch.get(), LookPick::one(LookKind::Heat));
    let other = switch.clone();
    std::thread::spawn(move || other.set(LookPick::split(LookKind::Night, LookKind::Edges, 0.5)))
        .join()
        .expect("the setter");
    let got = switch.get();
    assert_eq!((got.left, got.right), (LookKind::Night, LookKind::Edges));
    assert!((got.at - 0.5).abs() < 1.0e-4);
}

/// A picture that counts every read of its planes and every blank frame made for a look.
struct Counted {
    frame: Nv12,
    reads: Arc<AtomicU64>,
}

struct Counter {
    blanks: Arc<AtomicU64>,
    reads: Arc<AtomicU64>,
}

impl Planes for Counted {
    type Pool = Counter;
    type Blank = Counted;

    fn size(&self) -> (usize, usize) {
        (self.frame.width, self.frame.height)
    }

    fn read<R>(&self, f: impl FnOnce(&Yuv<'_>) -> R) -> Option<R> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        Some(f(&self.frame.view()))
    }

    fn blank(pool: &mut Counter, width: usize, height: usize) -> Option<Counted> {
        pool.blanks.fetch_add(1, Ordering::Relaxed);
        Some(Counted {
            frame: Nv12::new(width, height),
            reads: Arc::clone(&pool.reads),
        })
    }
}

impl BlankPlanes for Counted {
    type Frame = Counted;

    fn write<R>(&mut self, f: impl FnOnce(&mut YuvMut<'_>) -> R) -> Option<R> {
        Some(f(&mut self.frame.view_mut()))
    }

    fn done(self) -> Counted {
        self
    }
}

/// A decoder of `frames` counted pictures.
struct Frames {
    left: u64,
    reads: Arc<AtomicU64>,
}

impl Decoder for Frames {
    type Picture = Counted;

    fn clip(&self) -> Footage {
        Footage {
            width: 64,
            height: 36,
            fps: 30.0,
            duration: 1.0,
        }
    }

    fn next(&mut self) -> Option<Result<Timed<Counted>, String>> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        let n = 30 - self.left;
        Some(Ok(Timed {
            pts: n as f64 / 30.0,
            picture: Counted {
                frame: Nv12::from_luma(64, 36, |x, y| ((x + y + n as usize) % 256) as u8),
                reads: Arc::clone(&self.reads),
            },
        }))
    }
}

#[test]
fn with_no_look_picked_the_reader_does_no_extra_work() {
    let (reads, blanks) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let switch = LookSwitch::new(LookPick::one(LookKind::Plain));
    let inner = Frames {
        left: 30,
        reads: Arc::clone(&reads),
    };
    let pool = Counter {
        blanks: Arc::clone(&blanks),
        reads: Arc::clone(&reads),
    };
    let mut looked = Looked::new(Box::new(inner), LookSet::default(), switch.clone(), 1, pool);
    for _ in 0..10 {
        let frame = looked.next().expect("a frame").expect("decoded");
        assert!(frame.picture.looked.is_none(), "plain passes the frame on");
        assert_eq!(frame.picture.ms, 0.0);
    }
    assert_eq!(
        reads.load(Ordering::Relaxed),
        0,
        "plain reads nothing of the frame"
    );
    assert_eq!(
        blanks.load(Ordering::Relaxed),
        0,
        "and asks the pool for nothing"
    );
    // a look picked: one read and one pooled frame a frame, drawn in that look
    switch.set(LookPick::one(LookKind::Edges));
    for _ in 0..10 {
        let frame = looked.next().expect("a frame").expect("decoded");
        let picture = &frame.picture;
        assert_eq!(picture.pick, LookPick::one(LookKind::Edges));
        let shown = picture.looked.as_ref().expect("a looked frame");
        assert_ne!(shown.frame, picture.plain.frame);
        assert!(std::ptr::eq(picture.shown(), shown));
    }
    assert_eq!(reads.load(Ordering::Relaxed), 10);
    assert_eq!(blanks.load(Ordering::Relaxed), 10);
    // back to plain: nothing more
    switch.set(LookPick::one(LookKind::Plain));
    for _ in 0..10 {
        looked.next().expect("a frame").expect("decoded");
    }
    assert_eq!(reads.load(Ordering::Relaxed), 10);
    assert_eq!(blanks.load(Ordering::Relaxed), 10);
    assert!(
        looked.next().is_none(),
        "the clip ends where its decoder does"
    );
}

#[test]
fn each_look_stays_under_four_ms_a_frame_at_640_by_360() {
    // the budget holds for an optimized build (the reader's); a debug build runs a few frames for the shape only
    let n = if cfg!(debug_assertions) { 3 } else { 120 };
    let looks = LookSet::default();
    let src = picture(21);
    let mut out = Nv12::new(W, H);
    let mut report = Vec::new();
    for pick in every_pick() {
        if pick.is_plain() {
            continue;
        }
        let mut ms: Vec<f64> = (0..n)
            .map(|i| {
                let at = Moment {
                    pts: i as f64 / 30.0,
                    number: i,
                    seed: 3,
                };
                let t = Instant::now();
                looks.develop(pick, &src.view(), &mut out.view_mut(), at);
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        ms.sort_by(f64::total_cmp);
        let (median, p95) = (
            ms[ms.len() / 2],
            ms[(ms.len() * 95 / 100).min(ms.len() - 1)],
        );
        report.push(format!(
            "{}|{} n={n} median {median:.3} ms p95 {p95:.3} ms",
            pick.left.word(),
            pick.right.word()
        ));
        if !cfg!(debug_assertions) {
            assert!(
                median < 4.0,
                "{pick:?}: median {median:.3} ms over the 4 ms budget"
            );
        }
    }
    println!("feed looks at {W}x{H}:\n{}", report.join("\n"));
}

#[test]
fn a_monitor_with_settings_off_the_scale_draws_white_and_never_overflows() {
    let src = Nv12::from_luma(16, 16, |x, _| (x * 16) as u8);
    for (bar_lift, line_dark) in [(1.0e6, 0.28), (0.25, -1.0e9), (f32::NAN, f32::INFINITY)] {
        let look = MonitorLook {
            bar_lift,
            line_dark,
            bar_height: 4.0,
            ..MonitorLook::default()
        };
        let mut out = Nv12::new(16, 16);
        look.apply(&src.view(), &mut out.view_mut(), 0..16, Moment::default());
        if line_dark < 0.0 {
            assert_eq!(out.y[8 * 16 + 15], 255, "far past full scale is white");
        }
    }
}

#[test]
fn a_split_too_thin_to_show_reads_nothing_of_the_frame() {
    let (reads, blanks) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let inner = Frames {
        left: 1,
        reads: Arc::clone(&reads),
    };
    let pool = Counter {
        blanks: Arc::clone(&blanks),
        reads: Arc::clone(&reads),
    };
    // a hundredth of a 64 pixel frame is no column: the picture is plain all over
    let switch = LookSwitch::new(LookPick::split(LookKind::Heat, LookKind::Plain, 0.01));
    let mut looked = Looked::new(Box::new(inner), LookSet::default(), switch, 1, pool);
    let frame = looked.next().expect("a frame").expect("decoded");
    assert!(frame.picture.looked.is_none());
    assert_eq!(reads.load(Ordering::Relaxed), 0);
    assert_eq!(blanks.load(Ordering::Relaxed), 0);
}

#[test]
fn planes_shorter_than_their_size_are_left_alone() {
    let whole = picture(3);
    let mut short = whole.clone();
    short.uv.truncate(10);
    for kind in LookKind::ALL {
        let (looks, pick) = (LookSet::default(), LookPick::one(kind));
        let mut out = Nv12::new(whole.width, whole.height);
        let blank = out.clone();
        looks.develop(pick, &short.view(), &mut out.view_mut(), Moment::default());
        assert_eq!(out, blank, "{kind:?} drew from a short frame");
        looks.develop(
            pick,
            &whole.view(),
            &mut short.clone().view_mut(),
            Moment::default(),
        );
    }
}

//! The grow-and-fold traced frame by frame and judged by the motion gate's rules (snap, size-snap, reversal; thresholds
//! per 60 fps frame), at 60, 120 and 144 Hz, plus the motion budget, the one-press fold from any moment (a seeded
//! sweep, as tests/properties.rs), Reduce Motion and rest. The findings it holds: the close "rigidly snap[ped] between
//! two frames" and took two presses.

use vulpine_gpui_motion::unfold::{Ends, Unfold, UnfoldFrame};

/// The Halo's summoned face in a 1512 x 982 display's top-right corner, and the sheet whose top-right corner sits
/// under the face's centre (window points from the top left).
const ENDS: Ends = Ends {
    anchor: [1352.0, 28.0, 132.0, 132.0],
    anchor_radius: 66.0,
    full: [718.0, 94.0, 700.0, 760.0],
    full_radius: 18.0,
};

/// motionTrace.ts's thresholds (per 60 fps frame).
const POP_OPACITY: f64 = 0.5;
const SNAP_PX: f64 = 1.5;
const SIZE_SNAP_PX: f64 = 2.0;
const STAND_ALONE: f64 = 3.0;
const REVERSAL_LEG_PX: f64 = 0.3;
/// The motion budget: no edge moves more than this share of its whole travel in one 60 Hz frame (so the grow and the
/// fold each take at least nine frames), and the content's opacity no more than this in one frame.
const BUDGET_SHARE: f64 = 0.12;
const CONTENT_STEP: f64 = 0.25;
/// The grow and the fold are done (at rest) within this many seconds of the press.
const SETTLE_S: f64 = 0.75;

/// Frames at `hz` from `from` (inclusive) while the motion moves, then `tail` more at rest; also the press's own
/// moment, so a jump at the press is a step.
fn run(u: &mut Unfold, from: f64, hz: f64, tail: usize) -> (Vec<UnfoldFrame>, f64) {
    let dt = 1.0 / hz;
    let mut frames = vec![u.frame(from)];
    let mut t = from;
    let mut rested = None;
    for _ in 0..(hz * 3.0) as usize {
        t += dt;
        u.step(t);
        frames.push(u.frame(t));
        if !u.needs_frame(t) {
            rested = Some(t);
            break;
        }
    }
    let rested = rested.unwrap_or_else(|| panic!("still moving 3 s after {from}"));
    for _ in 0..tail {
        t += dt;
        assert!(!u.step(t), "woke after resting at {rested}");
        assert!(!u.needs_frame(t));
        frames.push(u.frame(t));
    }
    (frames, rested - from)
}

/// Three frames at rest before a press (the host drew them).
fn before(u: &Unfold, at: f64, hz: f64) -> Vec<UnfoldFrame> {
    (1..=3).rev().map(|k| u.frame(at - k as f64 / hz)).collect()
}

fn edges(f: &UnfoldFrame) -> [f64; 4] {
    let [x, y, w, h] = f.rect;
    [x, y, x + w, y + h]
}

/// Each finding of the motion gate's rules over `frames` drawn at `hz`, in words.
fn judge(frames: &[UnfoldFrame], hz: f64) -> Vec<String> {
    let scale = 60.0 / hz;
    let mut out = Vec::new();
    // Each edge's whole way, from the face to the sheet.
    let travel = |k: usize| (edges(&at_full())[k] - edges(&at_anchor())[k]).abs();
    // Per series: the four edges, then width and height (size-snap).
    let series = |k: usize| -> Vec<f64> {
        frames
            .iter()
            .map(|f| match k {
                0..=3 => edges(f)[k],
                4 => f.rect[2],
                _ => f.rect[3],
            })
            .collect()
    };
    for k in 0..6 {
        let s = series(k);
        let steps: Vec<f64> = s.windows(2).map(|w| w[1] - w[0]).collect();
        let limit = if k < 4 { SNAP_PX } else { SIZE_SNAP_PX } * scale;
        for (i, step) in steps.iter().enumerate() {
            let prev = if i > 0 { steps[i - 1].abs() } else { 0.0 };
            let next = steps.get(i + 1).map_or(0.0, |s| s.abs());
            if step.abs() > limit && step.abs() > STAND_ALONE * prev.max(next) {
                out.push(format!(
                    "{} snap at frame {i}: {step:.2} px (neighbours {prev:.2}, {next:.2})",
                    if k < 4 { "position" } else { "size" }
                ));
            }
            if k < 4 && step.abs() > BUDGET_SHARE * scale * travel(k) + 1e-9 {
                out.push(format!(
                    "edge {k} over the budget at frame {i}: {step:.2} px of {:.0}",
                    travel(k)
                ));
            }
        }
        if k < 4 {
            // Direction changes over legs of at least REVERSAL_LEG_PX: more than one is a reversal.
            let mut legs: Vec<f64> = Vec::new();
            for st in steps.iter().copied().filter(|s| s.abs() > 1e-9) {
                match legs.last_mut() {
                    Some(l) if l.signum() == st.signum() => *l += st,
                    _ => legs.push(st),
                }
            }
            let turns = legs
                .iter()
                .filter(|l| l.abs() >= REVERSAL_LEG_PX)
                .collect::<Vec<_>>()
                .windows(2)
                .filter(|w| w[0].signum() != w[1].signum())
                .count();
            if turns > 1 {
                out.push(format!("edge {k} reverses {turns} times"));
            }
        }
    }
    for (i, w) in frames.windows(2).enumerate() {
        let d = (w[1].content - w[0].content).abs();
        if d > POP_OPACITY {
            out.push(format!("content pops at frame {i}: {d:.2}"));
        } else if d > CONTENT_STEP * scale + 1e-9 {
            out.push(format!("content over its step at frame {i}: {d:.2}"));
        }
    }
    out
}

fn at_anchor() -> UnfoldFrame {
    vulpine_gpui_motion::unfold::at(&ENDS, 0.0)
}

fn at_full() -> UnfoldFrame {
    vulpine_gpui_motion::unfold::at(&ENDS, 1.0)
}

fn near(a: &UnfoldFrame, b: &UnfoldFrame) -> bool {
    a.rect.iter().zip(b.rect).all(|(x, y)| (x - y).abs() < 0.26)
        && (a.radius - b.radius).abs() < 0.26
        && (a.content - b.content).abs() < 1e-3
}

#[test]
fn the_grow_starts_on_the_face_and_rests_on_the_sheet_at_every_rate() {
    for hz in [60.0, 120.0, 144.0] {
        let mut u = Unfold::new(ENDS, false);
        let mut frames = before(&u, 1.0, hz);
        u.open(1.0);
        assert!(
            near(&u.frame(1.0), &at_anchor()),
            "{hz} Hz: the press's own frame is the face"
        );
        let (grow, took) = run(&mut u, 1.0, hz, 3);
        frames.extend(grow);
        assert!(
            near(frames.last().unwrap(), &at_full()),
            "{hz} Hz: rests on the sheet"
        );
        assert_eq!(
            frames.last().unwrap().rect,
            ENDS.full,
            "{hz} Hz: exactly on the sheet"
        );
        assert!(took <= SETTLE_S, "{hz} Hz: rested after {took:.3} s");
        // Most of the way well before rest: the eye reads it as done in about a third of a second.
        let most = frames
            .iter()
            .position(|f| f.progress >= 0.95)
            .expect("reaches 95 %");
        assert!(
            (most as f64 - 3.0) / hz <= 0.36,
            "{hz} Hz: 95 % at {:.3} s",
            (most as f64 - 3.0) / hz
        );
        let findings = judge(&frames, hz);
        assert!(
            findings.is_empty(),
            "{hz} Hz grow:\n{}",
            findings.join("\n")
        );
        // Content shows only once the box is a third of the way out, and is whole at rest.
        assert!(frames
            .iter()
            .all(|f| f.progress > vulpine_gpui_motion::unfold::CONTENT_FROM || f.content == 0.0));
        assert_eq!(frames.last().unwrap().content, 1.0);
    }
}

#[test]
fn one_press_folds_it_back_into_the_face_at_every_rate() {
    for hz in [60.0, 120.0, 144.0] {
        let mut u = Unfold::new(ENDS, false);
        u.open(0.0);
        let (_, took) = run(&mut u, 0.0, hz, 0);
        let at = took + 0.5;
        let mut frames = before(&u, at, hz);
        assert!(!u.toggle(at), "{hz} Hz: the press folds");
        let (fold, took) = run(&mut u, at, hz, 3);
        frames.extend(fold);
        assert!(u.folded(at + took), "{hz} Hz: one press, folded");
        assert_eq!(
            frames.last().unwrap().rect,
            ENDS.anchor,
            "{hz} Hz: exactly the face"
        );
        assert!(took <= SETTLE_S, "{hz} Hz: folded after {took:.3} s");
        let findings = judge(&frames, hz);
        assert!(
            findings.is_empty(),
            "{hz} Hz fold:\n{}",
            findings.join("\n")
        );
    }
}

/// SplitMix64, as tests/properties.rs: every failure names its seed and case.
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
fn a_press_at_any_moment_turns_it_without_a_jump_and_one_press_is_enough() {
    let mut rng = SplitMix(0x5EED_5651);
    for case in 0..2_000 {
        let hz = [60.0, 90.0, 120.0, 144.0][(rng.next() % 4) as usize];
        let mut u = Unfold::new(ENDS, false);
        u.open(0.0);
        // The press lands mid-grow, or after it rested, anywhere between two of the display's frames: the frames
        // drawn stay on the display's grid (k / hz); the press's own moment is never a frame of its own.
        let at = rng.unit() * 0.9;
        let mut frames = before(&u, 0.0, hz);
        let mut pressed = false;
        let mut rested = None;
        for k in 0..(hz * 3.0) as usize {
            let t = k as f64 / hz;
            if !pressed && t > at {
                let shown = u.frame(at);
                assert!(!u.toggle(at), "case {case}: the press folds");
                assert!(
                    near(&u.frame(at), &shown),
                    "case {case}: the press itself moves nothing"
                );
                pressed = true;
            }
            u.step(t);
            frames.push(u.frame(t));
            if pressed && !u.needs_frame(t) {
                rested = Some(t);
                break;
            }
        }
        let took = rested.unwrap_or_else(|| panic!("case {case}: still moving")) - at;
        for k in 1..=3 {
            frames.push(u.frame(at + took + k as f64 / hz));
        }
        assert!(
            u.folded(at + took),
            "case {case} ({hz} Hz, press at {at:.3}): one press folds it"
        );
        assert_eq!(frames.last().unwrap().rect, ENDS.anchor, "case {case}");
        assert!(took <= SETTLE_S, "case {case}: folded after {took:.3} s");
        let findings = judge(&frames, hz);
        assert!(
            findings.is_empty(),
            "case {case} ({hz} Hz, press at {at:.3} s):\n{}",
            findings.join("\n")
        );
        // Never smaller than the face, never past the sheet.
        assert!(
            frames.iter().all(|f| (0.0..=1.0).contains(&f.progress)),
            "case {case}"
        );
    }
}

#[test]
fn reduce_motion_lands_at_once_and_asks_no_frame() {
    let mut u = Unfold::new(ENDS, true);
    u.open(2.0);
    assert!(!u.needs_frame(2.0));
    assert_eq!(u.frame(2.0).rect, ENDS.full);
    assert!(!u.toggle(3.0));
    assert!(!u.needs_frame(3.0));
    assert!(u.folded(3.0));
    assert_eq!(u.frame(3.0).rect, ENDS.anchor);
    // Turned on mid-grow, it lands where it was heading at once.
    let mut u = Unfold::new(ENDS, false);
    u.open(0.0);
    u.step(0.1);
    u.set_reduce_motion(true, 0.1);
    assert!(!u.needs_frame(0.1));
    assert_eq!(u.frame(0.1).rect, ENDS.full);
}

#[test]
fn at_rest_it_asks_no_frame() {
    let mut u = Unfold::new(ENDS, false);
    assert!(!u.needs_frame(0.0), "folded at rest");
    assert!(u.folded(0.0));
    u.open(0.0);
    assert!(u.needs_frame(0.0), "a grow asks for frames");
    let (_, took) = run(&mut u, 0.0, 60.0, 300);
    assert!(!u.needs_frame(took + 10.0));
    assert!(!u.folded(took + 10.0), "open at rest is not folded");
}

#[test]
fn the_same_moment_is_the_same_frame_at_any_rate() {
    let mut a = Unfold::new(ENDS, false);
    let mut b = Unfold::new(ENDS, false);
    a.open(0.0);
    b.open(0.0);
    for k in 1..=30 {
        b.step(k as f64 / 240.0);
    }
    a.step(0.125);
    assert!(near(&a.frame(0.125), &b.frame(0.125)));
}

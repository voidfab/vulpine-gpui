use super::laid::layout;
use super::*;

const BOUNDS: [f32; 4] = [0.0, 0.0, 1440.0, 900.0];
/// A stat's big number, a square tile, a tall bar and a small word.
const TARGETS: [[f32; 4]; 4] = [
    [676.0, 140.0, 150.0, 48.0],
    [600.0, 400.0, 120.0, 120.0],
    [300.0, 300.0, 30.0, 140.0],
    [900.0, 600.0, 22.0, 12.0],
];

fn locked(target: [f32; 4], at: f64) -> LockOn {
    let mut r = LockOn::new(ReticleSpec::lock_on(), BOUNDS);
    r.lock(target, at);
    r
}

/// Whether the segment `a`-`b` meets the box `[x0, y0, x1, y1]` (Liang-Barsky).
fn crosses(a: [f32; 2], b: [f32; 2], r: [f32; 4]) -> bool {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [
        (-dx, a[0] - r[0]),
        (dx, r[2] - a[0]),
        (-dy, a[1] - r[1]),
        (dy, r[3] - a[1]),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    t0 <= t1
}

#[test]
fn every_piece_ends_exactly_home_and_none_shows_at_time_zero() {
    for target in TARGETS {
        let mut r = locked(target, 2.0);
        let start = r.pose(2.0).expect("locked");
        assert_eq!(start.pieces.len(), 5);
        for p in &start.pieces {
            assert_eq!(p.opacity, 0.0, "{:?} shows at time 0", p.shape);
        }
        let end = 2.0 + r.assemble_secs();
        let rest = r.pose(end).expect("locked");
        for p in &rest.pieces {
            assert_eq!(
                *p,
                PiecePose::home(p.shape, &rest.fit),
                "{:?} not home at the end",
                p.shape
            );
        }
        assert_eq!(rest.flash, 0.0);
        // and it stays there
        assert_eq!(r.pose(end + 30.0).expect("locked").pieces, rest.pieces);
    }
}

#[test]
fn release_is_the_assembly_reversed_faster() {
    let target = TARGETS[0];
    let a = locked(target, 0.0);
    let fit = fit(target, BOUNDS, a.spec());
    let speed = a.spec().release_speed;
    // from fully assembled, and from part way
    for released_at in [5.0, 0.21] {
        let mut b = locked(target, 0.0);
        b.release(released_at);
        // a release past the quiet point starts from it, so it moves at once
        let from = released_at.min(a.quiet_secs());
        let mut u = 0.0;
        while from - ((released_at + u) - released_at) * speed > 0.0 {
            // the release's clock as a host reads it: the time since the release, at its speed
            let back_t = from - ((released_at + u) - released_at) * speed;
            let mirrored = a.pose_at(back_t, fit);
            let back = b.pose(released_at + u).expect("still coming apart");
            assert_eq!(
                back.pieces, mirrored.pieces,
                "release {u:.3} s in differs from assembly"
            );
            u += 1.0 / 240.0;
        }
        assert!(
            b.pose(released_at + from / speed + 1e-6).is_none(),
            "nothing shows once released"
        );
        // faster: the whole release takes 1 / speed of the assembly up to its quiet point
        assert!((b.release_secs() - a.quiet_secs() / speed).abs() < 1e-9);
        assert!(a.quiet_secs() <= a.assemble_secs());
    }
}

#[test]
fn no_piece_ever_covers_the_targets_box() {
    for target in TARGETS {
        let mut r = locked(target, 0.0);
        let line = r.spec().line;
        let hit = [
            target[0] - line * 0.5,
            target[1] - line * 0.5,
            target[0] + target[2] + line * 0.5,
            target[1] + target[3] + line * 0.5,
        ];
        let end = r.assemble_secs();
        let mut lines = Vec::new();
        let mut check = |pose: &ReticlePose, t: f64| {
            lines.clear();
            pose.outlines(&mut lines);
            for (i, l) in &lines {
                for w in l.windows(2) {
                    assert!(
                        !crosses(w[0], w[1], hit),
                        "{:?} covers {target:?} at {t:.3} s",
                        pose.pieces[*i].shape
                    );
                }
                if l.len() == 1 {
                    assert!(!crosses(l[0], l[0], hit));
                }
            }
            let lb = pose.fit.label;
            assert!(
                !crosses([lb[0], lb[1]], [lb[0] + lb[2], lb[1] + lb[3]], hit),
                "the label covers it"
            );
        };
        let mut t = 0.0;
        while t <= end + 0.05 {
            check(&r.pose(t).expect("locked"), t);
            t += 1.0 / 480.0;
        }
        r.release(t);
        let stop = t + r.release_secs();
        while let Some(p) = r.pose(t) {
            check(&p, t);
            t += 1.0 / 480.0;
            assert!(t < stop + 0.1);
        }
    }
}

#[test]
fn asks_no_frame_once_the_last_piece_settles_on_a_still_target() {
    let mut r = locked(TARGETS[0], 1.0);
    let end = 1.0 + r.assemble_secs();
    assert!(r.needs_frame(1.0));
    assert!(r.needs_frame(end - 0.005));
    assert!(!r.needs_frame(end));
    // a 120 Hz host loop: the frames it asks after the end
    let mut asked_after = 0;
    let mut t = 1.0;
    while t < end + 3.0 {
        let _ = r.pose(t);
        if t >= end && r.needs_frame(t) {
            asked_after += 1;
        }
        t += 1.0 / 120.0;
    }
    assert_eq!(asked_after, 0);
    // a release asks until it is over, then nothing
    r.release(10.0);
    assert!(r.needs_frame(10.0));
    assert!(!r.needs_frame(10.0 + r.release_secs()));
    assert!(!r.showing(10.0 + r.release_secs()));
    // an idle reticle asks nothing
    assert!(!LockOn::new(ReticleSpec::lock_on(), BOUNDS).needs_frame(0.0));
}

#[test]
fn a_full_assemble_stays_under_a_millisecond_a_frame() {
    let mut worst_of_best = 0.0f64;
    let mut r = locked(TARGETS[0], 0.0);
    let end = r.assemble_secs();
    let frames = (end * 120.0).ceil() as usize + 1;
    let mut best = vec![f64::MAX; frames];
    let mut lines = Vec::new();
    for _ in 0..3 {
        for (i, b) in best.iter_mut().enumerate() {
            let t = i as f64 / 120.0;
            let at = std::time::Instant::now();
            let pose = r.pose(t).expect("locked");
            lines.clear();
            pose.outlines(&mut lines);
            std::hint::black_box(&lines);
            *b = b.min(at.elapsed().as_secs_f64() * 1e3);
        }
    }
    for b in &best {
        worst_of_best = worst_of_best.max(*b);
    }
    assert!(worst_of_best < 1.0, "a frame took {worst_of_best:.3} ms");
}

#[test]
fn seven_pieces_at_most() {
    let piece = ReticlePiece::new(ReticleShape::Brackets, 0.0, 10.0, 0.0);
    assert!(ReticleSpec::new(vec![piece; 7]).is_some());
    assert!(ReticleSpec::new(vec![piece; 8]).is_none());
    assert!(ReticleSpec::new(Vec::new()).is_none());
}

#[test]
fn fit_stays_inside_the_bounds_and_turns_the_stem_away_from_an_edge() {
    let spec = ReticleSpec::lock_on();
    let inside = |f: &ReticleFit| {
        let e = f.extent();
        e[0] >= BOUNDS[0] && e[1] >= BOUNDS[1] && e[2] <= BOUNDS[2] && e[3] <= BOUNDS[3]
    };
    let mid = fit([700.0, 400.0, 80.0, 40.0], BOUNDS, &spec);
    assert!(mid.in_bounds && inside(&mid));
    assert_eq!(mid.side, [1.0, -1.0], "up-right by default");
    let right = fit([1300.0, 400.0, 60.0, 40.0], BOUNDS, &spec);
    assert!(right.in_bounds && inside(&right));
    assert_eq!(right.side[0], -1.0, "the stem goes left at the right edge");
    // near the left edge: only the cut margins fit
    let near_left = fit([36.0, 60.0, 60.0, 30.0], BOUNDS, &spec);
    assert!(
        near_left.in_bounds && inside(&near_left),
        "{:?}",
        near_left.extent()
    );
    assert!(near_left.squeeze < 1.0, "the margins were cut to fit");
    // the brackets always clear the target by part of the margin
    for f in [mid, right, near_left] {
        assert!(f.brackets[0] > f.target[2] * 0.5 && f.brackets[1] > f.target[3] * 0.5);
    }
}

#[test]
fn a_second_target_lets_go_and_re_forms_there() {
    let (a, b) = (TARGETS[0], TARGETS[1]);
    let mut r = locked(a, 0.0);
    let settled = r.assemble_secs() + 0.5;
    assert_eq!(r.target(settled), Some(a));
    r.lock(b, settled);
    // coming apart round the first target
    let apart = r.pose(settled + 0.01).expect("releasing");
    assert_eq!(apart.fit.target, a);
    assert!(r.needs_frame(settled + 0.01));
    // then assembling round the second, from nothing
    let reforms = settled + r.release_secs();
    let fresh = r.pose(reforms).expect("re-forming");
    assert_eq!(fresh.fit.target, b);
    assert!(fresh.pieces.iter().all(|p| p.opacity == 0.0));
    assert_eq!(r.target(reforms + 0.1), Some(b));
    let end = reforms + r.assemble_secs();
    assert!(!r.needs_frame(end));
    let home = r.pose(end).expect("locked");
    assert!(home
        .pieces
        .iter()
        .all(|p| *p == PiecePose::home(p.shape, &home.fit)));
    // the same target again holds the lock
    r.lock(b, end + 1.0);
    assert!(!r.needs_frame(end + 1.0));
}

#[test]
fn a_moving_target_is_followed_on_a_spring_and_then_rests() {
    let mut r = locked(TARGETS[0], 0.0);
    let t0 = r.assemble_secs() + 0.2;
    let moved = [
        TARGETS[0][0] + 120.0,
        TARGETS[0][1] + 40.0,
        TARGETS[0][2],
        TARGETS[0][3],
    ];
    r.follow(moved, t0);
    assert!(r.needs_frame(t0 + 0.01));
    let mid = r.pose(t0 + 0.05).expect("locked").fit.target;
    assert!(
        mid[0] > TARGETS[0][0] && mid[0] < moved[0],
        "it glides, not jumps: {mid:?}"
    );
    let mut t = t0;
    while r.needs_frame(t) {
        t += 1.0 / 120.0;
        assert!(t < t0 + 3.0, "the follow never rested");
    }
    let rest = r.pose(t).expect("locked");
    assert_eq!(rest.fit.target, moved);
    assert!(rest
        .pieces
        .iter()
        .all(|p| *p == PiecePose::home(p.shape, &rest.fit)));
}

#[test]
fn the_stem_types_its_label_after_drawing_its_line() {
    let fit = fit(TARGETS[0], BOUNDS, &ReticleSpec::lock_on());
    let mut p = PiecePose::home(ReticleShape::Stem, &fit);
    assert_eq!(p.typed(9), 9);
    p.reveal = 0.4;
    assert_eq!(p.typed(9), 0);
    p.reveal = 0.7;
    assert_eq!(p.typed(10), 5);
}

/// A carried target (a thing in a video, its box known every frame) has the reticle on it in that very frame, and the
/// carry asks for no frame of its own once the assembly is over.
#[test]
fn a_carried_target_is_never_trailed_and_asks_nothing() {
    let bounds = [-1000.0, -1000.0, 4000.0, 4000.0];
    let mut r = LockOn::new(ReticleSpec::lock_on(), bounds);
    r.carry([1.0, 1.0, 9.0, 9.0], 0.0);
    assert!(!r.showing(0.0), "nothing to carry before a lock");
    r.lock([100.0, 100.0, 30.0, 20.0], 0.0);
    for n in 1..240 {
        let now = f64::from(n) / 60.0;
        let x = 100.0 + n as f32 * 3.0;
        let target = [x, 100.0 + (n as f32 * 0.2).sin() * 40.0, 30.0, 20.0];
        r.carry(target, now);
        assert_eq!(r.pose(now).expect("locked").fit.target, target, "frame {n}");
        if now > r.assemble_secs() {
            assert!(!r.needs_frame(now), "frame {n}");
        }
    }
    // a second lock from a carried place still lets go and re-forms
    let now = 4.0;
    r.lock([10.0, 10.0, 20.0, 20.0], now);
    assert!(r.needs_frame(now));
    let later = now + r.release_secs() + r.assemble_secs() + 0.1;
    assert_eq!(
        r.pose(later).expect("re-formed").fit.target,
        [10.0, 10.0, 20.0, 20.0]
    );
}

/// Locked onto a second thing, the reticle lets the first go where it stood (it never jumps to the second), and
/// re-forms on the second where it has got to by then, not where it was pressed.
#[test]
fn a_second_carried_target_is_met_where_it_has_got_to() {
    let mut r = LockOn::new(ReticleSpec::lock_on(), [-1000.0, -1000.0, 4000.0, 4000.0]);
    let first = [100.0, 100.0, 30.0, 20.0];
    r.lock(first, 0.0);
    r.carry(first, 2.0);
    let t0 = 3.0;
    r.lock([400.0, 300.0, 30.0, 20.0], t0);
    let ends = t0 + r.release_secs();
    let mut now = t0;
    let mut met = 0;
    while now < ends + 0.5 {
        now += 1.0 / 60.0;
        let second = [400.0 + (now - t0) as f32 * 60.0, 300.0, 30.0, 20.0];
        r.carry(second, now);
        let Some(pose) = r.pose(now) else { continue };
        if now < ends {
            assert_eq!(pose.fit.target, first, "letting go where it stood");
        } else {
            assert_eq!(pose.fit.target, second, "re-formed on the thing");
            met += 1;
        }
    }
    assert!(met > 20);
}

// The readout keeps off boxes, holds its side, and rides a moving target

/// A small seeded generator (xorshift64*), 0 to 1.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32) / (1u64 << 24) as f32
    }

    fn within(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next()
    }
}

/// The area two `[x, y, w, h]` boxes share.
fn shared(a: [f32; 4], b: [f32; 4]) -> f32 {
    let w = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let h = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    if w > 0.0 && h > 0.0 {
        w * h
    } else {
        0.0
    }
}

fn covered(label: [f32; 4], avoid: &[[f32; 4]]) -> f32 {
    avoid.iter().map(|b| shared(label, *b)).sum()
}

fn within_bounds(label: [f32; 4]) -> bool {
    label[0] >= BOUNDS[0] - 0.01
        && label[1] >= BOUNDS[1] - 0.01
        && label[0] + label[2] <= BOUNDS[0] + BOUNDS[2] + 0.01
        && label[1] + label[3] <= BOUNDS[1] + BOUNDS[3] + 0.01
}

const SIDES: [[f32; 2]; 4] = [[1.0, -1.0], [1.0, 1.0], [-1.0, -1.0], [-1.0, 1.0]];

fn readout_spec() -> ReticleSpec {
    ReticleSpec::lock_on().with_label(210.0, 15.4)
}

/// The label box at each side with the stem's usual run, by the layout's own rule.
fn labels(target: [f32; 4], spec: &ReticleSpec, squeeze: f32) -> [[f32; 4]; 4] {
    SIDES.map(|side| layout(target, spec, squeeze, side, 1.0).label)
}

/// A page of boxes: a target and up to 24 boxes to keep off, none of them over the target.
fn page_of_boxes(r: &mut Seeded) -> ([f32; 4], Vec<[f32; 4]>) {
    let target = [
        r.within(300.0, 1000.0),
        r.within(200.0, 600.0),
        r.within(20.0, 160.0),
        r.within(12.0, 120.0),
    ];
    let n = 1 + (r.next() * 24.0) as usize;
    let mut avoid = Vec::new();
    while avoid.len() < n {
        let b = [
            r.within(0.0, 1300.0),
            r.within(0.0, 860.0),
            r.within(30.0, 260.0),
            r.within(12.0, 90.0),
        ];
        if shared(b, target) == 0.0 {
            avoid.push(b);
        }
    }
    (target, avoid)
}

#[test]
fn the_readout_clears_every_box_when_some_side_does() {
    let spec = readout_spec();
    let mut r = Seeded(19);
    let (mut some, mut blocked_first) = (0, 0);
    for case in 0..2000 {
        let (target, avoid) = page_of_boxes(&mut r);
        let f = fit_clear(target, BOUNDS, &spec, &avoid, None);
        let tries = labels(target, &spec, f.squeeze);
        let clear = |l: &[f32; 4]| within_bounds(*l) && covered(*l, &avoid) == 0.0;
        if tries.iter().any(clear) {
            some += 1;
            blocked_first += usize::from(!clear(&tries[0]));
            assert_eq!(
                covered(f.label, &avoid),
                0.0,
                "case {case}: {:?} over a box, sides {tries:?}",
                f.label
            );
            assert_eq!(f.overlap, 0.0);
        }
        assert!(within_bounds(f.label), "case {case}: {:?}", f.label);
    }
    assert!(some > 1000 && blocked_first > 200, "{some} {blocked_first}");
}

#[test]
fn with_no_boxes_the_fit_is_the_plain_one() {
    let spec = readout_spec();
    for target in TARGETS {
        assert_eq!(
            fit_clear(target, BOUNDS, &spec, &[], None),
            fit(target, BOUNDS, &spec)
        );
    }
}

#[test]
fn with_no_clear_side_the_least_overlap_wins() {
    let spec = readout_spec();
    let target = [600.0, 400.0, 120.0, 40.0];
    // everything is covered once, and three of the four sides twice
    let whole = [0.0, 0.0, 1440.0, 900.0];
    for (free, side) in SIDES.iter().enumerate() {
        let mut avoid = vec![whole];
        for (i, s) in SIDES.iter().enumerate() {
            if i != free {
                // that whole quadrant, well past the longest stem
                avoid.push([
                    if s[0] > 0.0 { 660.0 } else { 0.0 },
                    if s[1] > 0.0 { 420.0 } else { 0.0 },
                    if s[0] > 0.0 { 780.0 } else { 660.0 },
                    if s[1] > 0.0 { 480.0 } else { 420.0 },
                ]);
            }
        }
        let f = fit_clear(target, BOUNDS, &spec, &avoid, None);
        assert_eq!(f.side, *side, "the side covered once");
        assert!((f.overlap - 210.0 * 15.4).abs() < 1.0, "{}", f.overlap);
    }
}

#[test]
fn the_side_holds_while_the_target_trembles_on_a_boundary() {
    let spec = readout_spec();
    // a box over the up-right readout, its edge just where the target trembles; and boxes on every side, where no
    // side is clear and the least overlap swaps by a hair
    let base = [600.0, 400.0, 120.0, 40.0];
    let l = labels(base, &spec, 1.0);
    let edge = vec![[l[0][0], l[0][1] - 40.0, 210.0, 40.0]];
    let all: Vec<[f32; 4]> = l
        .iter()
        .map(|b| [b[0] + 20.0, b[1] - 60.0, 170.0, 130.0])
        .collect();
    for avoid in [edge, all] {
        let mut held: Option<ReticleFit> = None;
        let mut turns = 0;
        for i in 0..600 {
            let a = i as f32 * 0.9;
            let t = [
                base[0] + 2.0 * a.sin(),
                base[1] + 2.0 * (a * 1.3).cos(),
                120.0,
                40.0,
            ];
            let f = fit_clear(t, BOUNDS, &spec, &avoid, held.as_ref());
            if held.is_some_and(|h| h.side != f.side || h.reach != f.reach) {
                turns += 1;
            }
            held = Some(f);
        }
        assert!(
            turns <= 1,
            "the readout changed place {turns} times in 10 s"
        );
    }
}

#[test]
fn a_held_side_gives_way_as_soon_as_it_is_covered_and_another_is_clear() {
    let spec = readout_spec();
    let target = TARGETS[1];
    let first = fit_clear(target, BOUNDS, &spec, &[], None);
    assert_eq!(first.side, [1.0, -1.0]);
    let avoid = [[first.label[0] + 100.0, first.label[1] - 60.0, 400.0, 120.0]];
    let f = fit_clear(target, BOUNDS, &spec, &avoid, Some(&first));
    assert_eq!(covered(f.label, &avoid), 0.0);
    // and stays there once the first place is free again
    let back = fit_clear(target, BOUNDS, &spec, &[], Some(&f));
    assert_eq!((back.side, back.reach), (f.side, f.reach));
}

#[test]
fn the_readout_stays_inside_the_bounds_wherever_the_target_is() {
    let spec = readout_spec();
    let mut r = Seeded(7);
    let (_, avoid) = page_of_boxes(&mut r);
    let mut held: Option<ReticleFit> = None;
    for i in 0..60 {
        for j in 0..40 {
            let target = [i as f32 * 24.0, j as f32 * 22.0, 40.0, 24.0];
            let f = fit_clear(target, BOUNDS, &spec, &avoid, held.as_ref());
            assert!(within_bounds(f.label), "{target:?}: {:?}", f.label);
            // the frames are inside whenever half the margins would fit them
            let least = layout(target, &spec, 0.5, SIDES[0], 1.0);
            let c = least.centre;
            let r = [
                least.ring[0] + GAP * 0.5 + TICK_LEN,
                least.ring[1] + GAP * 0.5 + TICK_LEN,
            ];
            if c[0] - r[0] >= 0.0
                && c[1] - r[1] >= 0.0
                && c[0] + r[0] <= BOUNDS[2]
                && c[1] + r[1] <= BOUNDS[3]
            {
                let e = f.extent();
                assert!(
                    f.in_bounds
                        && e[0] >= -0.01
                        && e[1] >= -0.01
                        && e[2] <= BOUNDS[2] + 0.01
                        && e[3] <= BOUNDS[3] + 0.01,
                    "{target:?}: {e:?}"
                );
            }
            held = Some(f);
        }
    }
}

fn stem_reveal(p: &ReticlePose) -> f32 {
    p.pieces
        .iter()
        .find(|p| p.shape == ReticleShape::Stem)
        .expect("a stem")
        .reveal
}

#[test]
fn a_lock_on_a_moving_box_never_jumps() {
    let mut r = LockOn::new(readout_spec(), BOUNDS);
    // a row of tiles' text under the target's path
    let avoid: Vec<[f32; 4]> = (0..6)
        .map(|i| {
            [
                200.0 + 220.0 * i as f32,
                330.0 + 70.0 * (i % 2) as f32,
                120.0,
                60.0,
            ]
        })
        .collect();
    r.set_avoid(&avoid);
    let path = |t: f64| {
        [
            (300.0 + 240.0 * t) as f32,
            (420.0 + 60.0 * (t * 1.7).sin()) as f32,
            60.0,
            30.0,
        ]
    };
    r.lock(path(0.0), 0.0);
    let dt = 1.0 / 960.0;
    let mut last: Option<ReticlePose> = None;
    let mut speed: Option<[f32; 2]> = None;
    let mut turns = 0;
    let mut turned_at = f64::NEG_INFINITY;
    for i in 0..(4.0 / dt) as usize {
        let t = i as f64 * dt;
        // the host's fixes at 60 Hz
        if i % 16 == 0 {
            r.follow(path(t), t);
        }
        let p = r.pose(t).expect("locked");
        if let Some(l) = &last {
            let d = [
                p.fit.centre[0] - l.fit.centre[0],
                p.fit.centre[1] - l.fit.centre[1],
            ];
            assert!(d[0].hypot(d[1]) < 1.0, "the box jumped {d:?} at {t:.3}");
            let v = [d[0] / dt as f32, d[1] / dt as f32];
            if let Some(s) = speed {
                assert!(
                    (v[0] - s[0]).hypot(v[1] - s[1]) < 30.0,
                    "its speed jumped {s:?} -> {v:?} at {t:.3}"
                );
            }
            speed = Some(v);
            // the readout moves with the box; it changes place only while nothing of it is drawn
            let moved = [
                p.fit.label[0] - l.fit.label[0] - d[0],
                p.fit.label[1] - l.fit.label[1] - d[1],
            ];
            if moved[0].hypot(moved[1]) > 1.0 {
                turns += 1;
                assert!(
                    stem_reveal(&p) < 0.02 && stem_reveal(l) < 0.02,
                    "it jumped {moved:?} in view at {t:.3}"
                );
                assert!(
                    t - turned_at > 0.3,
                    "two moves within {:.3} s",
                    t - turned_at
                );
                turned_at = t;
            }
            assert!(
                (stem_reveal(&p) - stem_reveal(l)).abs() < 0.05,
                "the readout blinked at {t:.3}"
            );
        }
        last = Some(p);
    }
    assert!(
        turns >= 1,
        "the path crosses text, the readout moves off it"
    );
    // the target stops: the lock rests on it, asking nothing
    let stop = path(4.0);
    r.follow(stop, 4.0);
    let mut t = 4.0;
    loop {
        let _ = r.pose(t);
        if !r.needs_frame(t) {
            break;
        }
        t += 1.0 / 120.0;
        assert!(t < 7.0, "it never rested");
    }
    let rest = r.pose(t).expect("locked");
    assert_eq!(rest.fit.target, stop);
    assert_eq!(covered(rest.fit.label, &avoid), 0.0);
    assert!((0..120).all(|i| {
        let u = t + f64::from(i) / 120.0;
        let _ = r.pose(u);
        !r.needs_frame(u)
    }));
}

#[test]
fn riding_a_steady_target_does_not_lag_and_rests_on_it_exactly() {
    let mut r = locked([300.0, 400.0, 24.0, 24.0], 0.0);
    let v = 240.0f32;
    let at = |t: f64| [300.0 + v * t as f32, 400.0, 24.0, 24.0];
    let mut worst = 0.0f32;
    for i in 0..240 {
        let t = f64::from(i) / 120.0;
        r.ride(at(t), [v, 0.0], t);
        let p = r.pose(t).expect("locked");
        if t > 0.6 {
            worst = worst.max((p.fit.target[0] - at(t)[0]).abs());
        }
    }
    assert!(worst < 3.0, "it rides {worst} px off a 240 px/s target");
    // stopped: exactly on it, no frame asked even while the host goes on saying where it is
    let end = at(2.0);
    let mut t = 2.0;
    loop {
        r.ride(end, [0.0, 0.0], t);
        let _ = r.pose(t);
        if !r.needs_frame(t) {
            break;
        }
        t += 1.0 / 120.0;
        assert!(t < 5.0, "it never rested");
    }
    assert_eq!(r.pose(t).expect("locked").fit.target, end);
    // a wild speed (a target that jumped) never throws the reticle past it
    r.ride([1000.0, 400.0, 24.0, 24.0], [90_000.0, 0.0], t);
    for i in 0..240 {
        let u = t + f64::from(i) / 120.0;
        let x = r.pose(u).expect("locked").fit.target[0];
        assert!(x < 1000.0 + 64.0, "thrown to {x}");
    }
}

#[test]
fn a_fit_with_24_boxes_costs_under_a_tenth_of_a_millisecond() {
    let spec = readout_spec();
    let mut r = Seeded(3);
    let mut avoid = Vec::new();
    while avoid.len() < 24 {
        avoid.extend(page_of_boxes(&mut r).1);
    }
    avoid.truncate(24);
    let mut cost = Vec::new();
    let mut held = None;
    for i in 0..2000 {
        let target = [300.0 + (i % 900) as f32, 300.0, 120.0, 40.0];
        let at = std::time::Instant::now();
        let f = std::hint::black_box(fit_clear(target, BOUNDS, &spec, &avoid, held.as_ref()));
        cost.push(at.elapsed().as_secs_f64() * 1e3);
        held = Some(f);
    }
    cost.sort_by(f64::total_cmp);
    let (median, p95) = (cost[1000], cost[1900]);
    println!("fit_clear, 24 boxes, n=2000: median {median:.5} ms p95 {p95:.5} ms");
    assert!(p95 < 0.1, "p95 {p95} ms");
}

#[test]
fn riding_a_target_round_a_sharp_corner_stays_on_it_and_a_jump_is_sprung() {
    let mut r = locked([300.0, 400.0, 24.0, 24.0], 0.0);
    let (dt, v) = (1.0 / 120.0, 420.0f32);
    let mut at = [300.0f32, 400.0];
    let (mut worst, mut last) = (0.0f32, None::<[f32; 4]>);
    for i in 1..=240 {
        // right, then straight down, then back left: each turn is a corner, as on a road drawn as a line
        let way = match i {
            ..=80 => [v, 0.0],
            81..=160 => [0.0, v],
            _ => [-v, 0.0],
        };
        at = [at[0] + way[0] * dt as f32, at[1] + way[1] * dt as f32];
        let t = f64::from(i) * dt;
        r.ride([at[0], at[1], 24.0, 24.0], way, t);
        let b = r.pose(t).expect("locked").fit.target;
        worst = worst.max((b[0] - at[0]).hypot(b[1] - at[1]));
        if let Some(l) = last {
            let step = (b[0] - l[0]).hypot(b[1] - l[1]);
            assert!(step < v * dt as f32 * 1.5, "a step of {step} px");
        }
        last = Some(b);
    }
    assert!(worst < 1.0, "{worst} px off round the corners");
    // the target jumps 300 px between two frames: no step, the reticle springs there and rests
    let from = last.expect("a pose");
    let mut t = 240.0 * dt;
    let to = [at[0] + 300.0, at[1], 24.0, 24.0];
    t += dt;
    r.ride(to, [300.0 / dt as f32, 0.0], t);
    let b = r.pose(t).expect("locked").fit.target;
    assert!(
        (b[0] - from[0]).abs() < 12.0,
        "it jumped {} px",
        b[0] - from[0]
    );
    while r.needs_frame(t) {
        t += dt;
        r.ride(to, [0.0, 0.0], t);
        let _ = r.pose(t);
        assert!(t < 6.0, "it never rested");
    }
    assert_eq!(r.pose(t).expect("locked").fit.target, to);
}

//! The iris: held between its disc and its reach whatever it does, the same picture again once calm, seeded, cheap.

use std::time::Instant;

use super::*;

const SPEC: FibreRingSpec = FibreRingSpec::DEFAULT;

/// The least distance from the center to the line between two points.
fn nearest(a: (f32, f32), b: (f32, f32)) -> f32 {
    let d = (b.0 - a.0, b.1 - a.1);
    let len = d.0 * d.0 + d.1 * d.1;
    let t = if len > 0.0 {
        (-(a.0 * d.0 + a.1 * d.1) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a.0 + d.0 * t).hypot(a.1 + d.1 * t)
}

fn assert_held(iris: &FibreRing, when: &str) {
    const E: f32 = 1e-3;
    assert_eq!(iris.fibres().len(), SPEC.fibres, "{when}");
    for f in iris.fibres() {
        for (x, y) in f.at {
            let r = x.hypot(y);
            assert!(
                (SPEC.disc - E..=SPEC.reach + E).contains(&r),
                "{when}: a point at {r}"
            );
        }
        for w in f.at.windows(2) {
            assert!(
                nearest(w[0], w[1]) >= SPEC.disc - E,
                "{when}: a line cuts the disc, {w:?}"
            );
        }
        assert!((0.0..=1.0).contains(&f.light) && (0.0..=1.0).contains(&f.ray));
    }
    for g in iris.grains() {
        let r = g.x.hypot(g.y);
        assert!(
            (SPEC.disc - E..=SPEC.reach + E).contains(&r),
            "{when}: a grain at {r}"
        );
    }
}

/// Steps at `fps` from `t` until calm; the time then.
fn calm(iris: &mut FibreRing, mut t: f64, fps: f64) -> f64 {
    let end = t + 4.0;
    while iris.step(t) {
        t += 1.0 / fps;
        assert!(t < end, "calm within 4 s");
    }
    t
}

/// How long each fiber is, root to tip, and how far round its tip lies from its root (radians).
fn shape(f: &RingFibre) -> (f32, f32) {
    let ((ax, ay), (bx, by)) = (f.at[0], f.at[FIBRE_POINTS - 1]);
    (
        bx.hypot(by) - ax.hypot(ay),
        (ax * by - ay * bx).atan2(ax * bx + ay * by).abs(),
    )
}

/// The most a fiber's drawn line turns from the ring's radius at its root, any stretch of it, radians.
fn turn(f: &RingFibre) -> f32 {
    let (ax, ay) = f.at[0];
    let off = |w: &[(f32, f32)]| {
        let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
        (ax * dy - ay * dx).atan2(ax * dx + ay * dy).abs()
    };
    f.at.windows(2).map(off).fold(0.0, f32::max)
}

/// How far out the mean fiber's tip stands.
fn mean_tip(iris: &FibreRing) -> f32 {
    let tips = iris.fibres().iter().map(|f| {
        let (x, y) = f.at[FIBRE_POINTS - 1];
        x.hypot(y)
    });
    tips.sum::<f32>() / iris.fibres().len() as f32
}

#[test]
fn no_fibre_enters_the_disc_or_leaves_the_reach() {
    for seed in [1, 30, 0xffff_ffff] {
        for l in 0..=10 {
            let level = l as f32 / 10.0;
            let mut iris = FibreRing::new(SPEC, seed, level);
            assert_held(&iris, &format!("seed {seed}, calm at {level}"));
            let a = level * TAU;
            iris.lean((a.cos(), a.sin()), 1.0);
            iris.level(1.0 - level, 1.0);
            for k in 0..150 {
                let t = 1.0 + f64::from(k) / 60.0;
                if k % 20 == 5 {
                    iris.flare(a + k as f32, t);
                }
                iris.step(t);
                assert_held(&iris, &format!("seed {seed}, from {level} at {t:.2}"));
            }
        }
    }
}

#[test]
fn a_flare_draws_rays_out_and_closes_to_the_same_calm() {
    for fps in [60.0, 120.0, 37.0] {
        let mut iris = FibreRing::new(SPEC, 30, 0.5);
        let (fibres, grains) = (iris.fibres().to_vec(), iris.grains().to_vec());
        assert!(!iris.needs_frame(), "calm as it opens");
        assert!(!iris.step(9.0), "and stays so");
        assert!(iris.flare(2.0, 10.0));
        // how much longer than calm the eighth that grow most are
        let grown = |iris: &FibreRing| {
            let both = iris.fibres().iter().zip(&fibres);
            let mut v: Vec<f32> = both.map(|(f, was)| shape(f).0 - shape(was).0).collect();
            v.sort_by(f32::total_cmp);
            v[420..].iter().sum::<f32>() / 60.0
        };
        let (mut far, mut straight) = (0.0f32, 0.0f32);
        let mut t = 10.0;
        while iris.step(t) {
            far = far.max(grown(&iris));
            straight = straight.max(iris.fibres().iter().map(|f| f.ray).sum::<f32>() / 480.0);
            t += 1.0 / fps;
            assert!(t < 14.0, "it closes");
        }
        assert!(far > 0.3 * (SPEC.reach - SPEC.disc), "rays stretch: {far}");
        assert!(straight > 0.8, "most are rays at once: {straight}");
        assert_eq!(iris.fibres(), fibres, "{fps} fps");
        assert_eq!(iris.grains(), grains, "{fps} fps");
        assert!(!iris.needs_frame() && !iris.step(t + 5.0));
        assert_eq!(iris.fibres(), fibres);
    }
}

/// At its height a flare is light leaving a rim, not lashes round it: straight rays along the ring's own radii, most of
/// them short and one in eight long, each fading to its tip, and none so far out as the reach.
#[test]
fn a_flare_is_a_corona_and_not_a_fringe() {
    for (seed, level) in [(1, 0.1), (30, 0.5), (30, 0.95), (77, 0.95)] {
        let when = format!("seed {seed} at {level}");
        let mut iris = FibreRing::new(SPEC, seed, level);
        iris.flare(2.0, 0.0);
        let rays = |i: &FibreRing| i.fibres().iter().map(|f| f.ray).sum::<f32>();
        let (mut peak, mut most) = (iris.fibres().to_vec(), 0.0);
        for k in 0..120 {
            iris.step(f64::from(k) / 120.0);
            if rays(&iris) > most {
                (peak, most) = (iris.fibres().to_vec(), rays(&iris));
            }
        }
        let bend = peak.iter().map(|f| shape(f).1).fold(0.0, f32::max);
        let mut long: Vec<f32> = peak.iter().map(|f| shape(f).0).collect();
        long.sort_by(f32::total_cmp);
        let eighth = long[420..].iter().sum::<f32>() / 60.0;
        println!(
            "iris: {when}, most bend {bend:.3}, median ray {:.1}, longest eighth {eighth:.1}",
            long[240]
        );
        assert!(bend < 0.05, "{when}: a ray bends by {bend}");
        assert!(
            eighth > 2.0 * long[240] && long[425] > 1.5 * long[410],
            "{when}: rays of one length, {eighth} and {}",
            long[240]
        );
        for f in &peak {
            assert!(f.light_at(1.0) < 0.5 * f.light_at(0.0), "{when}: {f:?}");
            let (x, y) = f.at[FIBRE_POINTS - 1];
            let out = (x.hypot(y) - SPEC.disc) / (SPEC.reach - SPEC.disc);
            assert!(out < 0.93, "{when}: a ray's tip at {out} of the way");
        }
    }
    let calm = FibreRing::new(SPEC, 30, 0.5);
    for f in calm.fibres() {
        assert_eq!(f.light_at(1.0), f.light, "a calm fibre is even");
    }
}

/// Nothing is both long and curved: in every frame of a flare, first to last, a fiber longer than it stands when calm
/// is straight. Measured on the drawn points, whatever the fiber says of itself.
#[test]
fn a_fibre_is_straight_before_it_lengthens_and_until_it_is_short_again() {
    for (seed, level) in [(1, 0.1), (30, 0.5), (30, 0.95), (77, 0.95)] {
        let mut iris = FibreRing::new(SPEC, seed, level);
        let calm: Vec<f32> = iris.fibres().iter().map(|f| shape(f).0).collect();
        assert!(iris.flare(2.0, 0.0));
        let (mut longer, mut bent, mut worst, mut frames) = (0, 0, (0.0f32, 0, 0.0), 0);
        for k in 1.. {
            if !iris.step(f64::from(k) / 60.0) {
                break;
            }
            frames = k;
            for (f, was) in iris.fibres().iter().zip(&calm) {
                if shape(f).0 > was + 0.25 {
                    longer += 1;
                    let a = turn(f);
                    bent += u32::from(a >= 0.05);
                    if a > worst.0 {
                        worst = (a, k, f.ray);
                    }
                }
            }
        }
        println!(
            "iris: seed {seed} at {level}, {frames} frames, {longer} longer than calm, {bent} of them bent; the most \
             {:.3} at frame {}, {:.2} a ray",
            worst.0, worst.1, worst.2
        );
        assert!(longer > 60, "rays lengthen");
        assert_eq!(bent, 0, "seed {seed} at {level}: long and curved");
    }
}

/// The swirl's turn ends on the picture it left: just before it is let go, a grain stands on every grain's place.
#[test]
fn a_flare_turns_the_swirl_onto_itself() {
    let mut iris = FibreRing::new(SPEC, 30, 0.5);
    let was = iris.grains().to_vec();
    iris.flare(0.0, 0.0);
    iris.step(0.5 * (FLARE + ROUND));
    let half = iris.grains()[0];
    assert!(
        (half.x - was[0].x).hypot(half.y - was[0].y) > 5.0,
        "it turns"
    );
    iris.step(FLARE + ROUND - 1e-6);
    assert_eq!(iris.flaring(), 1);
    for w in &was {
        assert!(
            iris.grains()
                .iter()
                .any(|g| (g.x - w.x).hypot(g.y - w.y) < 0.05 && g.light == w.light),
            "no grain on {w:?}"
        );
    }
}

#[test]
fn a_higher_level_stands_taller_and_a_breath_ends_on_it() {
    let mut iris = FibreRing::new(SPEC, 7, 0.2);
    let low = mean_tip(&iris);
    iris.level(0.9, 1.0);
    assert!(iris.needs_frame());
    let t = calm(&mut iris, 1.0, 60.0);
    println!("iris: a breath of 0.7 takes {:.2} s", t - 1.0);
    assert!(mean_tip(&iris) > low + 4.0);
    assert_eq!(
        iris.fibres(),
        FibreRing::new(SPEC, 7, 0.9).fibres(),
        "calm at a level is that level's calm"
    );
    // the feed's usual change is over before its next beat
    iris.level(0.8, 10.0);
    let t = calm(&mut iris, 10.0, 60.0);
    println!("iris: a breath of 0.1 takes {:.2} s", t - 10.0);
    assert!(
        t - 10.0 < 0.7,
        "a feed that beats every 0.9 s leaves it calm between"
    );
    // the same level again asks nothing
    iris.level(0.8, 20.0);
    assert!(!iris.needs_frame());
}

#[test]
fn it_leans_toward_the_point_and_stands_up_again() {
    let mut iris = FibreRing::new(SPEC, 7, 0.5);
    let was = iris.fibres().to_vec();
    iris.lean((3.0, 0.0), 1.0);
    let t = calm(&mut iris, 1.0, 60.0);
    let side = |iris: &FibreRing, right: bool| {
        let tips = iris.fibres().iter().filter_map(|f| {
            let (x, y) = f.at[0];
            let r = |p: (f32, f32)| p.0.hypot(p.1);
            ((x > 0.7 * r((x, y))) == right && x.abs() > 0.7 * r((x, y)))
                .then(|| r(f.at[FIBRE_POINTS - 1]) - r(f.at[0]))
        });
        let v: Vec<f32> = tips.collect();
        v.iter().sum::<f32>() / v.len() as f32
    };
    let (near, far) = (side(&iris, true), side(&iris, false));
    assert!(near > 1.5 * far, "near {near}, far {far}");
    iris.lean((0.0, 0.0), t);
    calm(&mut iris, t, 60.0);
    assert_eq!(iris.fibres(), was);
}

#[test]
fn the_same_seed_gives_the_same_fibres() {
    let run = |seed: u32| {
        let mut iris = FibreRing::new(SPEC, seed, 0.4);
        iris.level(0.7, 0.0);
        iris.flare(1.0, 0.1);
        iris.lean((0.5, 0.5), 0.1);
        let mut all = vec![];
        for k in 0..40 {
            iris.step(f64::from(k) / 60.0);
            all.extend_from_slice(iris.fibres());
        }
        all
    };
    assert_eq!(run(5), run(5));
    assert_ne!(run(5), run(6));
}

/// No fiber jumps, a flare on a flare and a change of level mid-way included: at four times the frame rate the most a
/// point moves in a frame is about a quarter.
#[test]
fn nothing_jumps() {
    let most = |fps: u32| {
        let mut iris = FibreRing::new(SPEC, 30, 0.3);
        let mut was = iris.fibres().to_vec();
        let mut most = 0.0f32;
        for k in 0..4 * fps {
            let t = f64::from(k) / f64::from(fps);
            match k * 240 / fps {
                n @ (20 | 60 | 130) if k * 240 % fps == 0 => {
                    assert!(iris.flare(n as f32, t));
                }
                90 => iris.level(0.9, t),
                100 => iris.lean((-1.0, 0.0), t),
                _ => {}
            }
            iris.step(t);
            for (a, b) in was.iter().zip(iris.fibres()) {
                for (p, q) in a.at.iter().zip(b.at) {
                    most = most.max((p.0 - q.0).hypot(p.1 - q.1));
                }
            }
            was.copy_from_slice(iris.fibres());
        }
        assert!(!iris.needs_frame());
        most
    };
    let (slow, quick) = (most(240), most(960));
    println!("iris: the most a point moves is {slow:.2} in 1/240 s, {quick:.2} in 1/960 s");
    assert!(quick < 0.35 * slow, "{slow} at 240, {quick} at 960");
}

#[test]
fn settle_and_still_stand_at_once() {
    let mut iris = FibreRing::new(SPEC, 7, 0.2);
    iris.level(0.9, 1.0);
    iris.flare(0.0, 1.0);
    iris.step(1.2);
    iris.settle();
    assert!(!iris.needs_frame());
    assert_eq!(iris.fibres(), FibreRing::new(SPEC, 7, 0.9).fibres());

    let still = FibreRingSpec {
        still: true,
        ..SPEC
    };
    let mut iris = FibreRing::new(still, 7, 0.2);
    assert!(!iris.flare(0.0, 1.0));
    iris.lean((1.0, 0.0), 1.0);
    iris.level(0.9, 1.0);
    assert!(!iris.needs_frame());
    assert_eq!(iris.fibres(), FibreRing::new(SPEC, 7, 0.9).fibres());
}

#[test]
fn a_seventh_flare_at_once_is_not_taken() {
    let mut iris = FibreRing::new(SPEC, 7, 0.2);
    for k in 0..FLARES {
        assert!(iris.flare(0.0, 1.0 + 0.01 * k as f64));
    }
    assert!(!iris.flare(0.0, 1.1));
    assert_eq!(iris.flaring(), FLARES);
    calm(&mut iris, 1.2, 60.0);
    assert!(iris.flare(0.0, 9.0));
}

/// Unoptimized, as the tests are built. Every run does the same work, so each step's quickest time over the runs is its
/// own and the rest is the machine's other work.
#[test]
fn a_step_is_under_a_millisecond() {
    let mut ms = vec![f64::MAX; 600];
    for _ in 0..5 {
        let mut iris = FibreRing::new(SPEC, 30, 0.3);
        for (k, best) in ms.iter_mut().enumerate() {
            let t = k as f64 / 60.0;
            if k % 12 == 0 {
                iris.flare(k as f32, t);
                iris.level(if k % 24 == 0 { 0.2 } else { 0.8 }, t);
            }
            let t0 = Instant::now();
            iris.step(t + 0.001);
            *best = best.min(t0.elapsed().as_secs_f64() * 1e3);
        }
    }
    ms.sort_by(f64::total_cmp);
    let (median, p95) = (ms[300], ms[570]);
    println!("iris step and build, 480 fibres, 600 steps, the best of 5 runs: median {median:.3} ms p95 {p95:.3} ms");
    assert!(p95 < 1.0, "a step's p95 is {p95} ms");
}

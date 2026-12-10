//! Swell, Mosaic and Meridian, voice-ring's three remaining types (`src/styles/swell.wgsl`, `mosaic.wgsl`,
//! `meridian.wgsl` on `voice_ring.wgsl`). They resolve by id and name, Labs-only ports with their notice, clear of the
//! names already taken (this crate's Signal, the Glyph's Pixel look), and rest like every look. The numbers their
//! shaders bake are upstream's. The geometry each pixel's search stands on is held to brute force here, on CPU twins of
//! the WGSL: the inverse Fibonacci mapping finds every dot near a direction, Swell's closed-form mean is its dots'
//! mean, and Meridian's arc search finds the nearest point of a bent great circle. And the face pins the voice's shape
//! into each.

use vulpine_gpui_motion::skin;

use crate::thinking::geom::{fib_dir, hash_d, TAU};
use crate::{find, find_named, FaceInputs, OrbFace, OrbStyle, Phase, Provenance};

pub(crate) const LOOKS: [(&str, &str); 3] = [
    ("swell", "Swell"),
    ("mosaic", "Mosaic"),
    ("meridian", "Meridian"),
];

pub(crate) fn look(id: &str) -> &'static OrbStyle {
    find(id).unwrap_or_else(|| panic!("{id} is not in the registry"))
}

/// The first test: each look resolves by id and name, Labs-only, a voice-ring port; at idle it comes to rest (the host
/// asks for no frame), speaking it never does, and under Reduce Motion every state is one still.
#[test]
fn each_voice_ring_look_resolves_and_rests() {
    const HZ: f64 = 60.0;
    for (id, name) in LOOKS {
        let style = look(id);
        assert!(std::ptr::eq(find_named(name).unwrap(), style), "{name}");
        assert!(style.labs, "{id} starts in Labs");
        assert_eq!(style.provenance, Provenance::Port("voice-ring"));
        let run = |phase: Phase, reduced: bool| {
            let inputs = FaceInputs {
                style,
                phase,
                reduced_motion: reduced,
                output: if phase == Phase::Speaking { 0.6 } else { 0.0 },
                ..FaceInputs::default()
            };
            let mut face = OrbFace::new(&inputs, 0.0);
            let mut settled_at = None;
            for k in 0..=(6.0 * HZ) as usize {
                let settled = face.step(&inputs, k as f64 / HZ, [128.0, 128.0]).settled;
                match (settled, settled_at) {
                    (true, None) => settled_at = Some(k),
                    (false, _) => settled_at = None,
                    _ => {}
                }
            }
            settled_at
        };
        assert!(run(Phase::Idle, false).is_some(), "{id}: rests at idle");
        assert!(
            run(Phase::Speaking, false).is_none(),
            "{id}: moves while speaking"
        );
        for phase in [
            Phase::Idle,
            Phase::Listening,
            Phase::Thinking,
            Phase::Speaking,
        ] {
            assert!(
                run(phase, true).is_some(),
                "{id}: {phase:?} under Reduce Motion rests"
            );
        }
    }
}

/// Upstream's "signal" is not this crate's Signal and its "pixel" is not the Glyph's Pixel look: the names a person
/// says reach the look they mean.
#[test]
fn the_names_do_not_collide() {
    assert_eq!(
        find_named("signal").unwrap().id,
        "signal",
        "Signal stays the banded sphere"
    );
    assert!(
        find_named("pixel").is_none(),
        "Pixel is the Glyph's look, not an orb style"
    );
    assert_eq!(find_named("mosaic").unwrap().id, "mosaic");
    assert_eq!(find_named("meridian").unwrap().id, "meridian");
    assert_eq!(find_named("swell").unwrap().id, "swell");
}

/// The value of `const NAME: f32 = value;` in a look's shader.
fn shader_const(style: &OrbStyle, name: &str) -> f64 {
    let at = style
        .frag
        .find(&format!("const {name}: "))
        .unwrap_or_else(|| panic!("{}: no const {name}", style.id));
    let line = style.frag[at..].lines().next().unwrap();
    line.split('=')
        .nth(1)
        .unwrap()
        .trim()
        .trim_end_matches(';')
        .parse()
        .unwrap()
}

/// Meridian's hash table (`ME_H`, each circle's tumble rate and start) is upstream's sin hash on doubles, and Swell's and
/// Mosaic's baked numbers are their formulas'.
#[test]
fn the_shaders_numbers_are_upstreams() {
    let meridian = look("meridian");
    let at = meridian.frag.find("var<private> ME_H").unwrap();
    let body = &meridian.frag[at..];
    let table: Vec<f64> = body[body.find(">(").unwrap() + 2..body.find(");").unwrap()]
        .replace("vec2f(", "")
        .replace(')', "")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.parse().unwrap())
        .collect();
    assert_eq!(table.len(), 24);
    for k in 0..12 {
        let kf = k as f64;
        assert!(
            (table[2 * k] - hash_d(kf, 2.1)).abs() < 1e-6,
            "circle {k}'s rate"
        );
        assert!(
            (table[2 * k + 1] - hash_d(kf, 6.6)).abs() < 1e-6,
            "circle {k}'s start"
        );
    }
    let norm = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let swell = look("swell");
    for (name, k) in [
        ("SW_KL1", norm([2.1, 1.3, 0.0])),
        ("SW_KL2", norm([0.0, -1.9, 1.7])),
        ("SW_KFD", norm([5.3 - 3.1, -4.7, -4.1])),
        ("SW_KFS", norm([5.3 + 3.1, 4.7, -4.1])),
    ] {
        assert!((shader_const(swell, name) - k).abs() < 1e-6, "{name}");
    }
    assert!((shader_const(look("mosaic"), "MO_LN") - norm([-0.45, 0.55, 0.7])).abs() < 1e-6);
}

/// The twin of `vr_fib_cell`: (F0, F1, c0, c1) for direction `p` on an `n`-point lattice.
fn fib_cell(p: [f64; 3], n: f64) -> [f64; 4] {
    let phi_g = (1.0 + 5.0f64.sqrt()) / 2.0;
    let k3 = [p[0], -p[2], p[1]];
    let phi = k3[1].atan2(k3[0]).min(std::f64::consts::PI);
    let ct = k3[2];
    let k = ((n * std::f64::consts::PI * 5.0f64.sqrt() * (1.0 - ct * ct).max(1e-9)).ln()
        / (phi_g * phi_g).ln())
    .floor()
    .max(2.0);
    let fk = phi_g.powf(k) / 5.0f64.sqrt();
    let (f0, f1) = (fk.round(), (fk * phi_g).round());
    let turn = |f: f64| TAU * ((f * (phi_g - 1.0) + 0.5).fract() - 0.5);
    let (t0, t1) = (turn(f0), turn(f1));
    let (b00, b10, b01, b11) = (t0, -2.0 * f0 / n, t1, -2.0 * f1 / n);
    let det = b00 * b11 - b01 * b10;
    let (x, y) = (phi, ct - (1.0 - 1.0 / n));
    [
        f0,
        f1,
        ((b11 * x - b01 * y) / det).floor(),
        ((-b10 * x + b00 * y) / det).floor(),
    ]
}

/// A direction from two uniform draws.
fn sphere(u: f64, v: f64) -> [f64; 3] {
    let y = 2.0 * u - 1.0;
    let r = (1.0 - y * y).sqrt();
    [r * (TAU * v).cos(), y, r * (TAU * v).sin()]
}

/// The inverse Fibonacci mapping (the WGSL's formula, here in f64) finds, for directions all over the sphere and every
/// lattice size a look draws (180 at the smallest orb, 1260 at the largest), every dot within three quarters of a dot spacing among the sixteen lattice points of the
/// window each pixel asks: the dots a pixel can see are inside that (the largest dot, at full cloud, scan and bulge, is
/// under half a spacing on every size a look draws, and a pixel's reach a little more).
#[test]
fn the_fibonacci_window_holds_every_near_dot() {
    for n in [180usize, 288, 900, 1170, 1260] {
        let pts: Vec<[f64; 3]> = (0..n).map(|i| fib_dir(i, n)).collect();
        let spacing = (4.0 * std::f64::consts::PI / n as f64).sqrt();
        let mut missed = Vec::new();
        for s in 0..400 {
            let p = sphere(hash_d(f64::from(s), 1.1), hash_d(f64::from(s), 2.3));
            let c = fib_cell(p, n as f64);
            let window: Vec<i64> = (0..16)
                .map(|w| {
                    (c[0] * (c[2] + f64::from(w % 4) - 1.0)
                        + c[1] * (c[3] + f64::from(w / 4) - 1.0)) as i64
                })
                .collect();
            for (i, q) in pts.iter().enumerate() {
                let d =
                    ((q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2)).sqrt();
                if d < 0.75 * spacing && !window.contains(&(i as i64)) {
                    missed.push((n, s, i));
                }
            }
        }
        assert!(
            missed.is_empty(),
            "n {n}: near dots outside the window: {:?}",
            &missed[..missed.len().min(8)]
        );
    }
}

/// Swell takes its field's mean in closed form where upstream sums it over its dots: on every lattice a look draws and
/// at full voice the two agree to a thousandth of the bulge (a hundredth of a pixel on a 260 pt orb).
#[test]
fn swells_closed_form_mean_is_its_dots_mean() {
    let sinc = |a: f64| if a < 1e-4 { 1.0 } else { a.sin() / a };
    let norm = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let (a_lobe, a_fine) = (0.018 + 0.12 + 0.04, 0.045 + 0.03);
    for n in [180usize, 900, 1260] {
        for t in [0.0, 1.7, 4.4, 9.1] {
            let disp = |d: [f64; 3]| {
                a_lobe
                    * (0.55 * (2.1 * d[0] + 1.3 * d[1] + 0.9 * t).sin()
                        + 0.45 * (1.7 * d[2] - 1.9 * d[1] - 0.7 * t + 1.3).sin())
                    + a_fine
                        * (5.3 * d[0] - 4.1 * d[2] + 2.3 * t).sin()
                        * (4.7 * d[1] + 3.1 * d[0] - 1.7 * t).sin()
            };
            let dots = (0..n).map(|i| disp(fib_dir(i, n))).sum::<f64>() / n as f64;
            let closed = a_lobe
                * (0.55 * (0.9 * t).sin() * sinc(norm([2.1, 1.3, 0.0]))
                    + 0.45 * (-0.7 * t + 1.3).sin() * sinc(norm([0.0, -1.9, 1.7])))
                + a_fine
                    * 0.5
                    * ((4.0 * t).cos() * sinc(norm([2.2, -4.7, -4.1]))
                        - (0.6 * t).cos() * sinc(norm([8.4, 4.7, -4.1])));
            assert!(
                (dots - closed).abs() < 1e-3 * (a_lobe + a_fine),
                "n {n} t {t}: dots {dots} against {closed}"
            );
        }
    }
}

/// One great circle of the twin: the projected axes, the parameter shift to its principal axes and its 3D axes.
struct Circle {
    u3: [f64; 3],
    v3: [f64; 3],
    psi: f64,
    fa: f64,
    fb: f64,
}

fn circle(n: [f64; 3], yaw: f64) -> Circle {
    let ul = n[2].hypot(n[0]).max(1e-6);
    let u3 = [n[2] / ul, 0.0, -n[0] / ul];
    let v3 = [n[1] * u3[2], n[2] * u3[0] - n[0] * u3[2], -n[1] * u3[0]];
    let pt = crate::voice_ring_cpu::proj(yaw, 0.32, 0.0, 0.0);
    let pu = pt(u3[0], u3[1], u3[2]);
    let pv = pt(v3[0], v3[1], v3[2]);
    let (sa, sb) = ([pu[0], pu[1]], [pv[0], pv[1]]);
    let dot = |a: [f64; 2], b: [f64; 2]| a[0] * b[0] + a[1] * b[1];
    let psi = 0.5 * (2.0 * dot(sa, sb)).atan2(dot(sa, sa) - dot(sb, sb));
    let ea = [
        sa[0] * psi.cos() + sb[0] * psi.sin(),
        sa[1] * psi.cos() + sb[1] * psi.sin(),
    ];
    let eb = [
        -sa[0] * psi.sin() + sb[0] * psi.cos(),
        -sa[1] * psi.sin() + sb[1] * psi.cos(),
    ];
    let fa = ea[0].hypot(ea[1]);
    let fb = eb[0].hypot(eb[1]);
    let ah = [ea[0] / fa, ea[1] / fa];
    let bh = if fb > 1e-4 {
        [eb[0] / fb, eb[1] / fb]
    } else {
        [-ah[1], ah[0]]
    };
    Circle {
        u3,
        v3,
        psi,
        fa,
        fb: fb * (dot(eb, bh) + 1e-9).signum(),
    }
}

/// The bent point at ellipse parameter `phi`, in the ellipse's frame.
fn bent(c: &Circle, f: &impl Fn([f32; 3]) -> f32, phi: f64) -> [f64; 2] {
    let th = phi + c.psi;
    let p = [0, 1, 2].map(|i| (c.u3[i] * th.cos() + c.v3[i] * th.sin()) as f32);
    let g = 1.0 + f64::from(f(p));
    [c.fa * phi.cos() * g, c.fb * phi.sin() * g]
}

/// The WGSL's arc search: each half's nearest point on the bare ellipse (three Gauss-Newton steps from the point
/// straight across; a half farther than `reach` is skipped), then the bent curve's nearest basin among that point and
/// twenty-five along the half (its ends among them), refined by two Gauss-Newton steps on the bent curve and kept only if
/// nearer, each half clamped to itself: the nearest distance of the two halves.
fn search(c: &Circle, f: &impl Fn([f32; 3]) -> f32, pe: [f64; 2], reach: f64) -> f64 {
    use std::f64::consts::PI;
    let mut best = f64::INFINITY;
    let dist = |phi: f64| {
        let g = bent(c, f, phi);
        (g[0] - pe[0]).hypot(g[1] - pe[1])
    };
    for side in [1.0f64, -1.0] {
        let (lo, hi) = if side > 0.0 { (0.0, PI) } else { (-PI, 0.0) };
        let mut phi = side * (pe[0] / c.fa).clamp(-1.0, 1.0).acos();
        for _ in 0..3 {
            let e = [c.fa * phi.cos() - pe[0], c.fb * phi.sin() - pe[1]];
            let j = [-c.fa * phi.sin(), c.fb * phi.cos()];
            phi = (phi - (e[0] * j[0] + e[1] * j[1]) / (j[0] * j[0] + j[1] * j[1]).max(1e-6))
                .clamp(lo, hi);
        }
        if (c.fa * phi.cos() - pe[0]).hypot(c.fb * phi.sin() - pe[1]) > reach {
            continue;
        }
        let mut near = dist(phi);
        for i in 0..=24 {
            let at = lo + f64::from(i) * (PI / 24.0);
            let d = dist(at);
            if d < near {
                (near, phi) = (d, at);
            }
        }
        for _ in 0..2 {
            let g = bent(c, f, phi);
            let g1 = bent(c, f, phi + 0.01);
            let j = [(g1[0] - g[0]) / 0.01, (g1[1] - g[1]) / 0.01];
            let e = [g[0] - pe[0], g[1] - pe[1]];
            phi = (phi - (e[0] * j[0] + e[1] * j[1]) / (j[0] * j[0] + j[1] * j[1]).max(1e-6))
                .clamp(lo, hi);
        }
        best = best.min(dist(phi).min(near));
    }
    best
}

/// Meridian's arc search finds the nearest point of a bent great circle: for circles at every tilt (face on to edge
/// on) and the skin at full voice (a push of up to a third of the radius), every pixel within a line's reach of the
/// curve reads its distance within 0.4 % of the radius (under a pixel on a 260 pt orb) of the curve sampled densely.
#[test]
fn meridians_arc_search_finds_the_nearest_point() {
    let f = skin::field(0.02 + 0.14 + 0.06, 0.01 + 0.07 + 0.03, 3.7, 1.0);
    let mut worst = 0.0f64;
    for k in 0..24 {
        let kf = f64::from(k);
        let n = sphere(hash_d(kf, 4.1), hash_d(kf, 8.3));
        let c = circle(n, 0.42 + 0.08 * kf.sin());
        let dense: Vec<[f64; 2]> = (0..4000)
            .map(|i| bent(&c, &f, f64::from(i) / 4000.0 * TAU))
            .collect();
        for s in 0..60u32 {
            let at = dense[(s as usize * 67) % dense.len()];
            let off = 0.03 * (hash_d(kf + 0.5, f64::from(s)) - 0.5);
            let pe = [at[0] + off * 0.7, at[1] + off];
            let truth = dense
                .iter()
                .map(|g| (g[0] - pe[0]).hypot(g[1] - pe[1]))
                .fold(f64::INFINITY, f64::min);
            let err = (search(&c, &f, pe, 1.2 * (0.22 + 0.11) + 0.02) - truth).abs();
            if err > 0.004 {
                eprintln!("arc search: circle {k} point {s} off by {err:.4}");
            }
            worst = worst.max(err);
        }
    }
    assert!(
        worst < 0.004,
        "the arc search is {worst:.5} of the radius off the nearest point"
    );
}

/// The face pins the voice's shape into each look that declares it: speaking raises the bands (or the phrase level and
/// the spectrum), and once the face rests every pin is exactly 0.
#[test]
fn the_face_pins_the_voice_shape_and_brings_it_home() {
    for (id, keys) in [
        ("swell", &["voice_lo", "voice_mid", "voice_hi"][..]),
        ("mosaic", &["voice_lo", "voice_s1", "voice_s3"][..]),
        (
            "meridian",
            &["voice_hi", "voice_soft", "voice_soft_lo", "voice_soft_mid"][..],
        ),
    ] {
        let style = look(id);
        let speaking = FaceInputs {
            style,
            phase: Phase::Speaking,
            output: 0.8,
            ..FaceInputs::default()
        };
        let mut face = OrbFace::new(&speaking, 0.0);
        let mut u = face.step(&speaking, 0.0, [64.0; 2]).uniforms;
        let mut t = 0.0;
        for _ in 0..120 {
            t += 1.0 / 60.0;
            u = face.step(&speaking, t, [64.0; 2]).uniforms;
        }
        for key in keys {
            let at = style.param_index(key).unwrap();
            assert!(
                u.param(at) > 0.05,
                "{id} {key} while speaking: {}",
                u.param(at)
            );
        }
        let idle = FaceInputs {
            phase: Phase::Idle,
            output: 0.0,
            ..speaking
        };
        let mut settled = false;
        for _ in 0..360 {
            t += 1.0 / 60.0;
            let out = face.step(&idle, t, [64.0; 2]);
            (u, settled) = (out.uniforms, out.settled);
        }
        assert!(settled, "{id} rests after speaking");
        for key in keys {
            assert_eq!(
                u.param(style.param_index(key).unwrap()),
                0.0,
                "{id} {key} at rest"
            );
        }
    }
}

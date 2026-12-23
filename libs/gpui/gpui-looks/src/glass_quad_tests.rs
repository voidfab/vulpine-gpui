//! The one-quad slab's rules on its CPU twin: outside the corner's arc is clear; the bevel's light turns with no steps
//! where `glass_slab`'s rings jump; the face keeps its cap and the page under it its contrast; the sweep shows while it
//! runs and leaves nothing behind; the same slab is the same picture twice; its face, edge and band are `glass_slab`'s
//! away from the corners; a projected slab's pixels find their own points.

use super::*;
use crate::glass_slab::{contrast, marks, Facet, LightSweep, FACE_CAP, SWEEP_SECS, TEXT_FLOOR};

/// A callout card's size, its units.
const CARD: (f32, f32) = (168.0, 44.0);
const ROUND: f32 = 9.0;
/// Device px a unit for the close looks (the soft edge is under a twentieth of a unit).
const FINE: f32 = 32.0;
/// One 8-bit level.
const LEVEL: f32 = 1.0 / 255.0;

const TURNED: Facing = Facing {
    yaw: 0.9,
    pitch: -0.3,
};

fn card(tilt: Facing, sweep: Option<f32>) -> GlassQuad {
    GlassQuad {
        tilt,
        sweep,
        ..GlassQuad::flat(CARD, (0.0, 0.0), 1.0, ROUND)
    }
}

/// The same without glints (they sit at hashed places over the face and the bevel).
fn bare(tilt: Facing, sweep: Option<f32>) -> GlassQuad {
    let mut q = card(tilt, sweep);
    q.spec.glints = 0;
    q
}

fn tilts() -> Vec<Facing> {
    let mut out = Vec::new();
    for i in 0..=8 {
        for j in 0..=4 {
            out.push(Facing {
                yaw: -1.6 + 3.2 * i as f32 / 8.0,
                pitch: -0.8 + 1.6 * j as f32 / 4.0,
            });
        }
    }
    out
}

/// A slab drawn at one scale, read at points of the slab.
struct Drawn {
    u: GlassUniforms,
    g: Vec<PackedGlint>,
    origin: (f32, f32),
    scale: f32,
}

impl Drawn {
    fn new(q: &GlassQuad, scale: f32) -> Drawn {
        let b = q.bounds(scale);
        Drawn {
            u: q.uniforms(scale).expect("a slab with an area"),
            g: q.glints(),
            origin: (b.0, b.1),
            scale,
        }
    }

    /// The color at window px `p` (a flat card at 1 px a unit: the slab's own units).
    fn at(&self, p: (f32, f32)) -> [f32; 4] {
        let to = |v: f32, o: f32| (v - o) * self.scale;
        self.u
            .pixel(&self.g, (to(p.0, self.origin.0), to(p.1, self.origin.1)))
    }
}

fn far(a: [f32; 4], b: [f32; 4]) -> f32 {
    (0..4).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}

#[test]
fn a_corner_pixel_outside_the_radius_is_clear() {
    for tilt in [Facing::FLAT, TURNED] {
        let q = card(tilt, Some(0.4));
        let d = Drawn::new(&q, 2.0);
        let r = q.radius();
        // where the arc starts, from the corner along each axis
        let gap = r * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
        for (cx, cy, sx, sy) in [
            (0.0, 0.0, 1.0, 1.0),
            (CARD.0, 0.0, -1.0, 1.0),
            (CARD.0, CARD.1, -1.0, -1.0),
            (0.0, CARD.1, 1.0, -1.0),
        ] {
            let on = |s: f32| (cx + sx * s, cy + sy * s);
            assert_eq!(d.at(on(0.25))[3], 0.0, "the corner's own pixel is clear");
            assert_eq!(d.at(on(gap - 0.8))[3], 0.0, "clear up to the arc");
            assert!(d.at(on(gap + 0.8))[3] > 0.05, "glass inside the arc");
        }
        // `glass_slab` fills that pixel: its corners are square
        let square = marks(CARD.0, CARD.1, tilt, None, &q.spec);
        assert!(square.edge[0].quad[0] == (0.0, 0.0) && square.edge[0].rgba[3] > 0.0);
    }
    // the clear part of the corner's square is what the arc leaves of it, r^2 (1 - pi/4), within a fiftieth of r^2
    let q = bare(Facing::FLAT, None);
    let d = Drawn::new(&q, 8.0);
    let r = q.radius();
    let n = (r * 8.0) as usize;
    let mut open = 0.0;
    for y in 0..n {
        for x in 0..n {
            let p = ((x as f32 + 0.5) / 8.0, (y as f32 + 0.5) / 8.0);
            open += f32::from(u8::from(d.at(p)[3] == 0.0)) / 64.0;
        }
    }
    let want = r * r * (1.0 - std::f32::consts::FRAC_PI_4);
    assert!(
        (open - want).abs() < 0.02 * r * r,
        "{open} clear, {want} outside the arc"
    );
}

/// The biggest change between neighbors along a walk of `n` steps.
fn jump(n: usize, at: impl Fn(f32) -> [f32; 4]) -> f32 {
    let mut worst = 0.0f32;
    let mut last = at(0.0);
    for i in 1..=n {
        let c = at(i as f32 / n as f32);
        worst = worst.max(far(c, last));
        last = c;
    }
    worst
}

/// `glass_slab`'s bevel at a point on its top side: the ring there, premultiplied.
fn ring_at(m: &[Facet], x: f32, y: f32) -> [f32; 4] {
    m.iter()
        .find(|f| {
            let (x0, x1) = (f.quad[3].0.max(f.quad[0].0), f.quad[2].0.min(f.quad[1].0));
            y >= f.quad[0].1 && y < f.quad[2].1 && x >= x0 && x < x1
        })
        .map_or([0.0; 4], |f| {
            let [r, g, b, a] = f.rgba;
            [r * a, g * a, b * a, a]
        })
}

/// A walk over the slab: its name and its place at 0 to 1.
type Walk = (&'static str, Box<dyn Fn(f32) -> (f32, f32)>);

/// Walks across and along the bevel: in from the rim past its foot on every side (clear of the edge line and the
/// streak), down the left side past its middle (where an angle would wrap), and round a corner at one depth.
fn walks(q: &GlassQuad) -> Vec<Walk> {
    let (b, r) = (q.spec.bevel, q.radius());
    let (x, y) = (r + 3.0, CARD.1 * 0.5);
    let start = q.spec.edge + 0.05;
    let span = b + 1.5 - start;
    let mid = 0.45 * b;
    vec![
        ("top", Box::new(move |t| (x, start + span * t))),
        ("foot", Box::new(move |t| (x, CARD.1 - start - span * t))),
        ("left", Box::new(move |t| (start + span * t, y - 6.0))),
        ("right", Box::new(move |t| (CARD.0 - start - span * t, y))),
        (
            "left side",
            Box::new(move |t| (mid, r + (CARD.1 - 2.0 * r) * t)),
        ),
        (
            "corner",
            Box::new(move |t| {
                let quarter = std::f32::consts::FRAC_PI_2;
                let a = -0.3 + (quarter + 0.6) * t;
                let on = a.clamp(0.0, quarter);
                let (s, c) = on.sin_cos();
                let k = r - mid;
                (
                    r - k * c + (a - on).max(0.0) * r,
                    r - k * s + (-a).max(0.0) * r,
                )
            }),
        ),
    ]
}

#[test]
fn the_bevel_turns_with_no_steps() {
    for tilt in tilts() {
        let q = bare(tilt, None);
        let d = Drawn::new(&q, 256.0);
        for (name, walk) in walks(&q) {
            let seen = |t: f32| d.at(walk(t));
            let (coarse, fine) = (jump(100, seen), jump(800, seen));
            let bright = seen(0.5)[..3].iter().fold(0.0f32, |m, v| m.max(*v));
            assert!(
                bright > 0.2,
                "{name} at {tilt:?}: the bevel is lit ({bright})"
            );
            // smooth: an eighth of the step makes about an eighth of the change (a ring's edge would keep its jump)
            assert!(
                fine < 0.35 * coarse + 0.002,
                "{name} at {tilt:?}: {coarse} at 100 steps, {fine} at 800"
            );
        }
    }
    // the oracle's rings do step
    let m = marks(CARD.0, CARD.1, Facing::FLAT, None, &GlassSpec::CARD);
    let ring = |t: f32| ring_at(&m.bevel, 60.0, 0.05 + 4.8 * t);
    let (coarse, fine) = (jump(100, ring), jump(800, ring));
    assert!(fine > 0.9 * coarse && fine > 0.01, "{coarse} {fine}");
}

/// Light bone type on the dark page (the lit skin), and ink on paper (the plain skin), sRGB.
const BONE_ON_DARK: ([f32; 3], [f32; 3]) = ([0.92, 0.90, 0.85], [0.035, 0.04, 0.055]);
const INK_ON_PAPER: ([f32; 3], [f32; 3]) = ([0.11, 0.12, 0.14], [0.96, 0.95, 0.93]);

#[test]
fn the_face_keeps_its_cap_and_the_page_its_contrast() {
    for (name, (text, ground)) in [
        ("bone on dark", BONE_ON_DARK),
        ("ink on paper", INK_ON_PAPER),
    ] {
        let clear = contrast(text, ground);
        let mut worst = f32::MAX;
        for tilt in tilts() {
            for sweep in [None, Some(0.25), Some(0.5), Some(0.75)] {
                let q = bare(tilt, sweep);
                let d = Drawn::new(&q, 2.0);
                let b = q.spec.bevel;
                for i in 0..=24 {
                    for j in 0..=12 {
                        let p = (
                            b + 0.5 + (CARD.0 - 2.0 * b - 1.0) * i as f32 / 24.0,
                            b + 0.5 + (CARD.1 - 2.0 * b - 1.0) * j as f32 / 12.0,
                        );
                        // the face is rounded with the outline: its square's corners belong to the bevel
                        if d.u.outline(p).dist > -b - 0.5 + 1e-3 {
                            continue;
                        }
                        let c = d.at(p);
                        assert!(c[3] > 0.02, "the face shows at {p:?}");
                        assert!(c[3] <= FACE_CAP + 1e-5, "{p:?} {tilt:?} {sweep:?}: {c:?}");
                        let on = |u: [f32; 3]| [0, 1, 2].map(|k| c[k] + u[k] * (1.0 - c[3]));
                        worst = worst.min(contrast(on(text), on(ground)));
                    }
                }
            }
        }
        assert!(worst >= TEXT_FLOOR, "{name}: {worst:.2} < {TEXT_FLOOR}");
        assert!(worst < clear, "{name}: the glass shows ({worst})");
    }
}

#[test]
fn the_sweep_shows_while_it_runs_and_leaves_nothing() {
    let sweep = LightSweep { start: 3.0 };
    let shot = |now: f64| {
        let q = card(Facing::FLAT, sweep.progress(now));
        let d = Drawn::new(&q, 1.0);
        let mut out = Vec::new();
        for y in 0..CARD.1 as usize {
            for x in 0..CARD.0 as usize {
                out.push(d.at((x as f32 + 0.5, y as f32 + 0.5)));
            }
        }
        out
    };
    let rest = shot(0.0);
    let half = shot(3.0 + SWEEP_SECS * 0.5);
    let lit = half
        .iter()
        .zip(&rest)
        .filter(|(a, b)| far(**a, **b) > 0.02)
        .count();
    assert!(lit > half.len() / 8, "half way the band shows: {lit} px");
    assert!(sweep.needs_frame(3.0 + SWEEP_SECS * 0.5));
    for after in [0.0, 0.01, 5.0, 900.0] {
        let now = 3.0 + SWEEP_SECS + after;
        assert!(!sweep.needs_frame(now), "asks for no frame at {now}");
        assert_eq!(shot(now), rest, "nothing of the band is left at {now}");
    }
}

#[test]
fn the_same_slab_is_the_same_picture_twice() {
    let q = card(
        Facing {
            yaw: 0.4,
            pitch: 0.2,
        },
        Some(0.6),
    );
    let (a, b) = (Drawn::new(&q, 2.0), Drawn::new(&q, 2.0));
    assert_eq!((a.u, &a.g), (b.u, &b.g));
    let mut lit = 0;
    for i in 0..400 {
        let p = (i as f32 * 0.42, (i * 7 % 44) as f32 + 0.25);
        assert_eq!(a.at(p), b.at(p));
        lit += usize::from(a.at(p)[3] > 0.0);
    }
    assert!(lit > 300, "{lit}");
    // the uniforms and the glints each fit one inline buffer (4 KB)
    assert!(std::mem::size_of::<GlassUniforms>() <= 4096);
    assert!(MAX_GLINTS * std::mem::size_of::<PackedGlint>() <= 4096);
    assert!(a.g.len() <= MAX_GLINTS && !a.g.is_empty());
}

#[test]
fn the_face_the_edge_and_the_band_are_the_oracles() {
    let mut compared = [0usize; 3];
    for tilt in tilts() {
        for sweep in [None, Some(0.3), Some(0.5), Some(0.7)] {
            let q = bare(tilt, sweep);
            let u = q.uniforms(FINE).expect("a slab");
            let m = marks(CARD.0, CARD.1, tilt, sweep, &q.spec);
            // the same arithmetic at the same place: one level of 8 bits covers the rounding
            assert!(far(u.face(), m.face.rgba) <= LEVEL, "the face at {tilt:?}");
            compared[0] += 1;
            let mid = |f: &Facet| {
                (
                    f.quad.iter().map(|p| p.0).sum::<f32>() * 0.25,
                    f.quad.iter().map(|p| p.1).sum::<f32>() * 0.25,
                )
            };
            for f in &m.edge {
                let p = mid(f);
                let r = q.radius();
                if (p.0 < r || p.0 > CARD.0 - r) && (p.1 < r || p.1 > CARD.1 - r) {
                    continue;
                }
                let got = u.edge(p);
                assert!(far(got, f.rgba) <= LEVEL, "{p:?}: {got:?}, {:?}", f.rgba);
                compared[1] += 1;
            }
            // a strip holds the band's strength at its middle
            for f in &m.band {
                let got = u.band(mid(f));
                assert!(far(got, f.rgba) <= LEVEL, "{got:?}, {:?}", f.rgba);
                compared[2] += 1;
            }
        }
    }
    assert!(compared.iter().all(|n| *n > 40), "{compared:?}");
}

#[test]
fn a_turn_runs_the_colours_round_a_brighter_rainbow() {
    let hue = |c: [f32; 4]| {
        (c[1] - c[2])
            .atan2(c[0] - 0.5 * (c[1] + c[2]))
            .to_degrees()
            .rem_euclid(360.0)
    };
    // the bevel a little in from the edge line, along the top and the foot
    let ring = |q: &GlassQuad| -> Vec<[f32; 4]> {
        let d = Drawn::new(q, FINE);
        (0..60)
            .map(|i| {
                let x = 12.0 + i as f32 * 2.4;
                d.at((x, if i % 2 == 0 { 1.4 } else { CARD.1 - 1.4 }))
            })
            .collect()
    };
    let flat = ring(&bare(Facing::FLAT, None));
    let turned = ring(&bare(TURNED, None));
    let moved = flat
        .iter()
        .zip(&turned)
        .filter(|(a, b)| far(**a, **b) > 0.03)
        .count();
    assert!(moved * 2 > flat.len(), "a turn relights the bevel: {moved}");
    let hues: std::collections::BTreeSet<u32> =
        flat.iter().map(|c| (hue(*c) / 30.0) as u32).collect();
    assert!(hues.len() >= 4, "a spectrum round it: {hues:?}");
    // more color (the brightest channel less the darkest) than the rings at the same depth, on average
    let chroma = |c: [f32; 4]| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
    let mean = |v: Vec<f32>| v.iter().sum::<f32>() / v.len() as f32;
    let m = marks(CARD.0, CARD.1, Facing::FLAT, None, &GlassSpec::CARD);
    let ours = mean(flat.iter().step_by(2).map(|c| chroma(*c)).collect());
    let theirs = mean(
        (0..60)
            .step_by(2)
            .map(|i| chroma(ring_at(&m.bevel, 12.0 + i as f32 * 2.4, 1.4)))
            .collect(),
    );
    assert!(ours > 1.5 * theirs, "chroma {ours}, the rings' {theirs}");
}

#[test]
fn a_projected_slabs_pixels_find_their_own_points() {
    // a pinhole's view of a turned card
    let (w, h) = (220.0f32, 130.0f32);
    let seen = |u: f32, v: f32| {
        let (x, y) = (u - w * 0.5, v - h * 0.5);
        let (s, c) = 0.6f32.sin_cos();
        let (sp, cp) = 0.25f32.sin_cos();
        let (x1, z1) = (x * c, -x * s);
        let (y1, z2) = (y * cp - z1 * sp, y * sp + z1 * cp);
        let k = 700.0 / (700.0 - z2);
        (400.0 + x1 * k * 1.7, 300.0 + y1 * k * 1.7)
    };
    let q = GlassQuad {
        corners: [seen(0.0, 0.0), seen(w, 0.0), seen(w, h), seen(0.0, h)],
        ..GlassQuad::flat((w, h), (0.0, 0.0), 1.0, 14.0)
    };
    let (x0, y0, x1, y1) = q.bounds(2.0);
    for (x, y) in q.corners {
        assert!(x >= x0 && x <= x1 && y >= y0 && y <= y1);
    }
    let u = q.uniforms(2.0).expect("a slab");
    for i in 0..=10 {
        for j in 0..=10 {
            let (a, b) = (w * i as f32 / 10.0, h * j as f32 / 10.0);
            let (px, py) = seen(a, b);
            let p = u
                .point(((px - x0) * 2.0, (py - y0) * 2.0))
                .expect("in front");
            assert!(
                (p.0 - a).abs() < 0.02 && (p.1 - b).abs() < 0.02,
                "({a}, {b}) came back as {p:?}"
            );
        }
    }
    // four corners on one line span nothing
    let line = GlassQuad {
        corners: [(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (30.0, 0.0)],
        ..q
    };
    assert!(line.uniforms(2.0).is_none());
}

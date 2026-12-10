//! Voice-ring's three remaining types as upstream draws them, on the CPU, for the tests and the side-by-side stills:
//! swell.ts, pixel.ts and signal.ts ported line for line in f64 (Libraries.dev, packages/voice-ring; MIT, Copyright (c)
//! 2026 Jakub Antalik; the notice is `LICENSE-voice-ring`), each into upstream's own marks (dots, square pixels,
//! polylines) in CSS px from the frame's top-left. The noise is upstream's sin hash or the crate's integer one (what
//! the GPU draws with); the frames are otherwise upstream's.
#![cfg_attr(
    not(feature = "wgpu"),
    allow(
        dead_code,
        reason = "the frames are read by the wgpu tests (voice_ring_gpu_tests); without wgpu only proj is"
    )
)]

use crate::thinking::geom::{fib_dir, hash_d, TAU};
use crate::thinking::{Dot, Linework};
use vulpine_gpui_motion::easing::smoothstep_f64;

/// Which hash the value noise runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Noise {
    /// upstream's `fract(sin(dot) * 43758.5453)` on doubles
    Sin,
    /// the crate's integer hash, the GPU's (`crate::hash::hash3`)
    Int,
}

/// What the voice is doing (upstream's `VoiceInput`, the parts these three read).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Voice {
    pub level: f64,
    pub bands: [f64; 3],
    pub soft: f64,
    pub soft_bands: [f64; 2],
    pub spectrum: [f64; 8],
    pub drive: f64,
    pub processing: f64,
    pub spin: f64,
}

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

fn hash3(noise: Noise, x: f64, y: f64, z: f64) -> f64 {
    match noise {
        Noise::Sin => {
            let h = (x * 127.1 + y * 311.7 + z * 74.7).sin() * 43758.5453;
            h - h.floor()
        }
        Noise::Int => f64::from(crate::hash::hash3([x as f32, y as f32, z as f32])),
    }
}

/// core.ts's vnoise3.
pub(crate) fn vnoise3(noise: Noise, x: f64, y: f64, z: f64) -> f64 {
    let (xi, yi, zi) = (x.floor(), y.floor(), z.floor());
    let s = |f: f64| f * f * (3.0 - 2.0 * f);
    let (fx, fy, fz) = (s(x - xi), s(y - yi), s(z - zi));
    let h = |a: f64, b: f64, c: f64| hash3(noise, xi + a, yi + b, zi + c);
    let l = |a: f64, b: f64, f: f64| a + (b - a) * f;
    let x00 = l(h(0.0, 0.0, 0.0), h(1.0, 0.0, 0.0), fx);
    let x10 = l(h(0.0, 1.0, 0.0), h(1.0, 1.0, 0.0), fx);
    let x01 = l(h(0.0, 0.0, 1.0), h(1.0, 0.0, 1.0), fx);
    let x11 = l(h(0.0, 1.0, 1.0), h(1.0, 1.0, 1.0), fx);
    l(l(x00, x10, fy), l(x01, x11, fy), fz)
}

/// core.ts's makeProj about (cx, cy): screen x, screen y (down) and depth.
pub(crate) fn proj(yaw: f64, tilt: f64, cx: f64, cy: f64) -> impl Fn(f64, f64, f64) -> [f64; 3] {
    let (st, ct, sy, cyw) = (tilt.sin(), tilt.cos(), yaw.sin(), yaw.cos());
    move |x, y, z| {
        let x1 = x * cyw + z * sy;
        let z1 = -x * sy + z * cyw;
        let y1 = y * ct - z1 * st;
        let z2 = y * st + z1 * ct;
        [cx + x1, cy - y1, z2]
    }
}

/// presets.ts's count scaling for a count designed at 200 px.
pub(crate) fn count(design: f64, size: f64, ex: f64) -> usize {
    (design * (size / 200.0).clamp(0.2, 1.4).powf(ex))
        .round()
        .max(1.0) as usize
}

fn finish(mut dots: Vec<Dot>, r_min: f64) -> Linework {
    dots.retain(|d| d.a >= 0.02);
    for d in &mut dots {
        d.r = d.r.max(r_min as f32);
    }
    dots.sort_by(|a, b| a.z.total_cmp(&b.z));
    let mut frame = Linework::new();
    frame.dots = dots;
    frame
}

fn dot(x: f64, y: f64, z: f64, r: f64, white: f64, a: f64) -> Dot {
    Dot {
        x: x as f32,
        y: y as f32,
        z: z as f32,
        r: r as f32,
        white: white as f32,
        a: a as f32,
        heat: 0.0,
    }
}

/// swell.ts's `frameSwell` at `size` px, ambient clock `t`, upstream's options but its radius (`radius`).
pub(crate) fn swell(size: f64, t: f64, v: &Voice, noise: Noise, radius: f64) -> Linework {
    let half = size / 2.0;
    let l = v.level;
    let [lo, mid, hi] = v.bands;
    let tt = v.drive;
    let p = v.processing;
    let r_big = half * radius * (1.0 + 0.1 * l) * (1.0 - 0.08 * p);
    let scan_y = 0.95 * (t * 1.3).sin();
    let pt = proj(t * 0.14, 0.32, half, half);
    let rs = (size / 200.0).powf(0.6);
    let n = count(900.0, size, 1.0).max(40);
    let freq = 2.3;
    let a_lobe = 0.018 + (0.12 * lo + 0.04 * l);
    let a_fine = 0.045 * mid + 0.03 * hi;
    let dirs: Vec<[f64; 3]> = (0..n).map(|i| fib_dir(i, n)).collect();
    let disps: Vec<f64> = dirs
        .iter()
        .map(|d| {
            let lobes = 0.55 * (2.1 * d[0] + 1.3 * d[1] + 0.9 * tt).sin()
                + 0.45 * (1.7 * d[2] - 1.9 * d[1] - 0.7 * tt + 1.3).sin();
            let fine = (5.3 * d[0] - 4.1 * d[2] + 2.3 * tt).sin()
                * (4.7 * d[1] + 3.1 * d[0] - 1.7 * tt).sin();
            a_lobe * lobes + a_fine * fine
        })
        .collect();
    let mean = disps.iter().sum::<f64>() / n as f64;
    let mut dots = Vec::with_capacity(n);
    for (d, disp) in dirs.iter().zip(&disps) {
        let disp = disp - mean;
        let rr = r_big * (1.0 + disp);
        let [px, py, z] = pt(d[0] * rr, d[1] * rr, d[2] * rr);
        let depth = clamp01((z / r_big + 1.0) / 2.0);
        let c =
            0.65 * vnoise3(
                noise,
                d[0] * freq + tt * 0.21,
                d[1] * freq - tt * 0.15,
                d[2] * freq + tt * 0.1,
            ) + 0.35
                * vnoise3(
                    noise,
                    d[0] * freq * 2.1 - tt * 0.29,
                    d[1] * freq * 2.1 + 7.3,
                    d[2] * freq * 2.1 + tt * 0.24,
                );
        let cloud = smoothstep_f64(0.34, 0.68, c);
        let scan = (-(d[1] - scan_y).powi(2) / 0.012).exp() * p;
        let bulge = disp.max(0.0) / 0.16;
        dots.push(dot(
            px,
            py,
            z,
            (0.27 + 0.84 * depth) * (0.22 + 0.95 * cloud + 0.6 * scan) * (1.0 + 0.5 * bulge) * rs,
            0.62 - 0.52 * depth - 0.16 * cloud - 0.3 * scan,
            0.3 + 0.7 * depth,
        ));
    }
    finish(dots, 0.25)
}

/// One square pixel of pixel.ts: its centre (px from the top-left), its half side, its ink and its alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Square {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub white: f64,
    pub a: f64,
}

/// pixel.ts's `framePixel` at `size` px, ambient clock `t`, upstream's options but its radius; its spectrum is
/// upstream's sixteen slots read through the face's eight (`spectrum[floor(rho * 8)]`).
pub(crate) fn pixel(size: f64, t: f64, v: &Voice, noise: Noise, radius: f64) -> Vec<Square> {
    const LX: f64 = -0.45;
    const LY: f64 = 0.55;
    const LZ: f64 = 0.7;
    let ln = (LX * LX + LY * LY + LZ * LZ).sqrt();
    let half = size / 2.0;
    let l = v.level;
    let [lo, mid, hi] = v.bands;
    let tt = v.drive;
    let p = v.processing;
    let base = half * radius;
    let r_big = base * (1.0 + 0.3 * l) * (1.0 - 0.06 * p);
    let r_mul = 0.55;
    let n = count(17.0, size, 0.5).max(4) as f64;
    let cell = 2.0 * base / n;
    let most = cell / 2.0 - (cell * 0.24 / 2.0).max(0.5);
    let reach = (r_big * 1.25 / cell).ceil() as i64;
    let yaw = 0.12 * t + 0.1 * tt + 0.5 * v.spin;
    let (sy, cyw) = (yaw.sin(), yaw.cos());
    let (st, ct) = (0.35f64.sin(), 0.35f64.cos());
    let (shade, tex, fade, strength) = (0.7, 0.35, 1.3, 1.38);
    let deform = 1.7;
    let a_lobe = 0.012 + (0.09 * lo + 0.03 * l) * deform;
    let a_fine = (0.035 * mid + 0.025 * hi) * deform;
    let rim = |a: f64| {
        a_lobe * (0.55 * (2.0 * a + 0.9 * tt).sin() + 0.45 * (3.0 * a - 0.7 * tt + 1.3).sin())
            + a_fine * (7.0 * a + 2.3 * tt).sin() * (5.0 * a - 1.7 * tt).sin()
    };
    let scan_y = 0.95 * (t * 1.3).sin();
    let mut out = Vec::new();
    for j in -reach..=reach {
        for i in -reach..=reach {
            let x = half + i as f64 * cell;
            let y = half + j as f64 * cell;
            let nx = (x - half) / r_big;
            let ny = -(y - half) / r_big;
            let bulge = rim(ny.atan2(nx));
            let rho = nx.hypot(ny) / (1.0 + bulge);
            if rho >= 1.0 {
                continue;
            }
            let k = 1.0 / (1.0 + bulge);
            let (vx, vy) = (nx * k, ny * k);
            let vz = (1.0 - vx * vx - vy * vy).max(0.0).sqrt();
            let lambert = clamp01((vx * LX + vy * LY + vz * LZ) / ln);
            let lit = 1.0 - shade + shade * lambert;
            let gy = vy * ct + vz * st;
            let z1 = -vy * st + vz * ct;
            let gx = vx * cyw - z1 * sy;
            let gz = vx * sy + z1 * cyw;
            let c = 0.65 * vnoise3(noise, gx * 2.2 + tt * 0.15, gy * 2.2, gz * 2.2 - tt * 0.1)
                + 0.35 * vnoise3(noise, gx * 4.6 - tt * 0.2, gy * 4.6 + 7.3, gz * 4.6);
            let surface = 1.0 - tex + tex * smoothstep_f64(0.32, 0.68, c);
            let ring = v.spectrum[((rho * 8.0).floor() as usize).min(7)];
            let voice = 0.35 * l + 0.85 * ring;
            let scan = (-(vy - scan_y).powi(2) / 0.01).exp() * p;
            let edge = 1.0 - 0.4 * fade * (1.0 - vz);
            let fill = (0.35 + 0.75 * lit * surface + 0.3 * voice + 0.2 * scan) * edge * r_mul;
            let ink = 0.22 + 0.62 * lit * surface + 0.22 * voice + 0.3 * scan;
            let a = clamp01((1.0 - 0.75 * fade * (1.0 - vz.sqrt())) * strength);
            if a < 0.02 {
                continue;
            }
            out.push(Square {
                x,
                y,
                r: (most * fill.min(1.0)).max(0.4),
                white: clamp01(1.0 - ink * strength),
                a,
            });
        }
    }
    out
}

/// One closed polyline of signal.ts: its points (px from the top-left), each point's alpha, and its width.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stroke {
    pub pts: Vec<[f64; 2]>,
    pub al: Vec<f64>,
    pub w: f64,
}

/// signal.ts's `frameSignal` at `size` px, ambient clock `t`, upstream's options but its radius: its strokes, the
/// rim rings first.
pub(crate) fn signal(size: f64, t: f64, v: &Voice, radius: f64) -> Vec<Stroke> {
    let half = size / 2.0;
    let l = v.level;
    let [lo, mid] = v.soft_bands;
    let hi = v.bands[2];
    let tt = v.drive;
    let r_big = half * radius * (1.0 + 0.06 * v.soft) * (1.0 - 0.08 * v.processing);
    let pt = proj(0.42 + 0.08 * (t * 0.23).sin(), 0.32, half, half);
    let lw = (0.6 * (size / 200.0).powf(0.5)).max(0.4);
    let depth_a = |z: f64| 0.06 + 0.94 * clamp01((z / r_big + 1.0) / 2.0).powi(2);
    let a_lobe = 0.02 + (0.14 * lo + 0.06 * l);
    let a_fine = 0.01 + (0.07 * mid + 0.03 * hi);
    let field = vulpine_gpui_motion::skin::field(a_lobe as f32, a_fine as f32, tt as f32, 1.0);
    let f = |x: f64, y: f64, z: f64| f64::from(field([x as f32, y as f32, z as f32]));
    let segs = count(96.0, size, 0.5).max(24);
    let mut strokes = Vec::new();
    let mut stroke = |pts: &[[f64; 2]], al: &[f64]| {
        strokes.push(Stroke {
            pts: pts.to_vec(),
            al: al.to_vec(),
            w: lw,
        });
    };
    for k in 0..2 {
        let kf = f64::from(k);
        let lean = 0.1 + 0.05 * (t * 0.31 + kf * 2.1).sin();
        let dir = t * 0.17 * if k % 2 == 1 { 1.0 } else { -1.0 } + kf * 2.4;
        let (nx, ny, nz) = (lean.sin() * dir.cos(), lean.sin() * dir.sin(), lean.cos());
        let ul = nx.hypot(nz);
        let (ux, uz) = (nz / ul, -nx / ul);
        let (vx, vy, vz) = (ny * uz, nz * ux - nx * uz, -ny * ux);
        let (mut pts, mut al) = (Vec::new(), Vec::new());
        for i in 0..segs {
            let th = i as f64 / segs as f64 * TAU;
            let x = ux * th.cos() + vx * th.sin();
            let y = vy * th.sin();
            let z = uz * th.cos() + vz * th.sin();
            let r = r_big * (1.0 + 0.006 * kf + f(x, y, z));
            pts.push([half + x * r, half - y * r]);
            al.push(0.55 + 0.35 * clamp01((z / lean.sin() + 1.0) / 2.0));
        }
        stroke(&pts, &al);
    }
    let circles = count(8.0, size, 0.5).max(2);
    for k in 0..circles {
        let kf = k as f64;
        let [nx, ny0, nz0] = fib_dir(k, circles);
        let a = tt * 0.16 * (0.5 + hash_d(kf, 2.1)) * if k % 2 == 1 { 1.0 } else { -1.0 }
            + hash_d(kf, 6.6) * TAU;
        let ny = ny0 * a.cos() - nz0 * a.sin();
        let nz = ny0 * a.sin() + nz0 * a.cos();
        let ul = nz.hypot(nx).max(1e-6);
        let (ux, uz) = (nz / ul, -nx / ul);
        let (vx, vy, vz) = (ny * uz, nz * ux - nx * uz, -ny * ux);
        let (mut pts, mut al) = (Vec::new(), Vec::new());
        for i in 0..segs {
            let th = i as f64 / segs as f64 * TAU;
            let x = ux * th.cos() + vx * th.sin();
            let y = vy * th.sin();
            let z = uz * th.cos() + vz * th.sin();
            let r = r_big * (1.0 + f(x, y, z));
            let [px, py, zr] = pt(x * r, y * r, z * r);
            pts.push([px, py]);
            al.push(depth_a(zr));
        }
        stroke(&pts, &al);
    }
    strokes
}

/// pixel.ts's squares drawn as the canvas fills them, into a `side`-pixel picture at `scale` device pixels a CSS px
/// with the frame's top-left at `origin` device px: each square's cover of each pixel (a box filter on each axis),
/// ink on the dark substrate, composited over. Premultiplied RGBA, 0..1.
pub(crate) fn draw_squares(
    squares: &[Square],
    side: usize,
    scale: f64,
    origin: f64,
) -> Vec<[f64; 4]> {
    let mut px = vec![[0.0f64; 4]; side * side];
    for s in squares {
        let (x0, x1) = ((s.x - s.r) * scale + origin, (s.x + s.r) * scale + origin);
        let (y0, y1) = ((s.y - s.r) * scale + origin, (s.y + s.r) * scale + origin);
        let grey = 1.0 - clamp01(s.white);
        for y in (y0.floor().max(0.0) as usize)..(y1.ceil().min(side as f64) as usize) {
            for x in (x0.floor().max(0.0) as usize)..(x1.ceil().min(side as f64) as usize) {
                let ox = (x1.min(x as f64 + 1.0) - x0.max(x as f64)).max(0.0);
                let oy = (y1.min(y as f64 + 1.0) - y0.max(y as f64)).max(0.0);
                let a = ox * oy * s.a;
                let p = &mut px[y * side + x];
                *p = [
                    grey * a + p[0] * (1.0 - a),
                    grey * a + p[1] * (1.0 - a),
                    grey * a + p[2] * (1.0 - a),
                    a + p[3] * (1.0 - a),
                ];
            }
        }
    }
    px
}

/// signal.ts's strokes drawn as the canvas strokes a path: each stroke the union of its segments (a pixel's nearest
/// segment gives its distance and its alpha, the segment's two points' mean, as the painter batches them), its cover of
/// each device pixel a box filter across the line, white ink composited over in stroke order. Premultiplied RGBA, 0..1,
/// a `side`-pixel picture at `scale` device pixels a CSS px with the frame's top-left at `origin`.
pub(crate) fn draw_strokes(
    strokes: &[Stroke],
    side: usize,
    scale: f64,
    origin: f64,
) -> Vec<[f64; 4]> {
    let mut px = vec![[0.0f64; 4]; side * side];
    let mut near = vec![(f64::INFINITY, 0.0f64); side * side];
    for s in strokes {
        near.iter_mut().for_each(|n| *n = (f64::INFINITY, 0.0));
        let half = 0.5 * s.w * scale;
        let n = s.pts.len();
        for i in 0..n {
            let j = (i + 1) % n;
            let a = [s.pts[i][0] * scale + origin, s.pts[i][1] * scale + origin];
            let b = [s.pts[j][0] * scale + origin, s.pts[j][1] * scale + origin];
            let alpha = 0.5 * (s.al[i] + s.al[j]);
            let pad = half + 1.0;
            let (x0, x1) = (a[0].min(b[0]) - pad, a[0].max(b[0]) + pad);
            let (y0, y1) = (a[1].min(b[1]) - pad, a[1].max(b[1]) + pad);
            for y in (y0.floor().max(0.0) as usize)..(y1.ceil().min(side as f64) as usize) {
                for x in (x0.floor().max(0.0) as usize)..(x1.ceil().min(side as f64) as usize) {
                    let p = [x as f64 + 0.5, y as f64 + 0.5];
                    let ab = [b[0] - a[0], b[1] - a[1]];
                    let ap = [p[0] - a[0], p[1] - a[1]];
                    let t = ((ap[0] * ab[0] + ap[1] * ab[1])
                        / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-12))
                    .clamp(0.0, 1.0);
                    let d = (ap[0] - t * ab[0]).hypot(ap[1] - t * ab[1]);
                    let k = y * side + x;
                    if d < near[k].0 {
                        near[k] = (d, alpha);
                    }
                }
            }
        }
        for (p, (d, alpha)) in px.iter_mut().zip(&near) {
            if !d.is_finite() {
                continue;
            }
            let cover = ((d + 0.5).min(half) - (d - 0.5).max(-half)).clamp(0.0, 1.0);
            let a = clamp01(*alpha) * cover;
            *p = [
                a + p[0] * (1.0 - a),
                a + p[1] * (1.0 - a),
                a + p[2] * (1.0 - a),
                a + p[3] * (1.0 - a),
            ];
        }
    }
    px
}

// Meridian: voice-ring's signal, drawn per pixel. Ported from Libraries.dev's packages/voice-ring
// (src/engine/signal.ts, core.ts's skinField, fibDir, hashD and makeProj, paint.ts's stroke pass; MIT, Copyright (c)
// 2026 Jakub Antalik; the notice is libs/gpui/gpui-orb-styles/LICENSE-voice-ring). See src/styles/meridian.rs. Upstream
// calls it "signal"; this crate's Signal is another look (a banded lit sphere), so this one is Meridian.
//
// - Upstream strokes eight great circles of a sphere (fewer on a small orb), each tumbling about x at its own rate, and
//   two rim rings facing the viewer, seen turned and raised so the far side of every line falls away; one skin field
//   (src/skin.wgsl, Aura's) bends every line together. Here each pixel finds its nearest point on each line.
// - A great circle seen orthographically is an ellipse about the centre whose major axis is the diameter lying in the
//   screen's plane, so its two halves are its near and far arcs. For each arc the pixel's nearest point on the bare
//   ellipse comes first (Gauss-Newton from the point straight across); an arc farther than the skin can push it is
//   skipped. Otherwise the bent curve (the push is radial, so the bent point is the ellipse's scaled) is sampled at
//   twenty-five points along the arc, its ends among them, for the nearest basin and refined by two Gauss-Newton steps; the arc's ink is
//   upstream's depth ramp at that point. A circle's two arcs join as one stroke does (the brighter wins), and the
//   strokes composite in upstream's order.
// - The rim rings are near circles about the centre, so each is star-shaped: their radius along the pixel's ray, pushed
//   by the skin, and the slope beside it give the distance, as Aura's rings do.
// - Opal: each line wears the spectrum round the ring at the pixel, and a soft bloom (Opal's) hugs the nearest line.
// - Clocks enter only inside sin and cos; Reduce Motion stops every clock (the driver).

const ME_RADIUS: f32 = 0.6;
const ME_CIRCLES: f32 = 8.0;
const ME_SPEED: f32 = 1.6;
const ME_TILT: f32 = 0.32;
// The points along each half of a circle the arc search samples for the bent curve's nearest basin.
const ME_SAMPLES: i32 = 24;
// Upstream's hashD(k, 2.1) and hashD(k, 6.6) for each circle (its tumble's rate and its start), baked: a sin hash on
// doubles, so baked rather than run on the GPU. Twelve covers the most circles any size draws (8 x sqrt(1.4), rounded).
var<private> ME_H: array<vec2f, 12> = array<vec2f, 12>(
    vec2f(0.4738753, 0.1303885),
    vec2f(0.3854858, 0.8423881),
    vec2f(0.0287434, 0.1573013),
    vec2f(0.6162588, 0.6634420),
    vec2f(0.6331003, 0.2272361),
    vec2f(0.8962446, 0.9585955),
    vec2f(0.2030779, 0.9846194),
    vec2f(0.8752387, 0.7967238),
    vec2f(0.7181253, 0.7887484),
    vec2f(0.0820882, 0.6840130),
    vec2f(0.0928842, 0.5499823),
    vec2f(0.1218225, 0.7292759)
);

var<private> me_q: vec2f;
var<private> me_r: f32;
var<private> me_dev: f32;
var<private> me_lw: f32;
var<private> me_yaw: f32;
var<private> me_skin: AuSkin;
var<private> me_dmin: f32;
// How far (in R) a line can sit from its bare ellipse: the skin's strongest push, the line and three pixels.
var<private> me_reach: f32;

// A stroke of width `w` at distance `d` (upstream px), its cover of a device pixel (a box filter across it).
fn me_cover(d: f32, w: f32) -> f32 {
    me_dmin = min(me_dmin, d);
    let dd = d * me_dev;
    let half = 0.5 * w * me_dev;
    return clamp(min(dd + 0.5, half) - max(dd - 0.5, -half), 0.0, 1.0);
}

// A rim ring's radius (in R) along screen direction `d` (y up): the tilted unit circle's ellipse, pushed by the skin.
fn me_rim_radius(n: vec3f, d: vec2f, k: f32) -> vec2f {
    let toward = n.xy / max(length(n.xy), 1e-5);
    let along = dot(d, toward) / n.z;
    let across = d.x * toward.y - d.y * toward.x;
    let e = inverseSqrt(along * along + across * across);
    let flat = e * d;
    let at = vec3f(flat, -dot(n.xy, flat) / n.z);
    return vec2f(e * (1.0 + 0.006 * k + au_field(me_skin, at)), at.z);
}

// One rim ring `k` at the ambient clock `t`: its ink at this pixel.
fn me_rim(k: f32, t: f32) -> f32 {
    let lean = 0.1 + 0.05 * sin(t * 0.31 + k * 2.1);
    let sgn = select(-1.0, 1.0, k > 0.5);
    let dir = t * 0.17 * sgn + k * 2.4;
    let n = vec3f(sin(lean) * cos(dir), sin(lean) * sin(dir), cos(lean));
    let p = vec2f(me_q.x, -me_q.y);
    let rho = length(p);
    let d = select(vec2f(1.0, 0.0), p / max(rho, 1e-5), rho > 1e-3);
    let eps = 0.004;
    let d2 = vec2f(d.x * cos(eps) - d.y * sin(eps), d.x * sin(eps) + d.y * cos(eps));
    let r0 = me_rim_radius(n, d, k);
    let r1 = me_rim_radius(n, d2, k);
    let slope = (r1.x - r0.x) * me_r / eps;
    let rr = r0.x * me_r;
    let normal = rr / sqrt(rr * rr + slope * slope);
    let al = 0.55 + 0.35 * clamp((r0.y / sin(lean) + 1.0) / 2.0, 0.0, 1.0);
    return al * me_cover(abs(rho - rr) * normal, me_lw);
}

// A great circle's bent point at its ellipse parameter `phi` (in R, y down) and its depth: the circle's point at
// theta = phi + psi pushed by the skin.
fn me_bent(phi: f32, psi: f32, u3: vec3f, v3: vec3f, ea: vec2f, eb: vec2f, z: vec2f) -> vec3f {
    let th = phi + psi;
    let f = 1.0 + au_field(me_skin, u3 * cos(th) + v3 * sin(th));
    let e = ea * cos(phi) + eb * sin(phi);
    return vec3f(e * f, f * (z.x * cos(th) + z.y * sin(th)));
}

// One great circle `k` of `count` at the voice clock `td`: its ink at this pixel.
fn me_circle(k: u32, count: f32, td: f32) -> f32 {
    let nf = vr_fib(f32(k), count);
    let h = ME_H[k];
    let sgn = select(-1.0, 1.0, (k & 1u) == 1u);
    let a = td * 0.16 * (0.5 + h.x) * sgn + h.y * VR_TAU;
    let n = vec3f(nf.x, nf.y * cos(a) - nf.z * sin(a), nf.y * sin(a) + nf.z * cos(a));
    // u perpendicular to n with no y component; v = n x u
    let ul = max(1e-6, length(vec2f(n.z, n.x)));
    let u3 = vec3f(n.z / ul, 0.0, -n.x / ul);
    let v3 = vec3f(n.y * u3.z, n.z * u3.x - n.x * u3.z, -n.y * u3.x);
    let pu = vr_proj(u3, me_yaw, ME_TILT);
    let pv = vr_proj(v3, me_yaw, ME_TILT);
    let sa = vec2f(pu.x, -pu.y);
    let sb = vec2f(pv.x, -pv.y);
    // the ellipse's principal parameter: its major axis (the diameter in the screen's plane) at phi 0
    let psi = 0.5 * vr_atan2(2.0 * dot(sa, sb), dot(sa, sa) - dot(sb, sb));
    let ea = sa * cos(psi) + sb * sin(psi);
    let eb = -sa * sin(psi) + sb * cos(psi);
    let alpha = max(length(ea), 1e-5);
    let beta = length(eb);
    let ah = ea / alpha;
    let bh = select(vec2f(-ah.y, ah.x), eb / max(beta, 1e-6), beta > 1e-4);
    let pe = vec2f(dot(me_q, ah), dot(me_q, bh)) / me_r;
    // in the ellipse's own frame: axis a along x, b along y
    let fa = vec2f(alpha, 0.0);
    let fb = vec2f(0.0, beta * sign(dot(eb, bh) + 1e-9));
    let z = vec2f(pu.z, pv.z);
    var best = 0.0;
    for (var s = 0; s < 2; s++) {
        let side = select(-1.0, 1.0, s == 0);
        let lo = select(-VR_PI, 0.0, side > 0.0);
        let hi = lo + VR_PI;
        // the half's nearest point on the bare ellipse: a half farther than the skin can push the line is skipped
        var phi = side * acos(clamp(pe.x / alpha, -1.0, 1.0));
        for (var it = 0; it < 3; it++) {
            let e = fa * cos(phi) + fb * sin(phi);
            let j = -fa * sin(phi) + fb * cos(phi);
            phi = clamp(phi - dot(e - pe, j) / max(dot(j, j), 1e-6), lo, hi);
        }
        if length(fa * cos(phi) + fb * sin(phi) - pe) > me_reach {
            continue;
        }
        // the bent curve's nearest basin: the bare nearest point and ME_SAMPLES + 1 points along the half, its two
        // ends among them (a thin ellipse's tip, where a bulge folds the curve back over itself), then two
        // Gauss-Newton steps on the bent curve, kept only if nearer
        var near = length(me_bent(phi, psi, u3, v3, fa, fb, z).xy - pe);
        for (var i = 0; i <= ME_SAMPLES; i++) {
            let at = lo + f32(i) * (VR_PI / f32(ME_SAMPLES));
            let d = length(me_bent(at, psi, u3, v3, fa, fb, z).xy - pe);
            if d < near {
                near = d;
                phi = at;
            }
        }
        let start = phi;
        for (var it = 0; it < 2; it++) {
            let g = me_bent(phi, psi, u3, v3, fa, fb, z);
            let g1 = me_bent(phi + 0.01, psi, u3, v3, fa, fb, z);
            let j = (g1.xy - g.xy) / 0.01;
            phi = clamp(phi - dot(g.xy - pe, j) / max(dot(j, j), 1e-6), lo, hi);
        }
        var g = me_bent(phi, psi, u3, v3, fa, fb, z);
        if length(g.xy - pe) > near {
            g = me_bent(start, psi, u3, v3, fa, fb, z);
        }
        let depth = clamp((g.z + 1.0) / 2.0, 0.0, 1.0);
        let ink = 0.06 + 0.94 * depth * depth;
        best = max(best, ink * me_cover(length(g.xy - pe) * me_r, me_lw));
    }
    return best;
}

fn orb(fc: vec2f) -> vec4f {
    let css = vr_css();
    me_dev = vr_dev(ME_RADIUS);
    me_q = vr_q(fc, me_dev);
    me_dmin = 1e9;
    let level = vr_level();
    let work = P_think();
    let soft = P_voice_soft();
    let t = 2.0 * ME_SPEED * u.time;
    let td = t + P_drive();
    // processing draws the sphere in a touch while its circles race; the shape follows the soft envelopes
    me_r = 0.5 * css * ME_RADIUS * (1.0 + P_zoom() * soft) * (1.0 - 0.08 * work);
    me_yaw = 0.42 + 0.08 * sin(t * 0.23);
    me_lw = max(0.4, 0.6 * vr_rs(css, 0.5)) * P_line();
    let deform = P_deform();
    let a_lobe = 0.02 + (0.14 * P_voice_soft_lo() + 0.06 * level) * deform;
    let a_fine = 0.01 + (0.07 * P_voice_soft_mid() + 0.03 * P_voice_hi()) * deform;
    me_skin = au_skin(a_lobe, a_fine, td, 1.0);
    me_reach = 1.2 * (a_lobe + a_fine) + (me_lw + 3.0 / me_dev) / me_r;

    var out = vr_glass(fc);
    if length(me_q) < me_r * 1.45 + 4.0 * me_lw + 8.0 / me_dev {
        let ink = vr_color(1.0, me_q);
        for (var k = 0; k < 2; k++) {
            let v = me_rim(f32(k), t);
            out = vec4f(ink * v, v) + out * (1.0 - v);
        }
        let count = min(12.0, max(2.0, vr_count(ME_CIRCLES, css, 0.5)));
        for (var k = 0u; k < u32(count); k++) {
            let v = me_circle(k, count, td);
            out = vec4f(ink * v, v) + out * (1.0 - v);
        }
        // Opal's bloom hugging the nearest line. The distance is capped well past the bloom's reach: where every circle
        // was skipped it is still 1e9, and the bloom's tanh is not asked about an argument that large.
        let near = min(me_dmin, 16.0 * me_lw + 4.0);
        let glow = opal_glow(near, 0.0, 0.5 * me_lw, 0.75 / me_dev, 0.0, P_bloom() * (0.6 + 0.6 * level), 1.0)
            * P_palette();
        out = vec4f(out.rgb + vr_opal_at(me_q) * glow, out.a + glow * (1.0 - out.a));
    }
    return vr_finish(out);
}

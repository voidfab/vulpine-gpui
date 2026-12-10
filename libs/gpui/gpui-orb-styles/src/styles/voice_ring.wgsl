// voice-ring's three remaining types: what Swell, Mosaic and Meridian share, assembled after Opal (src/opal.wgsl) and
// before each look's own text. Ported from Libraries.dev's packages/voice-ring (src/engine/core.ts's fibDir, makeProj,
// vnoise3 and radiusScale, presets.ts's count scaling, paint.ts's ink; MIT, Copyright (c) 2026 Jakub Antalik; the
// notice is libs/gpui/gpui-orb-styles/LICENSE-voice-ring). The looks are src/styles/swell.rs, mosaic.rs and
// meridian.rs; each declares the keys this text reads (the state weights, the palette, the glass).
//
// - Units: upstream draws a frame of `size` CSS px; here a frame is the stage's short side over VR_DPR (the Glyph and
//   the pickers draw at 2x), so a look's marks keep upstream's sizes on a 2x screen. `radius` magnifies upstream's frame
//   about the centre (upstream's own proportion at its own radius), so a look fills the registry's body.
// - The noise is upstream's value noise on the prelude's integer hash (one picture on every GPU), not its sin hash.
// - The ink (`palette` 0) is upstream's: grey on the dark substrate, near marks bright, in the `ink` colour. Opal
//   (`palette` 1) colours each mark from Opal's spectrum (src/opal.wgsl, the ramp `ramp` names, its vulpine stop the
//   `vulpine` colour, pinned to its Display P3 twin on a wide surface) at the mark's own place, graded by `hue` and
//   `chroma` and swaying with `drift`, its brightness the ink's.
// - The glass: the registry's body, a dark disc tinted by the state as Aura's (the dotted looks' family), under the marks.

const VR_TAU: f32 = 6.2831853;
const VR_PI: f32 = 3.1415927;
const VR_PHI: f32 = 1.6180340;
// Device pixels per upstream pixel.
const VR_DPR: f32 = 2.0;
// The warm grey of the mic off (the face's WARM_GREY).
const VR_GREY: vec3f = vec3f(0.4627, 0.4353, 0.3922);
const VR_GLASS_IDLE: vec3f = vec3f(0.0471, 0.0627, 0.0941);
const VR_GLASS_LISTEN: vec3f = vec3f(0.0235, 0.1255, 0.1647);
const VR_GLASS_THINK: vec3f = vec3f(0.0863, 0.0549, 0.1647);
const VR_GLASS_TALK: vec3f = vec3f(0.1647, 0.0863, 0.0471);

// atan2 safe at a signed zero: Metal's fast atan2 reads atan2(y, -0.0) as -pi/2 for y > 0 (Mosaic's centre column drew
// its rim from the wrong side), so x is lifted off the zero by far less than any real coordinate.
fn vr_atan2(y: f32, x: f32) -> f32 {
    return atan2(y, x + 1e-20);
}

// The upstream frame's size, CSS px.
fn vr_css() -> f32 {
    return min(u.res.x, u.res.y) / VR_DPR;
}

// Device pixels per upstream pixel once the frame is magnified to the look's radius (`upstream` its own radius).
fn vr_dev(upstream: f32) -> f32 {
    return VR_DPR * P_radius() / upstream;
}

// This pixel in upstream pixels from the frame's centre, y down (the canvas's), at `dev` device pixels per pixel.
fn vr_q(fc: vec2f, dev: f32) -> vec2f {
    return vec2f(fc.x - 0.5 * u.res.x, 0.5 * u.res.y - fc.y) / dev;
}

// presets.ts's count scaling: a count designed at 200 px, scaled by the size (clamped 0.2..1.4) to the power `ex`.
fn vr_count(design: f32, css: f32, ex: f32) -> f32 {
    return max(1.0, round(design * pow(clamp(css / 200.0, 0.2, 1.4), ex)));
}

// core.ts's radiusScale: marks tuned at 200 px shrink sub-linearly with the orb.
fn vr_rs(css: f32, pw: f32) -> f32 {
    return pow(css / 200.0, pw);
}

fn vr_smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// core.ts's vnoise3 (a value noise on the integer lattice, in 0..1), on the prelude's hash3.
fn vr_noise3(p: vec3f) -> f32 {
    let i = floor(p);
    var f = p - i;
    f = f * f * (3.0 - 2.0 * f);
    let x00 = mix(hash3(i), hash3(i + vec3f(1.0, 0.0, 0.0)), f.x);
    let x10 = mix(hash3(i + vec3f(0.0, 1.0, 0.0)), hash3(i + vec3f(1.0, 1.0, 0.0)), f.x);
    let x01 = mix(hash3(i + vec3f(0.0, 0.0, 1.0)), hash3(i + vec3f(1.0, 0.0, 1.0)), f.x);
    let x11 = mix(hash3(i + vec3f(0.0, 1.0, 1.0)), hash3(i + vec3f(1.0, 1.0, 1.0)), f.x);
    return mix(mix(x00, x10, f.y), mix(x01, x11, f.y), f.z);
}

// core.ts's fibDir: direction `i` of `n` on the unit sphere (a Fibonacci lattice, y its pole axis).
fn vr_fib(i: f32, n: f32) -> vec3f {
    let y = 1.0 - (2.0 * (i + 0.5)) / n;
    let rad = sqrt(max(1.0 - y * y, 0.0));
    // i times the golden angle, its whole turns taken out first so a large i keeps its precision
    let a = VR_TAU * fract(i * (2.0 - VR_PHI));
    return vec3f(rad * cos(a), y, rad * sin(a));
}

// The lattice cell of fibDir's lattice around direction `p` (the inverse spherical Fibonacci mapping, after Keinert et
// al., "Spherical Fibonacci Mapping", 2015, re-derived for upstream's lattice): (F0, F1, c0, c1), where the point
// F0 (c0 + a) + F1 (c1 + b) for a, b in 0..1 is a corner of the cell holding `p` and the nearest point is a corner.
// fibDir's point i sits at height 1 - (2i + 1) / n and turn -i (phi - 1) about y, so the mapping runs in the frame
// (x, -z, y), where its turn is the paper's.
fn vr_fib_cell(p: vec3f, n: f32) -> vec4f {
    let k3 = vec3f(p.x, -p.z, p.y);
    let phi = min(vr_atan2(k3.y, k3.x), VR_PI);
    let ct = k3.z;
    let k = max(2.0, floor(log(n * VR_PI * sqrt(5.0) * max(1.0 - ct * ct, 1e-9)) / log(VR_PHI * VR_PHI)));
    let fk = pow(VR_PHI, k) / sqrt(5.0);
    let f0 = round(fk);
    let f1 = round(fk * VR_PHI);
    // each basis step's turn, wrapped near 0 (2 pi frac(F (phi - 1)), in -pi..pi), and its fall in height
    let t0 = VR_TAU * (fract(f0 * (VR_PHI - 1.0) + 0.5) - 0.5);
    let t1 = VR_TAU * (fract(f1 * (VR_PHI - 1.0) + 0.5) - 0.5);
    let b = mat2x2f(vec2f(t0, -2.0 * f0 / n), vec2f(t1, -2.0 * f1 / n));
    let det = b[0].x * b[1].y - b[1].x * b[0].y;
    let inv = mat2x2f(vec2f(b[1].y, -b[0].y), vec2f(-b[1].x, b[0].x)) * (1.0 / det);
    let c = floor(inv * vec2f(phi, ct - (1.0 - 1.0 / n)));
    return vec4f(f0, f1, c);
}

// core.ts's makeProj about the centre: spin by `yaw` about y, tilt by `tilt` about x, orthographic: (x, y up, depth).
fn vr_proj(p: vec3f, yaw: f32, tilt: f32) -> vec3f {
    let sy = sin(yaw);
    let cy = cos(yaw);
    let st = sin(tilt);
    let ct = cos(tilt);
    let x1 = p.x * cy + p.z * sy;
    let z1 = -p.x * sy + p.z * cy;
    let y1 = p.y * ct - z1 * st;
    let z2 = p.y * st + z1 * ct;
    return vec3f(x1, y1, z2);
}

// vr_proj's inverse: the point that projects to (x, y up) at depth z.
fn vr_unproj(s: vec3f, yaw: f32, tilt: f32) -> vec3f {
    let sy = sin(yaw);
    let cy = cos(yaw);
    let st = sin(tilt);
    let ct = cos(tilt);
    let y = s.y * ct + s.z * st;
    let z1 = -s.y * st + s.z * ct;
    return vec3f(s.x * cy - z1 * sy, y, s.x * sy + z1 * cy);
}

// The level the state reads, as Aura reads it (the user's while listening, the agent's while speaking, half the
// state's own otherwise), and an onset's kick on top: upstream's fast level.
fn vr_level() -> f32 {
    let rest = 1.0 - clamp(P_listen() + P_talk(), 0.0, 1.0);
    let level = u.input_level * P_listen() + u.output_level * (P_talk() + 0.5 * rest);
    return clamp(level + 0.15 * P_kick(), 0.0, 1.0);
}

// A mark's colour from its grey (1 the brightest ink) at its place `at` (upstream px from the centre, y down, at
// radius `r`): the ink, or Opal's spectrum round the ring (clockwise from the top, as Aura's), by `palette`. Straight.
fn vr_color(grey: f32, at: vec2f) -> vec3f {
    let ink = C_ink() * grey;
    if P_palette() < 0.001 {
        return ink;
    }
    return mix(ink, vr_opal_at(at) * (0.3 + 0.9 * grey), P_palette());
}

// Opal's spectrum at place `at` (y down): round the ring clockwise from the top, its start swaying on the clock.
fn vr_opal_at(at: vec2f) -> vec3f {
    let t = 2.0 * u.time;
    let start = -0.5 * VR_PI - 0.35 + P_drift() * (0.5 * sin(t * 0.07) + 0.4 * sin(t * 0.2));
    return vr_opal((vr_atan2(at.y, at.x) - start) / VR_TAU);
}

// Opal's spectrum at `o` turns round the ring, on the ramp this look names, graded.
fn vr_opal(o: f32) -> vec3f {
    let ramp = opal_ramp(i32(round(P_ramp())), C_vulpine());
    return opal_spectrum(ramp, o, P_hue(), P_chroma(), P_wide());
}

// The glass under the marks (the registry's body, a disc of P_glass() in the stage's half side), premultiplied.
fn vr_glass(fc: vec2f) -> vec4f {
    let m = min(u.res.x, u.res.y);
    let rho = length(orb_uv(fc));
    let edge = 2.0 / m;
    let cover = (1.0 - sstep(P_glass() - edge, P_glass() + edge, rho)) * P_ground();
    let rim = clamp(rho / max(P_glass(), 0.01), 0.0, 1.0);
    let work = P_think();
    let idle = 1.0 - clamp(P_listen() + work + P_talk(), 0.0, 1.0);
    let tone = VR_GLASS_IDLE * idle + VR_GLASS_LISTEN * P_listen() + VR_GLASS_THINK * work + VR_GLASS_TALK * P_talk();
    return vec4f(tone * (1.15 - 0.3 * rim) * cover, cover);
}

// The finished pixel: premultiplied, no channel past its alpha (a wide surface's a tenth past it), greyed toward the
// face's warm grey while the mic is off.
fn vr_finish(px: vec4f) -> vec4f {
    let a = clamp(px.a, 0.0, 1.0);
    var rgb = min(px.rgb, vec3f(a * (1.0 + 0.1 * P_wide())));
    let grey = VR_GREY * (dot(rgb, vec3f(0.2126, 0.7152, 0.0722)) / 0.4401);
    rgb = mix(rgb, min(grey, vec3f(a)), 0.9 * P_mute());
    return vec4f(rgb, a);
}

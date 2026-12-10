// Swell: voice-ring's swell, drawn per pixel. Ported from Libraries.dev's packages/voice-ring (src/engine/swell.ts,
// core.ts's fibDir, makeProj, vnoise3 and finalizeFrame, paint.ts's dot pass; MIT, Copyright (c) 2026 Jakub Antalik;
// the notice is libs/gpui/gpui-orb-styles/LICENSE-voice-ring). See src/styles/swell.rs.
//
// - Upstream sets about 900 dots on a Fibonacci sphere, bulges each by a field of broad lobes and a finer ripple (its
//   sphere mean taken out, so the swell changes shape and never size), turns the sphere and paints each dot far to near,
//   its size set by its depth and by two octaves of drifting cloud. Here each pixel finds the sphere under it, front and
//   back (twice, the second on the bulge the first found), finds the lattice cell around each (the inverse spherical
//   Fibonacci mapping, src/styles/voice_ring.wgsl) and asks the sixteen lattice points about it the same questions
//   upstream asks every dot, keeps the four nearest the viewer that cover it and composites them far to near.
// - The field's mean is the closed form (a plane wave sin(k.r + p) averages sin(p) sinc|k| over the sphere) where
//   upstream sums it over its dots: the two agree to the lattice's quadrature, far under a pixel.
// - Thinking (upstream's processing): the sphere drawn in a touch and a bright band swept pole to pole.
// - Clocks enter only inside sin and cos and the noise's drift; Reduce Motion stops every clock (the driver).
// - The quiet room (on the bar): while it listens and nobody talks the clouds run deeper through the dots (a wider
//   ramp, the dots under a cloud fuller and those between them finer) and drift a little faster on the voice clock (the
//   Listening preset's pace). Weighted by the listening state, the motion and the voice's absence (`sw_quiet`, as
//   Mosaic's ripple), so idle, thinking, speaking, the mic off and Reduce Motion draw the bytes and the deeper clouds
//   give way as the user speaks.

const SW_RADIUS: f32 = 0.6;
const SW_DOTS: f32 = 900.0;
const SW_R_BASE: f32 = 0.27;
const SW_R_DEPTH: f32 = 0.84;
const SW_R_MIN: f32 = 0.25;
const SW_RS_POW: f32 = 0.6;
const SW_FREQ: f32 = 2.3;
const SW_TILT: f32 = 0.32;
const SW_SPEED: f32 = 1.4;
// |k| of the lobes' two plane waves and of the ripple's two waves' difference and sum, for the closed-form mean.
const SW_KL1: f32 = 2.4698178;
const SW_KL2: f32 = 2.5495098;
const SW_KFD: f32 = 6.6136223;
const SW_KFS: f32 = 10.4623133;
const SW_K: u32 = 4u;

// The frame (upstream's `frameSwell` locals).
var<private> sw_r: f32;
var<private> sw_t_drive: f32;
var<private> sw_yaw: f32;
var<private> sw_scan_y: f32;
var<private> sw_work: f32;
var<private> sw_lobe: f32;
var<private> sw_fine: f32;
var<private> sw_mean: f32;
var<private> sw_rs: f32;
var<private> sw_n: f32;
// The quiet room's weight: listening, times the motion (0 under Reduce Motion) and the voice's absence (0 at a full voice).
var<private> sw_quiet: f32;
// The pixel, upstream px from the centre, y down, and one device pixel in those units.
var<private> sw_q: vec2f;
var<private> sw_px: f32;
// The nearest dots that cover it: depth, index, colour (straight) and alpha x coverage.
var<private> sw_z: array<f32, 4>;
var<private> sw_id: array<f32, 4>;
var<private> sw_mark: array<vec4f, 4>;
var<private> sw_count: u32;

fn sw_sinc(a: f32) -> f32 {
    if a < 1e-4 {
        return 1.0;
    }
    return sin(a) / a;
}

// The bulge at direction `d` (upstream's disp, before its mean is taken out).
fn sw_disp(d: vec3f) -> f32 {
    let t = sw_t_drive;
    let lobes = 0.55 * sin(2.1 * d.x + 1.3 * d.y + 0.9 * t) + 0.45 * sin(1.7 * d.z - 1.9 * d.y - 0.7 * t + 1.3);
    let fine = sin(5.3 * d.x - 4.1 * d.z + 2.3 * t) * sin(4.7 * d.y + 3.1 * d.x - 1.7 * t);
    return sw_lobe * lobes + sw_fine * fine;
}

// One dot at lattice index `i`, by upstream's rules (finalizeFrame's skip and floor), kept if it is among the nearest
// that cover this pixel.
fn sw_dot(i: f32) {
    let d = vr_fib(i, sw_n);
    let disp = sw_disp(d) - sw_mean;
    let rr = sw_r * (1.0 + disp);
    let p = vr_proj(d * rr, sw_yaw, SW_TILT);
    let at = vec2f(p.x, -p.y);
    let dist = length(sw_q - at);
    let depth = clamp((p.z / sw_r + 1.0) / 2.0, 0.0, 1.0);
    let dy = d.y - sw_scan_y;
    let scan = exp(-(dy * dy) / 0.012) * sw_work;
    let bulge = max(0.0, disp) / 0.16;
    let size = (SW_R_BASE + SW_R_DEPTH * depth) * (1.0 + 0.5 * bulge) * sw_rs * P_size();
    // the largest this dot can be (a full cloud): most dots stop here, before the noise
    // (the quiet room's deepest cloud adds 0.525: 0.7 under a full cloud less the 0.175 it takes from every dot)
    if dist > max(size * (1.17 + 0.525 * sw_quiet + 0.6 * scan), SW_R_MIN) + 1.5 * sw_px {
        return;
    }
    let tt = sw_t_drive;
    let f = SW_FREQ;
    let c = 0.65 * vr_noise3(vec3f(d.x * f + tt * 0.21, d.y * f - tt * 0.15, d.z * f + tt * 0.1))
        + 0.35 * vr_noise3(vec3f(d.x * f * 2.1 - tt * 0.29, d.y * f * 2.1 + 7.3, d.z * f * 2.1 + tt * 0.24));
    // listening in a quiet room, the clouds run deeper: a wider ramp, the dots under a cloud fuller, between them finer
    let q = sw_quiet;
    let cloud = vr_smooth(0.34 - 0.1 * q, 0.68 + 0.1 * q, c);
    let r_in = size * (0.22 - 0.175 * q + (0.95 + 0.7 * q) * cloud + 0.6 * scan);
    let white = 0.62 - 0.52 * depth - 0.16 * cloud - 0.3 * scan;
    var a = 0.3 + 0.7 * depth;
    if a < 0.02 {
        return;
    }
    // device pixels from here: the canvas's antialiasing as the dotted painter draws it (a dot under half a pixel drawn
    // at half a pixel, its alpha cut by the area it gained; the rim a box filter scaled to the dot's own area)
    let dev = 1.0 / sw_px;
    var r = max(r_in, SW_R_MIN) * dev;
    if r < 0.5 {
        let k = r / 0.5;
        a = max(a * k * k, min(a, 0.02));
        r = 0.5;
    }
    let dd = dist * dev;
    if dd >= r + 0.5 {
        return;
    }
    let alpha = min(a, 1.0) * clamp(r + 0.5 - dd, 0.0, 1.0) * (r * r / (r * r + 1.0 / 12.0));
    let grey = 1.0 - clamp(white, 0.0, 1.0);
    let mark = vec4f(vr_color(grey, at), alpha);
    for (var k = 0u; k < sw_count; k++) {
        if sw_id[k] == i {
            return;
        }
    }
    if sw_count < SW_K {
        sw_z[sw_count] = p.z;
        sw_id[sw_count] = i;
        sw_mark[sw_count] = mark;
        sw_count += 1u;
        return;
    }
    var lo = 0u;
    for (var k = 1u; k < SW_K; k++) {
        if sw_z[k] < sw_z[lo] {
            lo = k;
        }
    }
    if p.z > sw_z[lo] {
        sw_z[lo] = p.z;
        sw_id[lo] = i;
        sw_mark[lo] = mark;
    }
}

// The dots about the sphere under this pixel on one side (`side` 1 the near half, -1 the far).
fn sw_side(side: f32) {
    let rho2 = dot(sw_q, sw_q);
    var rg = sw_r;
    var d = vec3f(0.0, 0.0, 1.0);
    for (var it = 0; it < 2; it++) {
        let z = side * sqrt(max(rg * rg - rho2, 0.0));
        d = normalize(vr_unproj(vec3f(sw_q.x, -sw_q.y, z), sw_yaw, SW_TILT));
        rg = sw_r * (1.0 + sw_disp(d) - sw_mean);
    }
    let cell = vr_fib_cell(d, sw_n);
    for (var a = 0; a < 4; a++) {
        for (var b = 0; b < 4; b++) {
            let i = cell.x * (cell.z + f32(a - 1)) + cell.y * (cell.w + f32(b - 1));
            if i >= 0.0 && i < sw_n {
                sw_dot(i);
            }
        }
    }
}

fn orb(fc: vec2f) -> vec4f {
    let css = vr_css();
    let dev = vr_dev(SW_RADIUS);
    sw_q = vr_q(fc, dev);
    sw_px = 1.0 / dev;
    sw_count = 0u;

    let level = vr_level();
    let deform = P_deform();
    sw_work = P_think();
    sw_quiet = P_listen() * (1.0 - u.still) * (1.0 - level);
    // upstream's clocks at its tuned 1.4 orb seconds a second: the ambient one (the turn, the scan) and the voice clock,
    // which the driver's `drive` rate runs on with the agent's level
    let t = 2.0 * SW_SPEED * u.time;
    sw_t_drive = t + P_drive();
    sw_r = 0.5 * css * SW_RADIUS * (1.0 + P_zoom() * level) * (1.0 - 0.08 * sw_work);
    sw_scan_y = 0.95 * sin(t * 1.3);
    sw_yaw = t * 0.14;
    sw_rs = vr_rs(css, SW_RS_POW);
    sw_n = max(40.0, vr_count(SW_DOTS, css, 1.0));
    // the bulges: barely there in silence, broad lobes on the lows, a finer ripple on the mids and highs
    sw_lobe = 0.018 + (0.12 * P_voice_lo() + 0.04 * level) * deform;
    sw_fine = (0.045 * P_voice_mid() + 0.03 * P_voice_hi()) * deform;
    let td = sw_t_drive;
    sw_mean = sw_lobe * (0.55 * sin(0.9 * td) * sw_sinc(SW_KL1) + 0.45 * sin(-0.7 * td + 1.3) * sw_sinc(SW_KL2))
        + sw_fine * 0.5 * (cos(4.0 * td) * sw_sinc(SW_KFD) - cos(0.6 * td) * sw_sinc(SW_KFS));

    // only pixels the swollen sphere's dots can reach
    if length(sw_q) < sw_r * 1.45 + 4.0 {
        sw_side(1.0);
        sw_side(-1.0);
    }

    // far to near over the glass
    for (var i = 1u; i < sw_count; i++) {
        var j = i;
        loop {
            if j == 0u || sw_z[j - 1u] <= sw_z[j] {
                break;
            }
            let z = sw_z[j];
            let m = sw_mark[j];
            sw_z[j] = sw_z[j - 1u];
            sw_mark[j] = sw_mark[j - 1u];
            sw_z[j - 1u] = z;
            sw_mark[j - 1u] = m;
            j -= 1u;
        }
    }
    var out = vr_glass(fc);
    for (var i = 0u; i < sw_count; i++) {
        let m = sw_mark[i];
        out = vec4f(m.rgb * m.a, m.a) + out * (1.0 - m.a);
    }
    return vr_finish(out);
}

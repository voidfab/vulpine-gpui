// CARRIER: the mark as a stack of signal traces across the whole stage. An instance is one trace, one triangle strip: a
// fill under it that hides the traces behind (a ridgeline), then the trace itself, lifted by the head's relief and
// weighted and coloured by the mark's tone. The voice pushes the relief out and rides the traces outward from the mouth
// as wave packets; each onset leaves as a ring; a loud word overdrives the visor.

@group(0) @binding(1) var form0: texture_2d<f32>;
@group(0) @binding(2) var form1: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;

const WAVE_SPEED: f32 = 4.2;

fn fuv(p: vec2f) -> vec2f { return vec2f(p.x / 2.5 + 0.5, 0.5 - p.y / 2.5); }

struct VOut {
    @builtin(position) pos: vec4f,
    @location(0) col: vec3f,
    // the signed distance from the trace's centre, px, and its half-width, px; a fill has a negative half-width
    @location(1) dist: f32,
    @location(2) half: f32,
};

struct Pt {
    p: vec2f,
    base: f32,
    f1: vec4f,
    drive: f32,
    hot: f32,
    fade: f32,
};

fn point(i: u32, s: f32) -> Pt {
    // more of a trace's points over the head
    let x = stage_half() * mix(s, s * s * s, 0.62);
    let y = mix(0.99, -1.07, (f32(i) + 0.5) / u.count);
    let base = vec2f(x, y);
    let f0 = textureSampleLevel(form0, smp, fuv(base), 0.0);
    let f1 = textureSampleLevel(form1, smp, fuv(base), 0.0);
    let inside = smoothstep(0.03, -0.03, f0.x);
    let r = length((base - MOUTH) * vec2f(1.0, 1.25));
    let hv = heard(r / WAVE_SPEED);
    let now = u.hist[0];
    // the entry: the traces rise from the middle row out
    let grow = smoothstep(0.0, 1.0, u.grow * 1.4 - abs(y) * 0.35);
    // the relief breathes with the voice: low at rest, pushed out while it speaks, sprung
    let push = clamp(now.y * 1.5 + 0.9 * max(now.w, 0.0), 0.0, 1.6);
    let relief = (0.075 + 0.26 * push) * grow;
    // the carrier: a wave packet a trace, its envelope the voice as it left the mouth
    let env = max(hv.w, 0.0) * 0.6 + hv.x * 0.9;
    let reach = exp(-max(r - 0.9, 0.0) * 0.55);
    let packet = sin(TAU * (r * 5.2 - u.time * 4.1) + f32(i) * 0.9) * env * 0.085 * reach
        * (0.22 + 0.78 * (1.0 - inside));
    var ring = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let o = u.ons[k];
        let q = (r - o.x * WAVE_SPEED) / 0.09;
        ring += o.y * exp(-q * q) * exp(-o.x * 2.4);
    }
    var pt: Pt;
    pt.p = vec2f(x, y + f0.y * relief + packet + ring * 0.035 * reach);
    pt.base = y;
    pt.f1 = f1;
    pt.drive = clamp(env + ring * 0.8, 0.0, 2.5);
    pt.hot = hv.z * inside;
    pt.fade = (1.0 - smoothstep(0.55, 1.0, abs(s))) * grow;
    return pt;
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
    let n = u32(u.segs);
    let fill_verts = 2u * (n + 1u);
    // the strip: the fill's pairs, two repeats to jump, the trace's pairs
    var k = vi / 2u;
    var side = f32(vi % 2u);
    var fill = true;
    if (vi == fill_verts) {
        k = n;
        side = 1.0;
    } else if (vi > fill_verts) {
        let j = max(vi, fill_verts + 2u) - fill_verts - 2u;
        k = j / 2u;
        side = f32(j % 2u) * 2.0 - 1.0;
        fill = false;
    }
    let ds = 2.0 / f32(n);
    let s = f32(k) * ds - 1.0;
    let a = point(ii, s);
    var o: VOut;
    o.col = vec3f(0.0);
    o.dist = 0.0;
    o.half = -1.0;
    let ca = to_clip(a.p);
    if (fill) {
        // under the trace, down to where no trace behind it can be
        let low = to_clip(vec2f(a.p.x, min(a.p.y, a.base) - 0.16));
        o.pos = vec4f(mix(ca, low, side), 0.0, 1.0);
        return o;
    }
    let b = point(ii, s + ds);
    let tone = a.f1.w;
    let half = (0.55 + 1.75 * tone + 0.35 * min(a.drive, 1.5)) * max(u.px, 0.62) * (1.0 + 0.6 * a.hot) * u.wscale;
    // a soft skirt past the stroke: its glow
    let reach = half + 0.75 + 3.0 * max(u.px, 0.62);
    o.pos = vec4f(ca + across(ca, to_clip(b.p)) * side * reach * 2.0 / u.res, 0.0, 1.0);
    o.dist = side * reach;
    o.half = half;
    var base = mix(ROYAL * 1.5, LIFT * 1.3, smoothstep(0.0, 0.3, tone));
    base = mix(base, CYAN, a.f1.x);
    base = mix(base, ICE, a.f1.y);
    let seam = (1.0 - smoothstep(0.012, 0.03, a.f1.z)) * step(0.01, tone);
    base = mix(base, ORANGE * 1.4, seam);
    var col = base * (0.30 + 1.4 * tone + a.drive * (0.85 + 0.6 * tone));
    col = mix(col, ICE * 4.0, a.hot * 0.7);
    o.col = col * a.fade * u.gain;
    return o;
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4f {
    if (i.half < 0.0) {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    let d = abs(i.dist);
    let core = clamp(i.half + 0.5 - d, 0.0, 1.0);
    let skirt = (i.half + 3.0 * max(u.px, 0.62)) * 0.45;
    let halo = exp(-d * d / (2.0 * skirt * skirt)) * 0.20;
    return vec4f(i.col * (core + halo), core);
}

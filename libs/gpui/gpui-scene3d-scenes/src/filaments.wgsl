
struct U {
    res: vec2f,
    time: f32,
    level: f32,
    dt: f32,
    fade: f32,
    count: f32,
    gain: f32,
};
struct Particle {
    pos: vec2f,
    prev: vec2f,
    life: f32,
    seed: f32,
    speed: f32,
    born: f32,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read_write> ps: array<Particle>;
@group(0) @binding(2) var<storage, read> shown: array<Particle>;
@group(0) @binding(3) var trail: texture_2d<f32>;
@group(0) @binding(4) var smp: sampler;

struct FullOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(p.x, 1.0 - p.y);
    return o;
}

// The hashes are vulpine-gpui-motion's integer ones (noise.wgsl, put before this text by `look::shader`): `hash1` for a
// number, `hash` and `hash22` for a point, the same bits on every GPU.

// The reference board's palette: signal blue, acid green, white, a red accent.
const INK_BLUE: vec3f = vec3f(0.10, 0.24, 1.0);
const INK_GREEN: vec3f = vec3f(0.22, 1.0, 0.53);
const INK_RED: vec3f = vec3f(1.0, 0.16, 0.20);
const INK_WHITE: vec3f = vec3f(0.92, 0.97, 1.0);

fn ellipse(p: vec2f, c: vec2f, r: vec2f) -> f32 {
    let q = (p - c) / r;
    return (length(q) - 1.0) * min(r.x, r.y);
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

fn tri(p: vec2f, a: vec2f, b: vec2f, c: vec2f) -> f32 {
    // a triangle's signed distance (iq)
    let e0 = b - a; let e1 = c - b; let e2 = a - c;
    let v0 = p - a; let v1 = p - b; let v2 = p - c;
    let pq0 = v0 - e0 * clamp(dot(v0, e0) / dot(e0, e0), 0.0, 1.0);
    let pq1 = v1 - e1 * clamp(dot(v1, e1) / dot(e1, e1), 0.0, 1.0);
    let pq2 = v2 - e2 * clamp(dot(v2, e2) / dot(e2, e2), 0.0, 1.0);
    let s = sign(e0.x * e2.y - e0.y * e2.x);
    let d = min(min(vec2f(dot(pq0, pq0), s * (v0.x * e0.y - v0.y * e0.x)),
                    vec2f(dot(pq1, pq1), s * (v1.x * e1.y - v1.y * e1.x))),
                    vec2f(dot(pq2, pq2), s * (v2.x * e2.y - v2.y * e2.x)));
    return -sqrt(d.x) * sign(d.y);
}

// The fox's head in a unit frame (y up), about 0.9 wide.
fn head(p: vec2f) -> f32 {
    var d = ellipse(p, vec2f(0.0, 0.02), vec2f(0.30, 0.25));
    d = smin(d, ellipse(p, vec2f(-0.25, -0.10), vec2f(0.14, 0.10)), 0.06);
    d = smin(d, ellipse(p, vec2f(0.25, -0.10), vec2f(0.14, 0.10)), 0.06);
    d = smin(d, ellipse(p, vec2f(0.0, -0.20), vec2f(0.10, 0.12)), 0.05);
    d = smin(d, tri(p, vec2f(-0.30, 0.10), vec2f(-0.08, 0.20), vec2f(-0.30, 0.48)), 0.04);
    d = smin(d, tri(p, vec2f(0.30, 0.10), vec2f(0.30, 0.48), vec2f(0.08, 0.20)), 0.04);
    return d;
}

fn grad(p: vec2f) -> vec2f {
    let e = 0.004;
    return normalize(vec2f(head(p + vec2f(e, 0.0)) - head(p - vec2f(e, 0.0)),
                           head(p + vec2f(0.0, e)) - head(p - vec2f(0.0, e))) + 1e-6);
}

fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2f(1.0, 0.0));
    let c = hash(i + vec2f(0.0, 1.0));
    let d = hash(i + vec2f(1.0, 1.0));
    return mix(mix(a, b, w.x), mix(c, d, w.x), w.y);
}

fn curl(p: vec2f, t: f32) -> vec2f {
    let e = 0.01;
    let q = p * 3.2 + vec2f(0.0, t * 0.15);
    let n1 = noise(q + vec2f(0.0, e)) - noise(q - vec2f(0.0, e));
    let n2 = noise(q + vec2f(e, 0.0)) - noise(q - vec2f(e, 0.0));
    return vec2f(n1, -n2) / (2.0 * e);
}

fn spawn(i: u32, t: f32) -> vec2f {
    for (var k = 0u; k < 12u; k++) {
        let h = hash22(vec2f(f32(i) * 0.731 + f32(k) * 11.3, t * 3.1 + f32(k)));
        let p = (h - 0.5) * vec2f(0.8, 1.0);
        if (head(p) < 0.0) {
            return p;
        }
    }
    return vec2f(0.0, 0.0);
}

@compute @workgroup_size(64)
fn cs_step(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if (f32(i) >= u.count) { return; }
    var p = ps[i];
    if (p.born == 0.0 || p.life <= 0.0) {
        p.pos = spawn(i, u.time);
        p.prev = p.pos;
        p.seed = hash1(f32(i) * 1.37 + u.time);
        p.life = 1.5 + 2.5 * p.seed;
        p.born = 1.0;
        ps[i] = p;
        return;
    }
    p.prev = p.pos;
    let d = head(p.pos);
    let n = grad(p.pos);
    // each strand keeps its own direction round the contour, so no corner gathers them into a ridge
    let tangent = vec2f(-n.y, n.x) * select(1.0, -1.0, p.seed < 0.5);
    // the contour flow only near the edge: inside, the distance's gradient flips on the medial axis
    let edge = exp(-abs(d) * 18.0);
    var v = curl(p.pos, u.time) * (0.07 + 0.28 * u.level);
    v += tangent * (0.08 + 0.25 * u.level) * edge;
    v += vec2f(0.0, -0.05);
    v -= n * max(d, 0.0) * (6.0 - 5.0 * u.level);
    v += n * u.level * 0.35 * (0.5 + p.seed);
    p.speed = length(v);
    p.pos += v * u.dt;
    p.life -= u.dt * (0.6 + 0.8 * u.level);
    if (abs(p.pos.x) > 0.95 || abs(p.pos.y) > 0.75) { p.life = 0.0; }
    ps[i] = p;
}

struct LineOut {
    @builtin(position) pos: vec4f,
    @location(0) color: vec4f,
};

@vertex
fn vs_line(@builtin(vertex_index) vi: u32) -> LineOut {
    let p = shown[vi / 2u];
    let at = select(p.prev, p.pos, (vi & 1u) == 1u);
    let aspect = u.res.x / u.res.y;
    // the head fills the height of a wide view, the width of a tall one
    let fit = min(1.6, 1.6 * aspect / 1.2);
    var o: LineOut;
    o.pos = vec4f(at.x * fit / aspect, at.y * fit + 0.08, 0.0, 1.0);
    let hot = clamp(p.speed * 2.2, 0.0, 1.0);
    let tint = mix(INK_BLUE, INK_GREEN, smoothstep(0.35, 0.75, p.seed));
    var c = mix(tint, INK_WHITE, hot * hot * 0.7);
    // the eyes: strands that cross them burn signal red
    let eye = min(length(at - vec2f(-0.12, 0.03)), length(at - vec2f(0.12, 0.03)));
    c = mix(c, INK_RED * 1.6, 1.0 - smoothstep(0.022, 0.045, eye));
    let alive = clamp(p.life, 0.0, 1.0) * p.born;
    o.color = vec4f(c * 0.16 * u.gain * alive, 1.0);
    return o;
}

@fragment
fn fs_line(i: LineOut) -> @location(0) vec4f {
    return i.color;
}

@fragment
fn fs_fade(i: FullOut) -> @location(0) vec4f {
    return vec4f(0.0, 0.0, 0.0, u.fade);
}

// The trail toned and laid over the ground, premultiplied: where no strand burns, the ground (or the card under a
// transparent view) shows through.
@fragment
fn fs_tone(i: FullOut) -> @location(0) vec4f {
    let t = textureSample(trail, smp, i.uv).rgb;
    var col = vec3f(1.0) - exp(-t * 2.4);
    col *= 0.93 + 0.07 * step(0.5, fract(i.pos.y / 2.0));
    let a = clamp(max(col.r, max(col.g, col.b)), 0.0, 1.0);
    return vec4f(col, a);
}

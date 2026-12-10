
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

struct U {
    res: vec2f,
    cell: f32,
    mode: f32,
    ink: vec4f,
    ground: vec4f,
    glyphs: array<vec4u, 3>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var src: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;

const RAMP_GROUND: vec3f = vec3f(0.012, 0.016, 0.035);
const RAMP_DEEP: vec3f = vec3f(0.03, 0.06, 0.32);
const RAMP_BLUE: vec3f = vec3f(0.10, 0.24, 1.0);
const RAMP_GREEN: vec3f = vec3f(0.22, 1.0, 0.53);
const RAMP_WHITE: vec3f = vec3f(0.92, 0.97, 1.0);

// The signal ramp: ground, deep blue, signal blue, acid green, white.
fn signal(v: f32) -> vec3f {
    let x = clamp(v, 0.0, 1.0);
    if (x < 0.25) { return mix(RAMP_GROUND, RAMP_DEEP, x / 0.25); }
    if (x < 0.55) { return mix(RAMP_DEEP, RAMP_BLUE, (x - 0.25) / 0.3); }
    if (x < 0.85) { return mix(RAMP_BLUE, RAMP_GREEN, (x - 0.55) / 0.3); }
    return mix(RAMP_GREEN, RAMP_WHITE, (x - 0.85) / 0.15);
}

fn glyph(i: u32) -> u32 {
    return u.glyphs[i / 4u][i % 4u];
}

@fragment
fn fs_glyphs(i: FullOut) -> @location(0) vec4f {
    let cw = u.cell;
    let ch = u.cell * 1.2;
    let p = i.pos.xy;
    let cell = floor(p / vec2f(cw, ch));
    let center = (cell + 0.5) * vec2f(cw, ch) / u.res;
    let o = vec2f(cw, ch) * 0.25 / u.res;
    // four taps per cell: the scene's color (premultiplied, as drawn) and its coverage
    var c = vec4f(0.0);
    c += textureSample(src, smp, center + vec2f(-o.x, -o.y));
    c += textureSample(src, smp, center + vec2f(o.x, -o.y));
    c += textureSample(src, smp, center + vec2f(-o.x, o.y));
    c += textureSample(src, smp, center + vec2f(o.x, o.y));
    c *= 0.25;
    let light = dot(c.rgb, vec3f(0.299, 0.587, 0.114));
    let level = clamp(c.a * (0.25 + light * 1.1), 0.0, 1.0);
    let g = min(u32(level * 9.99), 9u);
    let local = (p - cell * vec2f(cw, ch)) / vec2f(cw, ch);
    let gx = min(u32(local.x * 5.0), 4u);
    let gy = min(u32(local.y * 6.0), 5u);
    let on = f32((glyph(g) >> (gy * 5u + gx)) & 1u);
    var ink = u.ink.rgb;
    if (u.mode > 0.5 && u.mode < 1.5) {
        ink = signal(0.45 + 0.55 * level);
    } else if (u.mode > 1.5) {
        ink = min(c.rgb / max(c.a, 0.01) * 1.2, vec3f(1.0));
    }
    // the glyph, a glow under lit cells, a scanline
    let scan = 0.9 + 0.1 * step(0.5, fract(p.y / 2.0));
    if (u.ground.w > 0.5) {
        return vec4f((u.ground.rgb + ink * on + ink * level * 0.12) * scan, 1.0);
    }
    let a = clamp(on + level * 0.12, 0.0, 1.0) * scan;
    return vec4f(ink * a, a);
}

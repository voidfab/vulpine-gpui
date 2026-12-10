
struct FullOut {
    @builtin(position) pos: vec4f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}

struct U {
    head: vec4f,   // width, height, tilt x, tilt y
    look: vec4f,   // glint peak, ramp steps, ramp row (0 p3, 1 srgb), unused
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var ramp: texture_2d<f32>;

const GROUND: vec3f = vec3f(0.008, 0.009, 0.014);
const HALF: vec2f = vec2f(0.72, 1.0);
const CORNER: f32 = 0.09;

fn rot_x(a: f32) -> mat3x3f {
    let c = cos(a); let s = sin(a);
    return mat3x3f(vec3f(1.0, 0.0, 0.0), vec3f(0.0, c, s), vec3f(0.0, -s, c));
}
fn rot_y(a: f32) -> mat3x3f {
    let c = cos(a); let s = sin(a);
    return mat3x3f(vec3f(c, 0.0, -s), vec3f(0.0, 1.0, 0.0), vec3f(s, 0.0, c));
}
fn hash2(p: vec2f) -> vec2f {
    let q = vec2f(dot(p, vec2f(127.1, 311.7)), dot(p, vec2f(269.5, 183.3)));
    return fract(sin(q) * 43758.5453);
}
fn hue(h: f32) -> vec3f {
    let steps = u.look.y;
    let x = fract(h) * steps;
    let i0 = u32(floor(x)) % u32(steps);
    let i1 = (i0 + 1u) % u32(steps);
    let row = u32(u.look.z + 0.5);
    let a = textureLoad(ramp, vec2u(i0, row), 0).rgb;
    let b = textureLoad(ramp, vec2u(i1, row), 0).rgb;
    return mix(a, b, fract(x));
}

@fragment
fn fs_foil(i: FullOut) -> @location(0) vec4f {
    let size = u.head.xy;
    // A camera at z = 3.2 looking at the origin, the card filling most of the height.
    let ndc = (i.pos.xy - size * 0.5) / (size.y * 0.5) * vec2f(1.0, -1.0);
    let eye = vec3f(0.0, 0.0, 3.2);
    let dir = normalize(vec3f(ndc * 0.42, -1.0));
    let r = rot_y(u.head.z * 0.45) * rot_x(-u.head.w * 0.45);
    let n = r * vec3f(0.0, 0.0, 1.0);
    let denom = dot(dir, n);
    if (abs(denom) < 1e-4) { return vec4f(GROUND, 1.0); }
    let t = -dot(eye, n) / denom;
    if (t <= 0.0) { return vec4f(GROUND, 1.0); }
    let hit = eye + dir * t;
    let local = (transpose(r) * hit).xy;
    // The rounded card's signed distance.
    let q = abs(local) - (HALF - vec2f(CORNER));
    let sd = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - CORNER;
    let px = 2.0 / size.y;
    let cover = clamp(0.5 - sd / px, 0.0, 1.0);
    if (cover <= 0.0) { return vec4f(GROUND, 1.0); }
    let v = -dir;
    let light = normalize(vec3f(-0.35, 0.55, 1.0));
    let h = normalize(light + v);
    // The foil's hue slides with position and with the view direction in the card's frame.
    let vl = transpose(r) * v;
    let grating = 0.5 + 0.5 * sin(dot(local, vec2f(0.6, 1.0)) * 140.0);
    let hue_at = 0.55 * local.y + 0.25 * local.x + 2.2 * (vl.x * 0.8 + vl.y * 0.6) + 0.03 * grating;
    var foil = hue(hue_at) * (0.62 + 0.18 * grating);
    // A border and a sheen.
    let border = smoothstep(-0.035, -0.02, sd);
    foil = mix(foil, vec3f(0.9), border * 0.8);
    let spec = pow(max(dot(n, h), 0.0), 220.0) * u.look.x * 0.6;
    // The grain: cells whose facets catch the light at their own angle.
    let cell = floor(local * 70.0);
    let jitter = hash2(cell) * 2.0 - 1.0;
    let facet = normalize(n + (r * vec3f(jitter * 0.22, 0.0)));
    let caught = pow(max(dot(facet, h), 0.0), 900.0);
    let inside = 1.0 - smoothstep(0.25, 0.48, length(fract(local * 70.0) - 0.5));
    let sparkle = caught * inside * u.look.x;
    let glint = (spec + sparkle) * mix(vec3f(1.0), hue(hue_at + 0.5), 0.35);
    let rgb = mix(GROUND, foil + glint, cover);
    return vec4f(rgb, 1.0);
}

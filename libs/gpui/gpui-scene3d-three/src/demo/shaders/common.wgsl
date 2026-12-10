

// ---- shared by every part (appended after the part's own function) ----
const FX_GREET_CHARS: f32 = __GREET_CHARS__;
const FX_BLUE: vec3f = vec3f(0.10, 0.42, 1.0);
const FX_CYAN: vec3f = vec3f(0.30, 0.85, 1.0);
const FX_FOX: vec3f = vec3f(1.0, 0.42, 0.08);
const FX_CREAM: vec3f = vec3f(1.0, 0.93, 0.82);
const FX_NIGHT: vec3f = vec3f(0.010, 0.016, 0.045);
const FX_TAU: f32 = 6.2831853;

// Screen uv (y down) to a y-up plane, x widened by the aspect.
fn fx_p(uv: vec2f, aspect: f32) -> vec2f {
    return vec2f((uv.x * 2.0 - 1.0) * aspect, 1.0 - uv.y * 2.0);
}

fn fx_rot(a: f32) -> mat2x2f {
    let c = cos(a);
    let s = sin(a);
    return mat2x2f(c, s, -s, c);
}

// An integer lattice hash, 0..1.
fn fx_hash(p: vec2f) -> f32 {
    var n = u32(i32(floor(p.x))) * 374761393u + u32(i32(floor(p.y))) * 668265263u;
    n = (n ^ (n >> 13u)) * 1274126177u;
    n = n ^ (n >> 16u);
    return f32(n & 0xffffffu) / 16777216.0;
}

fn fx_noise(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = fx_hash(i);
    let b = fx_hash(i + vec2f(1.0, 0.0));
    let c = fx_hash(i + vec2f(0.0, 1.0));
    let d = fx_hash(i + vec2f(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fx_fbm(p: vec2f) -> f32 {
    var q = p;
    var sum = 0.0;
    var amp = 0.5;
    for (var i = 0; i < 4; i++) {
        sum += amp * fx_noise(q);
        q = fx_rot(0.6) * q * 2.03 + vec2f(11.3, 5.7);
        amp *= 0.5;
    }
    return sum;
}

fn fx_seg(p: vec2f, a: vec2f, b: vec2f) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h);
}

fn fx_cross(a: vec2f, b: vec2f) -> f32 {
    return a.x * b.y - a.y * b.x;
}

// Signed distance to a triangle (negative inside), any winding.
fn fx_tri(p: vec2f, a: vec2f, b: vec2f, c: vec2f) -> f32 {
    let d = min(fx_seg(p, a, b), min(fx_seg(p, b, c), fx_seg(p, c, a)));
    let s0 = fx_cross(b - a, p - a);
    let s1 = fx_cross(c - b, p - b);
    let s2 = fx_cross(a - c, p - c);
    let inside = (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0);
    return select(d, -d, inside);
}

// The fox head, drawn here from five triangles a side: about -0.62..0.80 tall and 0.64 wide each way.
// Returns its colour and its coverage; `aa` is the edge's softness in the same units.
fn fx_fox(q: vec2f, aa: f32) -> vec4f {
    let p = vec2f(abs(q.x), q.y);
    let face = fx_tri(p, vec2f(0.0, -0.62), vec2f(0.64, 0.16), vec2f(0.0, 0.34));
    let ear = fx_tri(p, vec2f(0.12, 0.20), vec2f(0.62, 0.12), vec2f(0.50, 0.80));
    let head = min(face, ear) - 0.02;
    let inner = fx_tri(p, vec2f(0.27, 0.27), vec2f(0.51, 0.22), vec2f(0.46, 0.60));
    let muzzle = fx_tri(p, vec2f(0.0, -0.64), vec2f(0.36, -0.20), vec2f(0.0, -0.02));
    let eye = fx_seg(p, vec2f(0.17, 0.03), vec2f(0.33, 0.11)) - 0.035;
    let nose = fx_tri(p, vec2f(0.0, -0.63), vec2f(0.085, -0.50), vec2f(0.0, -0.46)) - 0.01;
    var col = FX_FOX;
    col = mix(col, FX_FOX * 0.35, smoothstep(aa, -aa, inner));
    col = mix(col, FX_CREAM, smoothstep(aa, -aa, muzzle));
    col = mix(col, FX_NIGHT, smoothstep(aa, -aa, eye));
    col = mix(col, FX_NIGHT, smoothstep(aa, -aa, nose));
    return vec4f(col, smoothstep(aa, -aa, head));
}

// The fox head's outline distance alone.
fn fx_fox_d(q: vec2f) -> f32 {
    let p = vec2f(abs(q.x), q.y);
    let face = fx_tri(p, vec2f(0.0, -0.62), vec2f(0.64, 0.16), vec2f(0.0, 0.34));
    let ear = fx_tri(p, vec2f(0.12, 0.20), vec2f(0.62, 0.12), vec2f(0.50, 0.80));
    return min(face, ear) - 0.02;
}

// One atlas row as round dots. `origin` is the line's top left, `pitch` one dot's pitch, `chars` how many
// characters show (the type-on). The atlas is a data texture: read by texel, no sampler.
fn fx_text(tex: texture_2d<f32>, p: vec2f, origin: vec2f, pitch: f32, row: f32, chars: f32) -> f32 {
    let q = vec2f((p.x - origin.x) / pitch, (origin.y - p.y) / pitch);
    if (q.x < 0.0 || q.y < 0.0 || q.x >= chars * 6.0 || q.y >= 8.0) {
        return 0.0;
    }
    let cell = vec2i(floor(q)) + vec2i(0, i32(row) * 8);
    let lit = textureLoad(tex, cell, 0).r;
    let f = fract(q) - 0.5;
    return lit * smoothstep(0.5, 0.26, length(f));
}

// Rising embers.
fn fx_embers(p: vec2f, t: f32, aspect: f32) -> vec3f {
    var col = vec3f(0.0);
    for (var i = 0; i < 26; i++) {
        let fi = f32(i);
        let seed = vec2f(fi * 7.0, fi * 13.0 + 3.0);
        let speed = 0.06 + 0.14 * fx_hash(seed);
        let x = (fx_hash(seed + 1.0) * 2.0 - 1.0) * aspect + 0.06 * sin(t * (0.6 + fx_hash(seed + 5.0)) + fi);
        let y = fract(fx_hash(seed + 2.0) + t * speed) * 2.4 - 1.2;
        let d = length(p - vec2f(x, y));
        col += FX_FOX * 0.00055 / (d * d + 0.0004) * (0.3 + 0.7 * fx_hash(seed + 3.0)) * smoothstep(1.2, 0.0, y);
    }
    return col;
}

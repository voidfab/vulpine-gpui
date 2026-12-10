// The burst accents (MIT): up to three rings opening from the face's middle toward its edge, each with a ring of petals
// trailing inside it, over the whole face in one pass, blended premultiplied over what is there. The numbers (radius,
// thickness, alpha, reach, turn per ring) are src/burst.rs's keyframes; the shapes here.

struct BurstUniforms {
    res: vec2f,
    petals: f32,
    pad: f32,
    ink: vec3f,
    pad2: f32,
    // radius, half thickness, alpha, petal reach: shares of the face's half side; alpha 0 is not drawn.
    rings: array<vec4f, 3>,
    // each ring's petal turn, radians (x, y, z)
    turns: vec4f,
};

@group(0) @binding(0) var<uniform> u: BurstUniforms;

struct VOut {
    @builtin(position) pos: vec4f,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
    var p = array<vec2f, 3>(vec2f(-1.0, -1.0), vec2f(3.0, -1.0), vec2f(-1.0, 3.0));
    var o: VOut;
    o.pos = vec4f(p[i], 0.0, 1.0);
    return o;
}

const TAU: f32 = 6.28318530718;

// src/burst.rs band_opacity: alpha on the centre line, 0 from the half thickness out.
fn band(d: f32, half: f32, alpha: f32, aa: f32) -> f32 {
    return alpha * (1.0 - smoothstep(half - aa, half, abs(d)));
}

// The signed distance to the nearest of `n` capsules lying along the radius from r_in to r_out, turned by `turn`.
fn petals(p: vec2f, r_in: f32, r_out: f32, half_w: f32, turn: f32, n: f32) -> f32 {
    let sector = TAU / n;
    let la = (fract((atan2(p.y, p.x) - turn) / sector + 0.5) - 0.5) * sector;
    let q = length(p) * vec2f(cos(la), sin(la));
    let x = clamp(q.x, r_in, r_out);
    // a teardrop: thin at the inner end, full at the outer
    let s = (x - r_in) / max(r_out - r_in, 1e-4);
    return length(q - vec2f(x, 0.0)) - half_w * mix(0.3, 1.0, s);
}

@fragment
fn fs(v: VOut) -> @location(0) vec4f {
    let m = 0.5 * min(u.res.x, u.res.y);
    let p = (v.pos.xy - 0.5 * u.res) / m;
    let aa = 1.0 / m;
    let r = length(p);
    var a = 0.0;
    for (var i = 0u; i < 3u; i = i + 1u) {
        let k = u.rings[i];
        if (k.z <= 0.0) {
            continue;
        }
        a = max(a, band(r - k.x, k.y, k.z, aa));
        if (k.w > 0.0) {
            let r_out = k.x - 0.06;
            let sd = petals(p, max(r_out - k.w, 0.0), max(r_out, 0.0), max(2.0 * k.y, 0.03), u.turns[i], u.petals);
            a = max(a, k.z * (1.0 - smoothstep(-aa, aa, sd)));
        }
    }
    a = clamp(a, 0.0, 1.0);
    return vec4f(u.ink * a, a);
}

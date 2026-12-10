// The ring light on a face (MIT): a lit rim on the stage's edge, a soft halo falling inward, the arc that fills
// while the person speaks and the comet that runs the rim while the assistant thinks. Drawn after the face (and its
// shutter) into the same target, blended over it premultiplied. See src/ring.rs: the numbers are there, the shapes here.

struct RingUniforms {
    res: vec2f,
    corner: f32,
    px: f32,
    ink: vec3f,
    rim: f32,
    halo: f32,
    arc: f32,
    comet: f32,
    pad: f32,
};

@group(0) @binding(0) var<uniform> u: RingUniforms;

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

// How far inside the stage's edge a pixel is, in pixels (negative outside): the face's own clip, so the ring follows a
// round face and a rounded square alike.
fn inside(pos: vec2f) -> f32 {
    let p = pos - 0.5 * u.res;
    let half = 0.5 * u.res;
    let c = u.corner * min(u.res.x, u.res.y);
    let q = abs(p) - (half - vec2f(c));
    return -(length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - c);
}

// A line of `width` pixels centred `at` pixels inside the edge, antialiased over a pixel.
fn band(r: f32, at: f32, width: f32) -> f32 {
    return 1.0 - smoothstep(0.5 * width - 0.5, 0.5 * width + 0.5, abs(r - at));
}

@fragment
fn fs(v: VOut) -> @location(0) vec4f {
    let r = inside(v.pos.xy);
    if (r < -1.0) {
        return vec4f(0.0);
    }
    let px = u.px;
    // The page's ring sits four points outside the face with a 1.4 px stroke; here it rides the stage's edge.
    let at = 2.5 * px;
    // From the top, clockwise, 0..1.
    let p = v.pos.xy - 0.5 * u.res;
    let turn = fract(atan2(p.x, -p.y) / TAU);
    var a = band(r, at, 1.4 * px) * u.rim;
    // The halo: `box-shadow 0 0 22px` and `inset 0 0 10px`, both falling inward from the rim.
    a = a + u.halo * (0.5 * exp(-max(r - at, 0.0) / (7.0 * px)) + 0.3 * exp(-max(r - at, 0.0) / (3.5 * px))) * smoothstep(-0.5, 0.5, r);
    if (u.arc >= 0.0) {
        a = max(a, band(r, at, 2.2 * px) * 0.9 * step(turn, u.arc));
    }
    if (u.comet >= 0.0) {
        // `conic-gradient(from 0deg, transparent 0 70%, ink/.75 96%, transparent 100%)`, turning clockwise.
        let t = fract(turn - u.comet);
        let tail = select(0.0, smoothstep(0.70, 0.96, t), t < 0.96);
        let head = select(0.0, 1.0 - smoothstep(0.96, 1.0, t), t >= 0.96);
        a = max(a, band(r, at, 2.2 * px) * 0.75 * (tail + head));
    }
    a = clamp(a, 0.0, 1.0);
    return vec4f(u.ink * a, a);
}

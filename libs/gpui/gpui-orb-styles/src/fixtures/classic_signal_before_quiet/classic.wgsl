// The classic disc (this repository's). What changed in the move: the uniforms are the schema's accessors
// (`P_time()` for `u.time` ...), the point over the disc comes from `fc` and `u.res` instead of a varying, the noise
// field is the prelude's `field_at`, and the two colours arrive as display values like every style's and are made
// three's linear working values here.
//
// The notes hold:
//
// - GLSL's `mod` floors and WGSL's `%` truncates: `gmod` is GLSL's.
// - `smoothstep` with its edges reversed is undefined in MSL: `sstep` is the formula itself.
// - `texture2D` becomes a level-0 sample (`field_at`): the field has no mipmaps, and a level-0 sample is free of WGSL's
//   uniformity rule inside the petal loop.
// - The disc: three.js draws a `circleGeometry` of radius 3.5 at the default camera (fov 75, z 5), so the disc's
//   radius is 3.5 / (5 tan 37.5°) of the canvas's half-height (`P_radius()`), and the point over that radius is y up.
// - The output is the canvas's own pixel, premultiplied as Core Animation reads a layer that is not opaque: the colour
//   (clamped) times the limb, and the limb as alpha. Outside the disc nothing is drawn.

const CLASSIC_PI: f32 = 3.14159265358979323846;

// sRGB display values to three's linear working values (`new THREE.Color("#ff7a3d")` with colour management on).
fn classic_linear(c: vec3f) -> vec3f {
    let lo = c * 0.0773993808;
    let hi = pow(c * 0.9478672986 + 0.0521327014, vec3f(2.4));
    return select(hi, lo, c < vec3f(0.04045));
}

fn classic_offset(i: i32) -> f32 {
    switch i {
        case 0: { return P_o0(); }
        case 1: { return P_o1(); }
        case 2: { return P_o2(); }
        case 3: { return P_o3(); }
        case 4: { return P_o4(); }
        case 5: { return P_o5(); }
        default: { return P_o6(); }
    }
}

// drawOval: the colour and its alpha (0 where the oval is not drawn, which leaves the colour as it was).
fn classic_oval(p: vec2f, a: f32, b: f32, reverse_gradient: bool, softness: f32) -> vec4f {
    let o = (p.x * p.x) / (a * a) + (p.y * p.y) / (b * b);
    let edge = sstep(1.0, 1.0 - softness, o);
    var gradient = select((p.x / a + 1.0) / 2.0, 1.0 - (p.x / a + 1.0) / 2.0, reverse_gradient);
    gradient = mix(0.5, gradient, 0.1);
    return vec4f(vec3f(gradient), 0.85 * edge);
}

fn classic_ramp(g: f32, c1: vec3f, c2: vec3f, c3: vec3f, c4: vec3f) -> vec3f {
    if g < 0.33 {
        return mix(c1, c2, g * 3.0);
    }
    if g < 0.66 {
        return mix(c2, c3, (g - 0.33) * 3.0);
    }
    return mix(c3, c4, (g - 0.66) * 3.0);
}

// The page's hash2 was a sin hash; draws it from the prelude's integer hash, the same bits on every GPU (a new pattern,
// the same distribution: two values in [0, 1) a cell).
fn classic_hash2(p: vec2f) -> vec2f {
    return hash22(p);
}

fn classic_noise2(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let n = mix(
        mix(dot(classic_hash2(i), f), dot(classic_hash2(i + vec2f(1.0, 0.0)), f - vec2f(1.0, 0.0)), w.x),
        mix(dot(classic_hash2(i + vec2f(0.0, 1.0)), f - vec2f(0.0, 1.0)), dot(classic_hash2(i + vec2f(1.0, 1.0)), f - vec2f(1.0, 1.0)), w.x),
        w.y
    );
    return 0.5 + 0.5 * n;
}

fn classic_ring_at(d: vec3f, time: f32, start: f32, width: f32, scale: f32, gain: f32) -> f32 {
    let n = mix(classic_noise2(vec2f(d.x, time) * scale), classic_noise2(vec2f(d.y, time) * scale), d.z);
    return start + (n - 0.5) * gain * width;
}

fn classic_flow(d: vec3f, time: f32) -> f32 {
    return mix(field_at(vec2f(time, d.x / 2.0)), field_at(vec2f(time, d.y / 2.0)), d.z);
}

fn orb(fc: vec2f) -> vec4f {
    let ndc = fc / u.res * 2.0 - 1.0;
    let aspect = u.res.x / max(u.res.y, 1.0);
    let uv = vec2f(ndc.x * aspect, ndc.y) / P_radius();
    let radius = length(uv);
    if radius > 1.0 {
        return vec4f(0.0);
    }
    var theta = atan2(uv.y, uv.x);
    if theta < 0.0 {
        theta += 2.0 * CLASSIC_PI;
    }
    let decomposed = vec3f(theta / (2.0 * CLASSIC_PI), gmod(theta / (2.0 * CLASSIC_PI) + 0.5, 1.0) + 1.0, abs(theta / CLASSIC_PI - 1.0));

    let wobble = classic_flow(decomposed, radius * 0.03 - P_animation() * 0.2) - 0.5;
    theta += wobble * mix(0.08, 0.3, P_output_volume());

    var color = vec4f(1.0);
    for (var i = 0; i < 7; i++) {
        let centre = f32(i) * 0.5 * CLASSIC_PI + 0.5 * sin(P_time() / 20.0 + classic_offset(i));
        let n = field_at(vec2f(gmod(centre + P_time() * 0.05, 1.0), 0.5));
        let a = 0.5 + n * 0.3;
        let b = n * mix(3.5, 2.3, P_input_volume());
        let dist = min(abs(theta - centre), min(abs(theta + 2.0 * CLASSIC_PI - centre), abs(theta - 2.0 * CLASSIC_PI - centre)));
        let o = classic_oval(vec2f(dist, radius), a, b, gmod(f32(i), 2.0) > 0.5, 0.6);
        if o.a > 0.0 {
            color = vec4f(mix(color.rgb, o.rgb, o.a), max(color.a, o.a));
        }
    }

    let r1 = classic_ring_at(decomposed, P_time() * 0.1, 1.0, 0.3, 5.0, 3.75);
    let r2 = classic_ring_at(decomposed, P_time() * 0.1, 0.9, 0.2, 6.0, 5.0);
    let ring1 = sstep(r1 - 0.04, r1 + 0.04, radius + P_input_volume() * 0.15) * mix(0.2, 0.6, P_input_volume());
    let ring2 = sstep(r2 - 0.05, r2 + 0.05, radius + P_input_volume() * 0.2) * mix(0.15, 0.45, P_input_volume());
    let ring = max(ring1, ring2);
    let screened = 1.0 - (1.0 - color.rgb) * (1.0 - ring);

    // Soften the petals' meeting point so the centre reads as light, not a seam.
    let hub = 1.0 - sstep(0.0, 0.46, radius);
    var lum = mix(screened.r, 0.62, hub * 0.9);
    // Stretch the petals' narrow grey band into the full ramp: depth, not haze.
    lum = clamp(0.5 + (lum - 0.5) * mix(1.9, 2.3, P_small()), 0.0, 1.0);
    // A soft key light from the upper left gives the disc a body.
    let key = clamp(0.5 - dot(uv, vec2f(0.45, -0.55)) * 0.5, 0.0, 1.0);

    let c1 = classic_linear(C_color1());
    let c2 = classic_linear(C_color2());
    let c4 = mix(c1, vec3f(1.0), 0.15);
    var final_color = classic_ramp(lum, c2 * 0.12, c2 * 0.75, c1, c4);
    final_color *= mix(0.34, 0.98, P_energy()) * mix(0.72, 1.18, key);
    let inner = (1.0 - sstep(0.0, mix(0.62, 0.8, P_small()), radius)) * P_listen();
    final_color += mix(c1, vec3f(1.0), 0.2) * inner * 0.45;

    // A soft limb so the disc edge never aliases, at any size.
    let limb = 1.0 - sstep(0.93, 1.0, radius);
    let shade = mix(1.0, 0.7, sstep(0.55, 1.0, radius));
    let disc = clamp(final_color * shade, vec3f(0.0), vec3f(1.0));
    return vec4f(disc * limb, limb);
}

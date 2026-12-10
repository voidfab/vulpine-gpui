// Line for line where the languages agree; where they differ:
//
// - GLSL's `mod` floors and WGSL's `%` truncates: `gmod` is GLSL's.
// - `smoothstep` with its edges reversed (`smoothstep(1.0, 1.0 - softness, oval)`) is undefined in MSL: `sstep` is the
//   formula itself, as WebGL's drivers compute it.
// - `texture2D` becomes `textureSampleLevel(.., 0.0)`: the noise field has no mipmaps (three's DataTexture), and a
//   level-0 sample is free of WGSL's uniformity rule inside the petal loop.
// - The disc: three.js draws a `circleGeometry` of radius 3.5 at the default camera (fov 75, z 5), so the disc's
//   radius is 3.5 / (5 tan 37.5°) of the canvas's half-height (`u.radius`), and `vUv * 2 - 1` is the point over that
//   radius, y up.
// - The canvas: `transparent` NormalBlending over a cleared WebGL canvas, which the page composites over its ground
//   (#05070c); the output here is that composite: the colour (clamped, as an 8-bit framebuffer stores it) times the
//   limb, plus the ground times the rest. Colours are three's linear values written as display bytes (a raw
//   ShaderMaterial has no colorspace or tone-mapping chunk), which `surface3d::FORMAT` (BGRA, no sRGB encode) keeps.

struct U {
    color1: vec4f,
    color2: vec4f,
    offsets0: vec4f,
    offsets1: vec4f,
    time: f32,
    animation: f32,
    input_volume: f32,
    output_volume: f32,
    listen: f32,
    energy: f32,
    small: f32,
    aspect: f32,
    radius: f32,
    ground_r: f32,
    ground_g: f32,
    ground_b: f32,
};

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var perlin: texture_2d<f32>;
@group(0) @binding(2) var perlin_sampler: sampler;

struct VOut {
    @builtin(position) pos: vec4f,
    @location(0) ndc: vec2f,
};

// One triangle over the whole target.
@vertex
fn vs(@builtin(vertex_index) i: u32) -> VOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    var out: VOut;
    out.pos = vec4f(p, 0.0, 1.0);
    out.ndc = p;
    return out;
}

const PI: f32 = 3.14159265358979323846;

fn gmod(x: f32, y: f32) -> f32 {
    return x - y * floor(x / y);
}

fn sstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

fn tex(uv: vec2f) -> f32 {
    return textureSampleLevel(perlin, perlin_sampler, uv, 0.0).r;
}

fn offset(i: i32) -> f32 {
    if i < 4 {
        return u.offsets0[i];
    }
    return u.offsets1[i - 4];
}

// drawOval: the colour and its alpha (0 where the oval is not drawn, which leaves the colour as it was).
fn oval(p: vec2f, a: f32, b: f32, reverse_gradient: bool, softness: f32) -> vec4f {
    let o = (p.x * p.x) / (a * a) + (p.y * p.y) / (b * b);
    let edge = sstep(1.0, 1.0 - softness, o);
    var gradient = select((p.x / a + 1.0) / 2.0, 1.0 - (p.x / a + 1.0) / 2.0, reverse_gradient);
    gradient = mix(0.5, gradient, 0.1);
    return vec4f(vec3f(gradient), 0.85 * edge);
}

fn ramp(g: f32, c1: vec3f, c2: vec3f, c3: vec3f, c4: vec3f) -> vec3f {
    if g < 0.33 {
        return mix(c1, c2, g * 3.0);
    }
    if g < 0.66 {
        return mix(c2, c3, (g - 0.33) * 3.0);
    }
    return mix(c3, c4, (g - 0.66) * 3.0);
}

fn hash2(p: vec2f) -> vec2f {
    return fract(sin(vec2f(dot(p, vec2f(127.1, 311.7)), dot(p, vec2f(269.5, 183.3)))) * 43758.5453);
}

fn noise2(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let n = mix(
        mix(dot(hash2(i), f), dot(hash2(i + vec2f(1.0, 0.0)), f - vec2f(1.0, 0.0)), w.x),
        mix(dot(hash2(i + vec2f(0.0, 1.0)), f - vec2f(0.0, 1.0)), dot(hash2(i + vec2f(1.0, 1.0)), f - vec2f(1.0, 1.0)), w.x),
        w.y
    );
    return 0.5 + 0.5 * n;
}

fn ring_at(d: vec3f, time: f32, start: f32, width: f32, scale: f32, gain: f32) -> f32 {
    let n = mix(noise2(vec2f(d.x, time) * scale), noise2(vec2f(d.y, time) * scale), d.z);
    return start + (n - 0.5) * gain * width;
}

fn flow(d: vec3f, time: f32) -> f32 {
    return mix(tex(vec2f(time, d.x / 2.0)), tex(vec2f(time, d.y / 2.0)), d.z);
}

@fragment
fn fs(in: VOut) -> @location(0) vec4f {
    let ground = vec3f(u.ground_r, u.ground_g, u.ground_b);
    let uv = vec2f(in.ndc.x * u.aspect, in.ndc.y) / u.radius;
    let radius = length(uv);
    if radius > 1.0 {
        return vec4f(ground, 1.0);
    }
    var theta = atan2(uv.y, uv.x);
    if theta < 0.0 {
        theta += 2.0 * PI;
    }
    let decomposed = vec3f(theta / (2.0 * PI), gmod(theta / (2.0 * PI) + 0.5, 1.0) + 1.0, abs(theta / PI - 1.0));

    let wobble = flow(decomposed, radius * 0.03 - u.animation * 0.2) - 0.5;
    theta += wobble * mix(0.08, 0.3, u.output_volume);

    var color = vec4f(1.0);
    for (var i = 0; i < 7; i++) {
        let centre = f32(i) * 0.5 * PI + 0.5 * sin(u.time / 20.0 + offset(i));
        let n = tex(vec2f(gmod(centre + u.time * 0.05, 1.0), 0.5));
        let a = 0.5 + n * 0.3;
        let b = n * mix(3.5, 2.3, u.input_volume);
        let dist = min(abs(theta - centre), min(abs(theta + 2.0 * PI - centre), abs(theta - 2.0 * PI - centre)));
        let o = oval(vec2f(dist, radius), a, b, gmod(f32(i), 2.0) > 0.5, 0.6);
        if o.a > 0.0 {
            color = vec4f(mix(color.rgb, o.rgb, o.a), max(color.a, o.a));
        }
    }

    let r1 = ring_at(decomposed, u.time * 0.1, 1.0, 0.3, 5.0, 3.75);
    let r2 = ring_at(decomposed, u.time * 0.1, 0.9, 0.2, 6.0, 5.0);
    let ring1 = sstep(r1 - 0.04, r1 + 0.04, radius + u.input_volume * 0.15) * mix(0.2, 0.6, u.input_volume);
    let ring2 = sstep(r2 - 0.05, r2 + 0.05, radius + u.input_volume * 0.2) * mix(0.15, 0.45, u.input_volume);
    let ring = max(ring1, ring2);
    let screened = 1.0 - (1.0 - color.rgb) * (1.0 - ring);

    // Soften the petals' meeting point so the centre reads as light, not a seam.
    let hub = 1.0 - sstep(0.0, 0.46, radius);
    var lum = mix(screened.r, 0.62, hub * 0.9);
    // Stretch the petals' narrow grey band into the full ramp: depth, not haze.
    lum = clamp(0.5 + (lum - 0.5) * mix(1.9, 2.3, u.small), 0.0, 1.0);
    // A soft key light from the upper left gives the disc a body.
    let key = clamp(0.5 - dot(uv, vec2f(0.45, -0.55)) * 0.5, 0.0, 1.0);

    let c1 = u.color1.rgb;
    let c2 = u.color2.rgb;
    let c4 = mix(c1, vec3f(1.0), 0.15);
    var final_color = ramp(lum, c2 * 0.12, c2 * 0.75, c1, c4);
    final_color *= mix(0.34, 0.98, u.energy) * mix(0.72, 1.18, key);
    let inner = (1.0 - sstep(0.0, mix(0.62, 0.8, u.small), radius)) * u.listen;
    final_color += mix(c1, vec3f(1.0), 0.2) * inner * 0.45;

    // A soft limb so the disc edge never aliases, at any size.
    let limb = 1.0 - sstep(0.93, 1.0, radius);
    let shade = mix(1.0, 0.7, sstep(0.55, 1.0, radius));
    let disc = clamp(final_color * shade, vec3f(0.0), vec3f(1.0));
    return vec4f(disc * limb + ground * (1.0 - limb), 1.0);
}

// Echo, one-tap video feedback (crate::echo's rules; passes::echo draws it). The previous frame zoomed, turned and
// shifted, its hue turned, through the gain (about the pivot past unity) and the soft rail, under the new frame (the
// seed, premultiplied). Two targets: the loop's next frame (half floats) and the drawable.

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

// crate::echo::Echo::uniforms, six vec4s (UNIFORM_FLOATS).
struct U {
    map: vec4f,    // the texel-to-previous map's 2x2 (uv): m00, m01, m10, m11
    shift: vec4f,  // its translation, the gain, the pivot's offset (pivot x (gain - 1) past unity)
    hue0: vec4f,   // the hue turn's rows; hue0.w selects a round display aperture
    hue1: vec4f,
    hue2: vec4f,
    size: vec4f,   // width, height (px), the headroom, how far the echo shows through the seed's dark (0 or 1)
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var seed: texture_2d<f32>;
@group(0) @binding(2) var prev: texture_2d<f32>;
@group(0) @binding(3) var smp: sampler;

// crate::echo::rail: untouched under h/2, then h - h*h/(4x).
fn rail(x: f32, h: f32) -> f32 {
    return select(h - h * h / (4.0 * max(x, 1e-6)), x, x <= 0.5 * h);
}

// crate::echo::inside: a tap seen outside the frame is transparent (fading over the last texel).
fn inside(q: vec2f) -> f32 {
    let px = q * u.size.xy;
    let d = min(min(px.x, u.size.x - px.x), min(px.y, u.size.y - px.y));
    return clamp(d + 0.5, 0.0, 1.0);
}

// crate::echo::Echo::compose past through 0: the seed `s` over the echo `e`, hidden by the seed's brightest channel.
fn seen(s: vec4f, e: vec4f, through: f32) -> vec4f {
    let cover = mix(s.a, max(s.r, max(s.g, s.b)), through);
    let rgb = s.rgb + (1.0 - cover) * e.rgb;
    let a = s.a + (1.0 - s.a) * e.a;
    return vec4f(rgb, min(max(a, max(rgb.r, max(rgb.g, rgb.b))), 1.0));
}

struct Out {
    @location(0) next: vec4f,
    @location(1) shown: vec4f,
};

// crate::echo::Echo::pixel.
@fragment
fn fs_echo(i: FullOut) -> Out {
    let s = textureSampleLevel(seed, smp, i.uv, 0.0);
    let q = vec2f(dot(u.map.xy, i.uv), dot(u.map.zw, i.uv)) + u.shift.xy;
    let p = textureSampleLevel(prev, smp, q, 0.0) * inside(q);
    let g = u.shift.z;
    let off = u.shift.w;
    let h = u.size.z;
    let pa = max(p.a, 0.0);
    let turned = clamp(
        vec3f(dot(u.hue0.xyz, p.rgb), dot(u.hue1.xyz, p.rgb), dot(u.hue2.xyz, p.rgb)),
        vec3f(0.0),
        vec3f(pa),
    );
    let c = max(g * turned - vec3f(off), vec3f(0.0));
    let a = max(g * pa - off, 0.0);
    let e = vec4f(rail(c.r, h), rail(c.g, h), rail(c.b, h), min(rail(a, h), 1.0));
    // The seed hides the echo by its alpha, or (through) by its brightest channel; and then only its bright part
    // enters the loop (crate::echo::Echo::feed, THROUGH_KNEE), its dark part is shown alone.
    let over = s + (1.0 - s.a) * e;
    let through = u.size.w;
    let fed = s * mix(1.0, smoothstep(0.15, 0.4, max(s.r, max(s.g, s.b))), through);
    let out = select(seen(s, e, through), over, through <= 0.0);
    let kept = select(seen(fed, e, through), over, through <= 0.0);
    var o: Out;
    o.next = kept;
    // Feather only the feedback, not the seed or the texture being fed
    // back. Repeated attenuation would eat the rings near the rim.
    var display = 1.0;
    if u.hue0.w > 0.0 {
        let r = length((2.0 * i.uv - 1.0) * u.size.xy) / min(u.size.x, u.size.y);
        display = 1.0 - smoothstep(0.86, 1.0, r);
    }
    o.shown = mix(s, out, display);
    return o;
}

// Positions are device-pixel centers in the padded destination. All three
// textures are private to the picture; no scene or window texture is read.
struct Settings {
    rect: vec4f,
    axis_margin_gain: vec4f,
    ground_center: vec4f,
    weights: vec4f,
    offsets: vec4f,
}
@group(0) @binding(0) var<uniform> u: Settings;
@group(0) @binding(2) var source: texture_2d<f32>;
@group(0) @binding(3) var near_field: texture_2d<f32>;
@group(0) @binding(4) var far_field: texture_2d<f32>;

@vertex fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let st = vec2f(f32(i & 1u), f32(i >> 1u));
    return vec4f(st * 4. - 1., 0., 1.);
}

fn reflect_at(p: vec2f) -> vec2f {
    let span = u.rect.zw - u.rect.xy;
    let edge = clamp(p, u.rect.xy, u.rect.zw);
    let d = abs(p - edge);
    let phase = fract((p - u.rect.xy) / (2. * span)) * 2.;
    let folded = u.rect.zw - abs(phase - 1.) * span;
    return mix(folded, edge, 0.5 * min(d.x, d.y) / max(max(d.x, d.y), 1e-6));
}

fn read_at(tex: texture_2d<f32>, p: vec2i) -> vec4f {
    return textureLoad(tex, clamp(p, vec2i(0), vec2i(textureDimensions(tex)) - 1), 0);
}

@fragment fn prepare(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    var sum = vec4f(0.);
    for (var i = 0; i < 16; i++) {
        let p = floor(pos.xy) * 4. + vec2f(f32(i % 4), f32(i / 4)) + 0.5;
        let texel = read_at(source, vec2i(reflect_at(p) - u.rect.xy));
        // Keep the little registration crosses, rules and pale empty cells
        // from casting a second, brighter outline than the data itself.
        let d = texel.rgb - u.ground_center.rgb;
        let chroma = max(max(d.x, d.y), d.z) - min(min(d.x, d.y), d.z);
        sum += vec4f(d * mix(0.08, 1., smoothstep(0.04, 0.16, chroma)), texel.a);
    }
    return sum / 16.;
}

@fragment fn blur(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(pos.xy);
    var color = read_at(source, p) * u.ground_center.w;
    for (var i = 0; i < 4; i++) {
        let d = vec2i(u.axis_margin_gain.xy * u.offsets[i]);
        color += u.weights[i] * (read_at(source, p - d) + read_at(source, p + d));
    }
    return color;
}

// The blur pairs are deliberately sparse. Reconstruct with a cubic B-spline
// rather than magnifying the gaps between taps into bands beside thin lines.
fn spline(t: f32) -> vec4f {
    let s = 1. - t;
    return vec4f(s*s*s, 4. - 6.*t*t + 3.*t*t*t, 4. - 6.*s*s + 3.*s*s*s, t*t*t) / 6.;
}

fn up(tex: texture_2d<f32>, p: vec2f) -> vec3f {
    let q = p * 0.25 - 0.5;
    let a = vec2i(floor(q)) - vec2i(1);
    let wx = spline(fract(q.x));
    let wy = spline(fract(q.y));
    var light = vec3f(0.);
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            light += read_at(tex, a + vec2i(x, y)).rgb * wx[x] * wy[y];
        }
    }
    return light;
}

@fragment fn composite(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = pos.xy;
    let distance = length(p - clamp(p, u.rect.xy, u.rect.zw));
    if distance == 0. {
        return textureLoad(source, vec2i(p - u.rect.xy), 0);
    }
    let t = saturate(distance / u.axis_margin_gain.z);
    let delta = mix(up(near_field, p), up(far_field, p), smoothstep(0., 0.85, t));
    // A neutral, empty chart casts no light. Preserve the hue and the sign of
    // the reflected marks on paper as well as on a dark well.
    let peak = max(max(abs(delta.x), abs(delta.y)), abs(delta.z));
    let color = saturate(u.ground_center.rgb + delta / max(peak, 0.001));
    let paper = smoothstep(0.45, 0.85, u.ground_center.g);
    // Keep a little of the local silhouette at contact. Across the narrow
    // gutter between two cells the blur alone would join them into a slab.
    let mark = read_at(source, vec2i(reflect_at(p) - u.rect.xy)).rgb - u.ground_center.rgb;
    let chroma = max(max(mark.x, mark.y), mark.z) - min(min(mark.x, mark.y), mark.z);
    let contact = smoothstep(0.03, 0.27, chroma);
    let spill = mix(mix(0.36, 1., contact), 0.54, smoothstep(0., 0.56, t));
    let gain = u.axis_margin_gain.w * mix(0.59, 0.19, paper);
    let alpha = gain * spill * smoothstep(0.004, 0.22, peak) * (1. - smoothstep(0., 0.92, t));
    return vec4f(color * alpha, alpha);
}

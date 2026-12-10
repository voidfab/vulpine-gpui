struct Params {
    seconds: f32,
    number: u32,
    seed: u32,
    pad: u32,
}

@group(0) @binding(0) var<uniform> p: Params;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corners = array(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4(corners[i], 0.0, 1.0);
}

fn phase(i: u32) -> f32 {
    let n = (i * 1664525u + p.seed) ^ (i * 2654435761u);
    return f32((n ^ (n >> 11u)) & 65535u) * (6.283185 / 65536.0);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<u32>(pos.xy);
    // The local motion verifier reads the same ten cells as the test pattern.
    if pixel.y < 32u && pixel.x < 320u {
        let id_bit = f32((p.number >> (pixel.x / 32u)) & 1u);
        return vec4(vec3(id_bit), 1.0);
    }
    let uv = pos.xy / vec2(1280.0, 720.0);
    let t = p.seconds;
    let pulse = 0.80 + 0.20 * cos(t * 3.141593);
    let bg = vec3(0.028, 0.064, 0.11) * (1.0 - 0.45 * length(uv - vec2(0.5)));
    var rgb = bg;
    for (var i = 0u; i < 7u; i++) {
        let lane = f32(i) / 6.0;
        let f = phase(i);
        let center = 0.24 + lane * 0.52
            + 0.12 * sin(uv.x * 6.8 + f + t * (0.70 + lane * 0.35))
            + 0.065 * sin(uv.x * 14.0 - t * 0.8 + f);
        let distance = abs(uv.y - center);
        let width = 0.012 + 0.012 * (0.5 + 0.5 * sin(uv.x * 7.0 + t + f));
        let ribbon = 1.0 - smoothstep(width * 0.42, width, distance);
        let haze = 1.0 - smoothstep(width, width * 3.0, distance);
        let crest = 0.68 + 0.32 * cos(uv.x * 9.0 - t * 2.0 + f);
        let ink = mix(vec3(0.09, 0.72, 0.92), vec3(1.0, 0.36, 0.09), lane);
        rgb += ink * (0.62 * ribbon + 0.11 * haze) * pulse * crest;
    }
    return vec4(clamp(floor(rgb * 24.0 + (f32(bayer(pixel.x, pixel.y, 2u)) + 0.5) / 16.0) / 24.0, vec3(0.0), vec3(1.0)), 1.0);
}

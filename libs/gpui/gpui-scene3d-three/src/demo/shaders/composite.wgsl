// The last pass: a colour split that the snare kicks, the bloom, an ordered dither to five bits, scanlines,
// a vignette, the cut's flash and the ends' fades. `fx` is flash, fade, dither, scanlines.
fn fx_composite(uv: vec2f, px: vec2f, red: vec4f, green: vec4f, blue: vec4f, glow: vec4f, fx: vec4f) -> vec4f {
    var col = vec3f(red.r, green.g, blue.b) + glow.rgb;
    let x = u32(px.x) & 3u;
    let y = u32(px.y) & 3u;
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    let threshold = (m[y * 4u + x] + 0.5) / 16.0;
    let levels = 31.0;
    let stepped = floor(col * levels + threshold) / levels;
    col = mix(col, stepped, fx.z);
    col *= 1.0 - fx.w * 0.14 * step(0.5, fract(px.y * 0.5));
    let c = uv - 0.5;
    col *= 1.0 - 0.9 * dot(c, c) * dot(c, c) * 4.0;
    col += vec3f(0.55, 0.75, 1.0) * fx.x * 0.7;
    col *= fx.y;
    return vec4f(clamp(col, vec3f(0.0), vec3f(1.0)), 1.0);
}

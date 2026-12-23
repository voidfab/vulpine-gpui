// The episode stage's last pass: the scene's linear color tone mapped and encoded, then one of three looks,
// two at a time so a `look:` tag can cross from one to the next. Looks: 0 plain, 1 dither (an ordered Bayer 4x4
// dither to five levels a channel, warmed), 2 ascii (the frame as 5 x 7 glyphs on a dark ground, one a cell, picked by
// the cell's brightness and colored by it). `look` is (from, to, mix, fade); `misc` is (cell px, scale, time, unused).

fn ep_look(uv: vec2f, px: vec2f, color: vec4f, cellcolor: vec4f, look: vec4f, misc: vec4f) -> vec4f {
    let c = ep_tone(color.rgb);
    let cell = ep_tone(cellcolor.rgb);
    let a = ep_pick(look.x, c, cell, px, misc);
    let b = ep_pick(look.y, c, cell, px, misc);
    var out = mix(a, b, look.z);
    let v = uv - 0.5;
    out *= 1.0 - 0.55 * dot(v, v) * dot(v, v) * 4.0;
    out *= look.w;
    return vec4f(clamp(out, vec3f(0.0), vec3f(1.0)), 1.0);
}

// The helpers ep_look calls, after it: wgslFn reads the first declaration and copies the rest verbatim.
fn ep_tone(c: vec3f) -> vec3f {
    // Narkowicz's ACES fit, then the sRGB curve.
    let x = max(c, vec3f(0.0));
    let t = clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
    let lo = t * 12.92;
    let hi = 1.055 * pow(t, vec3f(1.0 / 2.4)) - 0.055;
    return select(hi, lo, t <= vec3f(0.0031308));
}

fn ep_dither(c: vec3f, px: vec2f) -> vec3f {
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    let x = u32(px.x * 0.5) & 3u;
    let y = u32(px.y * 0.5) & 3u;
    let threshold = (m[y * 4u + x] + 0.5) / 16.0 - 0.5;
    let levels = 4.0;
    let warm = c * vec3f(1.04, 0.98, 0.9);
    return clamp(floor(warm * levels + 0.5 + threshold) / levels, vec3f(0.0), vec3f(1.0));
}

fn ep_glyph_row(glyph: u32, row: u32) -> u32 {
    // ' ' '.' ':' '-' '=' '+' '*' '#' '%' '@', seven rows of five bits each, the left pixel the high bit.
    var g = array<u32, 70>(
        0u, 0u, 0u, 0u, 0u, 0u, 0u,
        0u, 0u, 0u, 0u, 0u, 12u, 12u,
        0u, 12u, 12u, 0u, 12u, 12u, 0u,
        0u, 0u, 0u, 31u, 0u, 0u, 0u,
        0u, 0u, 31u, 0u, 31u, 0u, 0u,
        0u, 4u, 4u, 31u, 4u, 4u, 0u,
        0u, 21u, 14u, 31u, 14u, 21u, 0u,
        10u, 10u, 31u, 10u, 31u, 10u, 10u,
        25u, 26u, 2u, 4u, 8u, 11u, 19u,
        14u, 17u, 23u, 21u, 23u, 16u, 14u
    );
    return g[glyph * 7u + row];
}

fn ep_ascii(cell: vec3f, px: vec2f, cell_px: f32, scale: f32) -> vec3f {
    let local = (px - floor(px / cell_px) * cell_px) / scale;
    let luma = dot(cell, vec3f(0.299, 0.587, 0.114));
    let glyph = u32(clamp(floor(pow(luma, 0.8) * 10.0), 0.0, 9.0));
    let gx = i32(floor(local.x)) - 1;
    let gy = i32(floor(local.y)) - 1;
    var on = 0.0;
    if (gx >= 0 && gx < 5 && gy >= 0 && gy < 7) {
        let bits = ep_glyph_row(glyph, u32(gy));
        on = f32((bits >> u32(4 - gx)) & 1u);
    }
    let ground = vec3f(0.02, 0.035, 0.04);
    let ink = clamp(cell * 1.5 + vec3f(0.06, 0.12, 0.1), vec3f(0.0), vec3f(1.0));
    return mix(ground, ink, on);
}

fn ep_pick(look: f32, c: vec3f, cell: vec3f, px: vec2f, misc: vec4f) -> vec3f {
    if (look > 1.5) {
        return ep_ascii(cell, px, misc.x, misc.y);
    }
    if (look > 0.5) {
        return ep_dither(c, px);
    }
    return c;
}

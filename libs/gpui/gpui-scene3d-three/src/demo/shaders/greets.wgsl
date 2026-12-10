// GREETS: a sine scroller in pitch matrix over raster bars and a star field, mirrored in the floor.
fn part_greets(uv: vec2f, tm: vec4f, bt: vec4f, tex: texture_2d<f32>) -> vec4f {
    let t = tm.y;
    let p = fx_p(uv, bt.w);
    var col = FX_NIGHT;
    for (var layer = 0; layer < 3; layer++) {
        let fl = f32(layer);
        let scale = 18.0 + fl * 14.0;
        let sp = vec2f(p.x + t * (0.5 - fl * 0.14), p.y) * scale;
        let sh = fx_hash(floor(sp) + fl * 91.0);
        col += vec3f(0.7, 0.85, 1.0) * step(0.975, sh) * smoothstep(0.4, 0.0, length(fract(sp) - 0.5)) * (0.7 - fl * 0.18);
    }
    for (var i = 0; i < 5; i++) {
        let fi = f32(i);
        let y = 0.72 + 0.16 * sin(t * 1.6 + fi * 0.6);
        let bar = smoothstep(0.07, 0.0, abs(abs(p.y) - y));
        col = mix(col, mix(FX_BLUE, FX_FOX, fi / 4.0) * bar, bar * 0.7);
    }
    let pitch = 0.027;
    let run = FX_GREET_CHARS * 6.0 * pitch + 2.0 * bt.w;
    let scroll = tm.z * run - bt.w;
    let wave = 0.16 * sin(p.x * 2.2 + t * 2.6) + 0.04 * sin(p.x * 5.0 - t * 3.1);
    let top = 0.12 + 4.0 * pitch;
    let q = vec2f(p.x + scroll, p.y - wave);
    let ink = fx_text(tex, q, vec2f(0.0, top), pitch, 6.0, FX_GREET_CHARS);
    let hue = 0.5 + 0.5 * sin(p.x * 1.5 + t * 1.2);
    let face = mix(mix(FX_CYAN, FX_CREAM, hue), FX_FOX, smoothstep(0.6, 1.0, hue));
    col += face * ink * (1.0 + 0.5 * bt.x);
    // the floor's reflection
    let floor_y = top - 8.0 * pitch - 0.34;
    let m = vec2f(p.x + scroll, 2.0 * floor_y - p.y - wave);
    let mirror = fx_text(tex, m, vec2f(0.0, top), pitch, 6.0, FX_GREET_CHARS);
    col += FX_BLUE * mirror * 0.35 * smoothstep(-1.0, floor_y, p.y) * step(p.y, floor_y);
    return vec4f(col, 1.0);
}

// BOOT: a terminal wakes. Dot-matrix lines type on over a breathing lattice and embers.
fn part_boot(uv: vec2f, tm: vec4f, bt: vec4f, tex: texture_2d<f32>) -> vec4f {
    let p = fx_p(uv, bt.w);
    let t = tm.y;
    var col = FX_NIGHT;
    let g = p * 22.0;
    let lattice = smoothstep(0.17, 0.05, length(fract(g) - 0.5));
    let wave = 0.5 + 0.5 * sin(length(p) * 6.0 - t * 2.4);
    col += FX_BLUE * lattice * (0.03 + 0.12 * wave * smoothstep(0.0, 5.0, t));
    col += fx_embers(p, t, bt.w) * smoothstep(0.5, 4.0, t);
    let title = smoothstep(5.76, 6.2, t);
    let pitch = 0.0145;
    let left = -bt.w * 0.84;
    var ink = 0.0;
    var cursor = 0.0;
    for (var line = 0; line < 3; line++) {
        let fl = f32(line);
        let since = t - fl * 1.92 - 0.24;
        let shown = clamp(floor(since * 24.0), 0.0, 24.0);
        let top = 0.72 - fl * 0.19;
        ink += fx_text(tex, p, vec2f(left, top), pitch, 1.0 + fl, shown);
        // the cursor sits after the last typed character of the line being typed
        let typing = step(0.0, since) * step(since, 1.92);
        let cx = left + shown * 6.0 * pitch;
        let inside = step(cx, p.x) * step(p.x, cx + 5.0 * pitch) * step(top - 7.0 * pitch, p.y) * step(p.y, top);
        cursor += inside * typing * step(bt.z, 0.5);
    }
    col += FX_CYAN * (ink * 1.25 + cursor) * (1.0 - 0.8 * title);
    // VOIDFAB PRESENTS dissolves in for the last bar
    let big = 0.021;
    let width = 16.0 * 6.0 * big;
    let cellp = floor(p / big);
    let reveal = step(fx_hash(cellp), (t - 5.76) * 1.4);
    let name = fx_text(tex, p, vec2f(-width * 0.5 + big * 0.5, 0.02), big, 0.0, 16.0);
    col += mix(FX_CREAM, FX_FOX, smoothstep(0.1, -0.1, p.y)) * name * reveal * (1.0 + 0.5 * bt.x);
    return vec4f(col, 1.0);
}

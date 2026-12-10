// END: the title card. The fox in pitch matrix, the name, and what made it.
fn part_end(uv: vec2f, tm: vec4f, bt: vec4f, tex: texture_2d<f32>) -> vec4f {
    let t = tm.y;
    let p = fx_p(uv, bt.w);
    var col = FX_NIGHT;
    let lattice = smoothstep(0.17, 0.05, length(fract(p * 22.0) - 0.5));
    col += FX_BLUE * lattice * (0.05 + 0.05 * sin(length(p) * 5.0 - t * 1.5));
    col += fx_embers(p, t + 20.0, bt.w);
    // the fox, in dots
    let pitch = 0.030;
    let cell = (floor(p / pitch) + 0.5) * pitch;
    let fox = fx_fox((cell - vec2f(0.0, 0.40)) / 0.50, 0.03);
    let disc = smoothstep(0.48, 0.30, length(fract(p / pitch) - 0.5));
    let reveal = step(fx_hash(floor(p / pitch)), t * 0.9);
    col = mix(col, fox.rgb * (1.0 + 0.25 * bt.x), fox.a * disc * reveal);
    // the name
    let big = 0.036;
    let width = 7.0 * 6.0 * big;
    let name = fx_text(tex, p, vec2f(-width * 0.5 + big * 0.5, -0.02), big, 4.0, 7.0);
    col += mix(FX_FOX, FX_CREAM, smoothstep(-0.30, -0.02, p.y)) * name * smoothstep(0.3, 1.0, t) * 1.2;
    let small = 0.0088;
    let w1 = 34.0 * 6.0 * small;
    col += FX_CYAN * fx_text(tex, p, vec2f(-w1 * 0.5, -0.40), small, 5.0, 34.0) * smoothstep(1.0, 1.6, t);
    let w2 = 32.0 * 6.0 * small;
    col += FX_BLUE * 1.6 * fx_text(tex, p, vec2f(-w2 * 0.5, -0.54), small, 7.0, 32.0) * smoothstep(1.4, 2.0, t);
    let w3 = 53.0 * 6.0 * small;
    col += FX_BLUE * 1.6 * fx_text(tex, p, vec2f(-w3 * 0.5, -0.66), small, 8.0, 53.0) * smoothstep(1.8, 2.4, t);
    let w4 = 12.0 * 6.0 * small;
    col += FX_FOX * fx_text(tex, p, vec2f(-w4 * 0.5, -0.82), small, 9.0, 12.0) * smoothstep(2.2, 2.8, t);
    return vec4f(col, 1.0);
}

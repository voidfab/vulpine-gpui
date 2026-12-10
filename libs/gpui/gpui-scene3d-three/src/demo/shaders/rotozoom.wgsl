// ROTOZOOM: a plane of fox heads turned and zoomed over a plasma.
fn part_rotozoom(uv: vec2f, tm: vec4f, bt: vec4f) -> vec4f {
    let t = tm.y;
    let p = fx_p(uv, bt.w);
    var v = sin(p.x * 3.1 + t * 1.3) + sin(p.y * 4.3 - t * 1.7) + sin((p.x + p.y) * 2.7 + t * 0.9);
    v += sin(length(p - vec2f(sin(t * 0.6), cos(t * 0.8)) * 0.7) * 6.0 - t * 2.0);
    v *= 0.25;
    var plasma = mix(FX_NIGHT * 3.0, FX_BLUE * 0.8, smoothstep(-0.6, 0.15, v));
    plasma = mix(plasma, FX_FOX * 0.9, smoothstep(0.3, 0.85, v));
    let zoom = 2.1 + 1.5 * sin(t * 0.8) - 0.3 * bt.x;
    let q = fx_rot(t * 0.55 + sin(t * 0.31) * 1.2) * p * zoom + vec2f(t * 0.4, sin(t * 0.5));
    let id = floor(q);
    let f = (fract(q) - 0.5) * 2.1 - vec2f(0.0, 0.10);
    let flip = step(0.5, fract((id.x + id.y) * 0.5));
    let fox = fx_fox(f, 0.012 * zoom);
    // every other tile is the night fox: the same head in blue
    let night = vec3f(fox.b, fox.g * 0.9 + 0.1, fox.r);
    let head = mix(fox.rgb, night, flip);
    var col = plasma * (0.45 + 0.30 * flip);
    // a drop shadow under each head
    let shade = fx_fox_d(f - vec2f(0.05, -0.06));
    col *= 1.0 - 0.55 * smoothstep(0.05, -0.05, shade);
    col = mix(col, head, fox.a);
    col *= 0.85 + 0.35 * bt.x;
    return vec4f(col, 1.0);
}

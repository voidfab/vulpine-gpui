// TUNNEL: the classic polar tunnel, its wall a lattice of dots that a wave travels down.
fn part_tunnel(uv: vec2f, tm: vec4f, bt: vec4f) -> vec4f {
    let t = tm.y;
    var p = fx_p(uv, bt.w);
    p += vec2f(sin(t * 0.9), cos(t * 0.7)) * 0.24;
    let r = length(p);
    let twist = sin(t * 0.5) * 1.6 * smoothstep(0.3, 0.6, tm.z);
    let z = 0.42 / (r + 0.001) + t * 1.9;
    let a = atan2(p.y, p.x) / FX_TAU + twist * 0.035 * floor(z * 5.0) / 5.0;
    let cells = vec2f(a * 48.0, z * 5.0);
    let id = floor(cells);
    let f = fract(cells) - 0.5;
    let pulse = 0.5 + 0.5 * sin(id.y * 0.7 - t * 6.0 + id.x * 0.2618);
    let size = 0.20 + 0.24 * pulse + 0.10 * bt.x;
    let d = smoothstep(size, size - 0.14, length(f));
    let band = 0.5 + 0.5 * sin(id.x * 0.3927 + id.y * 0.21 + t);
    var col = mix(FX_BLUE, FX_CYAN, band) * d;
    // every eighth ring is fox orange, and it runs toward you
    let ring = step(0.875, fract(id.y / 8.0));
    col = mix(col, FX_FOX * d * 1.5, ring);
    let spark = step(0.965, fx_hash(id + vec2f(0.0, floor(t * 8.0))));
    col += FX_CREAM * spark * d * 0.9;
    let fog = smoothstep(0.03, 0.6, r);
    col *= fog * (0.8 + 0.7 * bt.x);
    col += mix(FX_CYAN, FX_CREAM, 0.4) * 0.035 / (r * r * 6.0 + 0.04);
    return vec4f(col, 1.0);
}

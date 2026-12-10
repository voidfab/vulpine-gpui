// The backdrops behind the three mesh parts. kind 0: a star field with a blue glow (signal);
// 1: a checker floor rotozoomed in perspective (glenz); 2: a slow nebula (constellation).
fn part_backdrop(uv: vec2f, tm: vec4f, bt: vec4f, kind: f32) -> vec4f {
    let t = tm.y;
    let p = fx_p(uv, bt.w);
    var col = FX_NIGHT;
    if (kind < 0.5) {
        let sp = fx_rot(t * 0.03) * p * 34.0;
        let sh = fx_hash(floor(sp));
        col += vec3f(0.7, 0.85, 1.0) * step(0.975, sh) * smoothstep(0.4, 0.0, length(fract(sp) - 0.5)) * (0.4 + 0.4 * sin(t * 2.0 + sh * 30.0));
        col += FX_BLUE * 0.10 / (dot(p, p) * 1.6 + 0.35) * (0.8 + 0.5 * bt.x);
    } else if (kind < 1.5) {
        // floor and ceiling planes
        let y = abs(p.y) + 0.08;
        let plane = fx_rot(t * 0.25) * vec2f(p.x / y, 1.0 / y) + vec2f(0.0, t * 0.9);
        let check = step(0.5, fract((floor(plane.x) + floor(plane.y)) * 0.5));
        let tint = mix(FX_BLUE * 0.35, FX_FOX * 0.30, step(0.0, p.y));
        col = mix(FX_NIGHT, tint * (0.35 + 0.65 * check), smoothstep(0.08, 0.6, y - 0.08));
        col *= 0.7 + 0.5 * bt.x;
    } else {
        let n = fx_fbm(p * 1.3 + vec2f(t * 0.05, -t * 0.03));
        let m = fx_fbm(p * 2.1 - vec2f(t * 0.04, 0.0) + n);
        col += FX_BLUE * 0.20 * smoothstep(0.35, 0.8, n) + FX_FOX * 0.10 * smoothstep(0.5, 0.85, m);
        let sp = p * 40.0;
        let sh = fx_hash(floor(sp));
        col += vec3f(0.8, 0.9, 1.0) * step(0.985, sh) * smoothstep(0.4, 0.0, length(fract(sp) - 0.5)) * 0.6;
    }
    return vec4f(col, 1.0);
}

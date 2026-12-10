// FOXFIRE: the breakdown. A wire landscape under curtains of light; the fox rises in the sky.
fn part_foxfire(uv: vec2f, tm: vec4f, bt: vec4f) -> vec4f {
    let t = tm.y;
    let p = fx_p(uv, bt.w);
    let ro = vec3f(sin(t * 0.1) * 0.5, 1.2 + 0.08 * sin(t * 0.4), t * 1.5);
    let rd = normalize(vec3f(p.x, p.y - 0.10, 1.5));
    let horizon = vec3f(0.02, 0.07, 0.17);
    var col = mix(horizon, vec3f(0.008, 0.012, 0.04), smoothstep(-0.05, 0.6, rd.y));
    let sp = rd.xy / (rd.z + 0.4) * 64.0;
    let sh = fx_hash(floor(sp));
    let star = step(0.982, sh) * smoothstep(0.4, 0.0, length(fract(sp) - 0.5));
    col += vec3f(0.8, 0.9, 1.0) * star * (0.5 + 0.5 * sin(t * 3.0 + sh * 40.0)) * smoothstep(0.0, 0.2, rd.y);
    // the curtains
    var light = vec3f(0.0);
    for (var i = 0; i < 4; i++) {
        let fi = f32(i);
        let h = 3.0 + fi * 1.3;
        let reach = (h - ro.y) / max(rd.y, 0.03);
        let q = ro.xz + rd.xz * reach;
        let n = fx_noise(vec2f(q.x * 0.21 + fi * 3.1, q.y * 0.05 - t * 0.13));
        let curtain = smoothstep(0.11, 0.0, abs(n - 0.5));
        let fall = smoothstep(0.02, 0.25, rd.y) * smoothstep(1.0, 0.3, rd.y);
        let tint = mix(FX_CYAN, FX_FOX, fract(fi * 0.5 + 0.25));
        let rays = 0.6 + 0.4 * sin(q.x * 9.0 + fi * 2.0 + sin(t * 0.7 + q.y * 0.3));
        light += tint * curtain * fall * rays * 0.5;
    }
    let rise = smoothstep(0.0, 0.25, tm.z);
    col += light * rise * (0.7 + 0.5 * bt.x);
    // the fox, as light in the sky, for the last third
    let sky = (p - vec2f(0.0, 0.42)) / 0.42;
    let fd = fx_fox_d(sky);
    let appear = smoothstep(0.62, 0.8, tm.z);
    col += mix(FX_FOX, FX_CREAM, 0.3) * (0.012 / (abs(fd) + 0.012)) * appear * step(0.0, rd.y) * (0.7 + 0.5 * bt.x);
    // the ground
    var d = 0.2;
    var hit = false;
    for (var i = 0; i < 60; i++) {
        let pos = ro + rd * d;
        let lift = smoothstep(0.4, 3.0, abs(pos.x));
        let h = fx_noise(pos.xz * 0.33) * 1.9 * lift + fx_noise(pos.xz * 1.1) * 0.16;
        let gap = pos.y - h;
        if (gap < 0.003 * d) {
            hit = true;
            break;
        }
        d += gap * 0.55 + 0.012;
        if (d > 42.0) {
            break;
        }
    }
    if (hit) {
        let pos = ro + rd * d;
        let g = 0.5 - abs(fract(pos.xz) - 0.5);
        let lw = 0.025 + d * 0.006;
        let line = smoothstep(lw, 0.0, min(g.x, g.y));
        let pulse = 0.5 + 0.5 * sin(pos.z * 0.8 - t * 4.0);
        var ground = vec3f(0.004, 0.008, 0.02);
        ground += mix(FX_BLUE, FX_CYAN, pulse) * line * (0.5 + 0.6 * pulse);
        ground += FX_FOX * line * smoothstep(0.9, 1.0, pulse) * 0.8;
        let fog = 1.0 - exp(-d * 0.075);
        col = mix(ground, horizon + light * 0.25 * rise, fog);
    }
    return vec4f(col, 1.0);
}

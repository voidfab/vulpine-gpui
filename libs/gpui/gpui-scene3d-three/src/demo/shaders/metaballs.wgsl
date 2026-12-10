// METABALLS: five blobs, sphere-traced and chromed.
fn part_metaballs(uv: vec2f, tm: vec4f, bt: vec4f) -> vec4f {
    let t = tm.y;
    let p = fx_p(uv, bt.w);
    let ro = vec3f(0.0, 0.0, -3.4);
    let rd = normalize(vec3f(p, 1.7));
    // the backdrop: turning rays
    let ang = atan2(p.y, p.x);
    let rays = 0.5 + 0.5 * sin(ang * 14.0 + t * 0.9 + sin(length(p) * 3.0 - t));
    var col = mix(FX_NIGHT, FX_BLUE * 0.22, rays * smoothstep(1.9, 0.2, length(p)));
    var d = 1.2;
    var hit = false;
    // nothing lives outside this ball: skip the march for rays that miss it
    let miss = length(cross(rd, -ro)) > 2.45;
    for (var i = 0; i < 36; i++) {
        if (miss) {
            break;
        }
        let gap = mb_field(ro + rd * d, t, bt.x);
        if (gap < 0.004) {
            hit = true;
            break;
        }
        d += gap;
        if (d > 7.0) {
            break;
        }
    }
    if (hit) {
        let pos = ro + rd * d;
        let e = vec2f(0.004, 0.0);
        let n = normalize(vec3f(
            mb_field(pos + e.xyy, t, bt.x) - mb_field(pos - e.xyy, t, bt.x),
            mb_field(pos + e.yxy, t, bt.x) - mb_field(pos - e.yxy, t, bt.x),
            mb_field(pos + e.yyx, t, bt.x) - mb_field(pos - e.yyx, t, bt.x)));
        let r = reflect(rd, n);
        let fres = pow(1.0 - max(dot(n, -rd), 0.0), 3.0);
        // a made-up room to reflect: a cool floor, a warm strip light, a bright window
        var env = mix(FX_NIGHT * 3.0, FX_BLUE * 1.1, smoothstep(-0.7, 0.5, r.y));
        env += FX_FOX * 0.55 * smoothstep(-0.2, -0.9, r.y);
        env += FX_FOX * smoothstep(0.08, 0.0, abs(r.y - 0.25 - 0.2 * sin(r.x * 3.0 + t))) * 1.6;
        env += FX_CREAM * smoothstep(0.93, 0.99, dot(r, normalize(vec3f(0.5, 0.7, -0.5)))) * 2.0;
        let stripes = step(0.5, fract(r.x * 4.0 + r.z * 2.0 + t * 0.3));
        env *= 0.75 + 0.25 * stripes;
        col = env * (0.55 + 0.45 * fres) + FX_CYAN * fres * 0.5;
    }
    return vec4f(col, 1.0);
}

fn mb_field(p: vec3f, t: f32, k: f32) -> f32 {
    var d = 100.0;
    for (var i = 0; i < 5; i++) {
        let fi = f32(i);
        let c = vec3f(sin(t * 0.9 + fi * 1.7) * 1.25, cos(t * 1.1 + fi * 2.3) * 0.7, sin(t * 0.7 + fi * 0.9) * 0.8);
        let s = length(p - c) - (0.44 + 0.07 * sin(fi * 5.0) + 0.10 * k);
        let h = clamp(0.5 + 0.5 * (d - s) / 0.5, 0.0, 1.0);
        d = mix(d, s, h) - 0.5 * h * (1.0 - h);
    }
    return d;
}

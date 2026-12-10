// TWISTER: three twisted bars over raster bars.
fn part_twister(uv: vec2f, tm: vec4f, bt: vec4f) -> vec4f {
    let t = tm.y;
    let p = fx_p(uv, bt.w);
    var col = FX_NIGHT;
    for (var i = 0; i < 7; i++) {
        let fi = f32(i);
        let y = sin(t * 1.1 + fi * 0.5) * 0.8;
        let bar = smoothstep(0.10, 0.0, abs(p.y - y));
        let tint = mix(FX_BLUE, FX_FOX, fi / 6.0);
        col = mix(col, tint * (0.15 + 0.85 * bar * bar), bar * 0.6);
    }
    for (var k = -1; k <= 1; k++) {
        let fk = f32(k);
        let cx = fk * bt.w * 0.56 + sin(t * 0.7 + fk * 2.0 + p.y * 1.5) * 0.10;
        let amp = 1.3 + 1.4 * sin(t * 0.43 + fk);
        let a = t * 1.7 + fk * 1.3 + sin(p.y * 2.2 + t * 1.3 + fk) * amp + bt.x * 0.6;
        let w = 0.21 + 0.03 * sin(p.y * 5.0 + t * 2.0);
        let x = (p.x - cx) / w;
        for (var i = 0; i < 4; i++) {
            let a0 = a + f32(i) * 1.5707963;
            let x0 = sin(a0);
            let x1 = sin(a0 + 1.5707963);
            if (x0 < x1 && x > x0 && x < x1) {
                let light = (x1 - x0) * 0.5;
                let u = (x - x0) / (x1 - x0);
                let stripe = step(0.5, fract(p.y * 5.0 + f32(i) * 0.25 - t * 0.6));
                let cool = mix(FX_BLUE, FX_CYAN, stripe);
                let warm = mix(FX_FOX, FX_CREAM, stripe);
                let base = mix(cool, warm, f32(i % 2));
                let edge = smoothstep(0.0, 0.07, u) * smoothstep(1.0, 0.93, u);
                col = base * (0.18 + 0.95 * light * light) * (0.5 + 0.5 * edge);
            }
        }
    }
    return vec4f(col, 1.0);
}

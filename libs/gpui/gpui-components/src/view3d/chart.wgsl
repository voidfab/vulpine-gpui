
struct FullOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(p.x, 1.0 - p.y);
    return o;
}

struct U {
    a: vec4f,      // picture px (w, h), the wipe 0..1, days or columns
    b: vec4f,      // rows (spectrum flag for plots), the tiles' gap px, the axis bottom and top (°C)
    c: vec4f,      // mode (0 forecast, 1 heatmap, 2 plot), the peak's index (-1 none), px per point, the radius px
    ground: vec4f,
    grid: vec4f,
    ink: vec4f,
    quiet: vec4f,
    cool: vec4f,
    mild: vec4f,
    warm: vec4f,
    empty: vec4f,
    heat: vec4f,   // alpha 4: packed RGB inks in series[0..4].a
    e: vec4f,      // a plot's series, mark (0 bar, 1 line, 2 area, 3 step), stacked, ticks
    f: vec4f,      // the highlighted value (-1 none), the first forecast value (-1 none), the bars' share, threshold
    g: vec4f,      // the band's low and high, whether there is a band, whether there is a threshold
    h: vec4f,      // the plot's insets px: top, bottom; dot pitch and diameter
    mark: vec4f,   // plain ink RGB; focus opacity in alpha
    series: array<vec4f, 6>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> d: array<f32>;

// The band's top and bottom, and the rain strip's, as fractions of the picture's height.
const T: f32 = 0.10;
const B: f32 = 0.70;
const R0: f32 = 0.78;
const R1: f32 = 0.95;

fn line(dist_px: f32, width: f32) -> f32 {
    return 1.0 - smoothstep(width * 0.5, width * 0.5 + 1.0, dist_px);
}

fn days() -> i32 {
    return i32(u.a.w);
}

fn day(i: i32, k: i32) -> f32 {
    let j = clamp(i, 0, days() - 1);
    return d[j * 3 + k];
}

fn catmull(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    return 0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3);
}

fn curve(x: f32, k: i32) -> f32 {
    if (days() < 2) {
        return day(0, k);
    }
    let n = f32(days());
    let s = clamp(x * n - 0.5, 0.0, n - 1.001);
    let i = i32(floor(s));
    return catmull(day(i - 1, k), day(i, k), day(i + 1, k), day(i + 2, k), s - f32(i));
}

fn ty(c: f32) -> f32 {
    return B - (c - u.b.z) / (u.b.w - u.b.z) * (B - T);
}

fn temp_color(c: f32) -> vec3f {
    let x = clamp((c + 10.0) / 46.0, 0.0, 1.0);
    let cold = mix(u.cool.rgb, u.mild.rgb, smoothstep(0.25, 0.55, x));
    return mix(cold, u.warm.rgb, smoothstep(0.55, 0.85, x));
}

fn brackets(p: vec2f) -> f32 {
    // corner ticks around the picture (10 pt arms, 3 pt in)
    let s = u.c.z;
    let lo = vec2f(3.0 * s);
    let hi = u.a.xy - 3.0 * s;
    var a = 0.0;
    for (var i = 0; i < 4; i++) {
        let c = vec2f(select(lo.x, hi.x, (i & 1) == 1), select(lo.y, hi.y, (i & 2) == 2));
        let q = abs(p - c);
        a = max(a, line(q.x, s) * step(q.y, 10.0 * s) + line(q.y, s) * step(q.x, 10.0 * s));
    }
    return min(a, 1.0);
}

fn forecast_px(p: vec2f) -> vec3f {
    let res = u.a.xy;
    let s = u.c.z;
    let uv = p / res;
    let n = f32(days());
    let intro = u.a.z;
    var col = u.ground.rgb;
    // a dashed hairline every five degrees, the frost line when the axis crosses zero
    let per = (B - T) * res.y / (u.b.w - u.b.z);
    if (uv.y > T - 0.03 && uv.y < B + 0.03) {
        let deg = u.b.z + (B - uv.y) / (B - T) * (u.b.w - u.b.z);
        let g = abs(fract(deg / 5.0 + 0.5) - 0.5) * 5.0 * per;
        let dash = step(0.5, fract(p.x / (6.0 * s)));
        col = mix(col, u.grid.rgb, line(g, s) * dash);
        if (u.b.z < 0.0 && u.b.w > 0.0) {
            col = mix(col, u.cool.rgb, line(abs(deg) * per, s) * 0.8);
        }
    }
    // the days' separators, dotted
    if (days() > 1) {
        let sx = abs(fract(uv.x * n + 0.5) - 0.5) / n * res.x;
        let inner = step(0.5 / n, uv.x) * step(uv.x, 1.0 - 0.5 / n);
        col = mix(col, u.grid.rgb, line(sx, s) * step(0.5, fract(p.y / (4.0 * s))) * inner);
    }
    let reveal = 1.0 - smoothstep(intro * 1.04 - 0.04, intro * 1.04, uv.x);
    let hi = curve(uv.x, 0);
    let lo = curve(uv.x, 1);
    let yh = ty(hi);
    let yl = ty(lo);
    if (uv.y > yh && uv.y < yl) {
        let c = u.b.z + (B - uv.y) / (B - T) * (u.b.w - u.b.z);
        let stripes = 0.72 + 0.28 * step(0.5, fract(p.y / (3.0 * s)));
        col = mix(col, temp_color(c), 0.32 * stripes * reveal);
    }
    let dh = abs(uv.y - yh) * res.y;
    let dl = abs(uv.y - yl) * res.y;
    col = mix(col, temp_color(hi), exp(-dh / (9.0 * s)) * 0.22 * reveal);
    col = mix(col, temp_color(lo), exp(-dl / (9.0 * s)) * 0.22 * reveal);
    col = mix(col, temp_color(hi), line(dh, 2.0 * s) * reveal);
    col = mix(col, temp_color(lo), line(dl, 2.0 * s) * reveal);
    // the wipe's leading edge
    let lead = exp(-abs(uv.x - intro) * res.x / (4.0 * s)) * (1.0 - step(1.0, intro));
    col = mix(col, u.ink.rgb, lead * 0.6 * step(T, uv.y) * step(uv.y, B));
    // each day's high and low as a ring
    for (var i = 0; i < days(); i++) {
        let x = (f32(i) + 0.5) / n;
        let show = step(x, intro + 0.0001);
        for (var k = 0; k < 2; k++) {
            let c = day(i, k);
            let r = length((vec2f(uv.x, uv.y) - vec2f(x, ty(c))) * res);
            col = mix(col, temp_color(c), line(abs(r - 4.0 * s), 1.6 * s) * show);
            col = mix(col, u.ground.rgb, (1.0 - smoothstep(2.4 * s, 3.0 * s, r)) * show);
            col = mix(col, u.ink.rgb, (1.0 - smoothstep(1.0 * s, 1.6 * s, r)) * show);
        }
    }
    // the chance of rain: a streaked bar per day under the band
    if (uv.y > R0 - 0.01 && uv.y < R1 + 0.01) {
        let i = i32(floor(uv.x * n));
        let f = fract(uv.x * n);
        let rain = day(i, 2);
        let inside = step(0.22, f) * step(f, 0.78);
        let top = R1 - (R1 - R0) * rain;
        let bar = inside * step(top, uv.y) * step(uv.y, R1) * step(0.001, rain);
        let streak = step(0.45, fract((p.y - p.x * 0.35) / (5.0 * s)));
        let show = step((f32(i) + 0.5) / n, intro + 0.0001);
        col = mix(col, u.cool.rgb, bar * (0.55 + 0.35 * streak) * show);
        col = mix(col, u.grid.rgb, inside * line(abs(uv.y - R1) * res.y, s));
    }
    col = mix(col, u.quiet.rgb, brackets(p) * 0.8);
    return col;
}

// The four card scale colors fit exactly in the unused series alpha lanes.
fn scale_ink(index: i32) -> vec3f {
    let rgb = u32(u.series[index].a);
    return vec3f(vec3u(rgb >> 16u, (rgb >> 8u) & 255u, rgb & 255u)) / 255.0;
}

fn heat_px(p: vec2f) -> vec3f {
    let res = u.a.xy;
    let s = u.c.z;
    let cols = u.a.w;
    let rows = u.b.x;
    let gap = u.b.y;
    var col = u.ground.rgb;
    let cw = (res.x - gap * (cols - 1.0)) / cols;
    let ch = (res.y - gap * (rows - 1.0)) / rows;
    let cx = floor(p.x / (cw + gap));
    let cy = floor(p.y / (ch + gap));
    if (cx < 0.0 || cx >= cols || cy < 0.0 || cy >= rows) {
        return col;
    }
    let local = vec2f(p.x - cx * (cw + gap), p.y - cy * (ch + gap));
    let i = i32(cy) * i32(cols) + i32(cx);
    if (i < 0 || i >= 600) {
        return col;
    }
    let v = d[i];
    let half = vec2f(cw, ch) * 0.5;
    let r = min(u.c.w, min(half.x, half.y));
    let q = abs(local - half) - half + r;
    let sd = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
    let fill = 1.0 - smoothstep(-0.5, 0.5, sd);
    let wave = clamp(u.a.z * 2.2 - (cx / cols + cy / rows * 0.6), 0.0, 1.0);
    var cell = u.empty.rgb;
    if (v > 0.0 && u.heat.a == 4.0) {
        // The card's positive-value bins, including the lower bin on a tie.
        cell = scale_ink(i32(clamp(v, 0.0, 1.0) * 3.999));
    } else if (v > 0.0) {
        cell = mix(u.ground.rgb, u.heat.rgb, 0.28 + 0.72 * clamp(v, 0.0, 1.0));
        // a little light along the tile's top edge
        cell = mix(cell, u.heat.rgb, 0.18 * (1.0 - smoothstep(0.0, ch * 0.45, local.y)));
    }
    let peak = i32(u.c.y) == i;
    if (peak) {
        cell = u.ink.rgb;
    }
    col = mix(col, cell, fill * wave);
    if (peak || (v > 0.85 && u.heat.a != 4.0)) {
        col = mix(col, u.heat.rgb, line(abs(sd), s) * wave * 0.85);
    }
    return col;
}

// ---- a chart.v1 plot: bars, lines, areas, steps ----

fn values() -> i32 {
    return i32(u.a.w);
}

fn plot_series() -> i32 {
    return i32(u.e.x);
}

fn top_at(s: i32, i: i32) -> f32 {
    return d[s * values() + clamp(i, 0, values() - 1)];
}

fn floor_at(s: i32, i: i32) -> f32 {
    return d[(plot_series() + s) * values() + clamp(i, 0, values() - 1)];
}

fn tick_at(k: i32) -> f32 {
    return d[2 * plot_series() * values() + k];
}

// a value's y in px from the picture's top (the plot's unit: 0 its floor, 1 its top)
fn py(y: f32) -> f32 {
    return u.h.x + (1.0 - y) * (u.a.y - u.h.x - u.h.y);
}

// value i's center in px (every mark is slotted, so the words' columns under it line up)
fn cx(i: i32) -> f32 {
    return (f32(i) + 0.5) / u.a.w * u.a.x;
}

fn seg(p: vec2f, a: vec2f, b: vec2f) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let k = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-6), 0.0, 1.0);
    return length(pa - ba * k);
}

// 1 on a dash (4 pt on, 3 off) along `t` px
fn dash(t: f32, s: f32) -> f32 {
    return step(fract(t / (7.0 * s)), 0.57);
}

fn hatch(p: vec2f, s: f32) -> f32 {
    return step(fract((p.x + p.y) / (4.6 * s)), 0.3);
}

fn series_ink(s: i32) -> vec3f {
    return u.series[clamp(s, 0, 5)].rgb;
}

fn series_width(s: i32) -> f32 {
    if (s == 0) {
        return 2.2;
    }
    if (s == 1) {
        return 1.6;
    }
    return 1.4;
}

fn bars_px(p: vec2f, ground: vec3f) -> vec3f {
    let res = u.a.xy;
    let s = u.c.z;
    let n = u.a.w;
    let ns = plot_series();
    var col = ground;
    let i = i32(floor(p.x / res.x * n));
    if (i < 0 || i >= values()) {
        return col;
    }
    let width = u.f.z / n * res.x;
    let left = cx(i) - width * 0.5;
    if (p.x < left || p.x > left + width) {
        return col;
    }
    let stacked = u.e.z > 0.5;
    // Reveal true geometry; cumulative stack floors never float apart.
    let g = clamp(u.a.z * 1.6 - f32(i) / n * 0.6, 0.0, 1.0);
    let show = g * g * (3.0 - 2.0 * g);
    if (show <= 0.0) {
        return col;
    }
    let entry = 4.0 * show * (1.0 - show);
    var first = 0;
    var last = ns;
    var x0 = left;
    var x1 = left + width;
    if (!stacked) {
        let sub = width / f32(ns);
        let k = clamp(i32(floor((p.x - left) / sub)), 0, ns - 1);
        first = k;
        last = k + 1;
        x0 = left + f32(k) * sub;
        x1 = x0 + sub;
    }
    let lit = i32(u.f.x) == i;
    let focus = select(0.0, clamp(u.mark.a, 0.0, 1.0), lit);
    let fc = i32(u.f.y);
    let forecast = fc >= 0 && i >= fc;
    for (var k = first; k < last; k++) {
        let fl = floor_at(k, i);
        let tp = top_at(k, i);
        let ya = py(max(fl, tp));
        let yb = py(min(fl, tp));
        if (yb - ya < 0.25) {
            continue;
        }
        let half = vec2f((x1 - x0) * 0.5 - 0.5 * s, (yb - ya) * 0.5);
        let q = p - vec2f((x0 + x1) * 0.5, (ya + yb) * 0.5);
        // the end away from the floor is rounded (the top of a column; a stack's last segment only)
        let up = tp >= fl;
        let far = select(q.y > 0.0, q.y < 0.0, up);
        let capped = !stacked || k == ns - 1;
        let r = select(0.0, min(u.c.w, min(half.x, half.y)), far && capped);
        let qq = abs(q) - half + r;
        let sd = length(max(qq, vec2f(0.0))) + min(max(qq.x, qq.y), 0.0) - r;
        let fill = 1.0 - smoothstep(-0.5, 0.5, sd);
        if (fill <= 0.0) {
            continue;
        }
        // Signal texture and light stay inside the existing coverage.
        let from_end = select(yb - p.y, p.y - ya, up);
        let from_floor = select(p.y - ya, yb - p.y, up);
        let height = yb - ya;
        let depth = clamp(from_end / max(height, 1.0), 0.0, 1.0);
        let detail = smoothstep(10.0 * s, 24.0 * s, height);
        let bands = 1.0 - smoothstep(0.20, 0.65, fract(max(from_end, 0.0) / (4.0 * s)));
        let body = 0.52 + 0.10 * (1.0 - depth) + 0.025 * bands * detail;
        let end_light = 1.0 - smoothstep(0.0, min(7.0 * s, height), max(from_end, 0.0));
        let floor_light = 1.0 - smoothstep(0.0, min(2.0 * s, height), max(from_floor, 0.0));
        let inside = step(sd, 0.0);
        let rim = (1.0 - smoothstep(0.0, 2.5 * s, max(-sd, 0.0))) * inside;
        let trace = line(abs(sd), 0.8 * s) * inside;
        let emission = 0.28 * end_light + 0.04 * floor_light + 0.10 * rim + 0.12 * entry * end_light;
        let key = 0.12 * mix(1.0, 1.25, focus);
        var cell: vec3f;
        let hatched = forecast || (ns > 1 && (k == 1 || k == 5));
        if (hatched) {
            var hink = select(series_ink(1), u.mark.rgb, forecast || k == 5);
            if (u.b.x > 0.5 && !forecast) {
                hink = spectrum(hink, 1.0 - depth, 1.0 - depth, g);
            }
            // Preserve pitch, phase, duty, hatch ink and mark-coloured outline.
            cell = mix(u.ground.rgb, hink * (body + emission), hatch(p, s) * 0.9);
            cell = mix(cell, u.mark.rgb * 1.10, line(abs(sd), s));
            cell = mix(cell, mix(u.mark.rgb, u.ink.rgb, key) * 1.10, trace * 0.65);
        } else {
            if (ns == 1) {
                cell = mix(u.mark.rgb, series_ink(0), focus);
            } else {
                cell = series_ink(k);
            }
            let ink = cell;
            if (u.b.x > 0.5) {
                let lane = clamp(q.x / max(half.x, 1.0), -1.0, 1.0);
                let rise = 1.0 - depth;
                let sweep = rise * 0.9 + 0.05 * (lane + 1.0);
                let light = spectrum(ink, rise + 0.10 * lane, sweep, g);
                cell = light * (body + emission + 0.12 * focus + 0.07 * bands * detail);
            } else {
                cell = ink * (body + emission);
            }
            cell = mix(cell, mix(ink, u.ink.rgb, key) * 1.10, trace * 0.65);
        }
        col = mix(col, clamp(cell, vec3f(0.0), vec3f(1.0)), fill * show);
    }
    return col;
}

fn lines_px(p: vec2f, ground: vec3f) -> vec3f {
    let res = u.a.xy;
    let s = u.c.z;
    let n = u.a.w;
    let nv = values();
    let ns = plot_series();
    let mark = i32(u.e.y);
    let intro = u.a.z;
    let uv = p / res;
    let fc = i32(u.f.y);
    var col = ground;
    let reveal = 1.0 - smoothstep(intro * 1.04 - 0.04, intro * 1.04, uv.x);
    let k = i32(floor(uv.x * n - 0.5));
    // the last series first, so series 0 lies on top
    for (var back = 0; back < ns; back++) {
        let si = ns - 1 - back;
        var ink = series_ink(si);
        if (u.b.x > 0.5) {
            ink = spectrum(ink, 1.0 - uv.y, uv.x, intro);
        }
        // Signal bands stay inside the exact piecewise top/floor polygon.
        if (mark == 2 && nv > 1 && p.x >= cx(0) && p.x <= cx(nv - 1)) {
            let t = clamp(uv.x * n - 0.5, 0.0, n - 1.0);
            let i = i32(floor(t));
            let j = min(i + 1, nv - 1);
            let fr = t - f32(i);
            let yt = py(mix(top_at(si, i), top_at(si, j), fr));
            let yf = py(mix(floor_at(si, i), floor_at(si, j), fr));
            let lo = min(yt, yf);
            let hi = max(yt, yf);
            if (p.y >= lo && p.y <= hi) {
                let thickness = hi - lo;
                let from_top = abs(p.y - yt);
                let from_floor = abs(p.y - yf);
                let depth = clamp(from_top / max(thickness, 1.0), 0.0, 1.0);
                // Texture follows the supplied top and layer depth, not invented axis ticks.
                let detail = smoothstep(10.0 * s, 24.0 * s, thickness);
                let band_phase = fract(from_top / (4.0 * s));
                let bands = 1.0 - smoothstep(0.20, 0.65, band_phase);
                let contour_phase = fract(depth * 4.0);
                let contour_dist = min(contour_phase, 1.0 - contour_phase) * thickness * 0.25;
                let contours = line(contour_dist, 0.5 * s) * detail;
                let density = 0.15 + 0.10 * (1.0 - depth) + 0.025 * bands * detail;
                if (u.b.x > 0.5) {
                    let layer = spectrum(series_ink(si), 1.0 - depth, uv.x, intro);
                    col = mix(col, layer, (density + 0.12 * (1.0 - depth) + 0.05 * contours) * reveal);
                } else {
                    col = mix(col, ink, density * reveal);
                }
                // Both traces stay inside the layer; the quantitative baseline never moves.
                let top_light = 1.0 - smoothstep(0.0, 7.0 * s, from_top);
                let floor_light = 1.0 - smoothstep(0.0, 2.0 * s, from_floor);
                col += ink * (0.12 * top_light + 0.04 * floor_light + 0.025 * contours) * reveal;
            }
        }
        var solid = 1e9;
        var dashed = 1e9;
        if (mark == 3) {
            // a step holds each value across its slot, with a riser from the one before
            let ks = i32(floor(uv.x * n));
            for (var i = ks - 1; i <= ks + 1; i++) {
                if (i < 0 || i >= nv) {
                    continue;
                }
                let y = py(top_at(si, i));
                let x0 = f32(i) / n * res.x;
                let x1 = f32(i + 1) / n * res.x;
                var dd = seg(p, vec2f(x0, y), vec2f(x1, y));
                if (i > 0) {
                    dd = min(dd, seg(p, vec2f(x0, py(top_at(si, i - 1))), vec2f(x0, y)));
                }
                if (fc >= 0 && i >= fc) {
                    dashed = min(dashed, dd);
                } else {
                    solid = min(solid, dd);
                }
            }
        } else {
            for (var i = k - 1; i <= k + 1; i++) {
                if (i < 0 || i + 1 >= nv) {
                    continue;
                }
                let a = vec2f(cx(i), py(top_at(si, i)));
                let b = vec2f(cx(i + 1), py(top_at(si, i + 1)));
                let dd = seg(p, a, b);
                if (fc >= 0 && i >= fc) {
                    dashed = min(dashed, dd);
                } else {
                    solid = min(solid, dd);
                }
            }
        }
        let w = series_width(si) * s;
        let distance = min(solid, dashed);
        if (distance < w * 0.5 + 8.0 * s) {
            // Optical emission surrounds, but does not widen, the original data core.
            let fringe = max(distance - w * 0.5, 0.0);
            let halo = 1.0 - smoothstep(0.0, 8.0 * s, fringe);
            let near = 1.0 - smoothstep(0.0, 2.5 * s, fringe);
            let cadence = select(dash(p.x, s), 1.0, solid <= dashed);
            let nose = (1.0 - smoothstep(0.0, 10.0 * s, abs(p.x - intro * res.x)))
                * (1.0 - step(1.0, intro));
            col += ink * (0.10 * halo * halo + 0.14 * near + 0.18 * nose * near) * cadence * reveal;
            if (u.b.x > 0.5) {
                col += ink * halo * halo * 0.19 * cadence * reveal;
            }
            let drawn = max(line(solid, w), line(dashed, w) * dash(p.x, s));
            col = mix(col, ink * 1.12, drawn * reveal);
            let filament = line(distance, w * 0.4) * drawn * reveal;
            col = mix(col, mix(ink, u.ink.rgb, 0.20) * 1.10, filament);
        }
        // Sparse actual samples use one nearest-slot lookup per series, not a sample loop.
        if (nv > 1 && nv <= 12 && res.x / n >= 14.0 * s) {
            let sample = clamp(i32(floor(uv.x * n)), 0, nv - 1);
            let delta_x = abs(p.x - cx(sample));
            if ((mark == 3 || sample < nv - 1) && delta_x < 5.0 * s) {
                let anchor = vec2f(cx(sample), py(top_at(si, sample)));
                let delta = abs(p - anchor);
                if (delta.y < 5.0 * s) {
                    let radius = length(delta);
                    let shown = step(anchor.x / res.x, intro + 0.0001);
                    col = mix(col, u.ground.rgb, (1.0 - smoothstep(1.8 * s, 2.4 * s, radius)) * shown);
                    col = mix(col, ink * 1.10, line(abs(radius - 2.8 * s), 1.2 * s) * shown);
                    col = mix(col, u.ink.rgb, (1.0 - smoothstep(0.7 * s, 1.2 * s, radius)) * shown);
                }
            }
        }
        // the last value's dot (a step ends flat)
        if (mark != 3) {
            let lp = vec2f(cx(nv - 1), py(top_at(si, nv - 1)));
            let r = length(p - lp);
            let show = step(lp.x / res.x, intro + 0.0001);
            let rim_light = 1.0 - smoothstep(0.0, 4.0 * s, abs(r - 3.6 * s));
            col += ink * rim_light * 0.12 * show;
            col = mix(col, u.ground.rgb, (1.0 - smoothstep(3.0 * s, 3.6 * s, r)) * show);
            let ring = line(abs(r - 3.6 * s), 1.8 * s) * show;
            col = mix(col, ink * 1.12, ring);
            col = mix(col, u.ink.rgb, (1.0 - smoothstep(1.0 * s, 1.6 * s, r)) * show);
        }
    }
    // the highlighted value: the accent in a ring of the ground (a stack's sum: the last series' top)
    let hi = i32(u.f.x);
    if (hi >= 0) {
        let top_series = select(0, ns - 1, u.e.z > 0.5);
        let hp = vec2f(cx(hi), py(top_at(top_series, hi)));
        let r = length(p - hp);
        let show = step(hp.x / res.x, intro + 0.0001) * clamp(u.mark.a, 0.0, 1.0);
        col = mix(col, u.ground.rgb, (1.0 - smoothstep(7.4 * s, 8.0 * s, r)) * show);
        let focus_mask = (1.0 - smoothstep(4.4 * s, 5.0 * s, r)) * show;
        if (focus_mask > 0.0) {
            // Preserve the existing category/stack-sum focus accent.
            col = mix(col, series_ink(0) * 1.10, focus_mask);
            col = mix(col, u.ink.rgb, (1.0 - smoothstep(1.0 * s, 1.6 * s, r)) * show);
        }
        col = mix(col, series_ink(0), line(abs(r - 6.5 * s), 0.8 * s) * show);
    }
    // the wipe's leading edge
    let lead = exp(-abs(uv.x - intro) * res.x / (4.0 * s)) * (1.0 - step(1.0, intro));
    col = mix(col, u.ink.rgb, lead * 0.5 * step(py(1.0), p.y) * step(p.y, py(0.0)));
    // The common signal stroke is SDR even on a wider-format target.
    return clamp(col, vec3f(0.0), vec3f(1.0));
}

fn plot_px(p: vec2f) -> vec3f {
    let res = u.a.xy;
    let s = u.c.z;
    let n = u.a.w;
    let mark = i32(u.e.y);
    var col = u.ground.rgb;
    // the forecast's zone: hatched from its first value on, behind a dashed edge
    let fc = i32(u.f.y);
    if (fc >= 0) {
        var fx = cx(fc);
        if (mark == 0 || mark == 3) {
            fx = f32(fc) / n * res.x;
        }
        if (p.x >= fx) {
            col = mix(col, u.grid.rgb, hatch(p, s) * 0.6);
        }
        col = mix(col, u.mark.rgb, line(abs(p.x - fx), s) * dash(p.y, s));
    }
    // the band: a tint between two dashed edges
    if (u.g.z > 0.5) {
        let top = py(max(u.g.x, u.g.y));
        let bottom = py(min(u.g.x, u.g.y));
        if (p.y >= top && p.y <= bottom) {
            col = mix(col, u.heat.rgb, 0.12);
        }
        let edges = max(line(abs(p.y - top), s), line(abs(p.y - bottom), s));
        col = mix(col, u.mark.rgb, edges * dash(p.x, s));
    }
    // Sparse dotted slot guides stay subordinate; dense plots gain no invented ticks.
    if (n > 1.0 && n <= 12.0 && p.y >= py(1.0) && p.y <= py(0.0)) {
        let dx = abs(fract(p.x / res.x * n) - 0.5) / n * res.x;
        let dots = step(0.76, fract(p.y / (4.0 * s)));
        col = mix(col, u.grid.rgb, line(dx, 0.6 * s) * dots * 0.18);
    }
    // The supplied outer ticks anchor the field; inner ticks stay finer and quieter.
    for (var k = 0; k < i32(u.e.w); k++) {
        let outer = k == 0 || k == i32(u.e.w) - 1;
        let weight = select(0.62, 0.92, outer);
        col = mix(col, u.grid.rgb, line(abs(p.y - py(tick_at(k))), s) * dash(p.x, s) * weight);
    }
    col = mix(col, u.mark.rgb, line(abs(p.y - py(0.0)), s));
    if (mark == 0) {
        col = bars_px(p, col);
    } else {
        col = lines_px(p, col);
    }
    // the threshold over the marks
    if (u.g.w > 0.5) {
        col = mix(col, u.ink.rgb, line(abs(p.y - py(u.f.w)), s) * dash(p.x, s) * 0.7);
    }
    col = mix(col, u.quiet.rgb, brackets(p) * 0.8);
    return col;
}

fn chart_px(p: vec2f) -> vec3f {
    if (u.c.x < 0.5) {
        return forecast_px(p);
    }
    if (u.c.x < 1.5) {
        return heat_px(p);
    }
    return plot_px(p);
}

@fragment
fn fs_chart(i: FullOut) -> @location(0) vec4f {
    let p = i.pos.xy;
    let pitch = u.h.z;
    if (pitch < 1.0) {
        return vec4f(chart_px(p), 1.0);
    }
    // The dot matrix: the picture at the cell's center, five levels over the ground, a round LED in whole pixels (every
    // cell covers the same ones), a dim LED where the picture is ground, a darker gap between
    let cell = floor(p / pitch);
    let ground = u.ground.rgb;
    let d = chart_px((cell + 0.5) * pitch) - ground;
    let mag = max(d.r, max(d.g, d.b));
    let level = ceil(clamp(mag, 0.0, 1.0) * 5.0 - 0.15) / 5.0;
    let lit = ground + d * (level / max(mag, 1e-4));
    let q = floor(p) + 0.5 - cell * pitch - pitch * 0.5;
    let on = select(0.0, 1.0, length(q) <= u.h.w * 0.5);
    // The card already quantized these LEDs. Re-quantizing the positive
    // channel delta would erase every dark ink on a light ground.
    if (u.heat.a == 4.0) {
        if (u.c.x == 1.0) { return vec4f(ground + d * on, 1.0); }
        let contrast = max(abs(d.r), max(abs(d.g), abs(d.b)));
        let ink = scale_ink(i32(clamp(contrast, 0.0, 1.0) * 3.999));
        return vec4f(mix(ground, ink, on * step(0.02, contrast)), 1.0);
    }
    let dark = mix(ground * 0.55, ground + vec3f(0.035), on);
    return vec4f(select(dark, lit, on > 0.5 && mag > 0.02), 1.0);
}

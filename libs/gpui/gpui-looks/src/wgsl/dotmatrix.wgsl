
struct FullOut {
    @builtin(position) pos: vec4f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    return o;
}

struct Panel {
    a: vec4f,   // origin px (x, y), cols, rows
    b: vec4f,   // pitch px, dot px, first cell, shape (0 round, 1 square, 2 sized)
    lit: vec4f, // lit rgb, snapped (1) or loose (0)
    unlit: vec4f,
};

struct U {
    head: vec4f,   // view px (w, h), boards, glow
    look: vec4f,   // peak, ground rgb
    misc: vec4f,   // encode (1: write sRGB-encoded display values), unused x3
    panels: array<Panel, 24>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> cells: array<f32>;

fn level(p: Panel, c: vec2i) -> f32 {
    let size = vec2i(p.a.zw);
    if (c.x < 0 || c.y < 0 || c.x >= size.x || c.y >= size.y) {
        return 0.0;
    }
    return cells[i32(p.b.z) + c.y * size.x + c.x];
}

// the halo at `local` (px from the board's origin) from the cells around cell `c`: each lit neighbor's light
// falling off with distance in pitches
fn halo(p: Panel, local: vec2f, c: vec2i) -> f32 {
    let pitch = p.b.x;
    var h = 0.0;
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let n = c + vec2i(dx, dy);
            let center = (vec2f(n) + 0.5) * pitch;
            let away = length(local - center) / pitch;
            h += level(p, n) * exp(-away * away * 2.2);
        }
    }
    return h;
}

fn out(col: vec3f) -> vec4f {
    if (u.misc.x > 0.5) {
        let c = clamp(col, vec3f(0.0), vec3f(1.0));
        let lo = c * 12.92;
        let hi = 1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055;
        return vec4f(select(hi, lo, c <= vec3f(0.0031308)), 1.0);
    }
    return vec4f(col, 1.0);
}

fn glow_of(p: Panel, h: f32) -> vec3f {
    return p.lit.rgb * u.look.x * u.head.w * 0.22 * h;
}

@fragment
fn fs_dots(i: FullOut) -> @location(0) vec4f {
    let px = i.pos.xy;
    var col = u.look.yzw;
    let boards = i32(u.head.z);
    // the board this pixel is on draws its dot and its halo
    for (var k = 0; k < boards; k++) {
        let p = u.panels[k];
        let pitch = p.b.x;
        let local = px - p.a.xy;
        let size = p.a.zw * pitch;
        if (local.x < 0.0 || local.y < 0.0 || local.x >= size.x || local.y >= size.y) {
            continue;
        }
        let cf = floor(local / pitch);
        let c = vec2i(cf);
        // where this pixel sits in its cell, from the cell's center: whole pixels when snapped (every cell the same)
        var q = local - cf * pitch - pitch * 0.5;
        let snapped = p.lit.w > 0.5;
        if (snapped) {
            q = (floor(px) + 0.5) - p.a.xy - cf * pitch - pitch * 0.5;
        }
        let lv = level(p, c);
        var r = p.b.y * 0.5;
        var on = lv;
        if (p.b.w > 1.5) {
            r = r * sqrt(lv);
            on = select(0.0, 1.0, lv > 0.0);
        }
        var d = length(q);
        if (p.b.w > 0.5 && p.b.w < 1.5) {
            d = max(abs(q.x), abs(q.y));
        }
        var mask = 1.0 - smoothstep(r - 0.5, r + 0.5, d);
        if (snapped) {
            mask = select(0.0, 1.0, d <= r);
        }
        if (p.b.w > 1.5) {
            // a sized dot's empty cell still shows a pin of dark LED
            let pin = select(0.0, 1.0, length(q) <= max(p.b.y * 0.12, 0.5));
            col = mix(col, p.unlit.rgb, pin * (1.0 - on));
        } else {
            col = mix(col, p.unlit.rgb, mask);
        }
        col = mix(col, p.lit.rgb * u.look.x, mask * on);
        if (u.head.w > 0.0) {
            col += glow_of(p, halo(p, local, c)) * (1.0 - mask * on);
        }
        return out(col);
    }
    // between boards: the halo of a board's edge cells, a pitch past it
    if (u.head.w > 0.0) {
        for (var k = 0; k < boards; k++) {
            let p = u.panels[k];
            let pitch = p.b.x;
            let local = px - p.a.xy;
            let size = p.a.zw * pitch;
            if (local.x < -pitch || local.y < -pitch || local.x >= size.x + pitch || local.y >= size.y + pitch) {
                continue;
            }
            col += glow_of(p, halo(p, local, vec2i(floor(local / pitch))));
        }
    }
    return out(col);
}

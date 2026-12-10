// Real text in a cell grid, one instanced quad a cell (passes::cells). Each instance is 8 bytes
// (passes::cells::instance): the glyph's atlas slot and its lines, the ink, the cell's light and its fill. The atlas is
// a 2D array of glyph cells, 32 a layer, read texel for texel (the cells are whole device pixels). After beamterm's
// cell.vert / cell.frag (MIT, Copyright (c) 2025 Adrian Papari): the packed words unpacked per cell, the slot's layer
// and row in the array; the light, the fill and the reveal's front are this grid's.

struct U {
    view: vec4f,   // view px (w, h), cell px (w, h)
    grid: vec4f,   // origin px (x, y), cols, encode (1: write sRGB-encoded display values)
    ground: vec4f, // the ground, linear rgb
    front: vec4f,  // the reveal's front, linear rgb, and its strength
    lines: vec4f,  // underline top and thickness, strikethrough top and thickness, px in the cell
    misc: vec4f,   // a front's light past 1 brightens the ink by this much a unit
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var atlas: texture_2d_array<f32>;

struct CellOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) w0: u32,
    @location(2) @interpolate(flat) w1: u32,
};

@vertex
fn vs_cell(
    @builtin(vertex_index) vi: u32,
    @builtin(instance_index) ii: u32,
    @location(0) data: vec2<u32>,
) -> CellOut {
    // two triangles: (0,0) (1,0) (0,1) / (0,1) (1,0) (1,1)
    let corner = vec2f(
        select(0.0, 1.0, vi == 1u || vi == 4u || vi == 5u),
        select(0.0, 1.0, vi == 2u || vi == 3u || vi == 5u),
    );
    let cols = max(u32(u.grid.z), 1u);
    let cell = vec2f(f32(ii % cols), f32(ii / cols));
    let px = u.grid.xy + (cell + corner) * u.view.zw;
    var o: CellOut;
    o.pos = vec4f(px.x / u.view.x * 2.0 - 1.0, 1.0 - px.y / u.view.y * 2.0, 0.0, 1.0);
    o.uv = corner * u.view.zw;
    o.w0 = data.x;
    o.w1 = data.y;
    return o;
}

fn decode(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

fn encode(c: vec3f) -> vec3f {
    let x = clamp(c, vec3f(0.0), vec3f(1.0));
    return select(1.055 * pow(x, vec3f(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3f(0.0031308));
}

@fragment
fn fs_cell(v: CellOut) -> @location(0) vec4f {
    let slot = v.w0 & 0x1fffu;
    let cell = vec2i(u.view.zw);
    let p = clamp(vec2i(floor(v.uv)), vec2i(0), cell - vec2i(1));
    let row = i32(slot % 32u) * cell.y;
    var cov = textureLoad(atlas, vec2i(p.x, row + p.y), i32(slot / 32u), 0).r;
    let y = f32(p.y);
    if (((v.w0 >> 13u) & 1u) == 1u && y >= u.lines.x && y < u.lines.x + u.lines.y) {
        cov = 1.0;
    }
    if (((v.w0 >> 14u) & 1u) == 1u && y >= u.lines.z && y < u.lines.z + u.lines.w) {
        cov = 1.0;
    }
    let ink = decode(vec3f(f32((v.w0 >> 16u) & 255u), f32((v.w0 >> 24u) & 255u), f32(v.w1 & 255u)) / 255.0);
    let light = f32((v.w1 >> 8u) & 255u) / 128.0;
    let a = min(light, 1.0);
    let over = max(light - 1.0, 0.0);
    var base = u.ground.rgb;
    let fill = v.w1 >> 16u;
    if (fill != 0u) {
        let f = vec3f(f32((fill >> 11u) & 31u) / 31.0, f32((fill >> 5u) & 63u) / 63.0, f32(fill & 31u) / 31.0);
        base = mix(base, decode(f), a);
    }
    // a cell part-way through its reveal glows behind its glyph: the front a reveal crosses the grid with
    let front = (4.0 * a * (1.0 - a) + over) * u.front.w;
    var c = mix(base, ink * (1.0 + over * u.misc.x), cov * a);
    c = c + u.front.rgb * front * (1.0 - cov * a);
    if (u.grid.w > 0.5) {
        c = encode(c);
    }
    return vec4f(c, 1.0);
}

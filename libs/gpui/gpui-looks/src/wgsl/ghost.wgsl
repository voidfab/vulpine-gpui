// Phosphor ghosting (crate::ghost's rule; passes::ghost draws it). The new frame (the seed, premultiplied) over the
// last shown frame faded by the persistence for the time that passed: per channel the larger. Two targets: the
// history's next frame (half floats, so the fade keeps its low bits) and the drawable.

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

// x: what is kept of the last frame this frame (crate::ghost::Ghost::fade); yzw unused.
struct U {
    fade: vec4f,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var seed: texture_2d<f32>;
@group(0) @binding(2) var prev: texture_2d<f32>;

struct Out {
    @location(0) next: vec4f,
    @location(1) shown: vec4f,
};

// crate::ghost::Ghost::pixel.
@fragment
fn fs_ghost(i: FullOut) -> Out {
    let at = vec2i(i.pos.xy);
    let s = textureLoad(seed, at, 0);
    let p = clamp(textureLoad(prev, at, 0), vec4f(0.0), vec4f(1.0));
    let shown = max(s, p * u.fade.x);
    var o: Out;
    o.next = shown;
    o.shown = shown;
    return o;
}

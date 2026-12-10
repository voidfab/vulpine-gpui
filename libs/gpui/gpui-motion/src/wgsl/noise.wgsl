// vulpine-gpui-motion's integer hash (first written for vulpine-gpui-orb-styles' prelude.wgsl):
// the one noise hash of the libraries' and the apps' WGSL. It binds nothing and declares functions
// only; a host puts it before its own shader (`vulpine_gpui_motion::wgsl::NOISE`), and WGSL reads module-scope
// declarations in any order. `vulpine_gpui_orb_styles::hash` is its CPU twin, held to this text and read back from the
// GPU bit for bit (hash_tests).
//
// The noise hash on u32 ops alone. orbkit's was a sin hash (the fraction of a large multiple of the sine of a dot
// product), and the GPU's sin is not the same function on every Mac (an M2 Max and an M4 rendered different
// noise at every argument), so a picture measured on one Mac was not the picture on another. This is PCG's output
// permutation (Jarzynski and Olano, "Hash Functions for GPU Rendering", JCGT 2020) over each coordinate's word: the
// float snapped to 1/4096 (a power of two, so the product is exact and a fused multiply-add gives the same word) and
// read as its bits. Integer ops are exact on every GPU, the CPU and the browser, so one input gives one set of bits
// everywhere.
fn pcg(v: u32) -> u32 {
    let s = v * 747796405u + 2891336453u;
    let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
    return (w >> 22u) ^ w;
}

fn hash_word(x: f32) -> u32 {
    return bitcast<u32>(floor(x * 4096.0 + 0.5));
}

// The top 24 bits of a hash as a float in [0, 1), exactly.
fn hash_unit(h: u32) -> f32 {
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

fn hash_u2(p: vec2f) -> u32 {
    return pcg(hash_word(p.x) + pcg(hash_word(p.y)));
}

fn hash(p: vec2f) -> f32 {
    return hash_unit(hash_u2(p));
}

fn hash1(x: f32) -> f32 {
    return hash_unit(pcg(hash_word(x)));
}

fn hash3(p: vec3f) -> f32 {
    return hash_unit(pcg(hash_word(p.x) + pcg(hash_word(p.y) + pcg(hash_word(p.z)))));
}

fn hash22(p: vec2f) -> vec2f {
    let h = hash_u2(p);
    return vec2f(hash_unit(h), hash_unit(pcg(h)));
}

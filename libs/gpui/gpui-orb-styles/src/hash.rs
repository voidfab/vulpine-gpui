//! The orbs' noise hash on the CPU: the twin of vulpine-gpui-motion's `pcg`, `hash`, `hash1`, `hash3` and `hash22` (its
//! noise.wgsl, every library's one integer hash) and of the prelude's `noise` (src/prelude.wgsl), one definition on u32
//! ops alone.
//!
//! orbkit's hash was GLSL's `fract(sin(dot(p, (127.1, 311.7))) * 43758.5453)`, and the GPU's `sin` is not the same
//! function on every Mac (an M2 Max and an M4 drew different noise at every argument), so a picture measured
//! on one Mac was not the picture on the other. This hash is PCG's output permutation (Jarzynski and Olano, "Hash
//! Functions for GPU Rendering", JCGT 2020) over each coordinate's word: the float snapped to 1/4096 and read as its
//! bits. The snap's factor is a power of two, so the product is exact and a fused multiply-add gives the same word;
//! integer ops are exact on every GPU, the CPU and the browser, so the same input gives the same bits everywhere.
//! `hash_tests` holds noise.wgsl's text to these constants, pins values, and reads the GPU's hash back against this one
//! bit for bit.

/// PCG's LCG step: `state * PCG_MUL + PCG_INC`.
pub const PCG_MUL: u32 = 747_796_405;
pub const PCG_INC: u32 = 2_891_336_453;
/// PCG's RXS-M-XS output multiplier.
pub const PCG_OUT: u32 = 277_803_737;
/// A coordinate is snapped to 1/SNAP before its bits are hashed (a power of two: the snap is exact).
pub const SNAP: f32 = 4096.0;

/// PCG's permutation of one word (`pcg` in vulpine-gpui-motion's noise.wgsl).
pub fn pcg(v: u32) -> u32 {
    let s = v.wrapping_mul(PCG_MUL).wrapping_add(PCG_INC);
    let w = ((s >> ((s >> 28) + 4)) ^ s).wrapping_mul(PCG_OUT);
    (w >> 22) ^ w
}

/// A coordinate as the word the hash reads (`hash_word`): snapped to 1/4096, its bits.
pub fn word(x: f32) -> u32 {
    (x * SNAP + 0.5).floor().to_bits()
}

/// The top 24 bits of a hash as a float in [0, 1), exactly (`hash_unit`).
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// The 2D hash's word (`hash_u2`).
pub fn hash_u2(p: [f32; 2]) -> u32 {
    pcg(word(p[0]).wrapping_add(pcg(word(p[1]))))
}

/// `hash(p)`: a cell's value in [0, 1).
pub fn hash(p: [f32; 2]) -> f32 {
    unit(hash_u2(p))
}

/// `hash1(x)`.
pub fn hash1(x: f32) -> f32 {
    unit(pcg(word(x)))
}

/// `hash3(p)`.
pub fn hash3(p: [f32; 3]) -> f32 {
    unit(pcg(
        word(p[0]).wrapping_add(pcg(word(p[1]).wrapping_add(pcg(word(p[2])))))
    ))
}

/// `hash22(p)`: two values in [0, 1) from one cell.
pub fn hash22(p: [f32; 2]) -> [f32; 2] {
    let h = hash_u2(p);
    [unit(h), unit(pcg(h))]
}

/// WGSL's `mix`: `a * (1 - t) + b * t`.
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

/// The prelude's value noise (`noise`): the four cells' hashes, smoothstepped.
pub fn noise(p: [f32; 2]) -> f32 {
    let i = [p[0].floor(), p[1].floor()];
    let f = [p[0] - i[0], p[1] - i[1]];
    let w = [
        f[0] * f[0] * (3.0 - 2.0 * f[0]),
        f[1] * f[1] * (3.0 - 2.0 * f[1]),
    ];
    let at = |dx: f32, dy: f32| hash([i[0] + dx, i[1] + dy]);
    mix(
        mix(at(0.0, 0.0), at(1.0, 0.0), w[0]),
        mix(at(0.0, 1.0), at(1.0, 1.0), w[0]),
        w[1],
    )
}

// The luminance mip pyramid in one dispatch: vulpine_gpui_looks::passes::spd's kernel. Each workgroup of 256 reduces a
// 64 x 64 tile of the picture's log2 luminance to levels 1..6 through workgroup memory; the last workgroup to finish (a
// global atomic counter) reduces the tiles' means (level 6, up to 64 x 64) to levels 7..12. The CPU twin is
// vulpine_gpui_looks::exposure::pyramid.
//
// After webgpu-spd (src/index.ts:156-260, 542-590; Copyright (c) 2024 Lukas Herzberger, MIT), the WebGPU port of the
// FidelityFX SDK's single pass downsampler (Copyright (C) 2023 Advanced Micro Devices, Inc., MIT); both notices are in
// libs/gpui/gpui-looks/LICENSE-webgpu-spd. Kept: a 64 x 64 tile per 256-wide workgroup reduced level by level in
// workgroup memory, the global counter whose last workgroup carries on (and resets it for the next dispatch). Written
// fresh for one channel: the levels go to one storage buffer (no storage textures), the tiles' means and weights to an
// atomic buffer the last workgroup reads, no subgroup path. review: every value carries a weight (its real pixel
// count), so a partial tile at the picture's edge, a pixel past the edge and a NaN pixel weigh what they hold (nothing
// for the last two); every cell is the mean of the real, finite pixels it covers.
//
// The above copyright notices and these permission notices shall be included in all copies or substantial portions of
// the Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND (the full MIT text is in the notice file).

const MIN_LOG2: f32 = -12.0;

struct Meta {
    // the picture's size, pixels
    size: vec2<u32>,
    // the tiles across and down (level 6's size)
    groups: vec2<u32>,
    // the levels past the picture (the last is 1 x 1), whether the picture is linear light
    levels: u32,
    linear: u32,
    _pad: vec2<u32>,
    // level m (1..=12) at mips[m]: its offset in pyr, its width, its height
    mips: array<vec4<u32>, 13>,
}

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<uniform> spd_meta: Meta;
@group(0) @binding(2) var<storage, read_write> pyr: array<f32>;
// tile i's mean at 2i and its weight at 2i + 1, as bits
@group(0) @binding(3) var<storage, read_write> mid: array<atomic<u32>>;
@group(0) @binding(4) var<storage, read_write> counter: atomic<u32>;

// (value, weight) pairs
var<workgroup> wa: array<vec2<f32>, 1024>;
var<workgroup> wb: array<vec2<f32>, 256>;
var<workgroup> last: u32;

// not NaN and not infinite, read from the bits (a fast-math compiler may fold a NaN compare away)
fn finite(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7f800000u) != 0x7f800000u;
}

// sRGB's transfer decoded, signed (extended sRGB keeps its sign); exposure::decode
fn decode(c: f32) -> f32 {
    let a = abs(c);
    var l = a / 12.92;
    if a > 0.04045 {
        l = pow((a + 0.055) / 1.055, 2.4);
    }
    return select(l, -l, c < 0.0);
}

// a pixel's log2 luminance and weight: past the picture, or not finite, it weighs nothing; exposure::log_lum
fn log_lum(p: vec2<u32>) -> vec2<f32> {
    if p.x >= spd_meta.size.x || p.y >= spd_meta.size.y {
        return vec2<f32>(0.0, 0.0);
    }
    var c = textureLoad(src, vec2<i32>(p), 0).rgb;
    if spd_meta.linear == 0u {
        c = vec3<f32>(decode(c.r), decode(c.g), decode(c.b));
    }
    let l = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    if !finite(l) {
        return vec2<f32>(0.0, 0.0);
    }
    return vec2<f32>(log2(max(l, exp2(MIN_LOG2))), 1.0);
}

// the reduction's source: the picture (stage 0) or the tiles' means and weights (stage 1); past either, no weight
fn fetch(stage: u32, p: vec2<u32>) -> vec2<f32> {
    if stage == 0u {
        return log_lum(p);
    }
    if p.x >= spd_meta.groups.x || p.y >= spd_meta.groups.y {
        return vec2<f32>(0.0, 0.0);
    }
    let i = 2u * (p.y * spd_meta.groups.x + p.x);
    return vec2<f32>(bitcast<f32>(atomicLoad(&mid[i])), bitcast<f32>(atomicLoad(&mid[i + 1u])));
}

// level m's value at p, where it falls inside the level
fn put(m: u32, p: vec2<u32>, v: f32) {
    if m > spd_meta.levels {
        return;
    }
    let e = spd_meta.mips[m];
    if p.x < e.y && p.y < e.z {
        pyr[e.x + p.y * e.y + p.x] = v;
    }
}

// four pairs merged in the order the CPU twin sums them, (0,0), (1,0), (0,1), (1,1): the weighted mean and the
// weights' sum; no weight is MIN_LOG2 weighing nothing (exposure::merge4)
fn merge4(a: vec2<f32>, b: vec2<f32>, c: vec2<f32>, d: vec2<f32>) -> vec2<f32> {
    let w = a.y + b.y + c.y + d.y;
    if w <= 0.0 {
        return vec2<f32>(MIN_LOG2, 0.0);
    }
    return vec2<f32>((a.x * a.y + b.x * b.y + c.x * c.y + d.x * d.y) / w, w);
}

// a 2 x 2 block of a square of side w in workgroup memory a (wa) or b (wb)
fn quad_a(p: vec2<u32>, w: u32) -> vec2<f32> {
    let s = 2u * p;
    return merge4(wa[s.y * w + s.x], wa[s.y * w + s.x + 1u], wa[(s.y + 1u) * w + s.x], wa[(s.y + 1u) * w + s.x + 1u]);
}

fn quad_b(p: vec2<u32>, w: u32) -> vec2<f32> {
    let s = 2u * p;
    return merge4(wb[s.y * w + s.x], wb[s.y * w + s.x + 1u], wb[(s.y + 1u) * w + s.x], wb[(s.y + 1u) * w + s.x + 1u]);
}

// one tile reduced to one value: levels base+1 (32 x 32) to base+6 (1 x 1)
fn reduce_tile(stage: u32, tile: vec2<u32>, i: u32) {
    let base = stage * 6u;
    let o = tile * 64u;
    for (var k = 0u; k < 4u; k++) {
        let n = i + 256u * k;
        let p = vec2<u32>(n % 32u, n / 32u);
        let s = o + 2u * p;
        let v = merge4(
            fetch(stage, s),
            fetch(stage, s + vec2<u32>(1u, 0u)),
            fetch(stage, s + vec2<u32>(0u, 1u)),
            fetch(stage, s + vec2<u32>(1u, 1u)),
        );
        wa[n] = v;
        put(base + 1u, tile * 32u + p, v.x);
    }
    workgroupBarrier();
    {
        let p = vec2<u32>(i % 16u, i / 16u);
        let v = quad_a(p, 32u);
        wb[i] = v;
        put(base + 2u, tile * 16u + p, v.x);
    }
    workgroupBarrier();
    if i < 64u {
        let p = vec2<u32>(i % 8u, i / 8u);
        let v = quad_b(p, 16u);
        wa[i] = v;
        put(base + 3u, tile * 8u + p, v.x);
    }
    workgroupBarrier();
    if i < 16u {
        let p = vec2<u32>(i % 4u, i / 4u);
        let v = quad_a(p, 8u);
        wb[i] = v;
        put(base + 4u, tile * 4u + p, v.x);
    }
    workgroupBarrier();
    if i < 4u {
        let p = vec2<u32>(i % 2u, i / 2u);
        let v = quad_b(p, 4u);
        wa[i] = v;
        put(base + 5u, tile * 2u + p, v.x);
    }
    workgroupBarrier();
    if i == 0u {
        let v = merge4(wa[0], wa[1], wa[2], wa[3]);
        put(base + 6u, tile, v.x);
        if stage == 0u {
            let at = 2u * (tile.y * spd_meta.groups.x + tile.x);
            atomicStore(&mid[at], bitcast<u32>(v.x));
            atomicStore(&mid[at + 1u], bitcast<u32>(v.y));
        }
    }
}

@compute @workgroup_size(256, 1, 1)
fn downsample(@builtin(local_invocation_index) i: u32, @builtin(workgroup_id) wg: vec3<u32>) {
    reduce_tile(0u, wg.xy, i);
    if spd_meta.levels <= 6u {
        return;
    }
    // The last workgroup to get here reduces the tiles' means; it resets the counter for the next dispatch. The WGSL
    // memory model gives relaxed atomics no release/acquire across workgroups, so the tiles' values reach the last
    // workgroup as webgpu-spd's do: each is stored atomically before its workgroup's storageBarrier and counter add, and
    // read atomically after the last one's. That holds on Metal (the passes' one target); spd_tests'
    // many_tiles_agree_run_after_run is the check.
    storageBarrier();
    if i == 0u {
        last = atomicAdd(&counter, 1u);
    }
    let n = workgroupUniformLoad(&last);
    if n != spd_meta.groups.x * spd_meta.groups.y - 1u {
        return;
    }
    if i == 0u {
        atomicStore(&counter, 0u);
    }
    storageBarrier();
    reduce_tile(1u, vec2<u32>(0u), i);
}

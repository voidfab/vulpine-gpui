// passes::glow::Strands: a bundle of soft strands, each a ribbon down a wave across the drawable, summed One/One into
// the glow's accumulate target: the many-line look the resolve is judged on. Written here (no upstream). One instance
// per strand, six vertices per segment; across the ribbon a Gaussian of sigma a third of its half-width. Premultiplied
// light in rgb, coverage in a.

const SEGMENTS: u32 = 96u;
const TAU: f32 = 6.2831853;

struct Bundle {
    // rgb: the strands' colour, a: each strand's light at its core.
    color: vec4f,
    // x: the centre line (0 top, 1 bottom), y: the wave's height (of the drawable's), z: the phase spread (turns),
    // w: the waves across.
    shape: vec4f,
    // x, y: the drawable in px, z: the ribbon's half-width in px, w: the seed.
    res: vec4f,
};
@group(0) @binding(0) var<uniform> b: Bundle;

// The prelude-free integer hash (PCG), 0..1.
fn strand_hash(n: u32) -> f32 {
    var x = n * 747796405u + 2891336453u;
    x = ((x >> ((x >> 28u) + 4u)) ^ x) * 277803737u;
    x = (x >> 22u) ^ x;
    return f32(x) / 4294967295.0;
}

// Strand i at t (0 left, 1 right), in px.
fn strand_at(t: f32, i: u32) -> vec2f {
    let seed = u32(b.res.w);
    let ph = (strand_hash(i * 2u + seed) - 0.5) * b.shape.z;
    let off = (strand_hash(i * 2u + 1u + seed) - 0.5) * b.shape.z * 0.18;
    let swell = 0.65 + 0.35 * sin(TAU * (0.5 * t + 0.3 * ph));
    let y = b.shape.x + off + b.shape.y * swell * sin(TAU * (b.shape.w * t + ph));
    return vec2f(b.res.x * (0.03 + 0.94 * t), b.res.y * y);
}

struct StrandOut {
    @builtin(position) pos: vec4f,
    @location(0) across: f32,
};

@vertex
fn vs_strand(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> StrandOut {
    var along = array<f32, 6>(0.0, 1.0, 0.0, 0.0, 1.0, 1.0);
    var side = array<f32, 6>(-1.0, -1.0, 1.0, 1.0, -1.0, 1.0);
    let corner = vi % 6u;
    let step = 1.0 / f32(SEGMENTS);
    let t = (f32(vi / 6u) + along[corner]) * step;
    let p = strand_at(t, ii);
    let ahead = strand_at(min(t + 0.5 * step, 1.0), ii) - strand_at(max(t - 0.5 * step, 0.0), ii);
    let tangent = ahead / max(length(ahead), 1e-6);
    let q = p + vec2f(-tangent.y, tangent.x) * side[corner] * b.res.z;
    var o: StrandOut;
    o.pos = vec4f(q.x / b.res.x * 2.0 - 1.0, 1.0 - q.y / b.res.y * 2.0, 0.0, 1.0);
    o.across = side[corner] * 3.0;
    return o;
}

@fragment
fn fs_strand(i: StrandOut) -> @location(0) vec4f {
    let g = exp(-0.5 * i.across * i.across) * b.color.a;
    return vec4f(b.color.rgb * g, g);
}

// The strand looks' tone: the summed strands resolved by the hue-kept glow (vulpine_gpui_looks::glow's glow_hue, put
// before this source), encoded for the drawable and laid premultiplied over the ground.

@group(0) @binding(1) var sums: texture_2d<f32>;
@group(0) @binding(2) var smp: sampler;

struct FullOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let q = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(q * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(q.x, 1.0 - q.y);
    return o;
}

fn encode(c: vec3f) -> vec3f {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3f(0.0)), vec3f(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3f(0.0031308));
}

@fragment
fn fs_tone(i: FullOut) -> @location(0) vec4f {
    let t = textureSampleLevel(sums, smp, i.uv, 0.0).rgb;
    let lin = glow_hue(t, u.exposure, u.glow_d);
    var col = encode(lin);
    let a = clamp(max(col.r, max(col.g, col.b)), 0.0, 1.0);
    // a little noise against banding in the skirts
    let n = fract(sin(dot(i.pos.xy, vec2f(12.9898, 78.233))) * 43758.5453) - 0.5;
    col = clamp(col + n / 255.0 * a, vec3f(0.0), vec3f(a));
    return vec4f(col, a);
}

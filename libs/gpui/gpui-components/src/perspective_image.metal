// A picture laid on a plane and seen in perspective, sharp or soft (perspective_image.rs). Two sets of passes:
//
// - image_*: the picture on screen. Each fragment finds its place in the picture through a homography, reads the one
//   level it sits on or mixes the two it sits between, and keeps an antialiased side.
// - soft_*: a picture's soft levels, made once: the picture halved with its color weighted by its alpha, then a tent
//   (a box run twice) across and down. A mip chain's own boxes were tried on paper first: at the radii LIFT uses they
//   sit 10 to 12 gray levels off this tent on a row of strokes, and they show their squares.

#include <metal_stdlib>
using namespace metal;

struct ImageParams {
    float4 r0;     // the map from a device pixel to the picture, by rows
    float4 r1;
    float4 r2;
    float4 look;   // opacity, share of `over`, rounded clip groups, 1 where `under` is a soft level
};

struct ImageClip {
    float4 bounds;
    float4 horizontal;
    float4 vertical;
};

struct ImageOut {
    float4 position [[position]];
};

vertex ImageOut image_vertex(uint id [[vertex_id]]) {
    const float2 corners[] = { {-1, -1}, {1, -1}, {-1, 1}, {-1, 1}, {1, -1}, {1, 1} };
    ImageOut out;
    out.position = float4(corners[id], 0, 1);
    return out;
}

// A rounded clip group's coverage at p (device px), as GPUI's own fragments compute it (glass.metal's glass_coverage).
static float image_coverage(float2 p, constant ImageClip &shape) {
    float2 extent = shape.bounds.zw - shape.bounds.xy;
    if (extent.x <= 0 || extent.y <= 0) return 0;
    float2 local = p - shape.bounds.xy;
    // farther from every side than the widest corner reaches: wholly inside, and no corner to work out
    float2 side = min(local, extent - local);
    float4 widest = max(shape.horizontal, shape.vertical);
    if (min(side.x, side.y) >= max(0.5f, max(max(widest.x, widest.y), max(widest.z, widest.w)))) return 1;
    float d = max(max(-local.x, -local.y), max(local.x - extent.x, local.y - extent.y));
    for (uint c = 0; c < 4; ++c) {
        float2 r = float2(shape.horizontal[c], shape.vertical[c]);
        if (r.x <= 0 || r.y <= 0) continue;
        bool right = c == 1 || c == 2;
        bool bottom = c >= 2;
        float2 inward = float2(right ? extent.x - local.x : local.x, bottom ? extent.y - local.y : local.y);
        if (inward.x < r.x && inward.y < r.y) {
            float2 q = (inward - r) / r;
            float lq = length(q);
            float g = length(q / r) / max(lq, 0.000001f);
            d = max(d, (lq - 1) / max(g, 0.000001f));
        }
    }
    return clamp(0.5f - d, 0.0f, 1.0f);
}

// The picture at a device pixel, straight alpha.
static float4 image_at(float2 pixel, texture2d<float> under, texture2d<float> over, constant ImageParams &p) {
    float3 q = float3(pixel, 1.0);
    float3 h = float3(dot(p.r0.xyz, q), dot(p.r1.xyz, q), dot(p.r2.xyz, q));
    float2 uv = h.xy / max(h.z, 1e-6f);
    // how many pixels the fragment is inside the picture's nearest side: its coverage, a pixel wide
    float2 rate = max(fwidth(uv), float2(1e-7f));
    float2 inside = min(uv, 1.0f - uv) / rate;
    float cover = saturate(min(inside.x, inside.y) + 0.5f);
    if (h.z <= 0.0f || cover <= 0.0f) discard_fragment();
    constexpr sampler linear(mag_filter::linear, min_filter::linear, address::clamp_to_edge);
    float2 at = clamp(uv, 0.0f, 1.0f);
    float share = p.look.y;
    bool premultiplied = p.look.w > 0.0f;
    float4 c = under.sample(linear, at);
    // the soft levels are premultiplied; the mix is of light, so an edge never darkens on the way. A picture on one
    // level reads one texture
    if (share > 0.0f) {
        if (!premultiplied) c.rgb *= c.a;
        c = mix(c, over.sample(linear, at), share);
        premultiplied = true;
    }
    if (premultiplied) c.rgb = c.a > 0.0f ? c.rgb / c.a : float3(0.0f);
    c.a *= p.look.x * cover;
    return c;
}

fragment float4 image_fragment(ImageOut in [[stage_in]], texture2d<float> under [[texture(0)]],
                               texture2d<float> over [[texture(1)]], constant ImageParams &p [[buffer(0)]]) {
    return image_at(in.position.xy, under, over, p);
}

// The same where a rounded clip group cuts the picture (perspective_image_gpu.rs's cuts): kept inside every group.
fragment float4 image_clipped_fragment(ImageOut in [[stage_in]], texture2d<float> under [[texture(0)]],
                                       texture2d<float> over [[texture(1)]], constant ImageParams &p [[buffer(0)]],
                                       constant ImageClip *clips [[buffer(1)]]) {
    float4 c = image_at(in.position.xy, under, over, p);
    float cover = 1.0f;
    uint groups = uint(p.look.z);
    for (uint i = 0; i < groups; ++i) cover = min(cover, image_coverage(in.position.xy, clips[i]));
    c.a *= cover;
    return c;
}

struct SoftParams {
    int2 step;    // the direction a tent runs, or (0, 0): the first pass, which halves and premultiplies
    int radius;   // the box's radius; the tent reaches twice as far
    int factor;   // source pixels a side to one of these, the first pass's
};

fragment float4 soft_fragment(ImageOut in [[stage_in]], texture2d<float> from [[texture(0)]],
                              constant SoftParams &p [[buffer(0)]]) {
    int2 here = int2(in.position.xy);
    int2 last = int2(from.get_width(), from.get_height()) - 1;
    float4 sum = 0.0f;
    if (p.factor > 0) {
        for (int y = 0; y < p.factor; ++y) {
            for (int x = 0; x < p.factor; ++x) {
                float4 c = from.read(uint2(clamp(here * p.factor + int2(x, y), int2(0), last)));
                sum += float4(c.rgb * c.a, c.a);
            }
        }
        return sum / float(p.factor * p.factor);
    }
    int reach = 2 * p.radius;
    float side = float(reach + 1);
    for (int i = -reach; i <= reach; ++i) {
        sum += from.read(uint2(clamp(here + p.step * i, int2(0), last))) * (side - float(abs(i)));
    }
    return sum / (side * side);
}

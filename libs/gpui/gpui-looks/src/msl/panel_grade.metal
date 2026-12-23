// A GPUI panel's palette pass. RGB cubes are red-fastest packed floats;
// a side of zero selects the same lightness row as palette_pass.wgsl.
#include <metal_stdlib>
using namespace metal;

vertex float4 panel_vertex(uint id [[vertex_id]]) {
    return float4(id == 1 ? 3 : -1, id == 2 ? 3 : -1, 0, 1);
}

static float3 lookup(device const packed_float3 *table, float3 rgb, uint n, uint mode) {
    float3 c = saturate(rgb);
    if (!n) {
        float3 lin = select(pow((c + 0.055f) / 1.055f, 2.4f), c / 12.92f, c <= 0.04045f);
        float3 lms = float3(dot(lin, float3(0.41222146f, 0.53633255f, 0.051445995f)),
                            dot(lin, float3(0.2119035f, 0.6806995f, 0.10739696f)),
                            dot(lin, float3(0.08830246f, 0.28171885f, 0.6299787f)));
        float t = saturate(dot(pow(lms, 1.0f / 3.0f), float3(0.21045426f, 0.7936178f, -0.004072047f)));
        if (mode >= 2) return table[min(uint(t * mode), mode - 1)];
        float x = t * 255;
        uint a = min(uint(x), 254u);
        return mix(float3(table[a]), float3(table[a+1]), x - a);
    }
    float3 x = c * (n - 1);
    if (!mode) {
        uint3 i = uint3(x + 0.5f);
        return table[i.x + n * (i.y + n * i.z)];
    }
    uint3 lo = min(uint3(x), uint3(n - 2));
    float3 f = x - float3(lo);
    uint at = lo.x + n * (lo.y + n * lo.z);
    float3 rows[4];
    for (uint k = 0; k < 4; ++k) {
        uint i = at + n * ((k & 1) + n * (k >> 1));
        rows[k] = mix(float3(table[i]), float3(table[i+1]), f.x);
    }
    return mix(mix(rows[0],rows[1],f.y), mix(rows[2],rows[3],f.y), f.z);
}

struct Clip { float4 bounds, horizontal, vertical; };
// A rounded clip group's coverage at p (device px), as GPUI's own fragments compute it (light.metal's light_coverage).
static float coverage(float2 p, constant Clip &shape) {
    float2 extent = shape.bounds.zw - shape.bounds.xy;
    if (extent.x <= 0 || extent.y <= 0) return 0;
    float2 local = p - shape.bounds.xy;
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

fragment float4 panel_grade(float4 p [[position]], float4 src [[color(0)]],
                            device const packed_float3 *table [[buffer(0)]],
                            constant float4 &params [[buffer(1)]],
                            constant Clip *clips [[buffer(2)]]) {
    float opacity = params.z;
    for (uint i = 0; i < uint(params.w); ++i) opacity = min(opacity, coverage(p.xy, clips[i]));
    float3 graded = lookup(table, src.rgb / max(src.a, 1e-6f), uint(params.x), uint(params.y));
    return float4(mix(src.rgb, graded * src.a, opacity), src.a);
}

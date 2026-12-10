// Light on one element, drawn in GPUI's own pass by the in-frame GPU painter (vulpine_gpui_looks::light is the CPU half
// and holds the same sums as a twin; vulpine_gpui_components::light is the painter). This repository's own.
//
// light_vertex + light_glow: one quad over the element's padded bounds (GPUI sets the viewport to them). Each pixel
// sums every emitter's Gaussian blur in closed form (two lobes), takes the element's held trail if one is bound,
// darkens the sum along the window's scanlines, keeps the rounded clip groups' corners and adds the light to what
// GPUI has painted (premultiplied, alpha 0: pure addition). The crisp marks are painted by GPUI after it.
//
// light_trail_vertex + light_trail: before the frame, the element's history in a half-float texture of its own:
// what it held, decayed by this step's share, or what its marks light now (blurred by the trail's sigma), whichever
// is brighter: a phosphor's persistence.

#include <metal_stdlib>
using namespace metal;

struct LightParams {
    float2 origin;  // the light's box, device px in the target
    float2 size;    // the box, px
    float scale;    // device px per px
    float opacity;
    uint count;     // emitters
    uint clips;     // rounded clip groups
    float4 lobes;   // sigma tight, sigma wide, gain tight, gain wide (px)
    float4 raster;  // pitch (px), depth, 1 when a trail is bound, the trail's composite gain
    float4 trail;   // the trail's sigma (px), this step's decay, 0, 0
};

// kind, x, y, p0 | p1, p2, p3, 0 | first color, gain | second color, 0
//   bar:  centre, axis (ux, uy), half length, half width
//   disc: centre, radius
//   arc:  centre, radius, half width, mid angle, half angle
struct LightEmitter {
    float4 g0;
    float4 g1;
    float4 c0;
    float4 c1;
};

struct LightClip {
    float4 bounds;
    float4 horizontal;
    float4 vertical;
};

struct LightOut {
    float4 position [[position]];
};

vertex LightOut light_vertex(uint id [[vertex_id]]) {
    const float2 corners[] = { {-1, -1}, {1, -1}, {-1, 1}, {-1, 1}, {1, -1}, {1, 1} };
    LightOut out;
    out.position = float4(corners[id], 0, 1);
    return out;
}

vertex LightOut light_trail_vertex(uint id [[vertex_id]]) {
    const float2 corners[] = { {-1, -1}, {1, -1}, {-1, 1}, {-1, 1}, {1, -1}, {1, 1} };
    LightOut out;
    out.position = float4(corners[id], 0, 1);
    return out;
}

// Abramowitz and Stegun 7.1.26, odd-extended (|error| < 1.5e-7): vulpine_gpui_looks::light::erf.
float light_erf(float x) {
    float a = fabs(x);
    float t = 1.0f / (1.0f + 0.3275911f * a);
    float y = 1.0f - (((((1.0614054f * t - 1.4531521f) * t) + 1.4214138f) * t - 0.28449674f) * t + 0.2548296f) * t
        * exp(-a * a);
    return copysign(y, x);
}

// A box 2h wide at offset t, blurred by sigma.
float light_band(float t, float h, float sigma) {
    float k = M_SQRT1_2_F / max(sigma, 0.001f);
    return 0.5f * (light_erf((t + h) * k) - light_erf((t - h) * k));
}

// One emitter's blur at p (px in the light's box) under one sigma; its color there in `color`.
float light_one(constant LightEmitter &e, float2 p, float sigma, thread float3 &color) {
    color = e.c0.rgb;
    float2 d = p - e.g0.yz;
    uint kind = uint(e.g0.x + 0.5f);
    if (kind == 0u) {
        float2 u = float2(e.g0.w, e.g1.x);
        float along = dot(d, u);
        float across = -d.x * u.y + d.y * u.x;
        return light_band(along, e.g1.y, sigma) * light_band(across, e.g1.z, sigma);
    }
    if (kind == 1u) {
        float r = e.g0.w;
        float dist = length(d);
        float s2 = sigma * sigma + r * r * 0.25f;
        float blob = (r * r / (2.0f * s2)) * exp(-dist * dist / (2.0f * s2));
        float edge = 0.5f * (1.0f - light_erf((dist - r) * M_SQRT1_2_F / max(sigma, 0.001f)));
        return min(blob, edge);
    }
    float radius = e.g0.w;
    float half_width = e.g1.x;
    float mid = e.g1.y;
    float half_angle = e.g1.z;
    float rho = length(d);
    float phi = atan2(d.y, d.x) - mid;
    phi -= 2.0f * M_PI_F * rint(phi / (2.0f * M_PI_F));
    float t = half_angle > 1e-6f ? clamp((phi + half_angle) / (2.0f * half_angle), 0.0f, 1.0f) : 0.0f;
    color = mix(e.c0.rgb, e.c1.rgb, t);
    return light_band(rho - radius, half_width, sigma) * light_band(radius * phi, radius * half_angle, sigma);
}

// Whether p is within `reach` px of the emitter's own shape (past it the blur is under 0.2 % of its peak): the
// loop skips the rest, so a pixel pays for the marks near it, not for every mark in the row.
bool light_near(constant LightEmitter &e, float2 p, float reach) {
    float2 d = p - e.g0.yz;
    uint kind = uint(e.g0.x + 0.5f);
    if (kind == 0u) {
        float2 u = float2(e.g0.w, e.g1.x);
        return fabs(dot(d, u)) <= e.g1.y + reach && fabs(-d.x * u.y + d.y * u.x) <= e.g1.z + reach;
    }
    if (kind == 1u) {
        return length(d) <= e.g0.w + reach;
    }
    return fabs(length(d) - e.g0.w) <= e.g1.x + reach;
}

// A rounded clip group's coverage at p (device px), as GPUI's own fragments compute it.
float light_coverage(float2 p, constant LightClip &shape) {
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

fragment float4 light_glow(LightOut in [[stage_in]],
                           constant LightParams &p [[buffer(0)]],
                           constant LightEmitter *emitters [[buffer(1)]],
                           constant LightClip *clips [[buffer(2)]],
                           texture2d<float> held [[texture(0)]],
                           sampler linear [[sampler(0)]]) {
    float2 local = (in.position.xy - p.origin) / p.scale;
    float3 glow = float3(0);
    float reach = 3.0f * max(p.lobes.x, p.lobes.y);
    for (uint i = 0; i < p.count; ++i) {
        if (!light_near(emitters[i], local, reach)) continue;
        float3 c;
        float tight = light_one(emitters[i], local, p.lobes.x, c);
        float wide = light_one(emitters[i], local, p.lobes.y, c);
        glow += c * emitters[i].c0.w * (p.lobes.z * tight + p.lobes.w * wide);
    }
    if (p.raster.z > 0.5f) {
        float2 uv = local / max(p.size, float2(1.0f));
        glow = max(glow, held.sample(linear, uv).rgb * p.raster.w);
    }
    if (p.raster.x >= 1.0f && p.raster.y > 0.0f) {
        float row = in.position.y / p.scale;
        float wave = 0.5f + 0.5f * cos(2.0f * M_PI_F * row / p.raster.x);
        glow *= 1.0f - clamp(p.raster.y, 0.0f, 1.0f) * wave;
    }
    float cover = p.opacity;
    for (uint i = 0; i < p.clips; ++i) cover = min(cover, p.opacity * light_coverage(in.position.xy, clips[i]));
    return float4(clamp(glow, 0.0f, 4.0f) * cover, 0.0f);
}

fragment float4 light_trail(LightOut in [[stage_in]],
                            constant LightParams &p [[buffer(0)]],
                            constant LightEmitter *emitters [[buffer(1)]],
                            texture2d<float> before [[texture(0)]],
                            sampler linear [[sampler(0)]]) {
    float2 texels = float2(before.get_width(), before.get_height());
    float2 uv = in.position.xy / max(texels, float2(1.0f));
    float2 local = uv * p.size;
    float3 now = float3(0);
    float reach = 3.0f * p.trail.x;
    for (uint i = 0; i < p.count; ++i) {
        if (!light_near(emitters[i], local, reach)) continue;
        float3 c;
        float g = light_one(emitters[i], local, p.trail.x, c);
        now += c * emitters[i].c0.w * g;
    }
    // A fresh trail (decay 0) never reads its texture, which holds nothing yet.
    float3 kept = p.trail.y > 0.0f ? before.sample(linear, uv).rgb * p.trail.y : float3(0);
    return float4(max(kept, now), 1.0f);
}

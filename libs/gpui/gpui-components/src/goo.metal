// A group's pieces merged like liquid, drawn in GPUI's own pass by the in-frame GPU painter
// (vulpine_gpui_components::goo holds the same arithmetic as a CPU twin). After liquid-gooey's silhouette layer (MIT,
// Copyright (c) 2026 Jakub Antalik; libs/gpui/gpui-components/LICENSE-liquid-gooey), re-derived as a signed distance
// field.
//
// goo_vertex + goo_fill: one quad over the group's bounds (GPUI sets the viewport to them). Each pixel takes every
// piece's rounded-box distance, joins them with a polynomial smooth minimum (pieces nearer than k bridge), fills the
// merged shape (a two-stop tint if one is bound), lays a rim just inside its edge and a shadow under it from the same
// field, keeps the rounded clip groups' corners and composites premultiplied over what GPUI has painted. The crisp
// content is painted by GPUI after it.

#include <metal_stdlib>
using namespace metal;

struct GooParams {
    float2 origin;      // the group's box, device px in the target
    float2 size;        // the box, px
    float scale;        // device px per px
    float opacity;
    uint count;         // pieces
    uint clips;         // rounded clip groups
    float4 look;        // k, rim width, 0, 0
    float4 fill;
    float4 tint_to;
    float4 tint_axis;   // direction x, y, 1 when bound, 0
    float4 rim;
    float4 shadow;
    float4 shadow_at;   // offset x, y, blur, 0
};

struct GooPiece {
    float4 box;         // centre x, y, half width, half height
    float4 radii;       // top left, top right, bottom right, bottom left
};

struct GooClip {
    float4 bounds;
    float4 horizontal;
    float4 vertical;
};

struct GooOut {
    float4 position [[position]];
};

vertex GooOut goo_vertex(uint id [[vertex_id]]) {
    const float2 corners[] = { {-1, -1}, {1, -1}, {-1, 1}, {-1, 1}, {1, -1}, {1, 1} };
    GooOut out;
    out.position = float4(corners[id], 0, 1);
    return out;
}

// One rounded box's signed distance at p (px), negative inside: GooItem::distance.
float goo_box(constant GooPiece &piece, float2 p) {
    float2 d = p - piece.box.xy;
    float2 half_size = piece.box.zw;
    float r = d.x > 0.0f ? (d.y > 0.0f ? piece.radii.z : piece.radii.y)
                         : (d.y > 0.0f ? piece.radii.w : piece.radii.x);
    r = max(min(r, min(half_size.x, half_size.y)), 0.0f);
    float2 q = abs(d) - half_size + r;
    return min(max(q.x, q.y), 0.0f) + length(max(q, float2(0.0f))) - r;
}

// The polynomial smooth minimum (C1): goo::smin. Edges nearer than k bridge; the blend reaches 2k.
float goo_smin(float a, float b, float k) {
    if (k <= 0.0f) return min(a, b);
    float reach = 2.0f * k;
    float h = max(reach - fabs(a - b), 0.0f) / reach;
    return min(a, b) - h * h * reach * 0.25f;
}

// The merged field: Goo::field.
float goo_field(constant GooParams &p, constant GooPiece *pieces, float2 at) {
    float d = goo_box(pieces[0], at);
    for (uint i = 1; i < p.count; ++i) d = goo_smin(d, goo_box(pieces[i], at), p.look.x);
    return d;
}

// A rounded clip group's coverage at p (device px), as GPUI's own fragments compute it (light.metal's light_coverage).
float goo_coverage(float2 p, constant GooClip &shape) {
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

fragment float4 goo_fill(GooOut in [[stage_in]],
                         constant GooParams &p [[buffer(0)]],
                         constant GooPiece *pieces [[buffer(1)]],
                         constant GooClip *clips [[buffer(2)]]) {
    if (p.count == 0u) return float4(0);
    float2 local = (in.position.xy - p.origin) / p.scale;
    float d = goo_field(p, pieces, local);
    float cover = clamp(0.5f - d * p.scale, 0.0f, 1.0f);
    float4 fill = p.fill;
    if (p.tint_axis.z > 0.5f) {
        float2 uv = local / max(p.size, float2(1.0f)) - 0.5f;
        float t = clamp(dot(uv, p.tint_axis.xy) + 0.5f, 0.0f, 1.0f);
        fill = fill + (p.tint_to - fill) * t;
    }
    float4 out = float4(fill.rgb * fill.a * cover, fill.a * cover);
    if (p.look.y > 0.0f && p.rim.a > 0.0f) {
        float inner = clamp(0.5f - (d + p.look.y) * p.scale, 0.0f, 1.0f);
        float band = max(cover - inner, 0.0f) * p.rim.a;
        out = float4(p.rim.rgb * band + out.rgb * (1.0f - band), band + out.a * (1.0f - band));
    }
    if (p.shadow.a > 0.0f) {
        float ds = goo_field(p, pieces, local - p.shadow_at.xy);
        float blur = max(p.shadow_at.z, 0.5f);
        float s = (1.0f - smoothstep(-0.5f * blur, blur, ds)) * p.shadow.a;
        float under = 1.0f - out.a;
        out = float4(out.rgb + p.shadow.rgb * s * under, out.a + s * under);
    }
    float keep = p.opacity;
    for (uint i = 0; i < p.clips; ++i) keep = min(keep, p.opacity * goo_coverage(in.position.xy, clips[i]));
    return out * keep;
}

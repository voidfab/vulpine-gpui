// The listening glow's one pass, drawn in GPUI's own frame by the in-frame GPU painter (vulpine_gpui_looks::aura is the
// CPU half and its twin, `shade`; vulpine_gpui_components::aura is the painter).
//
// Ported from Libraries.dev voice-glow's layer shader (packages/voice-glow/ports/ios/VoiceGlowKit/Sources/VoiceGlowKit/
// VoiceGlowShaders.metal:25-132; MIT License, Copyright (c) 2026 Jakub Antalik): the rounded-rect SDF, source-over, the
// piecewise ellipse mask, the lobes first on top and the hot core, kept nearly line for line. Its four layer kinds
// are one fragment here, composited bottom to top as voice-glow stacks them (inner light, edge stroke, bloom, band);
// the band (VoiceGlowBand's stacked blurred strokes) is drawn in closed form: each stroke a box profile under a
// Gaussian. The driver behind it follows audio-borealis (Zero-Clause BSD, Copyright (c) 2026 Mathieu Jouhet).
//
// aura_vertex + aura_glow: one quad over the painted strip (GPUI sets the viewport to it), premultiplied out, the
// rounded clip groups' corners kept.

#include <metal_stdlib>
using namespace metal;

struct AuraParams {
    float2 origin;        // the strip, device px in the target
    float2 size;          // the strip, px
    float2 host;          // the box the glow rises in, px
    float top;            // the strip's top in the box, px
    float scale;          // device px per px
    float opacity;
    uint clips;
    uint band_n;
    uint pad;
    float4 layers;        // inner, stroke, bloom, band opacity
    float4 geom;          // corner radius, border width, fade stop, bloom fade stop
    float4 inner;         // corner fade, inset blur, 0, 0
    float4 shadow;        // inset shadow rgb, a
    float4 mask;          // cx, cy, rx, ry
    float4 mask_shape;    // mid, inner tail, stroke tail, 0
    float4 bloom_mask;
    float4 bloom_shape;   // mid, tail, 0, 0
    float4 highlight;     // cx, cy, rx, ry
    float4 highlight_color; // rgb, a0
    float4 highlight_stops; // p1, a1, p2, 0
    float4 band;          // x0, x1, base alpha, blur sigma
    float4 band_shape;    // thickness, dx, dy, fade stop
    float4 band_colors[4]; // core, above, mid, below (rgb, alpha share)
};

struct AuraLobe {
    float4 geo;   // cx, cy, rx, ry
    float4 color; // rgb, a
};

struct AuraClip {
    float4 bounds;
    float4 horizontal;
    float4 vertical;
};

struct AuraOut {
    float4 position [[position]];
};

vertex AuraOut aura_vertex(uint id [[vertex_id]]) {
    const float2 corners[] = { {-1, -1}, {1, -1}, {-1, 1}, {-1, 1}, {1, -1}, {1, 1} };
    AuraOut out;
    out.position = float4(corners[id], 0, 1);
    return out;
}

static float roundedRectSDF(float2 p, float2 halfSize, float radius) {
    float2 q = abs(p) - halfSize + radius;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - radius;
}

static float4 srcOver(float4 src, float4 dst) {
    return src + dst * (1.0 - src.a);
}

// The ellipse mask: alpha 1 at the centre, 0.5 at `mid`, `tail` at 0.85 (when >= 0), 0 at the edge.
static float maskAlpha(float d, float mid, float tail) {
    if (d >= 1.0) return 0.0;
    if (d <= mid) return mix(1.0, 0.5, d / max(mid, 1e-4));
    if (tail < 0.0) return mix(0.5, 0.0, (d - mid) / max(1.0 - mid, 1e-4));
    if (d <= 0.85) return mix(0.5, tail, (d - mid) / max(0.85 - mid, 1e-4));
    return mix(tail, 0.0, (d - 0.85) / 0.15);
}

static float ellipseDistance(float2 p, float4 m) {
    if (m.z <= 0.0 || m.w <= 0.0) return 1e6;
    return length((p - m.xy) / m.zw);
}

// The lobes of one layer, first on top: each a linear fall to 0 at `fade` of its ellipse.
static float4 lobesAt(constant AuraLobe *lobes, uint first, float2 p, float fade) {
    float4 col = float4(0);
    for (int i = 6; i >= 0; i--) {
        constant AuraLobe &l = lobes[first + uint(i)];
        float d = ellipseDistance(p, l.geo);
        float a = l.color.a * max(0.0, 1.0 - d / fade);
        if (a <= 0.0) continue;
        col = srcOver(float4(l.color.rgb, 1.0) * a, col);
    }
    return col;
}

// Abramowitz and Stegun 7.1.26, odd-extended: vulpine_gpui_looks::light::erf.
static float auraErf(float x) {
    float a = fabs(x);
    float t = 1.0f / (1.0f + 0.3275911f * a);
    float y = 1.0f - (((((1.0614054f * t - 1.4531521f) * t) + 1.4214138f) * t - 0.28449674f) * t + 0.2548296f) * t
        * exp(-a * a);
    return copysign(y, x);
}

// A stroke `width` wide at distance d from its centre line, under a Gaussian of sigma.
static float strokeAt(float d, float width, float sigma) {
    float k = M_SQRT1_2_F / max(sigma, 0.001f);
    float h = width * 0.5f;
    return 0.5f * (auraErf((d + h) * k) - auraErf((d - h) * k));
}

// The band's distance at p from its centre line shifted by (ox, oy); negative when past its run.
static float bandDistance(constant AuraParams &p, constant float *band, float2 q, float ox, float oy) {
    float x0 = p.band.x, x1 = p.band.y;
    float n = float(p.band_n);
    if (x1 <= x0) return -1.0;
    float t = (q.x - ox - x0) / (x1 - x0) * n;
    if (t < 0.0 || t > n) return -1.0;
    uint i = min(uint(floor(t)), p.band_n - 1u);
    float f = t - float(i);
    float y = band[i] + (band[i + 1] - band[i]) * f;
    float slope = (band[i + 1] - band[i]) / ((x1 - x0) / n);
    return fabs(q.y - (y + oy)) / sqrt(1.0 + slope * slope);
}

// A rounded clip group's coverage at p (device px), as GPUI's own fragments compute it.
static float auraCoverage(float2 p, constant AuraClip &shape) {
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

fragment float4 aura_glow(AuraOut in [[stage_in]],
                          constant AuraParams &p [[buffer(0)]],
                          constant AuraLobe *lobes [[buffer(1)]],
                          constant float *band [[buffer(2)]],
                          constant AuraClip *clips [[buffer(3)]]) {
    float2 q = (in.position.xy - p.origin) / p.scale + float2(0.0, p.top);
    float2 size = p.host;
    float2 center = size * 0.5;
    float2 rel = q - center;
    float radius = min(p.geom.x, min(size.x, size.y) * 0.5);
    float outerSDF = roundedRectSDF(rel, center, radius);
    float outerCov = 1.0 - smoothstep(-0.5, 0.5, outerSDF);
    if (outerCov <= 0.0) return float4(0);
    float4 out = float4(0);

    // inner light (kind 1): the ellipse x (top/bottom fades u left/right fades), an inset shadow
    float d = ellipseDistance(q, p.mask);
    float mInner = maskAlpha(d, p.mask_shape.x, p.mask_shape.y);
    if (p.layers.x > 0.0 && mInner > 0.0) {
        float cf = p.inner.x;
        float v = max(max(0.0, 1.0 - q.y / cf), max(0.0, 1.0 - (size.y - q.y) / cf));
        float h = max(max(0.0, 1.0 - q.x / cf), max(0.0, 1.0 - (size.x - q.x) / cf));
        float geom = outerCov * (v + h * (1.0 - v));
        if (geom > 0.0) {
            float4 col = lobesAt(lobes, 0u, q, p.geom.z);
            if (p.shadow.a > 0.0) {
                float e = -outerSDF;
                float blur = p.inner.y;
                float s = p.shadow.a * (1.0 - smoothstep(1.0 - blur, 1.0 + blur, e));
                col = srcOver(float4(p.shadow.rgb, 1.0) * s, col);
            }
            out = srcOver(col * (geom * mInner * p.layers.x), out);
        }
    }

    // edge stroke (kind 0): the ring, its lobes and the hot core
    float mStroke = maskAlpha(d, p.mask_shape.x, p.mask_shape.z);
    if (p.layers.y > 0.0 && mStroke > 0.0) {
        float bw = p.geom.y;
        float innerR = max(radius - bw, 0.0);
        float innerSDF = roundedRectSDF(rel, center - bw, innerR);
        float innerCov = 1.0 - smoothstep(-0.5, 0.5, innerSDF);
        float geom = max(outerCov - innerCov, 0.0);
        if (geom > 0.0) {
            float4 col = lobesAt(lobes, 7u, q, p.geom.z);
            float hd = ellipseDistance(q, p.highlight);
            float a0 = p.highlight_color.a, p1 = p.highlight_stops.x, a1 = p.highlight_stops.y, p2 = p.highlight_stops.z;
            float a = hd <= p1 ? mix(a0, a1, hd / max(p1, 1e-4))
                    : (hd < p2 ? mix(a1, 0.0, (hd - p1) / max(p2 - p1, 1e-4)) : 0.0);
            if (a > 0.0) col = srcOver(float4(p.highlight_color.rgb, 1.0) * a, col);
            out = srcOver(col * (geom * mStroke * p.layers.y), out);
        }
    }

    // bloom (kind 2): its own wider mask, cut to the box
    if (p.layers.z > 0.0) {
        float m = maskAlpha(ellipseDistance(q, p.bloom_mask), p.bloom_shape.x, p.bloom_shape.y);
        if (m > 0.0) {
            float4 col = lobesAt(lobes, 14u, q, p.geom.w);
            out = srcOver(col * (outerCov * m * p.layers.z), out);
        }
    }

    // the band: a hazy halo, then the ridges (above, mid, below, core), each stacked strokes of shrinking width
    if (p.layers.w > 0.0 && p.band.z > 0.0) {
        float x0 = p.band.x, x1 = p.band.y;
        float u = (q.x - x0) / max(x1 - x0, 1.0);
        float fade = p.band_shape.w;
        float g = (u <= 0.0 || u >= 1.0) ? 0.0 : (u < fade ? u / fade : (u > 1.0 - fade ? (1.0 - u) / fade : 1.0));
        if (g > 0.0) {
            float base = p.band.z, blur = p.band.w;
            float thickness = p.band_shape.x, dx = p.band_shape.y, dy = p.band_shape.z;
            float4 col = float4(0);
            float4 core = p.band_colors[0];
            float dd = bandDistance(p, band, q, 0.0, 0.0);
            // past the halo's reach every stroke is under a 255th: skip the band (aura::band_reach)
            float reach = p.band_shape.x * 1.1 + 9.0 * p.band.w + fabs(p.band_shape.y) + fabs(p.band_shape.z) + 2.0;
            bool near = dd >= 0.0 && dd <= reach;
            if (near) {
                float a = base * 0.3 * g * strokeAt(dd, thickness * 2.2, blur * 3.0);
                col = srcOver(float4(core.rgb, 1.0) * a, col);
            }
            const float2 ramp[4] = { {1.0, 0.16}, {0.72, 0.2}, {0.46, 0.26}, {0.22, 0.34} };
            float4 cs[4] = { p.band_colors[1], p.band_colors[2], p.band_colors[3], core };
            float2 offs[4] = { float2(dx, -dy), float2(dx * 0.35, -dy * 0.35), float2(-dx, dy), float2(0.0, 0.0) };
            for (int r = 0; r < 4 && near; r++) {
                float rd = bandDistance(p, band, q, offs[r].x, offs[r].y);
                if (rd < 0.0) continue;
                for (int k = 0; k < 4; k++) {
                    float a = base * cs[r].a * ramp[k].y * g * strokeAt(rd, max(0.6, thickness * ramp[k].x), blur);
                    if (a > 0.0) col = srcOver(float4(cs[r].rgb, 1.0) * a, col);
                }
            }
            out = srcOver(col * (outerCov * p.layers.w), out);
        }
    }

    float cover = p.opacity;
    for (uint i = 0; i < p.clips; ++i) cover = min(cover, p.opacity * auraCoverage(in.position.xy, clips[i]));
    return out * cover;
}

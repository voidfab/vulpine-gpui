// The border beam's three layers in one pass, drawn in GPUI's own frame by the in-frame GPU painter
// (vulpine_gpui_cards::beam is the CPU half and its twin, `BeamLayers::shade`; vulpine_gpui_cards::beam::gpu is the
// painter).
//
// Ported from Libraries.dev border-beam's rotate-family layer shader (packages/border-beam/ports/ios/BorderBeamKit/
// Sources/BorderBeamKit/BeamShaders.metal:22-80 and beamRotateLayer; MIT License, Copyright (c) 2026 Jakub Antalik):
// the piecewise stops, the CSS conic's fraction and the arc-length coordinate of the border, the blob stack first on
// top, the conic highlight, the inset shadow and the filter matrix, kept nearly line for line. Upstream draws its
// three layers as three views and blurs the bloom with a fourth pass; here they are one fragment, composited bottom to
// top (inner, stroke, bloom), and the bloom's blur is closed form (the ring's erf across, nine taps along).
//
// Compiled AFTER vulpine_gpui_looks::aura::MSL (the listening glow), whose helpers it builds on: aura_vertex, AuraOut,
// roundedRectSDF, srcOver, auraErf, AuraClip and auraCoverage. beam_layers: one quad over a strip (GPUI sets the
// viewport to it), premultiplied out, the rounded clip groups' corners kept.

struct BeamLayer {
    float4 a;      // kind (0 stroke, 1 inner, 2 bloom), opacity, edge mask, shadow blur
    float4 b;      // first blob, blob count, first bg stop, bg stop count
    float4 c;      // first mask stop, mask stop count, bg black, blur sigma
    float4 shadow; // inset shadow rgb, a (straight)
    float4 m0;     // the filter matrix's rows
    float4 m1;
    float4 m2;
    float4 d;      // where the conic stops are lit, (from, to) of a turn; 0, 0
};

struct BeamParams {
    float2 origin;   // the strip, device px in the target
    float2 offset;   // the strip's top left in the card, pt
    float2 size;     // the card, pt
    float scale;     // device px per pt
    float opacity;
    uint clips;
    uint arc;        // 1: the window travels by arc length
    float radius;
    float border;
    float angle;     // the window's turn, 0..1
    float pad0;
    float pad1;
    float pad2;
    BeamLayer layers[3];
};

struct BeamBlob {
    float4 geo;   // rx, ry, cx, cy (pt)
    float4 color; // rgb, a (straight)
};

// stopsAlpha: piecewise-linear alpha through [position, alpha] stops.
static float beamStops(constant float2 *stops, uint first, uint n, float t) {
    if (n == 0u) return 1.0;
    if (t <= stops[first].x) return stops[first].y;
    for (uint i = 1u; i < n; i++) {
        float2 s0 = stops[first + i - 1u];
        float2 s1 = stops[first + i];
        if (t <= s1.x) {
            float f = (s1.x > s0.x) ? (t - s0.x) / (s1.x - s0.x) : 0.0;
            return mix(s0.y, s1.y, f);
        }
    }
    return stops[first + n - 1u].y;
}

// The CSS conic's fraction: 0 at 12 o'clock, clockwise in a y-down space.
static float beamConic(float2 p, float2 center) {
    float2 d = p - center;
    float theta = atan2(d.x, -d.y);
    return fract(theta / (2.0 * M_PI_F) + 1.0);
}

// borderPathCoord: (s, d, P): clockwise arc length from the top centre, distance inside, perimeter.
static float3 beamBorderPath(float2 rel, float2 halfSize, float r) {
    float ex = max(halfSize.x - r, 0.0);
    float ey = max(halfSize.y - r, 0.0);
    float arc = 0.5 * M_PI_F * r;
    float P = 4.0 * ex + 4.0 * ey + 4.0 * arc;
    float halfPi = 0.5 * M_PI_F;
    float x = rel.x, y = rel.y;
    float ax = fabs(x), ay = fabs(y);
    if (ax > ex && ay > ey) {
        float2 k = float2(copysign(ex, x), copysign(ey, y));
        float2 v = rel - k;
        float d = r - length(v);
        float a, base;
        if (x >= 0.0 && y < 0.0)  { a = atan2(v.x, -v.y);  base = ex; }
        else if (x >= 0.0)        { a = atan2(v.y, v.x);   base = ex + arc + 2.0 * ey; }
        else if (y >= 0.0)        { a = atan2(-v.x, v.y);  base = 3.0 * ex + 2.0 * arc + 2.0 * ey; }
        else                      { a = atan2(-v.y, -v.x); base = 3.0 * ex + 3.0 * arc + 4.0 * ey; }
        return float3(base + r * clamp(a, 0.0, halfPi), d, P);
    }
    bool vertBand;
    if (ax > ex)      vertBand = true;
    else if (ay > ey) vertBand = false;
    else              vertBand = (halfSize.x - ax) < (halfSize.y - ay);
    if (vertBand) {
        if (x >= 0.0) return float3(ex + arc + (y + ey), halfSize.x - x, P);
        return float3(3.0 * ex + 3.0 * arc + 2.0 * ey + (ey - y), x + halfSize.x, P);
    }
    if (y < 0.0) return float3((x >= 0.0) ? x : P + x, y + halfSize.y, P);
    return float3(ex + 2.0 * arc + 2.0 * ey + (ex - x), halfSize.y - y, P);
}

// One layer at q (pt in the card): beamRotateLayer, the bloom's blur in closed form.
static float4 beamLayer(constant BeamParams &p, constant BeamLayer &l, constant BeamBlob *blobs,
                        constant float2 *stops, float2 q, float t0) {
    float opacity = l.a.y;
    if (opacity <= 0.0) return float4(0.0);
    int kind = int(l.a.x);
    float2 size = p.size;
    float2 center = size * 0.5;
    float2 rel = q - center;
    float r = p.radius;
    float bw = p.border;
    const float aa = 1.0;
    float outerSDF = roundedRectSDF(rel, center, r);
    float outerCov = 1.0 - smoothstep(-aa, 0.0, outerSDF);
    float blur = l.c.w;
    float geom;
    if (kind == 1) {
        geom = outerCov;
    } else if (kind == 2 && blur > 0.0) {
        float u = -outerSDF;
        float k = M_SQRT1_2_F / blur;
        geom = 0.5 * (auraErf((bw - u) * k) + auraErf(u * k));
    } else {
        float innerR = max(r - bw, 0.0);
        float innerSDF = roundedRectSDF(rel, center - bw, innerR);
        float innerCov = 1.0 - smoothstep(-aa, 0.0, innerSDF);
        geom = outerCov - innerCov;
    }
    if (geom <= 1e-4 || (kind == 2 && geom * min(opacity, 1.0) < 1.0 / 1024.0)) return float4(0.0);

    float mask = 1.0;
    uint maskN = uint(l.c.y);
    if (maskN > 0u) {
        mask = beamStops(stops, uint(l.c.x), maskN, fract(t0 - p.angle));
    }
    float edge = l.a.z;
    if (kind == 1 && edge > 0.0) {
        float ev = max(1.0 - q.y / edge, 1.0 - (size.y - q.y) / edge);
        float eh = max(1.0 - q.x / edge, 1.0 - (size.x - q.x) / edge);
        mask *= clamp(max(ev, 0.0) + max(eh, 0.0), 0.0, 1.0);
    }
    if (mask <= 0.001) return float4(0.0);

    float4 acc = float4(0.0);
    uint first = uint(l.b.x), n = uint(l.b.y);
    for (uint j = n; j > 0u; j--) {
        constant BeamBlob &e = blobs[first + j - 1u];
        float2 radii = max(e.geo.xy, float2(0.001));
        float d = length((q - e.geo.zw) / radii);
        float a = e.color.a * clamp(1.0 - d, 0.0, 1.0);
        if (a <= 0.0) continue;
        acc = srcOver(float4(e.color.rgb * a, a), acc);
    }

    uint bgN = uint(l.b.w);
    if (bgN > 0u) {
        float t = fract(t0 - p.angle);
        uint bgFirst = uint(l.b.z);
        float a;
        if (kind == 2 && blur > 0.0) {
            float span = (p.arc != 0u) ? beamBorderPath(float2(0.0, -center.y), center, r).z
                                       : 2.0 * M_PI_F * max(length(rel), 1.0);
            float step = blur / max(span, 1.0);
            float reach = 3.0 * step;
            if ((l.d.x > 0.0 || l.d.y < 1.0) && (t + reach <= l.d.x || t - reach >= l.d.y)) return float4(0.0);
            const float taps[9] = { -3.0, -2.25, -1.5, -0.75, 0.0, 0.75, 1.5, 2.25, 3.0 };
            float sum = 0.0, weight = 0.0;
            for (int i = 0; i < 9; i++) {
                float w = exp(-0.5 * taps[i] * taps[i]);
                sum += w * beamStops(stops, bgFirst, bgN, fract(t + taps[i] * step));
                weight += w;
            }
            a = sum / weight;
        } else {
            a = beamStops(stops, bgFirst, bgN, t);
        }
        float3 rgb = (l.c.z > 0.5) ? float3(0.0) : float3(1.0);
        acc = srcOver(float4(rgb * a, a), acc);
    }

    float shadowBlur = l.a.w;
    if (kind == 1 && l.shadow.a > 0.0 && shadowBlur > 0.0) {
        float depth = -outerSDF;
        float fall = clamp(1.0 - depth / (shadowBlur + 1.0), 0.0, 1.0);
        float a = l.shadow.a * fall * fall;
        acc = srcOver(float4(l.shadow.rgb * a, a), acc);
    }

    if (acc.a <= 1e-4) return float4(0.0);
    float3 straight = acc.rgb / acc.a;
    float3 rgb = clamp(float3(dot(l.m0.xyz, straight), dot(l.m1.xyz, straight), dot(l.m2.xyz, straight)), 0.0, 1.0);
    float finalA = acc.a * geom * mask * clamp(opacity, 0.0, 1.0);
    return float4(rgb * finalA, finalA);
}

fragment float4 beam_layers(AuraOut in [[stage_in]],
                            constant BeamParams &p [[buffer(0)]],
                            constant BeamBlob *blobs [[buffer(1)]],
                            constant float2 *stops [[buffer(2)]],
                            constant AuraClip *clips [[buffer(3)]]) {
    float2 q = (in.position.xy - p.origin) / p.scale + p.offset;
    float2 center = p.size * 0.5;
    float t0;
    if (p.arc != 0u) {
        float3 c = beamBorderPath(q - center, center, p.radius);
        t0 = c.z > 0.0 ? fract(c.x / c.z) : beamConic(q, center);
    } else {
        t0 = beamConic(q, center);
    }
    float4 out = float4(0.0);
    for (int i = 0; i < 3; i++) {
        out = srcOver(beamLayer(p, p.layers[i], blobs, stops, q, t0), out);
    }
    float cover = p.opacity;
    for (uint i = 0; i < p.clips; ++i) cover = min(cover, p.opacity * auraCoverage(in.position.xy, clips[i]));
    return out * cover;
}

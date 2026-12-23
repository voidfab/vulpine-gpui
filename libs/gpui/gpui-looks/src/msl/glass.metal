// The glass slab as one quad, drawn in GPUI's own pass by the in-frame GPU painter (vulpine_gpui_looks::glass_quad is
// the CPU half and holds the same arithmetic as a twin; vulpine_gpui_components::glass is the painter). This
// repository's own.
//
// glass_vertex + glass_fragment: one quad over the slab's bounds (GPUI sets the viewport to them). Each pixel is taken
// back through the slab's perspective to a point of its box, measured against the rounded outline, and laid up as the
// slab is: the face and its streak, the bevel (its normal from the distance, lit by vulpine_gpui_looks::relief's
// highlight and Opal's spectrum), the sweep's band, the edge line, the glints; then the rounded clip groups' corners
// (premultiplied).

#include <metal_stdlib>
using namespace metal;

// glass_quad.rs's FOOT, TINT, SPREAD, ROUND_HUE and STREAK_CORE.
constant float GLASS_FOOT = 0.35f;
constant float GLASS_TINT = 0.7f;
constant float GLASS_SPREAD = 0.55f;
constant float GLASS_ROUND = 0.8f;
constant float GLASS_CORE = 0.06f / 0.22f;

struct GlassParams {
    float4 to_x;     // rows: a device pixel (from the painted box's corner, 1) to the slab's x, y, w
    float4 to_y;
    float4 to_w;
    float4 shape;    // width, height, the corners' radius, the bevel
    float4 place;    // the painted box's corner (device px in the target), opacity, rounded clip groups
    float4 rim;      // the edge line, glints, the rainbow, the hue's shift
    float4 face;     // color, alpha
    float4 frost;    // color, alpha
    float4 light;    // toward the light, wrap
    float4 half_way; // the half vector, shine
    float4 glass;    // highlight, rim, opal, lean
    float4 sweep;    // the band's middle, strength, alpha on the face, light on the bevel
    float4 band;     // color
    float4 streak;   // left end, width, slant, alpha
};

struct GlassGlint {
    float4 at;   // x, y, arm, strength
    float4 rgb;
};

struct GlassClip {
    float4 bounds;
    float4 horizontal;
    float4 vertical;
};

struct GlassOut {
    float4 position [[position]];
};

vertex GlassOut glass_vertex(uint id [[vertex_id]]) {
    const float2 corners[] = { {-1, -1}, {1, -1}, {-1, 1}, {-1, 1}, {1, -1}, {1, 1} };
    GlassOut out;
    out.position = float4(corners[id], 0, 1);
    return out;
}

static float glass_linear(float c) {
    return c <= 0.04045f ? c / 12.92f : pow((c + 0.055f) / 1.055f, 2.4f);
}

static float3 glass_linear(float3 c) {
    return float3(glass_linear(c.r), glass_linear(c.g), glass_linear(c.b));
}

static float glass_srgb(float v) {
    float c = clamp(v, 0.0f, 1.0f);
    return c <= 0.0031308f ? c * 12.92f : 1.055f * pow(c, 1.0f / 2.4f) - 0.055f;
}

static float3 glass_srgb(float3 c) {
    return float3(glass_srgb(c.r), glass_srgb(c.g), glass_srgb(c.b));
}

// vulpine_gpui_looks::relief's Opal spectrum at t (one turn a unit), sRGB before the transfer.
static float3 glass_opal(float t) {
    const float3 stops[8] = {
        float3(255, 150, 90), float3(255, 110, 120), float3(255, 80, 170), float3(190, 80, 255),
        float3(90, 92, 255), float3(60, 132, 255), float3(170, 90, 255), float3(240, 104, 165),
    };
    float x = (t - floor(t)) * 8.0f;
    uint i = uint(x) % 8u;
    float m = x - floor(x);
    m = m * m * (3.0f - 2.0f * m);
    return (stops[i] + (stops[(i + 1u) % 8u] - stops[i]) * m) / 255.0f;
}

// relief's highlight and rim for a normal's (x, y); its turn from the eye in `grazing`.
static float glass_gloss(constant GlassParams &p, float2 n, thread float &grazing) {
    float r2 = dot(n, n);
    if (r2 > 1.0f) n /= sqrt(r2);
    float nz = sqrt(max(1.0f - dot(n, n), 0.0f));
    float3 v = float3(n, nz);
    float lambert = max((dot(v, p.light.xyz) + p.light.w) / (1.0f + p.light.w), 0.0f);
    float ndh = max(dot(v, p.half_way.xyz), 0.0f);
    grazing = 1.0f - nz;
    return p.glass.x * pow(ndh, p.half_way.w) + p.glass.y * grazing * grazing * grazing * (0.5f + 0.5f * lambert);
}

// A straight color over a premultiplied one.
static float4 glass_lay(float4 under, float4 top) {
    return float4(top.rgb * top.a, top.a) + under * (1.0f - top.a);
}

struct GlassOutline {
    float dist;
    float2 normal;
    float hue;
};

// The rounded box's distance at q (under 0 inside), its normal, and the spectrum's turn there (clockwise from the top
// left; the first corner's arc closes the last turn).
static GlassOutline glass_outline(constant GlassParams &p, float2 q) {
    float w = p.shape.x, h = p.shape.y, r = p.shape.z;
    float2 d = q - float2(w, h) * 0.5f;
    float2 s = float2(d.x < 0.0f ? -1.0f : 1.0f, d.y < 0.0f ? -1.0f : 1.0f);
    float2 e = abs(d) - (float2(w, h) * 0.5f - r);
    float round = 2.0f * (w + h);
    GlassOutline o;
    if (e.x > 0.0f && e.y > 0.0f) {
        float l = max(length(e), 1e-6f);
        o.dist = l - r;
        o.normal = s * e / l;
        float quarter = atan2(e.x, e.y) * (2.0f / M_PI_F);
        float along;
        if (s.x > 0.0f) {
            along = s.y < 0.0f ? w - r + 2.0f * r * quarter : w + h + r - 2.0f * r * quarter;
        } else {
            along = s.y > 0.0f ? 2.0f * w + h - r + 2.0f * r * quarter : round + r - 2.0f * r * quarter;
        }
        o.hue = GLASS_ROUND * along / round;
        if (s.x < 0.0f && s.y < 0.0f) o.hue += (1.0f - GLASS_ROUND) * (1.0f - quarter);
    } else if (e.x > e.y) {
        o.dist = e.x - r;
        o.normal = float2(s.x, 0.0f);
        o.hue = GLASS_ROUND * (s.x > 0.0f ? w + q.y : 2.0f * w + h + (h - q.y)) / round;
    } else {
        o.dist = e.y - r;
        o.normal = float2(0.0f, s.y);
        o.hue = GLASS_ROUND * (s.y < 0.0f ? q.x : w + h + (w - q.x)) / round;
    }
    return o;
}

// The bevel's light at u (1 at the rim, 0 at the face), premultiplied over the frost.
static float4 glass_bevel(constant GlassParams &p, float2 q, thread const GlassOutline &o, float u, float passing) {
    float slope = sin(u * (M_PI_F * 0.5f));
    float2 n = o.normal * slope + (q - p.shape.xy * 0.5f) * (p.glass.w * (1.0f - slope));
    float grazing;
    float gloss = glass_gloss(p, n, grazing);
    float fresnel = 0.12f + 0.88f * grazing;
    float3 sheen = glass_linear(glass_opal(o.hue + p.rim.w + GLASS_SPREAD * (1.0f - u)));
    float pure = max(max(sheen.r, max(sheen.g, sheen.b)), 1e-4f);
    float3 lit = sheen * fresnel * p.glass.z * p.rim.z + gloss * (1.0f - GLASS_TINT + GLASS_TINT * sheen / pure)
        + glass_linear(p.sweep.w * passing);
    lit = glass_srgb(lit / max(max(lit.r, max(lit.g, lit.b)), 1.0f));
    float bright = max(lit.r, max(lit.g, lit.b));
    float cover = min(bright * (0.45f + 0.5f * u), 0.85f);
    float k = bright > 1e-4f ? cover / bright : 0.0f;
    float4 frost = float4(p.frost.rgb * p.frost.a, p.frost.a);
    return float4(lit * k, cover) + frost * (1.0f - cover);
}

static float4 glass_glint(constant GlassGlint &g, float2 q, float unit) {
    float2 d = abs(q - g.at.xy);
    float size = g.at.z;
    if (d.x > size || d.y > size) return float4(0.0f);
    float thin = max(0.55f * unit, 0.3f);
    float2 t = 1.0f - d / size;
    float2 off = d / thin;
    float arm = max(t.x * t.x * exp(-off.y * off.y), t.y * t.y * exp(-off.x * off.x));
    float heart_size = max(0.9f * unit, 0.75f);
    float heart = exp(-dot(d, d) / (heart_size * heart_size));
    return float4(g.rgb.rgb + (1.0f - g.rgb.rgb) * heart, g.at.w * max(0.9f * arm, heart));
}

// A rounded clip group's coverage at p (device px), as GPUI's own fragments compute it (light.metal's light_coverage).
static float glass_coverage(float2 p, constant GlassClip &shape) {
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

fragment float4 glass_fragment(GlassOut in [[stage_in]],
                               constant GlassParams &p [[buffer(0)]],
                               constant GlassGlint *glints [[buffer(1)]],
                               constant GlassClip *clips [[buffer(2)]]) {
    float3 at = float3(in.position.xy - p.place.xy, 1.0f);
    float w = dot(p.to_w.xyz, at);
    if (w <= 1e-6f) return float4(0.0f);
    float2 q = float2(dot(p.to_x.xyz, at), dot(p.to_y.xyz, at)) / w;
    GlassOutline o = glass_outline(p, q);
    // the slab's units a device pixel spans along the normal, from the map's own slope
    float2 gx = (float2(p.to_x.x, p.to_y.x) - q * p.to_w.x) / w;
    float2 gy = (float2(p.to_x.y, p.to_y.y) - q * p.to_w.y) / w;
    float unit = max(length(float2(dot(o.normal, gx), dot(o.normal, gy))), 1e-6f);
    float cover = clamp(0.5f - o.dist / unit, 0.0f, 1.0f);
    if (cover <= 0.0f) return float4(0.0f);

    float inset = max(-o.dist, 0.0f);
    float bevel = p.shape.w;
    float u = 1.0f - min(inset / max(bevel, 1e-3f), 1.0f);
    float rise = clamp(u / GLASS_FOOT, 0.0f, 1.0f);
    rise = rise * rise * (3.0f - 2.0f * rise);
    float passing = 0.0f;
    if (p.sweep.y > 0.0f) {
        float d = (q.y / p.shape.y - p.sweep.x) / 0.16f;
        passing = p.sweep.y * exp(-d * d);
    }
    float4 out = float4(0.0f);
    if (rise < 1.0f) {
        out = glass_lay(out, p.face);
        float ux = max(length(float2(gx.x, gy.x)), 1e-6f);
        float down = (q.y - bevel) / max(p.shape.y - 2.0f * bevel, 1e-3f);
        float wide = p.streak.y * 0.5f;
        float off = abs(q.x - p.streak.x + p.streak.z * down - wide);
        out = glass_lay(out, float4(float3(1.0f), p.streak.w * clamp((wide - off) / ux + 0.5f, 0.0f, 1.0f)));
        out = glass_lay(out, float4(float3(1.0f), p.streak.w * clamp((wide * GLASS_CORE - off) / ux + 0.5f, 0.0f, 1.0f)));
    }
    if (rise > 0.0f) out = mix(out, glass_bevel(p, q, o, u, passing), rise);
    if (p.sweep.y > 0.0f) out = glass_lay(out, float4(p.band.rgb, p.sweep.z * passing));

    // the edge line: the spectrum, whiter and stronger where the rim faces the light
    float line = clamp(0.5f + (p.rim.x - inset) / unit, 0.0f, 1.0f);
    if (line > 0.0f) {
        float facing = max(dot(o.normal, p.light.xy) / max(length(p.light.xy), 1e-3f), 0.0f);
        float3 c = glass_opal(o.hue + p.rim.w);
        c += (1.0f - c) * (0.2f + 0.6f * facing);
        out = glass_lay(out, float4(c, line * (0.2f + 0.8f * facing * facing)));
    }
    uint count = uint(p.rim.y);
    for (uint i = 0; i < count; ++i) {
        float4 g = glass_glint(glints[i], q, unit);
        if (g.a > 0.0f) out = glass_lay(out, g);
    }
    uint groups = uint(p.place.w);
    for (uint i = 0; i < groups; ++i) cover = min(cover, glass_coverage(in.position.xy, clips[i]));
    return out * cover * p.place.z;
}

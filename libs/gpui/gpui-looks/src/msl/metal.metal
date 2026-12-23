// Liquid metal on one element, drawn in GPUI's own pass by the in-frame GPU painter (vulpine_gpui_looks::metal is the
// CPU half and holds the same arithmetic as a twin; vulpine_gpui_components::metal is the painter).
//
// The material is metal-fx's MSL port (ports/ios MetalFxShaders.metal; MIT, Copyright (c) 2026 Jakub Antalik) of Paper
// Shaders' liquidMetal fragment stage (Apache-2.0, Copyright (c) Paper Design, Inc., paper-design/shaders @ 0.0.80), in
// the full-fill mode the web engine uses; both notices are in libs/gpui/gpui-looks/LICENSE-metal-fx. Changed here: the
// SwiftUI stitchable entry became a fragment over a quad, the element's rim (a rounded box less its inset twin) is the
// mask, the pointer's dent moves the rim, a hotspot glow is added as light, and the banding dither is left out.
//
// metal_vertex + metal_fragment: one quad over the element's padded bounds (GPUI sets the viewport to them). Each
// pixel undoes the dent's displacement, covers the rim there (one device pixel of anti-aliasing), samples the sheet's
// material at that point, adds the glow, keeps the rounded clip groups' corners and composites over what GPUI painted
// (premultiplied).

#include <metal_stdlib>
using namespace metal;

#define MTL_PI 3.14159265358979323846f
#define MTL_TEXEL (1.0f / 192.0f)

struct MetalParams {
    float2 origin;  // the element's box (not the padded one), device px in the target
    float2 size;    // the box, px
    float scale;    // device px per px
    float opacity;
    uint clips;     // rounded clip groups
    float radius;
    float4 ring;    // rim width (0: a fill), material time, diffuse alloy share, 0
    float4 sheet;   // the sheet window's origin and scale
    float4 tint;    // colour-burn tint, its amount
    float4 back;
    float4 look0;   // repetition, softness, shift red, shift blue
    float4 look1;   // distortion, contour, angle, 0
    float4 dent0;   // contact x, y, push x, y
    float4 dent1;   // liquid gain, 2 sigma^2 directional, 2 sigma^2 liquid, 1 when bound
    float4 glow0;   // point x, y, opacity, 1 when bound
    float4 glow1;   // tint, 0
    float4 glow2;   // sigma tight, sigma wide, gain tight, gain wide
    float4 mode;    // mode (0 rim, 1 text, 2 badge), material (0 liquid metal, 1 mercury), inner shadow, 0
    float4 light;   // cursor light x, y, sigma, amount
    float4 src;     // the reflection's source box
    float4 occ;     // the reflection's occluder box
    float4 refl;    // the reflection: sigma, strength, 1 when bound, 1 when occluded
    float4 mask;    // a text's mask size (px) and the box's offset into it
    float4 ink;     // a text's own ink, straight (alpha 0: none)
};

struct MetalClip {
    float4 bounds;
    float4 horizontal;
    float4 vertical;
};

struct MetalOut {
    float4 position [[position]];
};

vertex MetalOut metal_vertex(uint id [[vertex_id]]) {
    const float2 corners[] = { {-1, -1}, {1, -1}, {-1, 1}, {-1, 1}, {1, -1}, {1, 1} };
    MetalOut out;
    out.position = float4(corners[id], 0, 1);
    return out;
}

static inline float3 mtl_mod3(float3 x, float y) { return x - y * floor(x / y); }
static inline float2 mtl_mod2(float2 x, float y) { return x - y * floor(x / y); }
static inline float3 mtl_permute(float3 x) { return mtl_mod3(((x * 34.0f) + 1.0f) * x, 289.0f); }

static float mtl_snoise(float2 v) {
    const float4 C = float4(0.211324865405187f, 0.366025403784439f, -0.577350269189626f, 0.024390243902439f);
    float2 i = floor(v + dot(v, C.yy));
    float2 x0 = v - i + dot(i, C.xx);
    float2 i1 = (x0.x > x0.y) ? float2(1.0f, 0.0f) : float2(0.0f, 1.0f);
    float4 x12 = x0.xyxy + C.xxzz;
    x12.xy -= i1;
    i = mtl_mod2(i, 289.0f);
    float3 p = mtl_permute(mtl_permute(i.y + float3(0.0f, i1.y, 1.0f)) + i.x + float3(0.0f, i1.x, 1.0f));
    float3 m = max(0.5f - float3(dot(x0, x0), dot(x12.xy, x12.xy), dot(x12.zw, x12.zw)), 0.0f);
    m = m * m;
    m = m * m;
    float3 x = 2.0f * fract(p * C.www) - 1.0f;
    float3 h = abs(x) - 0.5f;
    float3 ox = floor(x + 0.5f);
    float3 a0 = x - ox;
    m *= 1.79284291400159f - 0.85373472095314f * (a0 * a0 + h * h);
    float3 g;
    g.x = a0.x * x0.x + h.x * x0.y;
    g.yz = a0.yz * x12.xz + h.yz * x12.yw;
    return 130.0f * dot(m, g);
}

static inline float mtl_ss(float e0, float e1, float x) {
    return smoothstep(e0, max(e1, e0 + 1e-6f), x);
}

static float mtl_changes(float c1, float c2, float stripe, float3 w, float blur, float bump, float tint, float amount) {
    blur = max(blur, 1e-5f);
    float ch = mix(c2, c1, mtl_ss(0.0f, 2.0f * blur, stripe));
    float border = w[0];
    ch = mix(ch, c2, mtl_ss(border, border + 2.0f * blur, stripe));
    border = w[0] + 0.4f * (1.0f - bump) * w[1];
    ch = mix(ch, c1, mtl_ss(border, border + 2.0f * blur, stripe));
    border = w[0] + 0.5f * (1.0f - bump) * w[1];
    ch = mix(ch, c2, mtl_ss(border, border + 2.0f * blur, stripe));
    border = w[0] + w[1];
    ch = mix(ch, c1, mtl_ss(border, border + 2.0f * blur, stripe));
    float gradient_t = (stripe - w[0] - w[1]) / w[2];
    float gradient = mix(c1, c2, mtl_ss(0.0f, 1.0f, gradient_t));
    ch = mix(ch, gradient, mtl_ss(border, border + 0.5f * blur, stripe));
    return mix(ch, 1.0f - min(1.0f, (1.0f - ch) / max(tint, 0.0001f)), amount);
}

struct MtlField {
    float direction;
    float bump;
    float edge;
    float diag_bl;
    float diag_tl;
};

static MtlField mtl_field(float2 uv, float t, float noise, float cw, float contour, float distortion, float angle) {
    MtlField f;
    float2 uvc = clamp(uv, 0.0f, 1.0f);
    float2 mask = min(uvc, 1.0f - uvc);
    float mask_x = pow(mtl_ss(0.0f, 0.5f, mask.x), 0.25f);
    float mask_y = pow(mtl_ss(0.0f, 0.5f, mask.y), 0.25f);
    float edge = clamp(1.0f - mask_x * mask_y, 0.0f, 1.0f);
    const float fw_e = 0.002f;
    edge = mix(mtl_ss(0.9f - 2.0f * fw_e, 0.9f, edge), edge, mtl_ss(0.0f, 0.4f, contour));
    edge = 1.2f * edge;

    float a = (-angle + 70.0f) * MTL_PI / 180.0f;
    float sin_a = sin(a), cos_a = cos(a);
    float2 r = uv - 0.5f;
    float2 rotated = float2(r.x * cos_a - r.y * sin_a + 0.5f, r.x * sin_a + r.y * cos_a + 0.5f);
    float diag_bl = rotated.x - rotated.y;
    float diag_tl = rotated.x + rotated.y;

    float2 g = uv - 0.5f;
    float dist = length(float2(g.x, g.y + 0.2f * diag_bl));
    float th = (0.25f - 0.2f * diag_bl) * MTL_PI;
    float direction = cos(th) * g.x - sin(th) * g.y;

    float uy = max(uvc.y, 0.0f);
    float bump = 1.0f - pow(1.8f * dist, 1.2f);
    bump *= pow(uy, 0.3f);

    edge += (1.0f - edge) * distortion * noise;

    direction += diag_bl;
    float s_e = mtl_ss(0.0f, 1.0f, edge);
    direction -= 2.0f * noise * diag_bl * (s_e * (1.0f - s_e));
    float c51 = mtl_ss(0.5f, 1.0f, contour);
    direction *= mix(1.0f, 1.0f - edge, c51);
    direction -= 1.7f * edge * c51;
    direction += 0.2f * pow(contour, 4.0f) * (1.0f - s_e);

    bump *= clamp(pow(uy, 0.1f), 0.3f, 1.0f);
    direction *= (0.1f + (1.1f - edge) * bump);

    direction *= (0.4f + 0.6f * (1.0f - mtl_ss(0.5f, 1.0f, edge)));
    direction += 0.18f * (mtl_ss(0.1f, 0.2f, uv.y) * (1.0f - mtl_ss(0.2f, 0.4f, uv.y)));
    direction += 0.03f * (mtl_ss(0.1f, 0.2f, 1.0f - uv.y) * (1.0f - mtl_ss(0.2f, 0.4f, 1.0f - uv.y)));

    direction *= (0.5f + 0.5f * uv.y * uv.y);
    direction *= cw;
    direction -= t;

    f.direction = direction;
    f.bump = bump;
    f.edge = edge;
    f.diag_bl = diag_bl;
    f.diag_tl = diag_tl;
    return f;
}

// The material at uv (0..1 over the sheet, y down), premultiplied: vulpine_gpui_looks::metal::MetalLook::sample.
static float4 metal_material(float2 uv, float time, constant MetalParams &p) {
    float t = 0.3f * (time + 2.8f);
    float cw = p.look0.x * 2.0f;
    float contour = p.look1.y, distortion = p.look1.x, angle = p.look1.z;
    float noise = mtl_snoise(uv - t);
    MtlField f = mtl_field(uv, t, noise, cw, contour, distortion, angle);
    MtlField fx = mtl_field(uv + float2(MTL_TEXEL, 0.0f), t, noise, cw, contour, distortion, angle);
    MtlField fy = mtl_field(uv + float2(0.0f, MTL_TEXEL), t, noise, cw, contour, distortion, angle);
    float fw = abs(fx.direction - f.direction) + abs(fy.direction - f.direction);
    float edge = f.edge, bump = f.bump, direction = f.direction, diag_bl = f.diag_bl;

    const float fw_e = 0.002f;
    float2 uvc = clamp(uv, 0.0f, 1.0f);
    float2 mask = min(uvc, 1.0f - uvc);
    float raw_edge = clamp(1.0f - pow(mtl_ss(0.0f, 0.5f, mask.x), 0.25f) * pow(mtl_ss(0.0f, 0.5f, mask.y), 0.25f), 0.0f, 1.0f);
    float opacity = 1.0f - mtl_ss(0.9f - 2.0f * fw_e, 0.9f, raw_edge);

    float3 color1 = float3(0.98f, 0.98f, 1.0f);
    float3 color2 = float3(0.1f, 0.1f, 0.1f + 0.1f * mtl_ss(0.7f, 1.3f, f.diag_tl));

    float thin1 = 0.12f / cw * (1.0f - 0.4f * bump);
    float thin2 = 0.07f / cw * (1.0f + 0.4f * bump);
    float wide = 1.0f - thin1 - thin2;
    float3 w = float3(cw * thin1, cw * thin2, wide);

    float dispersion = clamp(1.0f - bump, 0.0f, 1.0f);
    float d_r = dispersion;
    d_r += 0.03f * bump * noise;
    d_r += 5.0f * (mtl_ss(-0.1f, 0.2f, uv.y) * (1.0f - mtl_ss(0.1f, 0.5f, uv.y))) * (mtl_ss(0.4f, 0.6f, bump) * (1.0f - mtl_ss(0.4f, 1.0f, bump)));
    d_r -= diag_bl;
    float d_b = dispersion * 1.3f;
    d_b += (mtl_ss(0.0f, 0.4f, uv.y) * (1.0f - mtl_ss(0.1f, 0.8f, uv.y))) * (mtl_ss(0.4f, 0.6f, bump) * (1.0f - mtl_ss(0.4f, 0.8f, bump)));
    d_b -= 0.2f * edge;
    d_r *= (p.look0.z / 20.0f);
    d_b *= (p.look0.w / 20.0f);

    float blur = p.look0.y / 15.0f;
    w[1] -= 0.02f * mtl_ss(0.0f, 1.0f, edge + bump);

    float r = mtl_changes(color1.r, color2.r, fract(direction + d_r), w, blur + fw, bump, p.tint.r, p.tint.a);
    float g = mtl_changes(color1.g, color2.g, fract(direction), w, blur + fw, bump, p.tint.g, p.tint.a);
    float b = mtl_changes(color1.b, color2.b, fract(direction - d_b), w, blur + fw, bump, p.tint.b, p.tint.a);

    float3 color = float3(r, g, b) * opacity;
    color += p.back.rgb * p.back.a * (1.0f - opacity);
    opacity = opacity + p.back.a * (1.0f - opacity);
    return float4(color, opacity);
}


// The metal family's liquid chrome as a flat material (vulpine_gpui_looks::metal::mercury, its twin; Mercury's chrome, this
// repository's own): seven lobes bend a mirror of a procedural studio; a platinum S-curve, a grazing sheen, crease lines
// with a bright lip, a thin-film fringe, highlights compressed by a tanh. Opaque.
static float3 mercury_studio(float3 d) {
    float l = 0.36f + (1.0f - 0.36f) * smoothstep(-0.7f, 0.85f, d.y);
    float band = (d.y + 0.08f) * 5.0f;
    l *= 1.0f - 0.45f * exp(-band * band);
    float3 key = normalize(float3(-0.5f, 0.65f, 0.55f));
    float3 fill = normalize(float3(0.8f, -0.05f, 0.6f));
    float k = 1.4f * exp(-6.0f * (1.0f - dot(d, key)));
    float f = 0.6f * exp(-5.0f * (1.0f - dot(d, fill)));
    float base = l + k;
    return float3(base * 0.94f + f * 0.7f, base * 0.98f + f * 0.85f, base * 1.06f + f * 1.15f);
}

static float4 mercury_material(float2 uv, float time, constant MetalParams &p) {
    const float2 ks[7] = { {2.3f, 0.7f}, {-1.1f, 2.6f}, {3.1f, -1.9f}, {0.6f, -3.4f}, {-2.9f, -1.2f}, {4.6f, 2.1f}, {-3.8f, 4.1f} };
    const float amps[7] = { 0.42f, 0.36f, 0.26f, 0.22f, 0.18f, 0.12f, 0.1f };
    const float rates[7] = { 0.21f, -0.17f, 0.29f, -0.23f, 0.13f, 0.31f, -0.27f };
    float2 q = float2((uv.x - 0.5f) * 3.2f * 1.3f, (uv.y - 0.5f) * 1.4f * 1.3f);
    float h = 0.0f;
    float2 g = float2(0.0f);
    for (int i = 0; i < 7; i++) {
        float phase = ks[i].x * q.x + ks[i].y * q.y + rates[i] * time + float(i) * 1.7f;
        h += amps[i] * sin(phase);
        g += amps[i] * cos(phase) * ks[i];
    }
    float s = 1.0f + 5.0f * 0.55f;
    float th = tanh(s * h);
    float nrm = 1.0f / tanh(s * 0.9f);
    float fold = th * nrm;
    float fslope = s * (1.0f - th * th) * nrm * length(g);
    float3 n = normalize(float3(-0.49f * g.x, -0.49f * g.y, 1.0f));
    float3 r = float3(2.0f * n.z * n.x, 2.0f * n.z * n.y, 2.0f * n.z * n.z - 1.0f);
    float3 env = mercury_studio(float3(r.x, -r.y, r.z));
    float lum = dot(env, float3(0.2126f, 0.7152f, 0.0722f));
    float lc = clamp(lum, 0.0f, 1.0f);
    float curved = lc + (lc * lc * (3.0f - 2.0f * lc) - lc) * 0.7f + max(lum - 1.0f, 0.0f);
    env *= curved / max(lum, 1e-3f);
    float cosv = clamp(n.z, 0.0f, 1.0f);
    float fres = 0.62f + 0.38f * pow(1.0f - cosv, 5.0f);
    float sheen = 0.21f * pow(1.0f - cosv, 3.0f);
    float line = exp(-fold * fold * 60.0f) * clamp(fslope * 0.05f, 0.0f, 1.0f);
    float lip_d = (fold - 0.18f) * 9.0f;
    float lip = 0.35f * exp(-lip_d * lip_d) * clamp(fslope * 0.04f, 0.0f, 1.0f);
    float thin = clamp(0.7f * line + 0.75f * pow(1.0f - cosv, 2.5f), 0.0f, 1.0f);
    float phase = 0.4f * h + 1.4f * (1.0f - cosv);
    float3 w = 0.5f + 0.5f * cos(6.2831853f * (float3(phase) + float3(0.0f, 0.333f, 0.667f)));
    float3 film = (float3(0.525f, 0.894f, 1.0f) * w.x + float3(0.29f, 0.455f, 1.0f) * w.y + float3(0.627f, 0.486f, 1.0f) * w.z)
        / max(w.x + w.y + w.z, 1e-3f);
    float amount = 0.4f * thin;
    float3 v = p.tint.rgb * env * fres + sheen;
    v *= 1.0f - 0.7f * line;
    v += lip;
    v += (v * film * 1.5f + film * 0.15f - v) * amount;
    return float4(tanh(v * 1.3f), 1.0f);
}

static float4 metal_any(float2 uv, float time, constant MetalParams &p) {
    return p.mode.y > 0.5f ? mercury_material(uv, time, p) : metal_material(uv, time, p);
}

// Whether the segment a..b crosses the box r (x0, y0, x1, y1): vulpine_gpui_looks::metal::frame::segment_hits.
static bool metal_segment_hits(float2 a, float2 b, float4 r) {
    float t0 = 0.0f, t1 = 1.0f;
    for (int axis = 0; axis < 2; axis++) {
        float d = b[axis] - a[axis];
        float lo = r[axis], hi = r[axis + 2];
        if (fabs(d) < 1e-6f) {
            if (a[axis] < lo || a[axis] > hi) return false;
        } else {
            float u0 = (lo - a[axis]) / d, u1 = (hi - a[axis]) / d;
            if (u0 > u1) { float t = u0; u0 = u1; u1 = t; }
            t0 = max(t0, u0);
            t1 = min(t1, u1);
            if (t0 > t1) return false;
        }
    }
    return true;
}

// The signed distance to a box at the origin, size px, with corners of radius r (negative inside).
static inline float metal_box(float2 q, float2 size, float r) {
    float2 half_size = size * 0.5f;
    float2 d = abs(q - half_size) - (half_size - r);
    return length(max(d, 0.0f)) + min(max(d.x, d.y), 0.0f) - r;
}

// A rounded clip group's coverage at p (device px), as GPUI's own fragments compute it (light.metal's light_coverage).
static float metal_coverage(float2 p, constant MetalClip &shape) {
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

static float metal_cov(texture2d<float> mask, sampler smp, float2 q, constant MetalParams &p) {
    return mask.sample(smp, (q + p.mask.zw) / p.mask.xy).r;
}

fragment float4 metal_fragment(MetalOut in [[stage_in]],
                               constant MetalParams &p [[buffer(0)]],
                               constant MetalClip *clips [[buffer(1)]],
                               texture2d<float> mask [[texture(0)]],
                               sampler smp [[sampler(0)]]) {
    float2 pt = (in.position.xy - p.origin) / p.scale;
    float2 q = pt;
    if (p.dent1.w > 0.5f) {
        float2 d = pt - p.dent0.xy;
        float q2 = dot(d, d);
        float gb = exp(-q2 / max(p.dent1.y, 1e-3f));
        // dent::membrane(pt, contact, sigma, -liquid): the liquid push away from the contact.
        float sigma = sqrt(max(p.dent1.z, 1e-3f) * 0.5f);
        float gl = exp(-q2 / (2.0f * sigma * sigma));
        float2 disp = p.dent0.zw * gb + (-d) * (-p.dent1.x) * gl;
        q = pt - disp;
    }
    float s = p.scale;
    float r = p.radius;
    float mode = p.mode.x;
    float4 out = float4(0.0f);
    float text_cov = 0.0f;
    if (mode > 1.5f) {
        // the badge: the material at 80 % over a white pill, a clean core, the white inner glow
        float edge = metal_box(q, p.size, r);
        float cover = clamp(0.5f - edge * s, 0.0f, 1.0f);
        if (cover > 0.0f) {
            float4 m = metal_any(p.sheet.xy + q * p.sheet.zw, p.ring.y, p);
            float k = 0.8f * p.opacity;
            float2 e2 = (q - 0.5f * p.size) / (0.49f * p.size);
            float core = 0.94f * (1.0f - smoothstep(0.46f, 1.46f, length(e2)));
            float glow = 0.41f * min(exp(edge / 4.0f), 1.0f);
            float3 over = m.rgb * k + (1.0f - m.a * k);
            float3 cored = over + (1.0f - over) * core;
            out = float4((cored + (1.0f - cored) * glow) * cover, cover);
        }
    } else if (mode > 0.5f) {
        // a text: the material inside the glyphs, the top edge shaded and the bottom edge lit (the inner shadow)
        float c = clamp(metal_cov(mask, smp, pt, p), 0.0f, 1.0f);
        text_cov = c;
        if (c > 0.0f) {
            float4 m = metal_any(p.sheet.xy + pt * p.sheet.zw, p.ring.y, p);
            float k = c * p.opacity;
            out = m * k;
            float above = clamp(metal_cov(mask, smp, pt + float2(0.0f, -1.0f), p), 0.0f, 1.0f);
            float below = clamp(metal_cov(mask, smp, pt + float2(0.0f, 1.0f), p), 0.0f, 1.0f);
            float shade = 1.0f - 0.8f * p.mode.z * max(c - above, 0.0f);
            float lift = 0.25f * p.mode.z * max(c - below, 0.0f);
            out.rgb = out.rgb * shade + lift * k;
        }
    } else {
        float cover = clamp(0.5f - metal_box(q, p.size, r) * s, 0.0f, 1.0f);
        float width = p.ring.x;
        if (width > 0.0f) {
            float inner = metal_box(q - width, max(p.size - 2.0f * width, 0.0f), max(r - width, 0.0f));
            cover *= clamp(0.5f + inner * s, 0.0f, 1.0f);
        }
        if (cover > 0.0f) {
            float2 uv = p.sheet.xy + q * p.sheet.zw;
            out = metal_any(uv, p.ring.y, p) * (cover * p.opacity);
            out.rgb = mix(out.rgb, 0.55f * p.tint.rgb * out.a, p.ring.z);
        }
        // metal-fx's inner shadow inside the rim
        if (width > 0.0f && p.mode.z > 0.0f) {
            float inner = metal_box(q - width, max(p.size - 2.0f * width, 0.0f), max(r - width, 0.0f));
            if (inner < 0.0f) {
                float a = p.mode.z * 0.45f * exp(inner / 2.5f);
                out.a += a * (1.0f - out.a);
            }
        }
    }
    // the cursor light, on the metal only
    if (p.light.w > 0.0f) {
        float2 d = pt - p.light.xy;
        float sg = max(p.light.z, 0.5f);
        out.rgb += out.a * p.light.w * exp(-dot(d, d) / (2.0f * sg * sg)) * 0.8f;
    }
    // the reflection: as strong as the source is near, none behind the occluder; a text keeps its own ink elsewhere
    if (p.refl.z > 0.5f) {
        float dx = max(max(p.src.x - pt.x, pt.x - p.src.z), 0.0f);
        float dy = max(max(p.src.y - pt.y, pt.y - p.src.w), 0.0f);
        float sg = max(p.refl.x, 1.0f);
        float wgt = max(p.refl.y, 0.0f) * exp(-(dx * dx + dy * dy) / (2.0f * sg * sg));
        if (p.refl.w > 0.5f && metal_segment_hits(pt, 0.5f * (p.src.xy + p.src.zw), p.occ)) wgt = 0.0f;
        if (mode > 0.5f && mode < 1.5f) {
            float4 base = float4(p.ink.rgb * p.ink.a * text_cov, p.ink.a * text_cov);
            out = base + (out - base) * wgt;
        } else {
            out *= wgt;
        }
    }
    if (p.glow0.w > 0.5f) {
        float2 d = pt - p.glow0.xy;
        float d2 = dot(d, d);
        float g = p.glow2.z * exp(-d2 / (2.0f * p.glow2.x * p.glow2.x)) + p.glow2.w * exp(-d2 / (2.0f * p.glow2.y * p.glow2.y));
        out.rgb += p.glow1.rgb * (g * clamp(p.glow0.z, 0.0f, 1.0f));
    }
    float clip = 1.0f;
    for (uint i = 0; i < p.clips; ++i) clip = min(clip, metal_coverage(in.position.xy, clips[i]));
    return out * clip;
}

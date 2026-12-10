// The wave's stage: one screen carried into the next by a single front, drawn on the in-frame GPU painter's own pass
// (vulpine_gpui_components::wave_stage). After Libraries.dev distortion-waves (MIT; Copyright (c) 2026 Jakub Antalik;
// LICENSE-distortion-waves beside this crate): DistortionWaveShaders.metal's fieldAt, waveLens, waveBlurMask and
// waveBand, ported from SwiftUI's layer and colour effects to one fragment over two textures: the page left (held since
// the change) and the page come to (copied from this frame), each mipmapped so the progressive blur is one
// level-of-detail read instead of upstream's stacked blurred copies.
//
// Everything the wave does is read from the same signed distance to its front (d > 0 not reached, d = 0 the front,
// d < 0 passed): the swell, the blur and the colour cannot drift apart. The field is vulpine_gpui_motion::wavefront's
// (Front::packed, its CPU twin is wavefront::field).
//
// field: 0 originX, 1 originY, 2 spine, 3 radius, 4 squash, 5 time, 6 energy, 7 swell, 8 width, 9 height,
//        10 gravity, 11 glow, 12 clearRadius, 13 rim, 14 tilt, 15 ring, 16 hold, 17 launched, 18 hairClearRadius

#include <metal_stdlib>
using namespace metal;

struct WaveParams {
    float4 region;   // the copied region's top left (device px) and its size (px)
    float4 pane;     // the pane's top left (device px), the scale (px a pt), the mode (0 the wave, 1 a plain fade)
    float4 lens;     // amplitude, lens width, aberration, swap (1: the page left plays the side the wave reveals)
    float4 blur;     // blur, ahead, behind, the fade's progress
    float4 band;     // lead, tail, strength, rim width
    float4 rim;      // rim softness, corner radius, unevenness, pulse
    float4 hair;     // hairline width, opacity, white, the paint's opacity
    float4 counts;   // palette floats, lump floats, the deepest mip level, the empty page (0 none, 1 left, 2 come)
};

struct WaveOut {
    float4 position [[position]];
};

vertex WaveOut wave_vertex(uint vid [[vertex_id]]) {
    const float2 corners[6] = {
        float2(-1.0, -1.0), float2(1.0, -1.0), float2(-1.0, 1.0),
        float2(-1.0, 1.0), float2(1.0, -1.0), float2(1.0, 1.0),
    };
    WaveOut out;
    out.position = float4(corners[vid], 0.0, 1.0);
    return out;
}

constant float coverZone = 60.0;

static float heldAt(float2 p, constant float *f) {
    float hold = f[16];
    if (hold <= 0.0) return 1.0;
    return smoothstep(hold * 0.9, hold * 1.8, length(p - float2(f[0], f[1])));
}

struct Field {
    float d;
    float2 n;
    float2 q;
    float2 raw;
    float g;
};

static Field fieldAt(float2 p, constant float *f) {
    float2 raw = p - float2(f[0], f[1]);
    float cs = cos(f[14]), sn = sin(f[14]);
    float2 q = float2(cs * raw.x + sn * raw.y, -sn * raw.x + cs * raw.y);
    float spine = f[2], radius = f[3], squash = f[4], time = f[5], swell = f[7];
    float mx = q.x * squash;
    float2 v = float2(max(abs(mx) - spine, 0.0), q.y);
    float l = max(length(v), 1e-3);
    float2 grad = float2(v.x * sign(q.x) * squash, v.y) / l;
    float g = max(length(grad), 1e-3);
    float bend;
    if (f[15] > 0.5) {
        float a = atan2(q.y, q.x);
        bend = 0.62 * sin(2.0 * a + time * 1.1) + 0.38 * sin(3.0 * a - time * 1.5 + 1.7);
    } else {
        float s = mx * 0.0058;
        bend = 0.62 * sin(s + time * 1.1) + 0.38 * sin(s * 2.1 - time * 1.5 + 1.7);
    }
    float2 n = grad / g;
    Field out;
    out.d = (l - radius) / g + swell * bend;
    out.n = float2(cs * n.x - sn * n.y, sn * n.x + cs * n.y);
    out.q = q;
    out.raw = raw;
    out.g = g;
    return out;
}

// A pane point read from a page's copy, at a level of detail (the blur).
static float4 readAt(texture2d<float> page, sampler s, constant WaveParams &u, float2 p, float lod) {
    float2 px = p * u.pane.z + u.pane.xy - u.region.xy;
    float2 uv = clamp(px, float2(0.5), u.region.zw - 0.5) / u.region.zw;
    return page.sample(s, uv, level(lod));
}

constant int spectrumSamples = 5;
constant float3 spectrum[spectrumSamples] = {
    float3(0.571, 0.000, 0.000),
    float3(0.343, 0.206, 0.000),
    float3(0.086, 0.588, 0.086),
    float3(0.000, 0.206, 0.343),
    float3(0.000, 0.000, 0.571),
};

// One side of the transition through the swell (upstream's waveLens), its progressive blur (waveBlurMask) read as a
// mip level: content rises once as the swell passes; gravity pulls everything toward the source before the launch;
// the colours part along the way a pixel moved, in proportion to how far.
static float4 lensed(texture2d<float> page, sampler s, constant WaveParams &u, constant float *f, float2 p, Field w) {
    float energy = f[6], gravity = f[10];
    float width = u.lens.y;
    float k = w.d / (width * (w.d > 0.0 ? 0.85 : 1.5));
    float lift = exp(-k * k);
    float r = max(length(w.raw), 1.0);
    float held = heldAt(p, f);
    float2 swollen = w.n * energy * u.lens.x * lift * held;
    float2 inward = w.raw / r;
    float2 at = p - swollen + inward * gravity * exp(-r / 900.0) * held;
    float2 split = (swollen - inward * gravity * exp(-r / 240.0) * held) * u.lens.z;
    float b = w.d / (w.d > 0.0 ? u.blur.y : u.blur.z);
    float radius = energy * u.blur.x * exp(-b * b) * held;
    float lod = radius > 0.5 ? clamp(log2(radius * u.pane.z * 0.8), 0.0, u.counts.z) : 0.0;
    if (dot(split, split) < 0.0625) {
        return readAt(page, s, u, at, lod);
    }
    float4 out = float4(0.0);
    for (int i = 0; i < spectrumSamples; i++) {
        float along = float(i) / float(spectrumSamples - 1) * 2.0 - 1.0;
        float4 c = readAt(page, s, u, at + split * along, lod);
        out += float4(c.rgb * spectrum[i], c.a / float(spectrumSamples));
    }
    return out;
}

static float3 oklabToSRGB(float3 c) {
    float l = c.x + 0.3963377774 * c.y + 0.2158037573 * c.z;
    float m = c.x - 0.1055613458 * c.y - 0.0638541728 * c.z;
    float s = c.x - 0.0894841775 * c.y - 1.2914855480 * c.z;
    l = l * l * l; m = m * m * m; s = s * s * s;
    float3 lin = clamp(float3(
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s
    ), 0.0, 1.0);
    return mix(12.92 * lin, 1.055 * pow(lin, float3(1.0 / 2.4)) - 0.055, step(float3(0.0031308), lin));
}

static float sq(float x) { return x * x; }

// A rect with continuous corners (upstream's: the curve starts 1.53 radii from the corner).
static float continuousRectSDF(float2 p, float2 halfSize, float radius) {
    float a = min(radius * 1.528665, min(halfSize.x, halfSize.y));
    float2 q = abs(p) - (halfSize - a);
    if (q.x <= 0.0 || q.y <= 0.0) {
        return max(abs(p.x) - halfSize.x, abs(p.y) - halfSize.y);
    }
    const float n = 3.26;
    float2 uu = q / max(a, 1e-4);
    float norm = pow(pow(uu.x, n) + pow(uu.y, n), 1.0 / n);
    float2 g = pow(uu / max(norm, 1e-4), float2(n - 1.0));
    return (norm - 1.0) * a / max(length(g), 1e-3);
}

// Where a point is along the pane's rounded-rect edge: clockwise from the top centre, pt; .y the perimeter.
static float2 perimeterAt(float2 p, float2 halfSize, float r) {
    float ex = max(halfSize.x - r, 0.0);
    float ey = max(halfSize.y - r, 0.0);
    float arc = 0.5 * M_PI_F * r;
    float P = 4.0 * (ex + ey + arc);
    float ax = fabs(p.x), ay = fabs(p.y);
    if (ax > ex && ay > ey) {
        float2 v = p - float2(copysign(ex, p.x), copysign(ey, p.y));
        float a, base;
        if (p.x >= 0.0 && p.y < 0.0) { a = atan2(v.x, -v.y);  base = ex; }
        else if (p.x >= 0.0)         { a = atan2(v.y, v.x);   base = ex + arc + 2.0 * ey; }
        else if (p.y >= 0.0)         { a = atan2(-v.x, v.y);  base = 3.0 * ex + 2.0 * arc + 2.0 * ey; }
        else                         { a = atan2(-v.y, -v.x); base = 3.0 * ex + 3.0 * arc + 4.0 * ey; }
        return float2(base + r * clamp(a, 0.0, 0.5 * M_PI_F), P);
    }
    bool side = ax > ex ? true : (ay > ey ? false : (halfSize.x - ax) < (halfSize.y - ay));
    if (side) {
        return float2(p.x >= 0.0 ? ex + arc + (p.y + ey) : 3.0 * ex + 3.0 * arc + 2.0 * ey + (ey - p.y), P);
    }
    return float2(p.y < 0.0 ? (p.x >= 0.0 ? p.x : P + p.x) : ex + 2.0 * arc + 2.0 * ey + (ex - p.x), P);
}

static float rimThickness(float s, float P, constant float *lumps, int count) {
    float t = 0.08;
    for (int i = 0; i + 2 < count; i += 3) {
        float ds = s - lumps[i];
        ds -= P * rint(ds / P);
        t += lumps[i + 2] * exp(-sq(ds / lumps[i + 1]));
    }
    return t / 1.0498;
}

static float dither(float2 p) {
    return fract(52.9829189 * fract(dot(p, float2(0.06711056, 0.00583715)))) - 0.5;
}

static float3 paletteAt(constant float *palette, int count, float x0) {
    float x = fract(x0) * float(count);
    int i = min(int(x), count - 1);
    int j = (i + 1) % count;
    float m = fract(x);
    m = m * m * (3.0 - 2.0 * m);
    return mix(
        float3(palette[i * 3], palette[i * 3 + 1], palette[i * 3 + 2]),
        float3(palette[j * 3], palette[j * 3 + 1], palette[j * 3 + 2]),
        m
    );
}

// The wave's colour (upstream's waveBand), premultiplied: the band riding the front (the palette flowing along it, a
// warm fringe ahead, a cool one behind) and the rim it leaves on the pane's edges with a hairline on the glass.
static float4 band(float2 p, constant WaveParams &u, constant float *f, constant float *palette, int pc,
                   constant float *lumps, int lumpCount) {
    float glow = f[11], rim = f[13];
    float lead = u.band.x, tail = u.band.y, strength = u.band.z, rimWidth = u.band.w;
    float rimSoftness = u.rim.x, cornerRadius = u.rim.y, unevenness = u.rim.z, pulse = u.rim.w;
    float hairWidth = u.hair.x, hairOpacity = u.hair.y, hairWhite = u.hair.z;
    float2 size = float2(f[8], f[9]);
    float2 c = p - size * 0.5;
    float inset = max(-continuousRectSDF(c, size * 0.5, cornerRadius), 0.0);
    bool nearEdge = rim > 0.0 && inset < max(rimWidth * 2.2 * (1.0 + 1.9 * unevenness), hairWidth * 0.5 + 0.75);
    if (glow <= 0.0 && !nearEdge) return float4(0.0);

    Field w = fieldAt(p, f);
    float d = w.d, time = f[5];
    bool ring = f[15] > 0.5;
    float turn = atan2(w.q.y, w.q.x);
    float along = w.q.x * 0.0068;
    float lobes = ring
        ? 0.5 + 0.5 * sin(2.0 * turn + time * 1.4) * cos(turn - time * 0.7 + 1.2)
        : 0.5 + 0.5 * sin(along * 1.3 + time * 1.4) * cos(along * 0.6 - time * 0.7 + 1.2);
    float bandA = 0.0;
    if (glow > 0.0 && d < lead) {
        if (d >= 0.0) {
            float k = 1.0 - d / lead;
            bandA = k * k * k * (k * (k * 6.0 - 15.0) + 10.0);
        } else {
            bandA = pow(1.0 - clamp(-d / (tail * mix(0.6, 1.3, lobes)), 0.0, 1.0), 2.3);
        }
        bandA *= glow * strength * mix(0.6, 1.0, exp(-inset / 140.0)) * heldAt(p, f);
    }

    float around = atan2(c.y / size.y, c.x / size.x);
    float rimA = 0.0, hairA = 0.0, shimmer = 0.5;
    if (nearEdge) {
        float2 edge = perimeterAt(c, size * 0.5, cornerRadius);
        float thickness = 1.0;
        if (unevenness > 0.0) {
            thickness = max(1.0 + (rimThickness(edge.x, edge.y, lumps, lumpCount) - 1.0) * unevenness, 0.04);
        }
        float hug = exp(-sq(inset / (rimWidth * thickness)));
        float reached = 1.0 - smoothstep(-lead * 0.7, lead * 0.5, d);
        float kept = smoothstep(-rimSoftness, rimSoftness, d + (f[3] - f[12]) / w.g);
        shimmer = 0.5 + 0.5 * sin(time * 3.4 - edge.x / edge.y * 4.0 * M_PI_F);
        rimA = hug * reached * kept * rim * mix(1.0, 0.7 + 0.3 * shimmer, pulse);
        if (hairWidth > 0.0) {
            float line = 1.0 - smoothstep(hairWidth * 0.5, hairWidth * 0.5 + 0.75, inset);
            float hairKept = smoothstep(-rimSoftness, rimSoftness, d + (f[3] - f[18]) / w.g);
            hairA = line * reached * hairKept * rim * hairOpacity
                * mix(0.5, 1.0, smoothstep(0.1, 1.5, thickness))
                * mix(1.0, 0.55 + 0.45 * shimmer, pulse);
        }
    }

    float a = 1.0 - (1.0 - bandA) * (1.0 - rimA);
    float total = 1.0 - (1.0 - a) * (1.0 - hairA);
    if (total <= 0.0005) return float4(0.0);

    int n = pc / 3 - 2;
    float flow = 0.62 + (ring ? turn / (2.0 * M_PI_F) : along * 0.2) + time * 0.13 + d * 0.0015
        + (ring ? 0.0 : 0.05 * sin(w.q.y * 0.009 + time));
    float3 lab = paletteAt(palette, n, flow);
    float3 warm = float3(palette[n * 3], palette[n * 3 + 1], palette[n * 3 + 2]);
    float3 cool = float3(palette[n * 3 + 3], palette[n * 3 + 4], palette[n * 3 + 5]);
    lab = mix(lab, warm, 0.5 * exp(-sq((d - 30.0) / 50.0)));
    lab = mix(lab, cool, 0.5 * exp(-sq((d + 84.0) / 72.0)));
    lab.yz *= 1.22;
    lab = mix(lab, float3(0.99, 0.0, 0.0), 0.7 * exp(-sq((d + 8.0) / 26.0)));
    float3 rimLab = paletteAt(palette, n, around / (2.0 * M_PI_F) + time * (0.12 + 0.25 * pulse) + inset * 0.0012);
    rimLab.yz *= 1.1;
    lab = mix(lab, rimLab, rimA / (rimA + bandA + 1e-4));
    float3 rgb = oklabToSRGB(lab);
    if (hairA > 0.0) {
        float3 hair = mix(oklabToSRGB(rimLab), float3(1.0), hairWhite * (0.5 + 0.5 * shimmer));
        rgb = (rgb * a * (1.0 - hairA) + hair * hairA) / total;
    }
    float noise = dither(p) * 2.0 / 255.0;
    return float4(clamp(rgb * total + noise, 0.0, 1.0), clamp(total + noise, 0.0, 1.0));
}

// How much of a point lies inside the pane's rounded outline (an opening or a closing draws the colour over the
// desktop, so nothing may spill past the window's corners).
static float insidePane(float2 p, constant WaveParams &u, constant float *f) {
    float2 halfSize = float2(f[8], f[9]) * 0.5;
    float r = min(u.rim.y, min(halfSize.x, halfSize.y));
    float2 q = abs(p - halfSize) - (halfSize - r);
    float d = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
    return clamp(0.5 - d * u.pane.z, 0.0, 1.0);
}

fragment float4 wave_stage(
    WaveOut in [[stage_in]],
    constant WaveParams &u [[buffer(0)]],
    constant float *f [[buffer(1)]],
    constant float *palette [[buffer(2)]],
    constant float *lumps [[buffer(3)]],
    texture2d<float> left [[texture(0)]],
    texture2d<float> come [[texture(1)]],
    sampler s [[sampler(0)]]
) {
    float2 p = (in.position.xy - u.pane.xy) / u.pane.z;
    // One page may be nothing (1 the page left: an opening; 2 the page come to: a closing); it reads clear.
    float empty = u.counts.w;
    bool leftEmpty = empty > 0.5 && empty < 1.5, comeEmpty = empty > 1.5;
    if (u.pane.w > 0.5) {
        // Reduce Motion: a plain fade from the page left to the page come to.
        float4 a = leftEmpty ? float4(0.0) : readAt(left, s, u, p, 0.0);
        float4 b = comeEmpty ? float4(0.0) : readAt(come, s, u, p, 0.0);
        return mix(a, b, clamp(u.blur.w, 0.0, 1.0)) * u.hair.w;
    }
    Field w = fieldAt(p, f);
    bool swap = u.lens.w > 0.5;
    // Side +1 is what the wave leaves behind it (ahead of the front), side -1 what it reveals.
    float cover = f[17] > 0.5 ? smoothstep(-coverZone, coverZone, w.d) : 1.0;
    float4 ahead = float4(0.0), behind = float4(0.0);
    // Which side shows which page: the forward wave leaves the page left ahead of it; swapped, the page come to.
    bool aheadEmpty = swap ? comeEmpty : leftEmpty, behindEmpty = swap ? leftEmpty : comeEmpty;
    if (cover > 0.0 && !aheadEmpty) {
        ahead = swap ? lensed(come, s, u, f, p, w) : lensed(left, s, u, f, p, w);
    }
    if (cover < 1.0 && !behindEmpty) {
        behind = swap ? lensed(left, s, u, f, p, w) : lensed(come, s, u, f, p, w);
    }
    float4 page = ahead * cover + behind * (1.0 - cover);
    float4 colour = band(p, u, f, palette, int(u.counts.x), lumps, int(u.counts.y));
    float inside = empty > 0.5 ? insidePane(p, u, f) : 1.0;
    return (colour + page * (1.0 - colour.a)) * u.hair.w * inside;
}

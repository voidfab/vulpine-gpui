// Opal: the Aura's spectrum and light painter on their own, for any look or layer to call. Ported
// from Libraries.dev's packages/voice-ring (light.ts's painter and smoothSpectrum, aura.ts's SPECTRUM; MIT, Copyright
// (c) 2026 Jakub Antalik; the notice is libs/gpui/gpui-orb-styles/LICENSE-voice-ring). Rust's twin and the API's words
// are src/opal.rs.
//
// Nothing here knows an orb: a caller brings a ramp (up to nine stops round a ring, its colours display values) and a
// distance to whatever it strokes, and gets light back.
//
// - The spectrum (`opal_spectrum`): the stops eased round the ring on a cubic Hermite in OKLab, each stop's slope from
//   its neighbours (smoothSpectrum), then graded (hues turned, colourfulness scaled). `wide` 1 keeps the colour in
//   Display P3 (extended sRGB values, for a float target a P3 window shows), 0 clips it into sRGB.
// - The light (`opal_glow`, `opal_line`, `opal_hot`, `opal_light`): the painter's halo (four very wide, very
//   faint bands, in units of the stroke's size) and bloom (three bands hugging the line), softened by a gaussian; the
//   crisp core; the teal fringe outside and the deep blue one inside; the white hot spot's falloff; summed as light is.
// - The ramps (`opal_ramp`): today's Aura spectrum (gold at the crown), the warm ramp (the vulpine orange beside the
//   coral) and the crown ramp (the vulpine orange in place of the gold), the vulpine orange passed in so a host can hand
//   a P3 window its real orange.

const OPAL_PI: f32 = 3.1415927;
// The chromatic fringes (light.ts's FRINGE_OUT and FRINGE_IN).
const OPAL_FRINGE_OUT: vec3f = vec3f(0.470588, 0.909804, 0.839216);
const OPAL_FRINGE_IN: vec3f = vec3f(0.250980, 0.282353, 1.000000);
// aura.ts's SPECTRUM, clockwise from the crown: gold, coral, pink, violet, blue, azure, lilac, rose.
const OPAL_GOLD: vec3f = vec3f(1.000000, 0.588235, 0.352941);
const OPAL_CORAL: vec3f = vec3f(1.000000, 0.431373, 0.470588);
const OPAL_PINK: vec3f = vec3f(1.000000, 0.313725, 0.666667);
const OPAL_VIOLET: vec3f = vec3f(0.745098, 0.313725, 1.000000);
const OPAL_BLUE: vec3f = vec3f(0.352941, 0.360784, 1.000000);
const OPAL_AZURE: vec3f = vec3f(0.235294, 0.517647, 1.000000);
const OPAL_LILAC: vec3f = vec3f(0.666667, 0.352941, 1.000000);
const OPAL_ROSE: vec3f = vec3f(0.941176, 0.407843, 0.647059);
// The vulpine orange on an 8-bit surface (#ff5a00); a P3 window is handed display-p3 (1, 0.4, 0.06) instead.
const OPAL_VULPINE: vec3f = vec3f(1.000000, 0.352941, 0.000000);

// A ramp: up to nine stops, each its place round the ring (0..1, rising) and its colour.
struct OpalRamp {
    color: array<vec3f, 9>,
    at: array<f32, 9>,
    count: i32,
};

// Today's Aura spectrum (0), the warm ramp (1: the orange at 0.06, between the gold and the coral) or the crown ramp
// (2: the orange in the gold's place), with `accent` the orange this surface can show.
fn opal_ramp(kind: i32, accent: vec3f) -> OpalRamp {
    var r: OpalRamp;
    let tail = array<vec3f, 7>(OPAL_CORAL, OPAL_PINK, OPAL_VIOLET, OPAL_BLUE, OPAL_AZURE, OPAL_LILAC, OPAL_ROSE);
    let tail_at = array<f32, 7>(0.12, 0.24, 0.4, 0.58, 0.74, 0.84, 0.93);
    var k = 0;
    if kind == 1 {
        r.color[0] = OPAL_GOLD;
        r.at[0] = 0.0;
        r.color[1] = accent;
        r.at[1] = 0.06;
        k = 2;
    } else {
        r.color[0] = select(OPAL_GOLD, accent, kind == 2);
        r.at[0] = 0.0;
        k = 1;
    }
    for (var i = 0; i < 7; i++) {
        r.color[k + i] = tail[i];
        r.at[k + i] = tail_at[i];
    }
    r.count = k + 7;
    return r;
}

fn opal_lin(c: f32) -> f32 {
    let a = abs(c);
    if a <= 0.04045 {
        return c / 12.92;
    }
    return sign(c) * pow((a + 0.055) / 1.055, 2.4);
}

fn opal_gam(c: f32) -> f32 {
    let a = abs(c);
    if a <= 0.0031308 {
        return 12.92 * c;
    }
    return sign(c) * (1.055 * pow(a, 1.0 / 2.4) - 0.055);
}

fn opal_cbrt(x: f32) -> f32 {
    return sign(x) * pow(abs(x), 1.0 / 3.0);
}

fn opal_to_lab(c: vec3f) -> vec3f {
    let r = opal_lin(c.r);
    let g = opal_lin(c.g);
    let b = opal_lin(c.b);
    let l = opal_cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    let m = opal_cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    let s = opal_cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    return vec3f(
        0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s
    );
}

// OKLab to display values: clipped into sRGB (`wide` 0), or into Display P3 and written as extended sRGB (`wide` 1).
fn opal_from_lab(c: vec3f, wide: f32) -> vec3f {
    let l = pow(c.x + 0.3963377774 * c.y + 0.2158037573 * c.z, 3.0);
    let m = pow(c.x - 0.1055613458 * c.y - 0.0638541728 * c.z, 3.0);
    let s = pow(c.x - 0.0894841775 * c.y - 1.291485548 * c.z, 3.0);
    let lin = vec3f(
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s
    );
    var k = clamp(lin, vec3f(0.0), vec3f(1.0));
    if wide > 0.5 {
        // linear sRGB to linear Display P3, clipped there, and back
        let p3 = vec3f(
            0.8224621 * lin.r + 0.177538 * lin.g,
            0.0331941 * lin.r + 0.9668058 * lin.g,
            0.0170827 * lin.r + 0.0723974 * lin.g + 0.9105199 * lin.b
        );
        let q = clamp(p3, vec3f(0.0), vec3f(1.0));
        k = vec3f(
            1.2249401 * q.r - 0.2249404 * q.g,
            -0.0420569 * q.r + 1.0420571 * q.g,
            -0.0196376 * q.r - 0.0786361 * q.g + 1.0982735 * q.b
        );
    }
    return vec3f(opal_gam(k.r), opal_gam(k.g), opal_gam(k.b));
}

// Where stop `i` (any integer, laps counted) of a ramp sits round the ring.
fn opal_pos(r: OpalRamp, i: i32) -> f32 {
    let n = r.count;
    var at = r.at;
    return at[((i % n) + n) % n] + floor(f32(i) / f32(n));
}

fn opal_lab(r: OpalRamp, i: i32) -> vec3f {
    let n = r.count;
    var color = r.color;
    return opal_to_lab(color[((i % n) + n) % n]);
}

// The ramp's colour at `o` round the ring (0..1 from its start; any value, it wraps), its hues turned by `hue` degrees
// and its colourfulness scaled by `chroma`.
fn opal_spectrum(r: OpalRamp, o_in: f32, hue: f32, chroma: f32, wide: f32) -> vec3f {
    let o = fract(o_in);
    var i = 0;
    for (var j = 1; j < r.count; j++) {
        if opal_pos(r, j) <= o {
            i = j;
        }
    }
    let h = opal_pos(r, i + 1) - opal_pos(r, i);
    let t = (o - opal_pos(r, i)) / h;
    let a = opal_lab(r, i);
    let b = opal_lab(r, i + 1);
    let ma = (b - opal_lab(r, i - 1)) / (opal_pos(r, i + 1) - opal_pos(r, i - 1));
    let mb = (opal_lab(r, i + 2) - a) / (opal_pos(r, i + 2) - opal_pos(r, i));
    let t2 = t * t;
    let t3 = t2 * t;
    let lab = (2.0 * t3 - 3.0 * t2 + 1.0) * a + (t3 - 2.0 * t2 + t) * h * ma + (-2.0 * t3 + 3.0 * t2) * b
        + (t3 - t2) * h * mb;
    let c = cos(hue * OPAL_PI / 180.0);
    let s = sin(hue * OPAL_PI / 180.0);
    let ab = vec2f(lab.y * c - lab.z * s, lab.y * s + lab.z * c) * chroma;
    return opal_from_lab(vec3f(lab.x, ab), wide);
}

// A stroke of half width `w` at distance `d`, blurred by a gaussian of `soft` (the glow layer's blur): the box's
// convolution, erf by its tanh approximation. The arguments are held to +-30: a Mac's fast tanh (exp(2x) over and
// under) overflows past about 44 to a NaN (the M2 Max painted Meridian's centre black, a fine bloom read far from every
// line). tanh is exactly +-1 in f32 well before 30 and its exp(60) is finite, so every argument under 30 draws as
// before (Aura and Aura mono render byte for byte as they did; +-10 moved one pixel a level in a few frames).
fn opal_box(d: f32, w: f32, soft: f32) -> f32 {
    let k = 1.2025 / (soft * 1.4142136);
    return 0.5 * (tanh(clamp(k * (w - d), -30.0, 30.0)) + tanh(clamp(k * (w + d), -30.0, 30.0)));
}

// A crisp stroke of half width `w` at distance `d`, antialiased over the pixel `px` (thinner than a pixel, fainter).
fn opal_line(d: f32, w: f32, px: f32) -> f32 {
    return clamp(0.5 + (w - d) / px, 0.0, 1.0) * min(1.0, 2.0 * w / px);
}

// The glow of one stroke at distance `dist`: the halo's four bands (widths in units of `size`, the stroke's own scale,
// a ring's radius) at strength `halo`, and the bloom's three hugging the line (widths in units of `line`) at
// strength `bloom` times the stroke's light `lit`, all softened by `soft`.
fn opal_glow(dist: f32, size: f32, line: f32, soft: f32, halo: f32, bloom: f32, lit: f32) -> f32 {
    return halo * (0.045 * opal_box(dist, 0.35 * size, soft) + 0.075 * opal_box(dist, 0.21 * size, soft)
        + 0.11 * opal_box(dist, 0.12 * size, soft) + 0.16 * opal_box(dist, 0.06 * size, soft))
        + bloom * lit * (0.05 * opal_box(dist, 8.0 * line, soft) + 0.11 * opal_box(dist, 4.0 * line, soft)
        + 0.2 * opal_box(dist, 2.0 * line, soft));
}

// The hot spot's falloff (light.ts's radial gradient: 1 at its centre, 0.45 at 0.35 of its radius, 0 at its edge).
fn opal_hot(r: f32) -> f32 {
    if r < 0.35 {
        return mix(1.0, 0.45, r / 0.35);
    }
    return mix(0.45, 0.0, clamp((r - 0.35) / 0.65, 0.0, 1.0));
}

// The light summed as light is (canvas 'lighter'), premultiplied: the spectrum's `color` through the glow and the core,
// the two fringes in their own colours, the hot spot white; alpha the light's own sum.
fn opal_light(color: vec3f, glow: f32, core: f32, outer: f32, inner: f32, spot: f32) -> vec4f {
    let rgb = color * (glow + core) + OPAL_FRINGE_OUT * outer + OPAL_FRINGE_IN * inner + vec3f(spot);
    let a = clamp(glow + core + outer + inner + spot, 0.0, 1.0);
    return vec4f(rgb, a);
}

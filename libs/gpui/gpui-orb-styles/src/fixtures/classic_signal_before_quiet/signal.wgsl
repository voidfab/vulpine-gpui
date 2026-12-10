// Signal (this repository's). The web Glyph's Signal look on the registry's face; see src/styles/signal.rs.
//
// - The body: a lit sphere cut into `bands` horizontal bands (a `gap` of each is dark), the shade colour in the shadow
//   and the light colour in the light, a cyan and magenta fringe on the rim. Drawn small (a band under three pixels),
//   it is cut into a third as many bands: the quantizer follows the target's size, never a state.
// - The motion, every offset scaled by (1 - still) so a Reduce Motion face draws the bands still: a slow wave down the
//   bands and each band sliding on its own with the voice's level, both on the integrated `drift` clock; each onset
//   (`kick`, pinned by the face) tears it, the two or three bands its wandering pick lands on thrown sideways and the
//   channels split.
// - The states, by the weights: listening, the bands thicken with the user's level (the gap closes); thinking, a scan
//   line runs down the bands on the `scan` clock; speaking, the agent's level drives the light and the slide.
// - The mic off (`mute`, 1 while the mic is off, gliding): no signal. The still sphere's light through the web look's
//   4 x 4 ordered dither, in its no-signal grey, on cells of whole pixels (about two at the Glyph's 260 px stage), so
//   the dots never crawl. The bands give way to it cell by cell in a second dither order as `mute` rises.
// - Clocks enter only as additive phase inside sin/cos: nothing steps.
// - Surface-lit and band-masked, so alpha is coverage: premultiplied output.

const SG_TAU: f32 = 6.2831853;
// The fringe's two lights (the web look's: night glass's cyan and magenta), on the rim only.
const SG_CYAN: vec3f = vec3f(0.2196, 0.8824, 1.0);
const SG_MAGENTA: vec3f = vec3f(1.0, 0.2392, 0.7961);
// The no-signal grey (the web look's SIGNAL_NOSIGNAL, #8a8a8a).
const SG_NOSIGNAL: vec3f = vec3f(0.5412, 0.5412, 0.5412);

// The prelude's integer hash, the same bits on every GPU (it was a sin hash).
fn sg_hash(n: f32) -> f32 {
    return hash1(n);
}

// The sphere at a point: x its coverage, y its light (0..1), z its rim.
fn sg_sphere(p: vec2f, radius: f32, level: f32) -> vec3f {
    let r = length(p) / radius;
    let cover = 1.0 - sstep(0.985, 1.03, r);
    let z = sqrt(max(1.0 - r * r, 0.0));
    let n = vec3f(p / radius, z);
    let lambert = clamp(dot(n, normalize(vec3f(-0.35, 0.45, 0.82))), 0.0, 1.0);
    let core = exp(-r * r * 4.0) * P_core() * (0.3 + 0.7 * level);
    let energy = (0.55 + 0.45 * level) * P_energy();
    let light = clamp((0.2 + 0.8 * lambert) * energy + 0.45 * core, 0.0, 1.0);
    return vec3f(cover, light, pow(1.0 - z, 3.0) * cover);
}

// The body's colour at a light: the shade in the shadow, the light in the light.
fn sg_body(light: f32) -> vec3f {
    return mix(C_deep() * 0.55, C_tint(), sstep(0.05, 0.85, light));
}

// Each band's own strength, a still grain: a held signal is never quite even.
fn sg_grain(band: f32) -> f32 {
    return 0.86 + 0.14 * sg_hash(band * 3.7 + 1.0);
}

// The web look's 4 x 4 ordered (Bayer) threshold of a cell, 0..1.
fn sg_bayer4(cell: vec2f) -> f32 {
    var thresholds = array<f32, 16>(
        0.0, 8.0, 2.0, 10.0,
        12.0, 4.0, 14.0, 6.0,
        3.0, 11.0, 1.0, 9.0,
        15.0, 7.0, 13.0, 5.0
    );
    let at = vec2u(gmod2(cell, vec2f(4.0)));
    return (thresholds[at.y * 4u + at.x] + 0.5) / 16.0;
}

fn orb(fc: vec2f) -> vec4f {
    let m = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let pixel_uv = 2.0 / m;

    // No signal: the still sphere, dithered in the no-signal grey on whole-pixel cells.
    let cell = max(round(m / 128.0), 1.0);
    let at = floor(fc / cell);
    let still = sg_sphere(uv, P_radius(), 0.0);
    let dots = step(sg_bayer4(at), still.y * 0.9 + 0.12) * still.x;
    let off = vec4f(SG_NOSIGNAL * dots, dots);
    if P_mute() >= 0.999 {
        return off;
    }

    // The level the state reads: the user's while listening, the agent's while speaking, the state's own otherwise.
    let rest = 1.0 - clamp(P_listen() + P_talk(), 0.0, 1.0);
    let level = clamp(
        u.input_level * P_listen() + u.output_level * (P_talk() + 0.5 * rest),
        0.0,
        1.0
    );
    let motion = 1.0 - u.still;
    let radius = P_radius() * (1.0 + P_swell() * level);

    var bands = P_bands();
    if (2.0 * radius / bands) / pixel_uv < 3.0 {
        bands = bands / 3.0;
    }
    let height = uv.y / (2.0 * radius) + 0.5;
    let row = height * bands;
    let band = floor(row);
    let edge = pixel_uv * bands / (2.0 * radius);
    // Listening, the bands thicken with the user's level.
    let gap = P_gap() * (1.0 - 0.6 * P_listen() * u.input_level);
    let lit = sstep(gap - 0.5 * edge, gap + 0.5 * edge, fract(row));

    // The offsets: the drift's slow wave down the bands, each band's own slide with the level, the tear.
    let turns = P_drift();
    // The wave runs deeper while it listens, so a quiet room shows the bands moving (1 at rest).
    let drift = 0.012 * (1.0 + 1.5 * P_listen()) * sin(SG_TAU * (turns + band / bands));
    let slide = 0.03 * (0.3 + level) * P_jitter()
        * sin(SG_TAU * (turns * (1.0 + 3.0 * sg_hash(band)) + sg_hash(band + 7.0)));
    // The tear's pick wanders with the drift, smoothly: each onset throws whichever bands it lands on.
    let thrown = pow(0.5 + 0.5 * cos(SG_TAU * (sg_hash(band * 1.7 + 3.0) + 0.37 * turns)), 40.0);
    let away = select(-1.0, 1.0, sg_hash(band + 31.0) > 0.5);
    let tear = thrown * 0.16 * P_kick() * away;
    let split = 0.05 * P_kick() * motion;
    let p = vec2f(uv.x + (drift + slide + tear) * motion, uv.y);

    let red = sg_sphere(p + vec2f(split, 0.0), radius, level);
    let green = sg_sphere(p, radius, level);
    let blue = sg_sphere(p - vec2f(split, 0.0), radius, level);
    // Thinking, a scan line runs down the bands.
    let scan = pow(0.5 + 0.5 * cos(SG_TAU * (height + P_scan())), 18.0) * P_think();
    // Listening in a quiet room a soft swell of light rolls down through the bands on the ambient clock (a pass about
    // every 7 s). Its wavenumber across the sphere is J1's second zero (two swells on the sphere), so the lit and the
    // dim parts balance over the disc and the sphere's light as a whole holds level: light moves, nothing pulses.
    // Weighted by the listening state and the motion, so idle, the other states and Reduce Motion are the bytes they
    // were; the drift clock (the slide and the tear's pick) keeps its pace.
    let roll = 1.0 + 0.11 * P_listen() * motion * sin(7.0156 * (2.0 * height - 1.0) + SG_TAU * u.time / 3.5);
    let strength = sg_grain(band) * (1.0 + 0.5 * scan) * roll;
    var col = vec3f(
        sg_body(red.y * strength).r,
        sg_body(green.y * strength).g,
        sg_body(blue.y * strength).b
    );
    let side = sstep(-0.25, 0.25, p.x / radius);
    col += mix(SG_CYAN, SG_MAGENTA, side) * green.z * P_rim() * 0.9;
    col += C_tint() * (0.35 * scan * green.x);
    let cover = max(green.x, max(red.x, blue.x));
    let a = clamp(cover * lit, 0.0, 1.0);
    let on = vec4f(clamp(col, vec3f(0.0), vec3f(1.0)) * a, a);

    // The bands give way to no signal cell by cell as the mic goes off.
    let gone = step(sg_bayer4(at.yx + vec2f(1.0, 2.0)), P_mute());
    return mix(on, off, gone);
}

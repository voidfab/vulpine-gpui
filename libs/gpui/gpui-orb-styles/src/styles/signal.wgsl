// Signal (this repository's). The web Glyph's Signal look on the registry's face; see src/styles/signal.rs. The
// same picture, now drawn by a beam.
//
// - The idea: a broadcast of a lit sphere, received on a tube. Each of the `bands` bands is one scan line, and the
//   beam that draws it is as wide and as hot as the picture is bright there: a fat line with a white-hot heart where
//   the sphere faces its light, a hairline in its shade, a soft phosphor glow about every line. So the sphere's body
//   is carried by the lines themselves (it was a flat bar with a fixed `gap`; `gap` now thins the whole beam).
//   Drawn small (a band under three pixels), it is cut into a third as many bands: the quantizer follows the target's
//   size, never a state.
// - Its light is its own phosphor and it holds: no level lifts it and the sphere never swells (`swell` rests at 0).
//   A voice changes where the lines are, never how much light there is.
// - The motion is sideways, line by line, every offset scaled by (1 - still) so a Reduce Motion face draws the bands
//   still: the hold wavers (a slow wave down the raster, on the integrated `drift` clock), each band slips a little on
//   its own, and the voice rides down the raster as a travelling displacement (two waves of unlike length, as deep as
//   the level), so the sphere's edge carries the shape of what is being said; each onset (`kick`, pinned by the
//   face) tears it, the two or three bands its wandering pick lands on thrown sideways and the guns split.
// - The states, by the weights: listening, the hum bar rolls down the bands and the mic's level bends the raster;
//   thinking, the beam scans again: its head runs down the bands on the `scan` clock, the lines behind it fat and hot
//   and cooling to hairlines until it comes round; speaking, the reply's level throws the lines at full depth and parts
//   the three guns (red and blue slide apart with the phrase).
// - The mic off (`mute`, 1 while the mic is off, gliding): no signal. The still sphere's light through the web look's
//   4 x 4 ordered dither, in its no-signal grey, on cells of whole pixels (about two at the Glyph's 260 px stage), so
//   the dots never crawl. The bands give way to it cell by cell in a second dither order as `mute` rises.
// - Clocks enter only as additive phase inside sin/cos and one fract (the scan's age, whose wrap falls under the
//   head's flash): nothing steps. The ambient clock (u.time) is weighted by the listening and speaking states, so at
//   rest the picture never depends on it.
// - Surface-lit and beam-masked, so alpha is coverage: premultiplied output.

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

// The sphere at a point: x its coverage, y its light (0..1), z its rim. 'level' is 0 for the no-signal still and a held
// 0.6 for the live picture (the voice no longer feeds it).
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

    // The level the state reads: the user's while listening, the agent's while speaking. It moves the lines only.
    let level = clamp(u.input_level * P_listen() + u.output_level * P_talk(), 0.0, 1.0);
    let motion = 1.0 - u.still;
    let live = motion * clamp(P_listen() + P_talk(), 0.0, 1.0);
    let radius = P_radius() * (1.0 + P_swell() * level);

    var bands = P_bands();
    if (2.0 * radius / bands) / pixel_uv < 3.0 {
        bands = bands / 3.0;
    }
    let height = uv.y / (2.0 * radius) + 0.5;
    let row = height * bands;
    let band = floor(row);
    let mid = (band + 0.5) / bands;
    let edge = pixel_uv * bands / (2.0 * radius);

    // The offsets: the hold's slow wave down the raster, each band's own slip, the voice riding down it, the tear.
    let turns = P_drift();
    // The wave runs deeper while it listens, so a quiet room shows the bands moving (1 at rest).
    let drift = 0.012 * (1.0 + 1.5 * P_listen()) * sin(SG_TAU * (turns + band / bands));
    let slide = 0.012 * P_jitter()
        * sin(SG_TAU * (turns * (1.0 + 3.0 * sg_hash(band)) + sg_hash(band + 7.0)));
    // The voice in the signal. Two waves of unlike length run down the raster on the ambient clock, as deep as the
    // level: the lines keep their length and their light and take the phrase's shape.
    let ride = SG_TAU * u.time;
    let voice = 0.07 * level * P_jitter() * live
        * (0.62 * sin(SG_TAU * 1.7 * mid + 2.6 * ride) + 0.38 * sin(SG_TAU * 4.3 * mid + 4.1 * ride + 1.3));
    // The tear's pick wanders with the drift, smoothly: each onset throws whichever bands it lands on.
    let thrown = pow(0.5 + 0.5 * cos(SG_TAU * (sg_hash(band * 1.7 + 3.0) + 0.37 * turns)), 40.0);
    let away = select(-1.0, 1.0, sg_hash(band + 31.0) > 0.5);
    let tear = thrown * 0.16 * P_kick() * away;
    // The guns part on an onset and, speaking, with the phrase.
    let split = (0.05 * P_kick() + 0.022 * P_talk() * level) * motion;
    let p = vec2f(uv.x + (drift + slide + tear) * motion + voice, uv.y);

    let red = sg_sphere(p + vec2f(split, 0.0), radius, 0.6);
    let green = sg_sphere(p, radius, 0.6);
    let blue = sg_sphere(p - vec2f(split, 0.0), radius, 0.6);

    // Thinking, the beam scans again, interlaced: two heads half a frame apart, each drawing every other line (so the
    // picture's light holds while they run). The age of a line since its head passed it (0 just drawn, 1 about to be).
    let age = fract(height + P_scan() + 0.5 * gmod(band, 2.0));
    let wake = exp(-5.0 * age);
    let head = exp(-48.0 * age) + exp(-48.0 * (1.0 - age));
    let scan = P_think() * (wake - 0.2);
    // Listening in a quiet room a soft swell of light rolls down through the bands on the ambient clock (a pass about
    // every 7 s). Its wavenumber across the sphere is J1's second zero (two swells on the sphere), so the lit and the
    // dim parts balance over the disc and the sphere's light as a whole holds level: light moves, nothing pulses.
    // Weighted by the listening state and the motion, so idle, the other states and Reduce Motion do not read the
    // ambient clock.
    let roll = 1.0 + 0.11 * P_listen() * motion * sin(7.0156 * (2.0 * height - 1.0) + SG_TAU * u.time / 3.5);
    let strength = sg_grain(band) * roll * (1.0 + 0.55 * scan);

    // The beam: its half-width (in bands) follows the picture's light; its heart is hot; a phosphor glow lies about it.
    // The fringe is light too: the beam fattens again at the rim, in its cyan and magenta.
    // (the rim term's square root: the lines fatten toward the edge by degrees, a crescent and not a bead at each end)
    let lum = clamp(max(green.y * strength, 0.7 * sqrt(green.z) * P_rim()), 0.0, 1.0);
    let open = (1.0 - P_gap()) / 0.75;
    let half = clamp(mix(0.16, 0.43, sstep(0.08, 0.92, lum)) * open * (1.0 + 0.45 * scan), 0.05, 0.5);
    let d = abs(fract(row) - 0.5);
    let line = 1.0 - sstep(half - 0.5 * edge, half + 0.5 * edge, d);
    let heart = (1.0 - sstep(0.0, half, d)) * sstep(0.55, 1.0, lum);
    let glow = exp(-d * d / (2.0 * (half * half + 0.012)));

    // Each gun lights only where its own picture is, so parted guns leave single-colour ends and add no size.
    var col = vec3f(
        sg_body(red.y * strength).r * red.x,
        sg_body(green.y * strength).g * green.x,
        sg_body(blue.y * strength).b * blue.x
    );
    col = mix(col, vec3f(green.x), 0.38 * heart);
    let side = sstep(-0.25, 0.25, p.x / radius);
    col += mix(SG_CYAN, SG_MAGENTA, side) * green.z * P_rim() * 0.9;
    col += C_tint() * (0.5 * head * P_think() * green.x);
    let cover = (red.x + green.x + blue.x) / 3.0;
    // The line at full strength, the glow about it a faint veil of the same light.
    let beam = max(line, 0.3 * glow * (0.35 + 0.65 * lum));
    let a = clamp(cover * beam, 0.0, 1.0);
    let on = vec4f(clamp(col, vec3f(0.0), vec3f(1.0)) * beam, a);

    // The bands give way to no signal cell by cell as the mic goes off.
    let gone = step(sg_bayer4(at.yx + vec2f(1.0, 2.0)), P_mute());
    return mix(on, off, gone);
}

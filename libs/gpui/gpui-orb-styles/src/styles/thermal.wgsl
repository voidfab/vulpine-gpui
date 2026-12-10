// SHDR-33, ported from orbkit's orbs/orbs/shdr-33.tsx (MIT, Copyright (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit).
//
// A thermal image, risograph-printed, wrapped on the ball. THE HEAT: three octaves of value noise, domain-warped by a
// coarser noise so the pools bend and pinch, with a threshold window cut out of it (below is the cold field, above is
// white-hot, the window between is the ramp). Low-frequency value noise sits on a lattice, which gives the pools their
// blocky, rectangular lean; the warp keeps them from looking like a grid. The field DRIFTS under the sample point and
// the warp drifts at a different rate, so pools travel, merge and split. The field is QUANTIZED into bands and blended
// back with the smooth field, which draws the nested contours. THE PALETTE: five stops, near-black, violet-blue,
// red-orange, yellow, white. THE PRINT: the palette colour is separated into CMY ink coverage (1 - channel), each ink
// laid down as a screen of round dots sized by coverage, mixed in lightly over the smooth palette; the three screens
// sit at slightly different angles and offsets, so overlaps give the violet and the orange and the misregistration
// gives the moire. GRAIN: two taps of animated noise as in storm, one into the heat before quantizing (band edges
// dither), one over the final print (paper).
//
// The plane is sampled through a stereographic wrap of a rotating dome, so the print compresses toward the limb and
// rolls around the ball. Surface-lit and mask-bounded, so alpha IS coverage: premultiplied output, as in dither.

const S33_PI: f32 = 3.14159265359;

fn s33_grain_noise(gpix: vec2f, frame: f32, seed: f32) -> f32 {
    // The frame wrapped at 251 and turned into a small offset, so the hash's argument never grows with the clock (at 48
    // grain frames a second it passed a million within a minute).
    let f = frame - 251.0 * floor(frame / 251.0);
    let off = vec2f(hash(vec2f(f, seed)), hash(vec2f(seed, f + 0.5))) * 97.0;
    return hash(gpix + off);
}

// The grain without steps, as storm's: two grain frames crossfaded on the clock's fraction and rescaled to keep their
// contrast, in place of a `floor` of the ambient clock that re-rolled the speckle in steps (and stuttered as the motion
// eased to rest).
fn s33_grain_smooth(gpix: vec2f, clock: f32, seed: f32) -> f32 {
    let f0 = floor(clock);
    let w = clock - f0;
    let a = s33_grain_noise(gpix, f0, seed) - 0.5;
    let b = s33_grain_noise(gpix, f0 + 1.0, seed) - 0.5;
    return 0.5 + (a * (1.0 - w) + b * w) / sqrt((1.0 - w) * (1.0 - w) + w * w);
}

fn s33_rot2(a: f32) -> mat2x2f {
    let c = cos(a);
    let s = sin(a);
    return mat2x2f(c, -s, s, c);
}

// One ink screen. Round dots on a grid at angle a, offset o (the misregistration), sized by the coverage: coverage 0
// is paper, coverage 1 is a solid. Returns how much of this pixel the ink covers.
//
// The grid is laid in SCREEN space, not on the wrapped plane: a print is flat, and it is the picture that curves round
// the ball. A screen on the wrapped coordinates changes pitch toward the limb and beats against the other two into
// moire rings.
fn s33_screen(uv: vec2f, a: f32, o: vec2f, coverage: f32, soft: f32) -> f32 {
    let cell = s33_rot2(a) * uv * P_dots() + o;
    let f = fract(cell) - 0.5;
    let d = length(f); // a round dot: reads as tone, not as a grid
    // dot half-size from coverage; sqrt so mid-tones read as mid-tones the way a real screen's area does
    let dot_size = 0.5 * sqrt(clamp(coverage * P_dotGain(), 0.0, 1.0));
    return 1.0 - sstep(dot_size - soft, dot_size + soft, d);
}

fn orb(fc: vec2f) -> vec4f {
    // Volume-reactive values (GLSL's heatGainNow / heatJitterNow globals, only read here, so locals).
    let heat_gain_now = P_gain() * (1.0 + 0.6 * u.output_level);
    let heat_jitter_now = P_jitter() * (1.0 + 1.5 * u.input_level);

    let uv = orb_uv(fc);
    let rd = length(uv);
    let R = P_radius();
    let mask = sstep(0.012, -0.012, rd - R);

    if (mask <= 0.0) {
        return vec4f(0.0);
    }

    let pl = uv / R;
    let r2 = dot(pl, pl);
    let z = sqrt(max(1.0 - r2, 0.0));
    let n = vec3f(pl, z);

    // roll the dome about Y on its own integrated clock
    let cr = cos(P_spin());
    let sr = sin(P_spin());
    let sp = vec3f(n.x * cr - n.z * sr, n.y, n.x * sr + n.z * cr);

    let t = P_speed(); // integrated clock: the sources drift

    // stereographic wrap of the plane onto the ball
    let st = sp.xy / (1.3 + sp.z) * P_scale();

    // The heat: a drifting, domain-warped noise field with a threshold window cut out of it. Two drifts at different
    // rates so the pools travel and change shape rather than slide as one sheet; the input jitter is a fast wobble on
    // top.
    var p = st * P_freq() + vec2f(t * 0.11, -t * 0.07);
    let wp = st * P_freq() * 0.55 + vec2f(-t * 0.05, t * 0.08);
    let warp = vec2f(noise(wp + 3.1), noise(wp + 9.4)) - 0.5;
    p += warp * P_warp();
    p += vec2f(sin(t * 3.7), cos(t * 4.3)) * heat_jitter_now;
    let field = noise(p) * 0.62 + noise(p * 2.1 + 5.3) * 0.26 + noise(p * 4.2 + 1.7) * 0.12;
    var heat = clamp((field - P_lo()) * heat_gain_now / max(P_hi() - P_lo(), 0.01), 0.0, 1.0);

    // Body heat (this style's own): the camera sees the voice as warmth. Listening, your warmth rises into the lower
    // front of the ball with your level, as a body stepping into frame; speaking, each onset flares the core, the heat
    // blooming from the centre and cooling back as the kick decays.
    let body = P_listen() * (0.12 + 0.75 * u.input_level) * exp(-dot(pl - vec2f(0.0, -0.4), pl - vec2f(0.0, -0.4)) / 0.2);
    let flare = P_talk() * P_kick() * 0.55 * (1.0 - r2);
    heat = clamp(heat + body + flare, 0.0, 1.0);

    // grain tap 1: dither the field before it is banded, so the contour edges break up into speckle instead of clean
    // steps
    let gpix = floor(fc / max(P_grainSize(), 1.0));
    let grain_clock = u.time * 48.0;
    heat += (s33_grain_smooth(gpix, grain_clock, 3.1) - 0.5) * P_dither();

    // the contours: quantize into bands, blend back with the smooth field
    let banded = floor(heat * P_bands() + 0.5) / P_bands();
    heat = clamp(mix(heat, banded, P_banding()), 0.0, 1.0);
    heat = pow(heat, P_contrast());

    // the thermal ramp
    var base = mix(C_cold(), C_cool(), vec3f(sstep(0.0, 0.3, heat)));
    base = mix(base, C_warm(), vec3f(sstep(0.3, 0.55, heat)));
    base = mix(base, C_hot(), vec3f(sstep(0.55, 0.78, heat)));
    base = mix(base, C_core(), vec3f(sstep(0.78, 0.97, heat)));

    // The print. Separate the palette into CMY coverage and lay each ink down as its own screen; the paper shows
    // through the gaps. The angles are the classic offsets, scaled by the misregistration, plus a per-ink shift.
    let soft = P_dotSoft();
    let mis = P_misregister();
    let cC = s33_screen(uv, 0.035 * mis, vec2f(0.22, 0.12) * mis, 1.0 - base.r, soft);
    let cM = s33_screen(uv, -0.03 * mis, vec2f(-0.14, 0.2) * mis, 1.0 - base.g, soft);
    let cY = s33_screen(uv, 0.0, vec2f(0.0), 1.0 - base.b, soft);

    var printed = C_paper();
    printed = printed * mix(vec3f(1.0), vec3f(0.05, 0.62, 0.92), vec3f(cC * P_ink()));
    printed = printed * mix(vec3f(1.0), vec3f(0.92, 0.08, 0.48), vec3f(cM * P_ink()));
    printed = printed * mix(vec3f(1.0), vec3f(0.98, 0.86, 0.02), vec3f(cY * P_ink()));

    // the unprinted palette is mixed back a little so the blacks stay black and the screens never wash the whole ball
    // to paper
    // the CMY inks are colour this style makes itself, so the mic off (the face's `mute`) lifts the print off too
    var col = mix(base, printed, vec3f(P_printMix() * (1.0 - P_mute())));

    // grain tap 2: paper
    col = col * (1.0 + (s33_grain_smooth(gpix, grain_clock, 27.9) - 0.5) * P_grain());

    // dome shading keeps the ball a ball under the print
    let lambert = clamp(dot(n, normalize(vec3f(-0.45, 0.55, 0.7))), 0.0, 1.0);
    col = col * (1.0 - P_light() * (1.0 - lambert));
    let fres = pow(1.0 - z, 2.5);
    col += C_paper() * P_rim() * fres * 0.5;

    // Surface orb bounded by a mask: alpha IS coverage, so premultiply (the opposite convention from the emissive
    // orbs, see orbkit's shdr-31).
    let a = mask;
    return vec4f(max(col, vec3f(0.0)) * a, a);
}

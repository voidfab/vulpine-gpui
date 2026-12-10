// SHDR-17, ported from orbkit's orbs/orbs/shdr-17.tsx (MIT, Copyright (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit).
//
// A grainy, hyper-saturated storm raging on the ball. The weather is the classic two-level DOMAIN WARP: the storm
// field is fbm sampled where a previous fbm said to look, so the clouds tear and curl instead of just scrolling. It
// lives on a stereographic wrap of a rotating dome, with JOVIAN BAND SHEAR on top: latitude rings flowing past each
// other at different speeds; because sp.y is invariant under the dome's Y-roll the bands stay horizontal while the
// weather rolls beneath them.
//
// Colour: a four-stop gradient (deep, low, mid, hot) climbs the storm field, and an iridescent cosine rainbow keyed to
// the same field is multiplied over it, so every pressure level carries its own hue.
//
// The GRAIN is the signature. Two taps of animated white noise, blended on the ambient clock
// (deliberately NOT the integrated clock, so the grain rate does not follow the agent state):
//   FIELD GRAIN  folded into the storm field BEFORE the gradient, so the colour stops dither into speckle;
//   FILM GRAIN   multiplied over the final colour, plain photographic noise.
//
// Lightning: a hashed gate per flash interval with an exponential decay (most intervals stay dark, some flash), and
// the gate opens wide with agent output, so a speaking orb strobes its high-pressure cells.
//
// Surface-lit and mask-bounded, so alpha IS coverage: premultiplied output, as in dither.

const S17_PI: f32 = 3.14159265359;

// The hash's input kept small: the hash was a sin hash, and once its argument reached the millions f32 and the GPU's
// sin kept too few bits, so neighbouring grain cells and frames stopped being independent and the grain beat into
// large-area flashes. The prelude's hash is an integer one, white at any argument, but an f32 cell index still loses
// its integers past 1.6e7: a clock-driven index wrapped at 251 (a prime, so no beat with the 12 / 4 Hz clocks) keeps
// every argument under about 1e5 for as long as the orb runs.
fn s17_wrap(n: f32) -> f32 {
    return n - 251.0 * floor(n / 251.0);
}

// Animated white noise, one tap per grain cell per grain frame. The seed decorrelates the two taps so field grain and
// film grain never line up. The frame picks an offset in a small domain (two hashes of the wrapped frame), and the cell
// is hashed beside it, so no argument grows with time (frame * 13.71 * 127 passed a million two minutes in:
// fine for two minutes, then flashing).
fn s17_grain_noise(gpix: vec2f, frame: f32, seed: f32) -> f32 {
    let f = s17_wrap(frame);
    let off = vec2f(hash(vec2f(f, seed)), hash(vec2f(seed, f + 0.5))) * 97.0;
    return hash(gpix + off);
}

// Keep the grain's contrast, but give each noise field time to become the next one. Smooth endpoints avoid a velocity
// jump when a new field enters the blend.
fn s17_grain_smooth(gpix: vec2f, clock: f32, seed: f32) -> f32 {
    let f0 = floor(clock);
    let fraction = clock - f0;
    let w = fraction * fraction * (3.0 - 2.0 * fraction);
    let a = s17_grain_noise(gpix, f0, seed) - 0.5;
    let b = s17_grain_noise(gpix, f0 + 1.0, seed) - 0.5;
    return 0.5 + (a * (1.0 - w) + b * w) / sqrt((1.0 - w) * (1.0 - w) + w * w);
}

// The distance to a hexagon of inradius 1 turned by `turn`, its corners rounded a twelfth of the way to the circle, so
// the eye reads as Saturn's polar jet, six-sided but soft, never a hard polygon (a quarter read as a circle at 200 px).
fn s17_hex(p: vec2f, turn: f32) -> f32 {
    let c = cos(turn);
    let s = sin(turn);
    let q = abs(vec2f(c * p.x - s * p.y, s * p.x + c * p.y));
    let hex = max(q.x * 0.866025 + q.y * 0.5, q.y);
    return mix(hex, length(p), 0.08);
}

fn orb(fc: vec2f) -> vec4f {
    // Volume coupling: user input churns the warp harder, agent output brightens the field; the lightning gate opens
    // separately below.
    let warp_now = P_warp() * (1.0 + 0.55 * u.input_level);
    // The voice brightens the field by up to 35 %, not 45 %: on an M4's GPU a syllable's onset
    // inside one late 50 ms frame lit a quarter of the ball by 0.1 at once (0.252), where an M2 Max, on
    // which every earlier fix was measured, rendered it under the bound.
    let gain_now = P_gain() * (0.88 + 0.35 * u.output_level);

    let uv = orb_uv(fc);
    let rd = length(uv);
    let R = P_radius();
    let mask = sstep(0.012, -0.012, rd - R);

    // The storm below costs five fbm evaluations per fragment: skip all of it outside the silhouette instead of
    // computing weather for transparent sky.
    if (mask <= 0.0) {
        return vec4f(0.0);
    }

    let pl = uv / R;
    let r2 = dot(pl, pl);
    let z = sqrt(max(1.0 - r2, 0.0));
    let n = vec3f(pl, z);

    // THE EYE: Saturn's polar hexagon seen from above. Its size grows with your level while listening and breathes with
    // the voice while speaking; it is there, quieter, at rest and thinking. The bands curl round it: the weather near
    // the centre is read on the dome turned about the view axis, more the nearer the eye.
    let t = P_speed(); // integrated clock
    let eye_on = 0.45 + 0.55 * P_listen();
    // The level widens it gently (0.18, then 0.1 per unit followed a spiky mic too hard: a quarter of the ball moved in
    // one late frame just after a switch into Storm, while the fresh face's level glided up).
    let eye_r = 0.27 + 0.05 * u.input_level * P_listen() + 0.03 * u.output_level * P_talk();
    // Where this fragment lies against the hexagon (1 on the jet), and how calm it is: the grain settles inside the eye
    // so its six edges read through the speckle.
    let hd = s17_hex(pl / eye_r, t * 0.035);
    let calm = eye_on * sstep(1.0, 0.7, hd);
    let curl = (1.1 + 0.6 * P_listen()) * exp(-r2 / (eye_r * eye_r * 4.0));
    let ca = cos(curl);
    let sa = sin(curl);
    let nw = vec3f(ca * n.x - sa * n.y, sa * n.x + ca * n.y, n.z);

    // roll the dome about Y on its own integrated clock
    let cr = cos(P_spin());
    let sr = sin(P_spin());
    let sp = vec3f(nw.x * cr - nw.z * sr, nw.y, nw.x * sr + nw.z * cr);

    // stereographic wrap: the weather travels around the ball and compresses toward the limb instead of sliding across
    // a flat disc
    var st = sp.xy / (1.3 + sp.z) * P_scale();

    // Jovian band flow: a uniform stream plus a BOUNDED traveling wave of shear, so latitude rings appear to slip past
    // each other. The obvious construction, t * sin(latitude), accumulates the differential forever and rakes the
    // field into hairline streaks; the wave form keeps the shear amplitude fixed while its phase travels. sp.y is
    // untouched by the Y-roll, so the bands hold horizontal while the dome turns underneath them.
    st.x -= t * 0.3;
    st.x += P_shear() * sin(sp.y * P_bands() - t * 0.45);

    // two-level domain warp, the storm-cloud construction: q says where to look, w says where q said to look, the
    // field reads there
    let q = vec2f(
        fbm(st + vec2f(0.0, t * 0.35)),
        fbm(st + vec2f(5.2, 1.3) - vec2f(t * 0.28, 0.0))
    );
    let w = vec2f(
        fbm(st + warp_now * q + vec2f(1.7, 9.2) + vec2f(t * 0.12, 0.0)),
        fbm(st + warp_now * q + vec2f(8.3, 2.8) - vec2f(0.0, t * 0.1))
    );
    var f = fbm(st + P_churn() * w);

    // Grain tap 1: speckle folded into the FIELD itself, before the gradient, so the colour stops below dither into
    // grain instead of smooth bands. Twelve fields per second leave several video frames for each blend; the old 48 Hz
    // clock replaced most of the noise between adjacent 60 Hz frames. 12 per unit of the ambient clock still re-rolled
    // a third of a field in one late frame (the driver lets a frame step up to 50 ms), so a loaded laptop's uneven
    // frames flashed the grain; 4 keeps the longest frame's change under what a steady 60 Hz frame made before.
    let gpix = floor(fc / max(P_grainSize(), 1.0));
    let grain_clock = u.time * 4.0;
    let g1 = s17_grain_smooth(gpix, grain_clock, 3.1);
    f += (g1 - 0.5) * P_grain() * (1.0 - 0.75 * calm);

    f = pow(clamp(f * gain_now, 0.0, 1.0), P_contrast());

    // four-stop palette climbing the storm field
    var col = mix(C_deep(), C_low(), vec3f(sstep(0.05, 0.35, f)));
    col = mix(col, C_mid(), vec3f(sstep(0.35, 0.62, f)));
    col = mix(col, C_hot(), vec3f(sstep(0.62, 0.88, f)));

    // iridescent shimmer: a cosine rainbow keyed to the field AND to the warp vector. q varies at storm-cell scale, so
    // the rainbow lands as coherent coloured weather cells instead of hue noise that optically averages to grey;
    // multiplied in so it bends hues without erasing the palette
    let shimmer = 0.5 + 0.5 * cos(2.0 * S17_PI * (f * 0.9 + q.x * 1.1 + t * 0.06 + vec3f(0.0, 0.33, 0.67)));
    // the iridescence is colour this style makes itself, so the mic off (the face's `mute`) takes it away too
    col = mix(col, col * (0.35 + 1.9 * shimmer), vec3f(P_rainbow() * (1.0 - P_mute())));

    // Lightning: one hashed gate per flash interval with an exponential decay, so most intervals stay dark and some
    // strike. Agent output opens the gate: an idle orb flickers occasionally, a speaking one strobes. The strike lands
    // hardest on the high-pressure cells of the field., the storm answers the voice (this style's own): while it speaks
    // the lightning strikes on the voice's onsets (the face's kick, never more than three a second) instead of on a
    // dice roll; the hashed gate keeps the odd flicker of a resting or thinking storm, and closes while it speaks so
    // the two never stack. Listening, the strikes are the user's syllables, softer. Each strike rises over a few
    // milliseconds instead of in one frame.
    let strike_t = t * P_flashRate();
    // The interval's index wrapped (as the grain's): it only seeds the dice and the strike's place.
    let strike_n = s17_wrap(floor(strike_t));
    let strike_w = fract(strike_t);
    let gate = step(1.0 - 0.1 * (1.0 - P_talk()), hash(vec2f(strike_n, 7.7)));
    let gate_env = gate * (1.0 - exp(-strike_w * 40.0)) * exp(-strike_w * 6.0);
    let kick_env = P_kick() * (P_talk() + 0.35 * P_listen());
    let flash_env = max(gate_env, kick_env);
    // squared so the strike stays inside the storm cells: a linear weight tints the whole ball and reads as the canvas
    // strobing, not as weather. A strike lights one storm cell, a soft disc that wanders with the weather (a new place
    // each dice-rolled interval), and no longer lifts the whole ball by its 6 % floor: on a spiky voice the onsets lit
    // every high-pressure cell at once, a third of the ball in one frame.
    let high = sstep(0.55, 0.95, f);
    // A dice-rolled strike lands at its own interval's place (it starts dark, so the place never jumps while lit); the
    // voice's strikes land where a slow wander has taken the active cell.
    let gate_at = 0.5 * vec2f(cos(6.28318 * hash(vec2f(strike_n, 2.3))), sin(6.28318 * hash(vec2f(strike_n, 2.3))));
    let kick_at = 0.5 * vec2f(cos(t * 0.37 + 1.3), sin(t * 0.29));
    let gate_cell = exp(-dot(pl - gate_at, pl - gate_at) / (0.26 * 0.26));
    let kick_cell = exp(-dot(pl - kick_at, pl - kick_at) / (0.26 * 0.26));
    let strike = gate_env * gate_cell + kick_env * kick_cell;
    col += C_flash() * (strike * P_flash()) * (0.15 + 0.85 * high * high);

    // dome shading keeps the ball a ball under the weather, listening: the storm opens an eye toward you. The eye is
    // Saturn's hexagon, a six-sided jet with soft corners turning slowly (a turn in about three minutes of the storm's
    // clock), a darker calm inside it, and the jet's streaks running round it with the weather. It is quiet at rest and
    // thinking, open toward you listening.
    col = mix(col, C_deep() * 0.85, vec3f(calm * (0.45 + 0.2 * P_listen())));
    // The jet's streaks run round the eye: noise read on a circle turning with the clock (no seam where the angle wraps).
    let ang = atan2(pl.y, pl.x) - t * 0.12;
    let streak = 0.55 + 0.45 * noise(vec2f(cos(ang), sin(ang)) * 3.0 + vec2f(hd * 6.0, 0.0));
    let jet = exp(-pow((hd - 1.0) / 0.09, 2.0)) * streak;
    col += mix(C_mid(), C_hot(), 0.6) * jet * eye_on * (0.5 + 0.3 * P_listen());

    let lambert = clamp(dot(n, normalize(vec3f(-0.45, 0.55, 0.7))), 0.0, 1.0);
    col = col * (0.35 + P_light() * lambert);
    let fres = pow(1.0 - z, 2.5);
    col += C_flash() * P_rim() * fres * (0.4 + 0.12 * flash_env);

    // grain tap 2: plain film grain over the final colour
    let g2 = s17_grain_smooth(gpix, grain_clock, 27.9);
    col = col * (1.0 + (g2 - 0.5) * P_filmGrain() * (1.0 - 0.75 * calm));

    // Surface orb bounded by a mask: alpha IS coverage, so premultiply (the opposite convention from the emissive
    // orbs, see orbkit's shdr-31).
    let a = mask;
    return vec4f(max(col, vec3f(0.0)) * a, a);
}

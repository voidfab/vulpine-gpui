// Ripple (this repository's): rings that spread from the centre of a round pond on each syllable of the voice. The
// scenes' FDTD ripple (libs/gpui/gpui-scene3d-scenes/src/ripple.rs: a wave grid that draws nothing at rest) re-derived
// as one fragment: a ring is a short wave packet travelling outward at a fixed speed, so there is no grid and no pass,
// and the picture is a function of the rings the face holds (`crate::trail::Rings`, pinned as ring0..3).
//
// - ONSETS start rings: each rise of the onset envelope is a syllable, and the face gives the style its last four
//   rings as packed numbers, `((age + 1) << 14) | (level << 7) | pitch` (age in 1/128 s, level and pitch 7 bits).
// - LEVEL sets amplitude: a ring keeps the level the voice had when it began, so a loud syllable is a bright, tall ring
//   and a soft one a faint ring.
// - PITCH sets the ring spacing: a ring keeps the pitch it began on, and a high voice is a tight packet (small
//   wavelength), a low voice a wide one. The wavelength is fixed over a ring's life, so each ring keeps its own spacing.
// - SILENCE is flat water: no rings, the plate holds a faint still sheen. Under Reduce Motion (`u.still`) the face is
//   that flat water with three faint concentric rings drawn still.
// - THINKING is the pond breathing: one slow ring, no voice, from the `drift` clock (a rate), so waiting is not dead.
// - Premultiplied output; the pond is opaque, the rings over it.

const RP_PI: f32 = 3.14159265;
const RP_TAU: f32 = 6.2831853;
// How long a ring takes to cross the pond (s), and how many wavelengths trail behind its front.
const RP_CROSS: f32 = 1.7;
const RP_TRAIN: f32 = 2.6;

// The ring in a packed slot: x is the age in seconds (negative when the slot is empty), y the level, z the pitch (0..1).
fn rp_unpack(v: f32) -> vec3f {
    let w = u32(max(v, 0.0));
    if w == 0u {
        return vec3f(-1.0, 0.0, 0.0);
    }
    let ticks = w >> 14u;
    return vec3f(
        f32(ticks - 1u) / 128.0,
        f32((w >> 7u) & 127u) / 127.0,
        f32(w & 127u) / 127.0
    );
}

// One ring's brightness at distance `d` from the centre, the pond's radius `rad`.
fn rp_ring(d: f32, rad: f32, v: f32) -> f32 {
    let r = rp_unpack(v);
    if r.x < 0.0 {
        return 0.0;
    }
    let front = rad * 1.04 * r.x / RP_CROSS;
    // the spacing: pitch 0 (80 Hz) is a wide packet, pitch 1 (2.4 kHz) a tight one
    let lambda = rad * mix(0.26, 0.07, r.z);
    let behind = (front - d) / (RP_TRAIN * lambda);
    let inside = step(0.0, behind) * step(behind, 1.0);
    // a soft leading edge, a long fade behind it
    let env = sin(RP_PI * clamp(pow(behind, 0.6), 0.0, 1.0));
    let crest = 0.5 + 0.5 * cos(RP_TAU * (front - d) / lambda);
    let reach = 1.0 - sstep(0.55 * rad, 1.02 * rad, front);
    let amp = 0.22 + 0.78 * r.y;
    return inside * env * pow(crest, 2.2) * amp * reach;
}

fn orb(fc: vec2f) -> vec4f {
    let m_side = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let pixel_uv = 2.0 / m_side;
    let motion = 1.0 - u.still;
    let rad = P_radius();
    let level = clamp(
        (u.input_level * P_listen() + u.output_level * (P_talk() + 0.5 * P_think())) * motion
            + 0.5 * P_kick() * motion,
        0.0,
        1.0
    );

    let d = length(uv);
    let disc = 1.0 - sstep(rad - pixel_uv, rad + pixel_uv, d);
    let rim = sstep(rad - 5.0 * pixel_uv, rad - pixel_uv, d) * disc;
    // the pond: dark glass, a little lighter toward the middle, a lit rim
    var col = mix(C_deep() * 0.75, C_deep() * 0.45, clamp(d / rad, 0.0, 1.0)) * disc;
    col += C_tint() * (0.2 * rim);

    // the voice's rings
    var wave = rp_ring(d, rad, P_ring0()) + rp_ring(d, rad, P_ring1()) + rp_ring(d, rad, P_ring2())
        + rp_ring(d, rad, P_ring3());
    // thinking: one slow ring from the drift clock, fading in and out so it never pops
    let ph = fract(P_drift() * 0.35);
    let slow_front = rad * ph;
    let slow_w = rad * 0.16;
    let slow = exp(-pow((d - slow_front) / slow_w, 2.0)) * sin(RP_PI * ph) * P_think() * 0.5 * motion;
    wave += slow;
    // Listening in a quiet room the pond keeps three softer slow rings a third of a cycle apart on the same clock, so
    // the water moves while it waits for you. Each ring fades in and out as sin^2 and thins as it spreads, and three
    // sin^2 a third apart sum to a constant, so the pond's light as a whole stays near level (the thinning and the rim
    // keep it from exact: measured, a breath near 1 %); the rings move light about. Weighted by the listening state, so
    // idle, thinking, speaking and Reduce Motion draw what they drew.
    var quiet = 0.0;
    for (var k = 0; k < 3; k++) {
        let pk = fract(P_drift() * 0.35 + f32(k) / 3.0);
        let qk = (d - rad * pk) / slow_w;
        let fade = sin(RP_PI * pk);
        quiet += exp(-qk * qk) * fade * fade * (0.3 / (pk + 0.3));
    }
    wave += quiet * P_listen() * 0.6 * motion;
    // reduced motion: three faint still rings so the face still reads as water
    let calm = u.still * 0.5 * (exp(-pow((d - 0.33 * rad) / (0.04 * rad), 2.0)) +
        exp(-pow((d - 0.6 * rad) / (0.04 * rad), 2.0)) + exp(-pow((d - 0.85 * rad) / (0.04 * rad), 2.0)));
    wave += calm * 0.6;
    // the centre: a bead of light that follows the level, where the rings are born
    let core = exp(-pow(d / (rad * (0.05 + 0.1 * level) * (1.3 - 0.6 * P_pitch() * motion)), 2.0)) * (0.35 + 0.65 * level);
    wave += core;

    // the level lights the pond itself, so a steady voice that starts no ring still shows: a glow from the middle and a
    // standing ring that widens as it gets louder
    let glow = pow(clamp(1.0 - d / rad, 0.0, 1.0), 1.5) * 0.22 * level;
    let swell = exp(-pow((d - rad * (0.15 + 0.6 * level)) / (0.05 * rad), 2.0)) * 0.3 * level;
    wave += glow + swell;
    col += C_tint() * clamp(wave, 0.0, 1.2) * disc;
    col += vec3f(1.0) * (0.18 * clamp(wave - 0.7, 0.0, 1.0)) * disc;
    return vec4f(clamp(col, vec3f(0.0), vec3f(1.0)), disc);
}

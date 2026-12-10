// SHDR-16, ported from orbkit's orbs/orbs/shdr-16.tsx (MIT, Copyright (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit).
//
// Sunlight through water: a caustic net crawling over the ball, split into colour at its edges, surging with the
// agent's voice. Built from the README's rule for surface detail (an isoline through a warped field).
//
// - TWO FAMILIES OF LINES, CROSSED. 1 - abs(sin(q)) is one on a crest and zero between, on each axis; raised to a
//   power it is a thin line or a broad wash, and the product of the two families is added back so the crossings
//   (where wavefronts focus) burn hotter than the lines. The sum is normalised to one at a crossing on purpose:
//   unbounded, it clips every channel past the tone knee and the sun colour goes white.
// - THE WATER IS A FOLD. Before the lines are read, the plane is folded on its own sines three times at rising
//   frequency, each octave on its own clock rate: refraction through a rippling surface as a domain warp. The grid
//   does not scroll, it is bent.
// - CHROMATIC SPLIT ON TIME, NOT SPACE. The net is read three times, one per channel, at slightly different moments
//   of the fold. The light is the net's LUMINANCE under the sun colour, and the disagreement is split off as a
//   zero-mean residual added back on its own amplitude: a fringe on moving edges, never a tint on the whole net.
// - THE SURGE is a round trip on an integrated clock through cos (eases through both ends, never wraps) and drives
//   gain and ripple depth together.
//
// Design rules:
// - THE ORB IS THE OBJECT. The net lives on the sphere's own surface direction, read TRIPLANAR (no seam, no pole),
//   so a ball that turns indefinitely never stretches its texture through a pole.
// - EVERY INTERNAL FREQUENCY IS A LITERAL, so the net's spacing is ONE control, P_scale, never staged. Everything a
//   state touches is an amplitude or an integrated clock.
// - pow() only ever sees a base in [0, 1] here (1 - abs(sin)), so the edge exponent is safe to sweep. The tone knee
//   is applied after a max() for the same reason.
// - Surface-lit and mask-bounded, so alpha IS coverage: premultiplied output.

// Volume- and surge-reactive values, resolved once per fragment in orb().
var<private> s16_caustic_warp: f32;

// The water. The plane is folded on its own sines three times, each octave at a literal frequency and on its own
// share of the clock, so the ripples refract the net rather than scroll it. Amplitude is the one control.
fn s16_fold(p_in: vec2f, t: f32) -> vec2f {
    var p = p_in;
    p += s16_caustic_warp * sin(p.yx * 1.31 + vec2f(t * 0.90, -t * 0.70));
    p += s16_caustic_warp * 0.60 * sin(p.yx * 2.17 + vec2f(-t * 1.30, t * 1.10));
    p += s16_caustic_warp * 0.35 * sin(p.yx * 3.73 + vec2f(t * 1.90, t * 1.60));
    return p;
}

// The light. Two crossed families of crest lines, sharpened by the edge exponent (the base is 1 - abs(sin), always
// in [0, 1], so pow is defined), with their product added back so the crossings burn hotter than the lines.
fn s16_net(p: vec2f, t: f32) -> f32 {
    let q = s16_fold(p, t);
    let s = vec2f(1.0) - abs(sin(q));
    let l = pow(s, vec2f(P_edge()));
    // Normalised to [0, 1]: the sum peaks at four on a crossing, and left unbounded it drove the tone knee into
    // clipping all three channels, which turns any sun colour white.
    return (l.x + l.y + 2.0 * l.x * l.y) * 0.25;
}

// Triplanar: the plane field read on the three axis planes of the surface direction and blended by the fourth
// power of each component, so each plane only shows where it faces squarely. No pole and no seam.
fn s16_net_on(sp: vec3f, t: f32) -> f32 {
    var w = sp * sp;
    w = w * w;
    w = w / (w.x + w.y + w.z);
    let k = P_scale();
    return w.x * s16_net(sp.yz * k, t) + w.y * s16_net(sp.zx * k, t) + w.z * s16_net(sp.xy * k, t);
}

fn orb(fc: vec2f) -> vec4f {
    let uv = orb_uv(fc);
    let rd = length(uv);
    let rad = P_radius();
    let mask = sstep(0.012, -0.012, rd - rad);
    if (mask <= 0.0) {
        return vec4f(0.0);
    }

    // The drop (this style's own): each onset of the voice drops a ripple into the pool. Its ring refracts the net as
    // it passes (a radial lens on the sample point) and focuses the light on its crest: out from the centre while it
    // speaks, in from the rim while it listens.
    let pr = length(uv) / rad;
    let travel = 1.0 - P_kick();
    let ring_r = mix(travel, 1.0 - travel, P_listen());
    let ring_d = (pr - ring_r) / 0.1;
    let ring = exp(-ring_d * ring_d) * P_kick() * (P_talk() + P_listen());
    let pl = uv / rad * (1.0 - 0.09 * ring * ring_d);
    let z = sqrt(max(1.0 - dot(pl, pl), 0.0));
    let n = vec3f(pl, z);

    // the ball turns about Y on its own integrated clock
    let cr = cos(P_spin());
    let sr = sin(P_spin());
    let sp = vec3f(n.x * cr - n.z * sr, n.y, n.x * sr + n.z * cr);

    let t = P_flow(); // integrated clock: the water

    // The surge: a round trip on an integrated clock through cos, so it eases through both ends and never wraps.
    // It lifts the gain and deepens the ripple together, and P_swell is how much of that a state takes.
    // Volume coupling: the agent's voice brightens the light, the user's deepens the water.
    let surge = 0.5 - 0.5 * cos(P_swellRate());
    let gain_now = P_gain() * mix(1.0, 0.55 + 0.9 * surge, P_swell()) * (0.8 + 0.5 * u.output_level);
    s16_caustic_warp = P_warp() * mix(1.0, 0.8 + 0.4 * surge, P_swell()) * (1.0 + 0.35 * u.input_level);

    // Three moments of the fold, one per channel. The LIGHT is the net's luminance under the sun colour; the
    // per-channel disagreement is split off as a zero-mean residual scaled by P_split, so the rainbow is a fringe
    // on moving edges. The offset is constant and the split a plain amplitude: safe to stage.
    let ds = 0.09;
    let c = vec3f(s16_net_on(sp, t + ds), s16_net_on(sp, t), s16_net_on(sp, t - ds));
    let c_lum = dot(c, vec3f(1.0 / 3.0));
    let fringe = (c - vec3f(c_lum)) * P_split();

    let lambert = clamp(dot(n, normalize(vec3f(-0.45, 0.55, 0.7))), 0.0, 1.0);
    let fres = pow(1.0 - z, 2.5);

    // the floor of the pool, then the light thrown on it: dimmer round the limb, where the floor tilts away from
    // the sun
    var col = C_deep() * (0.35 + 0.65 * P_light() * lambert);
    col += (C_sun() * c_lum + fringe) * gain_now * (0.55 + 0.45 * lambert);
    col += C_sheen() * P_rim() * fres;
    // the ripple's crest catches the sun; listening, a pool of light gathers toward you with your level
    col += C_sun() * (0.35 * ring + P_listen() * (0.04 + 0.32 * u.input_level) * (1.0 - pr * pr)) * (0.5 + c_lum);

    col = pow(max(col, vec3f(0.0)), vec3f(P_contrast()));
    col = tanh3(col);

    // Surface orb bounded by a mask: alpha IS coverage, so premultiply (the opposite convention from the emissive
    // orbs, see orbkit's shdr-31).
    let a = mask;
    return vec4f(max(col, vec3f(0.0)) * a, a);
}

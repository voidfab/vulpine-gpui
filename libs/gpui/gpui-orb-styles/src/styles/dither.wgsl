// SHDR-14, ported from orbkit's orbs/orbs/shdr-14.tsx (MIT, Copyright (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit).
//
// Demoscene sine-plasma on a rolling dome, quantized to chunky two-tone pixels. The luminance is the CLASSIC demo
// plasma (three interfering sine waves) evaluated on the sphere's rotating dome point so the wavefronts roll around
// the ball, plus a ripple source orbiting the dome. A lambert term keeps the ball solid and a fresnel rim edges it.
// All of it collapses into one luminance, and an 8x8 ORDERED BAYER DITHER snaps that onto a short tone ladder
// between ink and paper. At 2 tone steps it is the classic 1-bit look.
//
// - The Bayer matrix is generated PROCEDURALLY (GLSL ES 1.0 had no array initializers and no bitwise operators):
//   the fract() form gives the exact 2x2 base matrix, and the recursion M(2n) = M(n)/4 + M(2) builds 8x8 from it.
//   Kept as is in WGSL so the thresholds stay bit-identical.
// - The content is sampled at each CELL's centre, not per fragment, so the dots are crisp squares, including the
//   silhouette, which goes blocky at the rim on purpose.
// - The dither threshold is per screen cell and static: ordered dither does not crawl. All motion lives in the
//   content underneath it.
// - Clocks enter only as additive phase (plasma drift) or through cos/sin (light orbit): integrated clocks.
// - Surface-lit and mask-bounded, so alpha IS coverage: premultiplied output.

// 2x2 Bayer base: floor/fract only. (0,0)=0, (1,0)=.5, (0,1)=.75, (1,1)=.25: the 0,2,3,1 ordering over 4.
fn s14_bayer2(a_in: vec2f) -> f32 {
    let a = floor(a_in);
    return fract(a.x / 2.0 + a.y * a.y * 0.75);
}

// 8x8 by recursion: M8 = M2(a/4)/16 + M2(a/2)/4 + M2(a).
fn s14_bayer8(a: vec2f) -> f32 {
    return s14_bayer2(a * 0.25) * 0.0625 + s14_bayer2(a * 0.5) * 0.25 + s14_bayer2(a);
}

fn orb(fc: vec2f) -> vec4f {
    // Volume coupling: user input deepens the waves, agent output brightens the whole tone ladder; the dot field
    // visibly blooms while it speaks.
    let plasma_amt = P_plasma() * (1.0 + 0.4 * u.input_level);
    let gain_now = P_gain() * (0.85 + 0.5 * u.output_level);

    // Chunky pixel grid, RESOLUTION-RELATIVE: P_cells is how many cells span the canvas, so a small card and a big
    // playground orb show the same composition. All content below samples at the cell centre so every dot is one
    // flat square.
    let cell_px = max(min(u.res.x, u.res.y) / max(P_cells(), 8.0), 1.0);
    let pix = floor(fc / cell_px);
    let cell_centre = (pix + 0.5) * cell_px;

    let suv = (2.0 * cell_centre - u.res) / min(u.res.x, u.res.y);
    let uv = suv / P_radius();
    let r2 = dot(uv, uv);

    // blocky silhouette: cut on the cell grid, deliberately not smoothed
    let mask = 1.0 - step(1.0, r2);

    let z = sqrt(max(1.0 - r2, 0.0));
    let n = vec3f(uv, z);

    // The plasma is evaluated in a ROTATING frame: the dome point spins about Y on its own integrated clock, so the
    // wavefronts roll around the ball. The light stays screen-fixed.
    let rot = P_spin(); // integrated clock
    let cr = cos(rot);
    let sr = sin(rot);
    let sp = vec3f(n.x * cr - n.z * sr, n.y, n.x * sr + n.z * cr);

    let t = P_speed(); // integrated clock

    // the classic demoscene plasma: three interfering sine waves, each on its own direction and rate
    let f = P_scale();
    var v = sin(sp.x * f * 3.1 + t)
        + sin((sp.y * 0.85 + sp.z * 0.4) * f * 3.6 - t * 1.3)
        + sin((sp.x + sp.y + sp.z) * f * 2.2 + t * 0.7);

    // a ripple source orbiting the dome: expanding rings pushed through the interference; the clock enters only as
    // additive phase
    let src = 0.55 * vec2f(cos(t * 0.5), sin(t * 0.5));
    v += sin(length(uv - src) * f * 5.0 - t * 2.2);
    v *= 0.25; // four unit waves back to -1..1

    let lambert = clamp(dot(n, normalize(vec3f(-0.45, 0.55, 0.7))), 0.0, 1.0);
    let fres = pow(1.0 - z, 2.0);

    // waves modulated by the dome shading, so the ball stays a ball under the rolling pattern; everything collapses
    // into one luminance
    var lum = (0.5 + 0.5 * v * plasma_amt) * (0.3 + P_light() * lambert)
        + P_rim() * fres;
    // The sonar (this style's own): each onset of the voice pushes one ring through the dither, chunky on the cell
    // grid, out from the centre while it speaks and in from the rim while it listens. Listening, the dots fill in from
    // the centre with your level, the ball leaning in to hear.
    let ur = length(uv);
    let travel = 1.0 - P_kick();
    let ring_r = mix(travel, 1.0 - travel, P_listen());
    lum += 0.5 * exp(-pow((ur - ring_r) / 0.09, 2.0)) * P_kick() * (P_talk() + P_listen());
    lum += P_listen() * (0.06 + 0.45 * u.input_level) * (1.0 - ur * ur);
    lum = pow(clamp(lum * gain_now, 0.0, 1.0), P_contrast());

    // ordered dither onto the tone ladder: levels 2 is the classic 1-bit look, higher values keep the grain but add
    // mid-tones
    let steps = max(P_levels() - 1.0, 1.0);
    let q = clamp(floor(lum * steps + s14_bayer8(pix)) / steps, 0.0, 1.0);

    let col = mix(C_ink(), C_paper(), vec3f(q));

    // Surface-lit orb bounded by a mask: alpha IS coverage, so premultiply (the opposite convention from the
    // emissive orbs, see orbkit's shdr-31).
    let a = mask;
    return vec4f(col * a, a);
}

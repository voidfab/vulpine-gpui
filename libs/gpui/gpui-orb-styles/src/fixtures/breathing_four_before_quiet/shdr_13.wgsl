// SHDR-13, ported from orbkit's orbs/orbs/shdr-13.tsx (MIT, Copyright (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit).
//
// A plasma globe: crawling lightning filaments inside a glass ball. The reference is the physical object: a tesla
// ball with a hot nucleus, pink-to-violet streamers writhing out to the glass, and bright flares where a filament
// touches the shell.
//
// - A curve in 3D is the intersection of two level surfaces. Two independent trig fields are evaluated on the
//   DIRECTION of each march point (q = dir * fils, |dir| = 1), so their joint zero set is a set of directions,
//   extruded radially into filaments running from the nucleus to the glass. Filament count rides the angular
//   frequency P_fils, so a state preset can grow more streamers, which split off smoothly instead of popping in.
// - Each field carries its own additive time phases, so the zero curves drift, merge and reconnect. The whole
//   array also precesses on an integrated spin clock.
// - A radial writhe term bends the direction before sampling, gated by smoothstep from the centre so every
//   filament stays ROOTED at the nucleus while its far end wanders on the shell.
// - Proximity to the curve is measured in field space (f1^2 + f2^2) and brightness is its inverse (1/d
//   accumulation), so thickness varies naturally along a filament with the field gradient.
// - The march is bounded to the exact ray/sphere chord, each step weighted by its true length, so limb rays
//   integrate short chords and dim correctly; the tip flare lights the glass where streamers land.
// - Colour is a radial mix: inner colour near the nucleus, arc colour toward the glass, cores whitened by their
//   own intensity.
//
// House rules: per-step clamp, front-to-back transmittance, tanh tone map with an exposure knee, alpha from the
// brightest channel, and the analytic silhouette cut from each ray's closest approach, colour AND alpha.

// Step count: ES 1.0 required a constant loop bound (a #define there).
const S13_STEPS: i32 = 64;

// Volume-reactive values, resolved once per fragment in orb().
var<private> s13_ion_sharp: f32;
var<private> s13_ion_writhe: f32;
var<private> s13_ion_core: f32;
var<private> s13_ion_exposure: f32;
var<private> s13_ion_radius: f32;

fn s13_rot2(a: f32) -> mat2x2f {
    let c = cos(a);
    let s = sin(a);
    return mat2x2f(c, -s, s, c);
}

fn s13_render(frag_coord: vec2f) -> vec3f {
    let t = P_speed(); // integrated clock: filament crawl
    let spin_ang = P_spin(); // integrated clock: array precession

    let uv = (2.0 * frag_coord - u.res) / min(u.res.x, u.res.y);
    let ro = vec3f(0.0, 0.0, P_camDist());
    let rd = normalize(vec3f(uv, -P_focal()));

    // exact ray/sphere chord: the march never leaves the globe, so no envelope fade is needed and every step
    // length is meaningful
    let proj = dot(-ro, rd);
    let b2 = dot(ro, ro) - proj * proj;
    let half_chord = sqrt(max(s13_ion_radius * s13_ion_radius - b2, 0.0));
    var z_near = proj - half_chord;
    let step_len = 2.0 * half_chord / f32(S13_STEPS);
    // per-pixel jitter of the march start: a filament grazed at a shallow angle is crossed periodically by the
    // fixed step grid and renders as a dotted chain; the jitter decorrelates neighbouring rays and melts the dots
    // into plasma grain
    z_near += (hash(frag_coord) - 0.5) * step_len;

    var acc = vec3f(0.0);
    var trans = 1.0;

    // The fingertip (this style's own): while it listens the globe answers the way the real toy answers a finger on the
    // glass. A touch point sits on the shell toward you; your level lights it and draws the streamers to it, and each
    // syllable lands there as a bright contact. Its direction is taken into the precessing frame once.
    var touch = normalize(vec3f(0.12, 0.35, 1.0));
    let txz = s13_rot2(spin_ang) * vec2f(touch.x, touch.z);
    touch = vec3f(txz.x, touch.y, txz.y);
    let tyz = s13_rot2(P_tilt()) * vec2f(touch.y, touch.z);
    touch = vec3f(touch.x, tyz.x, tyz.y);
    let pull = P_listen() * (0.15 + 0.55 * u.input_level);
    let contact = P_listen() * (0.25 + 1.8 * u.input_level + 2.5 * P_kick());

    for (var i = 0; i < S13_STEPS; i++) {
        let p = ro + rd * (z_near + (f32(i) + 0.5) * step_len);

        // precess the whole filament array; a static tilt keeps the spin axis off-vertical so the motion reads
        // in 3D (GLSL's pr.xz = rot * pr.xz, then pr.yz = rot * pr.yz, component by component)
        var pr = p;
        let xz = s13_rot2(spin_ang) * vec2f(pr.x, pr.z);
        pr.x = xz.x;
        pr.z = xz.y;
        let yz = s13_rot2(P_tilt()) * vec2f(pr.y, pr.z);
        pr.y = yz.x;
        pr.z = yz.y;

        let r = length(pr);
        let rr = r / max(s13_ion_radius, 1e-3);
        // the streamers lean toward the touch point, more the further out they reach. Cheap on purpose (no normalize,
        // linear ramps, no branch): this runs 64 times a pixel, and at a pull of 0 it is the plain direction.
        let dir = mix(pr / max(r, 1e-4), touch, pull * clamp((rr - 0.2) * 1.25, 0.0, 1.0));

        // writhe: bend the sampling direction with radius and time, rooted at the nucleus by the smoothstep so
        // filaments stay attached
        let wr = s13_ion_writhe * sstep(0.0, s13_ion_radius * 0.35, r);
        var q = dir * P_fils();
        q += wr * vec3f(
            sin(r * P_writheFreq() - t * 1.2 + q.y * 1.8),
            sin(r * P_writheFreq() * 0.83 + t * 1.0 + q.z * 1.8),
            sin(r * P_writheFreq() * 1.19 - t * 0.7 + q.x * 1.8)
        );

        // two independent fields over the direction sphere; their joint zero set is the filament curves. Time
        // enters as additive phase only.
        let f1 = sin(q.x + t * 0.70)
            + sin(q.y * 1.31 - t * 0.50)
            + sin(q.z * 1.13 + t * 0.90);
        let f2 = sin(q.y * 1.21 + t * 0.60 + 1.7)
            + sin(q.z * 1.43 - t * 0.80 + 3.1)
            + sin(q.x * 0.87 + t * 0.40 + 5.0);
        let d2 = f1 * f1 + f2 * f2;
        var g = 1.0 / (d2 * s13_ion_sharp + P_soft());

        // flare where a streamer lands on the glass, and the hot nucleus
        g *= 1.0 + P_tipGain() * sstep(0.55, 0.95, rr);
        let core = s13_ion_core / (r * r * 8.0 + 0.05);
        g += contact * max(dot(dir, touch) - 0.975, 0.0) * 100.0 * clamp((rr - 0.85) * 6.67, 0.0, 1.0);

        // pink near the nucleus, violet-blue at the glass, cores whitened by their own intensity
        let f_col = mix(C_inner(), C_arc(), vec3f(sstep(0.1, 0.75, rr)));
        var w = (f_col + vec3f(P_whiten()) * g) * g + C_inner() * core + vec3f(P_fill());
        w = min(w, vec3f(P_stepClamp()));
        w *= step_len; // length-fair: limb chords are short and dim correctly

        acc += trans * w;
        trans *= exp(-dot(w, vec3f(0.299, 0.587, 0.114)) * P_scatter());
        if (trans < 0.004) {
            break;
        }
    }

    return acc;
}

fn orb(fc: vec2f) -> vec4f {
    // Louder agent output softens and thickens the arcs and quickens the writhe; user input flares the nucleus:
    // the globe answers being spoken to the way the real toy answers a fingertip.
    s13_ion_sharp = P_sharp() * (1.0 - 0.25 * u.output_level) * (1.0 + 0.8 * P_kick() * P_talk());
    s13_ion_writhe = P_writhe() * (1.0 + 0.6 * u.output_level);
    // Speaking: each onset is a discharge, the nucleus flaring and the arcs sharpening for a moment.
    s13_ion_core = P_coreGain() * (1.0 + 1.6 * u.input_level + 0.4 * u.output_level) * (1.0 + 1.8 * P_kick() * P_talk());
    s13_ion_exposure = P_exposure() * (1.0 - 0.35 * u.output_level);
    s13_ion_radius = P_envRadius() + P_swell() * u.input_level;

    let acc = s13_render(fc);

    // tanh tone map with a tunable knee, then the usual finishing chain
    var col = tanh3(acc / max(s13_ion_exposure, 0.01));
    col = pow(clamp(col, vec3f(0.0), vec3f(1.0)), vec3f(P_contrast()));

    let lum = dot(col, vec3f(0.299, 0.587, 0.114));
    col = mix(vec3f(lum), col, vec3f(P_saturation()));
    col *= C_tint();

    // alpha from the brightest channel: a saturated violet streamer has low luminance but must not go transparent
    let peak = max(col.r, max(col.g, col.b));
    var a = clamp(peak * P_alphaGain(), 0.0, 1.0);

    // analytic silhouette, identical construction to shdr-01: exact ray-to-centre distance against the radius,
    // colour AND alpha
    let mrd = normalize(vec3f(orb_uv(fc), -P_focal()));
    let closest = length(cross(vec3f(0.0, 0.0, P_camDist()), mrd));
    let band = mix(0.35, 0.012, clamp(P_edge(), 0.0, 1.0));
    let mask = 1.0 - sstep(s13_ion_radius * (1.0 - band), s13_ion_radius * 1.005, closest);
    col *= mask;
    a *= mask;

    // Emitted light, so rgb is already premultiplied: do NOT scale by alpha again (see shdr-31).
    return vec4f(col, a);
}

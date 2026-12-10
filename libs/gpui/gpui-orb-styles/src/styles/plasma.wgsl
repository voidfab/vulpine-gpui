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
// - Each field carries its own additive time phases, so the zero curves drift, merge and reconnect. The whole array
//   also precesses on an integrated spin clock. (each field is turned about its own axis in place of the added phases;
//   see below.)
// - A radial writhe term bends the direction before sampling, gated by smoothstep from the centre so every filament
//   stays ROOTED at the nucleus while its far end wanders on the shell. (the writhe is a twist of each shell, and the
//   fields' crawl a turning of each: see below.)
// - Proximity to the curve is measured in field space (f1^2 + f2^2) and brightness is its inverse (1/d accumulation),
//   so thickness varies naturally along a filament with the field gradient. (each field over its own slope, so a
//   filament has one thickness; Even filaments 0 is orbkit's.)
// - The march is bounded to the exact ray/sphere chord, each step weighted by its true length, so limb rays
//   integrate short chords and dim correctly; the tip flare lights the glass where streamers land.
// - Colour is a radial mix: inner colour near the nucleus, arc colour toward the glass, cores whitened by their
//   own intensity.
//
// (This repository's, MIT), the Mercury method on orbkit's look, its idea kept (a globe packed with crawling filaments
// round a hot nucleus) and given depth:
//
// - Trunks and hairs. orbkit's filaments were all one weight, an even pompom in every state. A slow field over the
//   directions now picks where the discharge runs hot: a few trunks burn white at the core with a coloured halo, and
//   the rest thin to fine hairs behind them. The field drifts, so a trunk fades into hairs in one place as another
//   gathers elsewhere: light moves about the globe and the whole never flickers.
// - The crawl is a turning and the writhe a twist. orbkit's added phases slid each field's lattice through the
//   shell of directions, so the count of filaments, and the globe's light, rose and fell with every phase (its
//   breath, and a quiver of several per cent ten times a second). A turn of each field and a twist of each shell
//   keep the shell: filaments drift, meet and part, and their number holds about its mean. A patch where two are
//   born or join, or where a curve only grazes the shell, is faded instead of flashing (No flash).
// - The glass. The ball is an object: a thin rim of glass lit from the upper left and a soft window glint on it,
//   both fixed, so the plasma reads as inside something.
// - The clock. The crawl runs on the ambient clock (it moves with nobody talking) plus the state's own on the flow
//   clock, which follows the voice.
// - The voice changes the discharge, never its light: it sharpens the arcs and whips their writhe; the exposure, the
//   nucleus and the globe's size hold. Listening keeps the fingertip (the streamers lean to a touch on the glass).
// - Each state is a gas: argon's pink and violet-blue at rest, a blue-white while it listens, deep violet spokes
//   that straighten and turn together while it thinks, neon rose-orange whipping while it speaks.
//
// House rules: per-step clamp, front-to-back transmittance, tanh tone map with an exposure knee, alpha from the
// brightest channel, and the analytic silhouette cut from each ray's closest approach, colour AND alpha.

// Step count: ES 1.0 required a constant loop bound (a #define there). (36 of orbkit's 64, which pays for the turns and
// slopes each step now takes; the per-pixel jitter of the march start is what hides the step grid.)
const S13_STEPS: i32 = 36;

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

// A turn about the unit axis `a` by `angle` (Rodrigues' formula), as a matrix.
fn s13_turn(a: vec3f, angle: f32) -> mat3x3f {
    let c = cos(angle);
    let s = sin(angle);
    let k = 1.0 - c;
    return mat3x3f(
        vec3f(c + a.x * a.x * k, a.y * a.x * k + a.z * s, a.z * a.x * k - a.y * s),
        vec3f(a.x * a.y * k - a.z * s, c + a.y * a.y * k, a.z * a.y * k + a.x * s),
        vec3f(a.x * a.z * k + a.y * s, a.y * a.z * k - a.x * s, c + a.z * a.z * k)
    );
}

// v turned about the unit axis `a` by `angle` (Rodrigues' formula).
fn s13_about(v: vec3f, a: vec3f, angle: f32) -> vec3f {
    let c = cos(angle);
    return v * c + cross(a, v) * sin(angle) + a * dot(a, v) * (1.0 - c);
}

fn s13_render(frag_coord: vec2f) -> vec3f {
    // The ambient clock carries the crawl and a slow precession (they never wait for a voice); the state's own rates
    // add on the flow clock (integrated, so a change of state never jumps)
    let t = 1.2 * u.time + P_speed();
    let spin_ang = 0.1 * u.time + P_spin();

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

    // The crawl is a turning: orbkit moved each field by adding to its phases, which slides the field's whole lattice
    // through the shell of directions, so the shell cut more of it and then less: the count of filaments, and the
    // globe's light, rose and fell with every phase (its breath, and a quiver ten times a second). Each field is now
    // turned about its own axis at its own slow rate. A turn keeps the shell, so each field's zero curves on it keep
    // their length and only slide over the other's: filaments drift, meet and part, and their number holds about its
    // mean.
    let turn1 = s13_turn(normalize(vec3f(0.31, 0.92, 0.24)), 0.110 * t + 0.7);
    let turn2 = s13_turn(normalize(vec3f(-0.62, 0.35, 0.70)), -0.083 * t + 2.1);

    // The fingertip (this style's own): while it listens the globe answers the way the real toy answers a finger on the
    // glass. A touch point sits on the shell toward you; your level lights it and draws the streamers to it, and each
    // syllable lands there as a bright contact. Its direction is taken into the precessing frame once.
    var touch = normalize(vec3f(0.12, 0.35, 1.0));
    let txz = s13_rot2(spin_ang) * vec2f(touch.x, touch.z);
    touch = vec3f(txz.x, touch.y, txz.y);
    let tyz = s13_rot2(P_tilt()) * vec2f(touch.y, touch.z);
    touch = vec3f(touch.x, tyz.x, tyz.y);
    let pull = P_listen() * (0.15 + 0.3 * u.input_level);
    // The contact is the state's own light with a little of the syllable in it (it was a flash on each one)
    let contact = P_listen() * (0.4 + 0.3 * P_kick());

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
        // The writhe is a twist: each shell of the globe is turned rigidly, by its own small angle, about two fixed
        // axes across the line of sight (a twist about it would wind the globe into a spiral); the angles are waves of
        // the radius that travel outward, so a filament is bent along its length and its kinks crawl to the glass.
        // (orbkit added a wave to the sample itself, which pushed it off the shell and squeezed and stretched the
        // fields over it: the filaments' number rose and fell with the wave's phase, the same breath by another door. A
        // turn keeps the shell and every area on it.)
        var q = dir * P_fils();
        q = s13_about(q, vec3f(0.0, 1.0, 0.0), 0.19 * wr * sin(r * P_writheFreq() - t * 1.2));
        q = s13_about(q, vec3f(1.0, 0.0, 0.0), 0.16 * wr * sin(r * P_writheFreq() * 0.83 + t * 1.0 + 1.3));

        // two independent fields over the direction sphere; their joint zero set is the filament curves.
        let q1 = turn1 * q;
        let q2 = turn2 * q;
        let a1 = vec3f(q1.x, q1.y * 1.31, q1.z * 1.13);
        let a2 = vec3f(q2.x * 0.87 + 5.0, q2.y * 1.21 + 1.7, q2.z * 1.43 + 3.1);
        let s1 = sin(a1);
        let s2 = sin(a2);
        let f1 = s1.x + s1.y + s1.z;
        let f2 = s2.x + s2.y + s2.z;
        // A filament of one thickness: orbkit measured nearness to the curve in the fields' own units (f1^2 + f2^2), so
        // a filament swelled wherever a field's slope ran shallow, and as the phases turned every filament's width, and
        // with it the globe's whole light, quivered several per cent ten times a second. Each field over its own slope
        // is the distance to its zero surface; `even` mixes that in (0: orbkit's). (each field's slope, turned back
        // into the shell's own frame: a turn's inverse is its transpose)
        let slope1 = (cos(a1) * vec3f(1.0, 1.31, 1.13)) * turn1;
        let slope2 = (cos(a2) * vec3f(0.87, 1.21, 1.43)) * turn2;
        let near = 2.0 * (f1 * f1 / (dot(slope1, slope1) + 0.15) + f2 * f2 / (dot(slope2, slope2) + 0.15));
        let d2 = mix(f1 * f1 + f2 * f2, near, P_even());
        var g = 1.0 / (d2 * s13_ion_sharp + P_soft());
        // No flash: where the two surfaces touch instead of crossing (their slopes run alike: a filament being born, or
        // two joining) the fields are both near zero over a whole patch, and the patch flashed. The slopes' cross
        // product is how squarely they cross; a patch where it is small is faded, so a filament grows in and a
        // reconnection passes without a flash.
        let along = cross(slope1, slope2);
        let along_sq = dot(along, along);
        // The same for a curve that only grazes the shell of directions instead of piercing it (a filament is where the
        // fields' zero curve pierces that shell; a grazing curve lit a long arc across the globe that came and went in
        // a blink): `along` is the curve's own direction, and the less of it runs outward the fainter it is drawn.
        let outward = abs(dot(along, dir)) / sqrt(max(along_sq, 1e-4));
        g *= mix(1.0, sstep(0.02, 0.5, along_sq) * sstep(0.05, 0.6, outward), P_calm());

        // Trunks and hairs: a slow field over the directions says where the discharge runs hot (three sines of the
        // direction, each drifting at its own rate; above its upper third a trunk, below it hairs)
        let hn = sin(dir.x * 3.1 + t * 0.23 + 1.3) + sin(dir.y * 2.7 - t * 0.17 + 4.1) + sin(dir.z * 3.4 + t * 0.19 + 2.2);
        let trunk = sstep(0.3, 2.1, hn) * P_trunks();
        g *= mix(1.0, P_hairs(), P_trunks()) + P_hot() * trunk;
        // a trunk's core burns white: a second, narrower filament inside it
        let white = trunk * P_core() / (d2 * s13_ion_sharp * 6.0 + P_soft() * 0.4);

        // flare where a streamer lands on the glass, and the hot nucleus
        g *= 1.0 + P_tipGain() * sstep(0.55, 0.95, rr);
        let core = s13_ion_core / (r * r * 8.0 + 0.05);
        g += contact * max(dot(dir, touch) - 0.975, 0.0) * 100.0 * clamp((rr - 0.85) * 6.67, 0.0, 1.0);

        // pink near the nucleus, violet-blue at the glass, cores whitened by their own intensity
        let f_col = mix(C_inner(), C_arc(), vec3f(sstep(0.1, 0.75, rr)));
        var w = (f_col + vec3f(P_whiten()) * g) * g + vec3f(white) + C_inner() * core + vec3f(P_fill());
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
    // Louder agent output softens and thickens the arcs and quickens the writhe; user input flares the nucleus: the
    // globe answers being spoken to the way the real toy answers a fingertip. The voice changes the discharge and never
    // its light. Speaking, the level whips the writhe and each onset sharpens the arcs for a moment; the nucleus, the
    // exposure and the globe's size hold (Input swell is 0 as it ships; the knob stays).
    let voice = u.output_level * P_talk();
    s13_ion_sharp = P_sharp() * (1.0 + 0.35 * voice) * (1.0 + 0.5 * P_kick() * P_talk());
    s13_ion_writhe = P_writhe() * (1.0 + 0.9 * voice);
    s13_ion_core = P_coreGain();
    s13_ion_exposure = P_exposure();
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

    // analytic silhouette, identical construction to orbkit's shdr-01: exact ray-to-centre distance against the radius,
    // colour AND alpha
    let mrd = normalize(vec3f(orb_uv(fc), -P_focal()));
    let closest = length(cross(vec3f(0.0, 0.0, P_camDist()), mrd));
    let band = mix(0.35, 0.012, clamp(P_edge(), 0.0, 1.0));
    let mask = 1.0 - sstep(s13_ion_radius * (1.0 - band), s13_ion_radius * 1.005, closest);

    // The glass: a thin rim line in the arc's colour, brightest at the upper left, and a soft window glint on the
    // shell. Both are fixed on the ball, so they add no motion and no swing.
    let guv = orb_uv(fc);
    let grn = closest / max(s13_ion_radius, 1e-3);
    let ang = atan2(guv.y, guv.x);
    let lit = 0.25 + 0.75 * max(cos(ang - 2.2), 0.0);
    let rim = exp(-pow((grn - 0.972) / 0.011, 2.0)) * lit;
    let gq = (guv - vec2f(-0.40, 0.47)) * mat2x2f(0.77, 0.64, -0.64, 0.77);
    let glint = exp(-(gq.x * gq.x / 0.035 + gq.y * gq.y / 0.006)) * sstep(1.0, 0.8, grn);
    let glass = (mix(C_arc(), vec3f(1.0), vec3f(0.45)) * rim * 0.55 + vec3f(0.80, 0.86, 1.0) * glint * 0.16) * P_glass();
    col += glass;
    a = max(a, clamp(max(glass.r, max(glass.g, glass.b)) * 1.6, 0.0, 1.0));
    // the ball is a body: dark glass between the filaments (it was see-through there, so its outline came and went
    // with them)
    a = max(a, 0.62 * clamp(P_glass(), 0.0, 1.0));
    col *= mask;
    a *= mask;

    // Emitted light, so rgb is already premultiplied: do NOT scale by alpha again (see orbkit's shdr-31).
    return vec4f(col, a);
}

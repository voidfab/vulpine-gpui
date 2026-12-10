// SHDR-21, ported from orbkit's orbs/orbs/shdr-21.tsx (MIT, Copyright (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit).
//
// Light diffusing through a cloud: a real volumetric integration rather than a surface. The march walks a density
// field bounded by a sphere and, at every step, tracks TRANSMITTANCE (Beer-Lambert, T *= exp(-density * dt * absorb)),
// a SHADOW (a short second march toward the light, so the far side of a dense clump is dimmer than the lit side: the
// reason the orb reads as volume and not as a flat glow) and IN-SCATTER (light added at this step, weighted by
// density, the shadow term and a Henyey-Greenstein phase function). The phase function biases scattering forward, so
// the limb facing the light blooms and the rest stays soft. Alpha is 1 - T, exactly what the volume occludes, so no
// radial fade is needed: density falls to zero at the sphere boundary and the alpha goes with it.
//
// (This repository's, MIT), the Mercury method on orbkit's look, its idea kept (light diffusing through a soft cloud,
// warm light against cool shadow) and made to read in every state:
//
// - The light stays put. orbkit's light orbited the cloud, so the whole ball brightened and dimmed as it came round
//   (read a 20 % breath); it now hangs behind the cloud's upper right for good (Light orbit is 0 as it ships), and the
//   cloud's own churn is what moves light about: a silver lining where a wisp crosses the limb.
// - A lamp at the heart. The lamp inside (it flashed on each syllable) is now always lit: a warm glow a billow's depth
//   inside the cloud's near face, off centre, that the billows in front of it cut into, the glow leaking between them.
//   That is the look's name made visible: light diffusing through a cloud.
// - A fill. A second, cool light in front, up and to the left, read with one sample: the face that looks at you has
//   form (pale billow tops, dark folds).
// - It turns. The whole field rolls about a leaning axis, several billows across the ball, and each fold's phase
//   runs at its own rate. A turn keeps the ball, so the cloud's mass holds as billows cross the lights. (orbkit's
//   folds all swung on one phase, with less than one billow across the ball.)
// - The clock. The churn runs on the ambient clock (it moves with nobody talking) plus the state's own on the flow
//   clock, which follows the voice.
// - The voice changes the cloud, never its light: the level folds a finer billow into the churn and draws the billows'
//   edges crisp, each onset is a puff of the same, and the flow clock quickens; the lights' power and the cloud's
//   density hold. Listening, the lamp comes nearer still.
// - 36 march steps of orbkit's 56 and 3 shadow steps of 4, the march's start jittered a pixel's own fraction of a
//   step (grain, not rings).
// - The states keep orbkit's palette and are relit, not blown out: the lamp's power is one value in every state.
//
// Step counts were `#define`s (ES 1.0 needs constant loop bounds). The march is STEPS * (1 + LIGHT_STEPS) density
// evaluations, so LIGHT_STEPS is the expensive knob; 4 is enough for readable self-shadowing. (3, and the fill light's
// one sample: the same five evaluations a step; and 36 steps of orbkit's 56, the march's start jittered by a pixel's
// own fraction of a step so the coarser grid leaves grain and not rings.) The source's AA define is 1, so only its
// single-sample path (`acc = nimbusRender(gl_FragCoord.xy)`) is ported.

const S21_STEPS: i32 = 36;
const S21_LIGHT_STEPS: i32 = 3;
const S21_DENSITY_OCT: i32 = 4;

const S21_PI: f32 = 3.14159265359;

// Volume-reactive values, resolved once per fragment in orb() (GLSL's nimbusPower / nimbusDensity globals).
var<private> s21_power: f32;
var<private> s21_density_now: f32;
// The voice's finer billow (0 with nobody talking).
var<private> s21_fine: f32;

// Density inside the sphere. The radial term falls to zero at the boundary, which both bounds the volume and gives the
// soft edge for free. The cos-warp folds the sample point a few times (the same cheap turbulence the other orbs use)
// and the threshold carves that into clumps rather than an even fog.
fn s21_density(p: vec3f, anim_time: f32) -> f32 {
    let shell = 1.0 - length(p) / P_radius();
    if (shell <= 0.0) {
        return 0.0;
    }

    // The cloud turns: the whole field rolls slowly about a leaning axis (toward you over the top), so billows cross
    // the face and the lights, and a turn keeps the ball, so the cloud's mass holds as they do; each fold's phase runs
    // at its own rate. (orbkit's folds all swung on one phase, so every billow swelled and sank in place together every
    // few seconds: a wobble, and part of the look's breath.)
    let ct = anim_time * P_churn();
    let turn = 0.45 * ct;
    let cs = cos(turn);
    let sn = sin(turn);
    // the axis leans 0.5 rad from the upright toward the viewer's right: turn about Y in a frame tipped about Z
    let tip = vec3f(0.878 * p.x + 0.479 * p.y, -0.479 * p.x + 0.878 * p.y, p.z);
    var q = vec3f(cs * tip.x - sn * tip.z, tip.y, sn * tip.x + cs * tip.z) * P_scale();
    var f = 1.0;
    for (var k = 0; k < S21_DENSITY_OCT; k++) {
        q += cos(q.yzx * f + ct * (0.22 + 0.16 * f32(k))) / f;
        f *= 1.8;
    }
    // The voice folds one finer billow into the churn (detail, not light)
    q += s21_fine * cos(q.zxy * 3.3 + anim_time * P_churn() * 1.6) * 0.4;

    let n = (sin(q.x) + sin(q.y) + sin(q.z)) / 3.0 * 0.5 + 0.5;
    // smoothstep against the threshold is the clump control: high threshold leaves sparse wisps, low fills the sphere
    // with even fog: the clumps' edge is its own width (it ran from the threshold to 1, a fog with no outline) and the
    // ball is fog all through (Fog floor), the billows denser within it: no hole is torn in it. The voice draws the
    // billows' edge crisp about its middle (the same cloud, harder outlines).
    let mid = P_threshold() + 0.5 * P_clumpEdge();
    let half = 0.5 * P_clumpEdge() * (1.0 - 0.6 * s21_fine);
    let clump = mix(P_floor(), 1.0, sstep(mid - half, mid + half, n));
    return clump * pow(shell, P_edgeSoft()) * s21_density_now;
}

// Henyey-Greenstein: g > 0 biases scattering forward, which is what gives the bloom on the limb facing the light.
// The physical form's 1/(4*PI) normalisation is dropped here and folded into P_power instead: kept in, the whole term
// sits around 0.02 and the orb renders black unless power is pushed into the hundreds.
fn s21_phase_hg(c: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / pow(max(1.0 + g2 - 2.0 * g * c, 0.0001), 1.5);
}

fn s21_render(frag_coord: vec2f) -> vec4f {
    // The ambient clock carries the churn (it never waits for a voice); the state's own adds on the flow clock
    let anim_time = 6.0 * u.time + P_speed();

    let uv = (2.0 * frag_coord - u.res) / min(u.res.x, u.res.y);
    let ro = vec3f(0.0, 0.0, -P_camDist());
    let rd = normalize(vec3f(uv, P_focal()));

    // Light direction, slowly orbiting so the shading is never static. The z term is kept POSITIVE: the camera looks
    // along +z, so a light also pointing along +z sits behind the cloud. That is the back-lit case, where dot(rd, L)
    // approaches 1 and the forward-scattering phase blooms. Put the light on the camera's side instead and every ray
    // samples the phase function on its back-scatter tail (about ten times smaller) and the orb goes muddy. Light orbit
    // is 0 as it ships, so the light hangs behind the cloud's upper right (the orbit was its breath); the knob stays.
    let orbit = anim_time * P_lightSpin() + 0.6;
    let L = normalize(vec3f(
        cos(orbit) * 0.7,
        0.45,
        sin(orbit) * 0.35 + 0.65
    ));

    let phase = s21_phase_hg(dot(rd, L), P_aniso());
    // The fill: a second, cool light in front of the cloud, up and to the left, read with one sample toward it. The
    // back light only ever showed the cloud's limb; the fill gives the face that looks at you its form: pale billow
    // tops, dark folds between them.
    let F = normalize(vec3f(-0.5, 0.62, -0.6));

    // Start the march at the sphere's front face instead of the camera: every step before that contributes nothing,
    // and at 56 steps they are expensive.
    let to_centre = P_camDist();
    let span = 2.0 * P_radius();
    let dt = span / f32(S21_STEPS);
    // The march starts a pixel's own fraction of a step in, so the 56 steps crossing a billow's edge leave fine grain
    // in place of rings (plasma's jitter)
    let t_start = max(to_centre - P_radius(), 0.0) + (hash(frag_coord) - 0.5) * dt;

    var T = 1.0;
    var scattered = vec3f(0.0);

    // The lamp inside (this style's own): light born in the cloud itself. It is always lit, a warm heart low and left
    // of centre, a billow's depth inside the near face; listening, it comes nearer still, toward you. Its power is the
    // state's alone (it flashed on each syllable and glowed with the level: a pulse). It lights only where there is
    // cloud to light, and the cloud in front of it cuts into its glow.
    let R = P_radius();
    let lamp = mix(vec3f(-0.2 * R, -0.1 * R, -0.35 * R), vec3f(-0.1 * R, 0.05 * R, -0.52 * R), P_listen());
    let lamp_power = P_lamp();
    let lamp_reach = 1.0 / (0.10 * R * R);

    for (var i = 0; i < S21_STEPS; i++) {
        let t = t_start + (f32(i) + 0.5) * dt;
        let p = ro + rd * t;

        let dn = s21_density(p, anim_time);
        if (dn > 0.001) {
            // short march toward the light for self-shadowing
            var shadow = 1.0;
            let lstep = P_radius() / f32(S21_LIGHT_STEPS);
            for (var k = 1; k <= S21_LIGHT_STEPS; k++) {
                let lp = p + L * (f32(k) - 0.5) * lstep;
                shadow *= exp(-s21_density(lp, anim_time) * lstep * P_shadowAbsorb());
            }

            // In-scattered light: warm where lit, cool where the volume shadows itself. The shadow term appears ONCE,
            // inside the mix. Multiplying by it again as a factor scales the shadowed end of the mix toward zero, so
            // the cool colour is always multiplied away and the cloud comes out monochrome beige however it is
            // tinted. P_shadowLift is how much light still reaches the shadowed side.
            let lit = mix(C_shadow() * P_shadowLift(), C_light(), vec3f(shadow));
            scattered += T * dn * dt * lit * phase * s21_power;
            let fill = exp(-s21_density(p + F * 0.3 * P_radius(), anim_time) * 0.3 * P_radius() * P_shadowAbsorb());
            scattered += T * dn * dt * mix(C_shadow(), vec3f(1.0), vec3f(0.55)) * fill * P_fill();
            // the lamp is uniform per frame: when it is out (idle, thinking, between syllables) the step skips it
            if (lamp_power > 0.001) {
                let to_lamp = p - lamp;
                // (it lights the fog more than the billows: a billow drifting through the lamp would otherwise
                // brighten the whole cloud as it passed)
                let glow = mix(dn, 0.35 * s21_density_now, 0.6);
                scattered += T * glow * dt * C_heart() * lamp_power * exp(-dot(to_lamp, to_lamp) * lamp_reach);
            }

            T *= exp(-dn * dt * P_absorb());
            if (T < 0.01) {
                break;
            }
        }
    }

    // a soft ambient body so the unlit side is not pure black
    let body = 1.0 - T;
    scattered += C_shadow() * body * P_ambient();

    return vec4f(scattered, body);
}

fn orb(fc: vec2f) -> vec4f {
    // (orbkit: agent output turned the light up and user input thickened the cloud.) Churn is deliberately NOT
    // volume-scaled: it multiplies the accumulated clock into a phase (animTime * churn), so scaling it by the live
    // volume would turn every volume wobble into a phase jump the size of the whole clock. The light's power and the
    // cloud's density are the state's alone; the voice (yours while it listens, its own while it speaks) is the finer
    // billow.
    s21_power = P_power();
    s21_density_now = P_density();
    // Each onset (the kick) is a puff of the same: the billows crisp for a moment (it was a flash of the lamp).
    s21_fine = clamp(
        u.input_level * P_listen() + u.output_level * P_talk() + 0.5 * P_kick() * (P_listen() + P_talk()),
        0.0,
        1.0
    );

    // AA is 1 in the source: one sample at the pixel centre.
    let acc = s21_render(fc);

    let col = tanh3(acc.rgb * P_exposure());
    let a = clamp(acc.a * P_alphaGain(), 0.0, 1.0);

    // Emitted/scattered light, so rgb is already premultiplied: do NOT multiply by alpha again (see orbkit's shdr-31).
    return vec4f(col, a);
}

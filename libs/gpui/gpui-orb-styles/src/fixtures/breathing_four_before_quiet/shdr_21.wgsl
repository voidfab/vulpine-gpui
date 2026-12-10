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
// Step counts were `#define`s (ES 1.0 needs constant loop bounds). The march is STEPS * (1 + LIGHT_STEPS) density
// evaluations, so LIGHT_STEPS is the expensive knob; 4 is enough for readable self-shadowing. The source's AA define
// is 1, so only its single-sample path (`acc = nimbusRender(gl_FragCoord.xy)`) is ported.

const S21_STEPS: i32 = 56;
const S21_LIGHT_STEPS: i32 = 4;
const S21_DENSITY_OCT: i32 = 4;

const S21_PI: f32 = 3.14159265359;

// Volume-reactive values, resolved once per fragment in orb() (GLSL's nimbusPower / nimbusDensity globals).
var<private> s21_power: f32;
var<private> s21_density_now: f32;

// Density inside the sphere. The radial term falls to zero at the boundary, which both bounds the volume and gives the
// soft edge for free. The cos-warp folds the sample point a few times (the same cheap turbulence the other orbs use)
// and the threshold carves that into clumps rather than an even fog.
fn s21_density(p: vec3f, anim_time: f32) -> f32 {
    let shell = 1.0 - length(p) / P_radius();
    if (shell <= 0.0) {
        return 0.0;
    }

    var q = p * P_scale();
    var f = 1.0;
    for (var k = 0; k < S21_DENSITY_OCT; k++) {
        q += cos(q.yzx * f + anim_time * P_churn()) / f;
        f *= 1.8;
    }

    let n = (sin(q.x) + sin(q.y) + sin(q.z)) / 3.0 * 0.5 + 0.5;
    // smoothstep against the threshold is the clump control: high threshold leaves sparse wisps, low fills the
    // sphere with even fog
    let clump = sstep(P_threshold(), 1.0, n);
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
    let anim_time = P_speed(); // integrated clock

    let uv = (2.0 * frag_coord - u.res) / min(u.res.x, u.res.y);
    let ro = vec3f(0.0, 0.0, -P_camDist());
    let rd = normalize(vec3f(uv, P_focal()));

    // Light direction, slowly orbiting so the shading is never static. The z term is kept POSITIVE: the camera looks
    // along +z, so a light also pointing along +z sits behind the cloud. That is the back-lit case, where dot(rd, L)
    // approaches 1 and the forward-scattering phase blooms. Put the light on the camera's side instead and every ray
    // samples the phase function on its back-scatter tail (about ten times smaller) and the orb goes muddy.
    let L = normalize(vec3f(
        cos(anim_time * P_lightSpin()) * 0.7,
        0.45,
        sin(anim_time * P_lightSpin()) * 0.35 + 0.65
    ));

    let phase = s21_phase_hg(dot(rd, L), P_aniso());

    // Start the march at the sphere's front face instead of the camera: every step before that contributes nothing,
    // and at 56 steps they are expensive.
    let to_centre = P_camDist();
    let t_start = max(to_centre - P_radius(), 0.0);
    let span = 2.0 * P_radius();
    let dt = span / f32(S21_STEPS);

    var T = 1.0;
    var scattered = vec3f(0.0);

    // The lamp inside (this style's own): light born in the cloud itself. Speaking, each onset of the voice is a flash
    // at the cloud's heart, lightning lighting it from within; listening, the lamp moves to the near face, toward you,
    // glowing with your level and flaring on your syllables. It lights only where there is cloud to light.
    let R = P_radius();
    let lamp = mix(vec3f(0.0, 0.05, 0.0), vec3f(0.0, 0.08, -0.55 * R), P_listen());
    let lamp_power = P_kick() * (P_talk() + P_listen()) * 2.2 + P_listen() * (0.2 + 1.1 * u.input_level);
    let lamp_reach = 1.0 / (0.22 * R * R);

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
            // the lamp is uniform per frame: when it is out (idle, thinking, between syllables) the step skips it
            if (lamp_power > 0.001) {
                let to_lamp = p - lamp;
                scattered += T * dn * dt * C_light() * lamp_power * exp(-dot(to_lamp, to_lamp) * lamp_reach);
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
    // Agent output turns the light up; user input thickens the cloud. Both are AMPLITUDES. Churn is deliberately NOT
    // volume-scaled: it multiplies the accumulated clock into a phase (animTime * churn), so scaling it by the live
    // volume would turn every volume wobble into a phase jump the size of the whole clock.
    s21_power = P_power() * (0.7 + 0.9 * u.output_level);
    s21_density_now = P_density() * (1.0 + 0.35 * u.input_level);

    // AA is 1 in the source: one sample at the pixel centre.
    let acc = s21_render(fc);

    let col = tanh3(acc.rgb * P_exposure());
    let a = clamp(acc.a * P_alphaGain(), 0.0, 1.0);

    // Emitted/scattered light, so rgb is already premultiplied: do NOT multiply by alpha again (see shdr-31).
    return vec4f(col, a);
}

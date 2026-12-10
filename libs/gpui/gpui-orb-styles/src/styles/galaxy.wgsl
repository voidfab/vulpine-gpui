// SHDR-32, ported from orbkit's orbs/orbs/shdr-32.tsx (MIT, Copyright (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit).
//
// A galaxy, marched as a volume of gas and dust inside the ball. The ray walks through the ball and at every step
// reads a DENSITY, accumulates its emission front-to-back and carries a transmittance so the near gas veils the far.
//
// - A FLARED DISC: density falls exponentially in the cylindrical radius and in height above the plane, with a scale
//   height that grows outward (razor-thin at the core, puffed toward the rim). A Gaussian BULGE sits on the centre.
// - LOG-SPIRAL ARMS modulate it: cos(N*phi - k*log(rho)), raised to a power for lanes. N multiplies phi so it stays
//   an integer (continuity across the branch cut) and, with k, never moves between states.
// - TURBULENCE: the family's feedback curl (q += cos(q.yzx * f + t) / f, four octaves), the clock entering as a
//   shared phase so the gas boils coherently; thresholded into clumps, and it wobbles the arm phase so arms fray.
// - DUST is the absorption: a vec3 transmittance with extinction weighted toward blue, so light seen through thick
//   gas comes out reddened, from the physics rather than a painted-on colour.
// - The colour is a ramp keyed to the cylindrical radius (core, inner arms, outer arms); the bulge whitens toward
//   the core colour.
// - STARS are not marched (a volumetric point smears into a streak): a hashed lattice evaluated at the ray's analytic
//   hit with the galactic plane, denser in the arms, dimmed by the transmittance the march left.
//
// The plane is tilted toward the viewer and turns on its own integrated clock. Orb-family conventions: the analytic
// silhouette from orbkit's shdr-01, tanh tone map with a tunable knee, alpha from the peak channel for emitted light, a night
// fill so the ball reads as a solid sphere behind the gas.

const S32_STEPS: i32 = 56;
const S32_TURB_OCT: i32 = 4;

// Volume-reactive values, resolved once per fragment in orb().
var<private> s32_gal_density: f32;
var<private> s32_gal_core: f32;
var<private> s32_gal_falloff: f32;

// The GLSL `galaxy` returned the density and wrote the arm weight and the cylindrical radius through `out` params.
struct S32_Gal {
    dens: f32,
    arm: f32,
    rho: f32,
};

// The galactic density at a point in the galaxy's own frame: the disc lies in xz, the normal is y. Returns the
// density, the arm weight and the cylindrical radius for the colour.
fn s32_galaxy(p: vec3f, t: f32) -> S32_Gal {
    let rho = length(p.xz);
    let h = p.y;
    // atan(0, 0) is undefined; the exact axis is all bulge anyway
    var phi = 0.0;
    if (rho > 1e-4) {
        phi = atan2(p.z, p.x);
    }
    let lr = log(max(rho, 0.02));
    let arm_phase = phi * P_arms() - P_wind() * lr;

    // feedback curl turbulence, shared phase
    var q = p * P_turbScale();
    var f = 1.0;
    for (var k = 0; k < S32_TURB_OCT; k++) {
        q += cos(q.yzx * f + t) / f;
        f *= 1.9;
    }
    let n = (sin(q.x) + sin(q.y) + sin(q.z)) / 3.0 * 0.5 + 0.5;
    let clump = sstep(P_threshold(), 1.0, n);

    var arm = 0.5 + 0.5 * cos(arm_phase + (n - 0.5) * P_ragged());
    arm = pow(arm, P_armSharp());

    let scale_h = P_thick() * (0.12 + rho);
    let disc = exp(-rho * s32_gal_falloff) * exp(-abs(h) / scale_h);
    let bulge = exp(-dot(p, p) * P_bulge());

    let dens = disc * (0.08 + 1.6 * arm) * (0.25 + 0.75 * clump) + bulge * s32_gal_core;
    return S32_Gal(dens * s32_gal_density, arm, rho);
}

// One lattice of hashed stars. Each cell either carries a star or not, at a hashed position, with its own twinkle
// rate; the 3x3 neighbourhood is gathered so a star near a cell wall is not clipped.
fn s32_star_field(p: vec2f, density: f32, size: f32, twinkle_t: f32) -> f32 {
    let id = floor(p);
    let f = fract(p);
    var acc = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let o = vec2f(f32(i), f32(j));
            let cid = id + o;
            let h = hash(cid);
            if (h > density) {
                continue;
            }
            let sp = o + vec2f(hash(cid + 1.3), hash(cid + 2.7));
            let dd = length(f - sp);
            let tw = 0.55 + 0.45 * sin(twinkle_t * (1.5 + 5.0 * hash(cid + 5.1)) + h * 40.0);
            let sz = size * (0.5 + 1.2 * hash(cid + 8.9) * hash(cid + 8.9));
            acc += tw * exp(-dd * dd / (sz * sz)) * (0.4 + 0.6 * h / max(density, 0.001));
        }
    }
    return acc;
}

fn s32_galaxy_render(frag_coord: vec2f) -> vec4f {
    let uv = (2.0 * frag_coord - u.res) / min(u.res.x, u.res.y);
    let ro = vec3f(0.0, 0.0, P_camDist());
    let rd = normalize(vec3f(uv, -P_focal()));

    let t = P_churn(); // integrated clock: the turbulence boils
    let spin = P_spin(); // integrated clock: the disc turns

    // the galaxy frame: tip about x by the tilt, then turn about the disc's own normal
    let ct = cos(P_tilt());
    let st = sin(P_tilt());
    let cs = cos(spin);
    let sn = sin(spin);

    var acc = vec3f(0.0);
    var trans = vec3f(1.0);
    // The density wave (this style's own): each onset of the voice is a wave of starbirth through the disc, a bright
    // ring in the gas at a radius that runs outward from the core while it speaks and spirals in from the rim while it
    // listens (the voice falling in, like matter onto the core). It lights only gas that is there, so it follows the
    // arms.
    let travel = 1.0 - P_kick();
    let wave_r = mix(travel, 1.0 - travel, P_listen()) * 0.95;
    let wave_amp = P_kick() * (P_talk() + P_listen()) * 2.2;
    // extinction weighted to blue, so thick gas reddens what is behind it
    let absorb = vec3f(0.7, 1.0, 1.5) * P_absorb();

    // march only the span the envelope can light
    var z = max(P_camDist() - P_envRadius() * 1.05, 0.0);
    let z_end = P_camDist() + P_envRadius() * 1.05;
    let dt = (z_end - z) / f32(S32_STEPS);
    // a hashed start offset per pixel hides the step banding
    z += dt * hash(frag_coord * 0.37);

    for (var i = 0; i < S32_STEPS; i++) {
        let p = ro + rd * z;

        // envelope: nothing outside the ball contributes
        let env = 1.0 - sstep(P_envRadius() * 0.92, P_envRadius(), length(p));
        if (env > 0.001) {
            // into the galaxy frame
            var g = vec3f(p.x, p.y * ct - p.z * st, p.y * st + p.z * ct);
            g = vec3f(g.x * cs - g.z * sn, g.y, g.x * sn + g.z * cs);

            let gal = s32_galaxy(g / P_envRadius(), t);
            let d = gal.dens * env;

            // the colour ramp, keyed to radius from the core
            let ramp = mix(C_inner(), C_outer(), sstep(0.12, P_hueReach(), gal.rho));
            let core_w = exp(-gal.rho * gal.rho * P_bulge() * 0.6);
            // the wave is uniform per frame: between onsets the step skips its exp
            var wave = 1.0;
            if (wave_amp > 0.001) {
                let wd = (gal.rho - wave_r) / 0.07;
                wave += wave_amp * exp(-wd * wd);
            }
            let emit = mix(ramp, C_core(), core_w) * (0.6 + 0.6 * gal.arm) * wave;

            acc += trans * d * emit * dt;
            trans *= exp(-d * absorb * dt);
        }

        z += dt;
        if (trans.g < 0.004 || z > z_end) {
            break;
        }
    }

    return vec4f(acc, 1.0 - trans.g);
}

fn orb(fc: vec2f) -> vec4f {
    // The beat: one wave on the core-beat clock, shared by the core flare and the disc's breathing. Both depths are
    // amplitudes, so they stage cleanly.
    let wave = 0.5 + 0.5 * cos(P_beat());
    s32_gal_density = P_density() * (1.0 + 0.35 * u.input_level);
    // Listening: the core brightens with your level, the galaxy drawing your voice in.
    s32_gal_core = P_core() * (1.0 + 0.7 * u.output_level + P_listen() * (0.2 + 1.4 * u.input_level))
        * (1.0 + P_pulse() * wave);
    // breathing: the disc's falloff relaxes on the wave, so the whole disc swells outward and draws back — a smooth
    // exponential, safe to sweep
    s32_gal_falloff = P_falloff() / (1.0 + P_breathe() * wave);

    let march = s32_galaxy_render(fc);
    // GLSL added the stars into acc.rgb in place; WGSL cannot assign a multi-component swizzle, so the rgb is a var.
    var glow = march.rgb;
    let march_a = march.a;

    // Stars, at the ray's exact hit with the galactic plane. The plane is the tilted xz-plane through the origin; its
    // world normal is the tilted y. The lattice lives in the disc's own turning frame, so the stars turn with the gas,
    // and the march's transmittance dims them through the dust.
    {
        let sro = vec3f(0.0, 0.0, P_camDist());
        let srd = normalize(vec3f(orb_uv(fc), -P_focal()));
        let ct = cos(P_tilt());
        let st = sin(P_tilt());
        let nrm = vec3f(0.0, ct, st);
        let denom = dot(nrm, srd);
        if (abs(denom) > 1e-4) {
            let th = -dot(nrm, sro) / denom;
            let q = sro + srd * th;
            if (th > 0.0 && dot(q, q) < P_envRadius() * P_envRadius() * 0.9) {
                let g = vec3f(q.x, q.y * ct - q.z * st, q.y * st + q.z * ct) / P_envRadius();
                let cs = cos(P_spin());
                let sn = sin(P_spin());
                let gp = vec2f(g.x * cs - g.z * sn, g.x * sn + g.z * cs);
                let rho = length(gp);
                var phi = 0.0;
                if (rho > 1e-4) {
                    phi = atan2(gp.y, gp.x);
                }
                let arm_w = 0.5 + 0.5 * cos(phi * P_arms() - P_wind() * log(max(rho, 0.02)));
                let sf = s32_star_field(gp * P_starScale(), P_starDensity() * (0.3 + 0.7 * arm_w), 0.12, P_twinkle());
                let veil = 1.0 - march_a; // what the march let through
                glow += vec3f(1.0, 0.97, 0.9) * sf * P_stars() * exp(-rho * 1.5) * (0.25 + 0.75 * veil);
            }
        }
    }

    // tanh tone map per channel, tunable knee
    var col = tanh3(glow / max(P_exposure(), 0.01));
    col = pow(clamp(col, vec3f(0.0), vec3f(1.0)), vec3f(P_contrast()));

    // saturation about luminance, then the tint
    let lum = dot(col, vec3f(0.299, 0.587, 0.114));
    col = mix(vec3f(lum), col, P_saturation());
    col *= C_tint();

    // alpha from the brightest channel — emitted light (see orbkit's shdr-18)
    let peak = max(col.r, max(col.g, col.b));
    var a = clamp(peak * P_alphaGain(), 0.0, 1.0);

    // the night behind: a fill so the ball is a solid sphere, not a cut-out
    col += C_deep() * P_fill();
    a = max(a, P_fill());

    // Analytic silhouette — identical construction to orbkit's shdr-01: exact ray-to-centre distance against the radius,
    // colour AND alpha.
    let mrd = normalize(vec3f(orb_uv(fc), -P_focal()));
    let closest = length(cross(vec3f(0.0, 0.0, P_camDist()), mrd));
    let band = mix(0.35, 0.012, clamp(P_edge(), 0.0, 1.0));
    let mask = 1.0 - sstep(P_envRadius() * (1.0 - band), P_envRadius() * 1.005, closest);
    col *= mask;
    a *= mask;

    // a fresnel rim on the glass, inside the mask
    let fres = sstep(P_envRadius() * 0.7, P_envRadius(), closest);
    col += C_rim() * P_rim() * fres * fres * mask;

    // safety taper at the frame boundary — colour as well as alpha
    let r2d = length(orb_uv(fc));
    let fade = 1.0 - sstep(P_edgeFade(), 1.0, r2d);
    col *= fade;
    a *= fade;

    // Emitted light, so rgb is already premultiplied — do NOT scale by alpha again (see the same note in orbkit's shdr-31).
    return vec4f(col, a);
}

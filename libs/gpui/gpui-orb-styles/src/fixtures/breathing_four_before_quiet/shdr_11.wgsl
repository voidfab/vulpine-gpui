// SHDR-11, ported from orbkit's orbs/orbs/shdr-11.tsx (MIT, Copyright (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit).
//
// The quantum-orbital orb. Renders |psi|^2 of a hydrogen-like wave function projected onto the orb's dome, shaded with
// rainbow chromatic bands over a dark metallic sphere. The dome point is rotated around Y (the fake 3D of a flat
// disc), its spin axis precesses so the pattern never settles into a visible loop, and a drifting fbm field warps the
// 3D domain so the wave function smears and migrates around the sphere instead of wobbling in place.

const S11_PI: f32 = 3.14159265359;

fn orb(fc: vec2f) -> vec4f {
    let uv = orb_uv(fc);
    let r2d = length(uv);
    let R = P_radius() + P_swell() * u.input_level;
    let mask = sstep(0.012, -0.012, r2d - R);
    let nr = clamp(r2d / max(R, 0.001), 0.0, 1.0);
    let z = sqrt(max(1.0 - nr * nr, 0.0));

    // P_speed and P_flowSpeed arrive pre-integrated as clocks (see OrbParamDef.integrate), so state transitions stay
    // phase-continuous. The state volumes reshape the orbital itself: the params set the base, input/output excitement
    // bends zoom, radial form, probability and chroma, so each state settles into a different interference pattern.
    let pos_scale = P_posScale() * (0.8 + 0.45 * u.output_level + 0.2 * u.input_level);
    let radial_pow = P_radialPow() * (0.7 + 0.8 * u.output_level);
    let radial_decay = P_radialDecay() * (1.25 - 0.5 * u.output_level);
    let prob_pow = P_probPow() * (1.3 - 0.55 * u.output_level);
    let prob_gain = P_probGain() * (0.7 + 0.6 * u.output_level + 0.5 * u.input_level);
    let wave_freq = P_waveFreq() * (0.6 + 1.0 * u.output_level);
    let chroma_spread = P_chromaSpread() * (0.6 + 0.9 * u.output_level + 0.5 * u.input_level);

    // dome point rotated around Y: the fake 3D of the flat disc
    let anim_time = P_speed(); // integrated clock
    let cos_t = cos(anim_time * P_rotSpeed());
    let sin_t = sin(anim_time * P_rotSpeed());
    let sp = vec3f(uv / max(R, 0.001), z) * pos_scale;
    var pos = vec3f(sp.x * cos_t - sp.z * sin_t, sp.y, sp.x * sin_t + sp.z * cos_t);

    // precession: the rotation axis itself drifts, so the pattern never settles into a repeating spin
    let tilt = sin(anim_time * 0.21 + 1.7) * P_precess();
    let cx = cos(tilt);
    let sx = sin(tilt);
    pos = vec3f(pos.x, pos.y * cx - pos.z * sx, pos.y * sx + pos.z * cx);

    // liquid flow: drifting fbm warps the 3D domain, so the wave function smears and migrates around the sphere
    // instead of wobbling in place. (sampled on pos components: continuous everywhere, no phi seam)
    let flow_t = P_flowSpeed(); // integrated clock
    let f_amp = P_flowAmp() * (0.7 + 0.6 * u.output_level + 0.4 * u.input_level);
    let w = vec3f(
        fbm(pos.yz * P_flowScale() + vec2f(flow_t * 0.70, -flow_t * 0.40)),
        fbm(pos.zx * P_flowScale() + vec2f(-flow_t * 0.55, flow_t * 0.62) + 3.7),
        fbm(pos.xy * P_flowScale() + vec2f(flow_t * 0.50, flow_t * 0.85) + 7.1)
    );
    pos += (w - 0.5) * f_amp;

    let r = length(pos) + 0.001;
    let theta = acos(clamp(pos.y / r, -1.0, 1.0));
    let phi = atan2(pos.z, pos.x);

    let a0 = 0.5;
    let rho = 2.0 * r / (5.0 * a0);
    let radial = pow(rho, radial_pow) * exp(-rho / radial_decay);
    let angular = pow(sin(theta), 3.0) * cos(phi + anim_time * 0.2); // single lobe

    let psi = radial * angular;
    var probability = psi * psi;

    // travelling spiral wave: the modulation moves across the surface instead of pulsing in place. The azimuthal
    // harmonic count must be a whole number, else sin(phi * f) doesn't line up across the +/-PI wrap and leaves a
    // vertical meridian seam. Snap it to the nearest integer.
    let wave_n = max(1.0, floor(wave_freq + 0.5));
    let wave_phase = phi * wave_n + theta * 2.5 - anim_time * 2.0;
    probability *= (0.85 + 0.15 * sin(wave_phase));

    // drifting bright patches, like convection cells wandering the surface
    let patches = fbm(pos.xy * 1.6 + vec2f(flow_t * 0.4, -flow_t * 0.3));
    probability *= 0.65 + 0.7 * patches;

    probability = pow(probability, prob_pow) * prob_gain;
    probability = clamp(probability, 0.0, 1.0);

    let fresnel = pow(1.0 - z, 1.5);

    // rainbow chromatic aberration
    let chroma_offset = phi * 2.0 + theta * 1.5 + anim_time * 0.3 + probability * 3.0;
    var rainbow = vec3f(
        sin(chroma_offset) * 0.5 + 0.5,
        sin(chroma_offset + chroma_spread) * 0.5 + 0.5,
        sin(chroma_offset + chroma_spread * 2.0) * 0.5 + 0.5
    );
    rainbow = normalize(rainbow + 0.01) * length(rainbow);

    let band_freq = chroma_offset * 3.0 + fresnel * 2.4;
    let chromatic_bands = vec3f(
        sin(band_freq) * 0.5 + 0.5,
        sin(band_freq + 2.094) * 0.5 + 0.5,
        sin(band_freq + 4.189) * 0.5 + 0.5
    );

    var glow_color = mix(rainbow, chromatic_bands, vec3f(0.12));
    glow_color = pow(glow_color, vec3f(0.8));

    let dark_metal = vec3f(P_metalDark());
    let light_metal = mix(vec3f(0.9, 0.92, 0.95), glow_color, vec3f(0.7));

    let metal_gradient = sstep(0.0, 1.0, probability * 0.7 + fresnel * 0.3);
    let metal_color = mix(dark_metal, light_metal, vec3f(metal_gradient));

    let orb_glow = P_glow() + 0.6 * u.output_level;
    let total_glow = (0.25 + fresnel * 0.6 + probability * 0.8) * orb_glow;
    let glow_amount = clamp(pow(total_glow, 0.7), 0.0, 1.0);

    var surface_color = mix(metal_color, glow_color, vec3f(glow_amount));

    let nrm = vec3f(uv / max(R, 0.001), z);
    let specular = pow(max(dot(nrm, normalize(vec3f(1.0, 1.0, 2.0))), 0.0), 32.0);
    surface_color += mix(vec3f(1.0), glow_color, vec3f(0.6)) * specular * 0.4;

    // The quantum jump (this style's own): each onset of the voice emits one bright shell, a spectral line in the
    // orbital's own colours. Speaking, it leaves the nucleus and travels out to the rim as the kick decays; listening,
    // it starts at the rim and falls inward, the voice arriving. Listening also lights the limb with the user's level,
    // the orbital leaning toward the voice.
    let travel = 1.0 - P_kick();
    let shell_r = mix(travel, 1.0 - travel, P_listen());
    let shell = exp(-pow((nr - shell_r) / 0.06, 2.0)) * P_kick() * (P_talk() + P_listen());
    surface_color += glow_color * shell * 1.4;
    let limb = P_listen() * pow(1.0 - z, 3.0) * (0.35 + 1.2 * u.input_level);
    surface_color += mix(vec3f(0.85, 0.9, 1.0), glow_color, vec3f(0.5)) * limb;

    // The optional chrome finish (0 by default, so the look is untouched): the metal family's chrome (Mercury's, this
    // repository's own) over this field: the sphere mirrors a made-up room, pushed toward bright and dark, brightened
    // at grazing angles, tinted in the orbital's own colours along its gradient, its highlights compressed by a tanh.
    // The body turns solid where the finish is whole.
    var chrome_cover = 0.0;
    if P_chrome() > 0.0 {
        let bend = vec3f(uv / max(R, 0.001) * 0.55 - (glow_color.rg - glow_color.gb) * 0.25, z);
        let n = normalize(bend);
        let r = vec3f(2.0 * n.z * n.x, 2.0 * n.z * n.y, 2.0 * n.z * n.z - 1.0);
        var l = mix(0.34, 1.0, sstep(-0.7, 0.85, r.y));
        let band = (r.y + 0.08) * 5.0;
        l *= 1.0 - 0.45 * exp(-band * band);
        l += 1.4 * exp(-6.0 * (1.0 - dot(r, normalize(vec3f(-0.5, 0.65, 0.55)))));
        let lc = clamp(l, 0.0, 1.0);
        l = lc + (lc * lc * (3.0 - 2.0 * lc) - lc) * 0.7 + max(l - 1.0, 0.0);
        let cosv = clamp(n.z, 0.0, 1.0);
        let fres = 0.62 + 0.38 * pow(1.0 - cosv, 5.0);
        var chrome = vec3f(0.82, 0.86, 0.93) * l * fres + vec3f(0.21 * pow(1.0 - cosv, 3.0));
        let thin = clamp(0.4 * probability + 0.75 * pow(1.0 - cosv, 2.5), 0.0, 1.0);
        chrome = mix(chrome, chrome * glow_color * 1.5 + glow_color * 0.15, 0.4 * thin);
        chrome = tanh3(chrome * 1.3);
        surface_color = mix(surface_color, chrome, vec3f(P_chrome()));
        chrome_cover = P_chrome();
    }

    // The mic off. This style's colours live here, not in its schema, so it greys itself toward the shared warm grey by
    // the face's `mute` (the same 0.88 mix every other style takes).
    let lum = dot(surface_color, vec3f(0.299, 0.587, 0.114));
    surface_color = mix(surface_color, lum * vec3f(1.0, 0.94, 0.85), vec3f(0.88 * P_mute()));

    let visibility = clamp(
        probability * 1.2 + fresnel * 0.3 + P_baseVis() + u.input_level * 0.15 + shell * 0.6 + limb * 0.5,
        0.0,
        1.0
    );

    let a = mask * mix(visibility, 1.0, chrome_cover);
    return vec4f(surface_color * a, a);
}

// SHDR-11, ported from orbkit's orbs/orbs/shdr-11.tsx (MIT, Copyright (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit).
//
// The quantum-orbital orb: a dark steel ball wearing an electron's orbital as an iridescent film. The film is |psi|^2
// of a wave function on the sphere, shaded in orbkit's rainbow chroma (a pale interference white with colour fringes at
// its edges) over a dark metallic sphere, lit by one hard lamp. The ball turns about an axis that slowly precesses and a
// drifting fbm field warps the domain, so the film smears and migrates as a liquid film does.
//
// (This repository's, MIT), the Mercury method on orbkit's look, its idea kept (a dark metal ball, an orbital's lobes
// in rainbow chroma) and made true:
//
// - The orbital is one. orbkit's single lobe (sin^3 theta cos phi) is replaced by a superposition of spherical
//   harmonics of even order (l = 2 while it rests and listens, l = 4 while it thinks and speaks), written out as
//   polynomials of the direction and normalised, so the film's light over the whole sphere is the wave function's norm:
//   1, always. Every term is even, so |psi|^2 is the same at a point and at the point opposite: whatever turns out of
//   sight turns into sight on the other side, and the ball cannot go dark as its one lobe did (read a 21 % breath). The
//   terms' phases run at different rates, as states of different energy do, so the lobes slide, lean and trade places;
//   nothing pulses because nothing is added.
// - The nodes are steel. Where the electron never is, the dark polished ball shows: a faint horizon, one pin-sharp
//   lamp, a thin rim. The film stands a little proud of it (the slope of |psi|^2 tips the normal), so the lamp
//   catches the lobes' shoulders: embossed, not painted.
// - The chroma is the wave. The hue runs with the wave function's phase and its fringe order with |psi|^2, so the
//   colour bands follow the lobes' contours, pale at a lobe's crown and coloured at its edge.
// - The voice changes the orbital, never its light: listening, your level tips the orbital toward you (a turn, which
//   costs no light) and mixes in a little of a neighbour state; speaking, the voice splits the lobes finer (a higher
//   harmonic); the flow clock quickens with it. Each onset sends one ring of shifted colour through the film (the
//   quantum jump) with a third of its old light.
// - A film seen at a slant is deeper along the line of sight, and the tint is a hue at a level brightness: what the
//   ball's curve hides of a lobe the lobe gives back, so the light on screen holds as the lobes turn.
// - At rest (Idle, Reduce Motion) the clocks stop and the picture holds.

const S11_PI: f32 = 3.14159265359;

fn s11_cmul(a: vec2f, b: vec2f) -> vec2f {
    return vec2f(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x);
}

fn s11_cis(a: f32) -> vec2f {
    return vec2f(cos(a), sin(a));
}

// The wave function at the unit direction d (the orbital's axis is y), a complex number. Each term is a spherical
// harmonic Y(l, m) as a polynomial: its polar part in c = cos(theta) times (x + iz)^m, scaled so its mean square
// over the sphere is 1, turned by its own phase. Three families share the film by the state's weights (a transition
// is itself a superposition) and the whole is divided by the root of the weights' squares, so the mean of |psi|^2
// over the sphere stays 1 whatever the state and the voice.
//
// - rest and listening (l = 2): the dumbbell-and-ring (m = 0) with the four-lobed clover (m = 2) beating against it;
//   `lean` (your level) mixes in the tilted pair (m = 1);
// - thinking (l = 4): the m = 3 and m = 1 rings, whose beat is two crests running round the ball (a current), over a
//   little of the zonal bands (m = 0);
// - speaking (l = 4): the m = 2 lobes over the zonal bands, and `fine` (the voice) mixes in the eight-lobed m = 4.
fn s11_psi(d: vec3f, t: f32, think: f32, talk: f32, lean: f32, fine: f32) -> vec2f {
    let c = d.y;
    let c2 = c * c;
    let e1 = vec2f(d.x, d.z);
    let e2 = s11_cmul(e1, e1);
    let e3 = s11_cmul(e2, e1);
    let e4 = s11_cmul(e2, e2);
    let rest = max(1.0 - think - talk, 0.0);

    let y20 = 1.118034 * (3.0 * c2 - 1.0);
    let y21 = 2.738613 * c;
    let y22 = 1.369306;
    let y40 = 0.375 * (35.0 * c2 * c2 - 30.0 * c2 + 3.0);
    let y41 = 1.677051 * c * (7.0 * c2 - 3.0);
    let y42 = 1.185854 * (7.0 * c2 - 1.0);
    let y43 = 4.437060 * c;
    let y44 = 1.568743;

    let a_r = vec3f(0.78, 0.56, 0.16 * lean) * rest;
    let a_k = vec3f(0.70, 0.64, 0.30) * think;
    let a_s = vec3f(0.72, 0.52, 0.70 * fine) * talk;

    var psi = a_r.x * vec2f(y20, 0.0)
        + a_r.y * y22 * s11_cmul(e2, s11_cis(-0.6 * t))
        + a_r.z * y21 * s11_cmul(e1, s11_cis(0.34 * t + 1.0));
    psi += a_k.x * y43 * e3
        + a_k.y * y41 * s11_cmul(e1, s11_cis(-1.3 * t))
        + a_k.z * y40 * s11_cis(0.7 * t + 2.0);
    psi += a_s.x * y42 * e2
        + a_s.y * y40 * s11_cis(-1.1 * t)
        + a_s.z * y44 * s11_cmul(e4, s11_cis(0.8 * t + 0.6));
    let norm = dot(a_r, a_r) + dot(a_k, a_k) + dot(a_s, a_s);
    return psi / sqrt(max(norm, 1e-4));
}

// The flow field: two octaves of the prelude's noise (broad and smooth: the film smears, it does not crinkle).
fn s11_flow(p: vec2f) -> f32 {
    return 0.67 * noise(p) + 0.33 * noise(p * 2.03 + vec2f(11.7, 7.3));
}

fn orb(fc: vec2f) -> vec4f {
    let uv = orb_uv(fc);
    let r2d = length(uv);
    // the ball keeps its size (Input swell is 0 as it ships; the knob stays)
    let R = P_radius() + P_swell() * u.input_level;
    let mask = sstep(0.012, -0.012, r2d - R);
    let nr = clamp(r2d / max(R, 0.001), 0.0, 1.0);
    let z = sqrt(max(1.0 - nr * nr, 0.0));
    let nrm = vec3f(uv / max(R, 0.001), z);

    // The orbital's clock: the ambient clock (which never waits for a voice: 0.45 clock seconds a real second while
    // live) plus the state's own on the flow clock (P_speed arrives integrated, so a change of state never jumps).
    let anim_time = 0.9 * u.time + P_speed();
    let listen = clamp(P_listen(), 0.0, 1.0);
    let think = clamp(P_think(), 0.0, 1.0);
    let talk = clamp(P_talk(), 0.0, 1.0);
    let lean = listen * (0.25 + 0.75 * u.input_level);
    let fine = 0.8 + 0.2 * u.output_level;

    // the ball turns about Y; its axis leans toward the viewer and precesses, so the pattern never settles into a
    // repeating spin
    // (P_rotSpeed arrives integrated, as the other rates do: a rate that glides between states must never multiply a
    // clock, or the ball jumps by the clock's whole age as it glides)
    let spin = 0.12 * u.time + 0.5 * P_rotSpeed();
    let cos_t = cos(spin);
    let sin_t = sin(spin);
    var pos = vec3f(nrm.x * cos_t - nrm.z * sin_t, nrm.y, nrm.x * sin_t + nrm.z * cos_t);
    // (listening, your level tips the axis toward you: the lobes lean to the voice by turning, which costs no light)
    let tilt = 0.85 + sin(anim_time * 0.21 + 1.7) * P_precess() + 0.4 * listen * u.input_level;
    let cx = cos(tilt);
    let sx = sin(tilt);
    pos = vec3f(pos.x, pos.y * cx - pos.z * sx, pos.y * sx + pos.z * cx);

    // liquid flow: drifting fbm warps the direction, so the film smears and migrates around the sphere instead of
    // turning as a decal. (sampled on pos components: continuous everywhere, no phi seam)
    let flow_t = 0.35 * u.time + P_flowSpeed();
    let fs = P_flowScale() * P_posScale() * 4.0;
    let w = vec3f(
        s11_flow(pos.yz * fs + vec2f(flow_t * 0.70, -flow_t * 0.40)),
        s11_flow(pos.zx * fs + vec2f(-flow_t * 0.55, flow_t * 0.62) + 3.7),
        s11_flow(pos.xy * fs + vec2f(flow_t * 0.50, flow_t * 0.85) + 7.1)
    );
    let dir = normalize(pos + (w - 0.5) * P_flowAmp());

    let psi = s11_psi(dir, anim_time, think, talk, lean, fine);
    let density = dot(psi, psi);
    let phase = atan2(psi.y, psi.x);

    // the film: thin where the electron is seldom, saturating where it is often (never clipped). Seen at a slant the
    // film is deeper along the line of sight (1 / z, held at the very limb), as any thin layer is: what the ball's curve
    // hides of a lobe near the limb, the lobe gives back in depth, so the light on screen stays the film's own as the
    // lobes turn toward the viewer and away.
    let depth = 1.0 / max(z, 0.22);
    let probability = 1.0 - exp(-pow(density * 0.42, P_probPow()) * P_probGain() * depth);

    // its slope across the screen, per unit of the ball's radius (the film stands proud of the steel)
    let per_px = 0.5 * min(u.res.x, u.res.y) * max(R, 0.001);
    // (eased toward the limb, where a pixel spans a long reach of the ball and the slope is all aliasing)
    let slope = vec2f(dpdx(probability), -dpdy(probability)) * per_px * sstep(0.0, 0.45, z);

    let fresnel = pow(1.0 - z, 1.5);

    // rainbow chroma: the hue runs with the wave's phase, the fringe order with the film's thickness
    let chroma_spread = P_chromaSpread() * (0.8 + 0.5 * think + 0.4 * lean);
    let chroma_offset = phase + probability * 3.0 + fresnel * 1.2;
    // (orbkit's rainbow ran from black to white along the offset; the film is a pearl whose tint runs with the offset,
    // so a lobe is whole and the dark is the nodes' alone)
    var rainbow = vec3f(
        sin(chroma_offset) * P_tint() + (1.0 - P_tint()),
        sin(chroma_offset + chroma_spread) * P_tint() + (1.0 - P_tint()),
        sin(chroma_offset + chroma_spread * 2.0) * P_tint() + (1.0 - P_tint())
    );
    // (its light is held level: the tint is a hue, and a hue that also swung the film's brightness would swing the
    // whole ball's light as the wave's phase turns)
    rainbow *= 0.86 / max(dot(rainbow, vec3f(0.2126, 0.7152, 0.0722)), 0.05);

    let band_freq = chroma_offset * 3.0 + fresnel * 2.4;
    let chromatic_bands = vec3f(
        sin(band_freq) * 0.5 + 0.5,
        sin(band_freq + 2.094) * 0.5 + 0.5,
        sin(band_freq + 4.189) * 0.5 + 0.5
    );

    // the fringes: full colour where the film thins toward a node, pale at a lobe's crown
    let edge = probability * (1.0 - probability) * 4.0;
    var glow_color = mix(rainbow, chromatic_bands, vec3f(0.06 + P_fringe() * edge));
    glow_color = pow(glow_color, vec3f(0.8));

    // the steel: a dark polished ball under one hard lamp, with a faint horizon and a thin rim
    let relief = normalize(vec3f(nrm.xy - 0.16 * slope, max(z, 0.05)));
    let refl = reflect(vec3f(0.0, 0.0, -1.0), relief);
    let horizon = sstep(-0.35, 0.75, refl.y);
    let steel = vec3f(0.72, 0.80, 1.0) * (P_metalDark() * (0.35 + 1.9 * horizon) + 0.05 * pow(1.0 - z, 3.0));
    let light_metal = mix(vec3f(0.9, 0.92, 0.95), glow_color, vec3f(0.7));

    let metal_gradient = sstep(0.0, 1.0, probability * 0.85 + fresnel * 0.15);
    let metal_color = mix(steel, light_metal, vec3f(metal_gradient));

    // the film's own light: its thickness, not the voice's level
    let total_glow = (0.12 + probability * 0.95) * P_glow();
    let glow_amount = clamp(pow(total_glow, 0.7), 0.0, 1.0) * sstep(0.02, 0.5, probability);

    var surface_color = mix(metal_color, glow_color, vec3f(glow_amount));
    // the lobes' own shading: lit on the shoulder that faces the lamp, a little darker on the other
    let lamp = normalize(vec3f(-0.45, 0.6, 0.66));
    let facing = dot(relief, lamp) - dot(normalize(vec3f(nrm.xy, max(z, 0.05))), lamp);
    surface_color *= 1.0 + 0.9 * clamp(facing, -0.5, 0.6) * probability;

    let specular = pow(max(dot(relief, normalize(vec3f(1.0, 1.0, 2.0))), 0.0), 32.0);
    surface_color += mix(vec3f(1.0), glow_color, vec3f(0.6)) * specular * 0.4;
    // the hard lamp: a pin of light on the steel, softened where the film covers it
    let pin = pow(max(dot(refl, lamp), 0.0), 220.0);
    surface_color += vec3f(0.9, 0.95, 1.0) * pin * (0.9 - 0.5 * probability);

    // The quantum jump (this style's own): each onset of the voice sends one shell through the film, a ring of shifted
    // colour. Speaking, it leaves the nucleus and travels out to the rim as the kick decays; listening, it starts at
    // the rim and falls inward, the voice arriving.
    let travel = 1.0 - P_kick();
    let shell_r = mix(travel, 1.0 - travel, listen);
    let shell = exp(-pow((nr - shell_r) / 0.06, 2.0)) * P_kick() * (talk + listen);
    surface_color = mix(surface_color, surface_color.gbr, vec3f(0.6 * shell)) + glow_color * shell * 0.45 * probability;
    // listening lights the limb, the orbital leaning toward the voice (a state's light, not the level's)
    let limb = listen * pow(1.0 - z, 3.0) * 0.45;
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

    // the steel is a body (Base visibility), the film and the lamp are solid on it
    let visibility = clamp(
        probability * 1.2 + fresnel * 0.3 + P_baseVis() + pin + shell * 0.4 + limb * 0.5,
        0.0,
        1.0
    );

    let a = mask * mix(visibility, 1.0, chrome_cover);
    return vec4f(surface_color * a, a);
}

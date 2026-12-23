// Vanta src/vanta.halo.js (MIT, LICENSE-vanta). Adapted for voice and
// transparency. Only the luminous thread feeds back, never the glass.
struct PetalFrame {
    @location(0) face: vec4f,
    @location(1) wake: vec4f,
}

fn petal_frame(fc: vec2f, history: vec3f) -> PetalFrame {
    let p = orb_uv(fc);
    let r = length(p);
    let aa = 2.0 / min(u.res.x, u.res.y);
    let a = atan2(p.y, select(p.x, 0.00001, r < 0.00001));
    let live = clamp(P_listen() + P_talk() + P_think(), 0., 1.);
    let level = clamp(P_listen()*u.input_level + P_talk()*u.output_level, 0., 1.);
    let power = select(0.46*level + 0.54*P_voice_env(), 0.32*(P_talk() + P_listen()), u.still > 0.5);
    let turn = select(P_turn(), 0., u.still > 0.5) * 6.2831853;
    let phase = 7.*a - turn + 2.1*r;
    let lobes = P_bloom() * (0.045 + 0.055*P_think() + 0.045*P_talk() + 0.11*power);
    let span = 0.646 + 0.048*P_listen() + 0.046*power + 0.02*P_kick();
    let edge = span + lobes*sin(phase);
    let inner = span - 0.068 + lobes*sin(phase + 1.38 + 0.7*cos(turn));
    let d = r - edge;
    let s = r - inner;
    let sheen = 0.5 + 0.5*cos(a*3. - 1.6*turn + 3.4*r);
    let rim = 1. - sstep(0., 0.012 + aa, abs(d));
    let seam = 1. - sstep(0., 0.006 + aa, abs(s));
    let silk = exp(-17.*abs(d))*sstep(aa, -0.06, d) + 0.56*exp(-21.*abs(s));
    let dye = mix(C_deep(), C_tint(), 0.22 + 0.78*sheen);
    let seed = dye*(0.55*rim + 0.16*silk) + C_tint()*0.28*seam;
    let veil = 1. - sstep(0.78, 0.96, r);
    let wake = max(seed, history*veil);
    let trail = max(wake - seed, vec3f(0.))*P_trail()*live;
    let lens = 1. - sstep(0.882 - aa, 0.892 + aa, r);
    let glint = exp(-abs(r - 0.877)*min(160., 1./aa)) * (0.09 + 0.47*pow(sheen, 4.));
    let body = C_deep()*(0.11 + 0.22*r*r + 0.15*power + 0.12*exp(-16.*r));
    let light = body + dye*silk*0.59 + C_tint()*glint + trail*0.76;
    let thread = mix(C_tint(), vec3f(1.), 0.62*sheen);
    let lit = mix(light, thread, 0.85*rim) + 0.56*seam*dye + 0.24*silk*dye;
    let alpha = lens * (0.89 + 0.11*sstep(0.34, 0.61, r));
    let color = min(lit, vec3f(1.))*alpha;
    return PetalFrame(vec4f(color, alpha), vec4f(wake, 1.));
}

fn orb(fc: vec2f) -> vec4f {
    return petal_frame(fc, vec3f(0.)).face;
}

// The live path substitutes last frame's half-float field for the noise table.
// Both outputs are from the same triangle. No swap on a stationary clock.
@fragment
fn petal_live(v: OrbVOut) -> PetalFrame {
    let uv = v.pos.xy/u.res;
    let old = textureSampleLevel(orb_field, orb_field_sampler, uv, 0.).rgb;
    // Cap the color-driven displacement at about one pixel on a 352px face.
    // Larger jumps steepen the wake into a hard edge behind the thread.
    let offset = uv + (old.gr - vec2f(0.2))*min(0.004, 1.4/min(u.res.x, u.res.y));
    let spin = 6.2831853*P_turn();
    let offset2 = (uv - 0.5)*0.996 + 0.5 + 0.001*vec2f(cos(spin), sin(spin));
    let ink = mix(textureSampleLevel(orb_field, orb_field_sampler, offset, 0.).rgb,
                  textureSampleLevel(orb_field, orb_field_sampler, offset2, 0.).rgb, 0.6);
    let history = max(ink - vec3f(0.0015), vec3f(0.))*0.995;
    let fc = vec2f(v.pos.x, u.res.y - v.pos.y);
    let frame = petal_frame(fc, history);
    return PetalFrame(orb_finish(fc, frame.face), frame.wake);
}

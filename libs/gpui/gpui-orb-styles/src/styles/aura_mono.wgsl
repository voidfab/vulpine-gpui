// Aura mono: voice-ring's aura mono, drawn per pixel. Ported from Libraries.dev's packages/voice-ring
// (src/engine/auraMono.ts and tube.ts's painter; MIT, Copyright (c) 2026 Jakub Antalik; the notice is
// libs/gpui/gpui-orb-styles/LICENSE-voice-ring). See src/styles/aura_mono.rs.
//
// - Two loops of lit grey tube. Waiting they lie almost face on, a few degrees apart, one round loop barely bent; a
//   voice opens them into a globe, each loop leaning away from the other, and warps them (a saddle out of the plane, an
//   oval and a three-lobed wobble in it) while the voice clock spins them faster. Every motion is a sum of slow sines.
// - Each pixel finds its nearest point on each loop by walking it (32 chords, the nearest one's foot, two Newton steps on
//   the squared distance): opened into a globe and warped, a loop need not be star-shaped about the centre.
// - The tube painter's near-over-far rule as depth at the pixel: the farther loop first, then the nearer one cuts a
//   clear gap round itself (1.35 of its width) and lays its body and its thin highlight toward the light (up and left).
//   Upstream's even grey (contrast 0): the highlight alone gives it its roundness.
// - A state colours the tube the way upstream's emotion does: the state's colour takes it over by `tint`, fullest at
//   the bottom and fading most of the way into the grey at the top, then pushed past itself by `saturation`. At rest
//   it is upstream's grey.
// - Clocks enter only inside sin and cos; Reduce Motion stops them (the driver), a still pair of loops.

const AM_TAU: f32 = 6.2831853;

struct AmLoop {
    n: vec3f,
    u: vec3f,
    v: vec3f,
    size: f32,
    // in the plane: the oval, the three-lobed wobble, the mids' four-fold swell and the waiting oval (amplitudes, then
    // phases), the waiting three-lobed swell; out of the plane: the saddle and the three-fold
    a: vec4f,
    q: vec4f,
    s3: vec2f,
    b: vec4f,
};

fn am_point(l: AmLoop, th: f32) -> vec3f {
    let r = l.size * (1.0 + l.a.x * cos(2.0 * th + l.q.x) + l.a.y * cos(3.0 * th + l.q.y)
        + l.a.z * cos(4.0 * th + l.q.z) + l.a.w * cos(2.0 * th + l.q.w) + l.s3.x * cos(3.0 * th + l.s3.y));
    let h = l.size * (l.b.x * sin(2.0 * th + l.b.y) + l.b.z * sin(3.0 * th + l.b.w));
    return (cos(th) * l.u + sin(th) * l.v) * r + l.n * h;
}

// The pixel's nearest point on the loop: x, y its place (in rest radii), z its depth, w its parameter. A warped loop
// opened into a globe need not be star-shaped about the centre, so the search walks the loop: 32 chords, the nearest
// one's foot, then two Newton steps on the squared distance.
fn am_find(l: AmLoop, p: vec2f) -> vec4f {
    let step = AM_TAU / 32.0;
    var best = 1e9;
    var th = 0.0;
    var a = am_point(l, 0.0).xy;
    for (var j = 0; j < 32; j++) {
        let t0 = f32(j) * step;
        let b = am_point(l, t0 + step).xy;
        let ab = b - a;
        let s = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-8), 0.0, 1.0);
        let off = p - (a + ab * s);
        let d2 = dot(off, off);
        if d2 < best {
            best = d2;
            th = t0 + s * step;
        }
        a = b;
    }
    let h = 0.004;
    for (var i = 0; i < 2; i++) {
        let f0 = am_point(l, th - h).xy - p;
        let f1 = am_point(l, th).xy - p;
        let f2 = am_point(l, th + h).xy - p;
        let g0 = dot(f0, f0);
        let g1 = dot(f1, f1);
        let g2 = dot(f2, f2);
        let slope = (g2 - g0) / (2.0 * h);
        let bend = (g2 - 2.0 * g1 + g0) / (h * h);
        if bend > 1e-6 {
            th -= clamp(slope / bend, -step, step);
        }
    }
    let q = am_point(l, th);
    return vec4f(q, th);
}

fn am_line(d: f32, w: f32, px: f32) -> f32 {
    return clamp(0.5 + (w - d) / px, 0.0, 1.0) * min(1.0, 2.0 * w / px);
}

fn orb(fc: vec2f) -> vec4f {
    let m = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let px = 2.0 / m;

    let rest_w = 1.0 - clamp(P_listen() + P_talk(), 0.0, 1.0);
    let level = clamp(u.input_level * P_listen() + u.output_level * (P_talk() + 0.5 * rest_w), 0.0, 1.0);
    let work = P_think();
    // upstream reads the voice on its slow envelope only, so it morphs and never jumps; the face's level glides already
    let voice = level;
    // the ambient clock at upstream's tuned 1.2 orb seconds a second; the voice clock, which a voice spins up a long way
    let t = 2.4 * u.time;
    let pace = 2.1 * (1.44 * u.time + P_drive());

    let radius = P_radius() * (1.0 + P_zoom() * voice) * (1.0 - 0.06 * work);
    let deform = P_deform();
    let lean = P_tilt() + P_open() * voice;
    let rest = clamp(P_rest_bend(), 0.0, 1.0);
    let bend = rest + (1.0 - rest) * clamp(voice * deform, 0.0, 1.0);
    let twist = P_twist() * bend;
    let wobble = P_wobble() * bend;
    // the waiting motion, handed over to the voice's as someone speaks
    let calm = 1.0 - sstep(0.1, 0.5, voice);
    let sway = P_sway() * calm;
    let swell = P_swell() * calm;
    let drift = P_idle_drift() * calm;
    let centre = vec2f(sin(0.9 * t + 0.6), -sin(0.7 * t + 2.1)) * drift * radius;
    let spin = AM_TAU * P_spin();

    var loops: array<AmLoop, 2>;
    for (var k = 0u; k < 2u; k++) {
        let kf = f32(k);
        let ph = kf * 2.399;
        let sgn = select(1.0, -1.0, k == 1u);
        let tip = lean * (1.0 + 0.25 * sin(0.17 * pace + ph)) + sway * sin(1.3 * t + 1.3 * ph);
        let dir = kf * 0.5 * AM_TAU + 0.23 * pace * sgn + 0.4 * sin(0.11 * pace + ph) + spin;
        let n = vec3f(sin(tip) * cos(dir), sin(tip) * sin(dir), cos(tip));
        let ul = max(length(n.xz), 1e-5);
        let u_axis = vec3f(n.z / ul, 0.0, -n.x / ul);
        loops[k] = AmLoop(
            n,
            u_axis,
            cross(n, u_axis),
            1.0 - P_gap() * kf,
            vec4f(
                0.07 * wobble * sin(0.33 * pace + 0.4 + ph),
                0.04 * wobble * sin(0.27 * pace + 1.0 + ph),
                0.04 * deform * voice,
                swell * sin(1.1 * t + 0.7 + ph)
            ),
            vec4f(0.41 * pace + ph, -0.35 * pace + 0.8 + ph, 0.5 * pace + ph, 0.7 * t + ph),
            vec2f(0.6 * swell * sin(1.5 * t + 1.9 + ph), -0.5 * t + ph),
            vec4f(
                0.2 * twist * sin(0.29 * pace + 1.3 + ph),
                0.37 * pace + ph,
                0.07 * twist * sin(0.23 * pace + 0.4 + ph),
                -0.31 * pace + 2.1 + ph
            )
        );
    }

    let p = (uv - centre) / radius;
    let w = max(P_line() * radius, 1.2 * px);
    let lift = vec2f(-0.17, 0.19) * w / radius;
    var hit: array<vec4f, 2>;
    var lift_d: array<f32, 2>;
    for (var k = 0u; k < 2u; k++) {
        let q = am_find(loops[k], p);
        let q1 = am_point(loops[k], q.w + 0.01);
        let tangent = normalize(q1.xy - q.xy + vec2f(1e-6, 0.0));
        let off = p - q.xy;
        let d = abs(off.x * tangent.y - off.y * tangent.x) * radius;
        let off_l = p - lift - q.xy;
        lift_d[k] = abs(off_l.x * tangent.y - off_l.y * tangent.x) * radius;
        hit[k] = vec4f(d, q.z, q.xy);
    }

    // The body: upstream's even grey, the state's colour taking it over by `tint`, fullest at the bottom.
    let side = 0.5 * (1.0 - sin(atan2(p.y, p.x)));
    let share = 1.0 - P_fade() * (1.0 - sstep(0.0, 1.0, side));
    let vivid = min(vec3f(1.0), C_hue() * 0.675 * P_brightness() + vec3f(0.022));
    var body = mix(C_tube(), vivid, clamp(P_tint() * share, 0.0, 1.0));
    let mid = (body.r + body.g + body.b) / 3.0;
    body = clamp(vec3f(mid) + (body - vec3f(mid)) * P_saturation(), vec3f(0.0), vec3f(1.0));
    let shine = clamp(P_shine() * 0.6 * 0.25 * (1.0 + 0.6 * P_kick()), 0.0, 1.0);

    // far first, then near: each cuts a gap round itself, lays its body, then its highlight (on their own layer, so a
    // gap shows the glass under them, as upstream's shows its page)
    let near_first = hit[0].y > hit[1].y;
    var col = vec4f(0.0);
    for (var j = 0u; j < 2u; j++) {
        let k = select(j, 1u - j, near_first);
        let d = hit[k].x;
        col *= 1.0 - am_line(d, 0.675 * w, px);
        let cover = am_line(d, 0.5 * w, px);
        col = vec4f(body * cover, cover) + col * (1.0 - cover);
        let hl = am_line(lift_d[k], 0.16 * w, px) * shine * cover;
        col = vec4f(vec3f(hl), hl) + col * (1.0 - hl);
    }

    // The dark glass under the loops (the registry's body, the dotted looks' glass), its rim a touch darker.
    let r = length(uv);
    let edge = 2.0 / m;
    let ground = (1.0 - sstep(P_glass_radius() - edge, P_glass_radius() + edge, r)) * P_ground();
    let rim = clamp(r / max(P_glass_radius(), 0.01), 0.0, 1.0);
    let under = vec4f(clamp(C_glass() * (1.15 - 0.3 * rim), vec3f(0.0), vec3f(1.0)) * ground, ground);
    return col + under * (1.0 - col.a);
}

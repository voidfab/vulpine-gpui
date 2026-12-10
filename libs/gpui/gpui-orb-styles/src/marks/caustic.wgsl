// Marks (MIT): small glass status marks with turn-state weights and a voice envelope. A WGSL port of caustic's fragment
// (shader/caustic.frag.glsl, MIT, Copyright (c) 2026 Zakra Gaviria; its rounded-box and extrusion distances follow
// Inigo Quilez's published formulas, MIT; Schlick's Fresnel; its tone curve is caustic's own fit after the ACES filmic
// shape; notices libs/gpui/gpui-orb-styles/LICENSE-caustic). Two of its nine forms are drawn here (the ring and the
// gem); the others are named by `marks::Mark` and join later. Changes: GLSL ES 3.0 to WGSL; the uniforms come from the
// style block by place (`P_<key>()`, see src/marks/mod.rs), the integer-hash dither is left out, and the output is
// premultiplied for the host's surface.
//
// - The pose every mark shares: a 3/4 yaw that sways (faster while thinking), a lift on the voice, a hop on done, plus
//   the host's pointer pose. Under 36 px thinking is a calm 2.4 s swing that loops exactly, and each form takes a rest
//   pose and framing tuned so it reads at that size.
// - The glass: refraction in, one path inside, dispersion out (three indices at 40 px and up), Beer-Lambert absorption
//   in the form's own colour, a dichroic edge, the studio's softboxes in its reflection.
// - The table: a soft contact shadow under small marks; the shadow, occlusion and the light pooled through the glass
//   under larger ones.

const MK_PI: f32 = 3.14159265;
const MK_TAU: f32 = 6.2831853;

fn mk_ic(i: f32) -> bool {
    return abs(P_icon() - i) < 0.5;
}

// pixel width in p-space, for analytic antialiasing
fn mk_px() -> f32 {
    return 2.0 / u.res.x;
}

fn mk_state() -> vec4f {
    return vec4f(P_idle(), P_think(), P_talk(), P_done());
}

fn mk_pose() -> vec4f {
    return vec4f(P_yaw(), P_pitch(), P_lift(), P_press());
}

fn mk_box(d: vec3f, c: vec3f, up: vec3f, size: vec2f, soft: f32) -> f32 {
    let k = dot(d, c);
    if k <= 0.0 {
        return 0.0;
    }
    let r = normalize(cross(up, c));
    let uu = cross(c, r);
    let q = vec2f(dot(d, r), dot(d, uu)) / k;
    let e = vec2f(sstep(size.x, size.x * (1.0 - soft), abs(q.x)), sstep(size.y, size.y * (1.0 - soft), abs(q.y)));
    return e.x * e.y;
}

// Dark studio: black room, one big overhead softbox, a key strip at left, a faint rim at right.
fn mk_studio(d: vec3f) -> vec3f {
    var c = vec3f(0.006) + vec3f(0.018) * sstep(-0.2, 1.0, d.y);
    c += vec3f(1.00, 1.00, 1.02) * 3.2 * mk_box(d, normalize(vec3f(-0.35, 0.85, 0.45)), vec3f(0.0, 0.0, -1.0), vec2f(0.55, 0.32), 0.5);
    c += vec3f(0.95, 0.97, 1.00) * 1.6 * mk_box(d, normalize(vec3f(-0.95, 0.15, 0.35)), vec3f(0.0, 1.0, 0.0), vec2f(0.07, 0.9), 0.6);
    c += vec3f(0.90, 0.94, 1.00) * 0.9 * mk_box(d, normalize(vec3f(0.9, 0.25, -0.2)), vec3f(0.0, 1.0, 0.0), vec2f(0.05, 0.7), 0.6);
    c += vec3f(0.02) * sstep(0.0, -0.4, d.y);
    return c;
}

fn mk_fresnel(cos_t: f32, f0: f32) -> f32 {
    return f0 + (1.0 - f0) * pow(1.0 - clamp(cos_t, 0.0, 1.0), 5.0);
}

// caustic's filmic tone curve (its own least-squares fit).
fn mk_tone(x: vec3f) -> vec3f {
    let t = pow(max(x, vec3f(0.0)), vec3f(1.42806));
    return clamp(pow(t / (t + 0.20497), vec3f(1.11185)) * 1.00499, vec3f(0.0), vec3f(1.0));
}

fn mk_rot(a: f32) -> mat2x2f {
    let c = cos(a);
    let s = sin(a);
    return mat2x2f(c, -s, s, c);
}

// Under 36 px: the calm swing and the rest poses.
fn mk_small() -> f32 {
    return 1.0 - step(36.0, P_size());
}

fn mk_lift() -> f32 {
    let st = mk_state();
    let hop = st.w * 0.07 * sin(clamp(P_done_t() / 0.55, 0.0, 1.0) * MK_PI) * step(P_done_t(), 0.55) * (1.0 - 0.6 * mk_small());
    return 0.012 * sin(u.time * 1.1) * st.x + 0.03 * P_voice() + hop + P_lift();
}

fn mk_yaw() -> f32 {
    let st = mk_state();
    let big = 0.55 + 0.42 * sin(u.anim * 0.42) + st.y * 0.25 * sin(u.anim * 1.3);
    let small = 0.55 + 0.42 * sin(u.anim * 0.42) * st.x + st.y * 0.36 * sin(MK_TAU * u.time / 2.4);
    var tiny_yaw = 0.0;
    if mk_ic(0.0) {
        tiny_yaw = -0.4;
    }
    return mix(big, small, mk_small()) + tiny_yaw * mk_small() + P_yaw();
}

fn mk_scale() -> f32 {
    return 1.0 - 0.03 * P_press();
}

// World to object: lift, press scale about the base, pitch about a pivot low in the body, then yaw.
fn mk_space(p_in: vec3f) -> vec3f {
    var p = p_in;
    p.y -= mk_lift();
    p /= mk_scale();
    p.y -= 0.25;
    let cp = cos(P_pitch());
    let sp = sin(P_pitch());
    let yz = mat2x2f(cp, sp, -sp, cp) * p.yz;
    p = vec3f(p.x, yz.x + 0.25, yz.y);
    let xz = mk_rot(mk_yaw()) * p.xz;
    p = vec3f(xz.x, p.y, xz.y);
    if mk_ic(0.0) {
        let r = p.xy - vec2f(0.0, 0.45);
        let xy = mk_rot(0.12 * P_sig()) * r + vec2f(0.0, 0.45);
        p = vec3f(xy, p.z);
    }
    return p;
}

// The same rotations for a direction (light vectors into object space).
fn mk_dir(d_in: vec3f) -> vec3f {
    let cp = cos(P_pitch());
    let sp = sin(P_pitch());
    let yz = mat2x2f(cp, sp, -sp, cp) * d_in.yz;
    let xz = mk_rot(mk_yaw()) * vec2f(d_in.x, yz.y);
    return vec3f(xz.x, yz.x, xz.y);
}

// The forms drawn so far: 0 the ring, 2 the gem.
fn mk_form(p: vec3f) -> f32 {
    if mk_ic(0.0) {
        // ring: an upright ring with a squared, softened section
        let q = p - vec3f(0.0, 0.45, 0.0);
        let s = vec2f(length(q.xy) - 0.31, q.z);
        return length(max(abs(s) - vec2f(0.085), vec2f(0.0))) + min(max(abs(s.x) - 0.085, abs(s.y) - 0.085), 0.0) - 0.04;
    }
    // gem: a cut gem on its point, a hexagonal bipyramid with a crisp girdle
    let q = p - vec3f(0.0, 0.44, 0.0);
    let r = length(q.xz);
    let a = atan2(q.z, q.x);
    let sec = MK_TAU / 6.0;
    let am = gmod(a + sec * 0.5, sec) - sec * 0.5;
    let rr = r * cos(am);
    let top = max(rr * 0.62 + q.y - 0.17, -q.y);
    let bot = max(rr * 1.05 - q.y - 0.44, q.y);
    let d = min(top, bot) * 0.8;
    return max(d, rr - 0.3);
}

struct MkPalette {
    a: vec3f,
    b: vec3f,
    c: vec3f,
};

// Each form's primary hue (a), secondary (b) and accent (c), linear RGB.
fn mk_palette() -> MkPalette {
    if mk_ic(0.0) {
        // indigo, blue-violet and champagne
        return MkPalette(vec3f(0.24, 0.22, 1.00), vec3f(0.55, 0.42, 1.00), vec3f(1.00, 0.78, 0.42));
    }
    // amethyst, magenta
    return MkPalette(vec3f(0.40, 0.08, 0.85), vec3f(0.95, 0.18, 0.75), vec3f(0.75, 0.55, 1.00));
}

// 32 px and below: each form framed so its visual centroid sits on the slot's centre at the same visual weight.
fn mk_tiny_frame() -> vec3f {
    var f = vec4f(0.0058, -0.1670, 0.4481, 0.3050);
    var e_s = 0.3330;
    if mk_ic(0.0) {
        f = vec4f(0.0049, 0.0233, 0.6658, 0.4258);
        e_s = 0.4563;
    }
    let status = P_size() < 24.0;
    let w = select(0.72, 0.563, status);
    let e = select(f.w, e_s, status);
    let s = min(w / f.z, (0.5 - 3.6 / u.res.x) / e);
    return vec3f(f.xy, s);
}

struct MkRay {
    ro: vec3f,
    rd: vec3f,
};

// Shared camera: slightly above, looking down about 16 degrees at the form.
fn mk_camera(p_in: vec2f) -> MkRay {
    var p = p_in;
    if mk_small() > 0.5 {
        let f = mk_tiny_frame();
        p = p / f.z + f.xy;
    }
    let ta = vec3f(0.0, 0.41, 0.0);
    let ro = ta + vec3f(0.0, 0.62, 2.6);
    let fw = normalize(ta - ro);
    let rt = normalize(cross(fw, vec3f(0.0, 1.0, 0.0)));
    let up = cross(rt, fw);
    return MkRay(ro, normalize(fw * 4.2 + rt * p.x + up * p.y));
}

fn mk_map(p: vec3f) -> f32 {
    return mk_form(mk_space(p)) * mk_scale();
}

fn mk_normal(p: vec3f) -> vec3f {
    let e = vec2f(0.0012, -0.0012);
    return normalize(
        e.xyy * mk_map(p + e.xyy) + e.yyx * mk_map(p + e.yyx) + e.yxy * mk_map(p + e.yxy) + e.xxx * mk_map(p + e.xxx)
    );
}

fn mk_env(d: vec3f) -> vec3f {
    var c = mk_studio(d);
    let bk = max(dot(d, normalize(vec3f(0.25, 0.35, -1.0))), 0.0);
    c += vec3f(0.95, 0.97, 1.0) * (0.9 * pow(bk, 8.0) + 0.10 * pow(bk, 2.0));
    c += vec3f(0.010) * sstep(0.0, -0.3, d.y);
    return c * (1.0 + 0.28 * P_lit());
}

fn mk_soft(g: vec3f, l: vec3f, w: f32, n: i32) -> f32 {
    var t = 0.0;
    var tt = 0.0;
    let dt = w * 0.3;
    for (var i = 0; i < 160; i += 1) {
        if i >= n {
            break;
        }
        let d = mk_map(g + l * t);
        if d > w * 1.5 {
            t += (d - w) * 0.85;
        } else if d < -w * 1.5 {
            let st = (-d - w) * 0.85;
            tt += st;
            t += st;
        } else {
            tt += sstep(w, -w, d) * dt;
            t += dt;
        }
        if t > 2.2 {
            break;
        }
    }
    return tt;
}

struct MkInner {
    t: f32,
    exit: vec3f,
};

fn mk_inner(x: vec3f, dir: vec3f, n: i32) -> MkInner {
    var t = 0.0;
    var tt = 0.0;
    for (var i = 0; i < 56; i += 1) {
        if i >= n {
            break;
        }
        let d = mk_map(x + dir * tt);
        if d > 0.0 {
            t = tt - d;
            break;
        }
        tt += max(-d, 0.003);
        t = tt;
    }
    return MkInner(t, x + dir * t);
}

fn mk_mark(p: vec2f) -> vec4f {
    let pal = mk_palette();
    let a_col = pal.a;
    let hi_q = step(40.0, P_size());
    var dens = 2.0;
    if mk_ic(0.0) {
        dens = 6.0;
    }
    let sig = -log(clamp(a_col, vec3f(0.02), vec3f(1.0))) * dens;
    let cam = mk_camera(p);
    let ro = cam.ro;
    let rd = cam.rd;
    let pw = mk_px() * 0.64;
    let nm = select(96, 56, P_size() < 40.0);

    var t = 1.6;
    var min_d = 1e3;
    var t_min = 1.6;
    var hit = false;
    for (var i = 0; i < 96; i += 1) {
        if i >= nm {
            break;
        }
        let d = mk_map(ro + rd * t);
        if d < min_d {
            min_d = d;
            t_min = t;
        }
        if d < 0.0006 {
            hit = true;
            break;
        }
        t += d;
        if t > 4.5 {
            break;
        }
    }
    let cov = select(clamp(1.0 - min_d / pw, 0.0, 1.0), 1.0, hit);

    var tab = vec4f(0.0);
    let tf = -ro.y / rd.y;
    let tiny = 1.0 - step(30.0, P_size());
    // Every table effect fades to zero inside the slot, so nothing is ever clipped by the slot's edge.
    let ep = abs(p);
    let e0 = 1.0 - 5.0 / u.res.x;
    let win = sstep(e0, e0 - 0.27, ep.x) * sstep(e0, e0 - 0.27, ep.y);
    if cov < 1.0 && tf > 0.0 && win > 0.0 {
        let g = ro + rd * tf;
        if tiny > 0.5 {
            // 28 px and below: a tight, soft contact shadow under the object, and no coloured glow.
            let dg = mk_map(g + vec3f(0.0, 0.03, 0.0));
            let cs = exp(-max(dg, 0.0) / 0.045) * 0.42;
            tab = vec4f(vec3f(0.0), cs * win);
        } else {
            let lc = normalize(vec3f(0.14, 0.86, -0.46));
            let lk = normalize(vec3f(-0.5, 0.9, 0.4));
            let nt = select(128, 48, P_size() < 40.0);
            let wc = select(0.07, 0.09, P_size() < 40.0);
            let tc = mk_soft(g, lc, wc, nt);
            let tk = mk_soft(g, lk, wc * 1.15, nt);
            let ks = exp(-tk * 9.0);
            var occ = 0.0;
            for (var i = 1; i < 5; i += 1) {
                let hh = 0.035 * f32(i);
                occ += clamp((hh - mk_map(g + vec3f(0.0, hh, 0.0))) / hh, 0.0, 1.0);
            }
            occ *= 0.25;
            let fall = sstep(1.05, 0.35, length(g.xz - vec2f(0.05, 0.0)));
            let pc = a_col * a_col / max(a_col.r, max(a_col.g, a_col.b));
            let light = vec3f(1.0 + 0.35 * P_voice());
            let foot = 1.0 - exp(-tc * 6.0);
            let pool = pc * foot * 0.09;
            var hot = vec3f(0.0);
            if hi_q > 0.5 {
                let sm = sstep(72.0, 200.0, P_size());
                var hc: vec3f;
                if mk_ic(0.0) {
                    let gq = mk_space(g);
                    let lq = mk_dir(lc);
                    let h = gq - lq * (gq.z / lq.z);
                    let dc = length(h.xy - vec2f(0.0, 0.45)) - 0.31;
                    let wl = mix(0.022, 0.012, sm) + 0.9 * tf / u.res.x;
                    hc = vec3f(exp(-pow((dc + 0.006) / wl, 2.0)), exp(-pow(dc / wl, 2.0)), exp(-pow((dc - 0.006) / wl, 2.0)))
                        * sstep(0.05, 0.25, tc) * sstep(0.12, 0.30, abs(lq.z));
                } else {
                    // the light focused through the glass, brightest where its path crosses the most glass
                    hc = vec3f(sstep(0.05, 0.42, tc), sstep(0.07, 0.46, tc), sstep(0.09, 0.50, tc));
                    hc *= hc * 0.62;
                }
                let hcol = select(mix(pc, vec3f(1.0), 0.15), mix(pal.c, vec3f(1.0), 0.2 * sm), mk_ic(0.0));
                hot = hc * hcol * 0.30 * mix(1.55, 1.0, sm);
            }
            let glow = (pool + hot) * light * fall * (1.0 + 0.45 * P_lit());
            let sh_a = clamp(0.34 * (1.0 - ks) + 0.55 * occ, 0.0, 0.75) * fall;
            let ga = clamp(max(glow.r, max(glow.g, glow.b)) * 2.2, 0.0, 0.95);
            let alpha = max(sh_a, ga) * win;
            tab = vec4f(select(vec3f(0.0), glow / max(max(sh_a, ga), 1e-3) * 1.4, alpha > 0.0), alpha);
        }
    }

    var obj = vec4f(0.0);
    if cov > 0.0 {
        if !hit {
            t = t_min;
        }
        let pp = ro + rd * t;
        let n = mk_normal(pp);
        let v = -rd;
        let cos_t = clamp(dot(n, v), 0.0, 1.0);
        let fr = mk_fresnel(cos_t, 0.045);
        let r = reflect(rd, n);
        var refl = mk_env(r);
        let rin = refract(rd, n, 1.0 / 1.5);
        let x = pp - n * 0.003;
        let ni = select(56, 28, P_size() < 40.0);
        let inner = mk_inner(x, rin, ni);
        let n_e = mk_normal(inner.exit);
        var trans = vec3f(0.0);
        for (var c = 0; c < 3; c += 1) {
            let eta = 1.5 + (f32(c) - 1.0) * 0.035 * hi_q;
            var o = refract(rin, -n_e, eta);
            let tir = dot(o, o) < 0.5;
            if tir {
                o = reflect(rin, -n_e);
            }
            let e = mk_env(o) * select(1.0, 0.45, tir);
            trans[c] = e[c];
        }
        let abs_t = sig * inner.t;
        if mk_ic(0.0) {
            trans = trans * trans * 1.7;
        }
        trans *= exp(-abs_t);
        if mk_ic(0.0) && hi_q > 0.5 {
            let ir = reflect(rin, -n_e);
            let cos_e = clamp(dot(rin, n_e), 0.0, 1.0);
            let tir_e = select(0.0, 1.0, dot(refract(rin, -n_e, 1.5), vec3f(1.0)) == 0.0);
            let inner2 = mk_inner(inner.exit - n_e * 0.003, ir, ni);
            let n_e2 = mk_normal(inner2.exit);
            var o2 = refract(ir, -n_e2, 1.5);
            if dot(o2, o2) < 0.5 {
                o2 = reflect(ir, -n_e2);
            }
            let e2 = mk_env(o2) * exp(-sig * (inner.t + inner2.t));
            let w_i = max(tir_e, 0.30 + 0.5 * mk_fresnel(cos_e, 0.04));
            trans = mix(trans, e2 * 1.25, w_i * 0.55);
        }
        let lk = normalize(vec3f(-0.5, 0.9, 0.4));
        let key = clamp(dot(n, lk) * 0.5 + 0.5, 0.0, 1.0);
        let glow = select(a_col, a_col * 0.6, mk_ic(0.0)) * (0.05 + 0.20 * key) * (1.0 - exp(-inner.t * 2.0))
            * exp(-sig * inner.t * 0.35);
        var col = (trans + glow) * (1.0 - fr) + refl * fr * select(1.0, 0.35, mk_ic(0.0));

        var edge = 0.0;
        if hi_q > 0.5 {
            let ce = select(0.02, 0.03, mk_ic(0.0));
            let lap = (mk_map(pp + vec3f(ce, 0.0, 0.0)) + mk_map(pp - vec3f(ce, 0.0, 0.0)) + mk_map(pp + vec3f(0.0, ce, 0.0))
                + mk_map(pp - vec3f(0.0, ce, 0.0)) + mk_map(pp + vec3f(0.0, 0.0, ce)) + mk_map(pp - vec3f(0.0, 0.0, ce))
                - 6.0 * mk_map(pp)) / (ce * ce);
            edge = select(sstep(3.0, 24.0, lap), sstep(1.2, 10.0, lap), mk_ic(0.0));
        } else {
            edge = sstep(0.55, 0.95, 1.0 - cos_t) * 0.7;
        }
        let q = mk_space(pp);
        let ph = (1.0 - cos_t) * 2.4 + 0.5 * sin(mk_yaw() * 2.2 + dot(q, vec3f(2.1, 3.3, 1.7))) + 0.35 * P_voice();
        var dm = sstep(0.1, 0.9, 0.5 + 0.5 * sin(ph * 2.2 - 0.8));
        if mk_ic(0.0) {
            dm = 0.35 + 0.65 * dm;
        }
        let dich = mix(pal.b, pal.c, dm);
        let rim_t = pow(1.0 - cos_t, 2.5) * clamp(dot(n, normalize(vec3f(0.9, 0.3, -0.35))) * 0.6 + 0.4, 0.0, 1.0);
        let d_r = dich * (mk_env(r) * 1.1 + 0.07 + 0.55 * rim_t);
        col = mix(col, d_r + col * 0.25, edge * select(0.85, 0.92, mk_ic(0.0)));
        var sw = 0.0;
        if P_sweep() > -0.9 {
            sw += exp(-pow((p.x * 0.5 + 0.5 + 0.35 * (p.y * 0.5 + 0.5) - P_sweep()) * 6.0, 2.0));
        }
        if mk_small() > 0.5 {
            sw += mk_state().y * 0.5
                * exp(-pow((p.x * 0.5 + 0.5 + 0.35 * (p.y * 0.5 + 0.5) - (fract(u.time / 2.4) * 2.25 - 0.45)) * 5.0, 2.0));
        }
        col += dich * sw * (edge * 1.2 + 0.05 + 0.12 * (1.0 - hi_q));
        if mk_ic(2.0) {
            let dq = q - vec3f(0.0, 0.44, 0.30);
            let sp = (exp(-dot(dq, dq) / 0.0009) + 0.35 * exp(-dot(dq, dq) / 0.006)) * 4.0 * P_sig() * (1.0 - P_sig());
            col += (pal.c * 0.5 + 0.9) * sp * 2.6;
        }
        if P_done_t() < 1.3 {
            let s = mix(-0.05, 1.0, clamp(P_done_t() / 0.95, 0.0, 1.0));
            let gl = exp(-pow((q.y - s) * 13.0, 2.0)) * max(edge, 0.25) * P_done() * (1.0 - sstep(0.95, 1.3, P_done_t()));
            col += (pal.c * 0.6 + 0.6) * gl * 2.2;
        }
        obj = vec4f(col, cov);
    }
    let ao = obj.a + tab.a * (1.0 - obj.a);
    let co = select(vec3f(0.0), (obj.rgb * obj.a + tab.rgb * tab.a * (1.0 - obj.a)) / max(ao, 1e-6), ao > 0.0);
    return vec4f(co, ao);
}

// The registry's `orb` signature, so the style text assembles like any other; the mark's own entry calls it.
fn orb(fc: vec2f) -> vec4f {
    let cell = floor(fc);
    let ss = i32(clamp(P_ss(), 1.0, 4.0));
    var acc = vec4f(0.0);
    for (var j = 0; j < 4; j += 1) {
        if j >= ss {
            break;
        }
        for (var i = 0; i < 4; i += 1) {
            if i >= ss {
                break;
            }
            let o = (vec2f(f32(i), f32(j)) + 0.5) / f32(ss);
            let p = (cell + o) / u.res * 2.0 - 1.0;
            let c = mk_mark(p);
            let toned = pow(mk_tone(c.rgb), vec3f(1.0 / 2.2));
            acc += vec4f(toned * c.a, c.a);
        }
    }
    return acc / f32(ss * ss);
}

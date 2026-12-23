// The hex iris shutter (MIT): hexagonal blades over an orb, drawn after its style into the same target and blended over
// it (premultiplied). See src/shutter.rs: the timeline is there, mirrored here cell by cell (`ring_gone`). The grid is
// pointy-top axial hexagons with cube rounding (vulpine_gpui_surface::hex's math, after Red Blob Games' hexagon guide).
//
// - Blades: the cells whose centres lie within a cell of the lens circle, clipped to it. Each ring shrinks and twists
//   away in turn (the centre first on a wake, the outside first on a sleep); a blade in motion glows at its rim with
//   the orb's light. Shut, the seams between blades are lit lines on the dark plate, two pixels or more.
// - Bezel: for a style with no ring of its own, one ring of smaller cells between the lens circle and the bezel's
//   outer edge, lit from the lens side by the orb's light, which fades once the last ring is open. A style with a ring
//   (the Iris) gets none: its layout's outer edge is the lens circle, so the shutter never prints over the ring.
//
// Follow-up ("the layer"): the order is ring on top, the shutter under it, the eye under that. The shutter is clipped
// to the ring's inner opening and the ring casts a soft shadow onto it from the key light's side, so the bezel frames
// the blades like a camera body.
//
// The shut blades are plain lit metal again, as in the demos. The 13:18 follow-up had them wear SHDR-14's grey ordered
// dither when shut; that texture was not asked for, so it is gone (the orb under the blades still fades to the shared
// mic-off grey). The block keeps its 96 bytes: slot 15, the dither's, was a pad.
//
// Slot 15 is the clip's squareness. 0 is the round stage every orb style wears (the circle of `radius`, its pixels as
// before); more is a rounded square of half side `radius` whose corners have the radius `radius - square` (the Glyph's
// LED faces, `.scanner-face` and `.scanner-led`). Every edge the circle traced, the blades' clip, the backing plate and
// the ring's shadow, follows the clip's distance (`sh_clip`).

struct ShutterUniforms {
    res: vec2f,
    center: vec2f,
    radius: f32,
    outer: f32,
    cell: f32,
    rings_max: f32,
    rings: f32,
    progress: f32,
    closing: f32,
    spread: f32,
    twist: f32,
    bezel_a: f32,
    bezel_light: f32,
    square: f32,
    plate: vec4f, // rgb metal; w = Hex (1), Hush (2), Eclipse (3)
    light: vec4f,
};

@group(0) @binding(0) var<uniform> s: ShutterUniforms;

struct ShutterVOut {
    @builtin(position) pos: vec4f,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> ShutterVOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    var out: ShutterVOut;
    out.pos = vec4f(p, 0.0, 1.0);
    return out;
}

const SQ3: f32 = 1.7320508075688772;

fn sh_ease(t_in: f32) -> f32 {
    let t = clamp(t_in, 0.0, 1.0);
    if t < 0.5 {
        return 4.0 * t * t * t;
    }
    let k = -2.0 * t + 2.0;
    return 1.0 - k * k * k / 2.0;
}

fn sh_stagger(delay: f32, t: f32, spread_in: f32) -> f32 {
    let spread = clamp(spread_in, 0.0, 0.99);
    return clamp((t - clamp(delay, 0.0, 1.0) * spread) / (1.0 - spread), 0.0, 1.0);
}

// The nearest hex (axial q, r) to a point, cube rounding.
fn sh_round(qf: f32, rf: f32) -> vec2f {
    let sf = -qf - rf;
    var q = round(qf);
    var r = round(rf);
    let sr = round(sf);
    let dq = abs(q - qf);
    let dr = abs(r - rf);
    let ds = abs(sr - sf);
    if dq > dr && dq > ds {
        q = -r - sr;
    } else if dr > ds {
        r = -q - sr;
    }
    return vec2f(q, r);
}

// Distance to a pointy-top hexagon of corner radius `size` (negative inside); iq's hexagon with its axes swapped.
fn sh_hex(p_in: vec2f, size: f32) -> f32 {
    let k = vec3f(-0.866025404, 0.5, 0.577350269);
    let inr = size * 0.866025404;
    var p = abs(vec2f(p_in.y, p_in.x));
    p -= 2.0 * min(dot(k.xy, p), 0.0) * k.xy;
    p -= vec2f(clamp(p.x, -k.z * inr, k.z * inr), inr);
    return length(p) * sign(p.y);
}

fn sh_rot(p: vec2f, a: f32) -> vec2f {
    let c = cos(a);
    let n = sin(a);
    return vec2f(p.x * c - p.y * n, p.x * n + p.y * c);
}

fn sh_cover(d: f32, aa: f32) -> f32 {
    return clamp(0.5 - d / aa, 0.0, 1.0);
}

// The share of a cell a shut blade gives up to its seams: the 6 %, more where that leaves a seam under two pixels (`px`
// is one pixel in these units), so the lines still read at a small size. shutter.rs `seam_share`.
fn sh_seam(size: f32, px: f32) -> f32 {
    return max(0.06, 2.0 * px / (SQ3 * size));
}

// The lit seam between shut blades, a warm grey that carries a little of the orb's hue at the grey's own lightness (a
// dark first colour, Storm's deep indigo, tints it without dimming it), a touch brighter toward the centre so the
// closed shutter reads as an iris. shutter.rs `SEAM_LIGHT`.
fn sh_seam_color(r: f32) -> vec3f {
    let grey = vec3f(0.64, 0.62, 0.58);
    let luma = vec3f(0.2126, 0.7152, 0.0722);
    let hue = s.light.rgb / max(max(s.light.r, s.light.g), max(s.light.b, 1e-3));
    let tinted = mix(grey, grey * hue, 0.3);
    let lit = min(tinted * (dot(grey, luma) / max(dot(tinted, luma), 1e-3)), vec3f(1.0));
    return lit * (1.0 - 0.22 * clamp(r / max(s.radius, 1e-4), 0.0, 1.0));
}

// A plate's colour: the metal lit from the upper left near its edges, darker inside, the orb's light on its rim.
fn sh_plate(l: vec2f, d: f32, size: f32, rim: f32) -> vec3f {
    let lit_dir = normalize(vec2f(-0.67, 0.74));
    let n = l / max(length(l), 1e-5);
    let facing = dot(n, lit_dir);
    let bevel = 1.0 - clamp(-d / (size * 0.22), 0.0, 1.0);
    var c = s.plate.rgb * (0.85 + 0.6 * facing * bevel);
    c += s.light.rgb * (0.22 * max(facing, 0.0) * bevel * bevel);
    c = mix(c, s.light.rgb, 0.85 * rim);
    return c;
}

// The clip's signed distance (negative inside): the circle of `radius` while `square` is 0, else the rounded square of
// half side `radius` with corners of `radius - square` (iq's rounded box).
fn sh_clip(p: vec2f) -> f32 {
    if s.square <= 0.0 {
        return length(p) - s.radius;
    }
    let q = abs(p) - vec2f(s.square);
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - (s.radius - s.square);
}

// The ring's shadow on whatever lies under it: strongest at the key light's side of the opening.
fn sh_ring_shadow(p: vec2f) -> f32 {
    let shift = vec2f(0.67, -0.74) * 0.014;
    let depth = -sh_clip(p - shift);
    return 0.55 * (1.0 - sstep_sh(0.0, 0.07, depth));
}

fn sstep_sh(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp((x - e0) / (e1 - e0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// A moon printed on whole device pixels, lit from ten o'clock. The ink
// disappears across a lathe-cut arc. Unlike the live signal, no noise,
// elapsed time, voice level or style tint survives the final impression.
fn moon_screen(cell: vec2u) -> f32 {
    let bit = cell & vec2u(1u);
    let pair = (cell >> vec2u(1u)) & vec2u(1u);
    return (f32(((bit.x ^ bit.y)*2u + bit.y)*4u
        + (pair.x ^ pair.y)*2u + pair.y)+0.5)/16.;
}

fn sh_segment(p: vec2f, a: vec2f, b: vec2f) -> f32 {
    let d = b-a;
    return length(p-a-d*clamp(dot(p-a,d)/dot(d,d),0.,1.));
}

fn moon_shutter(p: vec2f, fc: vec2f, m: f32, aa: f32, clip: f32) -> vec4f {
    let eclipse = s.plate.w>2.5;
    let pitch = max(1.,round(m/128.));
    let cell = vec2u(floor(fc/pitch));
    let screen = moon_screen(cell);
    let ring = select(1.-s.progress,s.progress,s.closing>0.5);
    let shut = 0.84*ring + 0.16*s.bezel_a;
    let ink = sstep_sh(0.,1.,shut);
    let q = p/s.radius;
    let r = length(q);
    let z = sqrt(max(0.,1.-r*r));
    let key = dot(vec3f(q,z),vec3f(-0.55,0.48,0.68));
    let sweep = select(q.y+q.x*0.27+0.32*r*r, q.x+0.54*z, eclipse);
    let gate = clamp(0.51 - 0.287*sweep + 0.087*(screen-0.5),0.11,0.89);
    let cut = ink-gate;
    // Keep the mark whole until the pupil can take over. The central
    // impression lifts as one piece; the rim still dissolves dot by dot.
    let bed = 1.-sstep_sh(0.44,0.67,r);
    let level = sstep_sh(0.11,0.31,shut);
    let a = max(sstep_sh(-0.095,0.095,cut),level*bed) * sh_cover(clip,aa);
    if a == 0. { return vec4f(0.); }
    let rim = 1.-sstep_sh(-0.085,0.,clip);
    let crescent = sstep_sh(0.88,1.04,length(q-vec2f(0.28,-0.19)));
    let shade = clamp(0.34+0.37*key+0.055*z,0.095,0.88);
    let amount = select(0.8*shade,0.068+0.52*crescent*shade+0.14*(1.-z),eclipse);
    let dots = step(screen,amount);
    let ground = vec3f(0.049,0.063,0.088);
    let silver = mix(vec3f(0.455,0.495,0.54),vec3f(0.78,0.81,0.83),max(key,0.));
    var c = ground + (silver-ground)*dots*(0.66+0.34*rim);
    c += vec3f(0.22,0.245,0.28)*sh_cover(abs(clip+aa*1.13)-aa*0.37,aa);
    let hair = aa/s.radius;
    // Deboss the crossed microphone into a bed of finer ink. Keep the
    // channel along the slash clear even at a 64-pixel stage.
    c = mix(c,ground*(0.69+dots*0.39),bed);
    let cap = sh_segment(q,vec2f(0.,0.013),vec2f(0.,0.224))-0.117;
    let arm = abs(length(vec2f(q.x,min(0.,q.y-0.018)))-0.222);
    let hoop = max(arm-0.025,q.y-0.108);
    let stem = sh_segment(q,vec2f(0.,-0.207),vec2f(0.,-0.326))-0.029;
    let foot = sh_segment(q,vec2f(-0.092,-0.33),vec2f(0.092,-0.33))-0.026;
    let mic = min(min(cap,hoop),min(stem,foot));
    let slash = sh_segment(q,vec2f(-0.304,0.307),vec2f(0.304,-0.301));
    let line = max(0.033,0.98*hair);
    let gap = max(mic,line*2.36-slash);
    let ivory = vec3f(0.92,0.94,0.96);
    c = mix(c,ivory,level*sh_cover(gap,hair));
    c = mix(c,select(ivory,vec3f(0.97,0.73,0.49),eclipse),
        level*sh_cover(slash-line,hair));
    // One narrow line of light catches the wet boundary, then parks.
    let edge = exp(-abs(cut)*35.)*(1.-sstep_sh(0.82,1.,shut))*(1.-bed);
    c += mix(vec3f(0.42,0.56,0.72),s.light.rgb,0.42)*edge;
    return vec4f(min(c,vec3f(1.))*a,a);
}

@fragment
fn fs(v: ShutterVOut) -> @location(0) vec4f {
    let fc = vec2f(v.pos.x, s.res.y - v.pos.y);
    let m = min(s.res.x, s.res.y);
    let p = (2.0 * fc - s.res) / m - s.center;
    let aa = 2.0 / m * 1.2;
    let r = length(p);
    let clip = sh_clip(p);
    if s.plate.w>1.5 {
        return moon_shutter(p,fc,m,aa,clip);
    }
    if min(clip, r - s.outer) > aa {
        return vec4f(0.0);
    }
    let lens = sh_cover(clip, aa);
    let size = s.cell;
    let qf = (SQ3 / 3.0 * p.x - p.y / 3.0) / size;
    let rf = (2.0 / 3.0 * p.y) / size;
    let h = sh_round(qf, rf);
    let center = size * vec2f(SQ3 * (h.x + h.y / 2.0), 1.5 * h.y);
    let l = p - center;
    let ring = (abs(h.x) + abs(h.y) + abs(-h.x - h.y)) / 2.0;

    var out = vec4f(0.0);
    // The backing plate. As the shutter shuts, a dark plate fades in under the blades over the whole clip, so the seams
    // show a dim glow of the orb's light on metal instead of the face, and no style's own drawing shows round the shut
    // blades.
    let shut = select(1.0 - s.progress, s.progress, s.closing > 0.5);
    let back_a = sh_ease(clamp(shut, 0.0, 1.0)) * lens;
    let px = 2.0 / m;
    let seam = sh_seam(size, px);
    if back_a > 0.0 {
        let back = mix(s.plate.rgb * 0.45, s.light.rgb, 0.12);
        // The seam lines on the plate, along every cell's edge, as wide as the gap the shut blades leave; they come and
        // go with the plate.
        let half_gap = 0.5 * SQ3 * size * seam;
        let line = sh_cover(abs(sh_hex(l, size)) - half_gap, aa);
        var c = mix(back, sh_seam_color(r), line);
        c *= 1.0 - sh_ring_shadow(p);
        out = vec4f(c * back_a, back_a);
    }
    if lens > 0.0 {
        // A blade: how far its ring has gone, shrunk and twisted by it.
        let at = ring / max(s.rings_max, 1.0);
        var gone: f32;
        if s.closing > 0.5 {
            gone = 1.0 - sh_ease(sh_stagger(1.0 - at, s.progress, s.spread));
        } else {
            gone = sh_ease(sh_stagger(at, s.progress, s.spread));
        }
        let scale = (1.0 - gone) * (1.0 - seam);
        if scale > 0.001 {
            let lr = sh_rot(l, -s.twist * gone);
            let d = sh_hex(lr, size * scale);
            let rim = max(0.0, 1.0 - abs(gone - 0.5) * 2.0);
            var c = sh_plate(lr, d, size * scale, rim);
            c *= 1.0 - sh_ring_shadow(p);
            let a = sh_cover(d, aa) * lens;
            out = vec4f(c * a + out.rgb * (1.0 - a), a + out.a * (1.0 - a));
        }
    }
    if s.outer > s.radius + 1e-4 {
        let band = sh_cover(r - s.outer, aa) * (1.0 - lens);
        if band > 0.0 && s.bezel_a > 0.001 {
            // The bezel: smaller cells, lit by the orb from the lens side.
            let d = sh_hex(l, size * 0.86);
            let toward = 1.0 - clamp((r - s.radius) / max(s.outer - s.radius, 1e-4), 0.0, 1.0);
            let base = sh_plate(l, d, size * 0.86, 0.0);
            let c = mix(base, s.light.rgb, (0.12 + 0.6 * s.bezel_light) * (0.35 + 0.65 * toward));
            let a = sh_cover(d, aa) * band * s.bezel_a;
            out = vec4f(c * a + out.rgb * (1.0 - a), a + out.a * (1.0 - a));
        }
    }
    return out;
}

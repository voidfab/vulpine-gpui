// Line (this repository's): the Glyph's SVG face, Line variant drawn natively. A turntable in line art: a record
// low on the left, a tonearm pivoting at the top right. At rest the arm is lifted off the record; listening, it swings
// in and a ring round the record follows the user's voice; armed, it drops to the lead-in with its stylus lit;
// thinking, the record turns slowly under it; and speaking, the record plays, bands of light travelling out across its
// grooves with the voice. The page's SVG is the reference for the look.
//
// Laid out in the page's own 100-unit view box (y down), so a number here is the number in the page's code.

const LN_TAU: f32 = 6.2831853;
const LN_RAD: f32 = 0.0174532925;
const LN_C: vec2f = vec2f(44.0, 56.0);
const LN_PIVOT: vec2f = vec2f(86.0, 15.0);
const LN_MARK: vec3f = vec3f(0.0471, 0.0392, 0.0314);

// `src` at `alpha` over the premultiplied `dst`.
fn ln_over(dst: vec4f, src: vec3f, alpha: f32) -> vec4f {
    let a = clamp(alpha, 0.0, 1.0);
    return vec4f(src * a + dst.rgb * (1.0 - a), a + dst.a * (1.0 - a));
}

fn ln_cover(d: f32, px: f32) -> f32 {
    return clamp(0.5 - d / px, 0.0, 1.0);
}

// `p` turned by `a` radians about `c`, clockwise on screen.
fn ln_turn(p: vec2f, c: vec2f, a: f32) -> vec2f {
    let d = p - c;
    let s = sin(a);
    let k = cos(a);
    return c + vec2f(d.x * k - d.y * s, d.x * s + d.y * k);
}

fn ln_seg(p: vec2f, a: vec2f, b: vec2f) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h);
}

// The distance to the arc of radius `r` about `c` from angle `a0` clockwise to `a1` (radians from 3 o'clock).
fn ln_arc(p: vec2f, c: vec2f, r: f32, a0: f32, a1: f32) -> f32 {
    let d = p - c;
    let t = gmod(atan2(d.y, d.x) - a0, LN_TAU);
    if t <= a1 - a0 {
        return abs(length(d) - r);
    }
    let e0 = c + r * vec2f(cos(a0), sin(a0));
    let e1 = c + r * vec2f(cos(a1), sin(a1));
    return min(length(p - e0), length(p - e1));
}

fn ln_box(p: vec2f, c: vec2f, half: vec2f, r: f32) -> f32 {
    let q = abs(p - c) - half + vec2f(r);
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// The cartridge: the quad (82.2,62.4) (87.8,62.4) (87.3,70) (82.7,70), as the overlap of its four edges' sides.
fn ln_head(p: vec2f) -> f32 {
    let top = 62.4 - p.y;
    let foot = p.y - 70.0;
    // The slanted sides lean in by 0.5 over 7.6: their unit normals.
    let n = vec2f(0.99784, 0.06565);
    let left = dot(vec2f(82.2, 62.4) - p, vec2f(n.x, -n.y));
    let right = dot(p - vec2f(87.8, 62.4), n);
    return max(max(top, foot), max(left, right));
}

fn orb(fc: vec2f) -> vec4f {
    let uv = orb_uv(fc);
    let p = vec2f((uv.x + 1.0) * 50.0, (1.0 - uv.y) * 50.0);
    let px = 100.0 / min(u.res.x, u.res.y);
    let ink = C_ink();
    let light = C_light();
    let field = C_field();
    let mute = clamp(P_mute(), 0.0, 1.0);
    let armed = clamp(P_armed(), 0.0, 1.0);
    let moving = 1.0 - u.still;

    // What the voices do: the agent's voice plays the record, the user's lights the ring round it.
    let voice = mix(clamp(u.output_level, 0.0, 1.0), 0.6, u.still) * P_talk();
    let mic = clamp(u.input_level * 2.2, 0.0, 1.0) * moving;
    let breathe = (0.5 + 0.5 * sin(LN_TAU * P_breath())) * moving;
    let ear_at = mix(0.22 + 0.55 * mic, 0.35 + 0.65 * clamp(u.input_level, 0.0, 1.0) * moving, armed);
    let ear = clamp(P_listen() * (ear_at + 0.25 * P_kick()) * (1.0 - mute), 0.0, 1.0) * (0.82 + 0.18 * breathe);

    var out = vec4f(0.0);

    // The ear ring.
    let from_c = length(p - LN_C);
    let ear_r = 39.0 + 1.6 * ear + 0.4 * breathe;
    out = ln_over(out, mix(ink, light, armed), ear * ln_cover(abs(from_c - ear_r) - 0.51, px));

    // The record, its grooves, and the voice's light on them: two bands half a record apart travelling outward.
    out = ln_over(out, field, 0.8 * ln_cover(from_c - 36.0, px));
    out = ln_over(out, ink, 0.72 * ln_cover(abs(from_c - 36.0) - 0.5, px));
    let groove = clamp(floor((from_c - 15.0) / 2.25 + 0.5), 0.0, 8.0);
    let on_groove = abs(from_c - (15.0 + groove * 2.25));
    out = ln_over(out, ink, 0.2 * ln_cover(on_groove - 0.225, px));
    let at = groove / 8.0;
    let band0 = mix(fract(P_band()), 0.5, u.still);
    let band1 = fract(band0 + 0.5);
    let lit = clamp(
        (sin(3.14159265 * band0) * exp(-(at - band0) * (at - band0) / 0.0392)
            + sin(3.14159265 * band1) * exp(-(at - band1) * (at - band1) / 0.0392))
            * voice * (1.0 + 0.3 * P_kick()),
        0.0,
        1.0
    );
    out = ln_over(out, ink, 0.22 * lit * ln_cover(on_groove - 1.125, px));
    out = ln_over(out, light, lit * ln_cover(on_groove - 0.3825, px));

    // The platter, turning with the record: the lead-in's arc, the label, its mark and its spindle.
    let q = ln_turn(p, LN_C, -LN_TAU * P_spin() * moving);
    out = ln_over(out, light, P_lead() * ln_cover(ln_arc(q, LN_C, 34.4, 0.0, 0.5655) - 0.36, px));
    let from_q = length(q - LN_C);
    out = ln_over(out, C_label(), 0.92 * ln_cover(from_q - 11.0, px));
    out = ln_over(out, ink, 0.9 * ln_cover(abs(from_q - 11.0) - 0.4, px));
    out = ln_over(out, LN_MARK, 0.78 * ln_cover(ln_seg(q, vec2f(44.0, 53.0), vec2f(44.0, 47.4)) - 0.54, px));
    out = ln_over(out, LN_MARK, 0.45 * ln_cover(ln_arc(q, LN_C, 6.6, -1.0208, 0.1499) - 0.32, px));
    out = ln_over(out, ink, ln_cover(from_q - 1.25, px));

    // The arm's rest.
    out = ln_over(out, ink, 0.5 * ln_cover(abs(length(p - vec2f(85.0, 73.6)) - 1.7) - 0.455, px));

    // The arm: swung about its pivot, lifted a hair off the record until it plays, trembling with the voice. At rest it
    // breathes on the face's stepped clock (`settle`), rising a little further and swinging out a degree and a half,
    // then settling back on its rest (0 at the bottom of a breath: the still as before).
    let settle = clamp(P_settle(), 0.0, 1.0);
    let down = clamp(max(P_down(), armed) * (1.0 - mute), 0.0, 1.0);
    let swing = mix(P_arm() + 4.0 * armed - 1.5 * settle, -5.0, mute) * LN_RAD;
    var a = ln_turn(p, LN_PIVOT, -swing);
    let lift = (1.0 - down) * (1.0 + 1.2 * settle);
    a = LN_PIVOT + (a - vec2f(-0.5, -1.1) * lift - LN_PIVOT) / (1.0 + 0.012 * lift);
    a = ln_turn(a, LN_PIVOT, -0.7 * voice * LN_RAD);
    let weight = ln_box(a, vec2f(86.0, 5.2), vec2f(3.6, 3.2), 1.6);
    out = ln_over(out, field, 0.8 * ln_cover(weight, px));
    out = ln_over(out, ink, ln_cover(abs(weight) - 0.5525, px));
    let rod = min(ln_seg(a, vec2f(86.0, 8.4), vec2f(86.0, 59.0)), ln_seg(a, vec2f(86.0, 59.0), vec2f(84.8, 63.0)));
    out = ln_over(out, ink, ln_cover(rod - 0.65, px));
    let head = ln_head(a);
    out = ln_over(out, field, 0.8 * ln_cover(head, px));
    out = ln_over(out, ink, ln_cover(abs(head) - 0.5525, px));
    let stylus = (0.55 + 0.45 * max(voice, P_kick())) * down;
    out = ln_over(out, light, stylus * ln_cover(length(a - vec2f(85.0, 71.0)) - 1.0, px));

    // The pivot, over the arm.
    let hub = length(p - LN_PIVOT);
    out = ln_over(out, field, ln_cover(hub - 4.0, px));
    out = ln_over(out, ink, ln_cover(abs(hub - 4.0) - 0.5525, px));
    out = ln_over(out, ink, ln_cover(hub - 1.2, px));

    return out * mix(1.0, 0.82, mute);
}

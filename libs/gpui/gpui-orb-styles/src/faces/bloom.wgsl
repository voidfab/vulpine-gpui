// Bloom (this repository's): the Glyph's SVG face, Bloom variant drawn natively. A rosette of twelve line-art
// petals round a lit core, with twelve shorter ones between them: a closed bud at rest, opening with the user's voice
// while it listens, wide open with every tip lit once the wake word is heard, a crest of opening running round it while
// it thinks, and half open and swelling with the voice while it speaks. The page's SVG is the reference for the look.
//
// Laid out in the page's own 100-unit view box, so a number here is the number in the page's code. The page springs
// each petal on its own; here a petal's opening is worked out from its place in the ring.

const BL_TAU: f32 = 6.2831853;
const BL_C: vec2f = vec2f(50.0, 50.0);
// The petals start just outside the core (its radius 6, and 0.6 of air).
const BL_BASE: f32 = 6.6;
// The rest ring's radius: just inside where the longest petal's tip reaches (45).
const BL_RING: f32 = 43.0;

fn bl_over(dst: vec4f, src: vec3f, alpha: f32) -> vec4f {
    let a = clamp(alpha, 0.0, 1.0);
    return vec4f(src * a + dst.rgb * (1.0 - a), a + dst.a * (1.0 - a));
}

fn bl_cover(d: f32, px: f32) -> f32 {
    return clamp(0.5 - d / px, 0.0, 1.0);
}

// A disc's cover after a Gaussian blur of `sigma` units, from the signed distance to its edge.
fn bl_blur(d: f32, sigma: f32) -> f32 {
    let x = d / (sigma * 1.41421356);
    let e = sqrt(1.0 - exp(-x * x * (1.27323954 + 0.147 * x * x) / (1.0 + 0.147 * x * x)));
    return 0.5 * (1.0 - sign(x) * e);
}

// The signed distance from a point in a petal's own frame (`across` its axis, `along` it from the centre) to the
// petal's outline: two mirrored cubic curves from its base to its tip, `w` their control offset. The curve's height
// rises all the way along it, so the height picks the place on the curve.
fn bl_petal(across: f32, along: f32, tip: f32, w: f32) -> f32 {
    let span = max(tip - BL_BASE, 0.001);
    let h = (along - BL_BASE) / span;
    if h <= 0.0 || h >= 1.0 {
        return length(vec2f(across, along - select(tip, BL_BASE, h <= 0.0)));
    }
    var t = h;
    for (var k = 0; k < 5; k++) {
        let m = 1.0 - t;
        let y = 3.0 * m * m * t * 0.34 + 3.0 * m * t * t * 0.78 + t * t * t;
        let dy = 3.0 * m * m * 0.34 + 6.0 * m * t * 0.44 + 3.0 * t * t * 0.22;
        t = clamp(t - (y - h) / max(dy, 0.05), 0.0, 1.0);
    }
    let m = 1.0 - t;
    let x = w * (3.0 * m * m * t + 3.0 * m * t * t * 0.55);
    let dx = w * (3.0 * m * m - 6.0 * m * t * 0.45 - 3.0 * t * t * 0.55);
    let dy = span * (3.0 * m * m * 0.34 + 6.0 * m * t * 0.44 + 3.0 * t * t * 0.22);
    // The gap across the axis, turned onto the outline's own normal.
    return (abs(across) - x) * dy / max(length(vec2f(dx, dy)), 0.001);
}

// How open petal `i` of `n` is, 0..1: the state's opening, the voice's swell, the thinking crest running round the
// ring, and while it speaks a ripple from petal to petal.
fn bl_open(i: f32, n: f32, level: f32) -> f32 {
    // At rest the bud swells on the face's stepped clock (0 at the bottom of a breath: as before).
    let swell = 0.1 * clamp(P_breath(), 0.0, 1.0);
    let quiet = clamp(P_open() + swell + P_gain() * level + u.still * (0.33 * P_listen() + 0.32 * P_talk()), 0.0, 1.0);
    let crest = 0.5 + 0.5 * cos(BL_TAU * (i / n - P_turn() * (1.0 - u.still)));
    let ripple = 0.06 * level * P_talk() * sin(BL_TAU * P_pulse() + 2.39 * i) * (1.0 - u.still);
    let open = mix(quiet + P_wave() * crest * crest + ripple, 1.0, P_armed());
    return clamp(open * (1.0 - P_mute()), 0.0, 1.0);
}

fn orb(fc: vec2f) -> vec4f {
    let uv = orb_uv(fc);
    let p = vec2f((uv.x + 1.0) * 50.0, (1.0 - uv.y) * 50.0);
    let px = 100.0 / min(u.res.x, u.res.y);
    let ink = C_ink();
    let light = C_light();
    let mute = clamp(P_mute(), 0.0, 1.0);
    let armed = clamp(P_armed(), 0.0, 1.0);
    let mic = clamp(u.input_level * 2.2, 0.0, 1.0);
    let level = clamp(mic * P_listen() + u.output_level * P_talk(), 0.0, 1.0) * (1.0 - u.still);
    let d = p - BL_C;
    let r = length(d);

    var out = bl_over(vec4f(0.0), C_field(), 0.62 * bl_cover(r - 48.0, px));

    // At rest the bud is a core and a few short strokes with nothing round it; a faint ring at the rosette's reach says
    // where it will open to. It fades as the petals open to fill it, and the sleep keeps it.
    let reach = clamp(P_open() + P_gain() * level + P_wave() + u.still * (0.33 * P_listen() + 0.32 * P_talk()), 0.0, 1.0);
    let rest = (1.0 - smoothstep(0.1, 0.45, reach)) * (1.0 - armed);
    out = bl_over(out, ink, 0.2 * rest * bl_cover(abs(r - BL_RING) - 0.3, px));

    // The rosette, turning slowly while it thinks: the angle from straight up, clockwise.
    let angle = atan2(d.x, -d.y) - BL_TAU * P_spin() * (1.0 - u.still);
    let step_ = BL_TAU / 12.0;

    // The twelve inner petals, half a step round from the outer ones.
    let inner_i = floor(angle / step_);
    let inner_a = angle - (inner_i + 0.5) * step_;
    let inner_o = bl_open(gmod(inner_i + 0.5, 12.0), 12.0, level);
    let inner_d = bl_petal(
        r * sin(inner_a),
        r * cos(inner_a),
        min(45.0, BL_BASE + 4.0 + 15.0 * inner_o),
        min(12.0, 1.8 + 3.8 * inner_o)
    );
    out = bl_over(out, ink, 0.07 * bl_cover(inner_d, px));
    out = bl_over(out, ink, 0.42 * bl_cover(abs(inner_d) - 0.3325, px));

    // The twelve outer petals, each with a point of light at its tip.
    let outer_i = floor(angle / step_ + 0.5);
    let outer_a = angle - outer_i * step_;
    let o = bl_open(gmod(outer_i, 12.0), 12.0, level);
    let tip = min(45.0, BL_BASE + 8.0 + 30.0 * o);
    let across = r * sin(outer_a);
    let along = r * cos(outer_a);
    let outer_d = bl_petal(across, along, tip, min(12.0, 2.2 + 7.4 * o));
    out = bl_over(out, ink, 0.07 * bl_cover(outer_d, px));
    out = bl_over(out, ink, 0.88 * bl_cover(abs(outer_d) - 0.475, px));
    let tips = clamp(mix(P_tips(), 0.85 + 0.15 * mic, armed) + 0.2 * P_kick(), 0.0, 1.0) * (1.0 - mute);
    out = bl_over(out, light, tips * (0.55 + 0.45 * o) * bl_cover(length(vec2f(across, along - tip)) - 1.35, px));

    // The core: a soft glow, the core itself and its seed. They neither turn nor open.
    let core = clamp(
        mix(P_core() + P_swell() * level + 0.2 * clamp(P_breath(), 0.0, 1.0), 0.5 + 0.3 * mic, armed) + 0.25 * P_kick(),
        0.0,
        1.0
    );
    out = bl_over(out, light, mix(core, 0.1, mute) * bl_blur(r - 11.0, 2.4));
    out = bl_over(out, C_ember(), bl_cover(r - 6.0, px));
    out = bl_over(out, ink, bl_cover(abs(r - 6.0) - 0.45, px));
    out = bl_over(out, light, bl_cover(r - 1.92, px));

    return out * mix(1.0, 0.8, mute);
}

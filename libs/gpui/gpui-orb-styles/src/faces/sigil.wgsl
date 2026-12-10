
// Sigil: six rings of glyphs turning against each other, each ring's slots filled by a stable hash and re-picked
// every few seconds. At rest the rings are sparse dots that breathe; listening, solid strokes lean round them with the
// user's voice; thinking, they spin fast in heavy glyphs; speaking, the voice ripples outward across them.
fn ct_mark(x: f32, y: f32) -> CtMark {
    let r = length(vec2f(x, y));
    let w = ct_weights();
    let heard = w.listening + w.armed;
    let mic = ct_mic();
    let turn = ct_turn();
    let sec = ct_sec();
    if r < 1.2 {
        let level = w.idle * (0.5 + 0.15 * sin(0.9 * sec)) + heard * (0.7 + 0.4 * mic) + w.thinking * 0.85
            + w.speaking * (0.55 + 0.6 * ct_echo(0.0));
        return ct_heart(x, y, level);
    }
    if r > 13.1 {
        return ct_none();
    }
    let ring = clamp(floor(r / 2.1 + 0.5), 1.0, 6.0);
    let on_ring = abs(r - 2.1 * ring) < 0.6;
    let rim = ring == 6.0 && on_ring;
    let odd = gmod(ring, 2.0) > 0.5;
    let angle = atan2(y, x) + turn * select(1.0, -1.0, odd) * (1.25 - 0.1 * ring);
    let slots = max(6.0, floor(CT_TAU * 2.1 * ring + 0.5));
    let turned = fract(angle / CT_TAU);
    let slot = i32(floor(turned * slots));
    let seed = ct_hash(slot, i32(ring), select(2, 1, on_ring));
    let density = P_density();
    let fill = select(select(1.25 * (density - 0.45), 0.62 + 0.38 * density, on_ring), 1.0, rim);
    if seed >= fill {
        return ct_none();
    }
    let lobes = 2.0 + gmod(ring, 3.0);
    let lobe = 0.5 + 0.5 * cos(CT_TAU * lobes * turned);
    let far = r / CT_R;
    let epoch = i32(floor(0.22 * sec + 7.0 * seed));
    let pick = ct_hash(slot, i32(ring), epoch);
    let banded = select(0.0, 1.0, odd);

    // Each state's light and glyph weight, blended by the state weights.
    let ripple = ct_echo(1.3 * r);
    let lean = 0.5 + 0.5 * sin(0.95 * r + 2.2 * sec + 3.0 * mic);
    let breath = 0.62 + 0.38 * sin(0.9 * sec - 0.6 * ring);
    var b = w.speaking * (0.12 + 0.9 * pow(ripple, 1.4) * (1.0 - 0.25 * far) + 0.1 * lobe)
        + w.thinking * ((0.5 + 0.16 * sin(3.2 * sec - 0.9 * ring)) * (0.3 + 0.7 * lobe) + 0.1)
        + heard * ((0.55 + 0.1 * w.armed + 0.4 * mic) * (0.72 + 0.38 * lean * (0.35 + mic)) * (0.7 + 0.3 * lobe))
        + w.idle * (0.72 * breath * (0.65 + 0.35 * lobe) + 0.16);
    var weight = w.speaking * (0.3 * pick + 0.72 * ripple)
        + w.thinking * (0.55 * pick + 0.4 * banded)
        + heard * (0.6 * pick + 0.5 * mic + 0.15 * (1.0 - far))
        + w.idle * (0.5 * banded + 0.45 * pick);
    if !on_ring {
        b *= 0.42;
        weight *= 0.6;
    }
    b *= 1.0 - 0.18 * far * far;
    if rim {
        b = max(b, 0.3);
    }
    b *= clamp(13.1 - r, 0.0, 1.0);

    let phase = ct_phase(r);
    if rim {
        weight = select(select(0.5 * weight, 0.6, phase == 0), 0.99, phase == 1 || phase == 2);
    }
    var glyph = ct_pick4(CT_DOT, CT_TICK, CT_COLON, CT_SQUARE, weight);
    if phase == 1 {
        glyph = ct_pick4(CT_COLON, CT_TICKS, CT_NONE, CT_NONE, weight);
    } else if phase == 2 {
        glyph = ct_pick4(CT_COLON, CT_PLUS, CT_NONE, CT_NONE, weight);
    } else if phase == 3 {
        glyph = ct_pick5(CT_PLUS, CT_CROSS, CT_HATCH, CT_CHECKER, CT_STAR, weight);
    } else if phase == 4 {
        glyph = ct_pick3(CT_BOX, CT_RING, CT_STAR, weight);
    }
    // Listening and armed, the heavy end of the alphabet is a stroke lying along the ring.
    if glyph == CT_NONE {
        glyph = ct_tangent(x, y);
    }
    return CtMark(glyph, b);
}

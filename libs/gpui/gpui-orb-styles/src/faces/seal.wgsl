
// Seal: an engraved seal. A closed rim with a glint travelling round it, a legend of glyphs turning inside it, a
// dotted inner rim, and an emblem of twelve spokes: four short ones at rest, all twelve growing with the user's
// voice, a lit arm sweeping them while it thinks, a sunburst wheeling with the voice while it speaks.
fn ct_mark(x: f32, y: f32) -> CtMark {
    let r = length(vec2f(x, y));
    let w = ct_weights();
    let heard = w.listening + w.armed;
    let mic = ct_mic();
    let voice = ct_voice();
    let turn = ct_turn();
    let sec = ct_sec();
    if r < 1.5 {
        let level = w.idle * 0.5 + heard * (0.7 + 0.3 * mic) + w.thinking * 0.85
            + w.speaking * (0.55 + 0.5 * ct_echo(0.0));
        let heart = ct_heart(x, y, level);
        if heart.glyph != CT_NONE || r < 0.5 {
            return heart;
        }
    }
    if r > 13.2 {
        return ct_none();
    }
    let around = ct_turned(x, y, 0.0);

    // The rim.
    if abs(r - CT_R) < 0.6 {
        let glint = 0.5 + 0.5 * cos(CT_TAU * (around - 0.25 * turn));
        let level = w.idle * 0.46 + w.listening * (0.58 + 0.36 * mic) + w.armed * 0.82 + w.thinking * 0.5
            + w.speaking * (0.42 + 0.45 * voice);
        return CtMark(ct_tangent(x, y), level * (0.72 + 0.28 * glint) * clamp(13.6 - r, 0.0, 1.0));
    }

    // The legend: forty-one slots turning with the seal, more of them filled the busier it is.
    if abs(r - 10.5) < 0.55 {
        let turned = ct_turned(x, y, -turn);
        let slot = i32(floor(turned * 41.0));
        if ct_hash(slot, 7, 3) > 0.35 + 0.35 * heard + 0.5 * w.thinking + 0.5 * w.speaking {
            return ct_none();
        }
        let epoch = i32(floor(sec * 0.25 + 5.0 * ct_hash(slot, 1, 1)));
        let read = ct_echo(40.0 * ct_gap(around, fract(0.35 * turn)));
        let weight = 0.7 * ct_hash(slot, epoch, 5) + 0.5 * w.speaking * read + 0.4 * mic * heard;
        let b = w.idle * (0.4 + 0.12 * sin(0.8 * sec + f32(slot)))
            + heard * (0.52 + 0.42 * mic)
            + w.thinking * (0.35 + 0.35 * max(0.0, cos(CT_TAU * (turned - fract(0.4 * turn)))))
            + w.speaking * (0.25 + 0.85 * read);
        let phase = ct_phase(r);
        var glyph = ct_pick3(CT_DOT, CT_TICK, CT_COLON, weight);
        if phase == 1 {
            glyph = ct_pick3(CT_COLON, CT_TICKS, CT_SQUARE, weight);
        } else if phase == 2 {
            glyph = ct_pick3(CT_COLON, CT_SQUARE, CT_PLUS, weight);
        } else if phase == 3 {
            glyph = ct_pick3(CT_PLUS, CT_CROSS, CT_CHECKER, weight);
        } else if phase == 4 {
            glyph = ct_pick3(CT_PLUS, CT_RING, CT_STAR, weight);
        }
        return CtMark(glyph, b);
    }

    // The dotted inner rim.
    if abs(r - 8.9) < 0.5 {
        if gmod(x + y, 2.0) < 0.5 {
            return CtMark(CT_DOT, 0.22 + 0.12 * heard + 0.25 * w.speaking * voice);
        }
        return ct_none();
    }
    if r > 7.9 {
        return ct_none();
    }

    // The emblem: twelve spokes, every third one a major.
    let spoke_u = ct_turned(x, y, 0.6 * turn);
    let k = gmod(floor(12.0 * spoke_u + 0.5), 12.0);
    if ct_gap(spoke_u, k / 12.0) * CT_TAU * r > 0.62 {
        return ct_none();
    }
    let major = gmod(k, 3.0) < 0.5;
    let echo = ct_echo(2.5 * k);
    let sweep = 0.5 + 0.5 * cos(CT_TAU * (k / 12.0 - fract(0.5 * turn)));
    let reach = w.idle * select(0.0, 0.38 + 0.08 * sin(0.9 * sec), major)
        + w.listening * select(0.3 + 0.6 * mic, 0.55 + 0.45 * mic, major)
        + w.armed * select(0.85, 1.0, major)
        + w.thinking * select(0.25 + 0.55 * sweep, 0.55 + 0.45 * sweep, major)
        + w.speaking * select(0.2 + 0.8 * echo, 0.45 + 0.55 * echo, major);
    let along = r / 7.9;
    if along > reach + 0.02 {
        return ct_none();
    }
    let tip = clamp(1.0 - 3.0 * (reach - along), 0.0, 1.0);
    var glyph = ct_along(x, y);
    if tip > 0.7 && reach > 0.5 {
        glyph = select(CT_SQUARE, CT_PLUS, major);
    }
    let base = w.idle * 0.55 + heard * (0.6 + 0.35 * mic) + w.thinking * (0.4 + 0.55 * sweep)
        + w.speaking * (0.35 + 0.6 * echo);
    return CtMark(glyph, base * (0.7 + 0.3 * tip));
}

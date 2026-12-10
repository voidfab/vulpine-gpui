
// Corona: a sun. A solid core that swells with the voice, sixteen rays turning slowly round it (every other one
// long), a haze of dots at their roots; listening, the rays reach further; armed, a crown of ticks on the rim;
// thinking, the rays give way to four curling arms that turn like a pinwheel; speaking, the long rays stand out as an
// eight-pointed star and flares run out along them with the voice.
fn ct_mark(x: f32, y: f32) -> CtMark {
    let r = length(vec2f(x, y));
    if r > 13.1 {
        return ct_none();
    }
    let w = ct_weights();
    let heard = w.listening + w.armed;
    let mic = ct_mic();
    let voice = ct_voice();
    let turn = ct_turn();
    let sec = ct_sec();
    // Speaking, the core stands a little larger than listening before the first word (the page's two are the same
    // size at silence), so the two states read apart.
    let core = 2.2 + w.listening * (0.5 + 1.2 * mic) + w.armed * 1.1 + w.thinking * 0.6
        + w.speaking * (0.9 + 1.3 * voice);
    let reach = w.idle * 0.36 + w.listening * 0.62 + w.armed * 0.8 + w.thinking * 0.68 + w.speaking * 0.6
        + heard * mic * 0.35 + w.speaking * voice * 0.45;
    let span = CT_R - core;
    let rays = 1.0 - w.thinking;

    // The core: a solid disc, squares at its edge.
    if r < core {
        let depth = clamp((core - r) / core, 0.0, 1.0);
        let b = min(1.1, 0.62 + 0.36 * depth + 0.2 * w.speaking * ct_echo(0.0) + 0.15 * heard * mic);
        return CtMark(ct_pick4(CT_DOT, CT_COLON, CT_SQUARE, CT_DISC, 0.45 + 0.6 * depth), b);
    }

    // Thinking: four arms curling out from the core, their far ends breaking into dots.
    if w.thinking > 0.02 {
        let kc = 1.5 / max(1.0, span);
        let spacing = CT_TAU / 4.0;
        let along = clamp((r - core) / span, 0.0, 1.0);
        if along <= clamp(1.15 * w.thinking, 0.0, 1.0) {
            let centre = turn - kc * (r - core);
            let p = (atan2(y, x) - centre) / spacing;
            let nearest = floor(p + 0.5);
            let dist = abs(p - nearest) * spacing * r / length(vec2f(1.0, r * kc));
            let half = 1.0 - 0.4 * along;
            if dist <= half && !(along > 0.7 && ct_hash(i32(x), i32(y), 31) > 0.55) {
                let a = centre + nearest * spacing;
                let b = (0.95 - 0.55 * along) * (1.0 - 0.3 * dist / half);
                let glyph = ct_along(cos(a) + r * kc * sin(a), sin(a) - r * kc * cos(a));
                return CtMark(
                    glyph,
                    b * (0.85 + 0.15 * sin(9.0 * along - 6.0 * sec)) * clamp(1.4 * w.thinking, 0.0, 1.0)
                );
            }
        }
    }

    // The rays.
    let out = r - core;
    let around = ct_turned(x, y, -turn);
    let k = gmod(floor(16.0 * around + 0.5), 16.0);
    let gap = ct_gap(around, k / 16.0) * CT_TAU * r;
    let longer = gmod(k, 2.0) < 0.5;
    let drift = 0.5 + 0.5 * sin(0.55 * sec + 2.3 * k) * sin(0.31 * sec + 1.7 * k);
    // Speaking, the long rays stand out and the short ones draw in: an eight-pointed star.
    let share = select(0.62 - 0.37 * w.speaking, 1.0 + 0.2 * w.speaking, longer);
    let length_ = span * reach * rays * share * (0.7 + 0.45 * drift);
    if gap < 0.6 && out <= length_ {
        let fade = 1.0 - out / max(1.0, length_);
        let flare = ct_echo(1.5 * out + gmod(k, 4.0));
        let b = (0.26 + 0.5 * pow(max(fade, 0.0), 0.7))
            * (w.idle * 0.7 + heard * (0.85 + 0.3 * mic) + w.thinking + w.speaking * 0.75)
            + 0.65 * w.speaking * flare;
        if out < 0.8 {
            return CtMark(CT_TICKS, b);
        }
        return CtMark(ct_along(x, y), b);
    }

    // The haze at the rays' roots.
    if out < 2.4 && ct_hash(i32(x), i32(y), 11) < 0.5 * rays {
        return CtMark(CT_DOT, (0.3 + 0.2 * heard * mic + 0.25 * w.speaking * voice) * (1.0 - out / 2.4));
    }

    // Armed: a crown of ticks on the rim.
    if w.armed > 0.05 && abs(r - CT_R) < 0.55 && gmod(x + y, 2.0) < 0.5 {
        return CtMark(CT_TICK, 0.45 * w.armed);
    }
    return ct_none();
}

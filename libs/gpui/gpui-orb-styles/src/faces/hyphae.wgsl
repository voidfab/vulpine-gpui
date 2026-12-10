
// Hyphae: a mycelium. Threads wander out from the centre and fork, each with a lit tip, the older thread behind it
// fading until it is gone and the thread starts again. At rest it is a small, dim net; listening, it reaches further
// and the tips stretch toward the rim with the user's voice; thinking, it grows fast and a wave runs out along the
// threads; speaking, the voice travels out along them.
//
// The page grows its net by a seeded random walk it keeps in memory, cell by cell. Here every thread is a fixed
// wandering curve, and how far each has grown comes from one clock, so the net is the same family of shapes but not
// the page's cell for cell.

const HY_THREADS: i32 = 14;
// How much thread stays lit behind a tip, in cells.
const HY_TRAIL: f32 = 13.0;

// What a cell is on one thread: x the distance back from the tip (negative past it), y how close to the thread's
// line (under 0.55 is on it), z and w the thread's direction there.
fn hy_thread(x: f32, y: f32, r: f32, i: i32, fork: i32, grown: f32) -> vec4f {
    let branch = fork > 0;
    let h0 = ct_hash(i, 3, 9);
    let h1 = ct_hash(i, 5, 9 + fork);
    let h2 = ct_hash(i, 7, 9 + fork);
    let start = (f32(i) + 0.8 * h0) / f32(HY_THREADS) * CT_TAU;
    let sway = 0.25 + 0.2 * h1;
    let wind = 0.35 + 0.3 * h2;
    var theta = start + sway * sin(wind * r + CT_TAU * h0);
    var slope = sway * wind * cos(wind * r + CT_TAU * h0);
    var born = 0.0;
    if branch {
        born = 2.5 + 6.0 * h1;
        if r < born {
            return vec4f(1000.0, 1000.0, 0.0, 0.0);
        }
        let side = select(-1.0, 1.0, h2 > 0.5) * (0.5 + 0.5 * h0);
        let bend = 1.0 - exp(-(r - born) / 3.0);
        theta += side * bend;
        slope += side * exp(-(r - born) / 3.0) / 3.0;
    }
    let off = gmod(atan2(y, x) - theta + 0.5 * CT_TAU, CT_TAU) - 0.5 * CT_TAU;
    // The tip's place: each thread grows at its own pace and starts again once its trail has left the disc.
    let pace = 0.7 + 0.6 * ct_hash(i, 11, 9 + fork);
    let front = gmod(grown * pace + 40.0 * ct_hash(i, 13, 9 + fork), 12.3 + HY_TRAIL - born) + born;
    return vec4f(
        front - r,
        abs(off) * r,
        cos(theta) - r * slope * sin(theta),
        sin(theta) + r * slope * cos(theta)
    );
}

fn ct_mark(x: f32, y: f32) -> CtMark {
    let r = length(vec2f(x, y));
    let w = ct_weights();
    let heard = w.listening + w.armed;
    let mic = ct_mic();
    let sec = ct_sec();
    if r < 1.5 {
        let level = w.idle * 0.4 + heard * (0.65 + 0.35 * mic) + w.thinking * 0.8
            + w.speaking * (0.55 + 0.5 * ct_echo(0.0));
        let heart = ct_heart(x, y, level);
        if heart.glyph != CT_NONE || r < 0.5 {
            return heart;
        }
    }
    if r > 13.2 {
        return ct_none();
    }
    // At rest only part of the net shows, and only its inner part.
    if r > CT_R * (1.0 - 0.45 * w.idle) + 0.3 || ct_hash(i32(x), i32(y), 17) >= 1.0 - 0.55 * w.idle {
        return ct_none();
    }
    let grown = P_grow() * (1.0 - u.still);
    // How far a tip stretches toward the rim while it listens.
    let stretch = w.listening * mic * 5.0 + w.armed * (1.5 + 3.5 * mic);
    let tip_level = w.idle * 0.34 + heard * (0.72 + 0.38 * mic) + w.thinking * 0.75
        + w.speaking * (0.5 + 0.5 * ct_echo(0.0));
    let phase = ct_phase(r);
    var tip_glyph = CT_SQUARE;
    if phase == 1 {
        tip_glyph = CT_DISC;
    } else if phase == 2 {
        tip_glyph = CT_RING;
    } else if phase == 3 {
        tip_glyph = CT_PLUS;
    } else if phase == 4 {
        tip_glyph = CT_STAR;
    }

    var best = ct_none();
    for (var i = 0; i < HY_THREADS; i++) {
        for (var fork = 0; fork < 3; fork++) {
            let t = hy_thread(x, y, r, i, fork, grown);
            if t.y >= 0.55 {
                continue;
            }
            let back = t.x;
            var mark = ct_none();
            if back >= 0.6 && back <= HY_TRAIL {
                // The thread behind its tip, fresher the nearer the tip.
                let fresh = 1.0 - back / HY_TRAIL;
                let b = w.idle * (0.2 + 0.12 * fresh) * (0.85 + 0.15 * sin(0.6 * sec - 0.2 * r))
                    + heard * (0.4 + 0.28 * fresh + 0.3 * mic * fresh)
                    + w.thinking * (0.26 + 0.36 * fresh + 0.4 * max(0.0, sin(0.55 * r - 5.0 * sec)))
                    + w.speaking * (0.75 * (0.26 + 0.36 * fresh) + 0.75 * ct_echo(1.3 * r));
                mark = CtMark(ct_along(t.z, t.w), b);
            } else if abs(back) < 0.6 && stretch < 0.5 {
                mark = CtMark(tip_glyph, tip_level);
            } else if back < 0.6 && -back <= stretch + 0.6 && stretch >= 0.5 {
                // The tip reaching out: a stroke toward the rim, the tip's glyph at its end.
                if -back > stretch - 0.6 {
                    mark = CtMark(tip_glyph, tip_level);
                } else {
                    mark = CtMark(ct_along(x, y), tip_level * (1.0 - 0.45 * max(-back, 0.0) / (stretch + 1.0)));
                }
            }
            if mark.glyph != CT_NONE && mark.b > best.b {
                best = mark;
            }
        }
    }
    best.b *= clamp(13.2 - r, 0.0, 1.0);
    return best;
}

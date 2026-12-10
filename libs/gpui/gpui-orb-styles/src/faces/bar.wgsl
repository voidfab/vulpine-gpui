// Bar (this repository's): the Glyph's LED face, Bar variant drawn natively. A retro voice box: a screwed gunmetal
// bezel round a black grille, three columns of red bar segments lit from the middle outward with the voice, a row of
// pips under them. One pilot segment burns at rest; listening, the grille glows and the middle pip lights; armed, every
// pip; thinking, a wave rolls across the columns and one pip runs along the row; speaking, the columns follow the
// voice.
//
// Laid out in the page's own 148-unit square (y down), so a number here is the number in the page's code.

const BR_TAU: f32 = 6.2831853;
const BR_MID: f32 = 74.0;

fn br_box(p: vec2f, c: vec2f, half: vec2f, r: f32) -> f32 {
    let rr = min(r, min(half.x, half.y));
    let q = abs(p - c) - half + vec2f(rr);
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - rr;
}

fn br_cover(d: f32, px: f32) -> f32 {
    return clamp(0.5 - d / px, 0.0, 1.0);
}

// A shape's cover after a Gaussian blur of `sigma` units, from its signed distance.
fn br_blur(d: f32, sigma: f32) -> f32 {
    let x = d / (sigma * 1.41421356);
    let e = sqrt(1.0 - exp(-x * x * (1.27323954 + 0.147 * x * x) / (1.0 + 0.147 * x * x)));
    return 0.5 * (1.0 - sign(x) * e);
}

// One of the bezel's four screws at `c`: a bright head, a dark ring, a black slot edge.
fn br_screw(rgb: vec3f, p: vec2f, c: vec2f) -> vec3f {
    let r = length(p - c);
    // The radii are the page's as WebKit draws them (measured on its render: a head 3 units across the radius).
    let head = mix(vec3f(0.4157, 0.3961, 0.3686), vec3f(0.1647, 0.149, 0.1333), clamp((r - 3.0) / 0.4, 0.0, 1.0));
    let ring = mix(head, vec3f(0.051, 0.0431, 0.0392), clamp((r - 3.7) / 0.4, 0.0, 1.0));
    return mix(rgb, ring, 1.0 - clamp((r - 4.3) / 0.4, 0.0, 1.0));
}

// A column's level, 0..1: the voice (the middle column leading, the sides once it is a third up), the thinking wave
// rolling across the three, or the still pose.
fn br_level(column: i32, voice: f32) -> f32 {
    let centre = column == 1;
    if u.still > 0.5 {
        return P_listen() * select(0.0, 0.12, centre) * (1.0 - P_armed())
            + P_armed() * select(0.45, 0.62, centre)
            + P_think() * 0.2
            + P_talk() * select(0.5, 0.72, centre);
    }
    let heard = select(clamp((voice * 12.0 - 4.0) / 8.0, 0.0, 1.0), voice, centre);
    let w = max(0.0, sin(BR_TAU * (P_wave() - f32(column) / 3.0)));
    // At rest the bars breathe on the face's stepped clock: the middle column lights out from the pilot first, the side
    // columns a step behind, so the light ripples across the three and falls back once a breath (0 at its bottom: the
    // still as before).
    let breath = clamp(P_breath(), 0.0, 1.0);
    let ripple = select(0.12 * breath * breath, 0.2 * breath, centre);
    // While it speaks the line is open: every column holds its middle bar lit between words, so speaking reads apart
    // from rest before the first word.
    return clamp(max(heard, 0.14 * P_talk()) + P_think() * (0.14 + 0.4 * w * w) + ripple, 0.0, 1.0);
}

// One segment, 0..1: lit from the middle row outward, the edge pair fading in.
fn br_segment(level: f32, row: f32, rows: f32) -> f32 {
    let d = abs(row - (rows - 1.0) * 0.5);
    let lit = level * rows;
    if d < 0.25 {
        return clamp(lit, 0.0, 1.0);
    }
    return clamp((lit - 2.0 * d + 1.0) * 0.5, 0.0, 1.0);
}

// One pip of `n`, 0..1: the middle one while it listens, all of them once armed, one running to and fro while it
// thinks (every other one under Reduce Motion).
fn br_pip(i: f32, n: f32) -> f32 {
    let middle = select(0.0, 0.9, abs(i - (n - 1.0) * 0.5) < 0.25) * P_pip();
    let turn = fract(P_step());
    let at = (1.0 - abs(2.0 * turn - 1.0)) * (n - 1.0);
    let runner = exp(-(i - at) * (i - at) / 0.3);
    let parked = select(0.0, 0.85, gmod(i, 2.0) < 0.5);
    let thinking = mix(runner, parked, u.still) * P_think();
    return clamp(max(max(middle, thinking), P_armed()), 0.0, 1.0);
}

fn br_dark(rgb_in: vec3f, p: vec2f, c: vec2f, half: vec2f, r: f32, px: f32, off: vec3f) -> vec3f {
    var rgb = mix(rgb_in, off, br_cover(br_box(p, c, half, r), px));
    // The lens line along the housing's top.
    let line = br_box(p, vec2f(c.x, c.y - half.y + 0.25), vec2f(half.x - r, 0.25), 0.0);
    rgb = mix(rgb, vec3f(1.0), 0.045 * br_cover(line, px));
    return rgb;
}

fn br_lamp(rgb_in: vec3f, p: vec2f, c: vec2f, half: vec2f, r: f32, px: f32, brightness: f32, off: vec3f) -> vec3f {
    let b = clamp(brightness * (1.0 + 0.15 * P_kick()), 0.0, 1.0);
    if b <= 0.01 {
        return rgb_in;
    }
    let accent = C_accent();
    let d = br_box(p, c, half, r);
    let a = min(1.0, 1.15 * b);
    let sigma = 1.0 + 4.5 * b;
    let fill = clamp(min(half.x, half.y) / (1.1 * sigma), 0.0, 1.0);
    var rgb = mix(rgb_in, accent, a * 0.85 * b * br_blur(d, sigma) * mix(0.5, 1.0, fill));
    let base = mix(mix(off, accent, 0.5), accent, b);
    let hot = mix(accent, C_hot(), 0.5);
    let core = mix(base, hot, clamp((b - 0.3) / 0.7, 0.0, 1.0) * 0.85);
    let across = 1.0 - min(1.0, abs(p.x - c.x) / half.x);
    rgb = mix(rgb, mix(base, core, across), br_cover(d, px) * a);
    return rgb;
}

fn orb(fc: vec2f) -> vec4f {
    let uv = orb_uv(fc);
    let p = vec2f((uv.x + 1.0) * BR_MID, (1.0 - uv.y) * BR_MID);
    let px = 148.0 / min(u.res.x, u.res.y);
    let coarse = u.small > 0.5;
    let accent = C_accent();
    let off = mix(C_dark(), accent, 0.13);
    let centre = vec2f(BR_MID);

    // The layout: fine bars, or fewer and larger ones when the face is drawn small.
    let side_x = select(36.0, 39.0, coarse);
    let seg = select(vec2f(14.0, 2.75), vec2f(16.0, 6.0), coarse);
    let seg_r = select(0.75, 1.5, coarse);
    let pitch = select(8.0, 17.0, coarse);
    let mid_y = select(67.0, 66.0, coarse);
    let pips = select(7.0, 3.0, coarse);
    let pip = select(vec2f(4.5, 1.75), vec2f(11.0, 3.5), coarse);
    let pip_step = select(13.0, 31.0, coarse);
    let pip_y = select(124.0, 122.0, coarse);

    let mic = clamp(u.input_level, 0.0, 1.0);
    let voice = clamp(u.input_level * P_listen() + u.output_level * P_talk(), 0.0, 1.0);
    let glow = clamp(P_glow() * (0.46 + 0.54 * mic) + 0.18 * P_think(), 0.0, 1.0);

    // The bezel: brushed gunmetal, a light along its top, four screws.
    let bezel_t = dot(p - centre, vec2f(0.342, 0.9397)) / 189.7 + 0.5;
    var rgb = mix(
        mix(vec3f(0.2275, 0.2118, 0.2), vec3f(0.1451, 0.1333, 0.1216), clamp(bezel_t / 0.38, 0.0, 1.0)),
        mix(vec3f(0.0902, 0.0824, 0.0745), vec3f(0.1294, 0.1176, 0.1059), clamp((bezel_t - 0.7) / 0.3, 0.0, 1.0)),
        clamp((bezel_t - 0.38) / 0.32, 0.0, 1.0)
    );
    let box = br_box(p, centre, centre, 10.36);
    rgb = mix(rgb, vec3f(0.0), 0.45 * (1.0 - br_blur(br_box(p + vec2f(0.0, 2.0), centre, centre, 10.36), 1.5)));
    rgb = mix(rgb, vec3f(1.0), 0.16 * br_cover(-br_box(p - vec2f(0.0, 1.0), centre, centre, 10.36), px));
    rgb = mix(rgb, vec3f(1.0), 0.05 * br_cover(-(box + 1.0), px));
    rgb = br_screw(rgb, p, vec2f(7.9, 7.9));
    rgb = br_screw(rgb, p, vec2f(140.1, 7.9));
    rgb = br_screw(rgb, p, vec2f(7.9, 140.1));
    rgb = br_screw(rgb, p, vec2f(140.1, 140.1));

    // The grille the bars sit behind: near black, fine vertical lines, sunk into the bezel.
    let grille = br_box(p, centre, vec2f(62.0), 3.0);
    let lip = br_box(p - vec2f(0.0, 1.0), centre, vec2f(62.0), 3.0);
    rgb = mix(rgb, vec3f(1.0), 0.07 * br_cover(lip, px) * (1.0 - br_cover(grille, px)));
    let inside = br_cover(grille, px);
    let well_t = length((p - vec2f(BR_MID, 67.8)) / vec2f(148.8, 111.6));
    var well = mix(
        mix(C_field(), vec3f(0.0196, 0.0118, 0.0118), 0.65),
        vec3f(0.0118, 0.0078, 0.0078),
        clamp(well_t / 0.75, 0.0, 1.0)
    );
    well = mix(well, vec3f(1.0), 0.018 * br_cover(abs(gmod(p.x - 12.0, 3.0) - 0.5) - 0.5, px));
    well = mix(well, vec3f(0.0), 0.9 * (1.0 - br_blur(br_box(p - vec2f(0.0, 2.0), centre, vec2f(62.0), 3.0), 2.5)));
    well = mix(well, vec3f(0.0), 0.8 * br_cover(-(grille + 1.0), px));

    // The light the bars throw on the grille, and the glow that fills it from its edges while it listens.
    let energy = (br_level(0, voice) + br_level(1, voice) + br_level(2, voice)) / 3.0;
    let bloom = min(1.0, 1.6 * energy + 0.45 * glow);
    let from_mid = length(p - vec2f(BR_MID, mid_y));
    well = mix(well, accent, 0.2 * bloom * (1.0 - clamp((from_mid - 6.0) / 66.0, 0.0, 1.0)));
    if glow > 0.01 {
        let sigma = 8.0 * glow;
        let e = vec4f(p.x - 12.0, 136.0 - p.x, p.y - 12.0, 136.0 - p.y);
        let keep = (1.0 - br_blur(e.x, sigma)) * (1.0 - br_blur(e.y, sigma))
            * (1.0 - br_blur(e.z, sigma)) * (1.0 - br_blur(e.w, sigma));
        well = mix(well, accent, 0.85 * glow * (1.0 - keep));
    }

    // The bars and the pips: every unlit housing, then every lamp.
    let pilot = P_pilot();
    for (var layer = 0; layer < 2; layer++) {
        for (var column = 0; column < 3; column++) {
            let rows = select(select(7.0, 3.0, coarse), select(11.0, 5.0, coarse), column == 1);
            let level = br_level(column, voice);
            let mid = (rows - 1.0) * 0.5;
            for (var k = 0; k < 11; k++) {
                let row = f32(k);
                if row < rows {
                    let c = vec2f(BR_MID + f32(column - 1) * side_x, mid_y + (row - mid) * pitch);
                    if layer == 0 {
                        well = br_dark(well, p, c, seg, seg_r, px, off);
                    } else {
                        var b = br_segment(level, row, rows);
                        if column == 1 && abs(row - mid) < 0.25 {
                            b = max(b, pilot);
                        }
                        well = br_lamp(well, p, c, seg, seg_r, px, b, off);
                    }
                }
            }
        }
        for (var k = 0; k < 7; k++) {
            let i = f32(k);
            if i < pips {
                let c = vec2f(BR_MID + (i - (pips - 1.0) * 0.5) * pip_step, pip_y);
                if layer == 0 {
                    well = br_dark(well, p, c, pip, 0.75, px, off);
                } else {
                    well = br_lamp(well, p, c, pip, 0.75, px, br_pip(i, pips), off);
                }
            }
        }
    }

    // The smoked glass over the grille: a hard sheen across its top.
    let sheen_t = dot(p - centre, vec2f(0.1736, 0.9848)) / 143.7 + 0.5;
    let sheen = mix(mix(0.06, 0.02, clamp(sheen_t / 0.3, 0.0, 1.0)), 0.0, clamp((sheen_t - 0.3) / 0.18, 0.0, 1.0));
    well = mix(well, vec3f(1.0), sheen);

    rgb = mix(rgb, well, inside);
    // Slow dark gradients: half a step of fixed grain keeps them from banding.
    rgb += vec3f((hash(fc) - 0.5) / 255.0);
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)), 1.0);
}

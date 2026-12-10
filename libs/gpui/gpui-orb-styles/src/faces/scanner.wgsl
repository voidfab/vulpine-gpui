// Scanner (this repository's): the Glyph's LED face, Scanner variant (a Canvas 2D face) drawn natively. A square,
// smoked-glass LED voice box: one row of rounded cells swept by a bright head with a fading tail (a Larson scanner)
// while it listens and thinks, the row folding into a three-column voice meter lit from the middle while it speaks. The
// page's face is the reference for the look.
//
// Everything is laid out in the page's own 148-unit square (y down), so a number here is the number in the page's
// code. The page keeps each cell's light in memory from frame to frame; here a cell's light is worked out from the
// sweep's clock alone: the head's glow, or the tail the head left when it last passed the cell.

const SC_TAU: f32 = 6.2831853;
const SC_MID: f32 = 74.0;

// The signed distance to a rounded box (negative inside), 148-units.
fn sc_box(p: vec2f, c: vec2f, half: vec2f, r: f32) -> f32 {
    let rr = min(r, min(half.x, half.y));
    let q = abs(p - c) - half + vec2f(rr);
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - rr;
}

// How much of a pixel a shape covers at signed distance `d`, one pixel being `px` units.
fn sc_cover(d: f32, px: f32) -> f32 {
    return clamp(0.5 - d / px, 0.0, 1.0);
}

// A shape's cover after a Gaussian blur of `sigma` units, from its signed distance (the page's canvas shadow).
fn sc_blur(d: f32, sigma: f32) -> f32 {
    let x = d / (sigma * 1.41421356);
    let e = sqrt(1.0 - exp(-x * x * (1.27323954 + 0.147 * x * x) / (1.0 + 0.147 * x * x)));
    return 0.5 * (1.0 - sign(x) * e);
}

fn sc_ease(t_in: f32) -> f32 {
    let t = clamp(t_in, 0.0, 1.0);
    if t < 0.5 {
        return 4.0 * t * t * t;
    }
    let k = -2.0 * t + 2.0;
    return 1.0 - k * k * k / 2.0;
}

// One cell of the scanner row, 0..1: parked (the head in the middle, a short glow either side) at rest and under
// Reduce Motion, else the sweep.
fn sc_row(i: f32, n: f32, mic: f32) -> f32 {
    // At rest the parked glow breathes on the face's stepped clock, lifting and reaching a cell further either side at
    // the top of a breath (0 at its bottom: the still as before).
    let breath = clamp(P_breath(), 0.0, 1.0);
    let falloff = select(0.34, 0.5, n < 6.0) * (1.0 - 0.3 * breath);
    let parked_d = max(0.0, 1.0 - abs(i - (n - 1.0) * 0.5) * falloff);
    let parked = parked_d * parked_d * 0.75 * (1.0 + 0.3 * breath);
    let phi = P_sweep();
    let head = (1.0 - cos(SC_TAU * phi)) * 0.5 * (n - 1.0);
    let bright = mix(1.0, 0.86 + 0.14 * mic, P_listen());
    let glow = pow(max(0.0, 1.0 - abs(i - head) * 0.8), 0.6) * bright;
    // The head passes cell `i` at the clock's turns +-phi0; the tail is what is left since the later of the two.
    let phi0 = acos(clamp(1.0 - 2.0 * i / (n - 1.0), -1.0, 1.0)) / SC_TAU;
    let since = min(gmod(phi - phi0, 1.0), gmod(phi + phi0, 1.0));
    let tail = bright * exp(-since / max(P_tail(), 0.01));
    let lift = P_listen() * (0.05 + 0.4 * mic) + P_think() * 0.05;
    let live = max(max(glow, tail), lift);
    return mix(mix(parked, live, clamp(P_run(), 0.0, 1.0)), parked, u.still);
}

// One meter column's level: the middle follows the voice, the sides ride a little under it.
fn sc_level(column: i32, level: f32) -> f32 {
    if u.still > 0.5 {
        return select(0.42, 0.6, column == 1);
    }
    if column == 1 {
        return level;
    }
    let wob = select(
        sin(SC_TAU * P_shimmer()),
        sin(SC_TAU * P_shimmer() * 0.774 + 1.3),
        column == 2
    );
    return level * (0.7 + 0.1 * wob);
}

// One meter cell, 0..1: lit from the middle row outward with the level, a soft edge; the very middle never dark.
fn sc_meter(column: i32, row: f32, rows: f32, level: f32) -> f32 {
    let mid = (rows - 1.0) * 0.5;
    let lit = clamp(clamp(level, 0.0, 1.0) * (mid + 1.0) - abs(row - mid), 0.0, 1.0);
    let least = select(0.0, 0.2, column == 1 && abs(row - mid) < 0.25);
    return max(least, lit);
}

// Which of the three columns a row cell folds into.
fn sc_column(i: f32, n: f32) -> i32 {
    let offset = i - (n - 1.0) * 0.5;
    let band = (n - 1.0) / 6.0;
    if offset < -band {
        return 0;
    }
    if offset > band {
        return 2;
    }
    return 1;
}

// An unlit housing over `rgb`.
fn sc_dark(rgb: vec3f, d: f32, px: f32, alpha: f32, off: vec3f) -> vec3f {
    return mix(rgb, off, sc_cover(d, px) * alpha);
}

// A lamp over `rgb`: its glow, then the cell, hottest at its centre like a lamp behind a lens. An onset of the voice
// lifts every lamp a little.
fn sc_lamp(
    rgb_in: vec3f,
    p: vec2f,
    c: vec2f,
    size: vec2f,
    d: f32,
    px: f32,
    brightness: f32,
    alpha: f32,
    off: vec3f
) -> vec3f {
    let b = clamp(brightness * (1.0 + 0.15 * P_kick()), 0.0, 1.0);
    if b <= 0.01 || alpha <= 0.002 {
        return rgb_in;
    }
    let accent = C_accent();
    let a = alpha * clamp(b * 1.2, 0.0, 1.0);
    let sigma = (3.0 + 11.0 * b) * 0.5;
    // A small cell's blurred shadow never reaches full strength: thin it by how much of the blur the cell fills.
    let fill = clamp(min(size.x, size.y) / (2.2 * sigma), 0.0, 1.0);
    var rgb = mix(rgb_in, accent, a * 0.9 * b * sc_blur(d, sigma) * mix(0.55, 1.0, fill));
    let base = mix(mix(off, accent, 0.55), accent, b);
    let core = sstep(0.35, 0.95, b);
    let hot = mix(accent, C_hot(), 0.55);
    let g = length(p - vec2f(c.x, c.y - size.y * 0.08)) / (max(size.x, size.y) * 0.62);
    let inner = mix(mix(base, hot, core), mix(base, hot, core * 0.35), clamp(g * 2.0, 0.0, 1.0));
    let lens = mix(inner, base, clamp(g * 2.0 - 1.0, 0.0, 1.0));
    rgb = mix(rgb, lens, sc_cover(d, px) * a);
    return rgb;
}

fn orb(fc: vec2f) -> vec4f {
    let uv = orb_uv(fc);
    let p = vec2f((uv.x + 1.0) * SC_MID, (1.0 - uv.y) * SC_MID);
    let px = 148.0 / min(u.res.x, u.res.y);
    let coarse = u.small > 0.5;

    // The layout: nine fine cells, or five larger ones when the face is drawn small.
    let n = select(9.0, 5.0, coarse);
    let gap = select(3.2, 7.0, coarse);
    let row_w = (120.0 - gap * (n - 1.0)) / n;
    let row_h = select(20.0, 26.0, coarse);
    let row_r = select(4.0, 6.0, coarse);
    let rows = select(11.0, 5.0, coarse);
    let col_w = select(26.0, 32.0, coarse);
    let col_step = select(35.0, 42.0, coarse);
    let cell_h = select(6.0, 15.0, coarse);
    let pitch = select(8.6, 20.5, coarse);
    let cell_r = select(2.0, 4.0, coarse);
    let mid = (rows - 1.0) * 0.5;

    let mic = clamp(u.input_level, 0.0, 1.0);
    let voice = clamp(u.output_level * P_talk() + u.input_level * P_listen(), 0.0, 1.0);
    // The meter while it speaks, and while the wake word has been heard and the user's turn is opening.
    let morph = clamp(P_meter() + P_armed(), 0.0, 1.0);
    let split = sc_ease(morph / 0.55);
    let spread = sc_ease((morph - 0.4) / 0.6);
    let accent = C_accent();
    let off = mix(C_dark(), accent, 0.14);
    let centre = vec2f(SC_MID);

    // The housing: smoked black glass, a hair of light round its edge and along its top, a deep shade at its foot.
    let v = p.y / 148.0;
    var rgb = mix(
        mix(vec3f(0.0863, 0.0667, 0.0588), vec3f(0.0275, 0.0196, 0.0196), clamp(v / 0.55, 0.0, 1.0)),
        vec3f(0.0431, 0.0314, 0.0314),
        clamp((v - 0.55) / 0.45, 0.0, 1.0)
    );
    let field_t = length((p - centre) / vec2f(177.6, 133.2));
    rgb = mix(rgb, C_field(), 0.7 * (1.0 - clamp(field_t / 0.7, 0.0, 1.0)));
    let foot = sc_box(p + vec2f(0.0, 10.0), centre, centre, 35.52);
    rgb = mix(rgb, vec3f(0.0), 0.55 * (1.0 - sc_blur(foot, 11.0)));
    let brow = sc_box(p - vec2f(0.0, 1.0), centre, centre, 35.52);
    rgb = mix(rgb, vec3f(1.0), 0.09 * sc_cover(-brow, px));
    let stage = sc_box(p, centre, centre, 35.52);
    rgb = mix(rgb, vec3f(1.0), 0.06 * sc_cover(-(stage + 1.0), px));

    // The light the cells throw on the glass behind them.
    var energy = 0.0;
    for (var k = 0; k < 9; k++) {
        if f32(k) < n {
            energy += sc_row(f32(k), n, mic);
        }
    }
    let levels = (sc_level(0, voice) + sc_level(1, voice) + sc_level(2, voice)) / 3.0;
    energy = mix(energy / n, levels, spread);
    let reach = clamp((length(p - centre) - 4.0) / 66.0, 0.0, 1.0);
    rgb = mix(rgb, accent, 0.22 * energy * (1.0 - reach));

    // Two passes, every unlit housing and then every lamp, so cells that overlap while the row folds never put a
    // dark cell over a lit one.
    for (var layer = 0; layer < 2; layer++) {
        if spread < 1.0 {
            for (var k = 0; k < 9; k++) {
                let i = f32(k);
                if i < n {
                    let column = sc_column(i, n);
                    let x0 = SC_MID - 60.0 + row_w * 0.5 + i * (row_w + gap);
                    let c = vec2f(mix(x0, SC_MID + f32(column - 1) * col_step, split), SC_MID);
                    let size = vec2f(mix(row_w, col_w, split), mix(row_h, cell_h, split));
                    let d = sc_box(p, c, size * 0.5, mix(row_r, cell_r, split));
                    if layer == 0 {
                        rgb = sc_dark(rgb, d, px, 1.0 - spread, off);
                    } else {
                        let lit = sc_meter(column, mid, rows, sc_level(column, voice));
                        let b = mix(sc_row(i, n, mic), lit, split);
                        rgb = sc_lamp(rgb, p, c, size, d, px, b, 1.0 - spread, off);
                    }
                }
            }
        }
        if spread > 0.0 {
            for (var column = 0; column < 3; column++) {
                let level = sc_level(column, voice);
                for (var k = 0; k < 11; k++) {
                    let row = f32(k);
                    if row < rows {
                        let c = vec2f(
                            SC_MID + f32(column - 1) * col_step,
                            SC_MID + (row - mid) * pitch * spread
                        );
                        let size = vec2f(col_w, cell_h);
                        let d = sc_box(p, c, size * 0.5, cell_r);
                        if layer == 0 {
                            rgb = sc_dark(rgb, d, px, spread, off);
                        } else {
                            let b = sc_meter(column, row, rows, level);
                            rgb = sc_lamp(rgb, p, c, size, d, px, b, spread, off);
                        }
                    }
                }
            }
        }
    }

    // The glass over the cells: a soft sheen across the top.
    let sheen_t = dot(p - centre, vec2f(0.1392, 0.9903)) / 167.2 + 0.5;
    let sheen = mix(
        mix(0.075, 0.025, clamp(sheen_t / 0.3, 0.0, 1.0)),
        0.0,
        clamp((sheen_t - 0.3) / 0.16, 0.0, 1.0)
    );
    rgb = mix(rgb, vec3f(1.0), sheen);
    // The glass is a slow dark gradient: half a step of fixed grain keeps it from banding.
    rgb += vec3f((hash(fc) - 0.5) / 255.0);
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)), 1.0);
}

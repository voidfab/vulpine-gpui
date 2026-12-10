// The Cast faces' shared half (this repository's): the Glyph's Cast face (`castSigil.ts`, `components/CastUI.tsx`,
// `avatar/faces/castFamily.css`) drawn natively. The page draws it with textmode.js: a 29 x 29 grid of 5-pixel
// character cells on a 148-pixel canvas, each cell one glyph in one colour on the field. Here a pixel finds its cell,
// the engine's rule says which glyph the cell holds and how bright (`ct_mark`, one per engine, in the file joined after
// this one), and the pixel is lit when the glyph's shape covers it.
//
// The glyph shapes are the ones the page's font draws at this size, kept as 8 x 8 bitmaps and read on the same 5 x 5
// pattern of samples (textmode.js 0.18.0's built-in font, MIT, Copyright (c) 2025 humanbydefinition): several are not
// what their code point suggests, so each is named here by what it draws.
//
// The page keeps a little memory (levels eased per frame, a ring of the voice's recent history); here everything is
// worked out from the frame's clocks and the eased state weights, the voice's history as a wave travelling outward.

const CT_TAU: f32 = 6.2831853;
// The disc's radius in cells (the page's `max(5, 14 - 1.4)`).
const CT_R: f32 = 12.6;

// The glyphs, by what they draw.
const CT_NONE: i32 = -1;
const CT_DOT: i32 = 0;
const CT_TICK: i32 = 1;
const CT_COLON: i32 = 2;
const CT_TICKS: i32 = 3;
const CT_SQUARE: i32 = 4;
const CT_PLUS: i32 = 5;
const CT_CROSS: i32 = 6;
const CT_HATCH: i32 = 7;
const CT_CHECKER: i32 = 8;
const CT_STAR: i32 = 9;
const CT_BOX: i32 = 10;
const CT_RING: i32 = 11;
const CT_DISC: i32 = 12;
const CT_BAR: i32 = 13;
const CT_RISE: i32 = 14;
const CT_FALL: i32 = 15;
const CT_FLAT: i32 = 16;
const CT_DASH: i32 = 17;

// Each glyph's 8 x 8 bitmap: rows 0..3 in x, rows 4..7 in y, a row a byte, its left pixel the high bit.
const CT_FONT: array<vec2u, 18> = array<vec2u, 18>(
    vec2u(0x00000000u, 0x00303000u),
    vec2u(0x18181800u, 0x00000000u),
    vec2u(0x00303000u, 0x30300000u),
    vec2u(0x36363600u, 0x00000000u),
    vec2u(0x00000000u, 0xF0F0F0F0u),
    vec2u(0x0000183Cu, 0x3C180000u),
    vec2u(0x66663C18u, 0x3C666600u),
    vec2u(0x11224488u, 0x11224488u),
    vec2u(0xCCCC3333u, 0xCCCC3333u),
    vec2u(0x081C7F3Eu, 0x1C360000u),
    vec2u(0x00367F36u, 0x367F3600u),
    vec2u(0x3C7EE7C3u, 0xC3E77E3Cu),
    vec2u(0x3C7EFFFFu, 0xFFFF7E3Cu),
    vec2u(0x18181818u, 0x18181800u),
    vec2u(0x0003060Cu, 0x18306000u),
    vec2u(0x00603018u, 0x0C060300u),
    vec2u(0xFF00FF00u, 0xFF00FF00u),
    vec2u(0x00007E00u, 0x7E000000u),
);

// A cell's mark: its glyph (`CT_NONE` for an empty cell) and its brightness.
struct CtMark {
    glyph: i32,
    b: f32,
}

fn ct_none() -> CtMark {
    return CtMark(CT_NONE, 0.0);
}

// Whether `glyph` covers the sub-cell (`kx`, `ky`), each 0..4: the page's 5-pixel cell samples the bitmap's columns
// 0, 2, 4, 5, 7 and rows 0, 2, 3, 5, 7.
fn ct_ink(glyph: i32, kx: i32, ky: i32) -> bool {
    if glyph < 0 || glyph > 17 {
        return false;
    }
    var font = CT_FONT;
    let rows = font[glyph];
    var cols = array<u32, 5>(0u, 2u, 4u, 5u, 7u);
    var lines = array<u32, 5>(0u, 2u, 3u, 5u, 7u);
    let col = cols[clamp(kx, 0, 4)];
    let line = lines[clamp(ky, 0, 4)];
    let word = select(rows.y, rows.x, line < 4u);
    let byte = (word >> (8u * (3u - (line % 4u)))) & 0xFFu;
    return ((byte >> (7u - col)) & 1u) == 1u;
}

// The page's `hash01`: a stable hash of three integers to 0..1.
fn ct_hash(a: i32, b: i32, c: i32) -> f32 {
    var h = (bitcast<u32>(a) * 0x27d4eb2du) ^ (bitcast<u32>(b) * 0x165667b1u) ^ (bitcast<u32>(c) * 0x9e3779b1u);
    h = (h ^ (h >> 15u)) * 0x85ebca6bu;
    h = (h ^ (h >> 13u)) * 0xc2b2ae35u;
    h = h ^ (h >> 16u);
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

// The state weights (they sum to 1): idle, listening, armed, thinking, speaking.
struct CtWeights {
    idle: f32,
    listening: f32,
    armed: f32,
    thinking: f32,
    speaking: f32,
}

fn ct_weights() -> CtWeights {
    let armed = clamp(P_armed(), 0.0, 1.0) * clamp(P_listen(), 0.0, 1.0);
    let listening = clamp(P_listen(), 0.0, 1.0) - armed;
    let thinking = clamp(P_think(), 0.0, 1.0);
    let speaking = clamp(P_talk(), 0.0, 1.0);
    let idle = clamp(1.0 - listening - armed - thinking - speaking, 0.0, 1.0);
    return CtWeights(idle, listening, armed, thinking, speaking);
}

// The state a cell at radius `r` wears its alphabet from, 0 idle to 4 speaking: the heaviest state, or while it is
// still taking over the one it is taking over from, the new alphabet spreading out from the centre (the page's
// alphabet-change wave).
fn ct_phase(r: f32) -> i32 {
    let w = ct_weights();
    var all = array<f32, 5>(w.idle, w.listening, w.armed, w.thinking, w.speaking);
    var first = 0;
    var second = 0;
    var top = -1.0;
    var next = -1.0;
    for (var i = 0; i < 5; i++) {
        if all[i] > top {
            next = top;
            second = first;
            top = all[i];
            first = i;
        } else if all[i] > next {
            next = all[i];
            second = i;
        }
    }
    let wave = (CT_R + 1.0) * clamp((top - 0.5) / 0.4, 0.0, 1.0);
    if r <= wave || next < 0.02 {
        return first;
    }
    return second;
}

// The sketch's clock in seconds (2.4 under Reduce Motion, the page's still).
fn ct_sec() -> f32 {
    return mix(P_tick(), 2.4, u.still);
}

// The figure's turn in radians (0.6 under Reduce Motion).
fn ct_turn() -> f32 {
    return mix(P_spin(), 0.6, u.still);
}

// The user's level while it listens (the page's still pose under Reduce Motion).
fn ct_mic() -> f32 {
    let heard = clamp(P_listen(), 0.0, 1.0);
    return mix(clamp(u.input_level, 0.0, 1.0), 0.45, u.still) * heard;
}

// The agent's level while it speaks.
fn ct_voice() -> f32 {
    return mix(clamp(u.output_level, 0.0, 1.0), 0.6, u.still) * clamp(P_talk(), 0.0, 1.0);
}

// The voice as it was `frames` ago, so a rule that reads it by distance sends speech outward as a wave.
fn ct_echo(frames: f32) -> f32 {
    let d = clamp(frames, 0.0, 62.0);
    if u.still > 0.5 {
        return 0.45 + 0.4 * cos(0.55 * d);
    }
    // A quiet line still carries: while it speaks the wave never falls quite still, so speaking reads apart from
    // listening before the first word.
    let v = max(clamp(u.output_level, 0.0, 1.0), 0.2) * clamp(P_talk(), 0.0, 1.0);
    return clamp(v * (1.0 + 0.6 * sin(CT_TAU * 2.5 * (P_tick() - d / 30.0))), 0.0, 1.0);
}

// A stroke lying along the ring through the cell (the tangent).
fn ct_tangent(x: f32, y: f32) -> i32 {
    let q = i32(gmod(floor(atan2(y, x) / 3.14159265 * 4.0 + 0.5), 4.0));
    if q == 0 {
        return CT_BAR;
    }
    if q == 1 {
        return CT_RISE;
    }
    if q == 2 {
        return CT_FLAT;
    }
    return CT_FALL;
}

// A stroke lying along the direction (`dx`, `dy`).
fn ct_along(dx: f32, dy: f32) -> i32 {
    let q = i32(gmod(floor(atan2(dy, dx) / 3.14159265 * 4.0 + 0.5), 4.0));
    if q == 0 {
        return CT_DASH;
    }
    if q == 1 {
        return CT_FALL;
    }
    if q == 2 {
        return CT_BAR;
    }
    return CT_RISE;
}

// The cell's angle plus `turn`, as a share of a whole turn.
fn ct_turned(x: f32, y: f32, turn: f32) -> f32 {
    return fract((atan2(y, x) + turn) / CT_TAU);
}

// The distance round the circle between two shares of a turn (at most half).
fn ct_gap(a: f32, b: f32) -> f32 {
    let d = fract(abs(a - b));
    return min(d, 1.0 - d);
}

// One glyph of three, four or five by weight, light to heavy.
fn ct_pick3(a: i32, b: i32, c: i32, weight: f32) -> i32 {
    let i = min(2, i32(floor(clamp(weight, 0.0, 1.0) * 3.0)));
    return select(select(c, b, i == 1), a, i == 0);
}

fn ct_pick4(a: i32, b: i32, c: i32, d: i32, weight: f32) -> i32 {
    let i = min(3, i32(floor(clamp(weight, 0.0, 1.0) * 4.0)));
    return select(select(select(d, c, i == 2), b, i == 1), a, i == 0);
}

fn ct_pick5(a: i32, b: i32, c: i32, d: i32, e: i32, weight: f32) -> i32 {
    let i = min(4, i32(floor(clamp(weight, 0.0, 1.0) * 5.0)));
    return select(select(select(select(e, d, i == 3), c, i == 2), b, i == 1), a, i == 0);
}

// The brightness ramp, the only colour rule: the field warming through the ember to the ink, white-hot at the top.
fn ct_glow(b: f32) -> vec3f {
    let warm = mix(C_field(), C_ember(), clamp(2.4 * b, 0.0, 1.0));
    let lit = mix(warm, C_ink(), clamp((b - 0.18) / 0.72, 0.0, 1.0));
    return mix(lit, C_hot(), clamp((b - 0.92) * 1.6, 0.0, 1.0));
}

// The centre cell and the four cells round it, for an engine with a heart: the centre's glyph says the state.
fn ct_heart(x: f32, y: f32, level: f32) -> CtMark {
    let w = ct_weights();
    if x == 0.0 && y == 0.0 {
        let phase = ct_phase(0.0);
        var glyph = CT_SQUARE;
        if phase == 1 || phase == 4 {
            glyph = CT_DISC;
        } else if phase == 2 {
            glyph = CT_RING;
        } else if phase == 3 {
            glyph = select(CT_CROSS, CT_PLUS, sin(1.3 * 3.14159265 * ct_turn()) >= 0.0);
        }
        return CtMark(glyph, level);
    }
    if abs(x) + abs(y) == 1.0 && w.idle < 0.5 {
        return CtMark(CT_DOT, 0.4 * level);
    }
    return ct_none();
}

fn orb(fc: vec2f) -> vec4f {
    let uv = orb_uv(fc);
    // The page's 148-pixel button (y down).
    let p = vec2f((uv.x + 1.0) * 74.0, (1.0 - uv.y) * 74.0);
    let from_centre = length(p - vec2f(74.0));
    var rgb = C_field();

    // The well: the canvas, its 148 pixels shown in the well's 142.
    if from_centre < 71.0 {
        let canvas = (p - vec2f(3.0)) * (148.0 / 142.0);
        let grid = (canvas - vec2f(1.0)) / 5.0;
        let cell = floor(grid);
        if cell.x >= 0.0 && cell.y >= 0.0 && cell.x < 29.0 && cell.y < 29.0 {
            let x = cell.x - 14.0;
            let y = cell.y - 14.0;
            let mark = ct_mark(x, y);
            let sub = vec2i(floor(fract(grid) * 5.0));
            if ct_ink(mark.glyph, sub.x, sub.y) {
                // At rest the glyphs breathe on the face's stepped clock.
                rgb = ct_glow(mark.b * (1.0 + 0.12 * P_kick() + 0.45 * P_breath()));
            }
        }
    }

    // The bezel's rim: a thin ring with a lit arc that travels round it.
    let around = fract(atan2(p.x - 74.0, 74.0 - p.y) / CT_TAU - P_rim() * (1.0 - u.still));
    let deg = around * 360.0;
    let lit = clamp(deg / 26.0, 0.0, 1.0) * 0.7
        + clamp((deg - 26.0) / 18.0, 0.0, 1.0) * 0.3
        - clamp((deg - 44.0) / 26.0, 0.0, 1.0);
    let rim = mix(vec3f(0.4235, 0.3451, 0.2431), vec3f(0.7255, 0.6078, 0.4353), clamp(lit, 0.0, 1.0));
    let on_rim = clamp((from_centre - 72.0) / 0.5, 0.0, 1.0);
    rgb = mix(rgb, rim, on_rim * clamp(P_ring() * (1.0 + 0.5 * P_breath()), 0.0, 1.0));
    return vec4f(clamp(rgb, vec3f(0.0), vec3f(1.0)), 1.0);
}

// ASCII (this repository's): the fox in a terminal's character cells, a Cast face. The table joined before this
// text (ascii_grid.wgsl, written from src/faces/ascii_grid.rs) holds the fox cell by cell: each cell's light awake, its
// place in the eyes-first reveal, its role (head, ear, muzzle, silhouette, the forehead's line, an eye, the nose, the
// mouth) and its stroke; and the 5 x 7 dot font the characters are drawn in. Here a pixel finds its cell, the state
// says how bright the cell is and which character it wears, and the pixel is lit when the character's dot covers it.
//
// The reveal is vulpine-gpui-motion's cellfx (`as_alpha` is `cellfx::alpha`): `wake` is the progress, the eyes are the lead
// (lit whole before any other cell begins) and the rest come in rings out from between them, a front of light crossing
// each cell as it turns. The eyes-first idea is arakun's (AGPL-3.0): technique only, re-derived; none of its code,
// glyph tables or numbers.

const AS_TAU: f32 = 6.2831853;

const AS_EMPTY: u32 = 0u;
const AS_HEAD: u32 = 1u;
const AS_EAR: u32 = 2u;
const AS_MUZZLE: u32 = 3u;
const AS_EDGE: u32 = 4u;
const AS_LINE: u32 = 5u;
const AS_EYE: u32 = 6u;
const AS_NOSE: u32 = 7u;
const AS_MOUTH: u32 = 8u;

struct AsCell {
    lum: f32,
    place: f32,
    role: u32,
    hint: u32,
    // An eye cell's column from its eye's middle, in quarter cells.
    aux: f32,
}

fn as_cell(x: i32, y: i32) -> AsCell {
    var row = as_row(y);
    let d = row[clamp(x, 0, i32(AS_COLS) - 1)];
    return AsCell(
        f32(d & 0xffu) / 255.0,
        f32((d >> 8u) & 0xffu) / 255.0,
        (d >> 16u) & 0xfu,
        (d >> 20u) & 0xfu,
        f32((d >> 24u) & 0xffu) - 128.0,
    );
}

// cellfx's alpha: off until the front reaches the cell's place, a smooth step through the band, on after.
fn as_alpha(place: f32, t: f32, band: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let v = clamp((t * (1.0 + band) - place) / band, 0.0, 1.0);
    return v * v * (3.0 - 2.0 * v);
}

// Whether `glyph` lights its dot (`kx` 0..4 across, `ky` 0..6 down).
fn as_ink(glyph: i32, kx: i32, ky: i32) -> bool {
    if glyph < 0 || glyph >= AS_GLYPHS || kx < 0 || kx > 4 || ky < 0 || ky > 6 {
        return false;
    }
    var font = AS_FONT;
    let rows = font[glyph];
    let word = select(rows.y, rows.x, ky < 4);
    let byte = (word >> (8u * (3u - u32(ky % 4)))) & 0xffu;
    return ((byte >> u32(4 - kx)) & 1u) == 1u;
}

fn as_hash(k: f32) -> f32 {
    var h = bitcast<u32>(i32(k)) * 0x9e3779b1u;
    h = (h ^ (h >> 15u)) * 0x85ebca6bu;
    h = h ^ (h >> 13u);
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

// The state weights: idle, heard (listening, armed with it), armed, thinking, speaking.
struct AsWeights {
    idle: f32,
    heard: f32,
    armed: f32,
    thinking: f32,
    speaking: f32,
}

fn as_weights() -> AsWeights {
    let heard = clamp(P_listen(), 0.0, 1.0);
    let armed = clamp(P_armed(), 0.0, 1.0) * heard;
    let thinking = clamp(P_think(), 0.0, 1.0);
    let speaking = clamp(P_talk(), 0.0, 1.0);
    let idle = clamp(1.0 - heard - thinking - speaking, 0.0, 1.0);
    return AsWeights(idle, heard, armed, thinking, speaking);
}

// The user's level while it listens and the agent's while it speaks (each state's still pose under Reduce Motion).
fn as_mic() -> f32 {
    return mix(clamp(u.input_level, 0.0, 1.0), 0.45, u.still) * clamp(P_listen(), 0.0, 1.0);
}

fn as_voice() -> f32 {
    return mix(clamp(u.output_level, 0.0, 1.0), 0.6, u.still) * clamp(P_talk(), 0.0, 1.0);
}

// 1 while a blink shuts the eyes: one every 4.3 s of the face's clock, at a moment the hash picks, for 0.14 s (never
// while it wakes: the eyes open first and stay open).
fn as_blink() -> f32 {
    if u.still > 0.5 {
        return 0.0;
    }
    let t = P_tick();
    let k = floor(t / 4.3);
    let at = t - 4.3 * k - (0.6 + 2.8 * as_hash(k + 17.0));
    return select(0.0, 1.0, at >= 0.0 && at < 0.14);
}

// The coat's blues by light: the shadow, the coat, the ears' cyan, the muzzle's ice.
fn as_blue(s: f32) -> vec3f {
    let low = mix(C_field(), C_deep(), clamp(s / 0.3, 0.0, 1.0));
    let mid = mix(low, C_body(), clamp((s - 0.3) / 0.3, 0.0, 1.0));
    let high = mix(mid, C_cyan(), clamp((s - 0.6) / 0.25, 0.0, 1.0));
    return mix(high, C_ice(), clamp((s - 0.85) / 0.15, 0.0, 1.0));
}

fn orb(fc: vec2f) -> vec4f {
    let uv = orb_uv(fc);
    // The screen's square, 0..1 with y down.
    let p = vec2f((uv.x + 1.0) * 0.5, (1.0 - uv.y) * 0.5);
    let g = p * vec2f(AS_COLS, AS_ROWS);
    let cell = floor(g);
    let sub = g - cell;
    let cx = i32(cell.x);
    let cy = i32(cell.y);

    // The screen: the ink, darker toward its corners, with a CRT's faint rows.
    let vignette = 1.0 - 0.3 * dot(uv * 0.75, uv * 0.75);
    let rows = select(1.0, 0.86 + 0.14 * step(0.5, fract(fc.y * 0.5)), u.small < 0.5);
    var rgb = C_field() * vignette;
    if cx < 0 || cy < 0 || cx >= i32(AS_COLS) || cy >= i32(AS_ROWS) {
        return vec4f(rgb, 1.0);
    }
    let c = as_cell(cx, cy);
    if c.role == AS_EMPTY {
        return vec4f(rgb * rows, 1.0);
    }

    let w = as_weights();
    let wake = clamp(P_wake(), 0.0, 1.0);
    var a = as_alpha(c.place, wake, AS_BAND);
    if u.still > 0.5 {
        // Reduce Motion: no reveal travel, the face lit or asleep at once.
        a = step(0.5, wake);
    }
    let front = select(4.0 * a * (1.0 - a) * clamp(P_front(), 0.0, 1.0), 0.0, u.still > 0.5);
    let mic = as_mic();
    let voice = as_voice();
    let tick = P_tick();

    // The cell's light awake.
    var b = c.lum;
    if c.role == AS_EAR || c.role == AS_EDGE {
        b += w.heard * (0.06 + 0.34 * mic);
    }
    b *= 1.0 + 0.1 * w.armed + 0.16 * voice + 0.12 * clamp(P_kick(), 0.0, 1.0);
    // Thinking: a scan line sweeps the rows.
    let scan = fract(P_scan()) * (AS_ROWS + 6.0) - 3.0;
    let near = clamp(1.0 - abs(cell.y + 0.5 - scan) / 1.6, 0.0, 1.0) * w.thinking;
    b += 0.32 * near;
    if c.role == AS_LINE {
        // Speaking: a pulse runs down the circuit line with the voice.
        let pulse = 0.5 + 0.5 * sin(AS_TAU * (0.9 * tick - 0.16 * cell.y));
        b = 0.6 + 0.25 * w.heard + 0.4 * w.speaking * pulse * (0.4 + voice);
    }
    // Asleep: a dim silhouette, the line and the shut eyes faint. At rest it breathes on the face's stepped clock
    // (`breath` 0..1, one step a second): the coat swells in light, most between the eyes, and the ears lift at the top
    // of a breath.
    let outline = c.role == AS_EDGE || c.role == AS_LINE || c.role == AS_EYE;
    let breath = clamp(P_breath(), 0.0, 1.0);
    let swell = breath * clamp(1.0 - 1.2 * c.place, 0.4, 1.0) + select(0.0, 0.8 * breath, c.role == AS_EAR);
    let asleep = c.lum * select(0.14, 0.3, outline) * (1.0 + 1.1 * swell);
    var shown = max(mix(asleep, clamp(b, 0.0, 1.0), a), 0.9 * front);
    // A peek, the left eye opening for one step while it sleeps.
    let peeking = P_peek() > 0.5 && a < 0.5 && c.role == AS_EYE && cx < i32(AS_COLS) / 2;
    if peeking {
        shown = max(shown, 0.62);
    }

    // The character.
    var ramp = AS_RAMP;
    var strokes = AS_STROKES;
    var glyph = ramp[clamp(i32(round(clamp(shown, 0.0, 1.0) * 8.0)), 0, 8)];
    if (c.role == AS_EDGE && shown > 0.2) || (c.role == AS_LINE && shown > 0.16) {
        glyph = strokes[min(c.hint, 4u)];
    }
    let glance = sin(1.7 * tick) * w.thinking;
    if c.role == AS_EYE {
        if a < 0.5 {
            glyph = select(AS_G_LOW, AS_G_LOW_O, peeking);
        } else if as_blink() > 0.5 && wake > 0.98 {
            glyph = AS_G_DASH;
        } else if w.speaking > 0.5 && voice > 0.8 {
            glyph = AS_G_CARET;
        } else if abs(c.aux / 4.0 - 1.6 * glance) < 0.55 {
            glyph = AS_G_AT;
        } else {
            glyph = select(AS_G_LOW_O, AS_G_O, w.armed > 0.5);
        }
    }
    if c.role == AS_NOSE {
        glyph = select(AS_G_SLASH, AS_G_BACKSLASH, c.hint == 0u);
    }
    if c.role == AS_MOUTH {
        let open = voice * a;
        glyph = select(select(AS_G_LOW, AS_G_LOW_O, open > 0.18), AS_G_O, open > 0.5);
    }

    // The colour: the coat in the blues, the ears toward cyan, the muzzle toward ice, the eyes and the line orange.
    var col = as_blue(shown);
    if c.role == AS_EAR {
        col = mix(col, C_cyan() * (0.5 + 0.5 * shown), 0.45);
    } else if c.role == AS_MUZZLE || c.role == AS_NOSE || c.role == AS_MOUTH {
        col = mix(col, C_ice() * (0.45 + 0.55 * shown), 0.5);
    }
    if c.role == AS_EYE || c.role == AS_LINE {
        col = C_accent() * (0.35 + 0.75 * shown);
    } else {
        let opal = clamp(P_opal(), 0.0, 1.0);
        if opal > 0.0 {
            let around = 0.06 + 0.86 * c.place + 0.04 * tick * (1.0 - w.idle);
            let o = opal_spectrum(opal_ramp(0, OPAL_VULPINE), around, 0.0, 1.0, 0.0) * (0.3 + 0.8 * shown);
            col = mix(col, o, opal);
        }
    }
    // The front of light burns toward ice as it crosses.
    col = mix(col, C_ice() * 1.15, clamp(0.7 * front, 0.0, 1.0));

    // A cell is 6 dots across and 9 down: the glyph's 5 x 7 in the middle. Dots are round once they are big enough to
    // show it.
    let k = vec2i(floor(sub * vec2f(6.0, 9.0) - vec2f(0.5, 1.0)));
    var lit = as_ink(glyph, k.x, k.y);
    let pitch = min(u.res.x, u.res.y) / (AS_COLS * 6.0);
    if lit && pitch >= 3.0 {
        let dot = fract(sub * vec2f(6.0, 9.0) - vec2f(0.5, 1.0)) - vec2f(0.5);
        lit = length(dot * vec2f(1.0, 9.0 / 12.0)) < 0.48;
    }
    // The phosphor's glow under the cell, the dots full.
    rgb += col * (0.1 * shown) * clamp(1.0 - length((sub - vec2f(0.5)) * vec2f(1.0, 0.5)) * 1.6, 0.0, 1.0);
    if lit {
        rgb = max(rgb, col);
    }
    return vec4f(clamp(rgb * rows, vec3f(0.0), vec3f(1.0)), 1.0);
}

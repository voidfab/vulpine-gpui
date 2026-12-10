// Spectrogram (this repository's): a scrolling band across the orb, the scenes' spectrogram strip
// (libs/gpui/gpui-scene3d-scenes/src/spectro.rs: Welch columns and an equal-step OKLab palette) re-derived as one
// fragment. Time runs left to right, the newest column at the right edge, frequency runs up on a log scale (80 Hz to 5
// kHz).
//
// - What it draws: the face keeps the last two seconds of the voice (`crate::trail::Strip`, pinned as col0..col31, two
//   params to a column, and `slide`, how far the next column has come, so the band glides). A column is 16 log-spaced
//   band energies, 3 bits each: the played reply's real spectrum (`crate::bands`, an FFT of the audio as it plays). A
//   host with no band tap still gets a column, the voice's level and pitch painted as a voiced spectrum by the face
//   (`bands::voiced`); the fragment cannot tell the two apart. Rows are the log-frequency axis, 80 Hz to 5 kHz, the
//   bands spanning it evenly.
// - The palette is the strip's equal-step idea in a small form: lightness rises monotonically with level from the
//   plate colour through the tint to near white, so loudness reads the same in greyscale.
// - SILENCE is an empty band: a dark plate with faint frequency rules. Under Reduce Motion (`u.still`) the same empty
//   band with one calm sample of a voice drawn still.
// - The column count is a quantizer (16 across) and never moves between presets; the slide makes it glide. Premultiplied
//   output; the plate is opaque, the band over it.

const SG_COLS: f32 = 16.0;
const SG_ROWS: f32 = 40.0;
const SG_BANDS: f32 = 16.0;

// The packed word of column `c`'s half `h` (0 the lower eight bands, 1 the upper eight): 3 bits a band.
fn sg_word(i: u32) -> f32 {
    switch i {
        case 0u: { return P_col0(); }
        case 1u: { return P_col1(); }
        case 2u: { return P_col2(); }
        case 3u: { return P_col3(); }
        case 4u: { return P_col4(); }
        case 5u: { return P_col5(); }
        case 6u: { return P_col6(); }
        case 7u: { return P_col7(); }
        case 8u: { return P_col8(); }
        case 9u: { return P_col9(); }
        case 10u: { return P_col10(); }
        case 11u: { return P_col11(); }
        case 12u: { return P_col12(); }
        case 13u: { return P_col13(); }
        case 14u: { return P_col14(); }
        case 15u: { return P_col15(); }
        case 16u: { return P_col16(); }
        case 17u: { return P_col17(); }
        case 18u: { return P_col18(); }
        case 19u: { return P_col19(); }
        case 20u: { return P_col20(); }
        case 21u: { return P_col21(); }
        case 22u: { return P_col22(); }
        case 23u: { return P_col23(); }
        case 24u: { return P_col24(); }
        case 25u: { return P_col25(); }
        case 26u: { return P_col26(); }
        case 27u: { return P_col27(); }
        case 28u: { return P_col28(); }
        case 29u: { return P_col29(); }
        case 30u: { return P_col30(); }
        default: { return P_col31(); }
    }
}

// Band `b` (0 lowest .. 15 highest) of column `c` (0 oldest .. 15 newest), 0..1.
fn sg_band(c: i32, b: i32) -> f32 {
    if c < 0 || c > 15 || b < 0 || b > 15 {
        return 0.0;
    }
    let w = u32(max(sg_word(u32(c) * 2u + u32(b >> 3)), 0.0));
    return f32((w >> (3u * u32(b & 7))) & 7u) / 7.0;
}

// The loudness of column `c` at `y`, 0..1 up the log-frequency axis (the bands span it evenly): the two nearest bands
// mixed, so a tone reads as a soft ridge instead of a block.
fn sg_spectrum(c: i32, y: f32) -> f32 {
    let f = y * SG_BANDS - 0.5;
    let b = i32(floor(f));
    return mix(sg_band(c, b), sg_band(c, b + 1), f - floor(f));
}

// The still sample's spectrum: a voice at about 220 Hz, harmonics at k times it falling away.
fn calm(y: f32) -> f32 {
    let lnf = y * 4.1351666;
    let lnf0 = log(220.0 / 80.0);
    var s = 0.0;
    for (var k = 1; k <= 14; k++) {
        let d = (lnf - (lnf0 + log(f32(k)))) / 0.15;
        s += exp(-d * d) * pow(0.8, f32(k - 1));
    }
    return clamp(s, 0.0, 1.0) * 0.7;
}

fn orb(fc: vec2f) -> vec4f {
    let m_side = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let pixel_uv = 2.0 / m_side;
    let motion = 1.0 - u.still;
    let rad = P_radius();
    let level = clamp(
        (u.input_level * P_listen() + u.output_level * (P_talk() + 0.5 * P_think())) * motion
            + 0.5 * P_kick() * motion,
        0.0,
        1.0
    );

    let d = length(uv);
    let disc = 1.0 - sstep(rad - pixel_uv, rad + pixel_uv, d);
    let rim = sstep(rad - 5.0 * pixel_uv, rad - pixel_uv, d) * disc;
    var col = C_deep() * 0.55 * disc;
    col += C_tint() * (0.14 * rim + 0.07 * level * rim);

    // the band: the plate's width, 0.8 of its radius tall, centred; rows and columns are cells of a small grid
    let half_h = 0.4 * rad;
    let bx = clamp(uv.x / (2.0 * rad) + 0.5, 0.0, 0.9999);
    let by = clamp(uv.y / (2.0 * half_h) + 0.5, 0.0, 0.9999);
    let inband = step(abs(uv.y), half_h) * disc;
    // the slide is how far the next column has come: the band shifts left by that fraction of a column
    let p = bx * SG_COLS + P_slide();
    let j = i32(floor(p));
    let row = floor(by * SG_ROWS);
    let y = (row + 0.5) / SG_ROWS;
    // two neighbouring columns, mixed over a fifth of a cell so the edge of a column is not a hard step
    let t = clamp((fract(p) - 0.8) / 0.2, 0.0, 1.0);
    var s = mix(sg_spectrum(j, y), sg_spectrum(j + 1, y), t);
    // Listening in a quiet room the band shows the room, a faint hiss heaviest in the low rows that drifts through the
    // band on the ambient clock (value noise eased between columns, so it glides and never pulses). A voice draws over
    // it; idle, the other states and Reduce Motion draw what they drew. The patches are half a column of the voice's
    // strip wide and about five rows tall, value noise eased both ways.
    let rx = bx * SG_COLS * 0.5 + u.time * 3.0;
    let ry = row / 5.0;
    let ex = fract(rx) * fract(rx) * (3.0 - 2.0 * fract(rx));
    let ey = fract(ry) * fract(ry) * (3.0 - 2.0 * fract(ry));
    let h0 = mix(hash(vec2f(floor(rx), floor(ry))), hash(vec2f(floor(rx) + 1.0, floor(ry))), ex);
    let h1 = mix(hash(vec2f(floor(rx), floor(ry) + 1.0)), hash(vec2f(floor(rx) + 1.0, floor(ry) + 1.0)), ex);
    let hiss = mix(h0, h1, ey);
    s = max(s, hiss * (0.1 + 0.3 * exp(-2.5 * y)) * P_listen() * motion);
    // reduced motion: one calm voiced sample in the middle (a pitch near 0.35 and its overtones), the same every frame
    if u.still > 0.5 {
        s = calm(y) * exp(-pow((bx - 0.5) / 0.22, 2.0));
    }
    // equal-step ramp: monotone lightness, plate -> tint -> near white
    let k = clamp(s * 1.5, 0.0, 1.0);
    let ramp = mix(C_deep() * 0.9, C_tint(), sqrt(k)) + vec3f(1.0) * (0.35 * k * k * k);
    // faint frequency rules, never over a lit cell
    let grid = 0.05 * (1.0 - step(0.5, k)) * step(fract(by * 8.0), 0.07);
    let cell = mix(C_deep() * 0.3, ramp, k) + C_tint() * grid;
    col = mix(col, cell, inband);
    // a hairline frame about the band
    let frame_t = 1.0 - sstep(0.0, 1.5 * pixel_uv, abs(abs(uv.y) - half_h));
    col += C_tint() * (0.25 * frame_t * disc);
    return vec4f(clamp(col, vec3f(0.0), vec3f(1.0)), disc);
}

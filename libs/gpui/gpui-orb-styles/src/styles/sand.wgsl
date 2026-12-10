// Sand (this repository's): Chladni sand on a round plate, the scenes' compute look
// (libs/gpui/gpui-scene3d-scenes/src/chladni.rs) re-derived as one fragment so it joins the registry. The plate's
// standing wave is w = sum A cos(m pi x) cos(n pi y) (a free plate's modes, so no edge is a nodal line) over the modes
// nearest the drive; sand gathers where w is near zero (the nodal lines). The grain dynamics follow cymatrox's idea
// (Yaogo Gerard, MIT: the force toward the nodal lines of the plate's field); here the sand is drawn analytically, a
// grain's home cell lit when |w| there is small, so there is no buffer and no compute pass.
//
// - PITCH picks the figure: `pitch` (0..1, log-spaced 80 Hz to 2.4 kHz, written by the face from the played reply's
//   pitch, `OrbFace::set_pitch`) sets the mode radius 2..10; the modes within 0.7 of it are summed, weighted by a
//   Gaussian of the distance, so the figure glides when the pitch does.
// - LEVEL drives the dance: the voice's level (the user's while listening, the agent's while speaking) widens the band
//   the sand sits in, lifts each grain off its home on its own smooth orbit (the `dance` clock), and brightens it; each
//   onset (`kick`, pinned by the face) throws it a little more.
// - SILENCE settles it: at level 0 the band is tight, the orbits have zero radius, so the sand holds the lines and the
//   picture does not depend on any clock. Under Reduce Motion (`u.still`) the face is that settled figure.
// - Clocks enter only as additive phase inside sin/cos. A grain count that quantizes never moves between presets; drawn
//   small it is made coarser so a cell is never under two pixels and a fifth.
// - Premultiplied output; the plate is opaque, the sand over it.

const SD_PI: f32 = 3.14159265;
const SD_TAU: f32 = 6.2831853;
// The modes' radius range (sqrt(m^2 + n^2)) the pitch scale maps to: the scenes' MODE_RANGE.
const SD_R_LO: f32 = 2.0;
const SD_R_HI: f32 = 10.0;

// The plate's field at a point of the unit square (0..1 each way), the modes nearest radius `r` summed. Each mode
// pair (m, n) and its mirror (n, m) appear because m runs over every number; for each m only the three n nearest
// sqrt(r^2 - m^2) count (every other term weighs under 2%).
fn sd_plate(q: vec2f, r: f32) -> f32 {
    var w = 0.0;
    var norm = 0.0;
    for (var mi = 1; mi <= 11; mi++) {
        let m = f32(mi);
        let n0 = sqrt(max(r * r - m * m, 0.0));
        let nc = max(floor(n0 + 0.5), 1.0);
        let sx = cos(m * SD_PI * q.x);
        for (var k = -1; k <= 1; k++) {
            let n = max(nc + f32(k), 1.0);
            let d = (sqrt(m * m + n * n) - r) / 0.7;
            let wt = exp(-d * d);
            w += wt * sx * cos(n * SD_PI * q.y);
            norm += wt;
        }
    }
    return w / max(norm, 0.05);
}

fn orb(fc: vec2f) -> vec4f {
    let m_side = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let pixel_uv = 2.0 / m_side;
    let motion = 1.0 - u.still;
    let radius = P_radius();
    let level = clamp(
        (u.input_level * P_listen() + u.output_level * (P_talk() + 0.5 * P_think())) * motion
            + 0.5 * P_kick() * motion,
        0.0,
        1.0
    );

    // The plate: a round dark glass with a lit rim.
    let dist = length(uv);
    let disc = 1.0 - sstep(radius - pixel_uv, radius + pixel_uv, dist);
    let rim = sstep(radius - 4.0 * pixel_uv, radius - pixel_uv, dist) * disc;
    var col = C_deep() * 0.6 * disc + C_tint() * (0.22 * rim);

    // The sand: grains on a grid of cells over the plate's bounding square (a cell is never under two pixels and a fifth).
    var cell = 2.0 * radius / P_grains();
    cell = max(cell, 2.2 * pixel_uv);
    // Listening in a quiet room the plate's standing wave drifts slowly across it on a closed path (the dance clock,
    // about fifteen seconds a round), so the sand's lines travel and re-form grain by grain, and the grains shiver on
    // them: waiting is not a still picture. The figure keeps its modes (a walk of the mode radius re-formed the whole
    // figure in jumps), so the sand's light as a whole holds level. Weighted by the listening state: thinking and
    // speaking still settle in silence, and idle and Reduce Motion draw the figure they drew.
    let wander = P_listen() * motion;
    let r_mode = SD_R_LO + (SD_R_HI - SD_R_LO) * clamp(P_pitch(), 0.0, 1.0);
    let sway = SD_TAU * P_dance() * 0.17;
    let drift = wander * 0.2 * vec2f(sin(sway), sin(0.71 * sway + 1.3));
    let band = P_spread() * (0.55 + 1.1 * level);
    let reach = cell * 0.95 * max(level * level, 0.3 * wander);
    let dot_px = max(cell / pixel_uv * 0.3, 0.7);
    let home = floor(uv / cell);
    var sand = 0.0;
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let id = home + vec2f(f32(i), f32(j));
            let h = hash22(id + vec2f(3.1, 7.7));
            let g = (id + 0.15 + 0.7 * h) * cell;
            // the grain is sand here when the plate's field is near zero at its home
            let q = g / (2.0 * radius) + 0.5;
            let inside = step(abs(q.x - 0.5), 0.5) * step(abs(q.y - 0.5), 0.5);
            let w = sd_plate(q + drift, r_mode);
            let pick = hash(id + vec2f(11.3, 5.9));
            let on = step(pick, min(2.4 * exp(-(w / band) * (w / band)), 1.0)) * inside;
            // its smooth orbit about home: radius from the level, speed and phase its own
            let hh = hash22(id + vec2f(17.9, 2.3));
            let a = SD_TAU * (P_dance() * (1.0 + 1.5 * hh.x) + hh.y);
            let at = g + reach * (0.4 + 0.6 * hh.x) * vec2f(cos(a), sin(a));
            let d = length(uv - at) / pixel_uv;
            let shine = 0.7 + 0.3 * hash(id + vec2f(23.1, 9.4));
            sand = max(sand, on * (1.0 - sstep(dot_px - 0.5, dot_px + 0.5, d)) * shine);
        }
    }
    let glow = 0.62 + 0.38 * level;
    col = mix(col, C_tint() * glow, clamp(sand * disc, 0.0, 1.0));
    col += C_tint() * (0.1 * level * sand * disc);
    return vec4f(clamp(col, vec3f(0.0), vec3f(1.0)), disc);
}

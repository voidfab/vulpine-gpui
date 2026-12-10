// SHDR-23, ported from orbkit's orbs/orbs/shdr-23.tsx (MIT, Copyright (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit).
//
// An ASCII glyph matrix in CRT green, wrapped on the ball. The screen is a fixed grid of glyph cells, and each cell
// draws a woven character (stacked horizontal dashes split by thin vertical gaps) whose LIT ROW COUNT quantizes the
// field behind it: that is how ASCII art shades (space, dot, dash, block). The field is drifting fbm sampled through
// a stereographic projection of the rotating dome. On top of it, a DROPOUT mask sampled on a coarser super-grid eats
// blocky rectangular voids out of the matrix.
//
// Construction notes:
// - The cell grid is RESOLUTION-RELATIVE (P_cells across the canvas): sized in device pixels, a gallery card
//   collapses to a few dozen blotches while the playground looks right.
// - The FIELD is sampled once per cell (at the cell's centre) so a glyph is one character, not a gradient; the glyph
//   geometry renders per fragment so its dashes stay crisp. The dropout mask snaps to 2x2 super-cells.
// - Clocks enter only as additive phase (field drift) or through the dome rotation (integrated spin clock).
// - Surface-lit and mask-bounded, so alpha IS coverage: premultiplied output, as in orbkit's shdr-28.

fn orb(fc: vec2f) -> vec4f {
    // Volume coupling: user input densifies the glyphs, agent output turns the phosphor up; the matrix visibly burns
    // brighter while it speaks.
    let densBias = P_density() + 0.2 * u.input_level;
    let gainNow = P_gain() * (0.85 + 0.5 * u.output_level);

    // resolution-relative glyph grid: same character count at every size
    let cellPx = max(min(u.res.x, u.res.y) / max(P_cells(), 8.0), 4.0);
    let cellIdx = floor(fc / cellPx);
    let cellCentre = (cellIdx + 0.5) * cellPx;
    let g = fract(fc / cellPx); // 0..1 inside the cell

    let suv = (2.0 * cellCentre - u.res) / min(u.res.x, u.res.y);
    let uv = suv / P_radius();
    let r2 = dot(uv, uv);

    // blocky silhouette, cut on the cell grid like the rest of the matrix
    let mask = 1.0 - step(1.0, r2);

    let z = sqrt(max(1.0 - r2, 0.0));
    let n = vec3f(uv, z);

    // rotating dome, stereographic projection: the weave compresses toward the rim and rolls around the ball as the
    // dome turns
    let rot = P_spin(); // integrated clock
    let cr = cos(rot);
    let sr = sin(rot);
    let sp = vec3f(n.x * cr - n.z * sr, n.y, n.x * sr + n.z * cr);
    let p2 = sp.xy / (abs(sp.z) + 1.2) * P_scale() * 3.0;

    // Three motions, one per state, each on its OWN integrated clock so a state change morphs the movement instead
    // of jumping it:
    //
    //   DRIFT   diagonal lava-flow streaming        (idle)
    //   SCROLL  vertical paging, terminal-style     (thinking)
    //   PULSE   radial waves radiating from centre  (speaking)
    //
    // The clocks are rates in the presets: a rate gliding to zero freezes that motion in place, phase intact. The
    // pulse's amplitude is a separate non-integrated param, so idle carries no static rings.
    let driftT = P_drift(); // integrated clock: diagonal stream
    let scrollT = P_scroll(); // integrated clock: vertical paging
    let t = P_speed(); // integrated clock: pulse phase
    let flow = vec2f(driftT * 0.6, -driftT * 0.45 - scrollT);

    let field = fbm(p2 + flow);
    let lambert = clamp(dot(n, normalize(vec3f(-0.45, 0.55, 0.7))), 0.0, 1.0);
    // The terminal (this style's own): the matrix behaves like the screen it is drawn as. Listening, a prompt line
    // across the middle fills with characters as you speak (your level), and each of your syllables scrolls a lit line
    // up the screen; speaking, each onset is a line of output printed down it. The lines move on the face's onset
    // envelope, so they glide down (or up) the cells rather than jump.
    let travel = 1.0 - P_kick();
    let scan_y = mix(1.0 - 2.0 * travel, -1.0 + 2.0 * travel, P_listen());
    let scan = exp(-pow((uv.y - scan_y) / 0.1, 2.0)) * P_kick() * (P_talk() + P_listen());
    let prompt = P_listen() * exp(-pow((uv.y + 0.1) / 0.07, 2.0)) * sstep(0.75, 0.1, abs(uv.x));
    let typed = prompt * (0.3 + 1.1 * u.input_level);
    let dens = clamp((field - 0.5) * 1.8 + densBias + 0.4 * P_light() * lambert
        + P_pulse() * 0.35 * sin(length(uv) * 5.5 - t * 2.4) + 0.75 * scan + typed, 0.0, 1.0);

    // The glyph: four dash rows split by three stripe gaps. Rows light from the bottom as density rises; the step()
    // against the row index IS the ASCII quantizer, so a cell is always a whole character.
    let rowI = floor(g.y * 4.0);
    let bar = step(0.22, fract(g.y * 4.0)) * step(fract(g.y * 4.0), 0.9);
    let stripe = step(0.18, fract(g.x * 3.0));
    let lit = step(rowI + 0.5, dens * 4.0 * gainNow);
    var glyph = bar * stripe * lit;

    // Blocky dropouts: the same field, resampled on a 2x2 super-grid and thresholded. Because whole super-cells fail
    // together, the dark zones become hard rectangular holes instead of dim characters.
    let superCentre = (floor(cellIdx / 2.0) * 2.0 + 1.0) * cellPx;
    let sSuv = (2.0 * superCentre - u.res) / min(u.res.x, u.res.y);
    let sUv2 = sSuv / P_radius();
    let sz = sqrt(max(1.0 - dot(sUv2, sUv2), 0.0));
    let ssp = vec3f(sUv2.x * cr - sz * sr, sUv2.y, sUv2.x * sr + sz * cr);
    let superField = fbm(ssp.xy / (abs(ssp.z) + 1.2) * P_scale() * 3.0 + flow);
    let keep = step(P_dropout(), superField + 0.15 * u.output_level);
    glyph *= max(keep, sstep(0.15, 0.5, scan + typed));

    // phosphor ramp: deep green floor to hot glow, whitening at the top end
    var glyphCol = mix(C_deep(), C_glow(), vec3f(dens));
    glyphCol += vec3f(0.7, 1.0, 0.9) * pow(dens, 3.0) * 0.35;
    glyphCol += vec3f(0.6, 1.0, 0.8) * (scan + 0.5 * typed) * 0.45;

    // a dark body under the matrix plus a glow-coloured fresnel rim, so the orb reads as a solid ball and not loose
    // characters
    let fres = pow(1.0 - z, 2.2);
    var col = C_deep() * 0.22 + glyphCol * glyph + C_glow() * fres * P_rim();

    col = pow(max(col, vec3f(0.0)), vec3f(P_contrast()));

    // Surface-lit orb bounded by a mask: alpha IS coverage, so premultiply, the opposite convention from the emissive
    // orbs (see orbkit's shdr-31).
    let a = mask;
    return vec4f(col * a, a);
}

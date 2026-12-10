// Inkblot. This repository's variant of SHDR-29, which is ported from orbkit's orbs/orbs/shdr-29.tsx (MIT, Copyright
// (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit): the wall, the tiles, the blob field and the confetti
// below are SHDR-29's, line for line, except where a comment here says this variant changes them.
//
// The wall folds: the blob field is sampled through the dome with x mirrored, so the whole wall is a bilaterally
// symmetric inkblot. Inside it hides a fox head, drawn procedurally as a signed distance (a compact head, two big
// triangular ears, cheek ruffs flared sideways, a short pointed snout and a jaw lobe under it, smooth-unioned; the
// eyes and the mouth cut out as negative space) in the same mirrored space, its edge ragged by noise that creeps on the
// churn clock. The face is never an overlay: it only changes which tiles light and how hard.
//
// - FACE   the head is ink: inside it the tiles the blobs light go nearly dark. The paper is light: a ragged ring of
//          lit tiles just outside the edge, the eyes and the mouth inside it, and dimmer the fox's pale fur (the inner
//          ears, the white cheeks and ruffs below the eyes, the chin tip). The blobs still flow into the ring
//          and through the head where it has sunk, so its edge comes and goes: the face surfaces and sinks.
// - FIELD  how much of the face shows (`face`, per state, gliding) times a slow surfacing noise on its own clock;
//          below it tiles drop out one by one on a per-tile hash, so a dissolve is LEDs going dark, not a fade.
// - SPEAK  the output level opens the jaw: the lower lobe drops and the mouth gap widens, and the ink bleeds at the
//          mouth's edge as it opens.
// - LISTEN the input level sharpens it: less ragged ink, a harder edge, a little more of it shown.
// - STILL  Reduce Motion (`u.still`): a still, faint face with the jaw shut.
// - BLOOM  only the lit tiles at the silhouette's edge (the eyes, the mouth, the ring's inner band) glow, into
//          their own tile's frame (the grid stays).

// The Mercury method on this look, its idea kept (white LEDs and confetti on a dark wall, a mirrored blot, a fox's head
// surfacing in it) and made to read as ink rather than as noise:
//
// - BLOT   the blot is a few broad masses (three octaves of the blob field in place of five), cut hard, so the wall
//          shows shapes with an outline. Its edge wicks: each tile crosses the edge at its own moment (a per-tile
//          offset) and through three LED brightnesses, so an edge is ragged tile by tile and never a soft gradient.
// - STIR   the blot no longer rolls round the ball (new ink rolling into view and old ink out of it was the wall's
//          breath, with the coverage and the gain pumped by the voice). It is looked up through a slow stir of the
//          folded sheet: four twists that turn rings rigidly (Mercury's, this repository's own), so the ink keeps
//          its area: it shears into commas and tendrils and gathers again, and none is added or taken away.
// - CLOCK  the stir, the confetti's shuffle and the face's surfacing run on the ambient clock (they move with nobody
//          talking); the state's own rates add on the flow clock.
// - VOICE  the voice changes the ink, never the panel: your level draws the edge crisp (less wicking), its own opens
//          the jaw and makes the ink bleed at the mouth. Coverage and gain are the state's alone.

// A twist: p turned about c by an angle that falls to nothing at the distance r from c and is nothing beyond it. Each
// ring about c turns rigidly, so the map keeps every area (mercury.wgsl's mc_twist, this repository's own, with an
// edge: an eddy that ends short of the fold and of the rim carries no ink across either).
fn ink_twist(p: vec2f, c: vec2f, r: f32, angle: f32) -> vec2f {
    let d = p - c;
    let inside = max(1.0 - dot(d, d) / (r * r), 0.0);
    let a = angle * inside * inside;
    let cs = cos(a);
    let sn = sin(a);
    return c + vec2f(cs * d.x - sn * d.y, sn * d.x + cs * d.y);
}

// The blob field for the blot: the prelude's fbm at three octaves (broad masses; the tile grid cannot show the two
// finer ones as anything but speckle).
fn ink_fbm(p_in: vec2f) -> f32 {
    var p = p_in;
    var v = 0.0;
    var a = 0.5;
    for (var i = 0; i < 3; i++) {
        v += a * noise(p);
        p = p * 2.03 + vec2f(11.7, 7.3);
        a *= 0.5;
    }
    return v / 0.875;
}

// A signed ellipse distance (the scaled-circle approximation: exact on the axes, close enough for a ragged blot).
fn ink_ellipse(p: vec2f, r: vec2f) -> f32 {
    return (length(p / r) - 1.0) * min(r.x, r.y);
}

// A signed triangle distance (Inigo Quilez's sdTriangle, MIT).
fn ink_tri(p: vec2f, a: vec2f, b: vec2f, c: vec2f) -> f32 {
    let e0 = b - a;
    let e1 = c - b;
    let e2 = a - c;
    let v0 = p - a;
    let v1 = p - b;
    let v2 = p - c;
    let pq0 = v0 - e0 * clamp(dot(v0, e0) / dot(e0, e0), 0.0, 1.0);
    let pq1 = v1 - e1 * clamp(dot(v1, e1) / dot(e1, e1), 0.0, 1.0);
    let pq2 = v2 - e2 * clamp(dot(v2, e2) / dot(e2, e2), 0.0, 1.0);
    let s = sign(e0.x * e2.y - e0.y * e2.x);
    let d = min(
        min(
            vec2f(dot(pq0, pq0), s * (v0.x * e0.y - v0.y * e0.x)),
            vec2f(dot(pq1, pq1), s * (v1.x * e1.y - v1.y * e1.x))
        ),
        vec2f(dot(pq2, pq2), s * (v2.x * e2.y - v2.y * e2.x))
    );
    return -sqrt(d.x) * sign(d.y);
}

// The polynomial smooth minimum (Inigo Quilez, MIT): two shapes melt together over `k`.
fn ink_smin(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

// The fox head's hull in mirrored face space (`q.x >= 0`, y up, the ball's radius is about 1), the jaw dropped by
// `open`. Negative inside. A first cut read as a coyote, so the
// proportions are a red fox's face-on, not a coyote's: big broad triangle ears set wide and high, a compact head narrow
// at the brow, cheek ruffs that flare out sideways below the eyes (the widest line of the face), and a short, fine,
// pointed muzzle whose tip sits barely below the cheeks (a coyote's is long, its head narrow, its ears smaller).
fn ink_hull(q: vec2f, open: f32) -> f32 {
    let head = ink_ellipse(q - vec2f(0.0, 0.10), vec2f(0.34, 0.25));
    let ear = ink_tri(q, vec2f(0.04, 0.26), vec2f(0.56, 0.12), vec2f(0.48, 0.86)) - 0.02;
    let cheek = ink_ellipse(q - vec2f(0.27, -0.06), vec2f(0.22, 0.14));
    let ruff = ink_tri(q, vec2f(0.14, 0.04), vec2f(0.76, -0.17), vec2f(0.12, -0.30)) - 0.01;
    // the short snout tapers to a fine tip; the jaw is the small lobe under it, dropped by `open`
    let muzzle = ink_tri(q, vec2f(0.0, 0.0), vec2f(0.17, -0.10), vec2f(0.0, -0.36)) - 0.03;
    let jaw = ink_ellipse(q - vec2f(0.0, -0.41 - 0.07 * open), vec2f(0.065, 0.05 + 0.02 * open));
    var d = ink_smin(head, ear, 0.04);
    d = ink_smin(d, cheek, 0.06);
    d = ink_smin(d, ruff, 0.03);
    d = ink_smin(d, muzzle, 0.06);
    return ink_smin(d, jaw, 0.04 + 0.03 * open);
}

// The negative space: the almond eyes, angled up toward the ears and set close to the muzzle line, and the mouth gap
// (which widens with `open`). Negative inside.
fn ink_holes(q: vec2f, open: f32) -> f32 {
    let e = q - vec2f(0.15, 0.0);
    let cs = vec2f(cos(0.6), sin(0.6));
    let er = vec2f(e.x * cs.x + e.y * cs.y, -e.x * cs.y + e.y * cs.x);
    let eye = ink_ellipse(er, vec2f(0.12, 0.045));
    let mouth = ink_ellipse(
        q - vec2f(0.0, -0.37 - 0.03 * open),
        vec2f(0.025 + 0.07 * open, 0.008 + 0.045 * open)
    );
    return min(eye, mouth);
}

// The fox's pale fur, lit dimmer than the eyes: the inner ears, the white cheeks and ruffs below the eye line (the
// mask), and the white chin tip on the jaw. Negative inside.
fn ink_white(q: vec2f, open: f32) -> f32 {
    let inner = ink_tri(q, vec2f(0.18, 0.32), vec2f(0.42, 0.26), vec2f(0.42, 0.62));
    let cheeks = max(ink_ellipse(q - vec2f(0.42, -0.18), vec2f(0.26, 0.09)), q.y + 0.06 + 0.15 * q.x);
    let chin = ink_ellipse(q - vec2f(0.0, -0.42 - 0.07 * open), vec2f(0.07, 0.04));
    return min(min(inner, cheeks), chin);
}

fn orb(fc: vec2f) -> vec4f {
    // Coverage and gain are the state's alone (the voice pumped both: a pulse).
    let cover_now = P_coverage();
    let gain_now = P_gain();
    let still = clamp(u.still, 0.0, 1.0);
    let sharp = clamp(u.input_level * 1.6, 0.0, 1.0) * (1.0 - still);
    let open = clamp(u.output_level * P_jaw(), 0.0, 1.2) * (1.0 - still);

    // resolution-relative tile grid — same wall at every size
    let cell_px = max(min(u.res.x, u.res.y) / max(P_cells(), 8.0), 4.0);
    let cell_idx = floor(fc / cell_px);
    let cell_centre = (cell_idx + 0.5) * cell_px;
    let g = fract(fc / cell_px); // 0..1 inside the tile

    let suv = (2.0 * cell_centre - u.res) / min(u.res.x, u.res.y);
    let uv = suv / P_radius();
    let r2 = dot(uv, uv);

    // blocky silhouette, cut on the tile grid like the wall itself
    let mask = 1.0 - step(1.0, r2);

    let z = sqrt(max(1.0 - r2, 0.0));
    let n = vec3f(uv, z);
    // The fold. The field reads the dome with x mirrored (by `fold`), so the wall is a symmetric blot. The folded sheet
    // is stirred first: four eddies in the half sheet, each swinging on its own slow period, each ending short of the
    // fold and of the rim. Closed forms of the clock: the ink never winds up into noise.
    let stir_t = 5.0 * u.time + 0.5 * P_churn();
    var bq = vec2f(mix(uv.x, abs(uv.x), P_fold()), uv.y);
    bq = ink_twist(bq, vec2f(0.5, 0.0), 0.5, P_stir() * 2.4 * sin(0.23 * stir_t + 4.0));
    bq = ink_twist(bq, vec2f(0.45, 0.28 * sin(0.21 * stir_t + 1.0)), 0.44, P_stir() * 3.2 * sin(0.37 * stir_t + 0.5));
    bq = ink_twist(bq, vec2f(0.36, -0.42), 0.35, P_stir() * 3.4 * sin(0.29 * stir_t + 2.6));
    bq = ink_twist(bq, vec2f(0.5, 0.5), 0.28, P_stir() * 3.6 * sin(0.33 * stir_t + 5.1));
    let nf = vec3f(mix(bq.x, abs(bq.x), P_fold()), bq.y, z);

    // rotating dome, stereographic projection — the blobs roll around the ball as the dome turns
    let rot = P_spin(); // integrated clock
    let cr = cos(rot);
    let sr = sin(rot);
    let sp = vec3f(nf.x * cr - nf.z * sr, nf.y, nf.x * sr + nf.z * cr);
    let p2 = sp.xy / (abs(sp.z) + 1.2) * P_scale() * 3.0;

    // The blob stream is a very slow feed of fresh ink (a sixteenth of its old rate: the card is nearly one card, and
    // its lit share holds), the warp, the shuffle and the surfacing ride the ambient clock under the state's own rates
    let drift_t = 0.06 * P_drift() + 0.01 * u.time; // blob stream
    let churn_t = P_churn() + 0.5 * u.time; // warp evolution
    let shuffle_t = P_shuffle() + 0.9 * u.time; // confetti reshuffle
    let f1 = vec2f(drift_t * 0.5, -drift_t * 0.35);
    let f2 = vec2f(-churn_t * 0.03, churn_t * 0.045);

    let warp = vec2f(
        ink_fbm(p2 * 0.9 + f2),
        ink_fbm(p2 * 0.9 + f2.yx + 13.7)
    ) - 0.5;
    let blob_field = ink_fbm(p2 + f1 + warp * P_swirl() * 2.4);

    let lambert = clamp(dot(n, normalize(vec3f(-0.45, 0.55, 0.7))), 0.0, 1.0);
    // The wicking edge: each tile meets the edge at its own moment (its own offset on the field, less of it while you
    // talk) and through three LED brightnesses (and more of it while it speaks: the ink runs at its edge with the
    // voice, as much out as in)
    let wick = (hash(cell_idx * 0.913 + 5.1) - 0.5) * P_feather()
        * (1.0 - 0.6 * sharp + 5.0 * u.output_level * P_talk() * (1.0 - still));
    var lum = sstep(
        1.0 - cover_now,
        1.1 - cover_now,
        blob_field + wick + 0.25 * P_light() * lambert + P_pulse() * 0.3 * sin(length(uv) * 5.0 - drift_t * 3.2)
    );
    lum = floor(lum * 3.0 + 0.5) / 3.0;
    // Thinking: the wall loads. A band of tiles a few rows deep sweeps down the wall on the churn clock and inverts
    // them (a lit tile goes dark, a dark one lights), a loading wipe in hardware that shows on a bright wall and a dark
    // one alike, so a thinking wall never reads as a resting one. The band stays on the ball (it sweeps 0.8 to -0.8): a
    // band past the rim would leave the wall looking idle
    let scan_y = 0.8 - 1.6 * fract(churn_t * 0.25);
    let scan_band = P_think() * (1.0 - sstep(0.1, 0.2, abs(uv.y - scan_y)));
    lum = mix(lum, 0.85 - 0.8 * clamp(lum, 0.0, 1.0), scan_band);
    lum *= gain_now;

    // ----: the hidden face, decided once per tile (at the tile's centre), so it only changes which LEDs light.
    let fuv = uv / max(P_size(), 0.2);
    let q = vec2f(abs(fuv.x), fuv.y); // the fold line is the face's own axis
    // Ragged ink: the face space is warped by noise read in the mirrored space (so the rag is symmetric too), creeping
    // on the churn clock; listening pulls it in.
    let rag = P_ink() * (1.0 - 0.65 * sharp);
    let creep = churn_t * 0.35;
    // Read from the prelude's noise field (two texture samples in place of four `noise()` calls): it keeps the cost
    // down.
    let wob = (vec2f(
        field_at(q * 0.35 + vec2f(creep * 0.04, 0.13)),
        field_at(q * 0.35 + vec2f(0.61, 0.29 - creep * 0.04))
    ) - 0.5) * 2.0;
    let wq = q + wob * rag * 0.10;
    var hull = ink_hull(wq, open);
    // the eyes and the mouth keep their place (a quarter of the rag): they are what makes the blot a face
    let holes = ink_holes(q + wob * rag * 0.025, open);
    let pale = ink_white(q + wob * rag * 0.025, open);
    // The ink bleeds at the mouth while it opens: the edge there spreads outward on a fine noise.
    let at_mouth = exp(-7.0 * length(q - vec2f(0.0, -0.39)));
    hull -= P_bleed() * open * at_mouth * 0.07 * (0.35 + noise(q * 13.0 + vec2f(churn_t, -churn_t)));
    // Edge softness, in face units: a hard edge while listening, a soft blot otherwise.
    let w = mix(0.06, 0.02, sharp);
    // The ink is the hull; the eyes and the mouth are paper inside it, the pale fur (`ink_white`) dimmer paper.
    let inside = 1.0 - sstep(-w, w, hull);
    let hole_in = (1.0 - sstep(-w, w, holes)) * inside;
    let white_in = (1.0 - sstep(-w, w, pale)) * inside * (1.0 - hole_in);
    // The paper ring just outside the edge: the lit tiles the dark head is read against.
    let ring = sstep(-0.2 * w, w, hull) * (1.0 - sstep(w, w + 0.09, hull));

    // How much of the face shows: its state's presence, times a slow surfacing noise (mirrored) on its own clock;
    // listening shows a little more; a still face is faint.
    let surf_t = P_surface() + 0.3 * u.time; // the face surfaces and sinks
    // one value-noise octave (its spread is wide, so whole patches of the head sink; the field's is too narrow)
    let surf_n = noise(q * 2.4 + vec2f(surf_t * 0.55, -surf_t * 0.4));
    let surf = sstep(0.3, 0.7, surf_n + 0.2 * sharp);
    var vis = P_face() * mix(1.0, 0.25 + 0.95 * surf, P_obscure());
    vis = clamp(vis + 0.2 * sharp * P_face(), 0.0, 1.0) * mix(1.0, 0.4, still);
    // The dissolve: below `vis` a tile drops out of the face on its own hash, so the face goes LED by LED.
    let h3 = hash(cell_idx * 0.731 + 19.3);
    let tile_on = sstep(h3 - 0.12, h3 + 0.12, vis * 1.6 - 0.1);
    let ink_on = inside * (1.0 - hole_in) * (1.0 - white_in) * tile_on;
    // the ring is ragged paper: some tiles left out, the rest dimmer than the blobs; the eyes and the mouth burn full
    let h4 = hash(cell_idx * 1.37 + 3.9);
    // The ring is nearly whole and brighter (the head is read against it)
    let paper = max(max(ring * step(0.1, h4) * (0.45 + 0.45 * h4), hole_in), white_in * (0.22 + 0.14 * h4)) * tile_on;
    // the lit LEDs at the silhouette's edge: the eyes and the mouth inside it, the ring's inner band (the only ones
    // that bloom)
    let rim = (hole_in + ring * (1.0 - sstep(w, w + 0.06, hull))) * tile_on;

    // Ink darkens what the blobs light inside the head; paper lights the ring and the holes. The blobs still flow
    // into the ring and through the face where it has sunk, so its edge comes and goes.
    lum = mix(lum, lum * 0.06, ink_on * sstep(0.0, 0.55, vis));
    lum = max(lum, paper * vis * gain_now);
    // The glint (this face's own): each onset of the voice catches in the fox's eyes and mouth, the paper there flaring
    // past full as the kick lands and settling as it decays: it hears your syllables and speaks its own.
    lum += hole_in * tile_on * vis * P_kick() * (P_listen() + P_talk()) * 0.5;
    // ---- end

    // The tile: a bevelled square face inside a frame. The face is the lit part; the frame stays dark; an unlit tile
    // keeps a faint presence so the wall reads as hardware even where nothing is lit.
    let d2 = abs(g - 0.5);
    let d = max(d2.x, d2.y);
    let face = 1.0 - sstep(0.26, 0.36, d);
    let tile = 1.0 - sstep(0.42, 0.48, d);
    // a soft centre hot-spot on the face, like an LED under a diffuser
    let hot = 1.0 - sstep(0.0, 0.34, length(d2));

    let h1 = hash(cell_idx * 1.618 + 7.3);
    let h2 = hash(cell_idx * 2.113 + 41.7);
    let cyc = fract(h1 + shuffle_t * 0.06);
    // No confetti inside the face — its tiles burn the lit colour, so the blot reads as one ink.
    let promoted = step(1.0 - P_confetti(), cyc) * (1.0 - inside * vis);
    var confetti = 0.5 + 0.5 * cos(6.2831 * (h2 + vec3f(0.0, 0.33, 0.67)));
    confetti = normalize(confetti + 0.05) * 1.2;
    let lit_col = mix(C_lit(), confetti, promoted);

    let off_col = C_wall() * tile;
    let on_col = lit_col * (face * 1.05 + hot * 0.5) * lum;
    // The selective bloom — a rim tile's light spills into its own frame, nowhere else.
    let spill = (1.0 - sstep(0.18, 0.62, length(d2))) * rim * vis * P_bloom();
    var col = off_col + on_col + lit_col * spill * 0.55;

    col = pow(max(col, vec3f(0.0)), vec3f(P_contrast()));

    let a = mask;
    return vec4f(col * a, a);
}

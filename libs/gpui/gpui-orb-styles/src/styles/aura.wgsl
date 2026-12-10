// Aura: voice-ring's aura, drawn per pixel. Ported from Libraries.dev's packages/voice-ring (src/engine/aura.ts,
// core.ts's skinField, light.ts's painter; MIT, Copyright (c) 2026 Jakub Antalik; the notice is
// libs/gpui/gpui-orb-styles/LICENSE-voice-ring). See src/styles/aura.rs.
//
// - Six rings lean a few degrees off the view axis, each on its own heading, bundled into one glassy ribbon that
//   thickens where they part. A tilted circle seen face on is an ellipse about the centre, so each ring is star-shaped:
//   at a pixel's angle the ring's radius is the ellipse's, and the 3D point there is on the ring's plane. The ring's
//   own ellipse, its skin push and the slope beside it give the pixel's distance to the ring; no polyline.
// - One skin field bends every ring together (src/skin.wgsl, assembled before this text; vulpine_gpui_motion::skin carries the
//   same text in Rust); its sphere mean is taken
//   out in closed form, the rings' shared mean and their first harmonic round the ring (a shift, not a bend) are
//   measured on twelve points a ring and taken out too, so a bulge bends the ribbon and never moves or grows it.
// - The light is Opal (src/opal.wgsl, assembled before this text): upstream's painter as falloffs of the pixel's
//   distance to each ring, added as light is (canvas 'lighter'): a halo of four wide faint bands and a bloom of three,
//   softened by a blur; a teal fringe outside each ring and a deep blue one inside (the ring scaled about the centre);
//   the crisp core; a white hot spot low on the left. Every band is coloured by Opal's spectrum read at the pixel's
//   angle as a conic gradient, its stops this style's colours on the ramp `ramp` names (a quantizer no state moves).
// - Wide colour: a host drawing into a float target a P3 window shows pins `wide` to 1 and the vulpine stop to its
//   Display P3 orange (OrbFace::set_wide_gamut); the spectrum then stays in P3 instead of clipping to sRGB.
// - Clocks enter only inside sin and cos. Thinking turns the spectrum and sweeps the hot spot round on the `spin` clock,
//   cross-faded by the thinking weight so the spectrum comes home upright when thinking ends. Reduce Motion stops every
//   clock (the driver), so the face is a still ribbon.
// - The light is additive over a dark ground: alpha is the light's own sum, so the output stays premultiplied.
// - The six rings are the folds of one pleated veil of light, a curtain bent into a hoop. Ring k and ring k + 1 are the
//   two edges of sheet k; along a ray from the centre the sheet runs straight from one ring to the next, so a pixel
//   between the two rings sees it, and how much it sees is the sheet's own length there over the length it shows (an
//   emitting sheet thin enough to see through is as bright as the path through it: face on it thins to a veil, edge on
//   it piles into a line, which is why a fold is bright). The veil is combed with rays, streaks that run across it from
//   fold to fold a little aslant, in three sizes (a surge, rays, fine fibres) of an integer hash round the hoop; they
//   stream along it, each sheet its own way and pace, on the ambient clock, faster on the voice's, all one way with the
//   spectrum while thinking. A sheet stretched wide thins. The near half of each ring is lit a touch more than the far.
//   The veil takes the spectrum's colour at its pixel like every other band: Opal is untouched. `veil` 0 draws none of
//   it, bit for bit.
// - The voice: it bends the hoop and runs the rays; it does not swell it or brighten it (`zoom` and `lift` are
//   upstream's two answers, kept as knobs: 0.17 and 1 are upstream's).

const AU_TAU: f32 = 6.2831853;
const AU_PI: f32 = 3.1415927;
// Upstream's hashD(k, 2.1), hashD(k, 3.1) and hashD(k, 7.7) for each ring, baked (a sin hash on doubles, so baked rather
// than run on the GPU): its spin, its lean and its heading.
const AU_H0: vec3f = vec3f(0.4738753, 0.6547743, 0.9835407);
const AU_H1: vec3f = vec3f(0.3854858, 0.0663290, 0.2417097);
const AU_H2: vec3f = vec3f(0.0287434, 0.1243765, 0.9030873);
const AU_H3: vec3f = vec3f(0.6162588, 0.2567600, 0.3743864);
const AU_H4: vec3f = vec3f(0.6331003, 0.1265489, 0.3400980);
const AU_H5: vec3f = vec3f(0.8962446, 0.1586474, 0.1987188);
// The warm grey of the mic off (the face's WARM_GREY).
const AU_GREY: vec3f = vec3f(0.4627, 0.4353, 0.3922);
// The dark glass the light lies on, tinted by the state as the dotted looks' glass is (the family's #0c1018, #06202a,
// #160e2a and #2a160c): upstream paints its light on a dark page.
const AU_GLASS_IDLE: vec3f = vec3f(0.0471, 0.0627, 0.0941);
const AU_GLASS_LISTEN: vec3f = vec3f(0.0235, 0.1255, 0.1647);
const AU_GLASS_THINK: vec3f = vec3f(0.0863, 0.0549, 0.1647);
const AU_GLASS_TALK: vec3f = vec3f(0.1647, 0.0863, 0.0471);
// The veil. Its three ray sizes, in cells round the hoop (a surge, rays, fine fibres; whole numbers, so the pattern
// closes on itself), how far the near half of a ring is lit over the far, the most a sheet seen edge on piles up, the
// rays' slant across a sheet (turns), and the width (in rest radii) at which a stretched sheet has thinned by half.
const AU_SURGE_CELLS: i32 = 5;
const AU_RAY_CELLS: i32 = 31;
const AU_FIBRE_CELLS: i32 = 89;
const AU_NEAR: f32 = 0.25;
const AU_PILE: f32 = 3.0;
const AU_SLANT: f32 = 0.014;
const AU_THIN: f32 = 0.06;
// The mean of a fibre's squared ridge (1 - |2 v - 1|, v the comb's value noise between two hash draws on its smooth
// step): the voice sharpens the fibres about this mean, so it changes their contrast and not the veil's light.
const AU_FIBRE_MEAN: f32 = 0.403;

// One ring: its plane's normal and the two axes in it (upstream's u, with no y, and v = n x u), and its size.
struct AuRing {
    n: vec3f,
    u: vec3f,
    v: vec3f,
    size: f32,
};

fn au_hash(k: u32) -> vec3f {
    switch k {
        case 0u: { return AU_H0; }
        case 1u: { return AU_H1; }
        case 2u: { return AU_H2; }
        case 3u: { return AU_H3; }
        case 4u: { return AU_H4; }
        default: { return AU_H5; }
    }
}

fn au_ring(k: u32, t: f32, drive: f32, spread: f32, gap: f32) -> AuRing {
    let h = au_hash(k);
    let kf = f32(k);
    // alternate rings turn opposite ways
    let sgn = select(-1.0, 1.0, (k & 1u) == 1u);
    let spin = 0.16 * (0.5 + h.x) * sgn;
    let lean = max(
        0.02,
        spread * (0.2 + 0.8 * h.y) + 0.03 * sin(t * 0.27 + kf * 1.3) + 0.08 * sin(drive * 0.35 + kf * 1.7)
    );
    let dir = h.z * AU_TAU + t * 0.05 * sgn + drive * spin;
    let n = vec3f(sin(lean) * cos(dir), sin(lean) * sin(dir), cos(lean));
    let ul = length(n.xz);
    let u_axis = vec3f(n.z / ul, 0.0, -n.x / ul);
    // each a step larger than the last, about the middle one
    return AuRing(n, u_axis, cross(n, u_axis), 1.0 + gap * (kf - 2.5));
}

// The ring's radius (in rest radii) where the ray at screen direction `d` crosses it: the ellipse's, pushed by the skin
// less the rings' shared mean and first harmonic (`shift`: mean, c1, s1).
fn au_radius(r: AuRing, d_in: vec2f, s: AuSkin, shift: vec3f) -> f32 {
    // the centre pixel has no ray (its d is 0, and the ellipse's inverseSqrt(0) times 0 is a NaN): it reads the ray
    // along +x, a radius as good as any there, so the centre pixel draws what its neighbours do
    let d = select(vec2f(1.0, 0.0), d_in, dot(d_in, d_in) > 0.25);
    let toward = r.n.xy / max(length(r.n.xy), 1e-5);
    let along = dot(d, toward) / r.n.z;
    let across = d.x * toward.y - d.y * toward.x;
    let e = inverseSqrt(along * along + across * across);
    let flat = e * d;
    let at = vec3f(flat, -dot(r.n.xy, flat) / r.n.z);
    let g = au_field(s, at) - shift.x - shift.y * d.x - shift.z * d.y;
    return r.size * e * (1.0 + g);
}

// How far toward the eye (in rest radii) the ring stands where the ray at screen direction `d` crosses it: the height
// of its plane there (the skin's push left out; it moves every ring together).
fn au_height(r: AuRing, d_in: vec2f) -> f32 {
    let d = select(vec2f(1.0, 0.0), d_in, dot(d_in, d_in) > 0.25);
    let toward = r.n.xy / max(length(r.n.xy), 1e-5);
    let along = dot(d, toward) / r.n.z;
    let across = d.x * toward.y - d.y * toward.x;
    let e = inverseSqrt(along * along + across * across);
    return -r.size * e * dot(r.n.xy, d) / r.n.z;
}

// Value noise round the hoop, `cells` cells a turn (`x` in turns; it wraps), on the prelude's integer hash, so the rays
// are the same bits on every GPU.
fn au_cell(i: i32, seed: u32) -> f32 {
    return hash_unit(pcg(u32(i) + seed * 7919u + 101u));
}

fn au_comb(x: f32, cells: i32, seed: u32) -> f32 {
    let p = fract(x) * f32(cells);
    let i = i32(floor(p)) % cells;
    let f = clamp(p - floor(p), 0.0, 1.0);
    return mix(au_cell(i, seed), au_cell((i + 1) % cells, seed), f * f * (3.0 - 2.0 * f));
}

// The hover bend (upstream's bend.ts, vulpine_gpui_motion::pointer::membrane): the warp draws each point q of the ring
// toward the pointer `at` by w(q) of the way, w = 0.9 amount exp(-|at - q|^2 / s2) on a gaussian 0.7 of the ring's
// radius wide (`au_warp`). `amount` is held to 0.9 (its slider's end), so w < 0.81.
fn au_warp(q: vec2f, at: vec2f, radius: f32, amount: f32) -> vec2f {
    let s2 = max(0.49 * radius * radius, 1e-6);
    let toward = at - q;
    return q + toward * (0.9 * clamp(amount, 0.0, 0.9) * exp(-dot(toward, toward) / s2));
}

// Drawn per pixel the warp is inverted: the point q the warp brings to the pixel p, so the rings are sampled where they
// lay before the bend. The warp is the gradient of a strictly convex function (|q - p|^2 / 2 plus the gaussian bump),
// its Jacobian (1 - w) I + (2 w / s2) t t^T (t = at - q) symmetric and positive definite, so the root is unique; the
// plain fixed-point step contracts only while 1.213 * 0.9 * amount < 1 (about amount 0.92) and slowly near it, so
// two such steps bring q near and four Newton steps (the Jacobian inverted in closed form) land it. The test holds the
// warp of the result to the pixel within a thousandth of the stage at every amount the slider reaches.
fn au_unbend(p: vec2f, at: vec2f, radius: f32, amount: f32) -> vec2f {
    let s2 = max(0.49 * radius * radius, 1e-6);
    let k = 0.9 * clamp(amount, 0.0, 0.9);
    var q = p;
    for (var i = 0; i < 2; i++) {
        let toward = at - q;
        q = p - toward * (k * exp(-dot(toward, toward) / s2));
    }
    for (var i = 0; i < 4; i++) {
        let t = at - q;
        let tt = dot(t, t);
        let w = k * exp(-tt / s2);
        let f = q + t * w - p;
        let a = 1.0 - w;
        let b = 2.0 * w / s2;
        // (a I + b t t^T)^-1 f = (f - b t (t . f) / (a + b |t|^2)) / a
        q -= (f - t * (b * dot(t, f) / (a + b * tt))) / a;
    }
    return q;
}

// The ramp `ramp` names (Opal's: 0 today's gold crown, 1 the orange beside the coral, 2 the orange crown), its
// colours this style's own (the gold is Opal's).
fn au_ramp() -> OpalRamp {
    var r = opal_ramp(i32(round(P_ramp())), C_vulpine());
    let k = r.count - 7;
    r.color[k] = C_coral();
    r.color[k + 1] = C_pink();
    r.color[k + 2] = C_violet();
    r.color[k + 3] = C_blue();
    r.color[k + 4] = C_azure();
    r.color[k + 5] = C_lilac();
    r.color[k + 6] = C_rose();
    return r;
}

fn orb(fc: vec2f) -> vec4f {
    let m = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let px = 2.0 / m;

    // The level the state reads, as Signal reads it: the user's while listening, the agent's while speaking.
    let rest = 1.0 - clamp(P_listen() + P_talk(), 0.0, 1.0);
    let level = clamp(u.input_level * P_listen() + u.output_level * (P_talk() + 0.5 * rest), 0.0, 1.0);
    let work = P_think();
    // Upstream's clocks: the ambient one at its tuned 1.6 orb seconds a second, and the voice clock, which a voice
    // speeds (the driver's `drive` rate runs with the agent's level).
    let t = 3.2 * u.time;
    let drive = 3.2 * u.time + P_drive();

    // Upstream's split: while a voice is heard (listening, speaking) the swell rides the phrase (the face's slow
    // envelope), the broad lobes the phrase's lows and the level, the fine ripple the phrase's mids and the highs, so
    // the shape breathes while the light flickers. Where none is (waiting, thinking) the face pins no voice shape and
    // the level drives all of it as before; each term is the original plus the heard weight times the split's
    // difference, so a frame with no voice heard is the frame bit for bit. Under Reduce Motion the face is a still that
    // reads the state's own level, as the original did, so the split is off.
    let heard = clamp(P_listen() + P_talk(), 0.0, 1.0) * (1.0 - u.still);
    let phrase = level + heard * (P_voice_soft() - level);
    let radius = P_radius() * (1.0 + P_zoom() * phrase) * (1.0 - 0.06 * work);
    let deform = P_deform();
    let lobe = 0.02 + (0.2 * level + heard * 0.14 * (P_voice_soft_lo() - level)) * deform;
    let fine_split = 0.07 * (P_voice_soft_mid() - level) + 0.03 * (P_voice_hi() - level);
    let fine = 0.01 + (0.1 * level + heard * fine_split) * deform;
    let skin = au_skin(lobe, fine, drive, P_bulge());

    // The rings, and their shared mean and first harmonic over twelve points each.
    var rings: array<AuRing, 6>;
    var sum = vec3f(0.0);
    var dirs = vec2f(0.0);
    for (var k = 0u; k < 6u; k++) {
        let r = au_ring(k, t, drive, P_lean(), P_gap());
        rings[k] = r;
        for (var j = 0u; j < 12u; j++) {
            let th = f32(j) * (AU_TAU / 12.0);
            let at = cos(th) * r.u + sin(th) * r.v;
            let d = at.xy / max(length(at.xy), 1e-5);
            let f = au_field(skin, at);
            sum += vec3f(f, f * d.x, f * d.y);
            dirs += d;
        }
    }
    let mean = sum.x / 72.0;
    let shift = vec3f(mean, 2.0 * (sum.yz - mean * dirs) / 72.0);

    // The light's strengths (aura.ts, light.ts): brighter with the voice (half the syllable, half the phrase) and the
    // work, a kick of light on each onset.
    let voice = level + heard * 0.5 * (phrase - level);
    // The voice's share of the light (the syllables and the onsets' kick) is `lift`'s: 0 holds the light level while
    // the voice bends the hoop and runs its rays, 1 is upstream's.
    let intensity = (0.62 + 0.55 * (P_lift() * voice) + 0.5 * work + 0.12 * (P_lift() * P_kick())) * P_brightness();
    let halo = P_halo() * (1.0 + 0.6 * work) * intensity / 6.0;
    let bloom = intensity * P_bloom();
    let fringe = (0.016 + 0.012 * voice) * P_fringe();
    // the near half of a ring is lit a touch more than the far: the painter lights each ring at its mean, 0.81
    let lit = 0.81;
    let line = max(P_line() * radius, 1.2 * px);
    let soft = max(P_soft() * radius, 0.75 * px);

    // the rings are read where the hover bend's membrane brings them (the pixel itself without one)
    var ring_uv = uv;
    if P_pointer_amount() > 0.0 {
        ring_uv = au_unbend(uv, vec2f(P_pointer_x(), P_pointer_y()), radius, P_pointer_amount());
    }
    let rho = length(ring_uv);
    let d = ring_uv / max(rho, 1e-5);
    let eps = 0.004;
    let d2 = vec2f(d.x * cos(eps) - d.y * sin(eps), d.x * sin(eps) + d.y * cos(eps));
    var glow = 0.0;
    var core = 0.0;
    var outer = 0.0;
    var inner = 0.0;
    var spot_mask = 0.0;
    // Each ring's radius and height at this pixel's ray, for the veil between them; and the near half of a ring lit a
    // touch more than the far (none with the veil off)
    var fold_r: array<f32, 6>;
    var fold_z: array<f32, 6>;
    let near = AU_NEAR * clamp(8.0 * P_veil(), 0.0, 1.0);
    for (var k = 0u; k < 6u; k++) {
        let r0 = au_radius(rings[k], d, skin, shift) * radius;
        let r1 = au_radius(rings[k], d2, skin, shift) * radius;
        // the radial distance to the curve, turned into the distance along its normal by its slope
        let slope = (r1 - r0) / eps;
        let normal = r0 / sqrt(r0 * r0 + slope * slope);
        let dist = abs(rho - r0) * normal;
        fold_r[k] = r0;
        fold_z[k] = au_height(rings[k], d) * radius;
        let lit_k = lit * (1.0 + near * clamp(fold_z[k] / (0.6 * radius), -1.0, 1.0));
        // halo: four very wide, very faint bands, shared out between the rings; bloom: three hugging each ring
        glow += opal_glow(dist, P_glow_size() * radius, P_bloom_size() * line, soft, halo, bloom, lit_k);
        core += opal_line(dist, 0.5 * line, px) * (lit_k / lit);
        outer += opal_line(abs(rho - r0 * (1.0 + fringe)) * normal, 0.7 * line, px);
        inner += opal_line(abs(rho - r0 * (1.0 - fringe)) * normal, 0.7 * line, px);
        spot_mask += opal_line(dist, 1.1 * line, px);
    }

    // The veil between the folds (the header says what it is).
    var veil = 0.0;
    if P_veil() > 0.0 {
        let ray_d = select(vec2f(1.0, 0.0), d, dot(d, d) > 0.25);
        let turn = atan2(ray_d.y, ray_d.x) / AU_TAU;
        // the fine fibres fade where a pixel is too coarse to hold one (a 64 px still)
        let fibres = clamp((AU_TAU * radius / px / f32(AU_FIBRE_CELLS) - 1.5) / 2.5, 0.0, 1.0);
        // the voice sharpens them (its highs, which the face pins only while there is a voice; 0 otherwise): more
        // contrast about the fibres' own mean, never more light (the Mercury method: the voice changes texture)
        let sharp = 0.6 * P_voice_hi();
        for (var j = 0u; j < 5u; j++) {
            let lo = min(fold_r[j], fold_r[j + 1u]);
            let hi = max(fold_r[j], fold_r[j + 1u]);
            let width = hi - lo;
            let inside = clamp((rho - lo) / px + 0.5, 0.0, 1.0) * clamp((hi - rho) / px + 0.5, 0.0, 1.0);
            if inside > 0.0 {
                // the path through the sheet: its own length along the ray over the length it shows
                let rise = fold_z[j + 1u] - fold_z[j];
                let path = min(sqrt(width * width + rise * rise) / max(width, 0.5 * line), AU_PILE);
                // across the sheet, 0 at one fold and 1 at the other: fuller toward its folds, as a pleat is
                let s = clamp((rho - lo) / max(width, 1e-5), 0.0, 1.0);
                let pleat = 1.0 + 0.9 * ((2.0 * s - 1.0) * (2.0 * s - 1.0) - 0.33);
                // alternate sheets turn their backs
                let face = select(1.0, 0.7, (j & 1u) == 1u);
                // a sheet stretched wide thins: its two edges' ellipses differ by a quarter of |qa - qb|, q = (n.xy)^2
                let na = rings[j].n.xy;
                let nb = rings[j + 1u].n.xy;
                let apart = 0.25 * length(vec2f(na.x * na.x - na.y * na.y, 2.0 * na.x * na.y)
                    - vec2f(nb.x * nb.x - nb.y * nb.y, 2.0 * nb.x * nb.y));
                let stretch = 2.0 * AU_THIN / (apart + AU_THIN);
                // the rays stream along the sheet: each sheet its own way and pace on the ambient clock, faster on
                // the voice's, and all one way with the spectrum on thinking's
                let way = select(-1.0, 1.0, (j & 1u) == 1u);
                let drift = way * (0.6 + 0.8 * au_hash(j).x) * (0.012 * t + 0.03 * P_drive()) + 0.35 * P_spin();
                let x = turn + drift + way * AU_SLANT * (s - 0.5);
                let surge = au_comb(x, AU_SURGE_CELLS, 11u + j);
                let ray = au_comb(x + 0.37, AU_RAY_CELLS, 23u + j);
                let fibre = 1.0 - abs(2.0 * au_comb(x - 0.5 * drift, AU_FIBRE_CELLS, 37u + j) - 1.0);
                let comb = 0.6 * fibre * fibre + sharp * (fibre * fibre - AU_FIBRE_MEAN);
                let rays = (0.4 + 1.2 * surge) * (0.5 + ray * ray) * (0.7 + comb * fibres) / 0.9;
                veil += path * inside * pleat * face * stretch * rays;
            }
        }
        veil *= P_veil() * intensity / 0.48;
    }

    // The spectrum at this pixel: upstream's conic gradient starts at its angle and runs clockwise; warm at the top,
    // swaying with the clocks. Thinking turns it round on the spin clock, faded in by the thinking weight.
    let angle = -0.5 * AU_PI - 0.35 + P_drift() * (0.5 * sin(t * 0.07) + 0.4 * sin(drive * 0.2));
    let clockwise = -atan2(uv.y, uv.x);
    let o = (clockwise - angle) / AU_TAU;
    let ramp = au_ramp();
    let wide = P_wide();
    var color = opal_spectrum(ramp, o, P_hue(), P_chroma(), wide);
    if work > 0.001 {
        color = mix(color, opal_spectrum(ramp, o - P_spin(), P_hue(), P_chroma(), wide), work);
    }

    // The hot spot: white pooled low on the left, swept round twice a turn while thinking.
    let spin_at = 2.3 + 0.25 * sin(t * 0.21);
    let hot_r = radius * (0.5 + 0.25 * work) * P_spec_size();
    let hot_a = (0.5 + 0.35 * (P_lift() * voice) + 0.4 * work) * P_spec() * lit;
    let rest_spot = vec2f(cos(spin_at), -sin(spin_at)) * radius;
    let swept = spin_at + 2.0 * AU_TAU * P_spin();
    let work_spot = vec2f(cos(swept), -sin(swept)) * radius;
    let hot = mix(opal_hot(length(uv - rest_spot) / hot_r), opal_hot(length(uv - work_spot) / hot_r), work);

    let core_a = 0.7 * lit * (0.75 + 0.25 * intensity) * P_core() * core;
    let outer_a = 0.16 * intensity * lit * outer;
    let inner_a = 0.22 * intensity * lit * inner;
    let spot_a = hot_a * hot * spot_mask;
    let lit_px = opal_light(color, glow + veil, core_a, outer_a, inner_a, spot_a);
    let light = lit_px.rgb;
    let light_a = lit_px.a;

    // The glass under it (the registry's body, a disc of P_glass()), its rim a touch darker; the light adds onto it.
    let edge = 2.0 / m;
    let glass_rho = length(uv);
    let ground = (1.0 - sstep(P_glass() - edge, P_glass() + edge, glass_rho)) * P_ground();
    let rim = clamp(glass_rho / max(P_glass(), 0.01), 0.0, 1.0);
    let idle_w = 1.0 - clamp(P_listen() + work + P_talk(), 0.0, 1.0);
    let tone = AU_GLASS_IDLE * idle_w + AU_GLASS_LISTEN * P_listen() + AU_GLASS_THINK * work + AU_GLASS_TALK * P_talk();
    let a = clamp(ground + light_a * (1.0 - ground), 0.0, 1.0);
    // premultiplied: no channel past the alpha, but a P3 surface's extended values a tenth past it
    let reach = a * (1.0 + 0.1 * wide);
    var rgb = min(tone * (1.15 - 0.3 * rim) * ground + light, vec3f(reach));
    // The mic off: the light greys toward the face's warm grey at its own brightness.
    let grey = AU_GREY * (dot(rgb, vec3f(0.2126, 0.7152, 0.0722)) / 0.4401);
    rgb = mix(rgb, min(grey, vec3f(a)), 0.9 * P_mute());
    return vec4f(rgb, a);
}

// Mercury (this repository's own, MIT): a ball of heavy liquid mercury inside a glass shell.
//
// How it was made: a public liquid-chrome orb demo with no licence was watched as a film only, to name the effect
// wanted (thick liquid metal, big soft blobs reshaping behind glass); none of its code, numbers or images were used.
// Every number below was chosen on this crate's own renders (style_clip's frames) and says what it does.
//
// - The liquid: five soft mounds of mercury, each a gaussian bump on its own slow closed path, summed and pushed
//   through a threshold: where the sum is high the liquid stands as a thick domed mass with a rounded shoulder, as
//   mercury does under its surface tension; where two mounds near each other the sum between them crosses the threshold
//   and they join by a neck, and part again as they drift (a bead pinches off the mass and is taken back). The mounds
//   keep their size and weight: nothing swells, breathes or pulses, the shapes change only because the mounds move.
// - The mix: the mounds are looked up through a slow stir (twists that turn rings rigidly, so the liquid keeps its
//   area), which shears round mounds into commas and folds, the way a slow laminar stir draws out a heavy liquid. A
//   long swell crosses the surface so the reflections keep sliding even where a mass sits still.
// - Chrome: the surface (the ball's own roundness plus the relief's slope) mirrors a made-up photo studio: bright
//   in front of the ball and dark behind it, a big soft box behind the camera, a tall cool strip at the right and a
//   low strip behind. A mirror shows nothing of its own, so metal reads as metal by that room bending over it:
//   near-white tops, the box's sharp edge sliding across them, dark shoulders with a thin lit line inside.
// - Glass: the shell, unchanged (a pale band, its inner edge catching light, a bright line inside the rim, a glow).
// - States, by the weights: live, the mix runs on the ambient clock (which never waits for a voice, so it moves with
//   nobody talking: 1.2 clock seconds a real second, see mc_clock); the flow clock adds to it and follows the voice, so
//   thinking and speaking mix faster; the voice also raises a fine chop on the surface and each onset stirs one place a
//   little more. At rest (Idle, Reduce Motion) both clocks stop and the picture holds. The ball never changes size and
//   its light never swings.
// - Premultiplied output.

// The proportions, chosen by eye on this crate's renders: where the liquid ends, where the glass band starts, where
// its bright edge line runs (fractions of the ball's radius).
const MC_CORE: f32 = 0.88;
const MC_SHELL: f32 = 0.893;
const MC_EDGE: f32 = 0.982;
// The sum of the mounds at which the liquid stands up (a lone mound is 1 at its middle, so half its height: a lone
// mound stands about five sixths as wide as its bump), and how wide the shoulder is in that sum (narrow: a rounded
// edge a few pixels wide at 128 px, not a slope).
const MC_STAND: f32 = 0.5;
const MC_SHOULDER: f32 = 0.035;

fn mc_sq(x: f32) -> f32 {
    return x * x;
}

// The level the state reads: the user's while listening, the agent's while speaking, a little of both otherwise.
fn mc_level() -> f32 {
    let rest = 1.0 - clamp(P_listen() + P_talk(), 0.0, 1.0);
    return clamp(u.input_level * P_listen() + u.output_level * (P_talk() + 0.3 * rest), 0.0, 1.0);
}

// The mix's clock, in seconds. While the orb is live the driver advances the ambient clock (u.time) by half a
// second for every real second, so 2.4 times it runs at 1.2 clock seconds a real second with nobody talking (slow
// enough to read as heavy, fast enough that a mass has visibly changed shape two seconds in). The flow clock adds
// the state's and the voice's extra: the driver runs it at a tenth of the state's flow rate in silence and at all
// of it at full voice. Both stop at rest.
fn mc_clock() -> f32 {
    return 2.4 * u.time + P_flow();
}

// A twist: p turned about c by an angle that fades as a gaussian of its distance from c (width r). Each ring about c
// turns rigidly, so the map keeps every area: a stir of an incompressible liquid. Neighbouring rings turn by different
// angles, which is the shear that draws a round mound into a comma.
fn mc_twist(p: vec2f, c: vec2f, r: f32, angle: f32) -> vec2f {
    let d = p - c;
    let a = angle * exp(-dot(d, d) / (r * r));
    let cs = cos(a);
    let sn = sin(a);
    return c + vec2f(cs * d.x - sn * d.y, sn * d.x + cs * d.y);
}

// Where the liquid now at p is looked up: the stir. A broad swing about the centre (the middle turns up to 50 degrees
// one way and back over about 50 s, the rim hardly at all) and one eddy half way out, wandering on a path of over a
// minute and swinging on a period of about 37 s. An onset twists a little more opposite the eddy and fades with the
// kick. Closed forms of the clock: the mix never winds up into noise however long the orb lives.
fn mc_stir(p: vec2f, t: f32, stir: f32, kick: f32) -> vec2f {
    var q = mc_twist(p, vec2f(0.0), 0.8, stir * 0.87 * sin(0.125 * t + 0.5));
    let c = 0.42 * vec2f(cos(0.07 * t + 1.0), sin(0.09 * t + 2.6));
    q = mc_twist(q, c, 0.45, stir * 0.8 * sin(0.17 * t + 4.0));
    return mc_twist(q, -c, 0.35, -0.3 * kick);
}

// One mound at q: a gaussian bump of the given width on a closed path about the centre that reaches `reach` of the
// liquid's radius. Its two axes run on different slow rates, set by its place i in the family (a full loop takes
// between 23 s and 73 s), so no arrangement comes back within minutes; the start phases spread the family round the
// ball.
fn mc_mound(q: vec2f, t: f32, fi: f32, reach: f32, width: f32) -> f32 {
    let c = reach * vec2f(
        cos((0.13 + 0.037 * fi) * t + 2.4 * fi + 0.3),
        sin((0.17 - 0.021 * fi) * t + 1.7 * fi + 1.1)
    );
    let d = q - c;
    return exp(-dot(d, d) / (width * width));
}

// The sum of the five mounds: one big mass that roams the middle, and four smaller ones, each smaller and
// further out than the last (the smallest a bead about half the big one's width, out near the glass), so the beads
// part from the mass and are taken back.
fn mc_mounds(q: vec2f, t: f32) -> f32 {
    return mc_mound(q, t, 0.0, 0.44, 0.46)
        + mc_mound(q, t, 1.0, 0.50, 0.40)
        + mc_mound(q, t, 2.0, 0.56, 0.34)
        + mc_mound(q, t, 3.0, 0.58, 0.29)
        + mc_mound(q, t, 4.0, 0.60, 0.25);
}

// The surface's height at p and how much of the liquid stands there (0 the low liquid, 1 a mass).
fn mc_surface(p: vec2f, t: f32, stir: f32, kick: f32, level: f32) -> vec2f {
    let q = mc_stir(p, t, stir, kick);
    let f = mc_mounds(q, t);
    let stand = 1.0 / (1.0 + exp(-(f - MC_STAND) / MC_SHOULDER));
    // the long swell: three wave trains about a mass's width long, crossing at wide angles and travelling slowly
    // (a crest takes 15 s to 23 s to pass), carried by the stir so they shear with the liquid
    var swell = 0.088 * sin(dot(q, vec2f(3.1, 1.4)) + 0.41 * t)
        + 0.064 * sin(dot(q, vec2f(-2.2, 3.9)) - 0.33 * t + 1.7)
        + 0.040 * sin(dot(q, vec2f(4.6, -4.1)) + 0.27 * t + 4.2);
    // the voice's chop: two finer crossing trains (four or so crests across the ball), their height the level's,
    // running a few times faster than the swell: the surface trembles while a voice is on it
    swell += level * (0.016 * sin(dot(q, vec2f(8.0, 4.5)) - 2.1 * t) + 0.013 * sin(dot(q, vec2f(-5.0, 8.5)) + 1.7 * t));
    // a mass stands a third of a unit proud and domes up to 0.6 more where the mounds pile deeper (the dome is what
    // lets each mass mirror the whole room, bright side to dark side); the swell is a little fuller on the masses
    let h = stand * (0.35 + 0.6 * tanh(f - MC_STAND)) + swell * (0.7 + 0.3 * stand);
    return vec2f(h, stand);
}

// One rectangular light: how much of it the direction d sees. The light faces the origin from `axis`, upright, its
// half-width and half-height given as tangents; `fe` is the softness of its edge.
fn mc_box(d: vec3f, axis: vec3f, half: vec2f, fe: f32) -> f32 {
    let k = dot(d, axis);
    let right = normalize(cross(vec3f(0.0, 1.0, 0.0), axis));
    let top = cross(axis, right);
    let at = vec2f(dot(d, right), dot(d, top)) / max(k, 0.05);
    let inside = sstep(half.x + fe, half.x - fe, abs(at.x)) * sstep(half.y + fe, half.y - fe, abs(at.y));
    return inside * sstep(0.0, 0.15, k);
}

// The studio the mercury mirrors (y up, z toward the viewer). The room is bright in front of the ball and dark
// behind it (a surface facing the viewer shows pale silver, short of white so the lights still read on it; a
// shoulder turned away shows the dark: every mass gets its dark outline), half as bright again overhead and half as
// dim underfoot, with a darker floor band low down. Three lights: a big soft
// box behind the camera, up and to the left, whose edge slides over a top as it tips; a tall narrow cool strip at
// the right, the long thin glints; a long low strip behind the ball, the lit line inside a dark shoulder.
fn mc_studio(d: vec3f, fe: f32) -> vec3f {
    var l = mix(0.20, 0.86, sstep(-0.8, 0.15, d.z)) + 0.5 * d.y;
    let low = d.y + 0.62;
    l *= 1.0 - 0.5 * sstep(fe, -fe, low) * sstep(-0.9, 0.0, low);
    // the room itself is neutral grey (no tint of its own): every colour in the picture is the state's metal and
    // film colours, so teal, violet and amber each read as that metal and not as that metal in a blue room
    var col = vec3f(max(l, 0.0));
    col += mc_box(d, normalize(vec3f(-0.30, 0.42, 0.86)), vec2f(0.75, 0.42), fe) * vec3f(0.7) * (0.85 + 0.3 * d.y);
    col += mc_box(d, normalize(vec3f(0.90, 0.12, 0.42)), vec2f(0.09, 0.80), fe) * vec3f(1.05, 1.3, 1.65);
    col += mc_box(d, normalize(vec3f(0.15, -0.42, -0.90)), vec2f(1.10, 0.12), fe) * vec3f(1.4, 1.47, 1.54);
    return col;
}

fn mc_film(phase: f32) -> vec3f {
    let w = vec3f(0.5) + 0.5 * cos(6.2831853 * (vec3f(phase) + vec3f(0.0, 0.333, 0.667)));
    return (C_cyan() * w.x + C_cobalt() * w.y + C_violet() * w.z) / max(w.x + w.y + w.z, 1e-3);
}

fn mc_chrome(p: vec2f, rn: f32, level: f32, pixel: f32) -> vec3f {
    let motion = 1.0 - u.still;
    let t = mc_clock();
    // thinking stirs a little deeper as well as faster
    let stir = P_stir() * (1.0 + 0.1 * P_think());
    let kick = P_kick() * motion;
    // the surface and its slope by a small difference (the stir moves neighbours differently)
    let e = 0.005;
    let here = mc_surface(p, t, stir, kick, level);
    let hx = mc_surface(p + vec2f(e, 0.0), t, stir, kick, level).x;
    let hy = mc_surface(p + vec2f(0.0, e), t, stir, kick, level).x;
    let grad = vec2f(hx - here.x, hy - here.x) / e;
    let stand = here.y;
    // the ball's own roundness (gentle: most of the liquid faces the viewer) plus the relief: the mirror's normal
    let z = sqrt(max(1.0 - rn * rn, 0.0004));
    let n = normalize(vec3f(p * 0.5 - P_relief() * 0.55 * grad, z));
    let r = reflect(vec3f(0.0, 0.0, -1.0), n);
    // the lights' edges: sharp at a large orb, softened by the pixel's size at a small one so they never alias
    let fe = 0.03 + 9.0 * pixel + 0.2 * (1.0 - P_fold());
    var env = mc_studio(r, fe);
    // pushed toward bright and dark (on the luminance, colour kept)
    let k = P_contrast();
    let lum = dot(env, vec3f(0.2126, 0.7152, 0.0722));
    let lc = clamp(lum, 0.0, 1.0);
    let curved = mix(lc, lc * lc * (3.0 - 2.0 * lc), k) + max(lum - 1.0, 0.0);
    env *= curved / max(lum, 1e-3);
    // a mirror all over, a little brighter at grazing angles
    let cosv = clamp(n.z, 0.0, 1.0);
    let fres = 0.9 + 0.1 * pow(1.0 - cosv, 5.0);
    var col = C_metal() * env * fres + vec3f(P_sheen() * 0.3 * pow(1.0 - cosv, 3.0));
    // the low liquid lies a little deeper behind the glass: a tenth dimmer, and tinted as a thin film; so are the
    // grazing edges. The tint is the film colour scaled to its brightest channel, so a pale palette (speaking's
    // amber) colours the liquid without washing it out
    col *= mix(0.9, 1.0, stand);
    let thin = clamp(0.45 * (1.0 - stand) + 0.75 * pow(1.0 - cosv, 2.5), 0.0, 1.0);
    let film = mc_film(0.35 * here.x + 1.4 * (1.0 - cosv));
    let tint = film / max(max(film.r, film.g), max(film.b, 1e-3));
    col = mix(col, col * tint * 0.95 + film * 0.08, P_film() * thin);
    // a trace of grain, fixed on the glass (it keeps the smooth gradients from banding)
    col += vec3f(P_grain() * 0.02 * (hash(floor(p * 420.0)) - 0.5));
    // a contact shadow where the liquid meets the shell
    col *= 1.0 - 0.45 * sstep(0.88, 1.0, rn);
    // compressed by a tanh, never clipped. The voice does not lift the light (a lift on every syllable is a pulse):
    // it shows as the chop and the faster mix
    return tanh3(col * P_exposure());
}

fn orb(fc: vec2f) -> vec4f {
    let m = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let level = mc_level();
    // the ball never changes size: the voice stirs the liquid and lifts its light instead
    let big = P_radius();
    let rn = length(uv) / big;
    let pixel = 2.0 / (m * big);
    // the halo past the shell
    let out = max(rn - 1.0, 0.0);
    let halo_amount = P_halo() * (0.6 * exp(-out * 11.0) + 0.5 * exp(-out * 3.5));
    let halo = C_halo() * halo_amount;
    let cover = clamp((1.0 - rn) / pixel + 0.5, 0.0, 1.0);
    if cover <= 0.0 {
        let a = clamp(halo_amount * 0.85, 0.0, 1.0);
        return vec4f(halo * 0.85, a);
    }
    // the liquid core, in its own unit disc
    let core_r = rn / MC_CORE;
    var col = vec3f(0.0);
    if core_r < 1.0 {
        col = mc_chrome(uv / (big * MC_CORE), core_r, level, pixel);
    }
    // the glass shell: a translucent milky band, lit at the top left and the bottom, over a dark gap
    let shell = sstep(MC_SHELL - pixel, MC_SHELL + pixel, rn);
    let a = atan2(uv.y, uv.x);
    let lit = 0.35 + 0.4 * max(cos(a - 2.2), 0.0) + 0.25 * max(cos(a + 1.6), 0.0);
    let band = (rn - MC_SHELL) / (1.0 - MC_SHELL);
    let glass = C_halo() * (0.55 + 0.4 * lit) * (0.55 + 0.45 * band);
    col = mix(col, glass + col * 0.25, shell * 0.88);
    // the inner edge of the shell catches a thin line of light
    col += C_halo() * 0.35 * lit * exp(-mc_sq((rn - MC_SHELL) / (1.5 * pixel + 0.004)));
    // the specular rim wire
    let wire = exp(-mc_sq((rn - MC_EDGE) / (0.9 * pixel + 0.0015)));
    col += mix(vec3f(1.0), C_halo(), 0.3) * wire * (0.55 + 0.6 * lit);
    col = min(col, vec3f(1.0));
    return vec4f(col * cover + halo * 0.85 * (1.0 - cover), max(cover, clamp(halo_amount * 0.85, 0.0, 1.0)));
}

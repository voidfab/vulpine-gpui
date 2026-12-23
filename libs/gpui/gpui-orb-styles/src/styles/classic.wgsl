// The classic disc (this repository's): the Fold. The looks the web Glyph's disc and the vellum leaves had, and the
// Fold before its light slid, are kept as written in src/fixtures/classic_signal_before_quiet,
// src/fixtures/classic_before_fold and src/fixtures/classic_before_polish; nothing of them is drawn here. Classic keeps
// its role (the plain, everyday disc a new user sees first), its drive (src/face/classic.rs) and its place in the
// registry.
//
// The one idea: a plate of blue-anodised alloy creased along the Vulpine mark's V. Every crease runs from one point
// below the centre (where the mark's V turns) to the rim, so the plate is a fan of flat shards about that point, and
// its whole shape is one number a crease: how fast that crease rises from the point. At rest only four planes show:
// a brow between the two seams, a wing each side hinged on its seam, and a chin.
//
// - Material: flat, hard-creased, satin. A disc, never a ball: nothing is round, nothing flows.
// - Light: one lamp from the upper left, and it is shared out. A plane's flat light is its own less the plate's mean
//   of it, so a plane that turns to the lamp takes its light from the others. A strip lamp lays one hard band of sheen
//   on every plane (with the brow alone carrying it, the wings were one flat ink each): a flat core with a glint
//   down its middle between two flat shoulders of shade, equal and opposite, so it carries no light of its own. Each
//   plane shows the band its own way, turned toward the plane's tilt, so it breaks at every seam; it slides across the
//   plane as the plane tips. Nothing can pulse: there is no term a voice could lift.
// - Ink: five inks of the tint pair (the deep's shade twice, the deep, the tint, the tint's ice; a pair whose deep is
//   nearly its tint, as a theme's derived pair is, gets a deep of the tint's own at 45 %) crossed by a 2 x 2
//   ordered dither, 128 cells across the canvas at any size; and one small warm pilot where the creases meet (the
//   mark's trace).
// - Motion: the wings re-aim as a fox's ears do: each holds, then turns, on its own beat (the quiet room). A voice
//   pleats the fan, mountain and valley by turns, as deep as the level, and leans both wings to it. Thinking, one ridge
//   ticks round the fan, crease to crease. Each is a change of shape; the light is only moved about. The same motion is
//   made to travel, so the quiet room holds the eye: the beats are uneven (each ear's clock is warped) and an ear
//   sometimes stays on its side and only adjusts, so no wing comes round on a period; the seam an ear hinges on swings
//   a little ahead of the wing's tilt, so the V's arms move; the plate rocks a little on its pin while it is awake, so
//   the bands never stand still; and the fan's ribs sway with the wobble clock, which a voice speeds. At rest it is
//   still one frame, the seams true.
//
// The drive pins what this reads: the flow clock ("time"), the wobble clock ("animation"), the pose's steady
// brightness ("calm") and hub ("glow"), the level ("voice"), thinking ("furl") and speaking ("say"). The petal
// offsets, the volumes, "listen", "energy" and "open" are still pinned for a host that reads them; nothing here does.
//
// The output is the canvas's own pixel, premultiplied: display values times the limb, and the limb as alpha.

const FOLD_PI: f32 = 3.14159265358979323846;
// The fan: eighteen creases, twenty degrees apart before the shards' unevenness; crease 0 points up.
const FOLD_K: i32 = 18;
const FOLD_HALF: i32 = 9;
const FOLD_STEP: f32 = 0.34906585039886590;
// The seams are creases 2 and -2 (forty degrees each side of up); the chin lies beyond creases 8 and -8.
const FOLD_SEAM: i32 = 2;
const FOLD_CHIN: i32 = 8;
const FOLD_SEAM_ANGLE: f32 = 0.69813170079773180;
const FOLD_CHIN_ANGLE: f32 = 2.79252680319092720;
// Where the creases meet, and the plate's radius inside its bezel (the disc's radius is 1).
const FOLD_VERTEX: vec2f = vec2f(0.0, -0.36);
const FOLD_PLATE: f32 = 0.86;
// The lamp's flat light (a direction, upper left and toward the eye) and the strip lamp's run (the band lies across it).
const FOLD_LAMP: vec3f = vec3f(-0.46, 0.60, 0.655);
const FOLD_STRIP: vec2f = vec2f(-0.26, 0.966);

// sRGB display values to linear light, and back.
fn fold_linear(c: vec3f) -> vec3f {
    let lo = c * 0.0773993808;
    let hi = pow(c * 0.9478672986 + 0.0521327014, vec3f(2.4));
    return select(hi, lo, c < vec3f(0.04045));
}

fn fold_display(l: vec3f) -> vec3f {
    let c = clamp(l, vec3f(0.0), vec3f(1.0));
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3f(0.0031308));
}

// A crease's number in -9..8 (the fan closes on itself: 9 is -9).
fn fold_wrap(k: i32) -> i32 {
    let m = (k + FOLD_HALF) % FOLD_K;
    return select(m, m + FOLD_K, m < 0) - FOLD_HALF;
}

// Crease k's angle from up at rest, clockwise: the fan is uneven (shards, not slices); the crown, the seams and the chin are true.
// A table, crease -9 first: (k + j) x FOLD_STEP with j = hash(k, 42) x 0.55, and 0 at the crown (0), the seams (2 and
// -2) and the chin (8 and beyond). The angles never change, so no pixel works them out (classic_fold_tests holds the
const FOLD_ANGLE: array<f32, 18> = array<f32, 18>(
    -3.14159250, -2.79252672, -2.33748865, -1.94466364, -1.61756504, -1.33857131,
    -0.951100349, -0.698131680, -0.170766622, 0.00000000, 0.387607604, 0.698131680,
    1.15555060, 1.42448020, 1.78092265, 2.18765593, 2.47616339, 2.79252672,
);

// How far crease k may sway from its rest angle, radians, crease -9 first: 0.09, or 0.36 of the narrower gap
// beside it where that is less (crease -1, hard by the crown); the crown, the seams and the chin do not sway (the
// seams swing on the ears' beats instead, by FOLD_SWING). With these no two creases can meet (classic_fold_tests
// holds the table to the rule and the fan to its order).
const FOLD_SWAY: array<f32, 18> = array<f32, 18>(
    0.0, 0.0, 0.09, 0.09, 0.09, 0.09,
    0.09, 0.0, 0.0614759839, 0.0, 0.09, 0.0,
    0.09, 0.09, 0.09, 0.09, 0.09, 0.0,
);
const FOLD_SWING: f32 = 0.09;
// Where each plane's band lies when the plane is at its awake rest (the brow, the right wing, the left wing, the
// chin), in the disc's units, and each plane's tilt along the strip lamp's run there.
const FOLD_BAND_MID: array<vec2f, 4> = array<vec2f, 4>(
    vec2f(0.0, 0.36), vec2f(0.50, -0.02), vec2f(-0.50, -0.10), vec2f(0.0, -0.70),
);
const FOLD_REST_TILT: array<f32, 4> = array<f32, 4>(0.0966, 0.49025, 0.299045, 0.52393);

// Smooth value noise along a line, 0..1 (the prelude's integer hash at whole numbers: the same on every GPU).
fn fold_noise(x: f32, seed: f32) -> f32 {
    let i = floor(x);
    let f = x - i;
    let w = f * f * (3.0 - 2.0 * f);
    return mix(hash(vec2f(i, seed)), hash(vec2f(i + 1.0, seed)), w);
}

// An alert move: settle on a pose, then re-aim: value noise eased in and out across the whole beat (an ease squeezed
// into the later 85 % of a beat, with light sliding on the wings, stood further off its 1/30 s quiet step than the
// bar). Where beat i aims: one side or the other, somewhere new each time. Within a run of three beats the sides take
// turns (a re-aim crosses over); a coin picks each run's first side, so at one run's end in two the ear stays where it
// is and only adjusts (on a strict turn and turn about, each wing's light came round every two beats).
fn fold_aim(i: f32, seed: f32) -> f32 {
    let side = gmod(i + floor(2.0 * hash(vec2f(floor(i / 3.0), seed + 100.0))), 2.0);
    return 0.34 * hash(vec2f(i, seed)) + 0.66 * side;
}

fn fold_dwell(x: f32, seed: f32) -> f32 {
    let i = floor(x);
    let w = sstep(0.0, 1.0, x - i);
    return mix(fold_aim(i, seed), fold_aim(i + 1.0, seed), w);
}

// The fold's pose this frame: the brow's tip, the plate's turn side to side, each wing's fold on its seam and that
// seam's angle from up, and what pleats and ticks.
struct FoldPose {
    tip: f32,
    yaw: f32,
    ear_l: f32,
    ear_r: f32,
    seam_l: f32,
    seam_r: f32,
    awake: f32,
    voice: f32,
    furl: f32,
    time: f32,
    anim: f32,
}

fn fold_pose() -> FoldPose {
    let t = P_time();
    // Awake: the pose's steady brightness says so (idle and the mic off lie flat and still).
    let awake = sstep(0.34, 0.6, P_calm());
    // A voice heard pleats the plate a little; the plate's own voice pleats it whole.
    let v = P_voice() * mix(0.45, 1.0, P_say());
    let rest = -(0.30 + 0.18 * awake);
    var p: FoldPose;
    // Each ear's beat runs on its own warped clock, so no two holds are as long (the warp is slow and shallow: the
    // clock never runs back).
    let beat_l = t * 1.5 + 0.2 + 0.9 * (fold_noise(t * 0.37, 51.0) - 0.5);
    let beat_r = t * 1.17 + 0.4 + 0.9 * (fold_noise(t * 0.29 + 3.3, 53.0) - 0.5);
    p.ear_l = rest - awake * (0.50 * (fold_dwell(beat_l, 11.0) - 0.5) + 0.30 * (fold_noise(t * 1.6, 41.0) - 0.5)) - 0.16 * v;
    p.ear_r = rest - awake * (0.50 * (fold_dwell(beat_r, 23.0) - 0.5) + 0.30 * (fold_noise(t * 1.6 + 7.7, 43.0) - 0.5)) - 0.16 * v;
    // The hinge leads and the plane follows: a seam swings toward its ear's next aim an eighth of a beat early.
    p.seam_l = FOLD_SEAM_ANGLE + awake * FOLD_SWING * 2.0 * (fold_dwell(beat_l + 0.12, 11.0) - 0.5);
    p.seam_r = FOLD_SEAM_ANGLE + awake * FOLD_SWING * 2.0 * (fold_dwell(beat_r + 0.12, 23.0) - 0.5);
    p.tip = 0.10 + awake * 0.22 * (fold_noise(t * 1.1, 37.0) - 0.5) - 0.12 * P_furl();
    // The plate rocks on its pin while it is awake: a slow turn side to side under the lamp, less while it thinks
    // (the flow clock runs four times as fast there).
    p.yaw = awake * 0.18 * (fold_noise(t * 0.55 + 2.1, 47.0) - 0.5) * (1.0 - 0.6 * P_furl());
    p.awake = awake;
    p.voice = v;
    p.furl = P_furl();
    p.time = t;
    p.anim = P_animation();
    return p;
}

// The fold at rest along the direction phi: the brow's plane between the seams, a wing's plane beyond each.
fn fold_macro(phi: f32, p: FoldPose) -> f32 {
    let a = abs(phi);
    let lam = select(p.ear_l, p.ear_r, phi >= 0.0);
    let seam = select(p.seam_l, p.seam_r, phi >= 0.0);
    return p.tip * cos(phi) + p.yaw * sin(phi) + select(0.0, lam * sin(a - seam), a > seam);
}

// Crease i's angle from up this frame (i from 0, crease -9 first): the seams where their ears have swung them, the
// fan's other ribs swaying about their rest angles, a slow wave round the fan on the wobble clock (which a voice
// speeds); the crown and the chin true.
fn fold_angle(i: i32, p: FoldPose) -> f32 {
    if i == FOLD_HALF + FOLD_SEAM {
        return p.seam_r;
    }
    if i == FOLD_HALF - FOLD_SEAM {
        return -p.seam_l;
    }
    let sway = 2.0 * (fold_noise(f32(i - FOLD_HALF) * 0.45 - p.anim * 1.2, 7.0) - 0.5);
    return FOLD_ANGLE[i] + FOLD_SWAY[i] * p.awake * sway;
}

// How fast crease k (at the angle phi) rises from the vertex: the whole state of the sheet.
fn fold_crease(k: i32, phi: f32, p: FoldPose) -> f32 {
    let kk = fold_wrap(k);
    let fk = f32(kk);
    // The chin is one plane through the two wings' last creases; its middle crease (straight down) lies in it.
    var m = fold_macro(phi, p);
    if kk == -FOLD_HALF {
        m = (fold_macro(FOLD_CHIN_ANGLE, p) + fold_macro(-FOLD_CHIN_ANGLE, p)) / (2.0 * cos(FOLD_PI - FOLD_CHIN_ANGLE));
    }
    // The voice: the fan pleats, mountain and valley by turns, as deep as the level; the depth travels round the fan
    // and every shard keeps a little of its own mind. Zero mean: light is moved, never added.
    let alt = select(-1.0, 1.0, (kk & 1) == 0);
    let env = 0.35 + 0.65 * fold_noise(fk * 0.37 - p.anim * 1.6, 3.0);
    let own = (fold_noise(p.anim * 2.3 + hash(vec2f(fk, 977.0)) * 40.0, 5.0) - 0.5) * 2.0;
    let hush = select(1.0, 0.35, kk == -FOLD_HALF);
    let pleat = p.voice * hush * (0.30 * alt * env + 0.16 * own);
    // Thinking: one ridge ticks round the fan, crease to crease (hold, then step), a fading one behind it.
    let b = p.time * 1.25;
    let pos = floor(b) + sstep(0.45, 1.0, b - floor(b));
    let d = gmod(fk - pos + f32(FOLD_HALF), f32(FOLD_K)) - f32(FOLD_HALF);
    let hand = max(1.0 - abs(d), 0.0) + 0.45 * max(1.0 - abs(d + 1.0), 0.0);
    return m + pleat + p.furl * 0.34 * hand;
}

// Which of the fold's own planes shard i lies in: the brow (0), the right wing (1), the left wing (2), the chin (3).
fn fold_group(i: i32) -> i32 {
    let k = i - FOLD_HALF;
    if k >= FOLD_CHIN || k < -FOLD_CHIN {
        return 3;
    }
    if k >= FOLD_SEAM {
        return 1;
    }
    return select(0, 2, k < -FOLD_SEAM);
}

// The slope of the fold's own plane `group` (no pleat, no tick): the sheen lies on these, so a voice's pleats move no
// light in.
fn fold_slope(group: i32, p: FoldPose) -> vec2f {
    switch group {
        case 3: {
            let sr = fold_macro(FOLD_CHIN_ANGLE, p);
            let sl = fold_macro(-FOLD_CHIN_ANGLE, p);
            return vec2f((sr - sl) / (2.0 * sin(FOLD_CHIN_ANGLE)), (sr + sl) / (2.0 * cos(FOLD_CHIN_ANGLE)));
        }
        case 1: {
            return vec2f(p.yaw + p.ear_r * cos(p.seam_r), p.tip - p.ear_r * sin(p.seam_r));
        }
        case 2: {
            return vec2f(p.yaw - p.ear_l * cos(p.seam_l), p.tip - p.ear_l * sin(p.seam_l));
        }
        default: {
            return vec2f(p.yaw, p.tip);
        }
    }
}

// A shard's tone at uv: its flat light (body: the plate's level and the shard's share), the lamp's fall across the
// plate and the strip lamp's band on the fold's plane `group`, whose slope is `slope`, at the strength `band`.
fn fold_tone(body: f32, slope: vec2f, group: i32, uv: vec2f, band: f32) -> f32 {
    // Each plane shows the lamp its own way: the band lies across the lamp's run turned toward the plane's own tilt,
    // about the plane's middle, and slides along that as the plane tips.
    let axis = normalize(FOLD_STRIP + 1.2 * slope);
    let d = dot(uv - FOLD_BAND_MID[group], axis) - 0.6 * (dot(slope, FOLD_STRIP) - FOLD_REST_TILT[group]);
    // Hard light, and it keeps itself: a flat core a fifth of the disc's radius either side, a glint down its middle
    // and two flat shoulders of shade whose area is the core's and the glint's, so a band that slides moves no light
    // in or out. The edges are a short ramp for the dither.
    let c = abs(d) * 5.0;
    let core = 1.0 - sstep(0.88, 1.12, c);
    let glint = 1.0 - sstep(0.13, 0.37, c);
    let shade = (1.0 - sstep(2.48, 2.72, c)) - core;
    let sheen = core + 0.6 * glint - 0.71875 * shade;
    let fall = 0.06 * (-uv.x * 0.6 + uv.y * 0.8);
    return body + fall + 0.20 * band * sheen;
}

fn fold_ink(i: i32, c1: vec3f, c2: vec3f) -> vec3f {
    switch i {
        case 0: { return c2 * 0.10; }
        case 1: { return c2 * 0.42; }
        case 2: { return c2; }
        case 3: { return c1; }
        default: { return mix(c1, vec3f(1.0), 0.72); }
    }
}

fn orb(fc: vec2f) -> vec4f {
    let ndc = fc / u.res * 2.0 - 1.0;
    let aspect = u.res.x / max(u.res.y, 1.0);
    let uv = vec2f(ndc.x * aspect, ndc.y) / P_radius();
    let radius = length(uv);
    if radius > 1.0 {
        return vec4f(0.0);
    }
    // One pixel, in the disc's units.
    let px = 2.0 / (max(u.res.y, 1.0) * P_radius());
    let pose = fold_pose();

    // The sheet: every crease's angle and rise, every shard's slope and its flat light, and the plate's mean of that
    // light (each shard weighed by its area inside the plate).
    var angle: array<f32, 18>;
    var rise: array<f32, 18>;
    for (var i = 0; i < FOLD_K; i++) {
        angle[i] = fold_angle(i, pose);
        rise[i] = fold_crease(i - FOLD_HALF, angle[i], pose);
    }
    var plain: array<f32, 18>;
    var share: array<f32, 18>;
    var lit = 0.0;
    var area = 0.0;
    for (var i = 0; i < FOLD_K; i++) {
        let j = (i + 1) % FOLD_K;
        let a0 = angle[i];
        let a1 = angle[j] + select(0.0, 2.0 * FOLD_PI, j == 0);
        let det = sin(a0 - a1);
        let g = vec2f(rise[i] * cos(a1) - rise[j] * cos(a0), sin(a0) * rise[j] - sin(a1) * rise[i]) / det;
        plain[i] = dot(vec3f(-g.x, -g.y, 1.0), FOLD_LAMP) * inverseSqrt(dot(g, g) + 1.0);
        let mid = 0.5 * (a0 + a1);
        let vd = FOLD_VERTEX.x * sin(mid) + FOLD_VERTEX.y * cos(mid);
        let reach = -vd + sqrt(vd * vd - dot(FOLD_VERTEX, FOLD_VERTEX) + FOLD_PLATE * FOLD_PLATE);
        let w = 0.5 * reach * reach * (a1 - a0);
        share[i] = w;
        lit += plain[i] * w;
        area += w;
    }
    let mean = lit / area;
    // Flat light, shared: what a shard has over the plate's mean, held inside the inks' range. What the hold leaves
    // over (its own mean) is taken off again, and so is a little for the spread: the inks are not evenly spaced in
    // light, so a plate with more contrast would otherwise read brighter.
    var kept = 0.0;
    var spread = 0.0;
    for (var i = 0; i < FOLD_K; i++) {
        plain[i] = 0.30 * tanh(3.0 * (plain[i] - mean));
        kept += plain[i] * share[i];
        spread += plain[i] * plain[i] * share[i];
    }
    let level = 0.36 - kept / area - 0.20 * sqrt(spread / area);

    // This pixel's shard, the crease nearest it and the shard across that crease.
    let q = uv - FOLD_VERTEX;
    let rho = length(q);
    let phi = atan2(q.x, q.y);
    var here = 0;
    for (var i = 1; i < FOLD_K; i++) {
        here = select(here, i, phi >= angle[i]);
    }
    let next = (here + 1) % FOLD_K;
    let d0 = phi - angle[here];
    let d1 = angle[next] + select(0.0, 2.0 * FOLD_PI, next == 0) - phi;
    let near = select(next, here, d0 < d1);
    let there = select(next, (here + FOLD_K - 1) % FOLD_K, d0 < d1);
    let dist = rho * sin(min(min(d0, d1), 0.5 * FOLD_PI));

    let cover = clamp(0.5 + 0.5 * dist / px, 0.0, 1.0);
    // The bands lie on the fold as it stands without the voice's lean (a syllable slides no light). They are at half
    // strength while the plate speaks and fade as it pleats (the fan is the picture then): a band over a pleated shard
    // keeps its core and loses its shade to the dark inks' floor, which would lift the plate's light with the voice.
    var calm = pose;
    calm.ear_l += 0.16 * pose.voice;
    calm.ear_r += 0.16 * pose.voice;
    let band = (1.0 - 0.5 * P_say()) * (1.0 - 0.6 * pose.voice);
    let g_here = fold_group(here);
    let g_there = fold_group(there);
    var tone = mix(
        fold_tone(level + plain[there], fold_slope(g_there, calm), g_there, uv, band),
        fold_tone(level + plain[here], fold_slope(g_here, calm), g_here, uv, band),
        cover
    );

    // The crease itself. A seam always shows; a shard's crease shows only while the plate is pleated or ticking.
    let before = (near + FOLD_K - 1) % FOLD_K;
    let after = (near + 1) % FOLD_K;
    // The bend: the crease's rise over the plane through its two neighbours (the fan is uneven and sways, so by their
    // true angles).
    let gap_b = angle[near] - angle[before] + select(0.0, 2.0 * FOLD_PI, near == 0);
    let gap_a = angle[after] - angle[near] + select(0.0, 2.0 * FOLD_PI, after == 0);
    var bend = rise[near] - (rise[before] * sin(gap_a) + rise[after] * sin(gap_b)) / sin(gap_b + gap_a);
    if abs(near - FOLD_HALF) != FOLD_SEAM {
        bend *= min(pose.voice + pose.furl, 1.0);
    }
    // The line is a lip: light on the slope that faces the lamp and as much shade on the slope behind it, so a fold
    // that deepens draws its crease harder and adds no light.
    let width = 0.012 + 0.6 * px;
    let across = vec2f(cos(angle[near]), -sin(angle[near]));
    let side = select(-1.0, 1.0, near == here) * select(-1.0, 1.0, dot(across, FOLD_LAMP.xy) > 0.0);
    let lip = (dist / width) * exp(-(dist * dist) / (width * width));
    let depth = clamp(abs(bend) * 5.0, 0.0, 1.0) * sstep(0.03, 0.25, rho);
    tone += 0.18 * lip * side * select(-1.0, 1.0, bend > 0.0) * depth * (1.0 - P_small());

    // The pose's steady brightness (the state's, never the level's).
    tone = clamp(tone * (0.50 + 0.62 * P_calm()), 0.0, 1.0);

    // The plate sits in a bezel: a dark land and one hairline seam round it.
    let plate = 1.0 - sstep(FOLD_PLATE - px, FOLD_PLATE + px, radius);
    let seam_d = (radius - 0.915) / (0.008 + 0.6 * px);
    let seam = exp(-seam_d * seam_d);
    tone = mix(0.03 + 0.42 * seam * (0.3 + 0.7 * P_calm()), tone, plate);

    // Ink: five inks of the pair; between two, an ordered 2 x 2 dither on cells a 128th of the canvas.
    let c1 = fold_linear(C_color1());
    // The deep ink: the pair's, held at or under 45 % of the tint so a pair with two near-equal colours keeps five inks.
    let c2 = min(fold_linear(C_color2()), c1 * 0.45);
    let t4 = min(tone, 0.9999) * 4.0;
    let step_i = i32(floor(t4));
    let f = t4 - floor(t4);
    let lo = fold_ink(step_i, c1, c2);
    let hi = fold_ink(step_i + 1, c1, c2);
    let cell = max(1.0, floor(min(u.res.x, u.res.y) / 128.0 + 0.5));
    let bx = i32(floor(fc.x / cell)) & 1;
    let by = i32(floor(fc.y / cell)) & 1;
    let rank = select(f32(bx) * 2.0, 3.0 - f32(bx) * 2.0, by == 1);
    let threshold = (rank + 0.5) / 4.0;
    let dither = P_dither();
    var color = mix(lo, hi, f);
    if dither > 0.0 {
        let fq = sstep(0.5 - 0.5 * dither, 0.5 + 0.5 * dither, f);
        color = select(lo, hi, fq > threshold);
    }

    // The pilot: one small warm light where the creases meet, lit while the mic is live.
    let ember = fold_linear(vec3f(1.0, 0.478, 0.239));
    let pilot = (1.0 - sstep(0.035 - px, 0.035 + px, rho)) * sstep(0.08, 0.3, P_glow()) * P_pilot();
    color = mix(color, mix(ember, vec3f(1.0), 0.25), pilot);

    // A crisp limb, antialiased over a pixel at any size (the disc covers what it always covered).
    let limb = 1.0 - sstep(0.965 - px, 0.965 + px, radius);
    return vec4f(fold_display(color) * limb, limb);
}

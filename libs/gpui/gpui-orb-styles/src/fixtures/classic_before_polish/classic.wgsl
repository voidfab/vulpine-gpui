// The classic disc (this repository's): the Fold. The look the web Glyph's disc and the vellum leaves had is kept
// as written in src/fixtures/classic_signal_before_quiet and src/fixtures/classic_before_fold; nothing of it is drawn
// here. Classic keeps its role (the plain, everyday disc a new user sees first), its drive (src/face/classic.rs) and
// its place in the registry.
//
// The one idea: a plate of blue-anodised alloy creased along the Vulpine mark's V. Every crease runs from one point
// below the centre (where the mark's V turns) to the rim, so the plate is a fan of flat shards about that point, and
// its whole shape is one number a crease: how fast that crease rises from the point. At rest only four planes show:
// a brow between the two seams, a wing each side hinged on its seam, and a chin.
//
// - Material: flat, hard-creased, satin. A disc, never a ball: nothing is round, nothing flows.
// - Light: one lamp from the upper left, and it is shared out. A plane's flat light is its own less the plate's mean
//   of it, so a plane that turns to the lamp takes its light from the others; a strip lamp lays one straight band of
//   sheen across the fold's planes, broken at each seam. Nothing can pulse: there is no term a voice could lift.
// - Ink: five inks of the tint pair (the deep's shade twice, the deep, the tint, the tint's ice; a pair whose deep is
//   nearly its tint, as a theme's derived pair is, gets a deep of the tint's own at 45 %) crossed by a 2 x 2
//   ordered dither, 128 cells across the canvas at any size; and one small warm pilot where the creases meet (the
//   mark's trace).
// - Motion: the wings re-aim as a fox's ears do: each holds, then turns, on its own beat (the quiet room). A voice
//   pleats the fan, mountain and valley by turns, as deep as the level, and leans both wings to it. Thinking, one
//   ridge ticks round the fan, crease to crease. Each is a change of shape; the light is only moved about.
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

// Crease k's angle from up, clockwise: the fan is uneven (shards, not slices); the crown, the seams and the chin are true.
// A table, crease -9 first: (k + j) x FOLD_STEP with j = hash(k, 42) x 0.55, and 0 at the crown (0), the seams (2 and
// -2) and the chin (8 and beyond). The angles never change, so no pixel works them out (classic_fold_tests holds the
// table to the formula).
const FOLD_ANGLE: array<f32, 18> = array<f32, 18>(
    -3.14159250, -2.79252672, -2.33748865, -1.94466364, -1.61756504, -1.33857131,
    -0.951100349, -0.698131680, -0.170766622, 0.00000000, 0.387607604, 0.698131680,
    1.15555060, 1.42448020, 1.78092265, 2.18765593, 2.47616339, 2.79252672,
);

fn fold_angle(k: i32) -> f32 {
    return FOLD_ANGLE[fold_wrap(k) + FOLD_HALF];
}

// Smooth value noise along a line, 0..1 (the prelude's integer hash at whole numbers: the same on every GPU).
fn fold_noise(x: f32, seed: f32) -> f32 {
    let i = floor(x);
    let f = x - i;
    let w = f * f * (3.0 - 2.0 * f);
    return mix(hash(vec2f(i, seed)), hash(vec2f(i + 1.0, seed)), w);
}

// An alert move: hold a pose, then re-aim. Value noise whose ease is squeezed into the later part of each beat.
// Where beat i aims: one side on even beats, the other on odd ones, somewhere new each time. Every re-aim crosses over,
// so none is a twitch and none a lurch.
fn fold_aim(i: f32, seed: f32) -> f32 {
    let odd = i - 2.0 * floor(i * 0.5);
    return 0.38 * hash(vec2f(i, seed)) + 0.62 * odd;
}

fn fold_dwell(x: f32, seed: f32) -> f32 {
    let i = floor(x);
    let w = sstep(0.15, 1.0, x - i);
    return mix(fold_aim(i, seed), fold_aim(i + 1.0, seed), w);
}

// The fold's pose this frame: the brow's tip, each wing's fold on its seam, and what pleats and ticks.
struct FoldPose {
    tip: f32,
    ear_l: f32,
    ear_r: f32,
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
    p.ear_l = rest - awake * (0.50 * (fold_dwell(t * 2.2 + 0.2, 11.0) - 0.5) + 0.30 * (fold_noise(t * 1.6, 41.0) - 0.5)) - 0.16 * v;
    p.ear_r = rest - awake * (0.50 * (fold_dwell(t * 1.694 + 0.4, 23.0) - 0.5) + 0.30 * (fold_noise(t * 1.6 + 7.7, 43.0) - 0.5)) - 0.16 * v;
    p.tip = 0.10 + awake * 0.20 * (fold_noise(t * 1.1, 37.0) - 0.5) - 0.12 * P_furl();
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
    return p.tip * cos(phi) + select(0.0, lam * sin(a - FOLD_SEAM_ANGLE), a > FOLD_SEAM_ANGLE);
}

// How fast crease k rises from the vertex: the whole state of the sheet.
fn fold_crease(k: i32, p: FoldPose) -> f32 {
    let kk = fold_wrap(k);
    let fk = f32(kk);
    // The chin is one plane through the two wings' last creases; its middle crease (straight down) lies in it.
    var m = fold_macro(fold_angle(kk), p);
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

// The normal of the fold's own plane under shard i (no pleat, no tick): the sheen lies on these, so a voice's pleats
// move no light in.
fn fold_plane(i: i32, p: FoldPose) -> vec3f {
    let k = i - FOLD_HALF;
    var g = vec2f(0.0, p.tip);
    if k >= FOLD_CHIN || k < -FOLD_CHIN {
        let sr = fold_macro(FOLD_CHIN_ANGLE, p);
        let sl = fold_macro(-FOLD_CHIN_ANGLE, p);
        g = vec2f((sr - sl) / (2.0 * sin(FOLD_CHIN_ANGLE)), (sr + sl) / (2.0 * cos(FOLD_CHIN_ANGLE)));
    } else if k >= FOLD_SEAM {
        g = vec2f(p.ear_r * cos(FOLD_SEAM_ANGLE), p.tip - p.ear_r * sin(FOLD_SEAM_ANGLE));
    } else if k < -FOLD_SEAM {
        g = vec2f(-p.ear_l * cos(FOLD_SEAM_ANGLE), p.tip - p.ear_l * sin(FOLD_SEAM_ANGLE));
    }
    return normalize(vec3f(-g.x, -g.y, 1.0));
}

// A shard's tone at uv: its flat light (body: the plate's level and the shard's share), the lamp's fall across the
// plate and the strip lamp's band on the fold's plane n.
fn fold_tone(body: f32, n: vec3f, uv: vec2f) -> f32 {
    let yu = dot(uv, FOLD_STRIP);
    let n2 = normalize(vec2f(dot(n.xy, FOLD_STRIP), n.z));
    let l = normalize(vec2f(0.62 - yu, 1.5));
    let v = normalize(vec2f(-yu, 2.6));
    let h = normalize(l + v);
    // The band keeps its light too: a bright core between two soft shoulders of shade, equal and opposite across it,
    // so a band that slides, or leaves a plane, moves no light in or out.
    let facing = max(dot(n2, h), 0.0);
    let sheen = pow(facing, 220.0) - 0.5 * pow(facing, 55.0);
    let fall = 0.06 * (-uv.x * 0.6 + uv.y * 0.8);
    return body + fall + 0.30 * sheen;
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

    // The sheet: every crease's rise and angle, every shard's slope and its flat light, and the plate's mean of that
    // light (each shard weighed by its area inside the plate).
    var rise: array<f32, 18>;
    for (var i = 0; i < FOLD_K; i++) {
        rise[i] = fold_crease(i - FOLD_HALF, pose);
    }
    var plain: array<f32, 18>;
    var share: array<f32, 18>;
    var lit = 0.0;
    var area = 0.0;
    for (var i = 0; i < FOLD_K; i++) {
        let j = (i + 1) % FOLD_K;
        let a0 = FOLD_ANGLE[i];
        let a1 = FOLD_ANGLE[j] + select(0.0, 2.0 * FOLD_PI, j == 0);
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
    var here = clamp(i32(floor(phi / FOLD_STEP)) + FOLD_HALF, 0, FOLD_K - 1);
    if phi < FOLD_ANGLE[here] {
        here = max(here - 1, 0);
    }
    let next = (here + 1) % FOLD_K;
    let d0 = phi - FOLD_ANGLE[here];
    let d1 = FOLD_ANGLE[next] + select(0.0, 2.0 * FOLD_PI, next == 0) - phi;
    let near = select(next, here, d0 < d1);
    let there = select(next, (here + FOLD_K - 1) % FOLD_K, d0 < d1);
    let dist = rho * sin(min(min(d0, d1), 0.5 * FOLD_PI));

    let cover = clamp(0.5 + 0.5 * dist / px, 0.0, 1.0);
    var tone = mix(
        fold_tone(level + plain[there], fold_plane(there, pose), uv),
        fold_tone(level + plain[here], fold_plane(here, pose), uv),
        cover
    );

    // The crease itself. A seam always shows; a shard's crease shows only while the plate is pleated or ticking.
    let before = (near + FOLD_K - 1) % FOLD_K;
    let after = (near + 1) % FOLD_K;
    var bend = rise[near] - (rise[before] + rise[after]) / (2.0 * cos(FOLD_STEP));
    if abs(near - FOLD_HALF) != FOLD_SEAM {
        bend *= min(pose.voice + pose.furl, 1.0);
    }
    // The line is a lip: light on the slope that faces the lamp and as much shade on the slope behind it, so a fold
    // that deepens draws its crease harder and adds no light.
    let width = 0.012 + 0.6 * px;
    let across = vec2f(cos(FOLD_ANGLE[near]), -sin(FOLD_ANGLE[near]));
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

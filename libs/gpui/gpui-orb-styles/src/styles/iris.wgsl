// The Iris (this repository's): a lens aperture drawn in one fragment. Its anatomy is the Glyph's web face, a
// canvas of gradients and paths, rebuilt here as distance fields: the halo, the bezel, the core with its fibres, nine
// pinwheel blades over it, the aperture's lit rim, the bezel lip's shadow, the glass and the bezel's rims. Units are
// the face's: a 148-unit square, y down, the centre at the origin, so the numbers read as the page's.
//
// The polish is selective, one effect on one element each, every one named and tuned by hand:
//
// - SPECULAR SWEEP, the machined bezel ring only: a glint that crosses its top arc once per change of state (`sweep`,
//   `sweep_amt`), so a state change reads as light moving over metal; never on the blades or the glass.
// - FRESNEL RIM, the limbus only (the aperture's inner edge): the core is shaded as a bowl and lit at grazing angles,
//   strongest opposite the key light, so the opening reads as depth, not as a cut-out.
// - CHROMATIC FRINGE, the outer machined rim only: its red drawn a sliver outward and its blue a sliver inward (under
//   half a pixel), the lens edge of real glass.
// - PUPIL DEPTH, inside the aperture only: a soft inner shadow the blades cast on the core, offset away from the key
//   light.
// - STRIATIONS THAT CATCH THE LIGHT, the core's fibres only: the fibres facing the key light carry a glint.
// - RETICLE, the fibres only (they lie in the core, behind the blades): thinking searches (three lit arcs surge round
//   with a trailing smear, never holding, `ret_search`, `ret_angle`), listening tightens (a ring closes in on the
//   centre at each onset of the speaker's level, `ret_ring`, `ret_ring_amt`), speaking is locked (a ring and four ticks
//   snap in, `ret_lock`).
// - TARGET LOCK, the Reticulating splines' search ("a more sci-fi acquiring target/loading aesthetic"): a sweep head
//   glides round the fibres on a continuous clock (`ret_head`, fibres), each lap quicker; the fibres flare in the lock
//   red as it passes and cool behind it (a comet tail, `ret_tail`), the head is a white-hot beam with a red bloom and a
//   faint chromatic edge, a faint radar wedge trails it and twelve radar ticks catch it; each fibre it crosses fires a
//   spark that runs out along it, and four brackets slide in from behind the blades and turn into line as the laps
//   tighten, ending where the lock's ticks snap in (`face::iris::reticle::bracket`); the search hands off to the
//   speaking lock with one flash (`ret_flash`). `face::iris::reticle::heat` is the CPU form of `ir_heat`.
// - CATCHLIGHT, the glass only: one soft spot that drifts with the glance.
//
// Everything is premultiplied, composited bottom to top as the canvas does (source-over, `lighter` for the spill).
// Outside the halo nothing is drawn.
//
// The Iris lab ("explore new animations like maybe moving pitch or z axis"): the eye as stacked layers at depths (the
// glass in front, the ring as the body, the blades behind it, the core deepest), so a yaw or a pitch (`tilt_x`,
// `tilt_y`) foreshortens the disc and slides each layer by its depth (real parallax), and `dolly` leans the eye in.
// `texture` re-surfaces the blades and the ring (machined metal, ceramic, carbon weave, bioluminescent, holographic
// film), `glimmer` scales the six effects, and three lab effects sit on one element each: a lens flare on the glass,
// caustics in the core, a ring of scan-light across the blades. Every lab param's default draws the Iris exactly as
// before.
//
// The ember (and every look its own character): the Iris is lit from within. The core is a banked fire behind the
// blades; while a session is live (`fire`) its glow drifts outward through the core in slow patches (`fire_t`, a clock:
// nothing turns and nothing steps), light runs out along single fibres, and each of the nine blades catches the patch
// of ember that faces it on its inner face and its leading edge, so light walks round the aperture while the blades,
// the gaze and the opening hold still. A voice draws the fire: its clock runs quicker, and nothing brightens. At `fire`
// 0 (idle, the mic off, Reduce Motion) every pixel is the Iris as it was.

const IR_TAU: f32 = 6.28318530717958647692;
const IR_SEG: f32 = 0.69813170079773179748; // TAU / 9 blades
const IR_HALF: f32 = 0.34906585039886589874; // PI / 9
const IR_BLADE: f32 = 51.0;
const IR_BEZEL: f32 = 57.0;
const IR_EDGE: f32 = 74.0;
// The bezel's rim sits at this share of the frame's half side, where the other styles' bodies end (0.9), and the halo
// keeps the last tenth. The face's units are unchanged; only the frame's radius is mapped onto them (`ir_frame`).
const IR_FIT: f32 = 0.9;

// A frame radius (0..1 of the half side) in face units: the body (to the bezel) linear, the halo beyond it.
fn ir_frame(rho: f32) -> f32 {
    if rho <= IR_FIT {
        return rho * IR_BEZEL / IR_FIT;
    }
    return IR_BEZEL + (rho - IR_FIT) / (1.0 - IR_FIT) * (IR_EDGE - IR_BEZEL);
}
// The key light, upper left (the page's `light`, canvas radians).
const IR_LIGHT: f32 = -2.3;
// The layers' depths for the lab's parallax, in face units of slide per unit of tilt (the ring is the body, 0).
const IR_PARALLAX: f32 = 12.0;
const IR_DEPTH_GLASS: f32 = 0.5;
const IR_DEPTH_BLADES: f32 = -0.25;
const IR_DEPTH_CORE: f32 = -0.7;

// The lab's surfaces over a base colour `c` at a place `at` (face units) facing the key light by `facing` (0..1).
fn ir_texture(c: vec3f, kind: f32, at: vec2f, facing: f32, ink: vec3f, glow: f32) -> vec3f {
    if kind < 0.5 {
        return c;
    }
    let lum = dot(c, vec3f(0.299, 0.587, 0.114));
    if kind < 1.5 {
        // Ceramic: a pale glaze, even, with a broad satin highlight.
        let glaze = mix(vec3f(0.80, 0.78, 0.74), ink, 0.12);
        return glaze * (0.45 + 1.1 * lum) + vec3f(0.16) * facing * facing;
    }
    if kind < 2.5 {
        // Carbon weave: a twill of tows, each catching the light along its own direction.
        let g = at * 0.9;
        let cell = floor(g);
        let f = fract(g);
        let along = select(f.y, f.x, gmod(cell.x + cell.y, 2.0) > 0.5);
        let sheen = pow(sin(3.14159265 * along), 2.0) * (0.35 + 0.65 * facing);
        return vec3f(0.035, 0.037, 0.04) + vec3f(0.16, 0.165, 0.17) * sheen + c * 0.15;
    }
    if kind < 3.5 {
        // Bioluminescent: a dark shell with veins that glow with the core.
        let n = fbm(at * 0.18);
        let vein = 1.0 - sstep(0.0, 0.035, abs(n - 0.5));
        let glowc = mix(vec3f(0.15, 1.0, 0.75), ink, 0.25);
        return c * 0.25 + glowc * vein * (0.35 + 0.65 * min(glow, 1.2));
    }
    // Holographic film: thin-film colour by place and angle over the metal.
    let h = fract(dot(at, vec2f(0.021, 0.034)) + facing * 0.35);
    let film = 0.5 + 0.5 * cos(6.28318 * (vec3f(h) + vec3f(0.0, 0.33, 0.67)));
    return mix(c, film * (0.35 + 0.8 * lum) + c * 0.3, 0.55);
}

fn ir_over(dst: vec4f, c: vec3f, a: f32) -> vec4f {
    let k = clamp(a, 0.0, 1.0);
    return vec4f(c * k + dst.rgb * (1.0 - k), k + dst.a * (1.0 - k));
}

// The canvas's `lighter`: added light, coverage unchanged.
fn ir_add(dst: vec4f, c: vec3f, a: f32) -> vec4f {
    return vec4f(dst.rgb + c * max(a, 0.0), dst.a);
}

// Coverage of the inside of a distance field (negative inside), antialiased over `aa` units.
fn ir_fill(d: f32, aa: f32) -> f32 {
    return clamp(0.5 - d / aa, 0.0, 1.0);
}

// Coverage of a stroke `w` wide centred on a field's zero.
fn ir_stroke(d: f32, w: f32, aa: f32) -> f32 {
    return clamp((0.5 * w - abs(d)) / aa + 0.5, 0.0, 1.0) * clamp(w / aa, 0.0, 1.0);
}

// A canvas gradient's three stops (at 0, `m`, 1).
fn ir_grad3(t: f32, m: f32, a: vec4f, b: vec4f, c: vec4f) -> vec4f {
    let x = clamp(t, 0.0, 1.0);
    if x < m {
        return mix(a, b, x / m);
    }
    return mix(b, c, (x - m) / (1.0 - m));
}

fn ir_wrap(a: f32) -> f32 {
    return a - IR_TAU * floor((a + 3.14159265) / IR_TAU);
}

// How hot a fibre is with the sweep head at `head` (both in fibres round the core) and a tail `tail` fibres long: 1
// under the head, cooling behind it, warming over the one fibre ahead (face::iris::reticle::heat).
fn ir_heat(fibre: f32, head: f32, tail: f32) -> f32 {
    let behind = gmod(head - fibre, 60.0);
    let ahead = 60.0 - behind;
    let warm = select(0.0, 1.0 - ahead, ahead < 1.0);
    let reach = 1.0 - sstep(60.0 * 0.66, 59.0, behind);
    return max(exp(-behind / max(tail, 0.5)) * reach, warm * warm);
}

// The aperture's edge at angle `th`: the nine-sided opening (inradius `ap`, sides normal to rot + k * SEG) with its
// sides rounded halfway toward the circle through its corners (the page's `roundness`).
fn ir_aperture(th: f32, ap: f32, rot: f32) -> f32 {
    let u = (th - rot) / IR_SEG;
    let delta = (u - round(u)) * IR_SEG;
    let corner = ap / cos(IR_HALF);
    return mix(ap / cos(delta), corner, 0.5);
}

// The ember's radial scale, face units.
const IR_EMBER: f32 = 24.0;

// The ember's noise repeats every IR_LOOP cells along its third axis, the clock's, so the clock can wrap (the face
// wraps it where every reader of it has gone a whole number of loops, `face::iris::ember::LOOP`) and the fire never
// coarsens however long a session stays open.
const IR_LOOP: f32 = 64.0;

// Value noise in three dimensions on the prelude's integer hash (the third is the ember's clock, and loops).
fn ir_noise3(p: vec3f) -> f32 {
    let cell = floor(p);
    let i = vec3f(cell.xy, gmod(cell.z, IR_LOOP));
    let up = gmod(cell.z + 1.0, IR_LOOP);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    let near = mix(
        mix(hash3(i), hash3(i + vec3f(1.0, 0.0, 0.0)), f.x),
        mix(hash3(i + vec3f(0.0, 1.0, 0.0)), hash3(i + vec3f(1.0, 1.0, 0.0)), f.x),
        f.y
    );
    let j = vec3f(cell.xy, up);
    let far = mix(
        mix(hash3(j), hash3(j + vec3f(1.0, 0.0, 0.0)), f.x),
        mix(hash3(j + vec3f(0.0, 1.0, 0.0)), hash3(j + vec3f(1.0, 1.0, 0.0)), f.x),
        f.y
    );
    return mix(near, far, f.z);
}

// The ember's glow at angle `th` round the core and `x` out from its centre (in units of IR_EMBER face units, so the
// fire keeps its scale when the aperture opens: an opening shows more of it, it never zooms) at clock `t`: 0 dark,
// 1 glowing, half on average. Read on the circle (so it has no seam) and pushed outward by the clock: patches rise
// from the centre and leave at the blades; nothing goes round.
fn ir_ember(th: f32, x: f32, t: f32) -> f32 {
    let d = vec2f(cos(th), sin(th));
    let broad = ir_noise3(vec3f(d * 1.9 + vec2f(4.0, 9.0), x * 0.9 - t * 0.5));
    let fine = ir_noise3(vec3f(d * 4.2 + vec2f(13.0, 2.0), x * 1.7 - t * 0.85));
    return sstep(0.24, 0.76, 0.65 * broad + 0.35 * fine);
}

fn orb(fc: vec2f) -> vec4f {
    let uv = orb_uv(fc);
    // Face units, y down (the canvas's), leaned in by the dolly and foreshortened by the tilt (the lab's; 0 by default).
    let tilt = vec2f(P_tilt_x(), P_tilt_y());
    let rho = length(uv) / (1.0 + 0.1 * P_dolly());
    let leaned = vec2f(uv.x, -uv.y) * (ir_frame(rho) / max(rho, 1e-6) / (1.0 + 0.1 * P_dolly()));
    let p = vec2f(leaned.x / cos(tilt.x), leaned.y / cos(tilt.y));
    let par = vec2f(sin(tilt.x), sin(tilt.y)) * IR_PARALLAX;
    let tex = P_texture();
    let gm = P_glimmer();
    let aa = 2.0 * IR_BEZEL / IR_FIT / min(u.res.x, u.res.y) * 1.1;
    let r = length(p);
    if r > IR_EDGE {
        return vec4f(0.0);
    }
    let small = P_small() > 0.5;
    let ink = C_ink();
    let ember = C_ember();
    let field = ember * 0.1;
    let white = vec3f(1.0, 0.98, 0.94);
    let black = vec3f(0.0);
    let glow = P_glow();
    let grey = P_grey();
    let open = clamp(P_open(), 0.0, 1.15);
    let rot = P_rotation() + open * 0.7;
    let ap = IR_BLADE * (0.07 + 0.6 * open);
    let vr = ap / cos(IR_HALF);
    let look = vec2f(P_look_x(), P_look_y());
    let hot = min(1.0, 0.3 + glow * 0.6) * (1.0 - 0.45 * grey);
    let th_abs = atan2(p.y, p.x);
    let fire = P_fire();
    let fire_t = P_fire_t();

    var o = vec4f(0.0);

    // Halo: the light breathing outside the bezel.
    let halo = P_halo();
    if halo > 0.01 {
        let t = (r - (IR_BEZEL - 2.0)) / (IR_EDGE - IR_BEZEL + 2.0);
        let h = min(1.0, halo);
        let g = ir_grad3(t, 0.45, vec4f(ink, 0.34 * h), vec4f(ember, 0.14 * h), vec4f(ember, 0.0));
        o = ir_over(o, g.rgb, g.a * step(0.0, t) * ir_fill(r - IR_EDGE, aa));
    }

    // The bezel's body.
    let bz = ir_fill(r - IR_BEZEL, aa);
    if bz > 0.0 {
        let t = (p.x + p.y + 2.0 * IR_BEZEL) / (4.0 * IR_BEZEL);
        let g = ir_grad3(
            t,
            0.5,
            vec4f(mix(field, ink, 0.34), 1.0),
            vec4f(mix(field, black, 0.1), 1.0),
            vec4f(mix(field, ink, 0.12), 1.0),
        );
        let face_ring = 0.5 + 0.5 * dot(normalize(p + vec2f(1e-4)), vec2f(-0.67, -0.74));
        o = ir_over(o, ir_texture(g.rgb, tex, p, face_ring, ink, glow), bz);
    }

    if r < IR_BLADE + aa {
        // Inside the lens: everything here moves with the glance; the clip and the bezel stay.
        let q = p - look - par * IR_DEPTH_BLADES;
        let rq = length(q);
        let th = atan2(q.y, q.x);
        // The core lies deepest: under a tilt it slides the most behind the blades.
        let qc = p - look - par * IR_DEPTH_CORE;
        let rqc = length(qc);
        let thc = atan2(qc.y, qc.x);
        // The glass lies in front.
        let pg = p - par * IR_DEPTH_GLASS;
        let clip = ir_fill(r - IR_BLADE, aa);

        // The core: the light behind the blades, hot at the centre, the ember at its edge.
        let core_r = max(vr * 1.08, 9.0);
        var lens = vec4f(0.0, 0.0, 0.0, 0.0);
        {
            let t = rqc / core_r;
            var c: vec3f;
            if t < 0.16 {
                c = mix(mix(ink, white, 0.15 + 0.5 * hot), mix(ink, white, 0.2 * hot), t / 0.16);
            } else if t < 0.5 {
                c = mix(mix(ink, white, 0.2 * hot), mix(mix(ink, ember, 0.45), field, 0.25 * (1.0 - hot)), (t - 0.16) / 0.34);
            } else if t < 0.86 {
                c = mix(mix(mix(ink, ember, 0.45), field, 0.25 * (1.0 - hot)), mix(ember, field, 0.35), (t - 0.5) / 0.36);
            } else {
                c = mix(mix(ember, field, 0.35), mix(ember, field, 0.7), clamp((t - 0.86) / 0.14, 0.0, 1.0));
            }
            lens = vec4f(c, 1.0);
        }
        // EMBER: the fire's patches drift outward through the core; its white-hot centre holds.
        if fire > 0.001 {
            // The fire lies far behind the blades: it keeps its place in the bezel when the eye glances (the blades and
            // the core's own gradient slide over it), so a saccade never drags a field of bright patches across the lens.
            let e = ir_ember(th_abs, r / IR_EMBER, fire_t);
            // (it dims more than it brightens: a brightened core would amplify every change the opening makes)
            lens = vec4f(lens.rgb * mix(1.0, 0.45 + 0.8 * e, fire * sstep(0.12, 0.5, rqc / IR_EMBER)), 1.0);
        }

        // STRIATIONS: sixty fibres in the core (the page's stroma), each catching the key light where it faces it,
        // and the reticle acquiring a target along them.
        if !small && vr > 6.0 {
            // The tool search and its image on the glass share a bearing.
            let fa = thc - P_rotation() * select(0.35, 0.0, P_ret_work() > 0.0);
            let k = fa / IR_TAU * 60.0;
            let ki = round(k);
            let idx = gmod(ki, 60.0);
            let dist = abs(k - ki) * IR_TAU / 60.0 * rqc;
            let r0 = vr * (0.32 + 0.08 * gmod(idx * 7.0, 5.0) / 5.0);
            let r1 = vr * 1.05;
            let along = (rqc - r0) / (r1 - r0);
            let on = step(0.0, along) * step(along, 1.0);
            let fibre = ir_stroke(dist, 0.45, aa) * on;
            lens = vec4f(mix(lens.rgb, mix(ember, field, 0.3), 0.22 * fibre), 1.0);
            let jitter = 0.6 + 0.4 * hash(vec2f(idx, 3.7));
            let facing = pow(max(0.0, cos(ir_wrap(thc - IR_LIGHT))), 6.0);
            let bow = sin(3.14159265 * clamp(along, 0.0, 1.0));
            let glint = 0.32 * gm * facing * jitter * bow * fibre * (0.55 + 0.45 * glow);
            lens = vec4f(lens.rgb + mix(ink, white, 0.55) * glint, 1.0);
            // EMBER: light runs out along single fibres, each on its own phase. A voice only quickens the clock: it
            // lights no more fibres and none brighter.
            if fire > 0.001 {
                let lit = ir_noise3(vec3f(idx * 0.61 + 17.0, 5.5, rqc * 0.08 - fire_t * 0.9 + 11.0 * hash1(idx + 0.5)));
                let streak = sstep(0.55, 0.9, lit);
                lens = vec4f(lens.rgb + mix(ember, white, 0.6) * (0.45 * fire * streak * fibre * bow), 1.0);
            }
            // RETICLE: searching, three lit arcs a third of a turn apart sweeping round in beats, or the Reticulating
            // splines' target lock: a head gliding round the fibres, its comet tail, its beam.
            let search = P_ret_search();
            if search > 0.001 && P_ret_style() > 0.5 {
                let head = P_ret_head();
                let tail = max(P_ret_tail(), 0.5);
                // How far the laps have tightened toward the lock (the tail grows from 3 to 9 fibres).
                let acq = clamp((tail - 3.0) / 6.0, 0.0, 1.0);
                let red = C_lock();
                let x = rqc / vr;
                let band = sstep(0.18, 0.3, x) * (1.0 - sstep(0.98, 1.08, x));
                // The fibre this pixel lies on flares with its heat, white-hot near the head, red as it cools.
                let heat = ir_heat(idx, head, tail);
                let line = ir_stroke(dist, 0.7 + 0.5 * heat, aa) * band;
                let soft = exp(-(dist * dist) / (2.0 * 1.3 * 1.3)) * band;
                let hotc = mix(red, white, 0.6 * heat * heat);
                lens = vec4f(
                    mix(lens.rgb, hotc, min(1.0, 0.9 * search * heat * line)) + red * (0.32 * search * heat * soft),
                    1.0,
                );
                // The radar wedge: the tail as a continuous sweep across the band (not fibre by fibre), faint.
                let wedge = ir_heat(k, head, tail * 1.4);
                lens = vec4f(lens.rgb + red * (0.12 * search * wedge * band), 1.0);
                // The head: a beam at its own place, never a fibre's: a white-hot core, a red bloom that widens as the
                // lock tightens, its red a hair ahead and its blue a hair behind (the chromatic edge). It rides the
                // outer half of the band only, a blip on the ring, so it never reads as a hand from the hub to the rim
                // ("the second hand on a watch"); the cooling fibres behind it are the radar's fan.
                let rim = sstep(0.48, 0.64, x) * (1.0 - sstep(0.98, 1.08, x));
                let dh = (gmod(k - head + 30.0, 60.0) - 30.0) * IR_TAU / 60.0 * rqc;
                let w2 = 0.45 * 0.45;
                let dr = dh - 0.5;
                let db = dh + 0.5;
                let core = vec3f(exp(-(dr * dr) / w2), exp(-(dh * dh) / w2), exp(-(db * db) / w2));
                let bw = 2.2 + 1.6 * acq;
                let bloom = exp(-(dh * dh) / (bw * bw));
                lens = vec4f(
                    lens.rgb + (mix(red, white, 0.75) * core * 0.95 + red * bloom * (0.3 + 0.2 * acq)) * rim * search,
                    1.0,
                );
                // Radar ticks: every fifth fibre a short mark at the band's outer edge, dim until the head passes.
                let tick_on = select(0.0, 1.0, gmod(idx, 5.0) < 0.5);
                let tick = ir_stroke(dist, 0.9, aa) * sstep(0.8, 0.84, x) * (1.0 - sstep(0.95, 0.99, x)) * tick_on;
                lens = vec4f(lens.rgb + mix(red, white, 0.3) * (search * tick * (0.14 + 0.7 * heat)), 1.0);
                // SPARK ("no effects as the spin moves between fibers"): the head fires each fibre it crosses, and a
                // bead of light runs out along it over the next 2.5 fibres of the sweep and fades at the fibre's end.
                // It rides the head's continuous clock: where it is depends on how far the head has gone past the
                // fibre, never on a step.
                let past = gmod(head - idx, 60.0);
                let run = past / 2.5;
                let bead = exp(-((along - run) * (along - run)) / (0.13 * 0.13))
                    * sstep(0.0, 0.25, past) * (1.0 - sstep(0.7, 1.0, run));
                let spark = ir_stroke(dist, 0.8, aa) * on * bead;
                lens = vec4f(lens.rgb + mix(red, white, 0.7) * (0.85 * search * spark), 1.0);
                // BRACKETS: four marks at the quarters, each a radial bar capped by a short arc on its outer end, slide
                // in from behind the blades and turn into line as the laps tighten (face::iris::reticle::bracket), so
                // the lock's four ticks snap in where they arrive.
                let b_at = mix(0.98, 0.81, acq) * vr;
                let b_half = 0.11 * vr;
                let b_th = thc - 0.78539816 * (1.0 - acq);
                let b_quarter = abs(ir_wrap(b_th * 4.0)) / 4.0;
                let b_bar = ir_stroke(b_quarter * rqc, 0.55, aa) * (1.0 - sstep(b_half - 0.5, b_half + 0.5, abs(rqc - b_at)));
                let b_cap = ir_stroke(rqc - (b_at + b_half), 0.5, aa) * (1.0 - sstep(0.1, 0.14, b_quarter));
                let b_lit = max(b_bar, b_cap) * (0.35 + 0.45 * acq);
                lens = vec4f(lens.rgb + mix(red, white, 0.35) * (search * b_lit), 1.0);
            } else if search > 0.001 {
                // Each arc leads with a crisp edge and trails a longer smear, so its motion reads as a glide.
                var arcs = 0.0;
                for (var i = 0; i < 3; i++) {
                    let d = ir_wrap(thc - P_ret_angle() - f32(i) * IR_TAU / 3.0);
                    let w = select(0.34, 0.16, d > 0.0);
                    arcs += exp(-(d * d) / (2.0 * w * w));
                }
                let x = rqc / vr;
                let band = sstep(0.22, 0.42, x) * (1.0 - sstep(0.88, 1.04, x));
                let lit = 0.9 * gm * search * arcs * band * (0.3 + 0.7 * min(fibre * 2.0, 1.0));
                lens = vec4f(lens.rgb + mix(ink, white, 0.6) * lit, 1.0);
            }
            // Tightening: a ring closing in on the centre.
            let ring_amt = P_ret_ring_amt();
            if ring_amt > 0.001 {
                let rr = mix(1.0, 0.3, P_ret_ring()) * vr;
                let d = (rqc - rr) / 0.8;
                let lit = 0.95 * gm * ring_amt * exp(-d * d) * (0.45 + 0.55 * min(fibre * 2.0, 1.0));
                lens = vec4f(lens.rgb + mix(ink, white, 0.65) * lit, 1.0);
            }
            // Locked: a ring and four ticks at the quarters, pointing in. With the splines, the search hands off to it
            // with one flash: the ring blooms red-white, then settles to its ember.
            let lock = P_ret_lock();
            let flash = select(0.0, P_ret_flash(), P_ret_style() > 0.5);
            if lock > 0.001 || flash > 0.001 {
                let ring = ir_stroke(rqc - vr * 0.62, 0.55 + 1.4 * flash, aa);
                let quarter = abs(ir_wrap(thc * 4.0)) / 4.0 * rqc;
                let tick = ir_stroke(quarter, 0.6, aa) * step(vr * 0.7, rqc) * step(rqc, vr * 0.92);
                let lockc = mix(mix(ember, white, 0.55), mix(C_lock(), white, 0.5), flash);
                let lit = 0.75 * min(lock, 1.2) * max(ring, tick) + 0.6 * flash * ring;
                let d = (rqc - vr * 0.62) / (1.5 + 3.0 * flash);
                lens = vec4f(lens.rgb + lockc * lit + C_lock() * (0.35 * flash * exp(-d * d)), 1.0);
            }
        }

        // The blades shade the core's rim, so the light sits deep in the lens.
        {
            let t = (rq - vr * 0.62) / (vr * 0.4);
            let a = select(0.42, 0.25, small) * clamp(t, 0.0, 1.0) * step(rq, vr * 1.05);
            lens = vec4f(mix(lens.rgb, black, a), 1.0);
        }

        // The aperture: where the blades end.
        let edge = ir_aperture(th, ap, rot);
        let d_ap = rq - edge;

        // LAB CAUSTICS, the core only: light refracted through the fibres, drifting while the eye moves.
        let caustic = P_caustic();
        if caustic > 0.001 && d_ap < 0.0 {
            let cp = qc * 0.32;
            let t = P_lab_time();
            let w = sin(cp.x * 1.7 + t * 1.1) + sin(cp.y * 2.3 - t * 0.9) + sin((cp.x + cp.y) * 1.3 + t * 0.7)
                + sin(length(cp) * 2.1 - t * 1.6);
            let caus = pow(1.0 - abs(w) / 4.0, 10.0);
            let fall = 1.0 - sstep(0.6, 1.0, rqc / max(edge, 0.001));
            lens = vec4f(lens.rgb + mix(ink, white, 0.6) * (0.5 * caustic * caus * fall), 1.0);
        }

        // PUPIL DEPTH: the blades' soft inner shadow on the core, cast away from the key light.
        {
            let off = vec2f(cos(IR_LIGHT), sin(IR_LIGHT)) * -1.6;
            let qs = q - off;
            let ds = length(qs) - ir_aperture(atan2(qs.y, qs.x), ap, rot);
            let shade = 0.38 * (1.0 - sstep(0.0, 4.5, -ds)) * step(d_ap, 0.0);
            lens = vec4f(mix(lens.rgb, black, shade), 1.0);
        }

        // FRESNEL RIM on the limbus: the core shaded as a bowl, lit at grazing angles near the aperture's edge,
        // strongest on the side away from the key light (a rim light); the speaking pulse lifts it.
        if d_ap < 0.0 {
            let x = clamp(rq / max(edge, 0.001), 0.0, 1.0);
            let z = sqrt(max(0.0, 1.0 - x * x));
            let fres = pow(1.0 - z, 5.0);
            let back = 0.5 - 0.5 * cos(ir_wrap(th - IR_LIGHT));
            let a = (0.3 * gm * (0.5 + 0.5 * min(glow, 1.2)) * (0.6 + 0.4 * back) + 0.25 * P_pulse()) * fres;
            lens = vec4f(lens.rgb + mix(ink, white, 0.5) * a, 1.0);
        }

        // The blades: tangent lines to the aperture's inner circle, pinwheel-tiled. A point outside the opening lies
        // on the edge line that touches the circle at angle th + acos(ap / r): that angle names its blade and how far
        // across the blade it is.
        let blade = ir_fill(-d_ap, aa);
        if blade > 0.0 {
            let rr = max(rq, ap + 0.001);
            let psi = th + acos(clamp(ap / rr, -1.0, 1.0));
            let uu = (psi - rot) / IR_SEG;
            let k = floor(uu);
            let f = uu - k;
            let lever = sqrt(max(rr * rr - ap * ap, 0.0)) * IR_SEG;
            let d_next = (1.0 - f) * lever;
            let d_own = f * lever;
            let phi = rot + k * IR_SEG;
            let facing = 0.5 + 0.5 * cos(phi + IR_HALF - IR_LIGHT);
            let lit = mix(mix(field, ink, 0.3), ember, 0.18);
            let deep = mix(field, black, 0.35);
            let t = (rq - vr * 0.9) / max(IR_BLADE - vr * 0.9, 0.001);
            let g = ir_grad3(
                t,
                0.35,
                vec4f(mix(lit, ink, 0.1 + 0.2 * facing * (0.6 + 0.4 * glow)), 1.0),
                vec4f(mix(deep, lit, 0.45 + 0.4 * facing), 1.0),
                vec4f(mix(deep, lit, 0.12 + 0.28 * facing), 1.0),
            );
            var bc = ir_texture(g.rgb, tex, q, facing, ink, glow);
            // EMBER: each blade catches the patch of fire that faces it on its inner face, strongest at the aperture
            // and toward its leading edge; a blade is one flat facet, so the nine light and dim one after another.
            var caught = 0.0;
            if fire > 0.001 {
                // (by the blade's place round the ring: `phi` carries the opening's swing, `open * 0.7`, and it is
                // taken back out here, so a quick change of the opening does not sweep every blade through the fire)
                caught = fire * ir_ember(phi - open * 0.7 + IR_HALF, 1.0, fire_t - 0.12);
                // (the fall-off is the fire's own reach from the centre, not the aperture's edge: an opening aperture
                // uncovers the light, it does not carry it across the blades)
                let near = 1.0 - sstep(0.0, 1.0, (rq - 10.0) / (IR_BLADE - 10.0));
                bc += mix(ember, ink, 0.45) * ((0.04 * fire + 0.62 * caught * caught) * near * near * (0.55 + 0.45 * f));
            }
            // Blade k + 1 lies over blade k: its edge casts a soft shadow onto k.
            var shadow = 0.0;
            if small {
                shadow = 0.4 * ir_stroke(d_next, 5.0, aa);
            } else {
                shadow = 1.0 - (1.0 - 0.16 * ir_stroke(d_next, 9.0, aa)) * (1.0 - 0.16 * ir_stroke(d_next, 5.0, aa))
                    * (1.0 - 0.16 * ir_stroke(d_next, 2.4, aa));
            }
            bc = mix(bc, black, shadow);
            // A fine bright chamfer on the blade's own leading edge, brightest at the aperture.
            if !small {
                let face2 = 0.5 + 0.5 * cos(phi - IR_LIGHT);
                let s_v = ap * tan(IR_HALF);
                let reach = sqrt(max(0.0, IR_BLADE * IR_BLADE + 4.0 - ap * ap)) - ap * tan(IR_HALF);
                let te = clamp((sqrt(max(rr * rr - ap * ap, 0.0)) - s_v) / max(reach, 0.001), 0.0, 1.0);
                let ca = 0.5 * (0.35 + 0.65 * face2) * mix(1.0, 0.08, te) * (1.0 + 1.5 * caught);
                bc = mix(bc, mix(mix(ink, white, 0.3), ink, te), ca * ir_stroke(d_own, 0.7, aa));
            }
            lens = vec4f(mix(lens.rgb, bc, blade), 1.0);
        }

        // Light from the core spills over the blades' inner edges (`lighter`), lifted by the speaking pulse.
        {
            let spill_r = vr + select(16.0, 10.0, small) + glow * 6.0;
            let t = (rq - vr * 0.85) / max(spill_r - vr * 0.85, 0.001);
            let gl = min(1.2, glow) * (1.0 + 0.35 * P_pulse());
            let g = ir_grad3(t, 0.4, vec4f(ink, 0.34 * gl), vec4f(ember, 0.12 * gl), vec4f(ember, 0.0));
            let inside = step(0.0, t) * step(rq, spill_r);
            var spill = g.rgb * g.a * inside;
            // EMBER: the spill follows the fire that throws it.
            if fire > 0.001 {
                spill *= mix(1.0, 0.3 + 1.4 * ir_ember(th_abs, 1.0, fire_t - 0.06), fire);
            }
            lens = vec4f(lens.rgb + spill, 1.0);
        }

        // LAB SCAN-LIGHT, across the blades only: one thin ring of light travelling from the aperture to the ring.
        let scan = P_scan_amt();
        if scan > 0.001 && d_ap > 0.0 {
            let at = mix(edge, IR_BLADE, P_scan_at());
            let d = (rq - at) / 1.3;
            lens = vec4f(lens.rgb + mix(ink, white, 0.6) * (1.0 * scan * exp(-d * d)), 1.0);
        }

        // The aperture's lit rim.
        {
            let w = select(0.9, 3.2, small);
            let a = select(0.75, 0.9, small) * min(1.0, 0.35 + glow * 0.7);
            lens = vec4f(mix(lens.rgb, mix(ink, white, 0.35), a * ir_stroke(d_ap, w, aa)), 1.0);
        }

        // The bezel lip's inner shadow on the blades (it does not move with the glance).
        {
            let t = (r - (IR_BLADE - 7.0)) / 7.0;
            lens = vec4f(mix(lens.rgb, black, 0.55 * clamp(t, 0.0, 1.0)), 1.0);
        }

        // A second image of the search, reflected in the rangefinder glass.
        // Anchor the scale to the housing, not the wandering pupil. At icon
        // size these sights still read when the fine fibres are omitted.
        let work = P_ret_work() * max(P_ret_search(), P_ret_flash());
        if work > 0.001 {
            let hit = P_ret_flash();
            let red = C_lock();
            let light = mix(red, white, 0.61);
            let a = P_ret_head() * IR_TAU / 60.0;
            let behind = gmod(a - th_abs, IR_TAU);
            let ray = ir_wrap(th_abs - a);
            let aim = clamp((P_ret_tail() - 3.0) / 6.0, 0.0, 1.0);
            let track = mix(42.0, 34.0, aim) - hit * 2.8;
            let dr = r - track;
            let quarter = ir_wrap(th_abs * 4.0) * 0.25;
            let span = abs(quarter) * track;
            // Recessed rails, flared at the four stops. A silver needle
            // leaves a hot wake on the passing edges of the shutter.
            let notch = 1.0 - sstep(9.0, 10.0, span);
            let edge = ir_stroke(dr, max(0.7, aa * 0.78), aa);
            let endcap = ir_stroke(span - 9.0, max(0.9, aa), aa) * ir_fill(abs(dr + 1.8) - 2.2, aa);
            let groove = exp(-dr * dr / 15.0);
            let heat = exp(-behind * 1.7) + 0.5 * exp(-ray * ray * 300.0);
            let needle = ir_stroke(ray * track, max(1.15, aa), aa) * ir_fill(abs(dr) - 3.0, aa);
            let halo = exp(-ray * ray * 26.0 - dr * dr / 104.0);
            let rails = max(edge * notch, endcap);
            var sight = lens.rgb * (1.0 - groove * 0.66);
            sight += red * (edge * (0.22 + heat) + 0.46 * halo + hit * groove * 0.85);
            sight += light * (rails * (0.65 + hit) + needle);
            // Three sockets on the horizontal brackets latch in order.
            // Keep the dark channel behind each lamp even over a bright blade.
            let axis = vec2f(abs(p.x), p.y * sign(p.x));
            let pitch = max(3.65, aa * 2.35);
            let slot = clamp(round(axis.y / pitch), -1.0, 1.0);
            let dist = length(axis - vec2f(track + 4.8, slot * pitch));
            let size = max(1.05, aa * 0.76);
            let live = step(slot + 2.0, P_ret_range());
            let socket = ir_fill(dist - size - 0.85, aa);
            let lamp = ir_fill(dist - size, aa);
            sight = mix(sight, field, socket);
            sight += mix(red * 0.47, light, live) * lamp;
            // A partial answer comes in from both banks of lamps. Only
            // the last result lights the whole circumference.
            let u_pull = P_ret_pull();
            if u_pull > 0.0 {
                let receive = sin(u_pull * 0.5 * IR_TAU);
                let front = dr + 16.0 * u_pull;
                let ends = 1.0 - sstep(0.26, 0.38, abs(ir_wrap(th_abs * 2.0)) * 0.5);
                let catchment = ir_stroke(front, max(1.6, aa), aa) + 0.38 * exp(-abs(front) * 0.36);
                sight += mix(light, white, 0.65) * catchment * ends * receive;
            }
            lens = vec4f(mix(lens.rgb, sight, work), 1.0);
        }

        // The glass: one soft sheen over the lens.
        {
            let e = pg - vec2f(-8.0, -12.0);
            let ca = cos(0.6);
            let sa = sin(0.6);
            let er = vec2f(e.x * ca - e.y * sa, e.x * sa + e.y * ca);
            let ell = length(er / vec2f(IR_BLADE * 0.86, IR_BLADE * 0.62)) - 1.0;
            let t = (pg.x + pg.y + 2.0 * IR_BLADE) / (2.4 * IR_BLADE);
            let g = ir_grad3(t, 0.55, vec4f(white, 0.1), vec4f(white, 0.02), vec4f(white, 0.0));
            lens = vec4f(mix(lens.rgb, g.rgb, g.a * ir_fill(ell * IR_BLADE * 0.6, aa)), 1.0);
        }

        // CATCHLIGHT: one soft spot on the glass that drifts with the glance.
        if !small {
            let c = vec2f(-17.0, -19.0) + look * 0.3;
            let e = pg - c;
            let ca = cos(0.6);
            let sa = sin(0.6);
            let er = vec2f(e.x * ca - e.y * sa, e.x * sa + e.y * ca) / vec2f(3.8, 2.5);
            let spot = exp(-dot(er, er) * 1.6);
            lens = vec4f(mix(lens.rgb, white, min(1.0, 0.5 * gm * P_catch()) * spot), 1.0);
            // LAB FLARE, the glass only: an anamorphic streak through the catchlight and two ghosts across the centre.
            // The flare answers the iris's movement: its source follows the glance at
            // 1.1 and the tilt at 0.9, so a saccade swings the ghosts across the glass; the streak grows longer and
            // brighter the further the eye looks off centre.
            let flare = P_flare();
            if flare > 0.001 {
                let off = length(look) + 6.0 * length(tilt);
                let cf = c + look * 1.1 + par * 0.9;
                let ef = pg - cf;
                let streak = exp(-(ef.y * ef.y) / 0.8) * exp(-abs(ef.x) / (16.0 + 3.0 * off)) * (1.0 + 0.12 * off);
                let g1 = pg + cf * 0.55;
                let g2 = pg + cf * 1.1;
                let ghost1 = exp(-pow((length(g1) - 3.5) / 0.9, 2.0)) * 0.5;
                let ghost2 = exp(-dot(g2, g2) / 30.0) * 0.35;
                let tint = mix(ink, white, 0.5);
                lens = vec4f(
                    lens.rgb + (tint * streak * 0.55 + mix(ember, ink, 0.4) * ghost1 + ink * ghost2) * flare,
                    1.0,
                );
            }
        }

        o = ir_over(o, lens.rgb, clip);
    }

    // The bezel's rims: a dark seat at the blades, a bright machined edge outside, a fine inner line.
    o = ir_over(o, black, 0.7 * ir_stroke(r - (IR_BLADE + 0.6), select(1.4, 3.0, small), aa));
    {
        let t = (p.x + p.y + 2.0 * IR_BEZEL) / (4.0 * IR_BEZEL);
        let g = ir_grad3(
            t,
            0.45,
            vec4f(mix(ink, white, 0.45), 0.95),
            vec4f(mix(ink, field, 0.55), 0.55),
            vec4f(mix(ink, white, 0.1), 0.7),
        );
        let at = IR_BEZEL - select(0.6, 1.7, small);
        let w = select(1.1, 3.4, small);
        let rim_c = ir_texture(g.rgb, tex, p * 2.0, 0.5 + 0.5 * dot(normalize(p + vec2f(1e-4)), vec2f(-0.67, -0.74)), ink, glow);
        // CHROMATIC FRINGE: the outer rim's red a sliver outward, its blue a sliver inward.
        let shift = 0.35 * aa * P_fringe();
        let cov = vec3f(
            ir_stroke(r - at - shift, w, aa),
            ir_stroke(r - at, w, aa),
            ir_stroke(r - at + shift, w, aa),
        ) * g.a;
        let a = max(cov.r, max(cov.g, cov.b));
        o = vec4f(rim_c * cov + o.rgb * (1.0 - cov), a + o.a * (1.0 - a));
    }
    if !small {
        o = ir_over(o, mix(field, ink, 0.2), 0.8 * ir_stroke(r - (IR_BEZEL - 3.4), 0.6, aa));
    }

    // SPECULAR SWEEP: a glint crossing the bezel ring's top arc, once per change of state.
    let sweep = P_sweep_amt();
    if sweep > 0.001 {
        let at = IR_LIGHT - 1.4 + 2.8 * P_sweep();
        let d = ir_wrap(th_abs - at);
        let band = exp(-(d * d) / (2.0 * 0.22 * 0.22));
        let ring = clamp((r - (IR_BLADE + 1.3)) / (IR_BEZEL - IR_BLADE - 1.3), 0.0, 1.0);
        let profile = sin(3.14159265 * ring) * step(IR_BLADE + 1.3, r) * ir_fill(r - IR_BEZEL, aa);
        o = ir_add(o, mix(ink, white, 0.7), 0.55 * gm * sweep * band * profile);
    }

    return vec4f(min(o.rgb, vec3f(o.a)), o.a);
}

// Glass (MIT): a scrying glass. A ball of clear, thick glass in a dark room with light caught inside it: nets of
// caustic light on unseen shells that fall, one after another, toward a centre they never reach.
//
// The glass is a port of the vGPU glass-sculpture example's `trace_glass` and its dispersion loop
// (glass-sculpture/sculpture.wgsl, MIT, Copyright (c) 2025 Vercel, Inc., as Hyalos carries it; concept and visual
// design by Kazuyuki Chinda; the notices are libs/gpui/gpui-orb-styles/LICENSE-glass) onto the registry's face: the
// sculpture is a ball, the floor is gone (the orb floats over nothing) and the studio it bends is the style's colours.
// The light inside is this repository's own, built up by eye on this crate's renders.
//
// - The ball: a rigid unit sphere, met and left by its own formula (the example marched a distance field; a ball needs
//   none). Nothing swells, ripples or breathes: the silhouette is fixed.
// - Inside (the port): the view ray bends in, then up to three internal bounces, each exit split by Schlick's
//   Fresnel into what leaves (the studio behind) and what reflects on, then Beer-Lambert absorption over the path,
//   tinted by the glass colour.
// - Dispersion (the port): the red, green and blue paths traced at three indices of refraction, spread by
//   `dispersion`, so the light inside frays into colour toward the rim; at 0 one path is traced.
// - The studio (the port's, held still): a dim sky, a key and a rim softbox and a strip. It used to turn round the ball
//   and lift with the voice, which read as a pinwheel and a breath; now it is the fixed dark room the moving light is
//   seen against, and the key lamp has a shape (gl_pane): a crisp pane on the skin.
// - The light inside: four shells of light on their way from the wall to the centre, a quarter of the way apart, each
//   fading in as it leaves the wall and out before the centre, so the fall never ends and nothing pops. On each shell
//   lies a caustic net: the brightness light takes when a sheet of it is folded, 1 / |det(I - H)|, where H is the
//   curvature of a sum of five slow waves restricted to the shell (gl_fold; the bright curves are where the sheet folds
//   over, the determinant's zero). The view ray, already bent by the ball, meets each shell's far side, so the nets are
//   seen through the glass as a lens shows them: magnified at the middle, crowded and split into colour at the rim,
//   deeper ones smaller and dimmer.
// - States, by the weights: listening, the nets fall inward (the glass takes in); thinking, the fall all but holds and
//   alternate shells turn against each other about the line of sight (a works); speaking, they rise from the centre to
//   the wall at the voice's pace (the glass gives out). A voice folds the light tighter (more and finer curves) and
//   never brighter; an onset sends a fine shiver through the nets.
// - Clocks: the nets' own slow change runs on the ambient clock (it never waits for a voice); the fall, the rise and
//   the turn are rate params the driver integrates, so a change of pace never jumps. At rest (Idle, Reduce Motion)
//   every clock holds and the picture is a still.
// - Opaque inside its disc and antialiased at the rim: premultiplied output.

const GL_CAMERA: f32 = 4.0;
// The dim room: the share of the studio's sky that is let in (the lights keep their power).
const GL_ROOM: f32 = 0.45;
// Where the key softbox hangs.
const GL_KEY_AT: vec3f = vec3f(-0.6, 0.7, 0.4);
// The fold's floor and ceiling: |det| below this is one line's width, and a line is no brighter than this.
const GL_LINE: f32 = 0.06;
const GL_HOT: f32 = 8.0;
// How much of a shell's light reaches the eye per unit of glass between them.
const GL_HAZE: f32 = 0.25;
// How much hotter a fold's core burns than its glow (per unit of its own brightness).
const GL_CORE: f32 = 0.1;

// The level the state reads: the user's while listening, the agent's while speaking, a little of both otherwise.
fn gl_level() -> f32 {
    let rest = 1.0 - clamp(P_listen() + P_talk(), 0.0, 1.0);
    return clamp(u.input_level * P_listen() + u.output_level * (P_talk() + 0.3 * rest), 0.0, 1.0);
}

fn gl_fresnel(cosine: f32) -> f32 {
    return 0.04 + 0.96 * pow(clamp(1.0 - cosine, 0.0, 1.0), 5.0);
}

fn gl_softbox(dir: vec3f, light: vec3f, hardness: f32, power: f32) -> f32 {
    return pow(clamp(dot(dir, light), 0.0, 1.0), hardness) * power;
}

// The key lamp's own shape as the skin mirrors it: a small soft-cornered pane with a crisp edge, 1 inside it. Polished
// glass shows its lamp's shape. (Seen through the ball's inner bounces as well, it came back as one red wedge: only the
// red path reached it. It is drawn on the skin only.)
fn gl_pane(dir: vec3f) -> f32 {
    let key = normalize(GL_KEY_AT);
    let across = normalize(cross(vec3f(0.0, 1.0, 0.0), key));
    let up = cross(key, across);
    let pane = vec2f(dot(dir, across) / 0.075, dot(dir, up) / 0.105);
    let corner = length(max(abs(pane) - vec2f(0.6), vec2f(0.0)));
    return (1.0 - sstep(0.3, 0.42, corner)) * step(0.0, dot(dir, key));
}

// The studio the ball bends: a dim sky from `bottom` to `top`, a key and a rim softbox, a strip light. It
// holds still and no voice moves its lights.
fn gl_studio(dir: vec3f) -> vec3f {
    let sky = pow(clamp(dir.y * 0.5 + 0.5, 0.0, 1.0), 1.5);
    var col = mix(C_bottom(), C_top(), sky) * GL_ROOM;
    col += C_key() * gl_softbox(dir, normalize(GL_KEY_AT), 16.0, P_key());
    col += C_rim() * gl_softbox(dir, normalize(vec3f(0.8, -0.1, -0.6)), 20.0, P_rim());
    col += C_top() * gl_softbox(dir, vec3f(0.0, 1.0, 0.0), 6.0, 0.6 * GL_ROOM);
    let axis = vec2f(cos(0.6), sin(0.6));
    let strip = sstep(0.9, 1.0, abs(dot(dir.xz, axis))) * (1.0 - sstep(0.0, 0.35, abs(dir.y - 0.1)));
    col += mix(vec3f(1.0), C_key(), 0.3) * strip * 0.3;
    return col;
}

// One wave's share of the folded sheet's curvature at `d` on the unit shell: the wave `k` at `phase`, as
// amp * sin * (k^ k^T).
fn gl_wave(d: vec3f, k: vec3f, phase: f32, amp: f32) -> mat3x3f {
    let kh = normalize(k);
    let s = amp * sin(dot(d, k) + phase);
    return mat3x3f(kh * (kh.x * s), kh * (kh.y * s), kh * (kh.z * s));
}

// The caustic net at `d` on a unit shell: a sheet of light displaced by the slope of five slow waves (and two fine
// ones a voice raises) keeps its light, so where the sheet is squeezed it brightens as 1 / |det(I - H)| with H the
// waves' curvature in the shell's own plane, and where it folds over (det 0) a bright curve runs. `seed` is the
// shell's own number (each shell another net), `clock` the nets' slow change.
fn gl_fold(d: vec3f, seed: f32, clock: f32, fold: f32, fine: f32) -> f32 {
    let a = seed * 7.0;
    var m = mat3x3f(vec3f(1.0, 0.0, 0.0), vec3f(0.0, 1.0, 0.0), vec3f(0.0, 0.0, 1.0));
    m = m - gl_wave(d, vec3f(3.9, 1.8, -2.4), 0.9 * clock + 6.283 * hash1(a), fold);
    m = m - gl_wave(d, vec3f(-2.0, 4.7, 1.5), -0.7 * clock + 6.283 * hash1(a + 1.7), 0.9 * fold);
    m = m - gl_wave(d, vec3f(2.5, -1.3, 4.9), 0.6 * clock + 6.283 * hash1(a + 3.4), 0.8 * fold);
    m = m - gl_wave(d, vec3f(-5.2, -3.0, 1.7), -0.5 * clock + 6.283 * hash1(a + 5.1), 0.7 * fold);
    m = m - gl_wave(d, vec3f(1.1, 6.0, -3.5), 0.8 * clock + 6.283 * hash1(a + 6.8), 0.6 * fold);
    if fine > 0.001 {
        m = m - gl_wave(d, vec3f(11.3, -7.1, 5.9), 1.2 * clock + 6.283 * hash1(a + 8.5), fine);
        m = m - gl_wave(d, vec3f(-6.2, 12.4, -8.3), -0.9 * clock + 6.283 * hash1(a + 10.2), fine);
    }
    // the determinant in the plane the shell's normal d leaves: d . adj(m) . d (m is symmetric)
    let det = d.x * dot(cross(m[1], m[2]), d) + d.y * dot(cross(m[2], m[0]), d) + d.z * dot(cross(m[0], m[1]), d);
    let lit = max(min(1.0 / (abs(det) + GL_LINE), GL_HOT) - 1.0 / (1.0 + GL_LINE), 0.0);
    // the fold itself burns white: the curve's core is lifted over its glow
    return lit * (1.0 + GL_CORE * lit);
}

// The light inside, along the chord from `start` (on the ball) in `ray`: the four falling shells' nets where the
// chord meets each shell's far side (and, while it thinks, a share of its near side).
fn gl_inner(start: vec3f, ray: vec3f) -> vec3f {
    let motion = 1.0 - u.still;
    let level = gl_level();
    let fold = P_fold() + 0.25 * level;
    let fine = P_fine() + 0.3 * level + 0.15 * P_kick() * motion;
    // 0.4 clock seconds a real second: a net has visibly refolded two seconds in and is another net half a minute on
    let clock = 0.8 * u.time;
    let flow = P_fall() - P_rise();
    let b = dot(start, ray);
    var sum = vec3f(0.0);
    for (var j = 0; j < 4; j += 1) {
        let phase = flow + 0.25 * f32(j);
        let s = fract(phase);
        let ident = 4.0 * floor(phase) + f32(j);
        let rho = 0.07 + 0.88 * pow(1.0 - s, 1.25);
        let disc = b * b - (1.0 - rho * rho);
        if disc <= 0.0 {
            continue;
        }
        let weight = sin(3.14159265 * s) * sin(3.14159265 * s);
        // alternate shells turn against each other about the line of sight
        let turn = P_twist() * (1.0 - 2.0 * gmod(ident, 2.0));
        let c = cos(turn);
        let n = sin(turn);
        let root = sqrt(disc);
        let far = -b + root;
        var d = (start + ray * far) / rho;
        var lit = gl_fold(vec3f(c * d.x - n * d.y, n * d.x + c * d.y, d.z), ident, clock, fold, fine)
            * abs(dot(ray, d)) * exp(-GL_HAZE * far);
        let front = 0.35 * P_think();
        if front > 0.001 {
            let near = -b - root;
            d = (start + ray * near) / rho;
            lit += front * gl_fold(vec3f(c * d.x - n * d.y, n * d.x + c * d.y, d.z), ident, clock, fold, fine)
                * abs(dot(ray, d)) * exp(-GL_HAZE * near);
        }
        // a net leaves the wall in the light's own colour and deepens toward the rim light's as it falls
        sum += weight * lit * mix(C_light(), C_rim(), 0.75 * s);
    }
    return sum;
}

// `trace_glass`: refract in at `pos` on the ball, then up to three bounces inside, each exit split by Fresnel;
// Beer-Lambert over the path; the light caught inside is added along the first chord.
fn gl_trace(pos_in: vec3f, dir: vec3f, ior: f32) -> vec3f {
    var pos = pos_in;
    var ray = refract(dir, pos, 1.0 / ior);
    let caught = gl_inner(pos, ray);
    var light = vec3f(0.0);
    var through = 1.0;
    var inside = 0.0;
    for (var bounce = 0; bounce < 3; bounce += 1) {
        // a chord of the unit ball from a point on it
        let exit = -2.0 * dot(pos, ray);
        inside += exit;
        pos = normalize(pos + ray * exit);
        let inward = -pos;
        let out = refract(ray, inward, ior);
        if dot(out, out) < 0.5 {
            // total internal reflection
            ray = reflect(ray, inward);
            continue;
        }
        let r = gl_fresnel(dot(-ray, inward));
        light += gl_studio(out) * (1.0 - r) * through;
        through *= r;
        ray = reflect(ray, inward);
        if through < 0.05 {
            break;
        }
    }
    light += gl_studio(ray) * through;
    let absorb = exp(-(vec3f(1.0) - C_glass()) * inside * P_absorb());
    return light * absorb + 0.11 * P_light() * caught;
}

fn orb(fc: vec2f) -> vec4f {
    let m = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let pixel = 2.0 / m;
    // the camera's focal length puts a unit ball at `radius` of the frame
    let focal = P_radius() * sqrt(GL_CAMERA * GL_CAMERA - 1.0);
    let seen = P_radius();
    let cover = clamp((seen - length(uv)) / pixel + 0.5, 0.0, 1.0);
    if cover <= 0.0 {
        return vec4f(0.0);
    }
    let origin = vec3f(0.0, 0.0, GL_CAMERA);
    // a rim pixel past the ball reads the ball's own edge
    let at = uv * min(1.0, (seen - 0.5 * pixel) / max(length(uv), 1e-4));
    let dir = normalize(vec3f(at, -focal));
    // where the ray meets the unit ball (its closest approach for one that grazes past)
    let b = dot(origin, dir);
    let hit = -b - sqrt(max(0.0, b * b - (GL_CAMERA * GL_CAMERA - 1.0)));
    let n = normalize(origin + dir * hit);
    let mirror = gl_fresnel(-dot(dir, n));
    let reflected = gl_studio(reflect(dir, n));
    let spread = 0.02 * P_dispersion();
    var refracted: vec3f;
    if spread > 0.001 {
        refracted = vec3f(
            gl_trace(n, dir, P_ior() - spread).r,
            gl_trace(n, dir, P_ior()).g,
            gl_trace(n, dir, P_ior() + spread).b
        );
    } else {
        refracted = gl_trace(n, dir, P_ior());
    }
    var col = mix(refracted, reflected, mirror);
    // the last ring of pixels before the rim: grazing paths there bounce inside the ball and alias into speckle at one
    // sample a pixel, so the rim reads as what a grazing view sees, the studio's reflection
    col = mix(col, reflected, sstep(0.9, 1.0, length(uv) / seen));
    col += C_key() * gl_pane(reflect(dir, n)) * P_key() * 0.5;
    // the studio's light, tone-mapped into the frame
    col = vec3f(1.0) - exp(-col * P_exposure());
    return vec4f(col * cover, cover);
}

// Glass (MIT): a refractive ball. A port of the vGPU glass-sculpture example's `trace_glass` and its dispersion loop
// (glass-sculpture/sculpture.wgsl, MIT, Copyright (c) 2025 Vercel, Inc., as Hyalos carries it; concept and visual
// design by Kazuyuki Chinda; the notices are libs/gpui/gpui-orb-styles/LICENSE-glass) onto the registry's face: the
// sculpture is a ball, the floor is gone (the orb floats over nothing), and the studio it refracts turns with the `yaw`
// clock and lights with the voice. See src/styles/glass.rs.
//
// - The ball: a sphere's distance, rippled by the voice's onsets (`kick`) and swollen by its level, marched in at
//   most `steps` steps (a quantizer: no state moves it).
// - Inside: up to three internal bounces, each exit split by Schlick's Fresnel into what leaves (the studio behind)
//   and what reflects on, then Beer-Lambert absorption over the path inside, tinted by the glass colour.
// - Dispersion: the red, green and blue paths traced at three indices of refraction, spread by `dispersion`; at 0
//   one path is traced (idle, and the 64 px still).
// - The states, by the weights: listening lights the rim with the user's level; thinking turns the studio faster and
//   sweeps its strip light; speaking lights the key with the agent's level and swells the ball.
// - Clocks enter only as additive phase inside sin/cos or a rotation: nothing steps. Under `u.still` the ripple is
//   gone and the clocks hold (the driver stops them), so the face is calm and still.
// - Opaque inside its disc and antialiased at the rim: premultiplied output.

const GL_FLOOR_EPS: f32 = 0.0008;
const GL_CAMERA: f32 = 4.0;

fn gl_turn(a: f32) -> mat2x2f {
    let c = cos(a);
    let s = sin(a);
    return mat2x2f(c, s, -s, c);
}

// The level the state reads: the user's while listening, the agent's while speaking, a little of both otherwise.
fn gl_level() -> f32 {
    let rest = 1.0 - clamp(P_listen() + P_talk(), 0.0, 1.0);
    return clamp(u.input_level * P_listen() + u.output_level * (P_talk() + 0.3 * rest), 0.0, 1.0);
}

// The ball's distance: a unit sphere swollen with the level, its skin rippled by the onsets.
fn gl_distance(p: vec3f) -> f32 {
    let motion = 1.0 - u.still;
    let swell = 1.0 + P_swell() * gl_level();
    let ripple = 0.02 * P_kick() * motion
        * sin(9.0 * p.x + 3.0 * P_yaw()) * sin(9.0 * p.y - 2.0 * P_yaw()) * sin(9.0 * p.z + P_yaw());
    return length(p) - swell + ripple;
}

fn gl_normal(p: vec3f) -> vec3f {
    let e = 0.0015;
    let k = vec2f(1.0, -1.0);
    return normalize(
        k.xyy * gl_distance(p + k.xyy * e) +
        k.yyx * gl_distance(p + k.yyx * e) +
        k.yxy * gl_distance(p + k.yxy * e) +
        k.xxx * gl_distance(p + k.xxx * e)
    );
}

// The sculpture's march: from `origin` along `dir`, outside the ball (`side` 1) or inside it (-1).
fn gl_march(origin: vec3f, dir: vec3f, side: f32, limit: f32) -> f32 {
    let steps = i32(P_steps());
    var travel = 0.0;
    for (var i = 0; i < 160; i += 1) {
        if i >= steps {
            break;
        }
        let d = gl_distance(origin + dir * travel) * side;
        if d < GL_FLOOR_EPS {
            return travel;
        }
        travel += d * 0.9;
        if travel > limit {
            break;
        }
    }
    return -1.0;
}

fn gl_fresnel(cosine: f32) -> f32 {
    return 0.04 + 0.96 * pow(clamp(1.0 - cosine, 0.0, 1.0), 5.0);
}

fn gl_softbox(dir: vec3f, light: vec3f, hardness: f32, power: f32) -> f32 {
    return pow(clamp(dot(dir, light), 0.0, 1.0), hardness) * power;
}

// The studio the ball refracts: a sky from `bottom` to `top`, a key and a rim softbox, a strip light; turned by the
// `yaw` clock.
fn gl_studio(dir_in: vec3f) -> vec3f {
    let turned = gl_turn(P_yaw()) * dir_in.xz;
    let dir = vec3f(turned.x, dir_in.y, turned.y);
    let level = gl_level();
    // the voice lifts the lights gently: a refracted highlight jumps far for a small change of its power
    let key = P_key() * (0.7 + 0.45 * P_talk() * u.output_level + 0.15 * (1.0 - P_talk()));
    let rim = P_rim() * (0.7 + 0.6 * P_listen() * u.input_level + 0.15 * (1.0 - P_listen()));
    let sky = pow(clamp(dir.y * 0.5 + 0.5, 0.0, 1.0), 1.5);
    var col = mix(C_bottom(), C_top(), sky);
    col += C_key() * gl_softbox(dir, normalize(vec3f(-0.6, 0.7, 0.4)), 16.0, key);
    col += C_rim() * gl_softbox(dir, normalize(vec3f(0.8, -0.1, -0.6)), 20.0, rim);
    col += C_top() * gl_softbox(dir, vec3f(0.0, 1.0, 0.0), 6.0, 0.6);
    // the strip: a soft horizontal light that sweeps round while thinking (wide and dim: refracted, a thin one pops)
    let angle = 0.6 + 1.5 * P_sweep();
    let axis = vec2f(cos(angle), sin(angle));
    let strip = sstep(0.9, 1.0, abs(dot(dir.xz, axis))) * (1.0 - sstep(0.0, 0.35, abs(dir.y - 0.1)));
    col += mix(vec3f(1.0), C_key(), 0.3) * strip * (0.6 + 0.6 * P_think() + 0.4 * level);
    return col;
}

// `trace_glass`: refract in, then up to three bounces inside, each exit split by Fresnel; Beer-Lambert over the path.
fn gl_trace(origin: vec3f, dir: vec3f, hit: f32, ior: f32) -> vec3f {
    var pos = origin + dir * hit;
    var ray = refract(dir, gl_normal(pos), 1.0 / ior);
    var light = vec3f(0.0);
    var through = 1.0;
    var inside = 0.0;
    for (var bounce = 0; bounce < 3; bounce += 1) {
        let start = pos + ray * 0.004;
        let exit = gl_march(start, ray, -1.0, 6.0);
        if exit < 0.0 {
            light += gl_studio(ray) * through;
            through = 0.0;
            break;
        }
        inside += exit;
        pos = start + ray * exit;
        let inward = -gl_normal(pos);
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
    return light * absorb;
}

// Where a ray from `origin` along `dir` first meets a sphere of radius `r` at the centre; for a ray that misses, the
// distance of its closest approach.
fn gl_sphere_hit(origin: vec3f, dir: vec3f, r: f32) -> f32 {
    let b = dot(origin, dir);
    let c = dot(origin, origin) - r * r;
    return -b - sqrt(max(0.0, b * b - c));
}

fn orb(fc: vec2f) -> vec4f {
    let m = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let pixel = 2.0 / m;
    let level = gl_level();
    let swell = 1.0 + P_swell() * level;
    // the camera's focal length puts a unit ball at `radius` of the frame
    let focal = P_radius() * sqrt(GL_CAMERA * GL_CAMERA - 1.0);
    let seen = P_radius() * swell;
    let cover = clamp((seen - length(uv)) / pixel + 0.5, 0.0, 1.0);
    if cover <= 0.0 {
        return vec4f(0.0);
    }
    let origin = vec3f(0.0, 0.0, GL_CAMERA);
    // a rim pixel the march would miss reads the ball's own edge
    let at = uv * min(1.0, (seen - 0.5 * pixel) / max(length(uv), 1e-4));
    let dir = normalize(vec3f(at, -focal));
    var hit = gl_march(origin, dir, 1.0, 8.0);
    if hit < 0.0 {
        // a grazing ray the march ran out on: the swollen sphere's own hit, or its closest approach for a miss (a fixed
        // distance here put the point in front of the rim and speckled it)
        hit = gl_sphere_hit(origin, dir, swell);
    }
    let p = origin + dir * hit;
    let n = gl_normal(p);
    let mirror = gl_fresnel(-dot(dir, n));
    let reflected = gl_studio(reflect(dir, n));
    let spread = 0.008 * P_dispersion();
    var refracted: vec3f;
    if spread > 0.001 {
        refracted = vec3f(
            gl_trace(origin, dir, hit, P_ior() - spread).r,
            gl_trace(origin, dir, hit, P_ior()).g,
            gl_trace(origin, dir, hit, P_ior() + spread).b
        );
    } else {
        refracted = gl_trace(origin, dir, hit, P_ior());
    }
    var col = mix(refracted, reflected, mirror);
    // the last ring of pixels before the rim: grazing paths there bounce inside the ball and alias into speckle at one
    // sample a pixel, so the rim reads as what a grazing view sees, the studio's reflection
    col = mix(col, reflected, sstep(0.9, 1.0, length(uv) / seen));
    let key_half = normalize(normalize(vec3f(-0.6, 0.7, 0.4)) - dir);
    col += C_key() * pow(clamp(dot(n, key_half), 0.0, 1.0), 400.0) * P_key() * 0.4;
    // the studio's light, tone-mapped into the frame
    col = vec3f(1.0) - exp(-col * P_exposure());
    return vec4f(col * cover, cover);
}

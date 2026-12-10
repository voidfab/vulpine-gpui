// The classic disc (this repository's). What changed in the move: the uniforms are the schema's accessors
// (`P_time()` for `u.time` ...), the point over the disc comes from `fc` and `u.res` instead of a varying, the noise
// field is the prelude's `field_at`, and the two colours arrive as display values like every style's and are made
// three's linear working values here.
//
// The same disc, seven petals, two rings, hub of light and key from the upper left, now made of something. The petals
// are leaves of thin vellum fanned over a lamp:
//
// - light comes THROUGH them: one leaf is the tint, where leaves overlap the blue deepens (a stack absorbs), and bare
//   ground between them is the lamp's own pale light. The leaves thin toward the hub, so the centre stays light;
// - each leaf is creased down its middle and lit by the key: one half catches it, the other falls away, alternate
//   leaves folded the other way (the port's reversed gradient), the edge that faces the key carries a thin lip of
//   light and a leaf lays a soft shadow on the one beneath it; the hub's light runs a little way out along each crease;
// - they shuffle: each leaf sways about its place on the disc's own clock (the drift), sliding over its neighbours, so
//   overlaps open and close. Nothing turns as a whole and the light is only moved about;
// - a voice never lifts the light: the drive's steady pose (the calm, glow and open params) sets brightness, hub and
//   reach, and the level (the voice param) tilts the leaves (more relief), draws fine pleats along them and ruffles
//   the two rings' edge. The energy, listen and volume params are still pinned by the drive for a host that reads
//   them; this fragment reads the steady ones;
// - thinking (the furl param) winds the leaves into a spiral about the hub, as a fan closes; it no longer breathes.
//
// The notes hold:
//
// - GLSL's `mod` floors and WGSL's `%` truncates: `gmod` is GLSL's.
// - `smoothstep` with its edges reversed is undefined in MSL: `sstep` is the formula itself.
// - `texture2D` becomes a level-0 sample (`field_at`): the field has no mipmaps, and a level-0 sample is free of WGSL's
//   uniformity rule inside the petal loop.
// - The disc: three.js draws a `circleGeometry` of radius 3.5 at the default camera (fov 75, z 5), so the disc's
//   radius is 3.5 / (5 tan 37.5°) of the canvas's half-height (`P_radius()`), and the point over that radius is y up.
// - The output is the canvas's own pixel, premultiplied as Core Animation reads a layer that is not opaque: the colour
//   (clamped) times the limb, and the limb as alpha. Outside the disc nothing is drawn.

const CLASSIC_PI: f32 = 3.14159265358979323846;

// sRGB display values to three's linear working values (`new THREE.Color("#ff7a3d")` with colour management on).
fn classic_linear(c: vec3f) -> vec3f {
    let lo = c * 0.0773993808;
    let hi = pow(c * 0.9478672986 + 0.0521327014, vec3f(2.4));
    return select(hi, lo, c < vec3f(0.04045));
}

fn classic_offset(i: i32) -> f32 {
    switch i {
        case 0: { return P_o0(); }
        case 1: { return P_o1(); }
        case 2: { return P_o2(); }
        case 3: { return P_o3(); }
        case 4: { return P_o4(); }
        case 5: { return P_o5(); }
        default: { return P_o6(); }
    }
}

fn classic_ramp(g: f32, c1: vec3f, c2: vec3f, c3: vec3f, c4: vec3f) -> vec3f {
    if g < 0.33 {
        return mix(c1, c2, g * 3.0);
    }
    if g < 0.66 {
        return mix(c2, c3, (g - 0.33) * 3.0);
    }
    return mix(c3, c4, (g - 0.66) * 3.0);
}

// The page's hash2 was a sin hash; draws it from the prelude's integer hash, the same bits on every GPU (a new pattern,
// the same distribution: two values in [0, 1) a cell).
fn classic_hash2(p: vec2f) -> vec2f {
    return hash22(p);
}

fn classic_noise2(p: vec2f) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let n = mix(
        mix(dot(classic_hash2(i), f), dot(classic_hash2(i + vec2f(1.0, 0.0)), f - vec2f(1.0, 0.0)), w.x),
        mix(dot(classic_hash2(i + vec2f(0.0, 1.0)), f - vec2f(0.0, 1.0)), dot(classic_hash2(i + vec2f(1.0, 1.0)), f - vec2f(1.0, 1.0)), w.x),
        w.y
    );
    return 0.5 + 0.5 * n;
}

fn classic_ring_at(d: vec3f, time: f32, start: f32, width: f32, scale: f32, gain: f32) -> f32 {
    let n = mix(classic_noise2(vec2f(d.x, time) * scale), classic_noise2(vec2f(d.y, time) * scale), d.z);
    return start + (n - 0.5) * gain * width;
}

fn classic_flow(d: vec3f, time: f32) -> f32 {
    return mix(field_at(vec2f(time, d.x / 2.0)), field_at(vec2f(time, d.y / 2.0)), d.z);
}

// The second ring noise at a finer scale: the voice's ruffle of the leaves' rim.
fn classic_ruffle(d: vec3f, time: f32) -> f32 {
    return mix(classic_noise2(vec2f(d.x * 22.0, time)), classic_noise2(vec2f(d.y * 22.0, time)), d.z) - 0.5;
}

fn orb(fc: vec2f) -> vec4f {
    let ndc = fc / u.res * 2.0 - 1.0;
    let aspect = u.res.x / max(u.res.y, 1.0);
    let uv = vec2f(ndc.x * aspect, ndc.y) / P_radius();
    let radius = length(uv);
    if radius > 1.0 {
        return vec4f(0.0);
    }
    var theta = atan2(uv.y, uv.x);
    if theta < 0.0 {
        theta += 2.0 * CLASSIC_PI;
    }
    let decomposed = vec3f(theta / (2.0 * CLASSIC_PI), gmod(theta / (2.0 * CLASSIC_PI) + 0.5, 1.0) + 1.0, abs(theta / CLASSIC_PI - 1.0));
    // The way theta grows at this point, against the key (from the upper left): which side of a fold is lit here.
    let facing = dot(vec2f(-sin(theta), cos(theta)), vec2f(-0.634, 0.773));
    let voice = P_voice();
    let furl = P_furl();

    let wobble = classic_flow(decomposed, radius * 0.03 - P_animation() * 0.2) - 0.5;
    theta += wobble * mix(0.08, 0.3, P_calm() * 0.8);
    // Thinking, the fan winds shut: a twist that tightens toward the hub.
    theta += furl * 1.5 * pow(1.0 - radius, 1.3);

    var dens = 0.0;
    var relief = 0.0;
    var lip = 0.0;
    var pleat = 0.0;
    var vein = 0.0;
    var shade = 1.0;
    for (var i = 0; i < 7; i++) {
        let fi = f32(i);
        let home = fi * 0.5 * CLASSIC_PI + 0.5 * sin(P_time() / 20.0 + classic_offset(i));
        // The shuffle: each leaf sways about its place (calmer while the fan is wound).
        let centre = home + 0.5 * (1.0 - 0.45 * furl) * sin(P_time() * 1.4 + 2.3 * classic_offset(i));
        let n = field_at(vec2f(gmod(home + P_time() * 0.05, 1.0), 0.5));
        let a = (0.5 + n * 0.3) * 0.8;
        // A leaf's reach: its rounded tip lies inside the disc (the port's ovals ran past the rim, wedges to the eye).
        let b = (0.74 + 0.4 * sstep(0.25, 0.65, n)) * mix(1.06, 0.94, P_open());
        let s = (gmod(theta - centre + CLASSIC_PI, 2.0 * CLASSIC_PI) - CLASSIC_PI) / a;
        let o = s * s + (radius * radius) / (b * b);
        let cover = sstep(1.0, 0.66, o);
        let side = s / sqrt(s * s + 0.01);
        let fold = select(1.0, -1.0, gmod(fi, 2.0) > 0.5);
        // A leaf lays a shadow on what is under its far edge; a leaf laid later covers it.
        let under = sstep(1.45, 1.0, o) * (1.0 - cover) * clamp(-side * facing, 0.0, 1.0);
        shade = mix(shade * (1.0 - 0.22 * under), 1.0, cover);
        dens += cover;
        relief = mix(relief, fold * side * facing * (1.0 - 0.3 * abs(s)), cover);
        lip = mix(lip, sstep(0.6, 1.0, o) * clamp(side * facing, 0.0, 1.0), cover);
        let folds = cos(CLASSIC_PI * (6.0 + gmod(fi, 3.0)) * s + 0.9 * fi + 2.0 * P_animation());
        pleat = mix(pleat, folds * clamp(1.0 - s * s, 0.0, 1.0) * (0.5 + 0.5 * abs(facing)), cover);
        vein = max(vein * (1.0 - cover), cover * exp(-abs(s) * 9.0) * select(1.0, 0.35, fold < 0.0));
    }

    // The two rings, the leaves' rim: their reach is the pose's, their edge ruffles with the voice.
    let ruffle = voice * 0.1 * classic_ruffle(decomposed, P_animation() * 3.0);
    let r1 = classic_ring_at(decomposed, P_time() * 0.1, 1.0, 0.3, 5.0, 3.75);
    let r2 = classic_ring_at(decomposed, P_time() * 0.1, 0.9, 0.2, 6.0, 5.0);
    let ring1 = sstep(r1 - 0.04, r1 + 0.04, radius + P_open() * 0.15 + ruffle) * mix(0.2, 0.6, P_open());
    let ring2 = sstep(r2 - 0.05, r2 + 0.05, radius + P_open() * 0.2 + 1.4 * ruffle) * mix(0.15, 0.45, P_open());
    let ring = max(ring1, ring2);

    // Light through the stack: the leaves thin toward the hub, so their meeting point reads as light, not a seam.
    let thin = sstep(0.0, 0.5, radius);
    let through = exp(-0.3 * min(dens, 1.9) * thin);
    var lum = mix(0.42, 1.0, through) * mix(1.0, 0.8, min(dens * thin, 1.0));
    lum = 1.0 - (1.0 - lum) * (1.0 - ring);
    // The key on the folds, the lip and the pleats: the voice tilts the leaves and draws the pleats (detail, not light).
    lum += thin * (0.17 * (1.0 + 0.8 * voice) * relief + 0.5 * lip + (0.02 + 0.06 * voice) * (1.0 - P_small()) * pleat);
    lum *= shade;
    lum += P_glow() * 0.5 * vein * exp(-radius * 2.6) * (1.0 - exp(-radius * radius * 7.0));
    // What the ramp's pale end cannot show (a lit half, a lip) is added as light.
    let over = max(lum - 0.86, 0.0);
    lum = clamp(lum, 0.0, 1.0);
    // A soft key light from the upper left gives the disc a body.
    let key = clamp(0.5 - dot(uv, vec2f(0.45, -0.55)) * 0.5, 0.0, 1.0);

    let c1 = classic_linear(C_color1());
    let c2 = classic_linear(C_color2());
    let c4 = mix(c1, vec3f(1.0), 0.15);
    var final_color = classic_ramp(lum, c2 * 0.12, c2 * 0.75, c1, c4) + vec3f(0.5 * over);
    final_color *= mix(0.34, 0.98, P_calm()) * mix(0.72, 1.18, key);
    let inner = (1.0 - sstep(0.0, mix(0.62, 0.8, P_small()), radius)) * P_glow();
    final_color += mix(c1, vec3f(1.0), 0.2) * inner * 0.45;

    // A soft limb so the disc edge never aliases, at any size.
    let limb = 1.0 - sstep(0.93, 1.0, radius);
    let shadow = mix(1.0, 0.7, sstep(0.55, 1.0, radius));
    let disc = clamp(final_color * shadow, vec3f(0.0), vec3f(1.0));
    return vec4f(disc * limb, limb);
}

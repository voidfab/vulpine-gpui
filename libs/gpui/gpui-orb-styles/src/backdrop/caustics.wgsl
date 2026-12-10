// Caustics, ported from design-language (uthree/design-language 0.4.0, src/ambient/caustics.wgsl; Apache-2.0, the
// notice is libs/gpui/gpui-orb-styles/LICENSE-design-language). Light through moving water, playing in a net of bright
// lines over a deep floor, with shafts of light slanting down from the surface. Each colour bends a little differently,
// so the lines have thin coloured fringes; moving the window sloshes the water. Changed from upstream: the pointer's
// lens and ripples are left out, and the parameters are read through `common.wgsl`.

// Speeds of the water's layers, in whole turns a cycle.
const SPEEDS: array<f32, 5> = array<f32, 5>(-2.0, 1.0, -1.0, 2.0, 1.0);

// The net of light at `p`: 0 to about 1.
fn net(p: vec2f) -> f32 {
    var speeds = SPEEDS;
    let t = amb_time();
    var i = p;
    var c = 1.0;
    let intensity = 0.005;
    for (var n = 0; n < 5; n++) {
        let s = t * speeds[n] + f32(n) * 1.3;
        i = p + vec2f(cos(s - i.x) + sin(s + i.y), sin(s - i.y) + cos(s + i.x));
        c += 1.0 / length(vec2f(p.x / (sin(i.x + s) / intensity), p.y / (cos(i.y + s) / intensity)));
    }
    c = 1.17 - pow(c / 5.0, 1.4);
    return pow(abs(c), 8.0);
}

fn scene(p: vec2f) -> vec3f {
    let dark = amb_dark();
    // The floor, nearer the surface towards the top.
    let ground = p + amb_sway() * 0.4;
    var color = mix(C_base(), C_deep(), ease(-0.7, 0.8, ground.y));
    // The water's colour drifts slowly over the floor.
    let tint = amb_fbm(ground * 0.9 + orbit(1.0, 0.0) * 0.15);
    let hue = mix(mix(amb_hue(3u), amb_hue(2u), ease(0.3, 0.6, tint)), amb_hue(1u), ease(0.6, 0.85, tint));
    color = light(color, hue, mix(0.6, 0.3, dark));

    // Moving the window sloshes the water further than the floor.
    let cell = (ground + amb_sway() * 0.8) * 6.0;
    let spread = 0.012;
    let lines = vec3f(
        net(cell * (1.0 + spread) - 250.0),
        net(cell - 250.0),
        net(cell * (1.0 - spread) - 250.0),
    );
    let shine = mix(hue, vec3f(1.0), mix(0.85, 0.55, dark));
    // Each channel on its own, for the fringes.
    let strength = lines * 0.8 * mix(0.8, 1.0, dark);
    color = vec3f(
        light(color, shine, strength.r).r,
        light(color, shine, strength.g).g,
        light(color, shine, strength.b).b,
    );

    // Shafts of light from the surface, fading with depth.
    let shaft = amb_fbm(vec2f(p.x * 3.5 + p.y * 1.2 + sin(amb_time()) * 0.3, 0.0));
    let shafts = ease(0.45, 0.8, shaft) * ease(0.6, -0.5, p.y) * 0.16;
    return light(color, shine, shafts);
}

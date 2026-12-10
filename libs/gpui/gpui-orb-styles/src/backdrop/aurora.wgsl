// Aurora, ported from design-language (uthree/design-language 0.4.0, src/ambient/aurora.wgsl; Apache-2.0, the notice is
// libs/gpui/gpui-orb-styles/LICENSE-design-language). Three curtains of light hang over a night sky, folding slowly as
// they drift, each lit in fine rays that brighten towards its lower hem. Moving the window swings the curtains, the
// nearest furthest. Still water below mirrors it all. Changed from upstream: the brighter stars the pointer wakes, the
// lines drawn between them and the shooting stars (upstream's stars.rs) are left out (a backdrop behind the orb takes
// no pointer); the field of fainter stars stays.

// Where the sky meets still water, which mirrors it.
const LAKE: f32 = 0.24;

fn curtain(p: vec2f, index: f32) -> vec4f {
    let t = amb_time();
    // Nearer curtains are lower, larger and swing further.
    let depth = 0.55 + 0.25 * index;
    let q = p + amb_sway() * depth;

    // The hem: a slow fold with a faster ripple on it.
    let x = q.x / depth;
    let hem = 0.02 + 0.07 * index
        + 0.06 * sin(x * 1.6 + t + index * 2.1)
        + 0.035 * sin(x * 3.7 - 2.0 * t + index * 4.3)
        + 0.015 * sin(x * 7.9 + 3.0 * t + index);
    let above = hem - q.y;
    // Bright along the hem, fading up into the sky, with a little glow below it.
    let height = 0.22 + 0.06 * index;
    let body = exp(-max(above, 0.0) / height) * ease(-0.03, 0.006, above);
    // Fine rays, leaning as the curtain folds and drifting along it.
    let lean = 0.6 * sin(x * 1.2 - t + index);
    let drift = 0.4 * sin(t + index);
    let ray_at = vec2f((x + above * lean) * 16.0 + drift, index * 7.3 + above * 1.5);
    let rays = 0.3 + 1.1 * ease(0.3, 0.85, amb_fbm(ray_at));
    // Where the curtain folds towards us it is brighter.
    let fold = 0.35 + 0.65 * ease(-0.6, 1.0, sin(x * 2.3 - t * 2.0 + index * 1.7));
    let strength = body * rays * fold;
    // Cool at the hem, warmer towards the top.
    let h = clamp(above / height * 0.7, 0.0, 1.0);
    let low = amb_hue(3u + u32(index) * 2u);
    let high = amb_hue(u32(index) + 1u);
    return vec4f(mix(low, high, h), strength * (0.85 - index * 0.15));
}

// The sky and its curtains at `p`.
fn sky(p: vec2f) -> vec3f {
    let sway = amb_sway();
    // Deep overhead, lighter towards the horizon.
    let horizon = ease(-0.7, LAKE, p.y + sway.y * 0.2);
    var color = mix(C_deep(), C_base(), horizon);
    // Stars, in a dark appearance, far enough away to barely move.
    let at = (p + sway * 0.15) * 90.0;
    let star = hash(floor(at));
    let centre = fract(at) - 0.5;
    let twinkle = 0.6 + 0.4 * sin(amb_time() * 3.0 + star * 40.0);
    let stars = step(0.985, star) * ease(0.18, 0.0, length(centre)) * twinkle * (1.0 - horizon);
    color += vec3f(stars * amb_dark() * 0.7);

    for (var i = 0; i < 3; i++) {
        let c = curtain(p, f32(i));
        color = light(color, c.rgb, c.a);
    }
    return color;
}

fn scene(p: vec2f) -> vec3f {
    if p.y < LAKE {
        return sky(p);
    }
    // The water mirrors the sky, darker, barely stirring.
    let depth = p.y - LAKE;
    let wobble = 0.004 * sin(depth * 140.0 / (0.2 + depth) + amb_time() * 4.0);
    let mirrored = sky(vec2f(p.x + wobble, LAKE - depth * 1.15));
    let water = mix(C_deep(), C_base(), 0.5);
    let color = mix(water, mirrored, mix(0.7, 0.6, amb_dark()) * exp(-depth * 1.8));
    // A thin line of light where they meet.
    return light(color, amb_hue(3u), exp(-depth / 0.004) * 0.25);
}

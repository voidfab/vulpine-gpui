// Bloom, ported from design-language (uthree/design-language 0.4.0, src/ambient/bloom.wgsl; Apache-2.0, the notice is
// libs/gpui/gpui-orb-styles/LICENSE-design-language). A few great clouds of colour drift and melt into one another,
// their edges stirred by slow eddies, under a faint frosted sheen; moving the window leaves the clouds behind, each by
// its own amount, so the colour sloshes back. Changed from upstream: the pointer's stir, drag and ripples are left out
// (a backdrop behind the orb takes no pointer).

// Each cloud: where its orbit is centred, how far it swings, and its size.
const CLOUDS: array<vec4f, 5> = array<vec4f, 5>(
    vec4f(-0.55, -0.25, 0.22, 0.55),
    vec4f(0.5, -0.3, 0.18, 0.5),
    vec4f(0.1, 0.35, 0.25, 0.6),
    vec4f(-0.2, 0.05, 0.3, 0.42),
    vec4f(0.75, 0.3, 0.2, 0.45),
);

fn scene(p: vec2f) -> vec3f {
    let sway = amb_sway();
    // Slow eddies.
    var q = p;
    let warp = vec2f(
        amb_fbm(q * 1.3 + orbit(1.0, 0.0) * 0.5),
        amb_fbm(q * 1.3 + vec2f(5.2, 1.3) + orbit(1.0, 2.0) * 0.5),
    );
    q += (warp - 0.5) * 0.6;

    // The clouds, each a soft field of one hue.
    var clouds = CLOUDS;
    var sum = vec3f(0.0);
    var weight = 0.0;
    for (var i = 0; i < 5; i++) {
        let cloud = clouds[i];
        let lag = 0.6 + 0.25 * f32(i % 3);
        let centre = cloud.xy + cloud.z * orbit(f32(1 + i % 2), f32(i) * 1.7) * vec2f(1.0, 0.7) - sway * lag;
        let r = q - centre;
        let w = exp(-dot(r, r) / (cloud.w * cloud.w));
        sum += amb_hue(u32(i)) * w;
        weight += w;
    }
    let hue = sum / max(weight, 1e-4);
    let amount = ease(0.0, 1.3, weight);
    var color = mix(C_deep(), C_base(), ease(-0.9, 0.9, p.y - p.x * 0.3));
    color = light(color, hue, amount * mix(0.8, 0.85, amb_dark()));

    // A frosted sheen: faint bright folds where the eddies run fast.
    let fold = amb_fbm(q * 2.2 - orbit(2.0, 0.5) * 0.3);
    let sheen = ease(0.07, 0.0, abs(fold - 0.5)) * 0.05;
    return light(color, vec3f(1.0), sheen * (0.4 + 0.6 * amb_dark()));
}

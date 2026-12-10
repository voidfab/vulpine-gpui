// GLENZ: a facet's colour from its own flat normal, added over what is behind it.
fn part_glenz(world: vec3f, eye: vec3f, tint: vec3f, bt: vec4f) -> vec4f {
    let n = normalize(cross(dpdx(world), dpdy(world)));
    let v = normalize(eye - world);
    let facing = abs(dot(n, v));
    let pick = fx_hash(floor(n.xy * 3.0 + 9.0) + floor(n.z * 3.0 + 9.0) * 17.0);
    let face = mix(tint, vec3f(1.0, 1.0, 1.0), step(0.5, pick) * 0.75);
    let rim = pow(1.0 - facing, 2.0);
    let col = face * (0.07 + 0.10 * facing + 0.55 * rim) * (0.8 + 0.5 * bt.x);
    return vec4f(col, 1.0);
}

// Cube (this repository's port, MIT): the megafork's building state (the voidfab/orbs, thinking-orbs-mega's Solid port,
// engine/cube.ts; MIT, notices in LICENSE-thinking-orbs) as a registry look: a dotted wireframe cube tumbling on two
// axes, 18 depth-shaded dots an edge (src/thinking/cube.rs, resolved for building at 64 px, its only large anchor). See
// src/styles/cube.rs.
//
// - The clock: `spin` tumbles it (thinking's mode time; upstream's spin of 2 is in the two rates below).
// - The voice: the cube swells, its dots grow, the glass lights; each onset flares the dots.
// - Each edge is a straight row of dots on screen: a pixel too far from it skips it.

const CB_DOTS: u32 = 18u;
const CB_R_BASE: f32 = 0.99;
const CB_R_DEPTH: f32 = 1.53;
const CB_R_MIN: f32 = 0.3;

// The twelve edges, corner to corner, in upstream's order (front face, back face, the four that join them).
var<private> CB_EDGES: array<vec3f, 24> = array<vec3f, 24>(
    vec3f(1.0, 1.0, 1.0), vec3f(-1.0, 1.0, 1.0),
    vec3f(-1.0, 1.0, 1.0), vec3f(-1.0, -1.0, 1.0),
    vec3f(-1.0, -1.0, 1.0), vec3f(1.0, -1.0, 1.0),
    vec3f(1.0, -1.0, 1.0), vec3f(1.0, 1.0, 1.0),
    vec3f(1.0, 1.0, -1.0), vec3f(-1.0, 1.0, -1.0),
    vec3f(-1.0, 1.0, -1.0), vec3f(-1.0, -1.0, -1.0),
    vec3f(-1.0, -1.0, -1.0), vec3f(1.0, -1.0, -1.0),
    vec3f(1.0, -1.0, -1.0), vec3f(1.0, 1.0, -1.0),
    vec3f(1.0, 1.0, 1.0), vec3f(1.0, 1.0, -1.0),
    vec3f(-1.0, 1.0, 1.0), vec3f(-1.0, 1.0, -1.0),
    vec3f(-1.0, -1.0, 1.0), vec3f(-1.0, -1.0, -1.0),
    vec3f(1.0, -1.0, 1.0), vec3f(1.0, -1.0, -1.0)
);

fn orb(fc: vec2f) -> vec4f {
    let size = dt_begin(fc);
    let level = clamp(u.input_level * P_listen() + u.output_level * P_talk(), 0.0, 1.0);
    // At rest the glass breathes on the face's stepped clock and the figure swells with it.
    let breath = clamp(P_breath(), 0.0, 1.0);
    dt_glass(fc, level + 0.5 * breath);
    let c = 0.5 * size;
    let r = c * 0.55 * P_zoom() * (1.0 + P_swell() * level + 0.05 * breath);
    let t = P_spin();
    dt_view(t * 0.4, t * 0.3);
    let rs = dt_radius_scale(size, 0.6);
    let grow = 1.0 + P_grow() * level + 0.7 * P_kick();
    let max_z = r * 1.732;
    let reach = (CB_R_BASE + CB_R_DEPTH) * rs * grow + 1.0;
    for (var e = 0u; e < 12u; e++) {
        let a = dt_proj(CB_EDGES[2u * e]) * r;
        let b = dt_proj(CB_EDGES[2u * e + 1u]) * r;
        let ab = b.xy - a.xy;
        let along = clamp(dot(dt_q - a.xy, ab) / max(dot(ab, ab), 1e-12), 0.0, 1.0);
        if length(dt_q - a.xy - along * ab) > reach {
            continue;
        }
        for (var i = 0u; i < CB_DOTS; i++) {
            let f = f32(i) / f32(CB_DOTS - 1u);
            let p = mix(a, b, f);
            let depth = (p.z / max_z + 1.0) * 0.5;
            dt_dot(p, (CB_R_BASE + CB_R_DEPTH * depth) * rs * grow, 0.52 - 0.44 * depth, 0.4 + 0.6 * depth, CB_R_MIN);
        }
    }
    return dt_end(1.0 + 0.3 * P_kick());
}

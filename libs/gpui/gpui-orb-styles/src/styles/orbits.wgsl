// Orbits (this repository's port, MIT): thinking-orbs' working state (Jakub Antalik, MIT, as the megafork voidfab/orbs
// carries it; notices in LICENSE-thinking-orbs) as a registry look: particles riding tilted orbits, each orbit a faint
// ghost path, at the 128 px tuning (src/thinking/sphere.rs's orbits, resolved for working at 128 px: sixteen orbits of
// 54 ghosts and 3 particles). See src/styles/orbits.rs.
//
// - The clocks: `spin` turns the whole (thinking's mode time for the view's yaw), `race` moves the particles (the
//   same time in upstream, its own clock here so thinking can race them while the orbits keep turning).
// - The voice (the user's while listening, the agent's while speaking): the orbits swell, the particles grow and
//   brighten, the glass lights; each onset (`kick`) flares the particles.
// - Each orbit's ring on screen lies between its minor semi-axis and its radius: a pixel outside that band skips it.

const OB_N: u32 = 16u;
const OB_GHOSTS: u32 = 54u;
const OB_PARTICLES: u32 = 3u;
const OB_GHOST_R: f32 = 0.702;
const OB_GHOST_A: f32 = 0.5;
const OB_PART_R: f32 = 0.936;
const OB_PART_R_DEPTH: f32 = 1.248;
const OB_R_MIN: f32 = 0.3;

// Each orbit's plane (u, v) and (its radius's share of the orb's, its particles' speed, their phase). Upstream seeds
// them with its sin hash on doubles (hash_d(orbit, 1.7), (orbit, 5.2), (orbit, 8.9)); a GPU's sin is not that function,
// so they are baked here and held to the CPU's by dotted_tests::orbits_table_is_upstreams.
var<private> OB_U: array<vec3f, 16> = array<vec3f, 16>(
    vec3f(-0.5268157, 0.8499795, 0.0000000),
    vec3f(-0.9488299, 0.3157875, 0.0000000),
    vec3f(-0.5583762, 0.8295879, 0.0000000),
    vec3f(0.9898619, -0.1420333, 0.0000000),
    vec3f(0.4078066, -0.9130683, 0.0000000),
    vec3f(0.3002396, -0.9538638, 0.0000000),
    vec3f(-0.1985872, 0.9800832, 0.0000000),
    vec3f(-0.6471421, -0.7623694, 0.0000000),
    vec3f(0.1607189, -0.9870002, 0.0000000),
    vec3f(0.7938382, 0.6081291, 0.0000000),
    vec3f(0.5161622, 0.8564908, 0.0000000),
    vec3f(0.9253224, -0.3791812, 0.0000000),
    vec3f(0.1383626, -0.9903816, 0.0000000),
    vec3f(0.6395595, -0.7687416, 0.0000000),
    vec3f(0.8707773, 0.4916777, 0.0000000),
    vec3f(0.9340848, -0.3570512, 0.0000000)
);
var<private> OB_V: array<vec3f, 16> = array<vec3f, 16>(
    vec3f(0.2961849, 0.1835748, 0.9373232),
    vec3f(0.0652500, 0.1960531, 0.9784200),
    vec3f(-0.1264808, -0.0851313, 0.9883093),
    vec3f(0.0192654, 0.1342649, 0.9907582),
    vec3f(-0.6018937, -0.2688257, 0.7519686),
    vec3f(-0.1458299, -0.0459016, 0.9882442),
    vec3f(0.9240945, 0.1872426, 0.3331508),
    vec3f(0.4966312, -0.4215685, 0.7587077),
    vec3f(-0.2523268, -0.0410878, 0.9667693),
    vec3f(0.5655895, -0.7383081, 0.3674366),
    vec3f(0.2170759, -0.1308203, 0.9673490),
    vec3f(-0.0644892, -0.1573741, 0.9854311),
    vec3f(-0.7552239, -0.1055096, 0.6469194),
    vec3f(0.7008558, 0.5830814, 0.4108737),
    vec3f(0.2113870, -0.3743732, 0.9028622),
    vec3f(-0.1029069, -0.2692156, 0.9575663)
);
var<private> OB_K: array<vec3f, 16> = array<vec3f, 16>(
    vec3f(0.9358772, -0.4245949, 4.4813898),
    vec3f(0.9212172, -0.4572984, 5.7850624),
    vec3f(0.4652159, 0.6295103, 4.6555451),
    vec3f(0.6465213, 0.7807244, 0.0578587),
    vec3f(0.7733153, 0.5460126, 2.0800268),
    vec3f(0.7233066, -0.3500911, 2.1098698),
    vec3f(0.8675902, -0.4371185, 3.1984785),
    vec3f(0.6400923, 0.6157244, 4.4729750),
    vec3f(0.7316645, -0.4685786, 2.5338656),
    vec3f(0.8595138, 0.7787183, 2.1249443),
    vec3f(0.9454314, 0.7778970, 1.5020729),
    vec3f(0.7453503, -0.3623745, 0.2644753),
    vec3f(0.7821691, -0.3234290, 2.7314716),
    vec3f(0.6076014, -0.2766170, 2.2116656),
    vec3f(0.9063246, -0.4960343, 0.6414243),
    vec3f(0.7679656, 0.7398287, 0.3166558)
);

fn orb(fc: vec2f) -> vec4f {
    let size = dt_begin(fc);
    let level = clamp(u.input_level * P_listen() + u.output_level * P_talk(), 0.0, 1.0);
    // At rest the glass breathes on the face's stepped clock and the figure swells with it.
    let breath = clamp(P_breath(), 0.0, 1.0);
    dt_glass(fc, level + 0.5 * breath);
    let c = 0.5 * size;
    let r = c * 0.82 * P_zoom() * (1.0 + P_swell() * level + 0.05 * breath);
    dt_view(P_spin() * 0.12, 0.3);
    let rs = dt_radius_scale(size, 0.6);
    let grow = 1.0 + P_grow() * level + 0.8 * P_kick();
    let bright = 0.25 * level + 0.1 * P_kick();
    // the widest dot's reach past its centre, and a pixel
    let reach = (OB_PART_R + OB_PART_R_DEPTH) * rs * grow + 1.0;
    let qd = length(dt_q);
    let step = vec2f(cos(DT_TAU / f32(OB_GHOSTS)), sin(DT_TAU / f32(OB_GHOSTS)));
    for (var i = 0u; i < OB_N; i++) {
        let k = OB_K[i];
        let ro = r * k.x;
        let pu = dt_proj(OB_U[i]);
        let pv = dt_proj(OB_V[i]);
        let minor = ro * abs(cross(pu, pv).z);
        if qd > ro + reach || qd < minor - reach {
            continue;
        }
        let a3 = pu * ro;
        let b3 = pv * ro;
        var cs = vec2f(1.0, 0.0);
        for (var g = 0u; g < OB_GHOSTS; g++) {
            let p = a3 * cs.x + b3 * cs.y;
            let depth = (p.z / ro + 1.0) * 0.5;
            dt_dot(p, OB_GHOST_R * rs, 0.72, OB_GHOST_A * (0.4 + 0.6 * depth), OB_R_MIN);
            cs = vec2f(cs.x * step.x - cs.y * step.y, cs.x * step.y + cs.y * step.x);
        }
        for (var m = 0u; m < OB_PARTICLES; m++) {
            let a = P_race() * k.y + f32(m) / f32(OB_PARTICLES) * DT_TAU + k.z;
            let p = a3 * cos(a) + b3 * sin(a);
            let depth = (p.z / ro + 1.0) * 0.5;
            let rad = (OB_PART_R + OB_PART_R_DEPTH * depth) * rs * grow;
            dt_dot(p, rad, 0.3 - 0.22 * depth - bright, 1.0, OB_R_MIN);
        }
    }
    return dt_end(1.0 + 0.3 * P_kick());
}

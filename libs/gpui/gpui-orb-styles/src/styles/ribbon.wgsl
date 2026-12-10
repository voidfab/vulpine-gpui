// Ribbon (this repository's port, MIT): thinking-orbs' composing state (Jakub Antalik, MIT, as the megafork
// voidfab/orbs carries it; notices in LICENSE-thinking-orbs) as a registry look: an undulating sash of parallel dotted
// strands on a great circle of a faint dotted sphere, at the 128 px tuning (src/thinking/sphere.rs's ribbon, resolved
// for composing at 128 px: twelve strands of 56 dots over a 60-dot ghost sphere). See src/styles/ribbon.rs.
//
// - The clocks: `flow` runs the undulation (thinking's mode time); `yaw` turns the sash and the view with it (upstream's
//   `spin`, 0 in composing: the sash holds its place and only the wave runs), integrated so a state can turn it without
//   a jump; `turn` is how far the sash sways on its tilt as it turns.
// - The voice: the undulation deepens (`wave`), the glass lights; each onset brightens the strands.
// - Every dot lies on the sphere: a pixel off it skips the strands, and a pixel on it draws only the dots whose angle
//   round the sash can reach it (below).

const RB_LANES: u32 = 12u;
const RB_SEGS: u32 = 56u;
const RB_GHOSTS: u32 = 60u;
const RB_R_BASE: f32 = 0.77;
const RB_R_DEPTH: f32 = 1.19;
const RB_R_MIN: f32 = 0.3;

fn orb(fc: vec2f) -> vec4f {
    let size = dt_begin(fc);
    let level = clamp(u.input_level * P_listen() + u.output_level * P_talk(), 0.0, 1.0);
    // At rest the glass breathes on the face's stepped clock and the figure swells with it.
    let breath = clamp(P_breath(), 0.0, 1.0);
    dt_glass(fc, level + 0.5 * breath);
    let c = 0.5 * size;
    let r = c * 0.78 * P_zoom() * (1.0 + P_swell() * level + 0.05 * breath);
    let t = P_flow();
    let ya = P_yaw();
    let cam_tilt = 0.3;
    // the view turns at upstream's 0.1 of the sash's 0.24
    dt_view(ya * (0.1 / 0.24), cam_tilt);
    let rs = dt_radius_scale(size, 0.6);
    // the ghost sphere behind the sash
    for (var i = 0u; i < RB_GHOSTS; i++) {
        let p = dt_proj(dt_fib(i, RB_GHOSTS)) * r;
        let depth = (p.z / r + 1.0) * 0.5;
        dt_dot(p, 0.8 * rs, 0.78, 0.1 + 0.22 * depth, RB_R_MIN);
    }
    let reach = (RB_R_BASE + RB_R_DEPTH) * rs + 1.0;
    let qd = length(dt_q);
    if qd <= r + reach {
        let ta = 0.55 + 0.3 * sin(t * 0.18) * P_turn();
        let uu = vec3f(cos(ya), 0.0, sin(ya));
        let vv = vec3f(-uu.z * sin(ta), cos(ta), uu.x * sin(ta));
        let nn = cross(uu, vv);
        let pu = dt_proj(uu);
        let pv = dt_proj(vv);
        let wob_mul = 1.0 + P_wave() * level;
        let half = 0.5 * f32(RB_LANES - 1u);
        let da = DT_TAU / f32(RB_SEGS);
        // Which dots can cover this pixel. Every dot lies on the sphere, and a dot at angle a has the direction a in the
        // sash's (u, v) plane whatever its lane and its wave (it is u cos a + v sin a + n off, normalised). A dot that
        // covers the pixel is within `reach` of it on screen, so within reach + the depth the sphere spans there of
        // the point under the pixel on the same side (front or back); its angle is within asin(that / the point's
        // distance from the n axis) of the point's. The angles both sides allow are marked, and only those are drawn.
        let zq = sqrt(max(r * r - qd * qd, 0.0));
        let z_lo = sqrt(max(r * r - (qd + reach) * (qd + reach), 0.0));
        let z_hi = sqrt(max(r * r - max(qd - reach, 0.0) * max(qd - reach, 0.0), 0.0));
        let s3 = reach + (z_hi - z_lo);
        var mark = vec2<u32>(0u, 0u);
        for (var side = 0; side < 2; side++) {
            let p = vec3f(dt_q, select(-zq, zq, side == 0));
            let cu = dot(p, pu);
            let cv = dot(p, pv);
            let rho = length(vec2f(cu, cv));
            var lo = 0;
            var hi = i32(RB_SEGS) - 1;
            if s3 < rho {
                let a = atan2(cv, cu);
                let spread = asin(s3 / rho);
                lo = i32(ceil((a - spread) / da)) - 1;
                hi = i32(floor((a + spread) / da)) + 1;
                hi = min(hi, lo + i32(RB_SEGS) - 1);
            }
            for (var k = lo; k <= hi; k++) {
                let at = u32(((k % i32(RB_SEGS)) + i32(RB_SEGS)) % i32(RB_SEGS));
                if at < 32u {
                    mark.x |= 1u << at;
                } else {
                    mark.y |= 1u << (at - 32u);
                }
            }
        }
        for (var k = 0u; k < RB_SEGS; k++) {
            let on = select(mark.y >> (k - 32u), mark.x >> k, k < 32u) & 1u;
            if on == 0u {
                continue;
            }
            let a = f32(k) * da;
            let ca = cos(a);
            let sa = sin(a);
            for (var w = 0u; w < RB_LANES; w++) {
                let wf = f32(w);
                let lane_off = (wf - half) * 0.075;
                let edge = abs(wf - half) / max(half, 1.0);
                let wob = (0.16 * sin(a * 3.0 - t * 1.7 + wf * 0.22) + 0.07 * sin(a * 5.0 + t * 1.1)) * wob_mul;
                let x = uu * ca + vv * sa + nn * (lane_off + wob);
                let p = dt_proj(normalize(x) * r);
                let depth = (p.z / r + 1.0) * 0.5;
                let rad = (RB_R_BASE + RB_R_DEPTH * depth) * (1.0 - 0.25 * edge) * rs;
                dt_dot(p, rad, 0.52 - 0.44 * depth + 0.18 * edge, 0.4 + 0.6 * depth, RB_R_MIN);
            }
        }
    }
    return dt_end(1.0 + 0.35 * P_kick());
}

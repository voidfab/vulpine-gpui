// Web (this repository's port, MIT): thinking-orbs' connecting state (Jakub Antalik, MIT, as the megafork voidfab/orbs
// carries it; notices in LICENSE-thinking-orbs) as a registry look: a constellation of nodes drifting on a sphere under
// slow value noise, any two closer than `thr` joined by an edge, bright packets running between pairs of nodes, at the
// 128 px tuning (src/thinking/web.rs, resolved for connecting at 128 px: 51 nodes and 9 packets). See
// src/styles/web.rs.
//
// - The hash: upstream seeds the drift and the packets' routes with its sin hash; a GPU's sin is not that function on
//   every Mac, so this look seeds them with the prelude's integer hash and noise, and src/thinking/web.rs's house seed
//   is its CPU twin (dotted_tests holds them together). Each packet fades in and out at the ends of its run, so the
//   jump to its next route is never seen.
// - The clocks: `spin` turns the view and drifts the nodes (thinking's mode time), `run` moves the packets.
// - The voice: the nodes swell, nearer pairs join (the threshold opens a little) and the edges brighten, the glass
//   lights; each onset flashes the edges.

const WB_NODES: u32 = 51u;
const WB_SIGNALS: u32 = 9u;
const WB_THR: f32 = 0.72;
const WB_NODE_R: f32 = 1.05;
const WB_NODE_R_DEPTH: f32 = 1.35;
const WB_LINE_W: f32 = 0.8;
const WB_R_MIN: f32 = 0.3;

// One coordinate's drift as the nodes are walked in order: the prelude's value noise at (i x step + start, y) for
// node i, the same value `noise` gives, with its cell's four hashes kept while the next node stays in the cell or the
// one after (the nodes step 0.31, 0.53 or 0.77 of a cell).
struct WbDrift {
    step: f32,
    start: f32,
    y0: f32,
    fy: f32,
    cell: f32,
    h: vec4f,
}

fn wb_drift_begin(step: f32, start: f32, y: f32) -> WbDrift {
    let y0 = floor(y);
    let f = y - y0;
    return WbDrift(step, start, y0, f * f * (3.0 - 2.0 * f), -1.0e9, vec4f(0.0));
}

fn wb_drift_at(d: ptr<function, WbDrift>, i: u32) -> f32 {
    let x = f32(i) * (*d).step + (*d).start;
    let xi = floor(x);
    if xi != (*d).cell {
        let y0 = (*d).y0;
        if xi == (*d).cell + 1.0 {
            (*d).h = vec4f((*d).h.y, hash(vec2f(xi + 1.0, y0)), (*d).h.w, hash(vec2f(xi + 1.0, y0 + 1.0)));
        } else {
            (*d).h = vec4f(
                hash(vec2f(xi, y0)),
                hash(vec2f(xi + 1.0, y0)),
                hash(vec2f(xi, y0 + 1.0)),
                hash(vec2f(xi + 1.0, y0 + 1.0))
            );
        }
        (*d).cell = xi;
    }
    var fx = x - xi;
    fx = fx * fx * (3.0 - 2.0 * fx);
    let h = (*d).h;
    return mix(mix(h.x, h.y, fx), mix(h.z, h.w, fx), (*d).fy);
}

// A packet's ink over its run: in from nothing and out again (house seed only; upstream jumps).
fn wb_fade(f: f32) -> f32 {
    return sstep(0.0, 0.12, f) * (1.0 - sstep(0.88, 1.0, f));
}

fn orb(fc: vec2f) -> vec4f {
    let size = dt_begin(fc);
    let level = clamp(u.input_level * P_listen() + u.output_level * P_talk(), 0.0, 1.0);
    // At rest the glass breathes on the face's stepped clock and the figure swells with it.
    let breath = clamp(P_breath(), 0.0, 1.0);
    dt_glass(fc, level + 0.5 * breath);
    let c = 0.5 * size;
    let r = c * 0.8 * P_zoom() * (1.0 + P_swell() * level + 0.05 * breath);
    let t = P_spin();
    dt_view(t * 0.12, 0.32);
    let rs = dt_radius_scale(size, 0.6);
    let swell = 1.0 + P_grow() * level;
    // every mark lies on the sphere: a pixel further out than the largest dot's reach shows the glass alone
    if length(dt_q) > r + (WB_NODE_R * 1.5 + WB_NODE_R_DEPTH) * 1.25 * rs * swell + 1.0 {
        return dt_end(1.0);
    }
    // The nodes in view space (the view is a rotation, so their distances are the sphere's): one array a pixel, the
    // node's screen point its x and y times r.
    var dx = wb_drift_begin(0.31, 9.0, t * 0.24);
    var dy = wb_drift_begin(0.53, 27.0, t * 0.21);
    var dz = wb_drift_begin(0.77, 55.0, t * 0.27);
    let thr = WB_THR * (1.0 + P_join() * level);
    let line_w = max(WB_LINE_W * rs, 0.6);
    let slack = 0.5 * line_w + 0.5;
    // An edge is shorter on screen than thr x r, so an edge that meets this pixel has both its nodes within that (and
    // a stroke's slack) of it: the nodes that are, marked as they are placed, are the only ones the edges read.
    let near = thr * r + slack;
    var view: array<vec3f, 51>;
    var close = vec2<u32>(0u, 0u);
    for (var i = 0u; i < WB_NODES; i++) {
        let d = dt_fib(i, WB_NODES);
        let x = d.x + 0.3 * (wb_drift_at(&dx, i) - 0.5) * 2.0;
        let y = d.y + 0.3 * (wb_drift_at(&dy, i) - 0.5) * 2.0;
        let z = d.z + 0.3 * (wb_drift_at(&dz, i) - 0.5) * 2.0;
        let v = dt_proj(normalize(vec3f(x, y, z)));
        view[i] = v;
        if length(dt_q - v.xy * r) <= near {
            if i < 32u {
                close.x |= 1u << i;
            } else {
                close.y |= 1u << (i - 32u);
            }
        }
    }
    // the edges between close neighbours, by proximity and depth, in upstream's pair order
    let edge_gain = 1.0 + 0.5 * level + 0.8 * P_kick();
    let thr2 = thr * thr;
    for (var i = 0u; i < WB_NODES; i++) {
        if (select(close.y >> (i - 32u), close.x >> i, i < 32u) & 1u) == 0u {
            continue;
        }
        let vi = view[i];
        let a = vec3f(vi.xy * r, vi.z);
        for (var j = i + 1u; j < WB_NODES; j++) {
            if (select(close.y >> (j - 32u), close.x >> j, j < 32u) & 1u) == 0u {
                continue;
            }
            let vj = view[j];
            let b = vec3f(vj.xy * r, vj.z);
            if any(dt_q < min(a.xy, b.xy) - vec2f(slack)) || any(dt_q > max(a.xy, b.xy) + vec2f(slack)) {
                continue;
            }
            let d3 = vi - vj;
            let dist2 = dot(d3, d3);
            if dist2 >= thr2 {
                continue;
            }
            let depth = ((a.z + b.z) * 0.5 + 1.0) * 0.5;
            dt_line(a, b, line_w, 0.42, (1.0 - sqrt(dist2) / thr) * (0.3 + 0.55 * depth) * edge_gain);
        }
    }
    for (var i = 0u; i < WB_NODES; i++) {
        let v = view[i];
        let p = vec3f(v.xy * r, v.z);
        let depth = (p.z + 1.0) * 0.5;
        let pulse = 1.0 + 0.25 * sin(t * 1.4 + f32(i) * 2.7);
        dt_dot(p, (WB_NODE_R + WB_NODE_R_DEPTH * depth) * pulse * rs * swell, 0.55 - 0.45 * depth, 1.0, WB_R_MIN);
    }
    // the packets, each on its pair for one run (the view is linear, so the pair's mix is taken there)
    for (var s = 0u; s < WB_SIGNALS; s++) {
        let sf = f32(s);
        let run = P_run() * 0.55 + sf * 7.31;
        let seg = floor(run);
        let ia = u32(floor(hash(vec2f(seg, sf * 3.1 + 1.7)) * f32(WB_NODES)));
        let ib = u32(floor(hash(vec2f(seg, sf * 5.7 + 4.2)) * f32(WB_NODES)));
        if ia == ib || ia >= WB_NODES || ib >= WB_NODES {
            continue;
        }
        let f = run - seg;
        // two antipodal nodes meet at the centre half way: divide by at least 1e-6, as the CPU does, never by 0
        let m = mix(view[ia], view[ib], f);
        let p0 = m / max(length(m), 1e-6);
        let p = vec3f(p0.xy * r, p0.z);
        let depth = (p.z + 1.0) * 0.5;
        dt_dot(p, (WB_NODE_R * 1.5 + WB_NODE_R_DEPTH * depth) * rs, 0.05, (0.5 + 0.5 * depth) * wb_fade(f), WB_R_MIN);
    }
    return dt_end(1.0 + 0.25 * P_kick());
}

// Hypercube (MIT): a tesseract that turns in four dimensions and reacts to the voice. The megafork's presence package
// (voidfab/orbs, presence/src/hypercube, read at e8cc136d1cfcb3dbf1a3dd787688c968681a25fb) draws it on a 2D canvas: the
// sixteen vertices of the 4-cube (the bits of the index are the signs), three plane rotations (xw, yz, xz) at one rate
// and 0.73 and 0.31 of it, a fixed-distance perspective from 4D to 3D to 2D, edges lit by depth (near is bright and
// thick) and tinted by the w coordinate (cool at the back of the fourth dimension, warm at the front), and a comet that
// runs the Gray cycle (one edge at a time, every vertex once) with an eight-edge tail. Its n-cube, Gray code and plane
// rotations are gianlucamazza/hypercube's (MIT, Gianluca Mazza). Here the same geometry is one fragment: every pixel
// builds the sixteen vertices (about 200 flops), then measures its distance to the 32 edges and the comet's nine, so
// there is no vertex buffer, no pass and nothing to upload but the clocks.
//
// - THE CLOCKS are rates (the driver integrates them, so a state change speeds the cube up or slows it without a jump):
//   spin is the xw angle in radians (the other two planes keep the original's 0.73 and 0.31), comet is the head's
//   position along the Gray cycle in vertices. The driver's flow speed follows the voice's output, so a speaking cube
//   turns faster as the reply gets louder; at rest (Idle, Reduce Motion) every clock stops on a tilted pose.
// - LISTENING: the mic level twists the cube forward by an angle (the original sped the spin with the level; a shader
//   cannot integrate a level, so the level moves the pose instead), swells it a little and lights edges, vertices and
//   the comet.
// - THINKING: the comet runs fastest and the cube turns at a steady 0.55; nothing needs the voice.
// - SPEAKING: the reply's level swells, brightens and twists the cube, and every syllable's onset (kick) beats it once.
// - The comet's head glides along its edge (the original hopped from vertex to vertex) and its tail fades with age.
// - Premultiplied output over a dark glass disc; lines add light, so crossings and the four-edge vertices glow.

const HC_TAU: f32 = 6.2831853;
// The tail's length in edges, the projection's two camera distances (the original's) and the rest pose.
const HC_TRAIL: i32 = 8;
const HC_D4: f32 = 2.2;
const HC_D3: f32 = 2.4;
const HC_REST: vec3f = vec3f(0.62, 0.9, 0.35);

// A point of the 4-cube by its index: bit b set is +0.5 on axis b, clear is -0.5.
fn hc_vertex(i: u32) -> vec4f {
    return vec4f(
        select(-0.5, 0.5, (i & 1u) != 0u),
        select(-0.5, 0.5, (i & 2u) != 0u),
        select(-0.5, 0.5, (i & 4u) != 0u),
        select(-0.5, 0.5, (i & 8u) != 0u)
    );
}

// Plane rotations by (cos, sin) of the angle, taken once a pixel, not once a vertex: x_i' = c x_i - s x_j,
// x_j' = s x_i + c x_j.
fn hc_rot03(v: vec4f, cs: vec2f) -> vec4f {
    return vec4f(cs.x * v.x - cs.y * v.w, v.y, v.z, cs.y * v.x + cs.x * v.w);
}

fn hc_rot12(v: vec4f, cs: vec2f) -> vec4f {
    return vec4f(v.x, cs.x * v.y - cs.y * v.z, cs.y * v.y + cs.x * v.z, v.w);
}

fn hc_rot02(v: vec4f, cs: vec2f) -> vec4f {
    return vec4f(cs.x * v.x - cs.y * v.z, v.y, cs.y * v.x + cs.x * v.z, v.w);
}

fn hc_cs(t: f32) -> vec2f {
    return vec2f(cos(t), sin(t));
}

// 4D to 2D: x, y of the picture, then the depth (the 3D z) and the w that tints.
fn hc_project(v: vec4f) -> vec4f {
    let s4 = HC_D4 / (HC_D4 - v.w);
    let x3 = v.x * s4;
    let y3 = v.y * s4;
    let z3 = v.z * s4;
    let s3 = HC_D3 / (HC_D3 - z3);
    return vec4f(x3 * s3, y3 * s3, z3, v.w);
}

// The Gray code: consecutive entries differ in one bit, so consecutive vertices share an edge.
fn hc_gray(k: i32) -> u32 {
    let n = u32(((k % 16) + 16) % 16);
    return n ^ (n >> 1u);
}

fn hc_seg(p: vec2f, a: vec2f, b: vec2f) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / max(dot(ba, ba), 1e-8), 0.0, 1.0);
    return length(pa - ba * h);
}

fn orb(fc: vec2f) -> vec4f {
    let m_side = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let px = 2.0 / m_side;
    let motion = 1.0 - u.still;
    let rad = P_radius();
    // the corners of the frame are the glass's outside: nothing there is worth the sixteen vertices
    if length(uv) > rad + 2.0 * px {
        return vec4f(0.0);
    }
    let level = clamp(
        (u.input_level * P_listen() + u.output_level * (P_talk() + 0.5 * P_think())) * motion
            + 0.4 * P_kick() * motion,
        0.0,
        1.0
    );

    // the pose: the rate clocks plus the rest tilt, and the voice's twist
    let a = P_spin() + HC_REST.x + 0.7 * level;
    let r03 = hc_cs(a);
    let r12 = hc_cs((a - HC_REST.x + HC_REST.y) * 0.73);
    let r02 = hc_cs((a - HC_REST.x + HC_REST.z) * 0.31);
    var pr: array<vec4f, 16>;
    var max_r = 1e-4;
    var d_min = 1e9;
    var d_max = -1e9;
    var w_min = 1e9;
    var w_max = -1e9;
    for (var i = 0u; i < 16u; i++) {
        var v = hc_vertex(i);
        v = hc_rot03(v, r03);
        v = hc_rot12(v, r12);
        v = hc_rot02(v, r02);
        let p = hc_project(v);
        pr[i] = p;
        max_r = max(max_r, length(p.xy));
        d_min = min(d_min, p.z);
        d_max = max(d_max, p.z);
        w_min = min(w_min, p.w);
        w_max = max(w_max, p.w);
    }
    let d_range = max(d_max - d_min, 1e-4);
    let w_range = max(w_max - w_min, 1e-4);
    // fit the cube to the disc whatever the pose, as the original does, and let the voice swell it
    let fit = rad * 0.82 * (1.0 + 0.06 * level + 0.05 * P_kick() * motion) / max_r;

    let d = length(uv);
    let disc = 1.0 - sstep(rad - px, rad + px, d);
    let rim = sstep(rad - 5.0 * px, rad - px, d) * disc;
    var col = mix(C_deep() * 0.85, C_deep() * 0.45, clamp(d / rad, 0.0, 1.0)) * disc;
    col += C_cool() * (0.12 * rim);

    // the edges: near is bright and thick, w tints from cool to warm
    var wire = vec3f(0.0);
    let gain = 0.8 + 0.5 * level;
    let glow_w = 0.1 + 0.5 * level;
    for (var i = 0u; i < 16u; i++) {
        for (var b = 0u; b < 4u; b++) {
            let bit = 1u << b;
            if (i & bit) != 0u {
                continue;
            }
            let pa = pr[i];
            let pb = pr[i | bit];
            let near = ((pa.z + pb.z) * 0.5 - d_min) / d_range;
            let warm = ((pa.w + pb.w) * 0.5 - w_min) / w_range;
            let hw = max((0.0073 + 0.0145 * near) * (1.0 + 0.5 * level), 0.7 * px);
            let dist = hc_seg(uv, pa.xy * fit, pb.xy * fit);
            let cov = 1.0 - sstep(hw - px, hw + px, dist);
            let hx = dist / (hw * 3.2);
            let halo = exp(-hx * hx) * glow_w * 0.35;
            let alpha = 0.22 + 0.7 * near;
            wire += mix(C_cool(), C_warm(), warm) * (alpha * (cov + halo));
        }
    }
    // the vertices: where four edges meet the light stacks, a bead on each, brighter near
    for (var i = 0u; i < 16u; i++) {
        let p = pr[i];
        let near = (p.z - d_min) / d_range;
        let r = max((0.012 + 0.012 * near) * (1.0 + 0.8 * level), 1.2 * px);
        let dist = length(uv - p.xy * fit);
        let bx = dist / r;
        wire += mix(C_cool(), C_warm(), (p.w - w_min) / w_range) * (exp(-bx * bx) * (0.25 + 0.45 * near));
    }

    // the comet: the head glides along its edge of the Gray cycle, the tail of eight edges fades with age
    let weight = clamp(P_listen() + P_think() + P_talk(), 0.0, 1.0);
    let boost = 0.55 + 0.45 * weight + 0.3 * level;
    let head = P_comet() + 5.0;
    let hi = i32(floor(head));
    let fr = head - floor(head);
    var comet = vec3f(0.0);
    for (var m = 0; m <= HC_TRAIL; m++) {
        let from_v = pr[hc_gray(hi - m)];
        var to_v = pr[hc_gray(hi - m + 1)];
        if m == 0 {
            to_v = mix(from_v, pr[hc_gray(hi + 1)], fr);
        }
        let fade = clamp(1.0 - (f32(m) + fr) / f32(HC_TRAIL + 1), 0.0, 1.0);
        let hw = max(0.0145 * (1.0 + 0.4 * level), 0.8 * px);
        let dist = hc_seg(uv, from_v.xy * fit, to_v.xy * fit);
        let cov = 1.0 - sstep(hw - px, hw + px, dist);
        comet += C_comet() * (cov * (0.15 + 0.75 * fade));
    }
    let head_at = mix(pr[hc_gray(hi)], pr[hc_gray(hi + 1)], fr);
    let hd = length(uv - head_at.xy * fit);
    let hr = max(0.03 * (1.0 + 0.5 * level), 1.6 * px);
    comet += C_comet() * (1.0 - sstep(hr - px, hr + px, hd));
    let gx = hd / (hr * 2.6);
    comet += C_comet() * (exp(-gx * gx) * 0.35);

    // light adds: soft-knee so crossings glow and nothing clips flat
    let light = wire * gain + comet * boost;
    col += (vec3f(1.0) - exp(-light * 1.25)) * disc;
    // premultiplied: no channel is lit past the pixel's coverage, so the stage's edge never glows outside the disc
    return vec4f(min(clamp(col, vec3f(0.0), vec3f(1.0)), vec3f(disc)), disc);
}

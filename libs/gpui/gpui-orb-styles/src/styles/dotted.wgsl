// The dotted looks' painter (this repository's port, MIT): thinking-orbs' dot painter (Jakub Antalik, MIT, as the
// megafork voidfab/orbs carries it; the notices are libs/gpui/gpui-orb-styles/LICENSE-thinking-orbs) run per pixel, for
// Orbits, Ribbon, Web and Cube (src/styles/orbits.rs and its three siblings). Each look's fragment follows this text.
//
// src/thinking draws a frame of depth-shaded dots on the CPU: it drops a mark under 0.02 alpha, lifts a radius to the
// mode's floor, applies the sub-pixel floor (a dot under half a pixel is drawn at half a pixel, its alpha cut by the
// area it gained) and paints the edges, then the dots far to near. Here every pixel asks each mark of the look's frame
// whether it covers it, in the same order and by the same rules, keeps the DT_K nearest dots that do (a pixel under
// more is rare at these sizes, and what it drops is behind four others) and composites them far to near.
//
// - Coordinates are the engine's: pixels from the orb's centre, y down, the frame's short side as the engine's size.
// - The ink mirrors on the dark glass (1 - white: near dots bright, thinking::Substrate::Dark), then rides the look's two
//   colours, deep for the far ink and tint for the near.
// - The glass: a disc of radius P_radius() in the look's glass colour behind the dots, lit at its centre by the voice;
//   P_ground() is its opacity (dotted_tests draws the bare dots against the CPU's frame with it at 0).

const DT_TAU: f32 = 6.2831853;
const DT_K: u32 = 4u;

// This pixel, engine pixels from the orb's centre, y down as the CPU's frame has it. `fc` is y up (the prelude flips the
// framebuffer's row: fc.y = res.y - row), so 0.5 res.y - fc.y = row - 0.5 res.y grows downward.
var<private> dt_q: vec2f;
// The nearest dots that cover it: depth, and (ink, alpha x coverage).
var<private> dt_z: array<f32, 4>;
var<private> dt_mark: array<vec2f, 4>;
var<private> dt_n: u32;
// What the dots are drawn over: the glass, then the edges in their order (premultiplied).
var<private> dt_under: vec4f;
// The view: sin and cos of the yaw, sin and cos of the tilt (thinking's Proj, without its centre and scale).
var<private> dt_view_sc: vec4f;

// Starts a pixel; answers the engine's size (the frame's short side, pixels).
fn dt_begin(fc: vec2f) -> f32 {
    dt_q = vec2f(fc.x - 0.5 * u.res.x, 0.5 * u.res.y - fc.y);
    dt_n = 0u;
    dt_under = vec4f(0.0);
    return min(u.res.x, u.res.y);
}

fn dt_view(yaw: f32, tilt: f32) {
    dt_view_sc = vec4f(sin(yaw), cos(yaw), sin(tilt), cos(tilt));
}

// Spin, tilt and the orthographic projection (thinking's Proj::project, about the centre): screen x and y (down) and
// depth. Linear, so a look scales a direction after projecting it.
fn dt_proj(p: vec3f) -> vec3f {
    let sy = dt_view_sc.x;
    let cyw = dt_view_sc.y;
    let st = dt_view_sc.z;
    let ct = dt_view_sc.w;
    let x1 = p.x * cyw + p.z * sy;
    let z1 = -p.x * sy + p.z * cyw;
    let y1 = p.y * ct - z1 * st;
    let z2 = p.y * st + z1 * ct;
    return vec3f(x1, -y1, z2);
}

// thinking's radius_scale: radii were tuned for a 300 pt frame and shrink sub-linearly with the orb.
fn dt_radius_scale(size: f32, pw: f32) -> f32 {
    return pow(size / 300.0, pw);
}

// thinking's fib_dir: stable directions on the unit sphere.
fn dt_fib(i: u32, n: u32) -> vec3f {
    let golden = 3.14159265 * (3.0 - sqrt(5.0));
    let y = 1.0 - (2.0 * (f32(i) + 0.5)) / f32(n);
    let rad = sqrt(max(1.0 - y * y, 0.0));
    let a = f32(i) * golden;
    return vec3f(rad * cos(a), y, rad * sin(a));
}

// The look's ink colour: deep for far ink, tint for near.
fn dt_color(ink: f32) -> vec3f {
    return mix(C_deep(), C_tint(), clamp(ink, 0.0, 1.0));
}

// The glass behind the dots, lit at its centre by the voice's level.
fn dt_glass(fc: vec2f, level: f32) {
    let m = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let r = length(uv);
    let edge = 2.0 / m;
    let cover = (1.0 - sstep(P_radius() - edge, P_radius() + edge, r)) * P_ground();
    let rim = clamp(r / max(P_radius(), 0.01), 0.0, 1.0);
    let lit = C_tint() * (P_glow() * level * exp(-rim * rim * 2.2));
    let rgb = clamp(C_glass() * (1.15 - 0.3 * rim) + lit, vec3f(0.0), vec3f(1.0));
    dt_under = vec4f(rgb * cover, cover);
}

// One dot, by thinking's rules (finalize's skip and floor, the sub-pixel floor, the painter's skip): kept if it is
// among the nearest that cover this pixel.
fn dt_dot(p: vec3f, r_in: f32, white: f32, a_in: f32, r_min: f32) {
    if a_in < 0.02 {
        return;
    }
    var r = max(r_in, r_min);
    var a = a_in;
    if r < 0.5 {
        let k = max(r, 0.0) / 0.5;
        a = max(a * k * k, min(a, 0.02));
        r = 0.5;
    }
    a = min(a, 1.0);
    if a < 0.02 {
        return;
    }
    let d = length(dt_q - p.xy);
    if d >= r + 0.5 {
        return;
    }
    // the rim's box filter, scaled so the dot puts down its own area of ink (the ramp's integral is pi (r^2 + 1/12))
    let alpha = a * clamp(r + 0.5 - d, 0.0, 1.0) * (r * r / (r * r + 1.0 / 12.0));
    let mark = vec2f(1.0 - clamp(white, 0.0, 1.0), alpha);
    if dt_n < DT_K {
        dt_z[dt_n] = p.z;
        dt_mark[dt_n] = mark;
        dt_n += 1u;
        return;
    }
    var lo = 0u;
    for (var i = 1u; i < DT_K; i++) {
        if dt_z[i] < dt_z[lo] {
            lo = i;
        }
    }
    if p.z > dt_z[lo] {
        dt_z[lo] = p.z;
        dt_mark[lo] = mark;
    }
}

// One stroked edge (a capsule of width w), composited at once: the edges are drawn in their order, before the dots.
fn dt_line(a: vec3f, b: vec3f, w: f32, white: f32, alpha_in: f32) {
    let alpha = min(alpha_in, 1.0);
    if alpha < 0.02 {
        return;
    }
    let half = 0.5 * w;
    let ab = b.xy - a.xy;
    let ap = dt_q - a.xy;
    let t = clamp(dot(ap, ab) / max(dot(ab, ab), 1e-12), 0.0, 1.0);
    let d = length(ap - t * ab);
    if d >= half + 0.5 {
        return;
    }
    // the pixel's box filter across the stroke
    let cover = clamp(min(d + 0.5, half) - max(d - 0.5, -half), 0.0, 1.0);
    let al = alpha * cover;
    dt_under = vec4f(dt_color(1.0 - clamp(white, 0.0, 1.0)) * al, al) + dt_under * (1.0 - al);
}

// The pixel: the kept dots far to near over the glass and the edges, their ink lifted by `gain`.
fn dt_end(gain: f32) -> vec4f {
    for (var i = 1u; i < dt_n; i++) {
        var j = i;
        loop {
            if j == 0u || dt_z[j - 1u] <= dt_z[j] {
                break;
            }
            let z = dt_z[j];
            let m = dt_mark[j];
            dt_z[j] = dt_z[j - 1u];
            dt_mark[j] = dt_mark[j - 1u];
            dt_z[j - 1u] = z;
            dt_mark[j - 1u] = m;
            j -= 1u;
        }
    }
    var out = dt_under;
    for (var i = 0u; i < dt_n; i++) {
        let m = dt_mark[i];
        let rgb = clamp(dt_color(m.x) * gain, vec3f(0.0), vec3f(1.0));
        out = vec4f(rgb * m.y, m.y) + out * (1.0 - m.y);
    }
    return out;
}

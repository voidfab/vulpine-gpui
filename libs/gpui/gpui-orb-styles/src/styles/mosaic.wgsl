// Mosaic: voice-ring's pixel, drawn per pixel. Ported from Libraries.dev's packages/voice-ring (src/engine/pixel.ts,
// core.ts's vnoise3 and finalizeFrame, paint.ts's square dots; MIT, Copyright (c) 2026 Jakub Antalik; the notice is
// libs/gpui/gpui-orb-styles/LICENSE-voice-ring). See src/styles/mosaic.rs.
//
// - Upstream samples a sphere on a fixed screen grid (17 cells across at 200 px) and paints each cell a square pixel,
//   halftone shaded: the lit side in big dense pixels, the shadow side in small faint ones, the limb fading. A soft
//   texture drifts over the surface, so the ball turns under the grid. A voice bulges the outline and lights the ball
//   in rings from the centre out, the lows in the middle and the highs at the rim, from the face's eight-slot spectrum
//   (`voice_s0` .. `voice_s7`, src/voice_shape.rs; upstream's sixteen in pairs). Thinking spins the texture and sweeps a scan line.
// - A pixel never leaves its cell (its half side stops short of the cell's), so each pixel of the target asks only its
//   own cell; no sort.
// - Opal colours the pixels from the centre out (the spectrum's warm crown in the middle, its blues at the rim), so the
//   rings read in colour as well as in size.
// - The quiet room (on the bar): while it listens and nobody talks, slow rings ripple out through the spectrum's eight
//   rings on the ambient clock (`mo_quiet`), a crest every 3 s, a ring and a half across the ball, the ripple's mean
//   over the disc taken out so the ball's light holds level. Weighted by the listening state, the motion and the
//   voice's absence, so idle, thinking, speaking, the mic off and Reduce Motion draw the bytes and a voice lights the
//   rings as it did.

const MO_RADIUS: f32 = 0.72;
const MO_CELLS: f32 = 17.0;
const MO_R_MIN: f32 = 0.4;
const MO_SPEED: f32 = 1.2;
// the light: up and to the left, in front (|L| baked)
const MO_L: vec3f = vec3f(-0.45, 0.55, 0.7);
const MO_LN: f32 = 0.9974969;
// The quiet room's ripple: its depth in the voice's units, its wavenumber across the ball's radius (a ring and a half)
// and its period on the ambient clock (which runs at half real time: a crest every 3 s).
const MO_RIPPLE: f32 = 1.0;
const MO_RIPPLE_K: f32 = 9.424778;
const MO_RIPPLE_PERIOD: f32 = 1.5;

// The voice's ring at `rho` (0 the centre, 1 the rim): the spectrum's slot there.
fn mo_ring(rho: f32) -> f32 {
    switch u32(clamp(floor(rho * 8.0), 0.0, 7.0)) {
        case 0u: { return P_voice_s0(); }
        case 1u: { return P_voice_s1(); }
        case 2u: { return P_voice_s2(); }
        case 3u: { return P_voice_s3(); }
        case 4u: { return P_voice_s4(); }
        case 5u: { return P_voice_s5(); }
        case 6u: { return P_voice_s6(); }
        default: { return P_voice_s7(); }
    }
}

// The quiet room's ripple at `rho` while it listens (0 otherwise): a slow wave running out through the spectrum's eight
// rings (each ring takes the wave at its middle, so the rings light as the voice's do), less its mean over the disc
// (each ring weighed by its area), so the light moves outward and the whole holds level. It gives way to a voice.
fn mo_quiet(rho: f32, level: f32) -> f32 {
    let w = P_listen() * (1.0 - u.still) * (1.0 - level);
    if w <= 0.0 {
        return 0.0;
    }
    let phase = VR_TAU * u.time / MO_RIPPLE_PERIOD;
    let ring = (floor(clamp(rho, 0.0, 0.999) * 8.0) + 0.5) / 8.0;
    var mean = 0.0;
    for (var s = 0; s < 8; s++) {
        let at = (f32(s) + 0.5) / 8.0;
        mean += (2.0 * f32(s) + 1.0) / 64.0 * sin(MO_RIPPLE_K * at - phase);
    }
    return w * MO_RIPPLE * (sin(MO_RIPPLE_K * ring - phase) - mean);
}

fn orb(fc: vec2f) -> vec4f {
    let css = vr_css();
    let dev = vr_dev(MO_RADIUS);
    let q = vr_q(fc, dev);
    let px = 1.0 / dev;
    let half = 0.5 * css;

    let level = vr_level();
    let work = P_think();
    let t = 2.0 * MO_SPEED * u.time;
    let td = t + P_drive();
    let base = half * MO_RADIUS;
    let big_r = base * (1.0 + P_zoom() * level) * (1.0 - 0.06 * work);

    // the grid stays put: the cell this pixel lies in
    let n = max(4.0, vr_count(MO_CELLS, css, 0.5));
    let cell = 2.0 * base / n;
    let most = cell / 2.0 - max(0.5, cell * P_gap() / 2.0);
    // upstream's grid runs from the frame's corner at half + i cell; the centre is a cell's centre
    let ij = round(q / cell);
    let c = ij * cell;
    var out = vr_glass(fc);

    let nx = c.x / big_r;
    let ny = -c.y / big_r;
    // the outline's bulges round the rim: sines average to nothing, so the ball bulges without changing size
    let deform = P_deform();
    let a_lobe = 0.012 + (0.09 * P_voice_lo() + 0.03 * level) * deform;
    let a_fine = (0.035 * P_voice_mid() + 0.025 * P_voice_hi()) * deform;
    let ang = vr_atan2(ny, nx);
    let bulge = a_lobe * (0.55 * sin(2.0 * ang + 0.9 * td) + 0.45 * sin(3.0 * ang - 0.7 * td + 1.3))
        + a_fine * sin(7.0 * ang + 2.3 * td) * sin(5.0 * ang - 1.7 * td);
    let rho = length(vec2f(nx, ny)) / (1.0 + bulge);
    if rho < 1.0 {
        // the point on the sphere under this cell
        let k = 1.0 / (1.0 + bulge);
        let v = vec3f(nx * k, ny * k, 0.0);
        let vz = sqrt(max(0.0, 1.0 - v.x * v.x - v.y * v.y));
        let shade = P_shade();
        let lambert = clamp((v.x * MO_L.x + v.y * MO_L.y + vz * MO_L.z) / MO_LN, 0.0, 1.0);
        let lit = 1.0 - shade + shade * lambert;
        // the texture, turned back onto the ball so it travels with the turn (upstream's v.spin is `spin`)
        let yaw = P_turn() * t + 0.1 * td + 0.5 * P_spin();
        let sy = sin(yaw);
        let cyw = cos(yaw);
        let st = sin(0.35);
        let ct = cos(0.35);
        let gy = v.y * ct + vz * st;
        let z1 = -v.y * st + vz * ct;
        let gx = v.x * cyw - z1 * sy;
        let gz = v.x * sy + z1 * cyw;
        let tex = P_texture();
        let cn = 0.65 * vr_noise3(vec3f(gx * 2.2 + td * 0.15, gy * 2.2, gz * 2.2 - td * 0.1))
            + 0.35 * vr_noise3(vec3f(gx * 4.6 - td * 0.2, gy * 4.6 + 7.3, gz * 4.6));
        let surface = 1.0 - tex + tex * vr_smooth(0.32, 0.68, cn);
        // the voice in rings, its spectrum laid from the centre to the rim, and the quiet room's ripple while it listens
        let voice = 0.35 * level + 0.85 * mo_ring(rho) + mo_quiet(rho, level);
        let scan_y = 0.95 * sin(t * 1.3);
        let sdy = v.y - scan_y;
        let scan = exp(-(sdy * sdy) / 0.01) * work;
        // how much of its room the pixel fills: light and texture set the halftone, the voice and the scan grow it, the
        // limb shrinks it
        let fade = P_fade();
        let strength = P_strength();
        let edge = 1.0 - 0.4 * fade * (1.0 - vz);
        let fill = (0.35 + 0.75 * lit * surface + 0.3 * voice + 0.2 * scan) * edge * P_size();
        let ink = 0.22 + 0.62 * lit * surface + 0.22 * voice + 0.3 * scan;
        let white = clamp(1.0 - ink * strength, 0.0, 1.0);
        let a = clamp((1.0 - 0.75 * fade * (1.0 - sqrt(vz))) * strength, 0.0, 1.0);
        if a >= 0.02 {
            let r = max(most * min(1.0, fill), MO_R_MIN);
            // the square's cover of this device pixel (a box filter on each axis)
            let lo = max(q - vec2f(0.5 * px), c - vec2f(r));
            let hi = min(q + vec2f(0.5 * px), c + vec2f(r));
            let span = max(hi - lo, vec2f(0.0)) / px;
            let cover = span.x * span.y * a;
            let grey = 1.0 - white;
            var rgb = C_ink() * grey;
            if P_palette() > 0.001 {
                let tt = 2.0 * u.time;
                let o = 0.04 + 0.82 * rho + 0.04 * P_drift() * sin(tt * 0.2);
                rgb = mix(rgb, vr_opal(o) * (0.3 + 0.9 * grey), P_palette());
            }
            out = vec4f(rgb * cover, cover) + out * (1.0 - cover);
        }
    }
    return vr_finish(out);
}

// SHDR-27, ported from orbkit's orbs/orbs/shdr-27.tsx (MIT, Copyright (c) 2026 zzzzshawn; libs/gpui/gpui-orb-styles/LICENSE-orbkit).
//
// A weather-radar mosaic: fronts of colour-classed pixels sweeping across the ball. The reference is a precipitation
// map drawn as a coarse grid of square dots on cream paper, each dot one of a handful of flat colours (grey, blue,
// cyan, green, red, yellow, a rare magenta at the peaks), thinning out to nothing in the quiet areas.
//
// - THE FIELD. The sphere is twisted by a handful of vortices (hashed points on it, each rotating the space about
//   the axis through it by a Gaussian-falloff angle, alternating in sense), and two 3D fbm scales are read through
//   that twist and MULTIPLIED: a broad one decides where the storm systems are, a finer one gives each a core and
//   ragged edges. The noise drifts through the twist on the integrated clock. A threshold window and a response
//   curve cut the intensity out of it.
// - THE MOSAIC. The field is read ONCE per cell, at the cell's centre, so every dot is one flat colour. The intensity
//   is quantized into seven classes, with a per-cell hash added first so the class boundaries dither into speckle.
// - DROPOUT. Each cell hashes against a density that rises with the intensity; the hash re-rolls on the ambient clock
//   at a slow rate, so the scatter twinkles without the fronts moving.
// - THE DOT. A square, inset in its cell so the paper shows as a lattice between dots.
//
// The grid lives on a stereographic wrap of the dome as it faces the viewer, while the field is evaluated in 3D on
// the sphere's own points, so the roll only rotates the picture under the pixels. Surface-lit and mask-bounded, so
// alpha IS coverage: premultiplied output, as in dither.
//
// Port note: orbkit kept the volume-reactive quiet threshold in a GLSL global; here it is an argument of
// s27_intensity.

const S27_VORTICES: i32 = 6;
const S27_FBM3_OCT: i32 = 4;

// 3D value noise. The prelude's noise is 2D, and a 2D field wrapped onto the ball has to be projected, and every
// projection either distorts or seams somewhere. Evaluating the field ON the sphere's own points needs nothing
// projected: the roll is just a rotation of the sample point. The prelude's integer hash, the same bits on every GPU
// (it was a sin hash).
fn s27_hash3(p: vec3f) -> f32 {
    return hash3(p);
}

fn s27_noise3(p: vec3f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    let n000 = s27_hash3(i);
    let n100 = s27_hash3(i + vec3f(1.0, 0.0, 0.0));
    let n010 = s27_hash3(i + vec3f(0.0, 1.0, 0.0));
    let n110 = s27_hash3(i + vec3f(1.0, 1.0, 0.0));
    let n001 = s27_hash3(i + vec3f(0.0, 0.0, 1.0));
    let n101 = s27_hash3(i + vec3f(1.0, 0.0, 1.0));
    let n011 = s27_hash3(i + vec3f(0.0, 1.0, 1.0));
    let n111 = s27_hash3(i + vec3f(1.0, 1.0, 1.0));
    return mix(
        mix(mix(n000, n100, f.x), mix(n010, n110, f.x), f.y),
        mix(mix(n001, n101, f.x), mix(n011, n111, f.x), f.y),
        f.z
    );
}

fn s27_fbm3(p_in: vec3f) -> f32 {
    var p = p_in;
    var v = 0.0;
    var a = 0.5;
    for (var i = 0; i < S27_FBM3_OCT; i++) {
        v += a * s27_noise3(p);
        p = p * 2.03 + vec3f(11.7, 7.3, 3.1);
        a *= 0.5;
    }
    return v;
}

// rotate v about the unit axis k by angle a (Rodrigues)
fn s27_rotate_about(v: vec3f, k: vec3f, a: f32) -> vec3f {
    let c = cos(a);
    let s = sin(a);
    return v * c + cross(k, v) * s + k * dot(k, v) * (1.0 - c);
}

// the precipitation intensity, 0..1, at a point of the unit sphere
fn s27_intensity(sp: vec3f, t: f32, lo_now: f32) -> f32 {
    var q = sp;
    // The vortices: hashed points on the sphere, each twisting the space around itself, a rotation about the axis
    // through it by an angle that falls off with the angular distance, alternating in sense. The centres wander
    // slowly so no spiral sits still.
    for (var k = 0; k < S27_VORTICES; k++) {
        let fk = f32(k);
        var c = normalize(vec3f(
            hash(vec2f(fk * 3.7, 1.1)) - 0.5,
            hash(vec2f(fk * 5.9, 2.3)) - 0.5,
            hash(vec2f(fk * 7.1, 4.9)) - 0.5
        ));
        c = s27_rotate_about(c, vec3f(0.0, 1.0, 0.0), sin(t * 0.09 + fk * 1.7) * 0.25);
        let ang = acos(clamp(dot(q, c), -1.0, 1.0));
        let fall = exp(-ang * ang / (P_vortex() * P_vortex()));
        let a = P_swirl() * fall * select(-1.0, 1.0, gmod(fk, 2.0) < 0.5);
        q = s27_rotate_about(q, c, a);
    }

    // bend, then drift the noise through the twisted space
    let w = vec3f(s27_noise3(q * 1.3 + 2.1), s27_noise3(q * 1.3 + 7.3), s27_noise3(q * 1.3 + 4.4)) - 0.5;
    q += w * P_warp();
    let pq = q * P_freq() + vec3f(t * 0.22, -t * 0.13, t * 0.07);

    // Two scales multiplied, not added: a broad mask decides WHERE the storms are, a finer field gives each one a
    // core and ragged edges. Adding them fills the whole sphere with mid-tones; multiplying leaves the calm between
    // systems genuinely empty and puts the peaks inside the cells, which draws the concentric class rings.
    let big = clamp((s27_fbm3(pq) - 0.5) * 3.0 + 0.5, 0.0, 1.0);
    let fine = clamp((s27_fbm3(pq * 2.6 + 4.7) - 0.5) * 2.4 + 0.5, 0.0, 1.0);
    var f = big * (0.55 + 0.45 * fine);

    f = clamp((f - lo_now) / max(P_hi() - lo_now, 0.01), 0.0, 1.0);
    // a response curve: the top classes are the rare peaks of a real map
    return pow(f, P_curve());
}

fn orb(fc: vec2f) -> vec4f {
    // input lowers the window (more of the field reads as weather), output fills the dots in
    let radarLoNow = P_lo() - 0.08 * u.input_level;
    let radarDensityNow = P_density() * (1.0 + 0.5 * u.output_level);

    let uv = orb_uv(fc);
    let rd = length(uv);
    let R = P_radius();
    let mask = sstep(0.012, -0.012, rd - R);

    if (mask <= 0.0) {
        return vec4f(0.0);
    }

    let pl = uv / R;
    let r2 = dot(pl, pl);
    let z = sqrt(max(1.0 - r2, 0.0));
    let n = vec3f(pl, z);

    let t = P_speed(); // integrated clock: the weather drifts

    // The pixel grid lives on the UNROLLED dome: a stereographic wrap of the front hemisphere as it faces the viewer,
    // which compresses gently toward the limb and never changes. The picture rolls underneath it. Laying the grid on
    // the rolled dome instead put the projection's blow-up wherever the roll had turned it, and the cells smeared.
    let st = n.xy / (1.3 + n.z) * P_scale();
    let g = st * P_cells();
    let cell = floor(g);
    let fr = fract(g) - 0.5;

    // the cell centre, back on the dome: invert the wrap, then roll it and read the field there, once per cell, so
    // every dot is one flat colour
    let v = (cell + 0.5) / P_cells() / P_scale();
    let vv = dot(v, v);
    let A = vv + 1.0;
    let B = 2.6 * vv;
    let C = 1.69 * vv - 1.0;
    let zc = (-B + sqrt(max(B * B - 4.0 * A * C, 0.0))) / (2.0 * A);
    let nc = vec3f(v * (1.3 + zc), zc);
    let cr = cos(P_spin());
    let sr = sin(P_spin());
    let spc = vec3f(nc.x * cr - nc.z * sr, nc.y, nc.x * sr + nc.z * cr);

    let f = s27_intensity(spc, t, radarLoNow);

    // dither the class boundaries with a per-cell hash, then quantize into the legend's seven classes. The bands are
    // NOT even: red is broad and green thin, as on the reference, and magenta is the rare peak.
    let h = hash(cell + 11.7);
    let fd = clamp(f + (h - 0.5) * P_dither(), 0.0, 1.0);
    var cls = 0.0;
    cls += step(0.10, fd);
    cls += step(0.26, fd);
    cls += step(0.38, fd);
    cls += step(0.46, fd);
    cls += step(0.78, fd);
    cls += step(0.94, fd);

    // dropout: density rises with the intensity; the hash re-rolls slowly. The roll used to step on `floor` of the
    // clock, so dots popped in and out a whole frame at a time; now each dot fades between its two rolls across the
    // twinkle frame (an eased crossfade), on the twinkle's own integrated clock.
    let tw = P_twinkle();
    let tw0 = floor(tw);
    let tww = sstep(0.0, 1.0, tw - tw0);
    let density = mix(P_sparse(), 1.0, sstep(0.0, 0.6, f)) * radarDensityNow;
    let keep0 = step(hash(cell + vec2f(tw0 * 3.7, -tw0 * 1.3)), density);
    let keep1 = step(hash(cell + vec2f((tw0 + 1.0) * 3.7, -(tw0 + 1.0) * 1.3)), density);
    let keep = mix(keep0, keep1, tww);

    // the dot: a square inset in its cell
    let dsq = max(abs(fr.x), abs(fr.y));
    let dotMask = 1.0 - sstep(P_dot() - 0.06, P_dot() + 0.06, dsq);

    // the class palette
    var ink = C_c0();
    ink = select(ink, C_c1(), cls > 0.5 && cls < 1.5);
    ink = select(ink, C_c2(), cls > 1.5 && cls < 2.5);
    ink = select(ink, C_c3(), cls > 2.5 && cls < 3.5);
    ink = select(ink, C_c4(), cls > 3.5 && cls < 4.5);
    ink = select(ink, C_c5(), cls > 4.5 && cls < 5.5);
    ink = select(ink, C_c6(), cls > 5.5);

    var col = mix(C_paper(), ink, vec3f(dotMask * keep));

    // paper grain, so the flats are not dead (crossfaded across the twinkle frame, as the dots are)
    let pg = mix(hash(floor(fc / 2.0) + tw0), hash(floor(fc / 2.0) + tw0 + 1.0), tww);
    col *= 1.0 + (pg - 0.5) * P_grain();

    // The scope (this style's own): a radar beam sweeps the map on its own clock, the dots it passes burning bright and
    // fading behind it like phosphor, and each onset of the voice is a ping, a range ring going out from the centre
    // while it speaks and closing in from the rim while it listens. The beam burns with the voice it follows: your
    // level while it listens, its own while it speaks.
    let ang = atan2(pl.y, pl.x);
    let behind = gmod(P_sweep() - ang, 6.28318530718);
    let beam_amp = P_listen() * (0.5 + 0.8 * u.input_level) + P_talk() * (0.3 + 0.9 * u.output_level)
        + 0.35 * P_think();
    let trail = exp(-behind * 1.4) * beam_amp;
    col += ink * dotMask * keep * trail * 0.55;
    col = mix(col, C_c3(), vec3f(exp(-behind * 28.0) * beam_amp * 0.35));
    let scope = P_listen() + P_talk();
    let pr = sqrt(r2);
    let rings = max(
        1.0 - sstep(0.008, 0.03, abs(pr - 0.36)),
        max(1.0 - sstep(0.008, 0.03, abs(pr - 0.7)), 1.0 - sstep(0.006, 0.022, min(abs(pl.x), abs(pl.y))))
    );
    col = mix(col, C_c3() * 0.7, vec3f(rings * scope * 0.6));
    col = mix(col, col * vec3f(0.86, 1.0, 0.9), vec3f(0.35 * scope));
    let travel = 1.0 - P_kick();
    let ping_r = mix(travel, 1.0 - travel, P_listen());
    let ping = exp(-pow((sqrt(r2) - ping_r) / 0.045, 2.0)) * P_kick() * (P_talk() + P_listen());
    col = mix(col, C_c3() * 0.8, vec3f(ping * 0.75));

    // dome shading keeps the ball a ball under the mosaic
    let lambert = clamp(dot(n, normalize(vec3f(-0.45, 0.55, 0.7))), 0.0, 1.0);
    col *= 1.0 - P_light() * (1.0 - lambert);
    let fres = pow(1.0 - z, 3.0);
    col = mix(col, C_c0(), vec3f(fres * P_rim()));

    // Surface orb bounded by a mask: alpha IS coverage, so premultiply, the opposite convention from the emissive
    // orbs (see orbkit's shdr-31).
    let a = mask;
    return vec4f(max(col, vec3f(0.0)) * a, a);
}

// The lit pictures (added the lamps): a ribbon, a rail, a comet, a gauge, a row of beacons, a timeline node, the NOW
// beam and a share bar, each one full-screen triangle over a small data buffer. Every mark is a rounded shape lit from
// above (a shade toward its foot, a highlight band under its top, a bright rim, a fine grain) standing on a floor that
// mirrors it, with its color spilled as light on the ground around it and a ruler of hairline ticks to read it by; an
// arrival runs left to right behind a bright leading edge, and the pointer, when it is over the picture, lifts what it
// is on. No glyph is drawn here.
//
// A picture is light on glass, not a painted box. The program answers premultiplied color over nothing, in a texture
// `bleed` points bigger on every side than the picture's layout box, so a halo, a spark, a breath ring and a pointer
// lift run past the box and die by their own falloff; before, each was cut flat 4 pt inside it. `p` is still measured
// from the box's top left and `u.a.xy` is still the box.

struct FullOut {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FullOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    var o: FullOut;
    o.pos = vec4f(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2f(p.x, 1.0 - p.y);
    return o;
}

struct U {
    a: vec4f,        // picture px (w, h), the arrival 0..1, px per point
    b: vec4f,        // mode (0 ribbon, 1 rail, 2 comet, 3 gauge, 4 beacons, 5 node, 6 beam, 7 share), parts, steps
                     // or lamps, the pointer px (x < 0: none)
    c: vec4f,        // x, y: ribbon: the rest's share; comet: from, to; gauge, share: value; node: above, below
                     // z: the bleed px around the box; w: how far a move has run (0..1; 1 at rest), for the looks
    ground: vec4f,
    track: vec4f,
    hairline: vec4f,
    ink: vec4f,
    quiet: vec4f,
    tone: vec4f,     // a comet's, a gauge's, a node's, the beam's or a share's color
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> d: array<f32>;

const PI: f32 = 3.14159265;

// Coverage of a shape at signed distance `dist` px from its edge (inside is negative).
fn cover(dist: f32) -> f32 {
    return clamp(0.5 - dist, 0.0, 1.0);
}

// `rgb` at coverage `a` over `col` (premultiplied).
fn over(col: vec4f, rgb: vec3f, a: f32) -> vec4f {
    let k = clamp(a, 0.0, 1.0);
    return col * (1.0 - k) + vec4f(rgb * k, k);
}

// The arrival has begun: 0 before it, 1 a few frames in, so nothing stands in an empty picture's first frame.
fn born() -> f32 {
    return smoothstep(0.0, 0.07, u.a.z);
}

fn line(dist_px: f32, width: f32) -> f32 {
    return 1.0 - smoothstep(width * 0.5, width * 0.5 + 1.0, dist_px);
}

fn sd_round(p: vec2f, half: vec2f, r: f32) -> f32 {
    let q = abs(p) - half + vec2f(r);
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// A lit mark's color at height `v` (-1 its top, 1 its foot), `dist` px inside its edge: shaded toward the foot, a
// highlight band under the top edge, a bright rim along the top, a two-point grain.
fn lit(base: vec3f, v: f32, dist: f32, p: vec2f) -> vec3f {
    let s = u.a.w;
    var col = mix(base * 1.06, base * 0.66, smoothstep(-0.4, 1.0, v));
    let band = (v + 0.48) / 0.3;
    col = mix(col, vec3f(1.0), exp(-band * band) * 0.3);
    let rim = line(abs(dist + 0.75 * s), s) * smoothstep(0.2, -0.6, v);
    col = mix(col, vec3f(1.0), rim * 0.35);
    let grain = 0.95 + 0.05 * step(0.5, fract(p.y / (2.0 * s)));
    return col * grain;
}

fn pointer_on() -> bool {
    return u.b.z >= 0.0;
}

// How near the pointer is (1 at it, falling off over `radius` px), 0 with no pointer.
fn near(p: vec2f, radius: f32) -> f32 {
    if (!pointer_on()) {
        return 0.0;
    }
    return exp(-length(p - u.b.zw) / radius);
}

// The arrival's leading edge, px from the picture's left. It ends past the right edge by more than a mark takes to
// land, so at the arrival's end every mark is whole.
fn lead_px() -> f32 {
    return u.a.z * (u.a.x + 36.0 * u.a.w);
}

fn spark(p: vec2f, cy: f32, reach: f32) -> f32 {
    let s = u.a.w;
    // it fades in as the arrival starts and out as it ends, and it too dies inside the bleed
    let live = born() * smoothstep(1.0, 0.9, u.a.z);
    let across = exp(-abs(p.x - lead_px()) / (2.5 * s));
    let along = exp(-abs(p.y - cy) / reach);
    return across * along * live * inset(p);
}

// How far a mark that starts at `x0` has grown as the edge passes it (0..1), and its overshoot while it lands.
fn landed(x0: f32) -> f32 {
    return smoothstep(0.0, 1.0, clamp((lead_px() - x0) / (26.0 * u.a.w), 0.0, 1.0));
}

fn swell(grown: f32) -> f32 {
    return grown * (1.0 + 0.3 * sin(grown * PI) * (1.0 - step(1.0, u.a.z)));
}

fn diag(p: vec2f, period: f32, shift: f32) -> f32 {
    return step(0.5, fract((p.x + p.y + shift) / period));
}

// Light that never meets the texture's edge: 1 over the box and the inner bleed, falling to 0 over the outer 0.6 of
// the bleed, where the light's own falloff has already taken most of it.
fn inset(p: vec2f) -> f32 {
    let b = max(u.c.z, 1.0);
    let edge = min(min(p.x, u.a.x - p.x), min(p.y, u.a.y - p.y)) + b;
    return smoothstep(0.0, 0.6 * b, edge);
}

// A ruler hanging under `y`: a tick every tenth of the span `x0..x1`, taller at the quarters.
fn ruler(p: vec2f, x0: f32, x1: f32, y: f32) -> f32 {
    let s = u.a.w;
    let span = max(x1 - x0, 1.0);
    let t = (p.x - x0) / span;
    if (t < -0.002 || t > 1.002) {
        return 0.0;
    }
    let tenth = abs(fract(t * 10.0 + 0.5) - 0.5) * span / 10.0;
    let quarter = abs(fract(t * 4.0 + 0.5) - 0.5) * span / 4.0;
    let below = p.y - y;
    let small = line(tenth, s) * step(0.0, below) * step(below, 2.5 * s);
    let tall = line(quarter, s) * step(0.0, below) * step(below, 5.0 * s);
    return max(small * 0.7, tall);
}

// Corner ticks around the picture (the forecast's brackets): 7 pt arms, 2 pt in.
fn brackets(p: vec2f) -> f32 {
    let s = u.a.w;
    let lo = vec2f(2.0 * s);
    let hi = u.a.xy - 2.0 * s;
    var a = 0.0;
    for (var i = 0; i < 4; i++) {
        let c = vec2f(select(lo.x, hi.x, (i & 1) == 1), select(lo.y, hi.y, (i & 2) == 2));
        let q = abs(p - c);
        // each arm runs 7 pt into the box and 2 pt out to its edge, never into the bleed
        let into = (p - c) * vec2f(select(1.0, -1.0, (i & 1) == 1), select(1.0, -1.0, (i & 2) == 2));
        let arm_y = step(-2.0 * s, into.y) * step(into.y, 7.0 * s);
        let arm_x = step(-2.0 * s, into.x) * step(into.x, 7.0 * s);
        a = max(a, line(q.x, s) * arm_y + line(q.y, s) * arm_x);
    }
    return min(a, 1.0);
}

// A mark's mirror on the floor `gap` px under its foot: how much of its color the floor shows at `p`.
fn mirror(p: vec2f, center: vec2f, half: vec2f, r: f32, gap: f32) -> f32 {
    let s = u.a.w;
    let floor_y = center.y + half.y + gap;
    let below = p.y - floor_y;
    if (below < 0.0) {
        return 0.0;
    }
    let q = vec2f(p.x, 2.0 * floor_y - p.y);
    return cover(sd_round(q - center, half, r)) * 0.3 * exp(-below / (4.5 * s));
}

// ---- ribbon ----------------------------------------------------------------------------------------------------

fn part_share(i: i32) -> f32 {
    return d[i * 4];
}

fn item_tone(i: i32) -> vec3f {
    return vec3f(d[i * 4 + 1], d[i * 4 + 2], d[i * 4 + 3]);
}

// A step or a lamp (8 floats): its look and tone, then the look and tone it is leaving (look < 0: none).
fn step_kind(i: i32) -> f32 {
    return d[i * 8];
}

fn step_tone(i: i32) -> vec3f {
    return vec3f(d[i * 8 + 1], d[i * 8 + 2], d[i * 8 + 3]);
}

fn was_kind(i: i32) -> f32 {
    return d[i * 8 + 4];
}

fn was_tone(i: i32) -> vec3f {
    return vec3f(d[i * 8 + 5], d[i * 8 + 6], d[i * 8 + 7]);
}

// How much of the look a mark is leaving (x) and of the one it takes (y) is drawn `u.c.w` of the way through a move.
// The same tone dissolves; another tone goes out before the new one comes on, so two colors never mix to mud.
fn looks(was: f32, old_tone: vec3f, new_tone: vec3f) -> vec2f {
    let f = u.c.w;
    if (was < 0.0 || f >= 1.0) {
        return vec2f(0.0, 1.0);
    }
    if (distance(old_tone, new_tone) < 0.06) {
        let k = smoothstep(0.15, 0.85, f);
        return vec2f(1.0 - k, k);
    }
    return vec2f(1.0 - smoothstep(0.0, 0.5, f), smoothstep(0.5, 1.0, f));
}

// `col` with the old look's drawing `a` and the new one's `b` laid by `w`.
fn laid(col: vec4f, a: vec4f, b: vec4f, w: vec2f) -> vec4f {
    return col * max(1.0 - w.x - w.y, 0.0) + a * w.x + b * w.y;
}

fn ribbon_px(p: vec2f) -> vec4f {
    let res = u.a.xy;
    let s = u.a.w;
    let n = i32(u.b.y);
    let rest = u.c.x;
    let gap = 2.0 * s;
    let pad = 6.0 * s;
    let cy = 15.0 * s;
    let half_h = 8.0 * s;
    var drawn = 0.0;
    for (var i = 0; i < n; i++) {
        drawn += step(0.00001, part_share(i));
    }
    drawn += step(0.00001, rest);
    let usable = res.x - 2.0 * pad - gap * max(drawn - 1.0, 0.0);
    let lead = lead_px();
    var col = vec4f(0.0);
    // the ruler the shares are read on, and the corner ticks
    let seen = step(p.x, lead);
    col = over(col, u.hairline.rgb, ruler(p, pad, res.x - pad, res.y - 9.0 * s) * seen);
    col = over(col, u.quiet.rgb, brackets(p) * 0.45);
    // the light each part spills on the ground and its mirror on the floor, then the parts themselves
    for (var layer = 0; layer < 2; layer++) {
        var x = pad;
        for (var i = 0; i < n; i++) {
            let share = part_share(i);
            if (share <= 0.00001) {
                continue;
            }
            let w = usable * share;
            let x0 = x;
            let x1 = x + w;
            x = x1 + gap;
            let xe = min(x1, lead);
            if (xe <= x0) {
                continue;
            }
            var hh = half_h * swell(landed(x0));
            var focus = 1.0;
            if (pointer_on()) {
                let on = step(x0 - gap * 0.5, u.b.z) * step(u.b.z, x1 + gap * 0.5);
                hh += on * 2.0 * s;
                focus = mix(0.5, 1.0, on);
            }
            let tone = mix(u.ground.rgb, item_tone(i), focus);
            let center = vec2f((x0 + xe) * 0.5, cy);
            let half = vec2f((xe - x0) * 0.5, max(hh, 0.5));
            let r = min(4.0 * s, min(half.x, half.y));
            let dist = sd_round(p - center, half, r);
            if (layer == 0) {
                col = over(col, tone, exp(-max(dist, 0.0) / (5.0 * s)) * 0.34 * focus * inset(p));
                col = over(col, tone, mirror(p, center, half, r, 2.0 * s) * mix(0.35, 1.0, focus));
            } else {
                let v = (p.y - cy) / max(hh, 1.0);
                var body = lit(tone, v, dist, p);
                body = mix(body, vec3f(1.0), near(p, 14.0 * s) * 0.16);
                col = over(col, body, cover(dist));
            }
        }
        if (rest > 0.00001 && layer == 1) {
            let x0 = x;
            let x1 = x + usable * rest;
            let xe = min(x1, lead);
            if (xe > x0) {
                let hh = half_h * swell(landed(x0));
                let center = vec2f((x0 + xe) * 0.5, cy);
                let half = vec2f((xe - x0) * 0.5, max(hh, 0.5));
                let dist = sd_round(p - center, half, min(4.0 * s, min(half.x, half.y)));
                col = over(col, u.quiet.rgb, cover(dist) * diag(p, 5.0 * s, 0.0) * 0.5);
                col = over(col, u.quiet.rgb, line(abs(dist + 0.5 * s), s) * 0.9);
            }
        }
    }
    col = over(col, u.ink.rgb, spark(p, cy, 9.0 * s));
    return col;
}

// ---- rail ------------------------------------------------------------------------------------------------------

// One step of a rail between `x0` and `x1` drawn by `kind` in `tone0` over `col`: `layer` 0 is its light and its
// mirror, 1 its body.
fn rail_step(col_in: vec4f, p: vec2f, x0: f32, x1: f32, kind: f32, tone0: vec3f, layer: i32) -> vec4f {
    let s = u.a.w;
    let gap = 5.0 * s;
    let cy = 12.0 * s;
    let half_h = 6.0 * s;
    var col = col_in;
    let grown = swell(landed(x0));
    if (grown <= 0.0) {
        return col;
    }
    var hh = half_h * grown;
    var focus = 1.0;
    if (pointer_on()) {
        let on = step(x0 - gap * 0.5, u.b.z) * step(u.b.z, x1 + gap * 0.5);
        hh += on * 1.5 * s;
        focus = mix(0.55, 1.0, on);
    }
    let tone = mix(u.ground.rgb, tone0, focus);
    let center = vec2f((x0 + x1) * 0.5, cy);
    let half = vec2f((x1 - x0) * 0.5, max(hh, 0.5));
    let r = min(3.5 * s, min(half.x, half.y));
    let dist = sd_round(p - center, half, r);
    let v = (p.y - cy) / max(hh, 1.0);
    // how much of this step the arrival's edge has filled
    let filled = step(p.x, lead_px());
    if (layer == 0) {
        if (kind > 2.5) {
            col = over(col, tone, exp(-max(dist, 0.0) / (4.5 * s)) * 0.3 * filled * inset(p));
            col = over(col, tone, mirror(p, center, half, r, 2.0 * s) * filled);
        } else if (kind > 1.5) {
            col = over(col, tone, exp(-max(dist, 0.0) / (7.0 * s)) * 0.46 * inset(p));
            col = over(col, tone, mirror(p, center, half, r, 2.0 * s) * 0.6);
        }
        return col;
    }
    if (kind > 2.5) {
        // settled: lit behind the edge, the track ahead of it
        let body = mix(u.track.rgb, lit(tone, v, dist, p), filled);
        col = over(col, body, cover(dist));
    } else if (kind > 1.5) {
        // running: hatched, the hatch sliding in with the arrival, then still
        let slide = (1.0 - u.a.z) * 36.0 * s;
        let hatch = diag(p, 6.0 * s, slide);
        let body = mix(tone * 0.36 + u.ground.rgb * 0.64, lit(tone, v, dist, p), hatch);
        col = over(col, body, cover(dist));
        col = over(col, tone, line(abs(dist + 0.5 * s), s));
    } else if (kind > 0.5) {
        // to come: an outline over a faint dotted run
        let dots = step(0.5, fract(p.x / (4.0 * s))) * line(abs(p.y - cy), s);
        col = over(col, u.quiet.rgb, dots * cover(dist + 3.0 * s) * 0.35 * focus);
        col = over(col, u.quiet.rgb, line(abs(dist + 0.5 * s), s) * 0.8 * focus);
    } else {
        col = over(col, u.track.rgb, cover(dist));
    }
    return col;
}

fn rail_px(p: vec2f) -> vec4f {
    let res = u.a.xy;
    let s = u.a.w;
    let n = max(i32(u.b.y), 1);
    let gap = 5.0 * s;
    let pad = 4.0 * s;
    let cy = 12.0 * s;
    let half_h = 6.0 * s;
    let sw = (res.x - 2.0 * pad - gap * f32(n - 1)) / f32(n);
    let lead = lead_px();
    var col = vec4f(0.0);
    // where the work is now, and where it was before a move: the left edge of the first running step
    var now_x = -1.0;
    var was_x = -1.0;
    for (var layer = 0; layer < 2; layer++) {
        for (var i = 0; i < n; i++) {
            let x0 = pad + f32(i) * (sw + gap);
            let x1 = x0 + sw;
            let kind = step_kind(i);
            let was = was_kind(i);
            let before = select(kind, was, was >= 0.0);
            if (kind > 1.5 && kind < 2.5 && now_x < 0.0) {
                now_x = x0;
            }
            if (before > 1.5 && before < 2.5 && was_x < 0.0) {
                was_x = x0;
            }
            let w = looks(was, was_tone(i), step_tone(i));
            let b = rail_step(col, p, x0, x1, kind, step_tone(i), layer);
            if (w.x > 0.0) {
                let a = rail_step(col, p, x0, x1, was, was_tone(i), layer);
                col = laid(col, a, b, w);
            } else {
                col = b;
            }
            // a link to the next step
            if (layer == 1 && i + 1 < n) {
                let link = vec2f(x1 + gap * 0.5, cy);
                col = over(col, u.quiet.rgb, cover(length(p - link) - 1.0 * s) * 0.7 * step(link.x, lead));
            }
        }
    }
    // the mark where the work is now: a bright bar across the rail, its light around it. In a move it slides from
    // where it was; one that appears or goes fades.
    let f = smoothstep(0.0, 1.0, u.c.w);
    var at_x = now_x;
    var shown = 1.0;
    if (now_x >= 0.0 && was_x >= 0.0) {
        at_x = mix(was_x, now_x, f);
    } else if (was_x >= 0.0) {
        at_x = was_x;
        shown = 1.0 - f;
    } else if (u.c.w < 1.0) {
        shown = f;
    }
    if (at_x >= 0.0 && at_x <= lead) {
        let at = at_x - gap * 0.5;
        let dx = abs(p.x - at);
        let tall = step(abs(p.y - cy), half_h + 4.0 * s);
        col = over(col, u.ink.rgb, exp(-dx / (3.0 * s)) * exp(-abs(p.y - cy) / (9.0 * s)) * 0.35 * shown * inset(p));
        col = over(col, u.ink.rgb, line(dx, 1.5 * s) * tall * shown);
    }
    col = over(col, u.ink.rgb, spark(p, cy, 8.0 * s));
    return col;
}

// ---- comet -----------------------------------------------------------------------------------------------------

fn comet_px(p: vec2f) -> vec4f {
    let res = u.a.xy;
    let s = u.a.w;
    let cy = 12.0 * s;
    let pad = 9.0 * s;
    let span = res.x - 2.0 * pad;
    let xa = pad + span * u.c.x;
    let xb = pad + span * mix(u.c.x, u.c.y, u.a.z);
    let tone = u.tone.rgb;
    var col = vec4f(0.0);
    // the track, dotted, and its ruler
    let on_track = step(pad, p.x) * step(p.x, res.x - pad);
    let dotted = step(0.5, fract((p.x - pad) / (4.0 * s)));
    col = over(col, u.hairline.rgb, line(abs(p.y - cy), s) * on_track * dotted);
    col = over(col, u.hairline.rgb, ruler(p, pad, res.x - pad, cy + 8.0 * s));
    // the trail: thin and faint where the value was, full where it is, a brighter core inside it
    let lo = min(xa, xb);
    let hi = max(xa, xb);
    let len = max(hi - lo, 0.001);
    let along = clamp((p.x - xa) / (xb - xa + select(-0.001, 0.001, xb >= xa)), 0.0, 1.0);
    let inside = step(lo, p.x) * step(p.x, hi) * step(1.0, len);
    let half_t = mix(0.7, 3.4, along * along) * s;
    let dy = abs(p.y - cy);
    col = over(col, tone, exp(-dy / (5.0 * s)) * 0.3 * along * inside * inset(p));
    col = over(col, tone, cover(dy - half_t) * mix(0.35, 1.0, along) * inside);
    col = over(col, vec3f(1.0), cover(dy - half_t * 0.35) * 0.3 * along * inside);
    // echoes of the head along the way
    for (var k = 1; k < 4; k++) {
        let f = 1.0 - f32(k) * 0.22;
        let ex = mix(xa, xb, f);
        let de = length(p - vec2f(ex, cy));
        col = over(col, tone, cover(de - (5.0 - f32(k)) * s) * (0.34 - f32(k) * 0.08) * step(8.0 * s, len));
    }
    // where it was: a hollow ring
    let da = length(p - vec2f(xa, cy));
    col = over(col, u.ground.rgb, cover(da - 5.0 * s));
    col = over(col, u.quiet.rgb, line(abs(da - 5.0 * s), 1.5 * s));
    // where it is: a lit ball, its light (round, past the box), and its shadow on the floor
    let head = vec2f(xb, cy);
    let db = length(p - head);
    let rad = 6.5 * s;
    let reach = (6.0 + 5.0 * near(head, 24.0 * s)) * s;
    col = over(col, tone, exp(-max(db - rad, 0.0) / reach) * 0.5 * inset(p));
    let shine = exp(-length(p - head + vec2f(2.0, 2.2) * s) / (2.4 * s));
    let shade = smoothstep(-0.3, 1.0, (p.y - cy) / rad);
    let body = mix(mix(tone * 1.05, tone * 0.66, shade), vec3f(1.0), shine * 0.6);
    col = over(col, body, cover(db - rad));
    return col;
}

// ---- gauge -----------------------------------------------------------------------------------------------------

// The gauge stands beside the forecast now. The fill gathers light toward its head (dim where it starts, its full tone
// at the head), carries fine diagonal grain that slides in with the arrival and then holds still, stands on a floor
// that mirrors it, and its head is a lens: a white core, a flare along the groove and a tick that rises over the track
// at the value.
fn gauge_px(p: vec2f) -> vec4f {
    let res = u.a.xy;
    let s = u.a.w;
    let cy = 9.0 * s;
    let pad = 3.0 * s;
    let half_h = 4.5 * s;
    let tone = u.tone.rgb;
    let wide = res.x - 2.0 * pad;
    var col = vec4f(0.0);
    let center = vec2f(res.x * 0.5, cy);
    let track = sd_round(p - center, vec2f(wide * 0.5, half_h), half_h);
    col = over(col, u.track.rgb, cover(track));
    // the track's inner shade, so it reads as a groove, and its lip catching the light
    col = over(col, u.ground.rgb, cover(track) * smoothstep(0.2, -1.0, (p.y - cy) / half_h) * 0.45);
    col = over(col, u.ink.rgb, line(abs(track + 0.5 * s), s) * smoothstep(0.3, 1.0, (p.y - cy) / half_h) * 0.12);
    col = over(col, u.hairline.rgb, ruler(p, pad + half_h, res.x - pad - half_h, cy + half_h + 4.0 * s));
    let value = u.c.x * u.a.z;
    let live = 1.0 - step(1.0, u.a.z);
    // nothing stands at the start before the fill leaves it
    let there = born();
    if (value > 0.0 && there > 0.0) {
        let fw = max(wide * value, 2.0 * half_h);
        let fc = vec2f(pad + fw * 0.5, cy);
        let fh = vec2f(fw * 0.5, half_h);
        let fill = sd_round(p - fc, fh, half_h);
        let along = clamp((p.x - pad) / fw, 0.0, 1.0);
        let base = mix(mix(u.ground.rgb, tone, 0.55), tone, smoothstep(0.0, 0.85, along));
        // the fill's light gathers toward the head as its color does, so its dim start throws no hard-edged halo
        let lightness = mix(0.25, 1.0, smoothstep(0.0, 0.85, along));
        col = over(col, tone, exp(-max(fill, 0.0) / (4.0 * s)) * 0.3 * lightness * there * inset(p));
        // the floor's mirror fades toward the start too
        col = over(col, tone, mirror(p, fc, fh, half_h, 1.5 * s) * 0.9 * mix(0.4, 1.0, along) * there);
        let v = (p.y - cy) / half_h;
        var body = lit(base, v, fill, p);
        let grain = diag(p, 5.0 * s, (1.0 - u.a.z) * 30.0 * s);
        body = mix(body, body * 1.12, grain * 0.5);
        // the head: a lens at the fill's end, brighter while it fills and near the pointer
        let head = vec2f(pad + fw - half_h, cy);
        let hd = length(p - head);
        let glow = min(0.5 + 0.5 * live + near(head, 30.0 * s) * 0.6, 1.0);
        body = mix(body, vec3f(1.0), exp(-hd / (4.0 * s)) * 0.5 * glow);
        col = over(col, body, cover(fill) * there);
        col = over(col, tone, exp(-max(hd - half_h, 0.0) / (7.0 * s)) * 0.42 * glow * step(0.0, fill) * there * inset(p));
        // the flare along the groove ahead of the head
        let flare = exp(-abs(p.y - cy) / (0.9 * s)) * exp(-max(p.x - head.x, 0.0) / (22.0 * s)) * step(head.x, p.x);
        col = over(col, mix(tone, vec3f(1.0), 0.4), flare * 0.38 * glow * cover(track) * there);
        // the value's tick, rising over the track at the head: square at its foot, fading at its top
        let tick_x = pad + fw - 0.75 * s;
        let top = cy - half_h - 3.5 * s;
        let rise = smoothstep(top, top + 1.5 * s, p.y) * step(p.y, cy + half_h);
        let tick = line(abs(p.x - tick_x), 1.2 * s) * rise * (1.0 - cover(fill)) * 0.85 * there;
        col = over(col, mix(tone, vec3f(1.0), 0.5), tick);
    }
    return col;
}

// ---- lamps ----------------------------------------------------------------------------------------------

// A lamp of radius `r` at `c` in `tone` over `col`: the light it spills (by `glow`), then its body, a sphere lit
// from the upper left with a white glint.
fn lamp(col: vec4f, p: vec2f, c: vec2f, r: f32, tone: vec3f, glow: f32) -> vec4f {
    let s = u.a.w;
    let dd = length(p - c);
    let out = over(col, tone, exp(-max(dd - r, 0.0) / (5.5 * s)) * 0.5 * glow * inset(p));
    let q = (p - c) / max(r, 0.001);
    let nz = sqrt(max(1.0 - dot(q, q), 0.0));
    var body = tone * (0.58 + 0.5 * nz);
    body = mix(body, vec3f(1.0), exp(-length(q - vec2f(-0.35, -0.42)) / 0.2) * 0.7);
    return over(out, body, cover(dd - r));
}

fn ring_at(p: vec2f, c: vec2f, radius: f32, width: f32) -> f32 {
    return line(abs(length(p - c) - radius), width);
}

// A dashed ring: `dashes` dashes around it.
fn dashed_at(p: vec2f, c: vec2f, radius: f32, width: f32, dashes: f32) -> f32 {
    let q = p - c;
    let turn = atan2(q.y, q.x) / (2.0 * PI) + 0.5;
    return ring_at(p, c, radius, width) * step(0.45, fract(turn * dashes));
}

// One lamp by its look (0 quiet, 1 to come, 2 running, 3 lit, 4 alarm) at `c`, `grown` of the way lit (0..~1.3,
// the arrival's swell) and `breath` (0..1) of the way through its one breath out on arrival.
fn lamp_by(col: vec4f, p: vec2f, c: vec2f, r0: f32, kind: f32, tone: vec3f, grown: f32, breath: f32) -> vec4f {
    let s = u.a.w;
    let lift = near(c, 14.0 * s);
    let r = r0 * min(grown, 1.15) + lift * s;
    var out = col;
    if (kind > 3.5) {
        // in trouble: lit, ringed, and on arrival one ring breathes out and fades (past the box, into the bleed)
        out = over(out, tone, ring_at(p, c, r + 3.5 * s, 1.3 * s) * min(grown, 1.0));
        let out_ring = ring_at(p, c, r + 3.5 * s + 10.0 * s * breath, 1.2 * s) * (1.0 - breath) * 0.8;
        out = over(out, tone, out_ring * inset(p));
        out = lamp(out, p, c, r, tone, 1.1 + lift);
    } else if (kind > 2.5) {
        out = lamp(out, p, c, r, tone, 0.85 + lift);
    } else if (kind > 1.5) {
        // running: a smaller lamp inside an open arc, the arc's gap where the work goes next
        let q = p - c;
        let turn = atan2(q.y, q.x) / (2.0 * PI) + 0.5;
        let arc = ring_at(p, c, r + 2.0 * s, 1.4 * s) * step(0.16, fract(turn + 0.04));
        out = over(out, tone, exp(-max(length(q) - r, 0.0) / (5.0 * s)) * 0.3 * inset(p));
        out = over(out, tone, arc * min(grown, 1.0));
        out = lamp(out, p, c, r * 0.62, tone, 0.6 + lift);
    } else if (kind > 0.5) {
        out = over(out, u.quiet.rgb, dashed_at(p, c, r * 0.9, 1.3 * s, 8.0) * min(grown, 1.0) * mix(0.75, 1.0, lift));
    } else {
        out = over(out, u.ground.rgb, cover(length(p - c) - r * 0.85) * min(grown, 1.0));
        out = over(out, u.quiet.rgb, ring_at(p, c, r * 0.85, 1.6 * s) * min(grown, 1.0) * 0.8);
    }
    return out;
}

// ---- beacons ---------------------------------------------------------------------------------------------------

fn beacons_px(p: vec2f) -> vec4f {
    let res = u.a.xy;
    let s = u.a.w;
    let n = max(i32(u.b.y), 1);
    let slot = res.x / f32(n);
    // Lamps a reader can tell apart at a glance (7.5 pt; they were 5.5), smaller only when the row is full
    let r0 = min(7.5 * s, slot * 0.3);
    let cy = 15.0 * s;
    let horizon = cy + 13.0 * s;
    let lead = lead_px();
    var col = vec4f(0.0);
    // the horizon the lamps stand over, dotted, drawn in by the arrival, and the corner ticks
    let dotted = step(0.5, fract(p.x / (3.0 * s)));
    let on_box = step(0.0, p.x) * step(p.x, res.x);
    col = over(col, u.hairline.rgb, line(abs(p.y - horizon), s) * mix(0.45, 1.0, dotted) * step(p.x, lead) * on_box);
    col = over(col, u.quiet.rgb, brackets(p) * 0.35);
    for (var i = 0; i < n; i++) {
        let c = vec2f((f32(i) + 0.5) * slot, cy);
        let grown = swell(landed(c.x - r0));
        if (grown <= 0.0) {
            continue;
        }
        let kind = step_kind(i);
        let tone = step_tone(i);
        let was = was_kind(i);
        let w = looks(was, was_tone(i), tone);
        // a lit lamp's reflection: a soft streak on the floor under the horizon, and a thread of light down to it
        let lit_now = step(1.5, kind) * w.y + step(1.5, was) * w.x;
        let glow_tone = mix(was_tone(i), tone, select(1.0, w.y / max(w.x + w.y, 0.001), was >= 0.0));
        let below = p.y - horizon;
        let streak = exp(-abs(p.x - c.x) / (2.4 * s)) * exp(-max(below, 0.0) / (6.0 * s)) * step(-0.5 * s, below);
        col = over(col, glow_tone, streak * 0.42 * min(grown, 1.0) * lit_now * inset(p));
        let beam = exp(-abs(p.x - c.x) / (1.2 * s)) * step(c.y, p.y) * step(p.y, horizon) * 0.12;
        col = over(col, glow_tone, beam * min(grown, 1.0) * lit_now);
        // at rest every breath is done, however near the right edge its lamp stands
        let breath = select(clamp((lead - c.x) / (90.0 * s), 0.0, 1.0), 1.0, u.a.z >= 1.0);
        let b = lamp_by(col, p, c, r0, kind, tone, grown, breath);
        if (w.x > 0.0) {
            let a = lamp_by(col, p, c, r0, was, was_tone(i), grown, 1.0);
            col = laid(col, a, b, w);
        } else {
            col = b;
        }
    }
    col = over(col, u.ink.rgb, spark(p, cy, 8.0 * s));
    return col;
}

// ---- node ------------------------------------------------------------------------------------------------------

fn node_px(p: vec2f) -> vec4f {
    let res = u.a.xy;
    let s = u.a.w;
    let cx = res.x * 0.5;
    let cy = 12.0 * s;
    let kind = step_kind(0);
    let was = was_kind(0);
    let tone = u.tone.rgb;
    let w = looks(was, was_tone(0), tone);
    // the time has passed a settled event: its rail is lit (in a move, as far as the new look has come on)
    let passed = step(2.5, kind) * w.y + step(2.5, was) * w.x;
    let rail_tone = mix(was_tone(0), tone, select(1.0, w.y / max(w.x + w.y, 0.001), was >= 0.0));
    // the arrival runs down the rail
    let lead = u.a.z * (res.y + 16.0 * s);
    let dx = abs(p.x - cx);
    // the rail runs the whole height of the row (the box is as tall as its row), so one row's rail meets the next's
    let above = step(0.5, u.c.x) * step(0.0, p.y) * step(p.y, cy);
    let below = step(0.5, u.c.y) * step(cy, p.y) * step(p.y, res.y);
    let rail = max(above, below) * step(p.y, lead);
    var col = vec4f(0.0);
    col = over(col, rail_tone, exp(-dx / (2.4 * s)) * 0.34 * passed * rail * inset(p));
    col = over(col, mix(u.hairline.rgb, rail_tone, passed), line(dx, mix(1.0, 1.5, passed) * s) * rail);
    let r0 = 5.5 * s;
    let grown = swell(smoothstep(0.0, 1.0, clamp((lead - (cy - r0)) / (14.0 * s), 0.0, 1.0)));
    if (grown > 0.0) {
        let breath = select(clamp((lead - cy) / (res.y + 16.0 * s - cy), 0.0, 1.0), 1.0, u.a.z >= 1.0);
        let c = vec2f(cx, cy);
        let b = lamp_by(col, p, c, r0, kind, tone, grown, breath);
        if (w.x > 0.0) {
            let a = lamp_by(col, p, c, r0, was, was_tone(0), grown, 1.0);
            col = laid(col, a, b, w);
        } else {
            col = b;
        }
    }
    return col;
}

// ---- beam ------------------------------------------------------------------------------------------------------

fn beam_px(p: vec2f) -> vec4f {
    let res = u.a.xy;
    let s = u.a.w;
    let cy = res.y * 0.5;
    let tone = u.tone.rgb;
    // where NOW crosses the rail (the rail's middle, 7 pt in)
    let knot = 7.0 * s;
    let lead = lead_px();
    let hx = min(lead, res.x);
    let dy = abs(p.y - cy);
    let there = born();
    let on = step(knot, p.x) * step(p.x, hx);
    // the beam thins toward its far end and its last 24 points fade out, so it ends in the well, not at an edge
    let thin = mix(0.35, 1.0, exp(-max(p.x - knot, 0.0) / (0.45 * res.x)));
    let fade = thin * smoothstep(res.x, res.x - 24.0 * s, p.x);
    var col = vec4f(0.0);
    // The rail runs through NOW: lit above it (that time has passed), a hairline below, so the timeline's line is one
    // line from the first event to the last
    let dx = abs(p.x - knot);
    let on_rail = step(0.0, p.y) * step(p.y, res.y) * there;
    let past = step(p.y, cy);
    col = over(col, tone, exp(-dx / (2.4 * s)) * 0.34 * past * on_rail * inset(p));
    col = over(col, mix(u.hairline.rgb, tone, past), line(dx, mix(1.0, 1.5, past) * s) * on_rail);
    // the beam's light on the ground, its line and a bright core
    col = over(col, tone, exp(-dy / (3.5 * s)) * 0.3 * fade * on * inset(p));
    col = over(col, tone, line(dy, 1.6 * s) * fade * on);
    col = over(col, vec3f(1.0), line(dy, 0.5 * s) * 0.35 * fade * on);
    // the time's ticks hanging under it, one every 12 points, each fading at its foot
    let period = 12.0 * s;
    let tick_dx = abs(fract((p.x - knot) / period + 0.5) - 0.5) * period;
    let hang = step(cy + 3.0 * s, p.y) * smoothstep(cy + 6.5 * s, cy + 4.5 * s, p.y);
    col = over(col, tone, line(tick_dx, s) * hang * on * 0.4 * fade);
    // while it is drawn: the comet's head and its trail
    let live = (1.0 - step(1.0, u.a.z)) * there;
    let trail = exp(-max(hx - p.x, 0.0) / (34.0 * s)) * step(p.x, hx) * exp(-dy / (1.8 * s));
    col = over(col, vec3f(1.0), trail * 0.5 * live);
    col = over(col, vec3f(1.0), cover(length(p - vec2f(hx, cy)) - 2.6 * s) * live);
    // the knot on the rail, lit as the arrival starts
    let c = vec2f(knot, cy);
    let knotted = lamp(col, p, c, (3.6 + near(c, 12.0 * s)) * s, tone, 1.0);
    return mix(col, knotted, there);
}

// ---- share -----------------------------------------------------------------------------------------------------

fn share_px(p: vec2f) -> vec4f {
    let res = u.a.xy;
    let s = u.a.w;
    let cy = 4.0 * s;
    let pad = 1.0 * s;
    let half_h = 1.75 * s;
    let tone = u.tone.rgb;
    let wide = res.x - 2.0 * pad;
    var col = vec4f(0.0);
    let track = sd_round(p - vec2f(res.x * 0.5, cy), vec2f(wide * 0.5, half_h), half_h);
    col = over(col, u.track.rgb, cover(track));
    // a tick at each quarter under the track
    let quarter = abs(fract((p.x - pad) / wide * 4.0 + 0.5) - 0.5) * wide / 4.0;
    let hang = step(cy + half_h + 1.0 * s, p.y) * step(p.y, cy + half_h + 3.0 * s);
    let on_box = step(0.0, p.x) * step(p.x, res.x);
    col = over(col, u.hairline.rgb, line(quarter, s) * hang * on_box);
    let value = u.c.x * u.a.z;
    let there = born();
    if (value > 0.0 && there > 0.0) {
        let fw = max(wide * value, 2.0 * half_h);
        let fc = vec2f(pad + fw * 0.5, cy);
        let fh = vec2f(fw * 0.5, half_h);
        let fill = sd_round(p - fc, fh, half_h);
        let along = clamp((p.x - pad) / fw, 0.0, 1.0);
        let base = mix(mix(u.ground.rgb, tone, 0.5), tone, smoothstep(0.0, 0.8, along));
        let lightness = mix(0.25, 1.0, smoothstep(0.0, 0.8, along));
        let halo = exp(-max(fill, 0.0) / (3.0 * s)) * 0.28 * lightness * step(0.0, fill);
        col = over(col, tone, halo * there * inset(p));
        col = over(col, tone, mirror(p, fc, fh, half_h, 1.0 * s) * 0.8 * mix(0.4, 1.0, along) * there);
        var body = lit(base, (p.y - cy) / half_h, fill, p);
        let head = vec2f(pad + fw - half_h, cy);
        let hd = length(p - head);
        let glow = min(0.5 + 0.5 * (1.0 - step(1.0, u.a.z)) + near(head, 24.0 * s) * 0.7, 1.0);
        body = mix(body, vec3f(1.0), exp(-hd / (2.5 * s)) * 0.55 * glow);
        col = over(col, body, cover(fill) * there);
        let head_light = exp(-max(hd - half_h, 0.0) / (4.5 * s)) * 0.45 * glow * step(0.0, fill);
        col = over(col, tone, head_light * there * inset(p));
    }
    return col;
}

@fragment
fn fs_shine(i: FullOut) -> @location(0) vec4f {
    // from the box's top left: the texture is the box and `u.c.z` px of bleed on every side
    let p = i.pos.xy - vec2f(u.c.z);
    let mode = u.b.x;
    var col = vec4f(0.0);
    if (mode < 0.5) {
        col = ribbon_px(p);
    } else if (mode < 1.5) {
        col = rail_px(p);
    } else if (mode < 2.5) {
        col = comet_px(p);
    } else if (mode < 3.5) {
        col = gauge_px(p);
    } else if (mode < 4.5) {
        col = beacons_px(p);
    } else if (mode < 5.5) {
        col = node_px(p);
    } else if (mode < 6.5) {
        col = beam_px(p);
    } else {
        col = share_px(p);
    }
    return clamp(col, vec4f(0.0), vec4f(1.0));
}

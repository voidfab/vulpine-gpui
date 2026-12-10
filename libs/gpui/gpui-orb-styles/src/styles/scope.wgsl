// Scope (this repository's). A phosphor oscilloscope on round glass; see src/styles/scope.rs. Nothing here is
// ported: the spike's line names synth's aliased trace and phosphor playhead as the idea (a technique reference), and
// the trace's core under a three-step halo is the Admin chart CRT look's.
//
// - The glass: a dark disc with a faint graticule (eight divisions, a centre cross) and darker edges.
// - The trace: the voice as a line across the glass, three partials on the integrated `run` clock, tapered to the
//   glass's edge. Its height is the level the state reads (the user's while listening, the agent's while speaking)
//   over a small resting ripple; each onset (`kick`, pinned by the face) lifts it a little. A crisp core under three
//   additive halo steps, and three fainter ghosts a little behind in phase: the phosphor's afterglow.
// - Speaking, a playhead sweeps the glass on the `sweep` clock: the trace is brightest just behind it and fades
//   toward the far side, as a beam redraws a decaying phosphor. The pattern is cyclic across the glass, so the
//   playhead's return is no jump.
// - Thinking, the scope switches to X-Y: a 3:2 Lissajous figure turning on the `turn` clock, crossfaded with the
//   trace by the `think` weight.
// - Still (`u.still`): no ghosts and no playhead falloff, one calm trace.
// - Every hue comes from the two schema colours, so the mic off greys it with the shared fade.
// - The glow (`glow`; 1 by default; 0 is the cut at white): the trace's light resolved hue-kept in place of the cut at
//   white and the white core, so a bright trace and its ghosts bloom in the trace's own colour and drift pale only
//   where every channel is fed. `glow_hue` is vulpine-gpui-looks' (libs/gpui/gpui-looks/src/wgsl/glow_fn.wgsl, after
//   gpui-maps' arc_glow.wgsl:31-43, MIT), copied byte for byte (both crates' tests pin its digest); this crate links no
//   gpui.
// - The real voice: while the host feeds the 1-row float texture `orb_wave` (src/wave.rs: the played reply's newest
//   samples, edge-triggered so a steady voice holds still, then the delay in samples and a live flag), speaking draws
//   that waveform across the glass in place of the three synthesized partials, with a delay-embedded phase portrait
//   behind it (each sample against the one a quarter of a pitch period later: a sine is a circle, a voiced vowel a
//   loop). The ghosts are the same trace and portrait a little earlier in the buffer, the phosphor's afterglow. The
//   technique is scope-tui's (MIT: a rising-edge trigger, the trace assembled from the samples after it); the code is
//   re-derived here. No wave (flag 0), listening, thinking and Reduce Motion draw the synthesized trace as before.
// - Clocks enter only as additive phase inside sin: nothing steps.

@group(0) @binding(3) var orb_wave: texture_2d<f32>;

const SC_TAU: f32 = 6.2831853;
// The wave texture's row (src/wave.rs): 512 samples, the delay at texel 512, the live flag at 513. The drawn view starts
// at texel SC_FRONT (the trigger) and spans SC_VIEW; the front margin is for the ghosts, the tail for the delay.
const SC_WAVE_LAST: i32 = 511;
const SC_FRONT: f32 = 96.0;
const SC_VIEW: f32 = 320.0;
// The glow's gain and its pale share: a lone trace's core (about 0.7 of white) keeps its brightness at k 1.6.
const SC_GLOW_K: f32 = 1.6;
const SC_GLOW_D: f32 = 0.35;

fn glow_hue(sum: vec3f, k: f32, d: f32) -> vec3f {
    let s = max(sum, vec3f(0.0));
    let m = max(max(s.r, s.g), s.b);
    var hue = vec3f(0.0);
    if (m > 1e-6) {
        hue = s * ((1.0 - exp(-k * m)) / m);
    }
    let per_channel = vec3f(1.0) - exp(-k * s);
    return mix(hue, per_channel, clamp(d, 0.0, 1.0));
}

// The sample at a texel position (linear between the two nearest).
fn sc_sample(at: f32) -> f32 {
    let c = clamp(at, 0.0, f32(SC_WAVE_LAST));
    let i = i32(floor(c));
    let a = textureLoad(orb_wave, vec2i(i, 0), 0).r;
    let b = textureLoad(orb_wave, vec2i(min(i + 1, SC_WAVE_LAST), 0), 0).r;
    return mix(a, b, c - floor(c));
}

// Whether the host feeds a wave (1) or not (0), and the delay of the phase portrait in samples.
fn sc_live() -> f32 {
    return textureLoad(orb_wave, vec2i(513, 0), 0).r;
}

fn sc_delay() -> f32 {
    return textureLoad(orb_wave, vec2i(512, 0), 0).r;
}

// The real trace's height at x (-1..1 across the glass), `back` samples earlier in the buffer, -1..1, 0 at the edges.
fn sc_wave_live(x: f32, back: f32) -> f32 {
    let taper = sqrt(max(1.0 - x * x, 0.0));
    return sc_sample(SC_FRONT - back + (x * 0.5 + 0.5) * SC_VIEW) * taper;
}

// The trace's height at x (-1..1 across the glass) at a phase, before the level scales it: -1..1, 0 at the edges.
fn sc_wave(x: f32, ph: f32) -> f32 {
    let taper = sqrt(max(1.0 - x * x, 0.0));
    let w = 0.55 * sin(SC_TAU * (1.25 * x + ph))
        + 0.3 * sin(SC_TAU * (2.75 * x - 1.7 * ph) + 1.3)
        + 0.15 * sin(SC_TAU * (5.5 * x + 2.3 * ph) + 0.4);
    return w * taper;
}

// A segment's distance.
fn sc_segment(p: vec2f, a: vec2f, b: vec2f) -> f32 {
    let ab = b - a;
    let t = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-9), 0.0, 1.0);
    return length(p - (a + ab * t));
}

// The distance from p to the trace at a phase: the nearest of the short segments `reach` steps to either side of p
// (a height difference over the slope would light a pillar above every steep flank).
fn sc_trace(p: vec2f, ph: f32, amp: f32, reach: i32) -> f32 {
    let step_x = 0.03;
    var best = 1e9;
    var last = vec2f(p.x - f32(reach) * step_x, 0.0);
    last.y = amp * sc_wave(last.x, ph);
    for (var i = 1 - reach; i <= reach; i++) {
        let x = p.x + f32(i) * step_x;
        let at = vec2f(x, amp * sc_wave(x, ph));
        best = min(best, sc_segment(p, last, at));
        last = at;
    }
    return best;
}

// The distance from p to the real trace, `back` samples earlier: the nearest of the short segments `reach` steps to either
// side of p.
fn sc_trace_live(p: vec2f, back: f32, amp: f32, reach: i32) -> f32 {
    let step_x = 0.025;
    var best = 1e9;
    var last = vec2f(p.x - f32(reach) * step_x, 0.0);
    last.y = amp * sc_wave_live(last.x, back);
    for (var i = 1 - reach; i <= reach; i++) {
        let x = p.x + f32(i) * step_x;
        let at = vec2f(x, amp * sc_wave_live(x, back));
        best = min(best, sc_segment(p, last, at));
        last = at;
    }
    return best;
}

// The distance from p to the delay-embedded phase portrait of half-size `size`, `back` samples earlier: the view's samples
// against the ones `sc_delay()` later, `steps` segments round.
fn sc_portrait(p: vec2f, size: f32, back: f32, steps: i32) -> f32 {
    let reach = size + 0.3;
    if max(abs(p.x), abs(p.y)) > reach {
        return 1e9;
    }
    let d = sc_delay();
    let origin = SC_FRONT - back;
    var best = 1e9;
    var last = vec2f(sc_sample(origin), sc_sample(origin + d)) * size;
    for (var i = 1; i <= steps; i++) {
        let at_s = origin + f32(i) * SC_VIEW / f32(steps);
        let at = vec2f(sc_sample(at_s), sc_sample(at_s + d)) * size;
        best = min(best, sc_segment(p, last, at));
        last = at;
    }
    return best;
}

// The distance from p to the 3:2 Lissajous figure of half-size `size`, turned by `turn` (in turns).
fn sc_figure(p: vec2f, size: f32, turn: f32) -> f32 {
    var best = 1e9;
    var last = vec2f(sin(SC_TAU * turn), 0.0) * size;
    for (var i = 1; i <= 72; i++) {
        let t = f32(i) / 72.0;
        let at = vec2f(sin(SC_TAU * (3.0 * t + turn)), sin(SC_TAU * 2.0 * t)) * size;
        best = min(best, sc_segment(p, last, at));
        last = at;
    }
    return best;
}

// A line's light at a distance: a crisp core under three halo steps.
fn sc_glow(d: f32, width: f32) -> f32 {
    let core = exp(-(d * d) / (width * width));
    let h1 = 0.34 * exp(-(d * d) / (9.0 * width * width));
    let h2 = 0.14 * exp(-(d * d) / (64.0 * width * width));
    let h3 = 0.05 * exp(-(d * d) / (400.0 * width * width));
    return core + (h1 + h2 + h3) * P_halo();
}

fn orb(fc: vec2f) -> vec4f {
    let m = min(u.res.x, u.res.y);
    let uv = orb_uv(fc);
    let pixel = 2.0 / m;
    let radius = P_radius();
    let r = length(uv) / radius;
    let cover = 1.0 - sstep(1.0 - 1.5 * pixel / radius, 1.0 + 1.5 * pixel / radius, r);
    if cover <= 0.0 {
        return vec4f(0.0);
    }
    let motion = 1.0 - u.still;
    let p = uv / radius;

    // The glass, darker toward its edge, and the graticule: eight divisions and a brighter centre cross.
    var col = C_glass() * (1.0 - 0.55 * r * r);
    let cell = abs(fract(p * 4.0 + 0.5) - 0.5) / 4.0;
    let line_w = max(0.75 * pixel / radius, 0.004);
    let grid = max(1.0 - sstep(0.0, line_w, cell.x), 1.0 - sstep(0.0, line_w, cell.y));
    let axes = max(1.0 - sstep(0.0, line_w * 1.5, abs(p.x)), 1.0 - sstep(0.0, line_w * 1.5, abs(p.y)));
    col += C_trace() * (0.08 * grid + 0.07 * axes) * P_grid();

    // The level the state reads, and the trace's height from it.
    let level = clamp(u.input_level * P_listen() + u.output_level * P_talk(), 0.0, 1.0);
    let amp = P_amp() + P_swing() * level + 0.05 * P_kick() * motion;
    let width = max(1.2 * pixel / radius, 0.011) * P_width();
    let ph = P_run();

    // The real voice, while a wave is fed, the reply speaks and the face moves: how much of it there is.
    let real = sc_live() * clamp(P_talk() * 4.0, 0.0, 1.0) * motion;
    var trace = 0.0;
    if real < 0.999 {
        trace = sc_glow(sc_trace(p, ph, amp, 7), width);
        // The afterglow: where the trace was a moment ago, fainter each step back.
        let lag = 0.012 * motion;
        trace += 0.30 * motion * sc_glow(sc_trace(p, ph - lag, amp, 4), width * 1.3);
        trace += 0.16 * motion * sc_glow(sc_trace(p, ph - 2.0 * lag, amp, 4), width * 1.6);
        trace += 0.08 * motion * sc_glow(sc_trace(p, ph - 3.0 * lag, amp, 4), width * 2.0);

        // Speaking, the playhead: brightest just behind it, fading toward the far side of the glass.
        let behind = fract(P_sweep() - (p.x * 0.5 + 0.5));
        let fresh = 0.4 + 0.6 * exp(-behind * 3.2) + 0.9 * exp(-behind * behind * 900.0);
        trace *= mix(1.0, fresh, P_talk() * motion);
    }
    if real > 0.001 {
        // The waveform over the phase portrait, each with its afterglow: the same trace a few samples earlier in the buffer.
        let loud = clamp(u.output_level, 0.0, 1.0);
        let amp_live = 0.16 + 0.34 * loud;
        let size = 0.3 + 0.3 * loud;
        var voice = sc_glow(sc_trace_live(p, 0.0, amp_live, 8), width);
        voice += 0.30 * sc_glow(sc_trace_live(p, 5.0, amp_live, 5), width * 1.3);
        voice += 0.16 * sc_glow(sc_trace_live(p, 10.0, amp_live, 5), width * 1.6);
        voice += 0.08 * sc_glow(sc_trace_live(p, 15.0, amp_live, 5), width * 2.0);
        var loop_light = 0.7 * sc_glow(sc_portrait(p, size, 0.0, 80), width);
        loop_light += 0.2 * sc_glow(sc_portrait(p, size, 24.0, 48), width * 1.4);
        loop_light += 0.1 * sc_glow(sc_portrait(p, size, 48.0, 48), width * 1.8);
        trace = mix(trace, voice + loop_light, real);
    }

    // Thinking, X-Y mode: the figure in place of the trace.
    let think = P_think();
    if think > 0.001 {
        let figure = sc_glow(sc_figure(p, 0.62, P_turn()), width);
        trace = mix(trace, figure, think);
    }

    let base = col;
    let light = C_trace() * trace * P_light();
    col += light;
    // A touch of white in the core, where a phosphor saturates.
    col += vec3f(0.35) * clamp(trace - 1.0, 0.0, 1.0) * P_light();
    col = clamp(col, vec3f(0.0), vec3f(1.0));
    // The glow: the trace's light resolved hue-kept over the glass, in place of the cut and the white core.
    let glow = P_glow();
    if glow > 0.0 {
        let kept = clamp(base + glow_hue(light, SC_GLOW_K, SC_GLOW_D), vec3f(0.0), vec3f(1.0));
        col = mix(col, kept, glow);
    }
    return vec4f(col * cover, cover);
}

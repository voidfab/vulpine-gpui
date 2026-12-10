// The ambient backdrops' shared half, ported from design-language (uthree/design-language, the atelier crate 0.4.0,
// src/ambient/common.wgsl; Apache-2.0, the notice is libs/gpui/gpui-orb-styles/LICENSE-design-language). Assembled
// after the prelude and the schema's accessors, before the scene's own file, which adds `scene`, the colour at a point.
// Changed from upstream: the parameters come from the style block (`P_cycle`, `P_dark`, `P_sway_x`, `P_sway_y`;
// `C_base`, `C_deep`, `C_hue_a` to `C_hue_d`); the noise is the prelude's integer hash, with upstream's four normalised
// octaves kept as `amb_fbm`; the pointer's lens and ripples are left out (a backdrop behind the orb takes no pointer);
// and the frame is drawn through `orb`, which the generated `fs_backdrop` returns whole.
//
// Positions are in units of the frame's shorter side, from its centre, x right and y down.

const AMB_TAU: f32 = 6.28318531;

// The cycle, in radians: everything moves by whole turns of it, so the loop is seamless.
fn amb_time() -> f32 {
    return P_cycle() * AMB_TAU;
}

// How far the window's moves have left the scene behind (the sway spring), in units.
fn amb_sway() -> vec2f {
    return vec2f(P_sway_x(), P_sway_y());
}

// 1 in a dark appearance, 0 in a light one.
fn amb_dark() -> f32 {
    return P_dark();
}

// The four hues, warm end first.
fn amb_hue(i: u32) -> vec3f {
    switch i % 4u {
        case 0u: {
            return C_hue_a();
        }
        case 1u: {
            return C_hue_b();
        }
        case 2u: {
            return C_hue_c();
        }
        default: {
            return C_hue_d();
        }
    }
}

// Hermite easing from `edge0` to `edge1`, either way round.
fn ease(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = clamp((x - edge0) / (edge1 - edge0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// Four octaves of the prelude's noise, 0 to 1.
fn amb_fbm(p: vec2f) -> f32 {
    var sum = 0.0;
    var amplitude = 0.5;
    var q = p;
    for (var i = 0; i < 4; i++) {
        sum += amplitude * noise(q);
        q = q * 2.03 + vec2f(1.7, 9.2);
        amplitude *= 0.5;
    }
    return sum / 0.9375;
}

// A point that goes round a circle `turns` times a cycle.
fn orbit(turns: f32, start: f32) -> vec2f {
    let angle = amb_time() * turns + start;
    return vec2f(cos(angle), sin(angle));
}

// `color` laid over `background` with weight `amount`: added as light in a dark appearance, laid on as a wash of
// colour in a light one.
fn light(background: vec3f, color: vec3f, amount: f32) -> vec3f {
    let glow = 1.0 - (1.0 - background) * (1.0 - color * max(amount, 0.0));
    let wash = mix(background, color, clamp(amount, 0.0, 1.0));
    return mix(wash, glow, amb_dark());
}

// The whole frame, opaque: the scene at the pixel, with a little grain (a third of a step either way) so long
// gradients do not band. `fc` is the prelude's (pixel centres, origin at the bottom left).
fn orb(fc: vec2f) -> vec4f {
    let unit = min(u.res.x, u.res.y);
    let p = vec2f(fc.x - 0.5 * u.res.x, 0.5 * u.res.y - fc.y) / unit;
    let grain = (hash(fc) - 0.5) / 255.0 * 1.4;
    return vec4f(clamp(scene(p) + grain, vec3f(0.0), vec3f(1.0)), 1.0);
}

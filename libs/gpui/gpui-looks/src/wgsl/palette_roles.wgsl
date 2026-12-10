// The palette-role prelude (MIT): any three-color palette read by role, so one shader takes any palette (the fox, Nord,
// the Game Boy's greens) without knowing its colors. The role names follow @arraypress/shaders' palette helpers (MIT);
// the math is written here, in OKLab, and `vulpine_gpui_looks::palette_roles` is its CPU twin (its tests hold the
// roles). A palette is three linear-sRGB colors: its darkest, its most chromatic middle color and its lightest. Nothing
// here binds a resource, so the prelude goes before any shader without touching its bind groups; every name starts with
// `pal_`, `Pal3` or `role_`.

struct Pal3 {
    dark: vec3f,
    mid: vec3f,
    light: vec3f,
};

// cbrt for any sign (WGSL has no cbrt; pow wants a positive base).
fn role_cbrt(x: vec3f) -> vec3f {
    return sign(x) * pow(abs(x), vec3f(1.0 / 3.0));
}

// Linear sRGB to OKLab (Ottosson's matrices).
fn role_to_oklab(c: vec3f) -> vec3f {
    let lms = vec3f(
        0.41222146 * c.r + 0.53633255 * c.g + 0.051445995 * c.b,
        0.2119035 * c.r + 0.6806995 * c.g + 0.10739696 * c.b,
        0.08830246 * c.r + 0.28171885 * c.g + 0.6299787 * c.b,
    );
    let q = role_cbrt(lms);
    return vec3f(
        0.21045426 * q.x + 0.7936178 * q.y - 0.004072047 * q.z,
        1.9779985 * q.x - 2.4285922 * q.y + 0.4505937 * q.z,
        0.025904037 * q.x + 0.78277177 * q.y - 0.80867577 * q.z,
    );
}

// OKLab to linear sRGB.
fn role_from_oklab(lab: vec3f) -> vec3f {
    let q = vec3f(
        lab.x + 0.39633778 * lab.y + 0.21580376 * lab.z,
        lab.x - 0.105561346 * lab.y - 0.06385417 * lab.z,
        lab.x - 0.08948418 * lab.y - 1.2914855 * lab.z,
    );
    let lms = q * q * q;
    return vec3f(
        4.0767417 * lms.x - 3.3077116 * lms.y + 0.23096994 * lms.z,
        -1.268438 * lms.x + 2.6097574 * lms.y - 0.34131938 * lms.z,
        -0.0041960863 * lms.x - 0.7034186 * lms.y + 1.7076147 * lms.z,
    );
}

// `a` to `b` at `t`, mixed in OKLab.
fn role_mix(a: vec3f, b: vec3f, t: f32) -> vec3f {
    return role_from_oklab(mix(role_to_oklab(a), role_to_oklab(b), t));
}

// The palette's color at lightness `l` (0 its dark, 0.5 its middle, 1 its light), mixed in OKLab between them.
fn pal_at_luma(p: Pal3, l: f32) -> vec3f {
    let t = clamp(l, 0.0, 1.0);
    if (t < 0.5) {
        return role_mix(p.dark, p.mid, t * 2.0);
    }
    return role_mix(p.mid, p.light, t * 2.0 - 1.0);
}

// `c` lifted toward the palette's light by `t` (0 unchanged, 1 the light), in OKLab.
fn pal_lift(p: Pal3, c: vec3f, t: f32) -> vec3f {
    return role_mix(c, p.light, clamp(t, 0.0, 1.0));
}

// `c` lowered toward the palette's dark by `t` (0 unchanged, 1 the dark), in OKLab.
fn pal_lower(p: Pal3, c: vec3f, t: f32) -> vec3f {
    return role_mix(c, p.dark, clamp(t, 0.0, 1.0));
}

// `c` with its OKLab chroma scaled by 1 + `t` (-1 is its grey, 0 unchanged), its lightness and hue kept.
fn pal_vivid(c: vec3f, t: f32) -> vec3f {
    let lab = role_to_oklab(c);
    let k = max(1.0 + t, 0.0);
    return role_from_oklab(vec3f(lab.x, lab.y * k, lab.z * k));
}

// `c` with its OKLab hue turned by `turns` (1 is a full circle), its lightness and chroma kept.
fn pal_hue_turn(c: vec3f, turns: f32) -> vec3f {
    let lab = role_to_oklab(c);
    let a = turns * 6.2831853;
    let s = sin(a);
    let k = cos(a);
    return role_from_oklab(vec3f(lab.x, lab.y * k - lab.z * s, lab.y * s + lab.z * k));
}

// Dark, middle, light and back to dark as `t` runs over 0..1 (any `t`: it wraps), mixed in OKLab: a cycle with no seam.
fn pal_loop3(p: Pal3, t: f32) -> vec3f {
    let x = fract(t) * 3.0;
    if (x < 1.0) {
        return role_mix(p.dark, p.mid, x);
    }
    if (x < 2.0) {
        return role_mix(p.mid, p.light, x - 1.0);
    }
    return role_mix(p.light, p.dark, x - 2.0);
}

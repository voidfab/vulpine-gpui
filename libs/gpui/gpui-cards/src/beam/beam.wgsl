// vulpine_gpui_cards::beam's geometry in WGSL (MIT), in the orb styles' prelude style: functions a program assembles
// before its own text, no bindings. Ported from Libraries.dev border-beam's BeamShaders.metal:22-80 (MIT License,
// Copyright (c) 2026 Jakub Antalik; the notice is libs/gpui/gpui-cards/LICENSE-border-beam):
//
// - `beam_rounded_rect_sdf(p, half, r)`: the signed distance to a rounded rect centred at the origin (inside < 0);
// - `beam_conic_fraction(p, center)`: the CSS conic's fraction, 0 at 12 o'clock, clockwise in a y-down space;
// - `beam_border_path(rel, half, r) -> vec3f`: (s, d, P), the clockwise arc length from the top centre, the distance
//   inside the border and the perimeter, so a light placed by `s / P` travels a border at one speed;
// - `beam_border_point(s, half, r) -> vec2f`: the point on the border at arc length s (its inverse at d = 0);
// - `beam_src_over(src, dst)`: premultiplied source-over.
//
// The same maths as vulpine_gpui_cards::beam::maths (the CPU twin) and beam.metal (the in-frame painter's pass).

const BEAM_PI: f32 = 3.14159265358979;

fn beam_rounded_rect_sdf(p: vec2f, half: vec2f, r: f32) -> f32 {
    let q = abs(p) - half + vec2f(r);
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn beam_fract(x: f32) -> f32 {
    return x - floor(x);
}

fn beam_conic_fraction(p: vec2f, center: vec2f) -> f32 {
    let d = p - center;
    let theta = atan2(d.x, -d.y);
    return beam_fract(theta / (2.0 * BEAM_PI) + 1.0);
}

fn beam_border_path(rel: vec2f, half: vec2f, r: f32) -> vec3f {
    let ex = max(half.x - r, 0.0);
    let ey = max(half.y - r, 0.0);
    let arc = 0.5 * BEAM_PI * r;
    let total = 4.0 * ex + 4.0 * ey + 4.0 * arc;
    let x = rel.x;
    let y = rel.y;
    let ax = abs(x);
    let ay = abs(y);
    if (ax > ex && ay > ey) {
        let k = vec2f(select(-ex, ex, x >= 0.0), select(-ey, ey, y >= 0.0));
        let v = rel - k;
        let d = r - length(v);
        var a: f32;
        var base: f32;
        if (x >= 0.0 && y < 0.0) {
            a = atan2(v.x, -v.y);
            base = ex;
        } else if (x >= 0.0) {
            a = atan2(v.y, v.x);
            base = ex + arc + 2.0 * ey;
        } else if (y >= 0.0) {
            a = atan2(-v.x, v.y);
            base = 3.0 * ex + 2.0 * arc + 2.0 * ey;
        } else {
            a = atan2(-v.y, -v.x);
            base = 3.0 * ex + 3.0 * arc + 4.0 * ey;
        }
        return vec3f(base + r * clamp(a, 0.0, 0.5 * BEAM_PI), d, total);
    }
    var vertical: bool;
    if (ax > ex) {
        vertical = true;
    } else if (ay > ey) {
        vertical = false;
    } else {
        vertical = (half.x - ax) < (half.y - ay);
    }
    if (vertical) {
        if (x >= 0.0) {
            return vec3f(ex + arc + (y + ey), half.x - x, total);
        }
        return vec3f(3.0 * ex + 3.0 * arc + 2.0 * ey + (ey - y), x + half.x, total);
    }
    if (y < 0.0) {
        return vec3f(select(total + x, x, x >= 0.0), y + half.y, total);
    }
    return vec3f(ex + 2.0 * arc + 2.0 * ey + (ex - x), half.y - y, total);
}

fn beam_border_point(s_in: f32, half: vec2f, r: f32) -> vec2f {
    let ex = max(half.x - r, 0.0);
    let ey = max(half.y - r, 0.0);
    let arc = 0.5 * BEAM_PI * r;
    let total = 4.0 * ex + 4.0 * ey + 4.0 * arc;
    if (total <= 0.0) {
        return vec2f(0.0, -half.y);
    }
    var s = s_in - total * floor(s_in / total);
    let inv = select(0.0, 1.0 / r, r > 0.0);
    if (s < ex) {
        return vec2f(s, -half.y);
    }
    s -= ex;
    if (s < arc) {
        let a = s * inv;
        return vec2f(ex, -ey) + r * vec2f(sin(a), -cos(a));
    }
    s -= arc;
    if (s < 2.0 * ey) {
        return vec2f(half.x, s - ey);
    }
    s -= 2.0 * ey;
    if (s < arc) {
        let a = s * inv;
        return vec2f(ex, ey) + r * vec2f(cos(a), sin(a));
    }
    s -= arc;
    if (s < 2.0 * ex) {
        return vec2f(ex - s, half.y);
    }
    s -= 2.0 * ex;
    if (s < arc) {
        let a = s * inv;
        return vec2f(-ex, ey) + r * vec2f(-sin(a), cos(a));
    }
    s -= arc;
    if (s < 2.0 * ey) {
        return vec2f(-half.x, ey - s);
    }
    s -= 2.0 * ey;
    if (s < arc) {
        let a = s * inv;
        return vec2f(-ex, -ey) + r * vec2f(-cos(a), -sin(a));
    }
    s -= arc;
    return vec2f(-ex + s, -half.y);
}

fn beam_src_over(src: vec4f, dst: vec4f) -> vec4f {
    return src + dst * (1.0 - src.a);
}

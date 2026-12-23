fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0.0 { return min(a, b); }
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

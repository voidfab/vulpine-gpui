// A ramp within each series, not a palette indexed by rank. The dominant
// channels stay luminous while the half-tones split towards neighboring hues.
// The traveling white caustic is driven only by the existing entry clock.
fn spectrum(ink: vec3f, height: f32, travel: f32, progress: f32) -> vec3f {
    let h = clamp(height, 0.0, 1.0);
    let low = mix(ink * ink * ink * ink, ink.brg * ink, 0.16);
    let high = mix(ink, ink.gbr, 0.22);
    let tint = mix(low, ink, smoothstep(0.02, 0.72, h));
    let crown = mix(tint, high, smoothstep(0.65, 1.0, h));
    let delta = abs(travel - (progress * 1.20 - 0.10));
    let flare = 1.0 - smoothstep(0.0, 0.09, delta);
    let pin = 1.0 - smoothstep(0.0, 0.016, delta);
    return crown * (0.95 + 0.42 * h + 0.65 * flare) + vec3f(0.32 * pin);
}

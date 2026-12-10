//! Envelopes in SuperCollider's shapes (the patches were written against them): `Env.perc` and `Env.asr` with the
//! default curve of -4. Each is a pure function of the time since the note started, in seconds.

/// SuperCollider's default segment curve.
pub const CURVE: f32 = -4.0;

/// A segment's progress `pos` in 0..1 bent by `curve`: (1 - e^(curve·pos)) / (1 - e^curve), a straight line at 0.
pub fn bend(pos: f32, curve: f32) -> f32 {
    let p = pos.clamp(0.0, 1.0);
    if curve.abs() < 1e-3 {
        return p;
    }
    (1.0 - (curve * p).exp()) / (1.0 - curve.exp())
}

/// `Env.perc(attack, release)`: up to 1 over `attack_s`, down to 0 over `release_s`, no gate.
pub fn perc(attack_s: f32, release_s: f32, t: f32) -> f32 {
    if t <= 0.0 {
        0.0
    } else if t < attack_s {
        bend(t / attack_s, CURVE)
    } else if t < attack_s + release_s {
        1.0 - bend((t - attack_s) / release_s, CURVE)
    } else {
        0.0
    }
}

/// `Env.asr(attack, 1, release)` gated for `gate_s`: up to 1, held while the gate is open, then down from wherever it
/// was over `release_s`.
pub fn asr(attack_s: f32, release_s: f32, gate_s: f32, t: f32) -> f32 {
    let rise = |t: f32| {
        if t <= 0.0 {
            0.0
        } else if t < attack_s {
            bend(t / attack_s, CURVE)
        } else {
            1.0
        }
    };
    if t < gate_s {
        rise(t)
    } else if t < gate_s + release_s {
        rise(gate_s) * (1.0 - bend((t - gate_s) / release_s, CURVE))
    } else {
        0.0
    }
}

//! The shipped tunings (thinking-orbs 0.3.1's `presets.ts` as the megafork carries it, MIT; see
//! `LICENSE-thinking-orbs`): the official nine at 20 and 64 px exactly as upstream, the megafork's 128 px anchor (the
//! Danko Swift `.large` table: MichaelWDanko/thinking-orbs-swift, MIT, Jakub Antalik and Michael Danko) and log-lerp between anchors for any other size; the fork extras on their 20 and 64 px
//! anchors. `count` and `size` multiply the base profile; `speed` multiplies the clock.

use super::opts::{base_profile, scale_counts, scale_radii, Opts, K};
use super::{Mode, ThinkingState, MAX_SIZE, MIN_SIZE};

/// A (state, size) pair resolved to its painter, its clock speed and its options.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub state: ThinkingState,
    /// The size drawn at: the asked size rounded and clamped to 12..=256 logical pixels.
    pub size: f32,
    pub speed: f64,
    pub(crate) mode: Mode,
    pub(crate) opts: Opts,
}

#[derive(Clone, Copy)]
struct Preset {
    speed: f64,
    count: f64,
    size: f64,
    extra: &'static [(K, f64)],
}

const fn p(speed: f64, count: f64, size: f64, extra: &'static [(K, f64)]) -> Preset {
    Preset {
        speed,
        count,
        size,
        extra,
    }
}

/// The official nine: (20 px, 64 px, 128 px).
fn official(mode: Mode) -> Option<[Preset; 3]> {
    use K::*;
    Some(match mode {
        Mode::Orbits => [
            p(3.9, 0.238, 2.4, &[]),
            p(1.885, 1.0, 1.0, &[]),
            p(1.65, 1.35, 0.78, &[]),
        ],
        Mode::Globe => [
            p(2.665, 0.105, 1.75, &[(ScanMul, 4.335), (DimBase, 0.45)]),
            p(2.015, 0.42, 1.15, &[(ScanMul, 4.08), (DimBase, 0.45)]),
            p(1.85, 0.68, 0.8, &[(ScanMul, 4.08), (DimBase, 0.45)]),
        ],
        Mode::Rubik => [
            p(1.95, 0.088, 1.9, &[]),
            p(1.82, 0.35, 1.05, &[]),
            p(1.65, 0.55, 0.78, &[]),
        ],
        Mode::Wave => [
            p(3.998, 0.105, 1.6, &[]),
            p(4.388, 0.341, 1.0, &[]),
            p(4.0, 0.55, 0.78, &[]),
        ],
        Mode::Web => [
            p(6.63, 0.25, 1.52, &[]),
            p(3.315, 1.35, 0.95, &[]),
            p(3.0, 1.7, 0.75, &[]),
        ],
        Mode::Braid => [
            p(2.75, 0.1125, 1.36, &[]),
            p(1.625, 0.5, 1.0, &[]),
            p(1.5, 0.75, 0.78, &[]),
        ],
        Mode::Ribbon => [
            p(
                3.12,
                0.051,
                1.073,
                &[(Spin, 0.0), (BandMul, 4.94), (WobMul, 1.0)],
            ),
            p(
                2.34,
                0.25,
                0.85,
                &[(Spin, 0.0), (BandMul, 3.9), (WobMul, 1.0)],
            ),
            p(
                2.15,
                0.4,
                0.7,
                &[(Spin, 0.0), (BandMul, 3.9), (WobMul, 1.0)],
            ),
        ],
        Mode::Ring => [
            p(
                3.78,
                0.028,
                1.622,
                &[(Spin, 0.0), (BandMul, 3.968), (WobMul, 0.565)],
            ),
            p(
                3.24,
                0.25,
                0.956,
                &[(Spin, 0.0), (BandMul, 3.627), (WobMul, 0.368)],
            ),
            p(
                3.0,
                0.4,
                0.75,
                &[(Spin, 0.0), (BandMul, 3.627), (WobMul, 0.368)],
            ),
        ],
        Mode::Morph => [
            p(2.08, 0.53, 1.011, &[(Spread, 1.45)]),
            p(2.405, 0.702, 0.395, &[(Spread, 1.45)]),
            p(2.2, 1.05, 0.28, &[(Spread, 1.45)]),
        ],
        _ => return None,
    })
}

/// The fork extras: (20 px, 64 px). Past 64 px they extrapolate on the log-lerp (the count capped at 1.6 anchors' worth,
/// as upstream); the tests draw every state at 12 and 256 px.
fn extra(state: ThinkingState) -> [Preset; 2] {
    use K::*;
    match state {
        ThinkingState::Focusing => [p(1.1, 0.45, 1.55, &[]), p(1.0, 1.0, 1.0, &[])],
        ThinkingState::Pondering => [p(1.08, 0.5, 1.6, &[]), p(1.0, 1.0, 1.0, &[])],
        ThinkingState::Recalling => [p(1.1, 0.42, 1.55, &[]), p(1.0, 1.0, 1.0, &[])],
        ThinkingState::Idle => [p(1.15, 0.28, 1.7, &[]), p(1.0, 1.0, 1.0, &[])],
        ThinkingState::Waiting => [
            p(1.05, 0.5, 1.7, &[(RingN, 3.0), (RTaper, 0.8)]),
            p(1.0, 1.55, 1.0, &[(RingN, 4.0), (RTaper, 1.0)]),
        ],
        ThinkingState::Presence => [
            p(0.85, 0.28, 1.6, &[(DotN, 48.0)]),
            p(0.7, 1.0, 1.0, &[(DotN, 160.0)]),
        ],
        ThinkingState::Cognition => [
            p(1.2, 0.3, 1.55, &[(DotN, 52.0)]),
            p(1.05, 1.0, 1.0, &[(DotN, 170.0)]),
        ],
        ThinkingState::Speaking => [
            p(1.5, 0.3, 1.55, &[(DotN, 48.0)]),
            p(1.35, 1.0, 1.0, &[(DotN, 160.0)]),
        ],
        // the megafork's Solid port's `building` preset (presets.ts): spin 2, 8 and 18 dots an edge
        ThinkingState::Building => [
            p(2.0, 0.4, 1.4, &[(Spin, 2.0), (GhostN, 8.0)]),
            p(1.5, 1.0, 0.9, &[(Spin, 2.0), (GhostN, 18.0)]),
        ],
        // ours: fewer, heavier dots on a small orb, and a quicker lap
        ThinkingState::Chasing => [p(1.25, 0.47, 1.75, &[]), p(1.0, 1.0, 1.0, &[])],
        // The official nine never reach here (`official` answers for them).
        _ => [p(1.0, 1.0, 1.0, &[]), p(1.0, 1.0, 1.0, &[])],
    }
}

fn log_lerp(a: f64, b: f64, t: f64) -> f64 {
    (a.ln() + (b.ln() - a.ln()) * t).exp()
}

fn finish(mode: Mode, count: f64, size: f64, extra: &[(K, f64)]) -> Opts {
    let mut opts = base_profile(mode);
    if count != 1.0 {
        opts = scale_counts(&opts, count);
    }
    if size != 1.0 {
        opts = scale_radii(&opts, size);
    }
    for &(k, v) in extra {
        opts.set(k, v);
    }
    opts
}

/// Upstream's `fromAnchors`: log-lerp speed, count (capped at 1.6 anchors' worth) and radius between two anchors;
/// the extra knobs lerp linearly.
fn from_anchors(
    mode: Mode,
    lo_p: &Preset,
    hi_p: &Preset,
    size: f64,
    lo: f64,
    hi: f64,
) -> (f64, Opts) {
    let t = (size.ln() - lo.ln()) / (hi.ln() - lo.ln());
    let speed = log_lerp(lo_p.speed, hi_p.speed, t);
    let count = log_lerp(lo_p.count, hi_p.count, t.min(1.6));
    let rsize = log_lerp(lo_p.size, hi_p.size, t);
    let mut extra: Vec<(K, f64)> = Vec::with_capacity(4);
    for &(k, va) in lo_p.extra {
        let v = match hi_p.extra.iter().find(|(kb, _)| *kb == k) {
            Some(&(_, vb)) => va + (vb - va) * t,
            None => va,
        };
        extra.push((k, v));
    }
    for &(k, vb) in hi_p.extra {
        if !lo_p.extra.iter().any(|(ka, _)| *ka == k) {
            extra.push((k, vb));
        }
    }
    (speed, finish(mode, count, rsize, &extra))
}

/// Resolve a (state, size) pair. The official nine at 20 and 64 px are upstream's numbers exactly.
pub fn resolve(state: ThinkingState, size: f32) -> Resolved {
    let mode = state.mode();
    // NaN (no size at all) draws upstream's default 64 px; zero or less is the smallest orb, never one larger than
    // the box a host laid out
    let s = if size.is_nan() { 64.0 } else { size as f64 };
    let s = s.clamp(MIN_SIZE as f64, MAX_SIZE as f64).round();
    let (speed, opts) = match official(mode) {
        Some([a20, a64, a128]) => {
            if s == 20.0 || s == 64.0 || s == 128.0 {
                let a = if s == 20.0 {
                    a20
                } else if s == 64.0 {
                    a64
                } else {
                    a128
                };
                (a.speed, finish(mode, a.count, a.size, a.extra))
            } else if s < 64.0 {
                from_anchors(mode, &a20, &a64, s, 20.0, 64.0)
            } else {
                from_anchors(mode, &a64, &a128, s, 64.0, 128.0)
            }
        }
        None => {
            let [a20, a64] = extra(state);
            from_anchors(mode, &a20, &a64, s, 20.0, 64.0)
        }
    };
    Resolved {
        state,
        size: s as f32,
        speed,
        mode,
        opts,
    }
}

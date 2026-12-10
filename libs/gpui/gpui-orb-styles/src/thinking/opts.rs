//! A mode's options and the multipliers that scale them (thinking-orbs 0.3.1's `engine/profiles.ts`, MIT; see
//! `LICENSE-thinking-orbs`). The base rows are inkform's "fine" profiles; each preset (state x size) applies count and
//! radius multipliers on top. Keys keep upstream's camelCase names, so a resolved preset reads against the golden spec.

use super::Mode;

macro_rules! keys {
    ($($key:ident = $name:literal),* $(,)?) => {
        /// One option key. Upstream's options are a free-form map; here they are a closed set.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum K {
            $($key,)*
        }

        impl K {
            pub(crate) const ALL: &'static [K] = &[$(K::$key,)*];

            /// Upstream's key name.
            #[cfg(test)]
            pub(crate) fn name(self) -> &'static str {
                match self {
                    $(K::$key => $name,)*
                }
            }
        }
    };
}

keys! {
    LatRings = "latRings", LonDensity = "lonDensity", Rings = "rings", RBase = "rBase", RDepth = "rDepth",
    RBoost = "rBoost", RActive = "rActive", InkFar = "inkFar", InkSpan = "inkSpan", RsPow = "rsPow", RMin = "rMin",
    RSizeMul = "rSizeMul", ScanMul = "scanMul", DimBase = "dimBase", MoveCount = "moveCount", OrbitN = "orbitN",
    GhostN = "ghostN", GhostR = "ghostR", GhostA = "ghostA", Particles = "particles", PartR = "partR",
    PartRDepth = "partRDepth", NodeN = "nodeN", Thr = "thr", Signals = "signals", NodeR = "nodeR",
    NodeRDepth = "nodeRDepth", LineW = "lineW", Spread = "spread", StrandN = "strandN", Turns = "turns",
    Lanes = "lanes", Segs = "segs", FaceOn = "faceOn", Spin = "spin", BandMul = "bandMul", WobMul = "wobMul",
    RDot = "rDot", IconD = "iconD", DotN = "dotN", Breath = "breath", Drift = "drift", AFar = "aFar",
    DriftRate = "driftRate", BreathRate = "breathRate", RingN = "ringN", RingDots = "ringDots", Reach = "reach",
    Period = "period", RTaper = "rTaper", RCore = "rCore", RPulse = "rPulse", InkNear = "inkNear", RingA = "ringA",
    Fade = "fade", Energy = "energy",
}

/// A mode's options: a value per key, or none (the painter's default).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Opts([Option<f64>; K::ALL.len()]);

impl Default for Opts {
    fn default() -> Self {
        Self([None; K::ALL.len()])
    }
}

impl Opts {
    pub(crate) fn of(pairs: &[(K, f64)]) -> Self {
        let mut out = Self::default();
        for &(k, v) in pairs {
            out.set(k, v);
        }
        out
    }

    #[inline]
    pub(crate) fn get(&self, k: K, default: f64) -> f64 {
        self.0[k as usize].unwrap_or(default)
    }

    #[inline]
    pub(crate) fn opt(&self, k: K) -> Option<f64> {
        self.0[k as usize]
    }

    #[inline]
    pub(crate) fn set(&mut self, k: K, v: f64) {
        self.0[k as usize] = Some(v);
    }

    /// The keys that hold a value, with it (for the parity test against the golden spec).
    #[cfg(test)]
    pub(crate) fn values(&self) -> impl Iterator<Item = (K, f64)> + '_ {
        K::ALL.iter().filter_map(|&k| self.opt(k).map(|v| (k, v)))
    }
}

/// 2-D lattices come in pairs: each side takes the square root, so the TOTAL scales by `scale`.
const COUNT_PAIRS: [(K, K); 4] = [
    (K::LatRings, K::LonDensity),
    (K::Rings, K::LonDensity),
    (K::Lanes, K::Segs),
    (K::Rings, K::RingDots),
];
/// Flat lists scale linearly.
const COUNT_KEYS: [K; 7] = [
    K::OrbitN,
    K::GhostN,
    K::NodeN,
    K::StrandN,
    K::Signals,
    K::RingDots,
    K::DotN,
];
/// Every key that sets a dot's rendered radius.
const RADIUS_KEYS: [K; 12] = [
    K::RBase,
    K::RDepth,
    K::RActive,
    K::RDot,
    K::GhostR,
    K::PartR,
    K::PartRDepth,
    K::NodeR,
    K::NodeRDepth,
    K::RCore,
    K::RPulse,
    K::RTaper,
];

/// Scale total dot density (upstream's `scaleCounts`).
pub(crate) fn scale_counts(opts: &Opts, scale: f64) -> Opts {
    let mut out = opts.clone();
    let mut done: Vec<K> = Vec::with_capacity(8);
    let rt = scale.sqrt();
    for (a, b) in COUNT_PAIRS {
        if let (Some(va), Some(vb)) = (out.opt(a), out.opt(b))
            && !done.contains(&a)
            && !done.contains(&b)
        {
            out.set(a, (va * rt).round().max(2.0));
            out.set(b, (vb * rt).round().max(2.0));
            done.extend([a, b]);
        }
    }
    for k in COUNT_KEYS {
        // 0 means the mode opted out of that layer: scaling must not resurrect it as a stray dot.
        if let Some(v) = out.opt(k)
            && v != 0.0
            && !done.contains(&k)
        {
            out.set(k, (v * scale).round().max(1.0));
        }
    }
    if let Some(v) = out.opt(K::IconD) {
        out.set(K::IconD, (v * scale).max(0.02));
    }
    out
}

/// Scale every radius key (upstream's `scaleRadii`), remembering the multiplier itself.
pub(crate) fn scale_radii(opts: &Opts, scale: f64) -> Opts {
    let mut out = opts.clone();
    for k in RADIUS_KEYS {
        if let Some(v) = out.opt(k) {
            out.set(k, v * scale);
        }
    }
    out.set(K::RSizeMul, out.get(K::RSizeMul, 1.0) * scale);
    out
}

/// The base (fine) profile of a mode, before preset multipliers.
pub(crate) fn base_profile(mode: Mode) -> Opts {
    use K::*;
    let common = [(RsPow, 0.6), (RMin, 0.3)];
    let rows: &[(K, f64)] = match mode {
        Mode::Globe => &[
            (LatRings, 17.0),
            (LonDensity, 44.0),
            (RBase, 0.6),
            (RDepth, 1.7),
            (RBoost, 1.0),
            (InkFar, 0.62),
            (InkSpan, 0.54),
        ],
        Mode::Orbits => &[
            (OrbitN, 12.0),
            (GhostN, 40.0),
            (GhostR, 0.9),
            (GhostA, 0.5),
            (Particles, 3.0),
            (PartR, 1.2),
            (PartRDepth, 1.6),
        ],
        Mode::Rubik => &[
            (LatRings, 15.0),
            (LonDensity, 40.0),
            (MoveCount, 14.0),
            (RBase, 0.6),
            (RDepth, 1.7),
            (RActive, 0.3),
            (InkFar, 0.62),
            (InkSpan, 0.54),
        ],
        Mode::Wave => &[
            (Rings, 15.0),
            (LonDensity, 40.0),
            (RBase, 0.6),
            (RDepth, 1.7),
        ],
        Mode::Web => &[
            (NodeN, 30.0),
            (Thr, 0.72),
            (Signals, 5.0),
            (NodeR, 1.4),
            (NodeRDepth, 1.8),
            (LineW, 0.8),
        ],
        Mode::Braid => &[
            (StrandN, 52.0),
            (Turns, 3.0),
            (GhostN, 150.0),
            (RBase, 1.2),
            (RDepth, 1.8),
        ],
        Mode::Ribbon => &[
            (Lanes, 5.0),
            (Segs, 88.0),
            (GhostN, 150.0),
            (RBase, 1.1),
            (RDepth, 1.7),
        ],
        // The ring shares the ribbon's painter: face-on, the undulation on the radius, no ghost sphere behind it.
        Mode::Ring => &[
            (Lanes, 5.0),
            (Segs, 88.0),
            (GhostN, 0.0),
            (FaceOn, 1.0),
            (RBase, 1.1),
            (RDepth, 1.7),
        ],
        // The morph carries no rsPow and its own floor.
        Mode::Morph => return Opts::of(&[(RDot, 0.021), (IconD, 1.0), (RMin, 0.25)]),
        Mode::Rest => &[
            (DotN, 170.0),
            (Spin, 0.34),
            (Breath, 0.018),
            (Drift, 0.022),
            (AFar, 0.72),
            (RBase, 0.7),
            (RDepth, 2.0),
            (InkFar, 0.62),
            (InkSpan, 0.54),
        ],
        Mode::Focus => &[
            (Lanes, 6.0),
            (Segs, 12.0),
            (Particles, 5.0),
            (Spread, 1.0),
            (RBase, 0.9),
            (RDepth, 1.25),
        ],
        Mode::Gyro => &[
            (Lanes, 3.0),
            (Segs, 24.0),
            (Spread, 1.0),
            (RBase, 0.8),
            (RDepth, 1.5),
        ],
        Mode::Echo => &[
            (Lanes, 4.0),
            (Segs, 18.0),
            (Particles, 3.0),
            (Spread, 1.0),
            (RBase, 0.85),
            (RDepth, 1.05),
        ],
        Mode::Sonar => &[
            (RingN, 4.0),
            (RingDots, 34.0),
            (Reach, 0.9),
            (Period, 1.6),
            (Spin, 0.25),
            (RBase, 2.3),
            (RTaper, 1.0),
            (RCore, 2.3),
            (RPulse, 1.1),
            (InkNear, 0.08),
            (InkSpan, 0.5),
            (RingA, 1.0),
            (Fade, 0.3),
        ],
        // ours: the chase's one run of dots
        Mode::Tail => &[
            (DotN, 30.0),
            (GhostN, 90.0),
            (Spread, 1.0),
            (RBase, 1.0),
            (RDepth, 1.5),
        ],
        Mode::Field => &[(DotN, 160.0), (RBase, 0.75), (RDepth, 1.7)],
        Mode::Cognition => &[(DotN, 170.0), (RBase, 0.75), (RDepth, 1.7)],
        Mode::Ripple => &[(DotN, 160.0), (RBase, 0.75), (RDepth, 1.7)],
        Mode::Cube => &[(GhostN, 15.0), (RBase, 1.1), (RDepth, 1.7)],
    };
    let mut out = Opts::of(rows);
    for (k, v) in common {
        out.set(k, v);
    }
    out
}

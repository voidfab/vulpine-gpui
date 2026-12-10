//! The CSS easing set (`<easing-function>`, CSS Easing Functions Level 1): the named curves, `cubic-bezier()` and
//! `steps()`. A curve maps progress in [0, 1] to eased progress; a cubic-bezier may leave [0, 1] on the way (a
//! back-ease), and every curve gives 0 at 0 and 1 at 1.

/// Where a `steps()` curve jumps (the CSS `<step-position>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepPosition {
    /// `jump-start` (`start`): the first jump happens at 0.
    JumpStart,
    /// `jump-end` (`end`, the default): the last jump happens at 1.
    JumpEnd,
    /// `jump-none`: no jump at either end; holds 0 and 1 for a step each.
    JumpNone,
    /// `jump-both`: jumps at 0 and at 1.
    JumpBoth,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Easing {
    /// `linear`.
    Linear,
    /// `ease`: cubic-bezier(0.25, 0.1, 0.25, 1).
    Ease,
    /// `ease-in`: cubic-bezier(0.42, 0, 1, 1).
    EaseIn,
    /// `ease-out`: cubic-bezier(0, 0, 0.58, 1).
    EaseOut,
    /// `ease-in-out`: cubic-bezier(0.42, 0, 0.58, 1).
    EaseInOut,
    /// `cubic-bezier(x1, y1, x2, y2)`; x1 and x2 are clamped into [0, 1] as CSS requires.
    CubicBezier(f64, f64, f64, f64),
    /// `steps(n, position)`; n is at least 1 (at least 2 for `jump-none`).
    Steps(u32, StepPosition),
}

impl Easing {
    /// `step-start`: steps(1, jump-start).
    pub const STEP_START: Easing = Easing::Steps(1, StepPosition::JumpStart);
    /// `step-end`: steps(1, jump-end).
    pub const STEP_END: Easing = Easing::Steps(1, StepPosition::JumpEnd);

    /// The eased progress at `progress` (clamped into [0, 1]).
    pub fn apply(&self, progress: f64) -> f64 {
        let p = if progress.is_nan() {
            0.0
        } else {
            progress.clamp(0.0, 1.0)
        };
        match *self {
            Easing::Linear => p,
            Easing::Ease => bezier(0.25, 0.1, 0.25, 1.0, p),
            Easing::EaseIn => bezier(0.42, 0.0, 1.0, 1.0, p),
            Easing::EaseOut => bezier(0.0, 0.0, 0.58, 1.0, p),
            Easing::EaseInOut => bezier(0.42, 0.0, 0.58, 1.0, p),
            Easing::CubicBezier(x1, y1, x2, y2) => bezier(x1, y1, x2, y2, p),
            Easing::Steps(n, position) => steps(n, position, p),
        }
    }

    /// The slope d(eased)/d(progress) at `progress`, by a central difference (one-sided at the ends); a step's
    /// slope is 0. A tween hands its velocity to a spring through this.
    pub fn slope(&self, progress: f64) -> f64 {
        if matches!(self, Easing::Steps(..)) {
            return 0.0;
        }
        let h = 1e-5;
        let p = progress.clamp(0.0, 1.0);
        let (a, b) = ((p - h).max(0.0), (p + h).min(1.0));
        (self.apply(b) - self.apply(a)) / (b - a)
    }

    /// The curve's CSS text, for a log line or a label.
    pub fn css(&self) -> String {
        match *self {
            Easing::Linear => "linear".into(),
            Easing::Ease => "ease".into(),
            Easing::EaseIn => "ease-in".into(),
            Easing::EaseOut => "ease-out".into(),
            Easing::EaseInOut => "ease-in-out".into(),
            Easing::CubicBezier(x1, y1, x2, y2) => format!("cubic-bezier({x1}, {y1}, {x2}, {y2})"),
            Easing::Steps(n, position) => {
                let position = match position {
                    StepPosition::JumpStart => "jump-start",
                    StepPosition::JumpEnd => "jump-end",
                    StepPosition::JumpNone => "jump-none",
                    StepPosition::JumpBoth => "jump-both",
                };
                format!("steps({n}, {position})")
            }
        }
    }
}

/// The CSS steps() rule: the current step is floor(p n), +1 for a jump at the start; at p = 1 the curve is 1.
fn steps(n: u32, position: StepPosition, p: f64) -> f64 {
    let n = match position {
        StepPosition::JumpNone => n.max(2),
        _ => n.max(1),
    } as f64;
    let jumps = match position {
        StepPosition::JumpStart | StepPosition::JumpEnd => n,
        StepPosition::JumpNone => n - 1.0,
        StepPosition::JumpBoth => n + 1.0,
    };
    let mut step = (p * n).floor();
    if matches!(position, StepPosition::JumpStart | StepPosition::JumpBoth) {
        step += 1.0;
    }
    if p >= 1.0 {
        return 1.0;
    }
    (step / jumps).clamp(0.0, 1.0)
}

/// The y of a cubic Bézier from (0,0) to (1,1) at the parameter whose x is `x`: Newton's method from x, then
/// bisection when the slope is too flat (WebKit's UnitBezier solver).
fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    let (x1, x2) = (x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0));
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let (cx, cy) = (3.0 * x1, 3.0 * y1);
    let (bx, by) = (3.0 * (x2 - x1) - cx, 3.0 * (y2 - y1) - cy);
    let (ax, ay) = (1.0 - cx - bx, 1.0 - cy - by);
    let curve_x = |t: f64| ((ax * t + bx) * t + cx) * t;
    let slope_x = |t: f64| (3.0 * ax * t + 2.0 * bx) * t + cx;
    let curve_y = |t: f64| ((ay * t + by) * t + cy) * t;

    let epsilon = 1e-9;
    let mut t = x;
    for _ in 0..8 {
        let error = curve_x(t) - x;
        if error.abs() < epsilon {
            return curve_y(t);
        }
        let slope = slope_x(t);
        if slope.abs() < 1e-6 {
            break;
        }
        t -= error / slope;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    t = x;
    for _ in 0..64 {
        let value = curve_x(t);
        if (value - x).abs() < epsilon {
            break;
        }
        if value < x {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) / 2.0;
    }
    curve_y(t)
}

/// GLSL's `smoothstep(e0, e1, x)` as its formula, `t² (3 − 2t)` with `t = clamp((x − e0) / (e1 − e0), 0, 1)`: the one
/// smoothstep of the libraries' and the apps' Rust (14 copies before it). Reversed edges (`e0 > e1`) fall as the
/// formula says, which GLSL leaves undefined; `smoothstep(0.0, 1.0, t)` is the unit ease (`t` is read as it is:
/// `t - 0.0` and `/ 1.0` are exact). vulpine-gpui-motion's `sstep` (`wgsl::EASE`) is its WGSL twin.
pub fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// [`smoothstep`] in f64.
pub fn smoothstep_f64(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMED: [Easing; 5] = [
        Easing::Linear,
        Easing::Ease,
        Easing::EaseIn,
        Easing::EaseOut,
        Easing::EaseInOut,
    ];

    #[test]
    fn every_curve_starts_at_zero_and_ends_at_one() {
        let mut all = NAMED.to_vec();
        all.push(Easing::CubicBezier(0.68, -0.6, 0.32, 1.6));
        for position in [
            StepPosition::JumpStart,
            StepPosition::JumpEnd,
            StepPosition::JumpNone,
            StepPosition::JumpBoth,
        ] {
            all.push(Easing::Steps(4, position));
        }
        for easing in all {
            assert_eq!(easing.apply(1.0), 1.0, "{}", easing.css());
            if !matches!(
                easing,
                Easing::Steps(_, StepPosition::JumpStart | StepPosition::JumpBoth)
            ) {
                assert_eq!(easing.apply(0.0), 0.0, "{}", easing.css());
            }
        }
    }

    #[test]
    fn named_curves_are_monotone_and_match_known_values() {
        for easing in NAMED {
            let mut last = 0.0;
            for i in 0..=200 {
                let y = easing.apply(i as f64 / 200.0);
                assert!(y + 1e-12 >= last, "{} not monotone at {i}", easing.css());
                last = y;
            }
        }
        // Values from the browsers' own solver (cubic-bezier at x = 0.5).
        assert!((Easing::Ease.apply(0.5) - 0.8024033877399112).abs() < 1e-6);
        assert!((Easing::EaseInOut.apply(0.5) - 0.5).abs() < 1e-9);
        assert!((Easing::EaseIn.apply(0.5) - 0.3153568).abs() < 1e-5);
        assert!((Easing::EaseOut.apply(0.5) - 0.6846432).abs() < 1e-5);
        // x(t) = y(t) on this curve, so it is the identity (to the solver's tolerance).
        assert!((Easing::CubicBezier(0.0, 0.0, 1.0, 1.0).apply(0.3) - 0.3).abs() < 1e-8);
    }

    #[test]
    fn a_back_ease_leaves_the_unit_range_on_the_way() {
        let back = Easing::CubicBezier(0.68, -0.6, 0.32, 1.6);
        let ys: Vec<f64> = (0..=100).map(|i| back.apply(i as f64 / 100.0)).collect();
        assert!(ys.iter().any(|y| *y < 0.0) && ys.iter().any(|y| *y > 1.0));
    }

    #[test]
    fn steps_follow_the_css_positions() {
        let at = |n, position, p| Easing::Steps(n, position).apply(p);
        assert_eq!(at(4, StepPosition::JumpEnd, 0.3), 0.25);
        assert_eq!(at(4, StepPosition::JumpStart, 0.3), 0.5);
        assert_eq!(at(4, StepPosition::JumpStart, 0.0), 0.25);
        assert_eq!(at(3, StepPosition::JumpNone, 0.5), 0.5);
        assert_eq!(at(3, StepPosition::JumpNone, 0.1), 0.0);
        assert_eq!(at(3, StepPosition::JumpBoth, 0.0), 0.25);
        assert_eq!(at(3, StepPosition::JumpBoth, 0.9), 0.75);
        assert_eq!(Easing::STEP_START.apply(0.01), 1.0);
        assert_eq!(Easing::STEP_END.apply(0.99), 0.0);
        assert_eq!(Easing::Steps(0, StepPosition::JumpEnd).apply(0.5), 0.0);
        assert_eq!(Easing::STEP_END.slope(0.4), 0.0);
    }

    #[test]
    fn slope_and_css_text() {
        assert!((Easing::Linear.slope(0.5) - 1.0).abs() < 1e-9);
        assert!(Easing::EaseOut.slope(0.0) > Easing::EaseOut.slope(0.9));
        assert_eq!(
            Easing::Steps(2, StepPosition::JumpNone).css(),
            "steps(2, jump-none)"
        );
        assert_eq!(
            Easing::CubicBezier(0.1, 0.2, 0.3, 0.4).css(),
            "cubic-bezier(0.1, 0.2, 0.3, 0.4)"
        );
        assert_eq!(Easing::Ease.apply(f64::NAN), 0.0);
    }

    /// The unit ease is the copies' `smoothstep(t)` bit for bit (they clamped, or were handed a clamped t), reversed
    /// edges fall, and the f64 twin is the same curve.
    #[test]
    fn smoothstep_is_the_formula_and_the_unit_ease() {
        let unit = |t: f32| {
            let t = t.clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        for i in -40..=1040 {
            let t = i as f32 / 1000.0 + 1.0e-7 * (i % 7) as f32;
            assert_eq!(smoothstep(0.0, 1.0, t).to_bits(), unit(t).to_bits(), "{t}");
        }
        assert_eq!(smoothstep(0.25, 0.75, 0.5), 0.5);
        assert_eq!(smoothstep(1.0, 0.0, 0.0), 1.0);
        assert_eq!(smoothstep(1.0, 0.0, 0.75), smoothstep(0.0, 1.0, 0.25));
        assert_eq!(smoothstep_f64(0.25, 0.75, 0.5), 0.5);
        assert_eq!(smoothstep(-1.0, 1.0, f32::NEG_INFINITY), 0.0);
    }
}

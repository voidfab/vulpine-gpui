//! A status chip grows a second lobe and takes on the shape of a card.
//! Coordinates in points, time in seconds. The host supplies the stop's age,
//! so skipping frames cannot prolong the notice.

pub use crate::flight::Rect;
use crate::{easing::smoothstep, SpringConfig};

pub const SWAP: f64 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExpansionSpring {
    pub bounce: f64,
    pub dur: f64,
}

impl Default for ExpansionSpring {
    fn default() -> Self {
        Self {
            bounce: 0.25,
            dur: 0.6,
        }
    }
}

impl ExpansionSpring {
    fn progress(self, age: f64, duration: f64) -> f32 {
        if age <= 0. {
            return 0.;
        }
        if age >= duration {
            return 1.;
        }
        // Fit the decay envelope to the duration; by the final sample its
        // displacement is below 1/1000 of the travel at the default bounce.
        let zeta = 1. - self.bounce.clamp(0., 0.75);
        let config =
            SpringConfig::from_response(duration * zeta * std::f64::consts::TAU / 8., zeta);
        crate::Spring::new(0., 1., 0., config, 0.).position(age) as f32
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PillExpansion {
    from: Rect,
    to: Rect,
    spring: ExpansionSpring,
}

impl PillExpansion {
    pub fn new(from: Rect, to: Rect) -> Self {
        Self {
            from,
            to,
            spring: ExpansionSpring::default(),
        }
    }

    pub fn spring(mut self, spring: ExpansionSpring) -> Self {
        self.spring = spring;
        self
    }

    pub fn at(self, age: f64, dwell: f64) -> ExpansionFrame {
        let duration = self.spring.dur.min(dwell * 0.30);
        let open = self.spring.progress(age - dwell * 0.10, duration);
        let close = self.spring.progress(age - dwell * 0.68, duration);
        ExpansionFrame {
            from: self.from,
            to: self.to,
            t: open - close,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExpansionFrame {
    from: Rect,
    to: Rect,
    pub t: f32,
}

impl ExpansionFrame {
    /// On replacement, fold from the actual interrupted shape, not a full card.
    pub fn closing(self, age: f64) -> Self {
        Self {
            t: self.t * (1. - smoothstep(0., SWAP as f32, age as f32)),
            ..self
        }
    }

    /// Each box is center and half extents. The second grows from inside
    /// the first; both sit wholly inside the final card once landed.
    pub fn lobes(self) -> [[f32; 4]; 2] {
        let t = self.t.max(0.);
        let mut head = self.from.lerp(&self.to, f64::from(t) * 0.55);
        head.h = self.from.h + 8. * f64::from(t) * (1. - f64::from(t));
        let seed = Rect::new(
            self.from.x + self.from.w * 0.25,
            self.from.y + self.from.h * 0.45,
            self.from.w * 0.5,
            self.from.h * 0.1,
        );
        let body = seed.lerp(&self.to, t.into());
        [head, body].map(|r| {
            [
                (r.x + r.w * 0.5) as f32,
                (r.y + r.h * 0.5) as f32,
                r.w as f32 * 0.5,
                r.h as f32 * 0.5,
            ]
        })
    }

    /// Smoothing vanishes at the endpoints, so the rest shapes are exact.
    pub fn neck(self) -> f32 {
        (self.t * (1. - self.t) * 64.).max(0.)
    }

    /// Signed distance, negative inside. Twin of the one-quad WGSL program.
    pub fn distance(self, p: [f32; 2]) -> f32 {
        let [a, b] = self.lobes();
        let rounded = |[x, y, w, h]: [f32; 4], r: f32| {
            let dx = (p[0] - x).abs() - w + r;
            let dy = (p[1] - y).abs() - h + r;
            dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - r
        };
        smin(rounded(a, a[3]), rounded(b, b[3].min(19.)), self.neck())
    }
}

/// Polynomial smooth union. CPU twin of [`crate::wgsl::SMIN`].
pub fn smin(a: f32, b: f32, k: f32) -> f32 {
    if k <= 0. {
        return a.min(b);
    }
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0., 1.);
    b + (a - b) * h - k * h * (1. - h)
}

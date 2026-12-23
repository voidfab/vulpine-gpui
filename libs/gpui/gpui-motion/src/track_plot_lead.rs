//! Where a track is heading and where a lost one may be:
//!
//! - **Gap**: a fix farther than [`PlotSpec::gap`] screen units from the last, or one the host flags with
//!   [`TrackPlot::jump`], breaks the trail: the marks carry one [`TrackTrail`](super::TrackTrail) a run, so nothing is
//!   drawn across the jump.
//! - **Lead**: a short dotted line ahead of a moving track along its fitted velocity ([`fitted_velocity`]), as long as
//!   it goes in [`LeadSpec::secs`] and never longer than [`LeadSpec::max`]. A still track has none.
//! - **Search**: a lost track keeps a ring round its last fix that widens as far as its last speed could have carried
//!   it, eases to a stop after [`PlotSpec::search_secs`] and stands there, asking for nothing, until the track comes
//!   back or the host forgets it ([`TrackPlot::forget`]).

use super::*;

/// How far ahead of a moving point to look. Lengths are screen units, times seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeadSpec {
    /// How far ahead, in seconds of its own motion (0: no lead).
    pub secs: f64,
    /// The longest lead.
    pub max: f64,
    /// The stretch of its path the velocity is fitted to. A feed should land several fixes in it.
    pub window: f64,
    /// From one dot to the next.
    pub step: f64,
}

impl LeadSpec {
    /// No lead.
    pub const OFF: LeadSpec = LeadSpec {
        secs: 0.0,
        max: 0.0,
        window: 0.6,
        step: 7.0,
    };

    /// 1.2 seconds ahead, 72 px at most, fitted to the last 0.6 s, a dot every 7 px.
    pub const DEFAULT: LeadSpec = LeadSpec {
        secs: 1.2,
        max: 72.0,
        ..LeadSpec::OFF
    };

    /// The lead of a point moving at `v` host units a second under `scale`, screen units.
    pub fn reach(&self, v: [f64; 2], scale: f64) -> [f64; 2] {
        let far = v.map(|v| v * scale * self.secs);
        let len = far[0].hypot(far[1]);
        if len <= self.max {
            return far;
        }
        far.map(|d| d * self.max / len)
    }

    /// How long after its point last moved a lead can still change, seconds.
    pub fn settle(&self) -> f64 {
        if self.secs > 0.0 && self.max > 0.0 {
            self.window
        } else {
            0.0
        }
    }
}

/// How strong a searched track's tag and settled ring stand.
pub(super) const SEARCHED: f32 = 0.6;

/// A trail cut where a fix starts a new run.
pub(super) fn runs(
    path: &[(f64, (f32, f32), bool)],
) -> impl Iterator<Item = &[(f64, (f32, f32), bool)]> {
    path.chunk_by(|_, next| !next.2)
}

/// The most dashes one line is cut into.
pub(super) const DASHES_MAX: usize = 10_000;

/// How far along its path a dash's phase is still read straight from an f32 (to a hundredth of a unit).
const FAR: f32 = 65_536.0;

/// A polyline cut into dashes `on` long with `off` between, from its first point; at most ten thousand of them.
pub fn dashes(path: &[(f32, f32)], on: f32, off: f32) -> Vec<[(f32, f32); 2]> {
    dashes_in(path, on, off, None)
}

/// [`dashes`], only those in the circle `sight` (its center and radius): the rest of the path is walked, not cut, so
/// the dashes keep their places along the line.
pub(super) fn dashes_in(
    path: &[(f32, f32)],
    on: f32,
    off: f32,
    sight: Option<((f32, f32), f32)>,
) -> Vec<[(f32, f32); 2]> {
    let mut out = Vec::new();
    if on <= 0.0 {
        return out;
    }
    let period = on + off.max(0.0);
    let mut walked = 0.0f32;
    for w in path.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        if len <= 0.0 || !len.is_finite() {
            continue;
        }
        let (from, to) = match sight {
            Some(sight) => crossing(a, b, f64::from(len), sight),
            None => (0.0, f64::from(len)),
        };
        // far along the path an f32 no longer tells two dashes apart: there the phase is wrapped first, and a stretch that
        // starts inside its segment is measured from its own start
        let base = if from > 0.0 || walked > FAR {
            ((f64::from(walked) + from) % f64::from(period)) as f32
        } else {
            walked
        };
        let to = if from > 0.0 { to - from } else { to } as f32;
        let point = |s: f32| {
            if from > 0.0 {
                let u = (from + f64::from(s)) / f64::from(len);
                let on = |a: f32, b: f32| (f64::from(a) + (f64::from(b) - f64::from(a)) * u) as f32;
                (on(a.0, b.0), on(a.1, b.1))
            } else {
                (a.0 + (b.0 - a.0) * s / len, a.1 + (b.1 - a.1) * s / len)
            }
        };
        let mut s = 0.0f32;
        while s < to {
            let phase = (base + s) % period;
            let next = if phase < on {
                let e = (s + on - phase).min(to);
                out.push([point(s), point(e)]);
                e
            } else {
                s + period - phase
            };
            if next <= s || out.len() >= DASHES_MAX {
                return out;
            }
            s = next;
        }
        walked += len;
    }
    out
}

/// The stretch of the segment `a`..`b`, `len` long, inside a circle, as distances from `a` (an empty one when it
/// misses): exactly 0 to `len` when both ends are inside.
fn crossing(
    a: (f32, f32),
    b: (f32, f32),
    len: f64,
    (mid, radius): ((f32, f32), f32),
) -> (f64, f64) {
    let wide = |p: (f32, f32)| (f64::from(p.0), f64::from(p.1));
    let (a, b, mid, r) = (wide(a), wide(b), wide(mid), f64::from(radius));
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let long = dx.hypot(dy);
    let (dx, dy) = (dx / long, dy / long);
    let (fx, fy) = (mid.0 - a.0, mid.1 - a.1);
    let (along, beside) = (fx * dx + fy * dy, fx * dy - fy * dx);
    let half = r * r - beside * beside;
    if half.is_nan() || half <= 0.0 {
        return (0.0, 0.0);
    }
    let half = half.sqrt();
    let (from, to) = ((along - half).max(0.0), (along + half).min(len));
    if from < to {
        (from, to)
    } else {
        (0.0, 0.0)
    }
}

/// The velocity of a point at `now`, units a second: the least-squares line through its path over the last `window`
/// seconds. `fixes` come newest first; between two the path is straight, after the newest and before the oldest it
/// holds still. So the fit moves continuously as time passes and is exactly zero once the point has stood still for a
/// window.
pub fn fitted_velocity(
    fixes: impl IntoIterator<Item = (f64, [f64; 2])>,
    now: f64,
    window: f64,
) -> [f64; 2] {
    let from = now - window;
    let mid = now - window * 0.5;
    let mut fixes = fixes.into_iter();
    let Some((mut t1, last)) = fixes.next().filter(|_| window > 0.0) else {
        return [0.0; 2];
    };
    // the slope is 12 / w³ of the path's first moment about the window's middle; the path is taken from the newest fix,
    // so the stretch it has held there adds nothing. Simpson's rule is exact on each straight piece.
    let mut moment = [0.0; 2];
    let mut add = |a: f64, b: f64, x: &dyn Fn(f64) -> [f64; 2]| {
        let c = (a + b) * 0.5;
        let (xa, xc, xb) = (x(a), x(c), x(b));
        for i in 0..2 {
            moment[i] +=
                (b - a) / 6.0 * ((a - mid) * xa[i] + 4.0 * (c - mid) * xc[i] + (b - mid) * xb[i]);
        }
    };
    let mut p1 = [0.0; 2];
    for (t0, p) in fixes {
        if t1 <= from {
            break;
        }
        let p0 = [p[0] - last[0], p[1] - last[1]];
        let (a, b) = (t0.max(from), t1.min(now));
        if b > a {
            let span = t1 - t0;
            add(a, b, &|t| {
                let u = (t - t0) / span;
                [p0[0] + (p1[0] - p0[0]) * u, p0[1] + (p1[1] - p0[1]) * u]
            });
        }
        (t1, p1) = (t0, p0);
    }
    if t1 > from {
        add(from, t1.min(now), &|_| p1);
    }
    moment.map(|m| m * 12.0 / window.powi(3))
}

/// A moving track's lead: dots ahead of its blip, nearest first, each with its light (fading out at the tip).
#[derive(Clone, Debug, PartialEq)]
pub struct LeadLine {
    pub id: u32,
    pub dots: Vec<((f32, f32), f32)>,
}

/// The ring round a lost track's last fix, screen units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchRing {
    pub id: u32,
    pub at: (f32, f32),
    pub radius: f32,
    pub alpha: f32,
    /// It has stopped widening.
    pub settled: bool,
}

impl TrackPlot {
    /// Track `id` jumped to `at` at `now`: as [`TrackPlot::update`], with its trail broken however near it landed.
    pub fn jump(&mut self, id: u32, at: (f32, f32), tag: (f32, f32), now: f64) {
        self.put(id, at, tag, now, true);
    }

    /// Drops track `id` at once, ring and all.
    pub fn forget(&mut self, id: u32) {
        self.tracks.retain(|t| t.id != id);
        self.locked.retain(|(l, _)| *l != id);
        self.picked = self.picked.filter(|p| *p != id);
        if self.pinned == Some(id) {
            self.pinned = None;
            self.dwell.to = 0.0;
        }
        self.relayout();
    }

    /// Track `id`'s fitted velocity at `now`, host units a second. A run younger than the lead's window (a new track, or
    /// one that just jumped) is fitted over its own age, so it reads its speed and not a share of it; none while the
    /// run is too young for a fit, or when the track is lost or not shown.
    pub fn velocity(&self, id: u32, now: f64) -> Option<(f32, f32)> {
        let t = self
            .tracks
            .iter()
            .find(|t| t.id == id && t.lost.is_none())?;
        let window = self.spec.lead.window;
        let age = now - t.trail.iter().rev().find(|f| f.2).map_or(t.born, |f| f.0);
        // a trail that let its run's first fix go is older than the oldest it holds
        if age < window * 0.1 {
            return None;
        }
        let v = self.fit(t, now, window.min(age));
        Some((v[0] as f32, v[1] as f32))
    }

    /// A track's velocity over its last run (never across a jump), host units a second.
    fn fit(&self, t: &Track, now: f64, window: f64) -> [f64; 2] {
        let mut whole = false;
        let run = t.trail.iter().rev().take_while(|f| {
            let take = !whole;
            whole = f.2;
            take
        });
        let fixes = run.map(|(when, p, _)| (*when, [f64::from(p.0), f64::from(p.1)]));
        fitted_velocity(fixes, now, window)
    }

    /// Where anything of the plot could be seen: the circle round its center that holds its outer ring and the whole of
    /// its tags' frame, four times over (a host's canvas may be larger than either, and nothing tells the plot).
    pub(super) fn sight(&self) -> ((f32, f32), f32) {
        let (c, f) = (self.spec.centre, self.tags.frame);
        let far = |from: f32, len: f32, mid: f32| (from - mid).abs().max((from + len - mid).abs());
        let corner = far(f.x, f.w, c.0).hypot(far(f.y, f.h, c.1));
        (c, self.spec.radius.max(corner) * 4.0)
    }

    /// A track's dotted lead at `now`, if it moves fast enough for a dot.
    pub(super) fn lead(&self, t: &Track, now: f64) -> Option<LeadLine> {
        let s = &self.spec.lead;
        let step = s.step.max(1.0);
        if s.settle() <= 0.0 {
            return None;
        }
        let d = s.reach(self.fit(t, now, s.window), self.view.scale);
        let len = d[0].hypot(d[1]);
        let at = self.shown(t);
        let dots: Vec<_> = (1..=(len / step).floor() as usize)
            .map(|n| {
                let u = n as f64 * step / len;
                let to = (at.0 + (d[0] * u) as f32, at.1 + (d[1] * u) as f32);
                // a dot comes in and goes out at the tip from nothing
                (to, (1.0 - u * u).max(0.0) as f32)
            })
            .filter(|(_, a)| *a > 0.0)
            .collect();
        (!dots.is_empty()).then_some(LeadLine { id: t.id, dots })
    }

    /// The ring round a track lost at `lost`: it starts as wide as a closed lock and widens by twice the lost speed,
    /// easing to a stop, so until it stops the track cannot have left it (up to the spec's farthest reach).
    pub(super) fn search(&self, t: &Track, lost: f64, now: f64) -> Option<SearchRing> {
        let s = &self.spec;
        if !s.searches() {
            return None;
        }
        let left = 1.0 - ((now - lost) / s.search_secs).clamp(0.0, 1.0) as f32;
        let reach = (t.lost_speed * s.search_secs as f32).min(s.search_max);
        let grown = reach * self.view.scale as f32 * (1.0 - left * left);
        Some(SearchRing {
            id: t.id,
            at: self.shown(t),
            radius: s.lock_half + grown,
            alpha: SEARCHED + (1.0 - SEARCHED) * left,
            settled: left <= 0.0,
        })
    }
}

impl PlotSpec {
    /// The light left of a lost track's line `age` seconds after the loss.
    pub(super) fn lost_light(&self, age: f64) -> f32 {
        1.0 - smoothstep(0.0, 1.0, (age / self.lost_secs.max(1e-3)) as f32)
    }

    /// Whether a lost track keeps a search ring.
    pub(super) fn searches(&self) -> bool {
        self.search_secs > 0.0
    }
}

#[cfg(test)]
#[path = "track_plot_lead_tests.rs"]
mod tests;

//! A follow camera for [`crate::map_view`]: a moving target's fixes in, the map's center and zoom out.
//!
//! - **Ease and dead zone.** The center eases toward the target on a critically damped analytic spring (no sway, and it
//!   settles exactly), but only once the target leaves a box round the middle of the view: small moves do not drag the
//!   whole map. The box the target may wander in ([`FollowSpec::dead_zone`]) is the inner box the camera aims by plus
//!   the most a critically damped spring lags a target that moves at [`FollowSpec::speed_cap`] (twice that speed over
//!   the spring's ω): once settled, a target under the cap never leaves it.
//! - **Lead.** A moving target is not centered but looked ahead of: the box the camera aims by moves ahead of the target
//!   by [`FollowSpec::lead`] (its fitted velocity's reach, capped) and closes on that point as the lead grows, so there
//!   is room where the target is going. The aim still never leaves the inner box round the target, so the dead zone's
//!   promise holds however sharply the lead turns: a critically damped spring's place is a weighted mean of where it
//!   was aimed.
//! - **Zoom to the trail.** The zoom eases (a slower spring on its logarithm) to keep the target and its last
//!   [`FollowSpec::trail_secs`] of fixes in frame: a target that speeds up widens the view, and narrows it again back to
//!   the zoom it was locked on at. The zoom never narrows so far that the target would leave the inner box.
//! - **A far jump** (a fix farther than [`FollowSpec::jump`] px from the last) is met by a fast catch-up: the center's
//!   spring is retargeted on a stiffer one, carrying its value and its velocity, so the view moves continuously and never
//!   cuts.
//! - **The hand wins.** A grab ends the follow in that frame: the camera is handed to the [`MapView`] where it stands,
//!   and the map is the hand's from there (drag, fling, coast); nothing pulls it back toward the target. Let go by key and
//!   the camera glides to a stop on the same spring before the map takes it over. Locking on again starts from the
//!   camera's value and its velocity (a fling in flight is caught, not cut).
//!
//! [`FollowCam`] carries the [`MapView`] it wraps and answers the same calls (`camera`, `step`, `scroll`, `grab`, ...), so
//! a host that drew the map swaps the type and gains the follow. [`plot_view`] gives vulpine-gpui-motion's track plot
//! the camera's projection, so its blips, trails, brackets and tags land on the map's pixels.
//!
//! Pure: no GPUI, no vulpine type. MIT OR Apache-2.0.

use std::collections::VecDeque;

use vulpine_gpui_motion::track_plot::{fitted_velocity, LeadSpec, PlotView};
use vulpine_gpui_motion::{Spring, SpringConfig};

use crate::map_view::{Camera, MapView, ViewBounds, P2};

/// How the camera follows. Lengths are screen px, times seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FollowSpec {
    /// The half size of the box round the view's middle the target stays in, px.
    pub dead_zone: P2,
    /// The fastest target, px a second at the locked zoom, the dead zone holds.
    pub speed_cap: f64,
    /// The center's spring: its period, critically damped.
    pub response: f64,
    /// The catch-up's spring after a jump: its period, critically damped...
    pub catch_up: f64,
    /// ...slowed for a long jump so the view never moves faster than this, px a second.
    pub catch_speed: f64,
    /// A fix farther than this from the last one is a jump, px.
    pub jump: f64,
    /// The trail the zoom keeps in frame, seconds back.
    pub trail_secs: f64,
    /// The room kept round the trail at the frame's edge, px.
    pub margin: f64,
    /// The zoom's spring: its period, critically damped.
    pub zoom_response: f64,
    /// A target still this long is put in the middle.
    pub recentre: f64,
    /// How far ahead of a moving target the center aims.
    pub lead: LeadSpec,
}

impl FollowSpec {
    /// A 150 x 60 px dead zone held for a target under 60 px a second, a 1.2 s center, a 0.45 s catch-up past a 360 px
    /// jump that never moves the view faster than 4000 px a second, four seconds of trail kept 24 px inside the frame
    /// on a 2 s zoom, and a still target centered after 1.5 s.
    pub const DEFAULT: FollowSpec = FollowSpec {
        dead_zone: [150.0, 60.0],
        speed_cap: 60.0,
        response: 1.2,
        catch_up: 0.45,
        catch_speed: 4000.0,
        jump: 360.0,
        trail_secs: 4.0,
        margin: 24.0,
        zoom_response: 2.0,
        recentre: 1.5,
        lead: LeadSpec::DEFAULT,
    };

    /// The most the center's spring lags a target at the speed cap, px: twice the speed over the spring's ω (a
    /// critically damped spring's step response integrates to that), plus one 60 Hz frame's step.
    pub fn lag(&self) -> f64 {
        2.0 * self.speed_cap / omega(self.response) + self.speed_cap / 60.0
    }

    /// The box the camera aims by: the dead zone less the lag, px (never under zero).
    pub fn inner(&self) -> P2 {
        let lag = self.lag();
        [
            (self.dead_zone[0] - lag).max(0.0),
            (self.dead_zone[1] - lag).max(0.0),
        ]
    }
}

impl Default for FollowSpec {
    fn default() -> FollowSpec {
        FollowSpec::DEFAULT
    }
}

/// The track plot's view of `cam`: its world units projected onto the map's pixels.
pub fn plot_view(cam: &Camera) -> PlotView {
    let s = cam.scale();
    PlotView::new(
        s,
        (
            cam.size[0] * 0.5 - cam.centre[0] * s,
            cam.size[1] * 0.5 - cam.centre[1] * s,
        ),
    )
}

/// Whether a target can be at `at` at `t`: numbers, all of them.
fn is_fix(at: P2, t: f64) -> bool {
    t.is_finite() && at.iter().all(|c| c.is_finite())
}

/// A spring's angular frequency for a period.
fn omega(period: f64) -> f64 {
    std::f64::consts::TAU / period.max(1e-3)
}

/// A critically damped spring of angular frequency `w`, at rest within `delta` and under `speed`.
fn critical(w: f64, delta: f64, speed: f64) -> SpringConfig {
    SpringConfig::new(w * w, 2.0 * w).with_rest(delta, speed)
}

/// A spring's value at `t`, exactly its target once at rest.
fn value(s: &Spring, t: f64) -> f64 {
    if s.is_settled(t) {
        s.target()
    } else {
        s.position(t)
    }
}

fn speed(s: &Spring, t: f64) -> f64 {
    if s.is_settled(t) {
        0.0
    } else {
        s.velocity(t)
    }
}

/// Points `s` at `target` from `t` on `config`, carrying its value and velocity (a spring at rest starts from its
/// target, still).
fn aim(s: &mut Spring, target: f64, config: SpringConfig, t: f64) {
    if s.target() == target && s.config() == config {
        return;
    }
    let t = t.max(s.start());
    *s = Spring::new(value(s, t), target, speed(s, t), config, t);
}

/// The chase: the center and zoom springs while the camera follows (or glides to a stop after a let-go).
#[derive(Clone, Debug)]
struct Chase {
    x: Spring,
    y: Spring,
    z: Spring,
    /// Where the center aims, world units.
    goal: P2,
    /// The zoom it was locked on at (the trail only widens it).
    base: f64,
    following: bool,
    /// The catch-up's spring while it meets a jump.
    catching: Option<SpringConfig>,
}

impl Chase {
    fn settled(&self, t: f64) -> bool {
        self.x.is_settled(t) && self.y.is_settled(t) && self.z.is_settled(t)
    }
}

/// A [`MapView`] that can follow a target.
#[derive(Clone, Debug)]
pub struct FollowCam {
    view: MapView,
    spec: FollowSpec,
    chase: Option<Chase>,
    /// The target's fixes, oldest first, world units (the last is where it is).
    fixes: VecDeque<(f64, P2)>,
    /// When the target last moved.
    moved: f64,
    /// When its present run started: at the lock-on, or its last jump.
    run: f64,
}

impl FollowCam {
    pub fn new(view: MapView, spec: FollowSpec) -> FollowCam {
        FollowCam {
            view,
            spec,
            chase: None,
            fixes: VecDeque::new(),
            moved: 0.0,
            run: 0.0,
        }
    }

    /// The map underneath, as the hand left it.
    pub fn map(&self) -> &MapView {
        &self.view
    }

    pub fn spec(&self) -> FollowSpec {
        self.spec
    }

    pub fn limits(&self) -> ViewBounds {
        self.view.limits()
    }

    /// The camera at `t`.
    pub fn camera(&self, t: f64) -> Camera {
        let base = self.view.camera(t);
        match &self.chase {
            Some(c) => Camera::new([value(&c.x, t), value(&c.y, t)], value(&c.z, t), base.size),
            None => base,
        }
    }

    /// The camera's center and zoom velocities at `t` (world units and zoom steps a second).
    fn velocity(&self, t: f64) -> [f64; 3] {
        match &self.chase {
            Some(c) => [speed(&c.x, t), speed(&c.y, t), speed(&c.z, t)],
            None => {
                let h = 1e-5;
                let (a, b) = (self.view.camera(t), self.view.camera(t + h));
                [
                    (b.centre[0] - a.centre[0]) / h,
                    (b.centre[1] - a.centre[1]) / h,
                    (b.zoom - a.zoom) / h,
                ]
            }
        }
    }

    /// Locked on a target.
    pub fn following(&self) -> bool {
        self.chase.as_ref().is_some_and(|c| c.following)
    }

    /// Meeting a far jump on the fast spring.
    pub fn catching_up(&self) -> bool {
        self.chase.as_ref().is_some_and(|c| c.catching.is_some())
    }

    /// How far ahead of the target the camera looks at `t`, px: along its fitted velocity, zero for a still target.
    pub fn lead(&self, t: f64) -> P2 {
        let lead = self.spec.lead;
        if !self.following() || lead.settle() <= 0.0 {
            return [0.0; 2];
        }
        let run = self.fixes.iter().rev().take_while(|f| f.0 >= self.run);
        let v = fitted_velocity(run.copied(), t, lead.window);
        lead.reach(v, self.camera(t).scale())
    }

    /// Where the zoom is heading.
    pub fn zoom_target(&self) -> f64 {
        self.chase
            .as_ref()
            .map_or_else(|| self.view.zoom_target(), |c| c.z.target())
    }

    /// The center springs' config: at rest within a hundredth of a pixel at the closest zoom.
    fn centre_config(&self, w: f64) -> SpringConfig {
        let s = self.view.limits().max_zoom.exp2();
        critical(w, 0.01 / s, 0.1 / s)
    }

    fn zoom_config(&self) -> SpringConfig {
        critical(omega(self.spec.zoom_response), 0.001, 0.01)
    }

    /// The catch-up's spring for a jump of `px`: its period, or slower so the view's speed stays under the cap
    /// (a critically damped spring's top speed is ω x0 / e).
    fn catch_config(&self, px: f64) -> SpringConfig {
        let w = omega(self.spec.catch_up)
            .min(std::f64::consts::E * self.spec.catch_speed / px.max(1e-9));
        self.centre_config(w)
    }

    /// Locks on a target at `at` (world units) at `t`, at `zoom` (none: the zoom the camera has). The springs start from
    /// the camera's value and velocity at `t`, whoever moved it.
    /// A place or a time that is no number changes nothing.
    pub fn follow(&mut self, at: P2, zoom: Option<f64>, t: f64) {
        if !is_fix(at, t) {
            return;
        }
        let cam = self.camera(t);
        let v = self.velocity(t);
        let lim = self.view.limits();
        let base = zoom
            .filter(|z| z.is_finite())
            .unwrap_or(cam.zoom)
            .clamp(lim.min_zoom, lim.max_zoom);
        let px = (at[0] - cam.centre[0]).hypot(at[1] - cam.centre[1]) * cam.scale();
        let catching = (px > self.spec.jump).then(|| self.catch_config(px));
        let cfg = catching.unwrap_or_else(|| self.centre_config(omega(self.spec.response)));
        let zc = self.zoom_config();
        if self.view.dragging() {
            self.view.set(cam);
        }
        self.fixes.clear();
        self.fixes.push_back((t, at));
        self.moved = t;
        self.run = t;
        self.chase = Some(Chase {
            x: Spring::new(cam.centre[0], at[0], v[0], cfg, t),
            y: Spring::new(cam.centre[1], at[1], v[1], cfg, t),
            z: Spring::new(cam.zoom, base, v[2], zc, t),
            goal: at,
            base,
            following: true,
            catching,
        });
        self.aim_zoom(t, true);
    }

    /// Lets the target go at `t`: the camera glides to a stop on its springs, then the map takes it over.
    pub fn let_go(&mut self, t: f64) {
        let cc = self.centre_config(omega(self.spec.response));
        let zc = self.zoom_config();
        let (wc, wz) = (omega(self.spec.response), omega(self.spec.zoom_response));
        let Some(c) = self.chase.as_mut().filter(|c| c.following) else {
            return;
        };
        c.following = false;
        c.catching = None;
        // a critically damped spring aimed at x + v / ω glides there with its speed falling as e^(-ω t)
        for (s, w, cfg) in [(&mut c.x, wc, cc), (&mut c.y, wc, cc), (&mut c.z, wz, zc)] {
            let to = value(s, t) + speed(s, t) / w;
            aim(s, to, cfg, t);
        }
    }

    /// The last fix.
    fn last(&self) -> Option<P2> {
        self.fixes.back().map(|f| f.1)
    }

    /// The target is at `at` (world units) at `t`. A fix that is no number is dropped.
    pub fn fix(&mut self, at: P2, t: f64) {
        if !is_fix(at, t) {
            return;
        }
        let prev = self.last();
        if prev != Some(at) {
            self.moved = t;
            self.fixes.push_back((t, at));
        }
        let keep = t - self.spec.trail_secs;
        while self.fixes.len() > 1 && self.fixes.front().is_some_and(|f| f.0 < keep) {
            self.fixes.pop_front();
        }
        if !self.following() {
            return;
        }
        let s = self.camera(t).scale();
        if let Some(p) = prev {
            let px = (at[0] - p[0]).hypot(at[1] - p[1]) * s;
            if px > self.spec.jump {
                self.run = t;
                let cam = self.camera(t);
                let far = (at[0] - cam.centre[0]).hypot(at[1] - cam.centre[1]) * s;
                let cfg = self.catch_config(far);
                if let Some(c) = self.chase.as_mut() {
                    c.catching = Some(cfg);
                }
            }
        }
        self.aim_centre(t);
        self.aim_zoom(t, false);
    }

    /// Aims the center: at the target while catching up, else only as far as keeps the point it leads to in a box that
    /// closes as the lead grows, and the target inside the inner box.
    fn aim_centre(&mut self, t: f64) {
        let Some(at) = self.last() else {
            return;
        };
        let cam = self.camera(t);
        let s = cam.scale();
        let inner = self.spec.inner();
        let normal = self.centre_config(omega(self.spec.response));
        let recentre = t - self.moved >= self.spec.recentre;
        let lead = self.lead(t);
        let slack = 1.0 - (lead[0].hypot(lead[1]) / self.spec.lead.max.max(1e-9) * 2.0).min(1.0);
        let Some(c) = self.chase.as_mut().filter(|c| c.following) else {
            return;
        };
        // a catch-up ends once the view has the target inside the inner box
        if c.catching.is_some() && (0..2).all(|i| ((at[i] - cam.centre[i]) * s).abs() <= inner[i]) {
            c.catching = None;
        }
        let (goal, cfg) = match c.catching {
            Some(cfg) => (at, cfg),
            None if recentre => (at, normal),
            None => {
                let mut g = c.goal;
                for (((g, at), inner), lead) in g.iter_mut().zip(at).zip(inner).zip(lead) {
                    let (ahead, half) = (at + lead / s, inner * slack / s);
                    *g = g
                        .clamp(ahead - half, ahead + half)
                        .clamp(at - inner / s, at + inner / s);
                }
                (g, normal)
            }
        };
        c.goal = goal;
        aim(&mut c.x, goal[0], cfg, t);
        aim(&mut c.y, goal[1], cfg, t);
    }

    /// Aims the zoom: the locked-on zoom, widened to keep the trail in frame round the center's goal; it narrows only as
    /// far as keeps the target inside the inner box (`free`: a lock-on or the hand's own zoom, no such guard).
    fn aim_zoom(&mut self, t: f64, free: bool) {
        let Some(at) = self.last() else {
            return;
        };
        let cam = self.camera(t);
        let lim = self.view.limits();
        let inner = self.spec.inner();
        let half = [
            (cam.size[0] * 0.5 - self.spec.margin).max(1.0),
            (cam.size[1] * 0.5 - self.spec.margin).max(1.0),
        ];
        let zc = self.zoom_config();
        let keep = t - self.spec.trail_secs;
        let Some(c) = self.chase.as_mut().filter(|c| c.following) else {
            return;
        };
        let mut fit = f64::INFINITY;
        for (when, p) in &self.fixes {
            if *when < keep && *p != at {
                continue;
            }
            for ((p, g), half) in p.iter().zip(c.goal).zip(half) {
                let d = (p - g).abs();
                if d > 1e-12 {
                    fit = fit.min(half / d);
                }
            }
        }
        let mut goal = c.base.min(fit.log2()).clamp(lim.min_zoom, lim.max_zoom);
        let now = c.z.target();
        if !free && goal > now {
            // narrowing scales the target's offset from the middle by 2^dz: never past the inner box
            let mut guard = f64::INFINITY;
            for ((at, mid), inner) in at.iter().zip(cam.centre).zip(inner) {
                let off = ((at - mid) * cam.scale()).abs();
                if off > 1e-9 {
                    guard = guard.min(cam.zoom + (inner / off).log2());
                }
            }
            goal = goal.min(guard.max(now));
        }
        if (goal - now).abs() > 1e-4 || (free && goal != now) {
            aim(&mut c.z, goal, zc, t);
        }
    }

    /// Folds what has settled by `t` in: a still target is centered, the zoom follows the trail as it ages, and a
    /// let-go camera that has stopped is handed to the map.
    pub fn step(&mut self, t: f64) {
        match self.chase.as_ref().map(|c| (c.following, c.settled(t))) {
            Some((true, _)) => {
                self.aim_centre(t);
                self.aim_zoom(t, false);
            }
            Some((false, true)) => {
                let cam = self.camera(t);
                self.chase = None;
                self.view.set(cam);
            }
            _ => {}
        }
        self.view.step(t);
    }

    /// How long after the target last moved the camera may still move on its own. A wait without end brings nothing.
    fn wait(&self) -> f64 {
        let s = &self.spec;
        [s.trail_secs, s.recentre, s.lead.settle()]
            .into_iter()
            .filter(|secs| secs.is_finite())
            .fold(0.0, f64::max)
    }

    /// The camera still moves at `t`, or will on its own (a still target centered, the trail aging out of the zoom).
    pub fn needs_frame(&self, t: f64) -> bool {
        match &self.chase {
            Some(c) => !c.settled(t) || (c.following && t - self.moved < self.wait()),
            None => self.view.needs_frame(t),
        }
    }

    /// Nothing moves and no hand holds the map.
    pub fn at_rest(&self, t: f64) -> bool {
        !self.dragging() && !self.needs_frame(t)
    }

    pub fn dragging(&self) -> bool {
        self.view.dragging()
    }

    /// Hands a chase's camera to the map where it stands at `t`.
    fn hand_over(&mut self, t: f64) {
        if self.chase.is_some() {
            let cam = self.camera(t);
            self.chase = None;
            self.view.set(cam);
        }
    }

    /// Zooms by `steps` about `at`: while following, about the target (the follow's own zoom moves).
    pub fn scroll(&mut self, at: P2, steps: f64, t: f64) {
        if !steps.is_finite() {
            return;
        }
        if self.following() {
            let lim = self.view.limits();
            if let Some(c) = self.chase.as_mut() {
                c.base = (c.z.target() + steps).clamp(lim.min_zoom, lim.max_zoom);
            }
            self.aim_zoom(t, true);
            return;
        }
        self.hand_over(t);
        self.view.scroll(at, steps, t);
    }

    /// A double-click: one zoom step in.
    pub fn step_in(&mut self, at: P2, t: f64) {
        self.scroll(at, 1.0, t);
    }

    /// The hand takes the map at `at`: the follow ends in this frame, the camera stays where it is.
    pub fn grab(&mut self, at: P2, t: f64) {
        self.hand_over(t);
        self.view.grab(at, t);
    }

    pub fn drag_to(&mut self, at: P2, t: f64) {
        self.view.drag_to(at, t);
    }

    pub fn release(&mut self, t: f64) -> bool {
        self.view.release(t)
    }

    /// The map's box changed size: the world point at its middle stays at its middle, and a follow goes on. The size it
    /// has already changes nothing.
    pub fn resize(&mut self, size: P2, t: f64) {
        self.view.resize(size, t);
    }

    /// Jumps to `camera`, the follow and every motion dropped.
    pub fn set(&mut self, camera: Camera) {
        self.chase = None;
        self.view.set(camera);
    }
}

#[cfg(test)]
#[path = "follow_cam_tests.rs"]
mod tests;

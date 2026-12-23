//! A path replay: the steps of one run (a turn's legs) lit one after another in a single 900 ms pass, the current step
//! at full strength, the ones before it kept, the ones after it faded to the lowest alpha at which their words still
//! read. After strata-arch (MIT OR Apache-2.0, Copyright (c) 2026 Strata contributors; crates/arch-view/src/playback.rs's
//! roles and context opacity, reveal.rs's one-shot pass driven by the animation clock's progress, tests/context_fade.rs's
//! measured floor; its notice is LICENSE-strata-arch), re-derived; no layout, git or parsing code.
//!
//! - [`fade_floor`]: the lowest alpha at which `ink` over `ground` still stands a contrast ratio (strata measured its
//!   old 0.25 fade at about 2.1:1 and settled on 0.68 for 4.5:1; this finds the floor for any pair, binary search over
//!   the kit's WCAG contrast);
//! - [`ReplayRole`]: context, path or current; [`roles_at`] gives every step's role at a progress 0..1;
//! - [`Replay`]: a one-shot pass over `steps` that runs [`REPLAY`] from [`Replay::play`] and then rests with the whole
//!   path lit. [`Replay::step`] says through [`Underway`] whether it still moves; stopped or done, it asks no frame.
//!   Under Reduce Motion a pass lands at once.
//!
//! Library-shaped: colors and counts in; no vulpine type. Time is the page's [`StepClock`], so a stall between two
//! draws moves a pass one capped step.

use std::time::Duration;

use gpui::Rgba;

use super::settle::{progress, StepClock, Underway};
use vulpine_gpui_components::theme::contrast;

/// One pass (strata's REVEAL_DURATION_MS).
pub const REPLAY: Duration = Duration::from_millis(900);
/// Body text's contrast ratio (WCAG AA).
pub const TEXT_RATIO: f64 = 4.5;

fn blend(ink: Rgba, ground: Rgba, a: f32) -> Rgba {
    let m = |i: f32, g: f32| g + (i - g) * a;
    Rgba {
        r: m(ink.r, ground.r),
        g: m(ink.g, ground.g),
        b: m(ink.b, ground.b),
        a: 1.0,
    }
}

/// The lowest alpha (to a thousandth, rounded up) at which `ink` drawn over `ground` still stands `ratio`; 1 when
/// even full ink does not (nothing can be faded).
pub fn fade_floor(ink: Rgba, ground: Rgba, ratio: f64) -> f32 {
    let stands = |a: f32| contrast(blend(ink, ground, a), ground) >= ratio;
    if !stands(1.0) {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for _ in 0..30 {
        let mid = (lo + hi) / 2.0;
        if stands(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let up = (hi * 1000.0).ceil() / 1000.0;
    if stands(up) {
        up
    } else {
        hi
    }
}

/// The contrast `ink` at alpha `a` over `ground` stands.
pub fn faded_contrast(ink: Rgba, ground: Rgba, a: f32) -> f64 {
    contrast(blend(ink, ground, a), ground)
}

/// A step's part in a replay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReplayRole {
    /// Not reached yet: faded to the floor.
    Context,
    /// Passed, or the whole path at rest: full strength.
    Path,
    /// Lit now.
    Current,
}

impl ReplayRole {
    /// The alpha a step in this role is drawn at, `floor` for context.
    pub fn alpha(self, floor: f32) -> f32 {
        match self {
            ReplayRole::Context => floor,
            ReplayRole::Path | ReplayRole::Current => 1.0,
        }
    }
}

/// Every step's role at `progress` (0..1) through a pass over `steps`: the current one is `floor(progress * steps)`,
/// those before it path, those after it context; at 1 every step is path.
pub fn roles_at(steps: usize, progress: f32) -> Vec<ReplayRole> {
    if progress >= 1.0 || !progress.is_finite() {
        return vec![ReplayRole::Path; steps];
    }
    let current = ((progress.max(0.0) * steps as f32) as usize).min(steps.saturating_sub(1));
    (0..steps)
        .map(|i| match i.cmp(&current) {
            std::cmp::Ordering::Less => ReplayRole::Path,
            std::cmp::Ordering::Equal => ReplayRole::Current,
            std::cmp::Ordering::Greater => ReplayRole::Context,
        })
        .collect()
}

/// A one-shot pass over `steps`.
#[derive(Clone, Debug, PartialEq)]
pub struct Replay {
    pub steps: usize,
    since: Option<Duration>,
    reduce: bool,
}

impl Replay {
    /// Stopped: the whole path lit, no frames.
    pub fn new(steps: usize) -> Replay {
        Replay {
            steps,
            since: None,
            reduce: false,
        }
    }

    /// Under Reduce Motion a pass lands at once.
    pub fn reduced(mut self, reduce: bool) -> Replay {
        self.reduce = reduce;
        self
    }

    /// Starts a pass at the `clock`'s moment (again from the first step if one runs).
    pub fn play(&mut self, clock: &StepClock) {
        self.since = (!self.reduce).then_some(clock.now());
    }

    /// How far the pass is at the `clock`'s moment (1 when stopped or done).
    pub fn progress(&self, clock: &StepClock) -> f32 {
        progress(self.since, clock.now(), REPLAY, self.reduce)
    }

    /// Every step's role at the `clock`'s moment, and whether the pass still runs; a finished pass stops (asks nothing
    /// again).
    pub fn step(&mut self, clock: &StepClock) -> Underway<Vec<ReplayRole>> {
        let p = self.progress(clock);
        if p >= 1.0 {
            self.since = None;
            return Underway::rest(roles_at(self.steps, 1.0));
        }
        Underway {
            now: roles_at(self.steps, p),
            moving: true,
        }
    }

    pub fn running(&self) -> bool {
        self.since.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use vulpine_gpui_components::theme::rgb;

    /// A clock pinned at `ms` of chart time.
    fn at(ms: u64) -> StepClock {
        let mut clock = StepClock::new();
        clock.pin(Duration::from_millis(ms));
        clock
    }

    /// The fixture: light words on the dark card.
    fn pair() -> (Rgba, Rgba) {
        (rgb(0xe8eaee), rgb(0x161a21))
    }

    #[test]
    fn a_quarter_fade_fails_body_text_and_the_floor_passes() {
        let (ink, ground) = pair();
        assert!(
            faded_contrast(ink, ground, 0.25) < TEXT_RATIO,
            "strata's old 0.25 fade"
        );
        assert!(
            faded_contrast(ink, ground, 0.68) >= TEXT_RATIO,
            "strata's 0.68"
        );
        let floor = fade_floor(ink, ground, TEXT_RATIO);
        assert!(floor > 0.25 && floor <= 0.68, "{floor}");
        assert!(faded_contrast(ink, ground, floor) >= TEXT_RATIO);
        assert!(
            faded_contrast(ink, ground, floor - 0.002) < TEXT_RATIO,
            "the lowest"
        );
        // Ink that cannot stand the ratio at all is not faded.
        assert_eq!(fade_floor(rgb(0x20242b), ground, TEXT_RATIO), 1.0);
    }

    #[test]
    fn roles_walk_the_path_and_rest_whole() {
        use ReplayRole::*;
        assert_eq!(
            roles_at(6, 0.0),
            vec![Current, Context, Context, Context, Context, Context]
        );
        assert_eq!(
            roles_at(6, 0.55),
            vec![Path, Path, Path, Current, Context, Context]
        );
        assert_eq!(
            roles_at(6, 0.999),
            vec![Path, Path, Path, Path, Path, Current]
        );
        assert_eq!(roles_at(6, 1.0), vec![Path; 6]);
        assert!(roles_at(0, 0.5).is_empty());
        assert_eq!(Context.alpha(0.6), 0.6);
        assert_eq!(Current.alpha(0.6), 1.0);
    }

    #[test]
    fn a_pass_runs_its_900_ms_once_then_asks_nothing() {
        let mut r = Replay::new(6);
        assert!(!r.step(&at(0)).moving, "stopped: no frames");
        r.play(&at(0));
        let mid = r.step(&at(450));
        assert!(mid.moving);
        assert_eq!(mid.now[3], ReplayRole::Current);
        let done = r.step(&at(900));
        assert!(!done.moving);
        assert_eq!(done.now, vec![ReplayRole::Path; 6]);
        assert!(!r.running(), "one-shot: it stopped");
        assert!(!r.step(&at(1_800)).moving);
        let mut reduced = Replay::new(6).reduced(true);
        reduced.play(&at(0));
        assert!(!reduced.step(&at(0)).moving, "Reduce Motion lands at once");
    }

    /// A 300 ms stall between two draws moves the pass one capped step
    /// ([`super::super::settle::STEP_CAP_MS`]): the first step is still lit, not the third.
    #[test]
    fn a_300_ms_stall_moves_the_pass_one_capped_step() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut clock = StepClock::new();
        let mut r = Replay::new(6);
        clock.tick(ms(0));
        r.play(&clock);
        clock.tick(ms(16));
        r.step(&clock);
        clock.tick(ms(316));
        let after = r.step(&clock);
        assert!(after.moving);
        assert_eq!(after.now[0], ReplayRole::Current, "{:?}", after.now);
        let share = r.progress(&clock);
        assert!(
            (share - 66.0 / 900.0).abs() < 1e-3,
            "after the stall the pass is {share} through (one capped step: {})",
            66.0 / 900.0
        );
    }
}

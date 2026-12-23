//! Boot: a dormant screen waking. The tube warms from a dot to a line to the whole glass, a faint layout grid draws
//! itself, and then each part of the page powers up on its own schedule: its outline traces round its edge behind a
//! bright head, it ignites with a flash, its fill comes up and its contents type in while its light flickers and
//! steadies. Some parts are quick, some slow, and a few fail a try or two before they catch. When the last part is on,
//! one bright band sweeps down the glass and the page is live.
//!
//! - [`PartSpec`]: one part's character (when it starts, how fast it runs, how many tries fail); a host names its
//!   parts' characters or takes [`PartSpec::staggered`].
//! - [`Boot::part`] and [`Boot::tube`]: pure functions of the time since the boot began (seconds), so a capture
//!   scrubs it and a replay is the same boot.
//! - [`Boot::done_at`] and [`Boot::needs_frame`]: after the sweep every part reads exactly on (outline, fill, glow
//!   and contents at 1) and the boot asks for no frame.
//!
//! Plain numbers, no toolkit and no colors. An original design: no layout, glyph or asset of any film.

use crate::easing::smoothstep;
use crate::shatter::hash01;

/// The tube's warm-up (dot, line, glass), in seconds.
pub const WARM_SECS: f32 = 0.7;
/// When the first part may start, in seconds.
pub const PARTS_FROM: f32 = 1.0;
/// One outline trace at rate 1, in seconds.
pub const TRACE_SECS: f32 = 0.5;
/// A failed try: the trace that dies, then the dark before the next, at rate 1.
pub const FAIL_SECS: f32 = 0.22;
const DARK_SECS: f32 = 0.14;
/// The ignition flash's fall, in seconds.
pub const FLASH_SECS: f32 = 0.28;
/// The fill's rise after ignition, in seconds.
pub const FILL_SECS: f32 = 0.4;
/// The contents typing in at rate 1, in seconds.
pub const CONTENT_SECS: f32 = 0.9;
/// How long the light flickers after ignition, in seconds.
pub const FLICKER_SECS: f32 = 0.7;
/// The closing sweep down the glass, in seconds.
pub const SWEEP_SECS: f32 = 0.55;
/// The flicker's frame rate: a flicker holds for 1/30 s, as an old tube's does.
const FLICKER_HZ: f32 = 30.0;

/// One part's character.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartSpec {
    /// When it starts, in seconds after [`PARTS_FROM`].
    pub delay: f32,
    /// How fast its trace and contents run (1 is the base; 2 is twice as fast).
    pub rate: f32,
    /// How many tries fail before it catches.
    pub stutter: u8,
}

impl PartSpec {
    /// Part `i` of `n`, spread over about `span` seconds in order with a hashed lean, a hashed rate between 0.6 and
    /// 2, and about one part in six failing once (one in fifteen twice).
    pub fn staggered(i: usize, n: usize, span: f32, seed: u32) -> PartSpec {
        let (i32_, n) = (i as u32, n.max(1) as f32);
        let lean = hash01(i32_, seed) - 0.5;
        let roll = hash01(i32_, seed ^ 0xa511_e9b3);
        PartSpec {
            delay: (i as f32 / n * span + lean * span / n * 1.6).max(0.0),
            rate: 0.6 + 1.4 * hash01(i32_, seed ^ 0x27d4_eb2f),
            stutter: if roll < 0.065 {
                2
            } else if roll < 0.17 {
                1
            } else {
                0
            },
        }
    }

    fn rate(&self) -> f32 {
        if self.rate.is_finite() {
            self.rate.max(0.05)
        } else {
            1.0
        }
    }

    /// Seconds from this part's start to its ignition.
    fn ignite_after(&self) -> f32 {
        f32::from(self.stutter) * (FAIL_SECS + DARK_SECS) / self.rate() + TRACE_SECS / self.rate()
    }

    /// Seconds from this part's start until it is steady.
    fn steady_after(&self) -> f32 {
        self.ignite_after()
            + FILL_SECS
                .max(CONTENT_SECS / self.rate())
                .max(FLICKER_SECS)
                .max(FLASH_SECS)
    }
}

/// One part at a moment of the boot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartFrame {
    /// How much of the outline is drawn, round from its top-left corner (0 to 1).
    pub outline: f32,
    /// Where the tracing head is along the outline while it traces (0 to 1), else none.
    pub head: Option<f32>,
    /// The part's light: 0 dark, 1 steady, above 1 during the ignition flash.
    pub glow: f32,
    /// The fill's opacity (0 to 1).
    pub fill: f32,
    /// How much of the contents has typed in (0 to 1).
    pub content: f32,
}

impl PartFrame {
    /// Dark: not started.
    pub const OFF: PartFrame = PartFrame {
        outline: 0.0,
        head: None,
        glow: 0.0,
        fill: 0.0,
        content: 0.0,
    };
    /// Steady: on.
    pub const ON: PartFrame = PartFrame {
        outline: 1.0,
        head: None,
        glow: 1.0,
        fill: 1.0,
        content: 1.0,
    };
}

/// The glass at a moment of the boot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Warmup {
    /// The picture's open width and height, shares of the glass: a dot, then a line, then the whole glass.
    pub open: (f32, f32),
    /// The warm-up's brightness over the open picture (a flare as the line opens, settling to 0).
    pub flare: f32,
    /// How much of the layout grid is drawn (0 to 1); it fades as the parts take over.
    pub grid: f32,
    /// The closing band's height down the glass (0 to 1) while it sweeps.
    pub sweep: Option<f32>,
}

/// A page's boot: the parts' characters and a seed for the flicker.
#[derive(Clone, Debug, PartialEq)]
pub struct Boot {
    parts: Vec<PartSpec>,
    seed: u32,
}

impl Boot {
    pub fn new(parts: Vec<PartSpec>, seed: u32) -> Boot {
        Boot { parts, seed }
    }

    /// `n` parts on [`PartSpec::staggered`] over `span` seconds.
    pub fn staggered(n: usize, span: f32, seed: u32) -> Boot {
        Boot::new(
            (0..n)
                .map(|i| PartSpec::staggered(i, n, span, seed))
                .collect(),
            seed,
        )
    }

    pub fn parts(&self) -> &[PartSpec] {
        &self.parts
    }

    /// When the last part is steady, in seconds.
    pub fn parts_done_at(&self) -> f32 {
        self.parts
            .iter()
            .map(|p| PARTS_FROM + p.delay.max(0.0) + p.steady_after())
            .fold(PARTS_FROM, f32::max)
    }

    /// When the boot ends (the sweep is down), in seconds.
    pub fn done_at(&self) -> f32 {
        self.parts_done_at() + SWEEP_SECS
    }

    /// Whether a later frame differs.
    pub fn needs_frame(&self, t: f32) -> bool {
        t < self.done_at()
    }

    /// Part `i` at `t` seconds into the boot (a part the boot does not name is on).
    pub fn part(&self, i: usize, t: f32) -> PartFrame {
        let Some(spec) = self.parts.get(i) else {
            return PartFrame::ON;
        };
        if !t.is_finite() || t >= self.done_at() {
            return PartFrame::ON;
        }
        let rate = spec.rate();
        let local = t - PARTS_FROM - spec.delay.max(0.0);
        if local < 0.0 {
            return PartFrame::OFF;
        }
        // The failed tries: a trace that dies partway, then dark.
        let try_secs = (FAIL_SECS + DARK_SECS) / rate;
        let failed = f32::from(spec.stutter) * try_secs;
        if local < failed {
            let k = (local / try_secs).floor();
            let into = local - k * try_secs;
            let reach = 0.25 + 0.4 * hash01(i as u32 * 7 + k as u32, self.seed);
            let fail = FAIL_SECS / rate;
            if into < fail {
                let drawn = reach * into / fail;
                let sputter = 0.35 + 0.5 * self.flicker(i, t);
                return PartFrame {
                    outline: drawn,
                    head: Some(drawn),
                    glow: sputter,
                    ..PartFrame::OFF
                };
            }
            return PartFrame::OFF;
        }
        let local = local - failed;
        let trace = TRACE_SECS / rate;
        if local < trace {
            let u = local / trace;
            let drawn = u * u * (3.0 - 2.0 * u) * 0.15 + u * 0.85;
            return PartFrame {
                outline: drawn,
                head: Some(drawn),
                glow: 0.55 + 0.3 * self.flicker(i, t),
                ..PartFrame::OFF
            };
        }
        let lit = local - trace;
        let flash = 1.0 + 0.9 * (1.0 - (lit / FLASH_SECS).min(1.0)).powi(2);
        let calm = 1.0 - smoothstep(0.0, FLICKER_SECS, lit);
        let flicker = 1.0 - calm * 0.55 * self.flicker(i, t);
        PartFrame {
            outline: 1.0,
            head: None,
            glow: flash * flicker,
            fill: smoothstep(0.0, FILL_SECS, lit),
            content: (lit * rate / CONTENT_SECS).min(1.0),
        }
    }

    /// The glass at `t` seconds into the boot.
    pub fn tube(&self, t: f32) -> Warmup {
        let t = if t.is_finite() { t.max(0.0) } else { 1e9 };
        // A dot, a line opening across, then the line opening down.
        let across = smoothstep(0.05, 0.35, t);
        let down = smoothstep(0.35, WARM_SECS, t);
        let open = (0.004 + 0.996 * across, 0.003 + 0.997 * down * down);
        let flare = smoothstep(0.0, 0.3, t) * (1.0 - smoothstep(0.4, 1.1, t));
        let grid_in = smoothstep(0.55, 1.4, t);
        let grid_out = 1.0 - smoothstep(self.parts_done_at() - 0.8, self.parts_done_at(), t);
        let sweep_t = t - self.parts_done_at();
        let sweep = (0.0..SWEEP_SECS)
            .contains(&sweep_t)
            .then(|| smoothstep(0.0, 1.0, sweep_t / SWEEP_SECS));
        Warmup {
            open,
            flare,
            grid: grid_in * grid_out,
            sweep,
        }
    }

    /// A 0..1 flicker for part `i`, held for 1/30 s, from the seed.
    fn flicker(&self, i: usize, t: f32) -> f32 {
        let frame = (t * FLICKER_HZ).floor().max(0.0) as u32;
        let v = hash01(
            frame.wrapping_mul(31).wrapping_add(i as u32),
            self.seed ^ 0x68e3_1da4,
        );
        // Mostly steady, now and then a deep drop.
        if v > 0.82 {
            1.0
        } else {
            v * 0.35
        }
    }
}

#[cfg(test)]
#[path = "boot_tests.rs"]
mod tests;

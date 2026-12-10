//! A quality ladder and the low-power rule for a surface3d scene.
//!
//! - **The ladder** ([`Rung`], [`Governor`]): a scene declares its rungs from the richest to the cheapest, each with a
//!   GPU budget in ms a frame. On `Auto` the governor reads the GPU's own time for each frame
//!   ([`vulpine_gpui_surface::gpu_timer::GpuTimer`], timestamp
//!   queries: spans of the frame's passes, resolved by the next frame) and steps down a rung after [`OVER_FRAMES`]
//!   frames in a row over the rung's budget; it steps back up after [`UNDER_FRAMES`] frames in a row under
//!   [`UP_SHARE`] of it.
//!   A fixed choice holds its rung whatever the GPU says. The rung in use is kept between bursts, so a scene that rests
//!   between sentences does not climb the ladder again each time.
//! - **The low-power rule** ([`Power`], [`rule`]): read from the machine ([`read_power`]: on battery, Low Power Mode,
//!   the thermal state) when a burst starts and once a second while it draws, never at rest. On battery or at a fair
//!   thermal state the rung drops one; Low Power Mode or a serious thermal state hold the cheapest rung; a critical
//!   thermal state, or Low Power Mode on a serious thermal state, stops the scene (it keeps its last picture and draws
//!   nothing). The rule caps the user's choice too: it only ever lowers it.
//! - **Render scale**: a rung may draw fewer pixels ([`Rung::render_scale`], 1.0 / 1.5 / 2.0 per axis) and have them
//!   upscaled to the drawable by AMD's FSR1 ([`super::upscale`]); a scene lists those rungs before the ones that drop
//!   content, so the ladder drops pixels first. A new scale is drawn only once it has held for
//!   [`super::upscale::SETTLE_FRAMES`] frames, and a frame drawn at a rung the verdict has since left is not counted.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

/// Frames in a row over the rung's budget before the ladder steps down.
pub const OVER_FRAMES: u32 = 6;
/// Frames in a row under [`UP_SHARE`] of the rung's budget before the ladder steps up again (about 2 s at 60 fps).
pub const UNDER_FRAMES: u32 = 120;
/// The share of its budget a rung must stay under to climb: a rung up costs about twice as much.
pub const UP_SHARE: f32 = 0.35;
/// How often the power state is read again while a scene draws, seconds.
pub const POWER_EVERY_S: f64 = 1.0;

/// One rung of a scene's ladder: its word (what the control shows), its GPU budget, ms a frame, and the share of the
/// drawable's pixels it draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rung {
    pub word: &'static str,
    pub budget_ms: f32,
    /// The drawable's side over the drawn picture's, per axis: 1.0 draws every pixel; 1.5 and 2.0 draw a smaller
    /// picture that [`super::upscale`] brings up to the drawable through FSR1 (EASU, then RCAS).
    pub render_scale: f32,
}

impl Rung {
    /// A rung that draws every pixel.
    pub const fn new(word: &'static str, budget_ms: f32) -> Rung {
        Rung {
            word,
            budget_ms,
            render_scale: 1.0,
        }
    }

    /// The same rung drawn at `render_scale` (per axis) and upscaled.
    pub const fn at_scale(self, render_scale: f32) -> Rung {
        Rung {
            render_scale,
            ..self
        }
    }
}

/// What the person picked: the governor's choice, or one rung held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choice {
    #[default]
    Auto,
    Fixed(usize),
}

impl Choice {
    /// `auto`, or a rung's word.
    pub fn parse(word: &str, rungs: &[Rung]) -> Option<Choice> {
        if word == "auto" {
            return Some(Choice::Auto);
        }
        rungs.iter().position(|r| r.word == word).map(Choice::Fixed)
    }

    pub fn word(self, rungs: &[Rung]) -> &'static str {
        match self {
            Choice::Auto => "auto",
            Choice::Fixed(i) => rungs.get(i).map_or("auto", |r| r.word),
        }
    }

    /// The next choice in the control's cycle: auto, then each rung from the richest, then auto again.
    pub fn next(self, rungs: &[Rung]) -> Choice {
        match self {
            Choice::Auto if !rungs.is_empty() => Choice::Fixed(0),
            Choice::Fixed(i) if i + 1 < rungs.len() => Choice::Fixed(i + 1),
            _ => Choice::Auto,
        }
    }
}

/// The machine's thermal state (NSProcessInfo's `thermalState`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Thermal {
    #[default]
    Nominal,
    Fair,
    Serious,
    Critical,
}

impl Thermal {
    pub fn word(self) -> &'static str {
        match self {
            Thermal::Nominal => "nominal",
            Thermal::Fair => "fair",
            Thermal::Serious => "serious",
            Thermal::Critical => "critical",
        }
    }

    fn from_raw(raw: isize) -> Thermal {
        match raw {
            1 => Thermal::Fair,
            2 => Thermal::Serious,
            n if n >= 3 => Thermal::Critical,
            _ => Thermal::Nominal,
        }
    }
}

/// What the low-power rule reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Power {
    pub on_battery: bool,
    pub low_power_mode: bool,
    pub thermal: Thermal,
}

impl Power {
    /// `ac`, `battery`, `lpm` (Low Power Mode on battery) or `thermal-<state>`, joined by `+`
    /// (`battery+thermal-fair`): the fox window's `--power` override, for the tests and the receipt.
    pub fn parse(words: &str) -> Option<Power> {
        let mut power = Power::default();
        for word in words.split('+') {
            match word {
                "ac" => {}
                "battery" => power.on_battery = true,
                "lpm" => {
                    power.on_battery = true;
                    power.low_power_mode = true;
                }
                "thermal-nominal" => power.thermal = Thermal::Nominal,
                "thermal-fair" => power.thermal = Thermal::Fair,
                "thermal-serious" => power.thermal = Thermal::Serious,
                "thermal-critical" => power.thermal = Thermal::Critical,
                _ => return None,
            }
        }
        Some(power)
    }

    /// The words the control's status shows: what lowered the rung, or nothing.
    pub fn words(self) -> String {
        let mut out = Vec::new();
        if self.low_power_mode {
            out.push("Low Power Mode".to_string());
        } else if self.on_battery {
            out.push("battery".to_string());
        }
        if self.thermal != Thermal::Nominal {
            out.push(format!("thermal {}", self.thermal.word()));
        }
        out.join(", ")
    }
}

/// Why a scene stopped (it keeps its last picture and draws nothing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    ThermalCritical,
    LowPowerHot,
}

impl Stop {
    pub fn words(self) -> &'static str {
        match self {
            Stop::ThermalCritical => "stopped: the Mac is too hot",
            Stop::LowPowerHot => "stopped: Low Power Mode and the Mac is hot",
        }
    }

    fn code(self) -> u8 {
        match self {
            Stop::ThermalCritical => 1,
            Stop::LowPowerHot => 2,
        }
    }

    fn from_code(code: u8) -> Option<Stop> {
        match code {
            1 => Some(Stop::ThermalCritical),
            2 => Some(Stop::LowPowerHot),
            _ => None,
        }
    }
}

/// The low-power rule's answer for a power state: how many rungs to drop, whether to hold the cheapest, or stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerCap {
    Drop(usize),
    Cheapest,
    Stop(Stop),
}

/// The low-power rule.
///
/// | power | the rung |
/// |---|---|
/// | on AC, nominal | as chosen |
/// | on battery, or thermal fair | one down (both: two down) |
/// | Low Power Mode, or thermal serious | the cheapest |
/// | Low Power Mode and thermal serious, or thermal critical | stopped |
pub fn rule(power: Power) -> PowerCap {
    if power.thermal == Thermal::Critical {
        return PowerCap::Stop(Stop::ThermalCritical);
    }
    if power.low_power_mode && power.thermal >= Thermal::Serious {
        return PowerCap::Stop(Stop::LowPowerHot);
    }
    if power.low_power_mode || power.thermal >= Thermal::Serious {
        return PowerCap::Cheapest;
    }
    PowerCap::Drop(usize::from(power.on_battery) + usize::from(power.thermal == Thermal::Fair))
}

/// What the scene does now: draw at a rung, or stay stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Run(usize),
    Stopped(Stop),
}

/// The ladder's governor: the person's choice, the GPU's time, the low-power rule.
#[derive(Clone, Debug)]
pub struct Governor {
    rungs: &'static [Rung],
    choice: Choice,
    /// Where `Auto` stands (kept between bursts).
    auto_at: usize,
    power: Power,
    over: u32,
    under: u32,
    /// Steps the ladder took on its own (down, up).
    pub steps: (u64, u64),
}

impl Governor {
    /// `rungs` from the richest to the cheapest (at least one); `Auto` starts at the richest.
    pub fn new(rungs: &'static [Rung], choice: Choice) -> Governor {
        assert!(!rungs.is_empty(), "a ladder has at least one rung");
        Governor {
            rungs,
            choice,
            auto_at: 0,
            power: Power::default(),
            over: 0,
            under: 0,
            steps: (0, 0),
        }
    }

    pub fn rungs(&self) -> &'static [Rung] {
        self.rungs
    }

    pub fn choice(&self) -> Choice {
        self.choice
    }

    pub fn power(&self) -> Power {
        self.power
    }

    pub fn set_choice(&mut self, choice: Choice) {
        self.choice = match choice {
            Choice::Fixed(i) => Choice::Fixed(i.min(self.rungs.len() - 1)),
            Choice::Auto => Choice::Auto,
        };
        self.over = 0;
        self.under = 0;
    }

    pub fn set_power(&mut self, power: Power) {
        self.power = power;
    }

    fn cheapest(&self) -> usize {
        self.rungs.len() - 1
    }

    /// The rung the person's choice (or the governor's) asks for, before the low-power rule.
    pub fn wanted(&self) -> usize {
        match self.choice {
            Choice::Auto => self.auto_at,
            Choice::Fixed(i) => i,
        }
    }

    /// What the scene does now.
    pub fn verdict(&self) -> Verdict {
        let wanted = self.wanted();
        match rule(self.power) {
            PowerCap::Stop(why) => Verdict::Stopped(why),
            PowerCap::Cheapest => Verdict::Run(self.cheapest()),
            PowerCap::Drop(n) => Verdict::Run((wanted + n).min(self.cheapest())),
        }
    }

    /// One frame's GPU time, ms, at the rung it was drawn at. On `Auto` this may move the ladder; a fixed choice and
    /// a stopped scene only read it.
    ///
    /// A frame drawn at a rung other than the one the verdict names now is not counted: it was drawn before the last
    /// step (its time was read back a frame or two late) or while a new render scale settled
    /// ([`super::upscale::Settle`]), and counting it would step the ladder twice for one trend.
    pub fn observe(&mut self, rung: usize, gpu_ms: f32) {
        if self.choice != Choice::Auto || !gpu_ms.is_finite() || rung >= self.rungs.len() {
            return;
        }
        if self.verdict() != Verdict::Run(rung) {
            return;
        }
        let budget = self.rungs[rung].budget_ms;
        if gpu_ms > budget {
            self.under = 0;
            self.over += 1;
            if self.over >= OVER_FRAMES && rung < self.cheapest() {
                self.auto_at = (self.auto_at.max(rung) + 1).min(self.cheapest());
                self.over = 0;
                self.steps.0 += 1;
            }
            return;
        }
        self.over = 0;
        if gpu_ms < budget * UP_SHARE {
            self.under += 1;
            // Only a rung the governor chose climbs back: one the low-power rule lowered stays until power returns.
            if self.under >= UNDER_FRAMES && rung == self.auto_at && self.auto_at > 0 {
                self.auto_at -= 1;
                self.under = 0;
                self.steps.1 += 1;
            }
        } else {
            self.under = 0;
        }
    }
}

/// The machine's power state now: on battery (IOKit's time-remaining estimate is not "unlimited"), Low Power Mode and
/// the thermal state (NSProcessInfo). Cheap enough to call once a second from a drawing thread; never at rest.
#[cfg(target_os = "macos")]
pub fn read_power() -> Power {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSGetTimeRemainingEstimate() -> f64;
    }
    /// IOPowerSources.h: `kIOPSTimeRemainingUnlimited`, on AC power.
    const UNLIMITED: f64 = -2.0;

    // SAFETY: a plain C query with no arguments.
    let remaining = unsafe { IOPSGetTimeRemainingEstimate() };
    let mut power = Power {
        on_battery: remaining != UNLIMITED,
        ..Power::default()
    };
    if let Some(class) = AnyClass::get(c"NSProcessInfo") {
        // SAFETY: NSProcessInfo's shared instance and two thread-safe getters (macOS 12+ for Low Power Mode).
        unsafe {
            let info: *mut AnyObject = msg_send![class, processInfo];
            if !info.is_null() {
                let lpm: bool = msg_send![info, isLowPowerModeEnabled];
                let thermal: isize = msg_send![info, thermalState];
                power.low_power_mode = lpm;
                power.thermal = Thermal::from_raw(thermal);
            }
        }
    }
    power
}

#[cfg(not(target_os = "macos"))]
pub fn read_power() -> Power {
    Power::default()
}

/// The ladder's state as the window's control reads it, from any thread: the rung in use, the last GPU time, why it
/// stopped, what lowered it.
#[derive(Debug, Default)]
pub struct LadderState {
    rung: AtomicU8,
    choice: AtomicU8,
    stop: AtomicU8,
    power: AtomicU8,
    gpu_us: std::sync::atomic::AtomicU32,
    measured: std::sync::atomic::AtomicU64,
    steps_down: std::sync::atomic::AtomicU64,
    steps_up: std::sync::atomic::AtomicU64,
}

/// One reading of a [`LadderState`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    pub rung: usize,
    pub choice: Choice,
    pub stopped: Option<Stop>,
    pub power: Power,
    /// The last frame's GPU time, ms (0 before the first is read back).
    pub gpu_ms: f32,
    /// Frames whose GPU time was read back.
    pub measured: u64,
    pub steps_down: u64,
    pub steps_up: u64,
}

const CHOICE_AUTO: u8 = 255;

impl LadderState {
    pub fn store(&self, governor: &Governor, verdict: Verdict) {
        let (rung, stop) = match verdict {
            Verdict::Run(r) => (r as u8, 0),
            Verdict::Stopped(why) => (self.rung.load(Relaxed), why.code()),
        };
        self.rung.store(rung, Relaxed);
        self.stop.store(stop, Relaxed);
        self.choice.store(
            match governor.choice() {
                Choice::Auto => CHOICE_AUTO,
                Choice::Fixed(i) => i as u8,
            },
            Relaxed,
        );
        let p = governor.power();
        let bits =
            u8::from(p.on_battery) | (u8::from(p.low_power_mode) << 1) | ((p.thermal as u8) << 2);
        self.power.store(bits, Relaxed);
        self.steps_down.store(governor.steps.0, Relaxed);
        self.steps_up.store(governor.steps.1, Relaxed);
    }

    pub fn measured(&self, gpu_ms: f32) {
        self.gpu_us.store((gpu_ms * 1000.0).round() as u32, Relaxed);
        self.measured.fetch_add(1, Relaxed);
    }

    pub fn read(&self) -> Reading {
        let bits = self.power.load(Relaxed);
        let choice = self.choice.load(Relaxed);
        Reading {
            rung: usize::from(self.rung.load(Relaxed)),
            choice: if choice == CHOICE_AUTO {
                Choice::Auto
            } else {
                Choice::Fixed(usize::from(choice))
            },
            stopped: Stop::from_code(self.stop.load(Relaxed)),
            power: Power {
                on_battery: bits & 1 != 0,
                low_power_mode: bits & 2 != 0,
                thermal: Thermal::from_raw(isize::from(bits >> 2)),
            },
            gpu_ms: self.gpu_us.load(Relaxed) as f32 / 1000.0,
            measured: self.measured.load(Relaxed),
            steps_down: self.steps_down.load(Relaxed),
            steps_up: self.steps_up.load(Relaxed),
        }
    }
}

//! Thinking orbs: the dotted thought-orb indicators of thinking-orbs (Jakub Antalik, MIT) as the megafork
//! `voidfab/orbs` (`thinking-orbs-mega`, MIT) carries them, for the orb while the model works. Ported, not re-derived:
//! the official nine at their 20 and 64 px tunings frame for frame against upstream's golden vectors, the fork's 128 px
//! table and log-lerp between, and nine fork extras as more states (focusing, pondering and recalling from
//! gpui-thinking-orbs; idle from the animated fork; waiting's sonar; presence, cognition and speaking from the
//! voice-orb extract; building's cube from the megafork's Solid port). The upstream notices are in
//! `LICENSE-thinking-orbs`.
//!
//! The shape is upstream's: a pure engine writes one frame of geometry ([`Linework`]: depth-shaded dots and stroked
//! edges, in draw order) into a buffer the caller keeps, and one painter ([`paint`]) draws it through a host's
//! [`Painter`] (a GPUI host draws it inside one `paint_layer`; [`raster::Canvas`] draws it on the CPU for stills and
//! tests). No GPU and no GPUI here.
//!
//! What this port adds:
//! - **Sub-pixel safe.** No dot is drawn under [`MIN_DOT_RADIUS`] (half a device pixel): a smaller dot shimmers in
//!   and out as it crosses pixel centres, which at 20 px is most of the orb. A dot below the floor is drawn AT the
//!   floor with its alpha cut by the area it gained, so the ink on screen is the same and only the shimmer goes.
//! - **0 frames at rest.** [`ThinkingOrb`] asks for frames only while a state is shown and motion is allowed: no state
//!   draws nothing and asks for nothing; Reduce Motion draws one still (upstream's `t = 0.6`) and asks for nothing.
//!
//! What is ours, a layer over the ported engine that leaves its geometry alone:
//! - **Looks** ([`Stipple`]): a dot-matrix panel whose dots never move (they grow, shrink and fade in place, with a
//!   phosphor's afterglow), loose dots, and the ported classic. A look leaves [`Marks`]; a host
//!   paints them with [`paint_marks`] in a [`DepthColors`] (far, body, near and one hot accent, mixed in OkLab; the engine
//!   marks each state's live part with `Dot::heat`).
//! - **The turn** ([`TurnState`]): the voice level swells and ripples the dots, a tool call launches a spark into orbit
//!   and lands it with a ring that runs out from the core, and a new leg is wagged in (the tail sweeps across, the other way each time) instead of
//!   cutting. The first leg blooms from the centre; the last folds back into it, and then the orb asks for nothing.
//! - **The chase** ([`ThinkingState::Chasing`]): a fox after its own tail, the one state that is ours.
//! - **Plain names** ([`ThinkingState::plain`]) and the states a picker offers ([`ThinkingState::PICKS`]: the
//!   look-alikes merged).

mod cube;
mod extras;
pub(crate) mod geom;
mod ink;
mod matrix;
mod morph;
pub(crate) mod opts;
mod presets;
pub mod raster;
mod sphere;
mod stage;
mod tail;
mod turn;
mod web;

pub use ink::{
    paint_marks, paint_marks_zoomed, DepthColors, DrawScale, InkPainter, Mark, Marks, Stipple,
    Zoomed,
};
pub use matrix::lattice;
pub use presets::{resolve, Resolved};
pub use turn::{TurnState, FOLD_SECONDS, HAND_OFF_SECONDS};

/// No dot is drawn with a radius under this many device pixels (the sub-pixel floor): half a logical pixel at 1x, a
/// quarter at 2x.
pub const MIN_DOT_RADIUS: f32 = 0.5;
/// The alpha under which [`paint`] skips a mark (upstream's).
pub const SKIP_ALPHA: f32 = 0.02;
/// Upstream's still: the clock a static or Reduce Motion orb is drawn at.
pub const STILL_CLOCK: f32 = 0.6;
/// The frame rate a host asks for while an orb moves (upstream's GPUI default: indistinguishable from 60 for these
/// marks at half the cost).
pub const FRAMES_PER_SECOND: f32 = 30.0;
/// The sizes upstream accepts (logical pixels); any other is clamped.
pub const MIN_SIZE: f32 = 12.0;
pub const MAX_SIZE: f32 = 256.0;

/// A thinking state: what the orb shows while the model works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThinkingState {
    /// Particles on tilted orbits.
    Working,
    /// A scan meridian sweeps a dotted globe.
    Searching,
    /// Bands scramble in quarter turns, then click back solved.
    Solving,
    /// A waveform rolls through latitude rings.
    Listening,
    /// A constellation wires itself, packets running its edges.
    Connecting,
    /// Three strands plait around the sphere.
    Weaving,
    /// An undulating multi-band sash.
    Composing,
    /// A face-on ring slowly morphing.
    Breathing,
    /// A dotted outline: circle, triangle, square.
    Shaping,
    /// Fork extra (gpui-thinking-orbs): an iris of particles converges on a focal core.
    Focusing,
    /// Fork extra (gpui-thinking-orbs): counter-rotating great circles, a gyroscope.
    Pondering,
    /// Fork extra (gpui-thinking-orbs): memory echoes travel out from a steady core.
    Recalling,
    /// Fork extra (the animated fork): a Fibonacci shell turning lazily, each dot creeping on its own small circle.
    Idle,
    /// Fork extra: sonar rings expand from the centre and fade.
    Waiting,
    /// Fork extra (the voice-orb extract): a breathing dotted field.
    Presence,
    /// Fork extra (the voice-orb extract): the field with a longitude sweep.
    Cognition,
    /// Fork extra (the voice-orb extract): the field with latitude ripples.
    Speaking,
    /// Fork extra (the megafork's Solid port, `engine/cube.ts`): a dotted wireframe cube tumbling on two axes.
    Building,
    /// Ours: a fox after its own tail, a hot nose chasing the pale tip of its brush around a tilted ring.
    Chasing,
}

impl ThinkingState {
    /// Every state, the official nine first.
    pub const ALL: [ThinkingState; 19] = [
        ThinkingState::Working,
        ThinkingState::Searching,
        ThinkingState::Solving,
        ThinkingState::Listening,
        ThinkingState::Connecting,
        ThinkingState::Weaving,
        ThinkingState::Composing,
        ThinkingState::Breathing,
        ThinkingState::Shaping,
        ThinkingState::Focusing,
        ThinkingState::Pondering,
        ThinkingState::Recalling,
        ThinkingState::Idle,
        ThinkingState::Waiting,
        ThinkingState::Presence,
        ThinkingState::Cognition,
        ThinkingState::Speaking,
        ThinkingState::Building,
        ThinkingState::Chasing,
    ];

    /// The states a picker offers for the thinking leg, ours first. Ten are left out:
    /// - their own legs of a turn: Waiting (Sonar, the wake), Listening (Waves) and Speaking (Ripples);
    /// - look-alikes of a pick or a leg: Breathing (Hoop) is Composing's ribbon face-on, Recalling (Echoes) is Sonar's
    ///   rings leaving a core, Cognition (Sweep) is Searching's sweep on a plainer shell, Idle (Shell) and Presence
    ///   (Cloud) are one quiet shell with nothing live on it;
    /// - not judged yet: Focusing (Pinwheel) and Building (Cube, which arrived while the picks were made). Nine fill
    ///   three rows of tiles; a later pass may trade one in.
    pub const PICKS: [ThinkingState; 9] = [
        ThinkingState::Chasing,
        ThinkingState::Working,
        ThinkingState::Searching,
        ThinkingState::Connecting,
        ThinkingState::Weaving,
        ThinkingState::Solving,
        ThinkingState::Pondering,
        ThinkingState::Composing,
        ThinkingState::Shaping,
    ];

    /// The name a person would call the picture (a picker's label): what is seen, not what the model is doing. One
    /// short word, so it fits under a 30 pt tile.
    pub fn plain(self) -> &'static str {
        match self {
            ThinkingState::Working => "Orbits",
            ThinkingState::Searching => "Globe",
            ThinkingState::Solving => "Puzzle",
            ThinkingState::Listening => "Waves",
            ThinkingState::Connecting => "Stars",
            ThinkingState::Weaving => "Braid",
            ThinkingState::Composing => "Ribbon",
            ThinkingState::Breathing => "Hoop",
            ThinkingState::Shaping => "Shapes",
            ThinkingState::Focusing => "Pinwheel",
            ThinkingState::Pondering => "Gyro",
            ThinkingState::Recalling => "Echoes",
            ThinkingState::Idle => "Shell",
            ThinkingState::Waiting => "Sonar",
            ThinkingState::Presence => "Cloud",
            ThinkingState::Cognition => "Sweep",
            ThinkingState::Speaking => "Ripples",
            ThinkingState::Building => "Cube",
            ThinkingState::Chasing => "Chase",
        }
    }

    /// Upstream's name (the web package's `state` prop).
    pub fn name(self) -> &'static str {
        match self {
            ThinkingState::Working => "working",
            ThinkingState::Searching => "searching",
            ThinkingState::Solving => "solving",
            ThinkingState::Listening => "listening",
            ThinkingState::Connecting => "connecting",
            ThinkingState::Weaving => "weaving",
            ThinkingState::Composing => "composing",
            ThinkingState::Breathing => "breathing",
            ThinkingState::Shaping => "shaping",
            ThinkingState::Focusing => "focusing",
            ThinkingState::Pondering => "pondering",
            ThinkingState::Recalling => "recalling",
            ThinkingState::Idle => "idle",
            ThinkingState::Waiting => "waiting",
            ThinkingState::Presence => "presence",
            ThinkingState::Cognition => "cognition",
            ThinkingState::Speaking => "speaking",
            ThinkingState::Building => "building",
            ThinkingState::Chasing => "chasing",
        }
    }

    /// The state with upstream's name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.name() == name)
    }

    /// Upstream's accessible label.
    pub fn label(self) -> &'static str {
        match self {
            ThinkingState::Working => "Working…",
            ThinkingState::Searching => "Searching…",
            ThinkingState::Solving => "Solving…",
            ThinkingState::Listening => "Listening…",
            ThinkingState::Connecting => "Connecting…",
            ThinkingState::Weaving => "Weaving…",
            ThinkingState::Composing => "Composing…",
            ThinkingState::Breathing | ThinkingState::Cognition | ThinkingState::Chasing => {
                "Thinking…"
            }
            ThinkingState::Shaping => "Shaping…",
            ThinkingState::Focusing => "Focusing…",
            ThinkingState::Pondering => "Pondering…",
            ThinkingState::Recalling => "Recalling…",
            ThinkingState::Idle => "Idle",
            ThinkingState::Waiting => "Waiting…",
            ThinkingState::Presence => "Here",
            ThinkingState::Speaking => "Speaking…",
            ThinkingState::Building => "Building…",
        }
    }

    /// One of thinking-orbs 0.3.1's nine (the others are the fork's extras).
    pub fn is_official(self) -> bool {
        (self as usize) < 9
    }

    pub(crate) fn mode(self) -> Mode {
        match self {
            ThinkingState::Working => Mode::Orbits,
            ThinkingState::Searching => Mode::Globe,
            ThinkingState::Solving => Mode::Rubik,
            ThinkingState::Listening => Mode::Wave,
            ThinkingState::Connecting => Mode::Web,
            ThinkingState::Weaving => Mode::Braid,
            ThinkingState::Composing => Mode::Ribbon,
            ThinkingState::Breathing => Mode::Ring,
            ThinkingState::Shaping => Mode::Morph,
            ThinkingState::Focusing => Mode::Focus,
            ThinkingState::Pondering => Mode::Gyro,
            ThinkingState::Recalling => Mode::Echo,
            ThinkingState::Idle => Mode::Rest,
            ThinkingState::Waiting => Mode::Sonar,
            ThinkingState::Presence => Mode::Field,
            ThinkingState::Cognition => Mode::Cognition,
            ThinkingState::Speaking => Mode::Ripple,
            ThinkingState::Building => Mode::Cube,
            ThinkingState::Chasing => Mode::Tail,
        }
    }
}

/// One painter per mode (upstream's `ModeKey`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Mode {
    Orbits,
    Globe,
    Rubik,
    Wave,
    Web,
    Braid,
    Ribbon,
    Ring,
    Morph,
    Rest,
    Focus,
    Gyro,
    Echo,
    Sonar,
    Field,
    Cognition,
    Ripple,
    Cube,
    Tail,
}

impl Mode {
    /// Upstream's mode key.
    #[cfg(test)]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Mode::Orbits => "orbits",
            Mode::Globe => "globe",
            Mode::Rubik => "rubik",
            Mode::Wave => "wave",
            Mode::Web => "web",
            Mode::Braid => "braid",
            Mode::Ribbon => "ribbon",
            Mode::Ring => "ring",
            Mode::Morph => "morph",
            Mode::Rest => "rest",
            Mode::Focus => "focus",
            Mode::Gyro => "gyro",
            Mode::Echo => "echo",
            Mode::Sonar => "sonar",
            Mode::Field => "field",
            Mode::Cognition => "cognition",
            Mode::Ripple => "ripple",
            Mode::Cube => "cube",
            Mode::Tail => "tail",
        }
    }
}

/// A projected, depth-shaded disc, in logical pixels from the orb's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub r: f32,
    /// Ink value: 0 is the darkest ink on paper (mirrored on a dark substrate).
    pub white: f32,
    pub a: f32,
    /// Ours: how much of the state's live part this dot is, 0..=1 (the particles, the scan, a packet): a palette's
    /// accent. Upstream's painters leave it 0 where nothing is live.
    pub heat: f32,
}

/// A stroked edge between two projected points (the connecting state's web), drawn before the dots.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub white: f32,
    pub a: f32,
    pub w: f32,
}

/// One frame of geometry: lines first, then dots far to near. Reuse one across frames: drawing into it clears it and
/// keeps its buffers, so a running orb allocates nothing after its first frame.
#[derive(Clone, Debug, Default)]
pub struct Linework {
    pub dots: Vec<Dot>,
    pub lines: Vec<Line>,
    /// Each dot's depth at full precision and its place, for the stable far-to-near sort.
    order: Vec<(f64, u32)>,
    sorted: Vec<Dot>,
}

impl Linework {
    pub fn new() -> Self {
        Self::default()
    }

    /// Drop the geometry, keep the buffers.
    pub fn clear(&mut self) {
        self.dots.clear();
        self.lines.clear();
        self.order.clear();
    }

    #[inline]
    pub(crate) fn dot(&mut self, x: f64, y: f64, z: f64, r: f64, white: f64, a: f64) {
        self.order.push((z, self.dots.len() as u32));
        self.dots.push(Dot {
            x: x as f32,
            y: y as f32,
            z: z as f32,
            r: r as f32,
            white: white as f32,
            a: a as f32,
            heat: 0.0,
        });
    }

    /// Mark the dot just written as `heat` of the state's live part.
    #[inline]
    pub(crate) fn hot(&mut self, heat: f64) {
        if let Some(d) = self.dots.last_mut() {
            d.heat = heat.clamp(0.0, 1.0) as f32;
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, white: f64, a: f64, w: f64) {
        self.lines.push(Line {
            x1: x1 as f32,
            y1: y1 as f32,
            x2: x2 as f32,
            y2: y2 as f32,
            white: white as f32,
            a: a as f32,
            w: w as f32,
        });
    }

    /// Upstream's `finalizeFrame`: drop invisible marks, clamp radii to the mode's floor, sort far to near (stable, on
    /// the full-precision depth, as JavaScript's sort orders them).
    fn finalize(&mut self, r_min: f32) {
        let dots = &self.dots;
        self.order.retain(|&(_, i)| dots[i as usize].a >= 0.02);
        self.order
            .sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        self.sorted.clear();
        self.sorted.extend(self.order.iter().map(|&(_, i)| {
            let mut d = dots[i as usize];
            d.r = d.r.max(r_min);
            d
        }));
        std::mem::swap(&mut self.dots, &mut self.sorted);
        self.lines.retain(|l| l.a >= 0.02);
    }

    /// The sub-pixel floor: a dot under [`MIN_DOT_RADIUS`] at `scale` device pixels per logical pixel is drawn at the
    /// floor, its alpha cut by the area it gained so the ink it puts down does not change.
    ///
    /// A dot the cut would push under the painter's 0.02 skip keeps 0.02 (or its own alpha, if less), so a faint
    /// dot is never lost to the floor; a dot with no finite radius is dropped (alpha 0).
    pub fn sub_pixel_safe(&mut self, scale: f32) {
        let floor = MIN_DOT_RADIUS / scale.max(1.0);
        for d in &mut self.dots {
            if !d.r.is_finite() {
                d.a = 0.0;
                d.r = floor;
            } else if d.r < floor {
                let k = d.r.max(0.0) / floor;
                d.a = (d.a * k * k).max(d.a.min(SKIP_ALPHA));
                d.r = floor;
            }
        }
    }
}

/// Draw upstream's frame for a resolved preset at mode time `t` (no sub-pixel floor: this is the golden path).
pub(crate) fn draw_mode(resolved: &Resolved, size: f64, t: f64, out: &mut Linework) {
    out.clear();
    let o = &resolved.opts;
    match resolved.mode {
        Mode::Orbits => sphere::orbits(size, t, o, out),
        Mode::Globe => sphere::globe(size, t, o, out),
        Mode::Rubik => sphere::rubik(size, t, o, out),
        Mode::Wave => sphere::wave(size, t, o, out),
        Mode::Braid => sphere::braid(size, t, o, out),
        Mode::Ribbon | Mode::Ring => sphere::ribbon(size, t, o, out),
        Mode::Web => web::web(size, t, o, out),
        Mode::Morph => morph::morph(size, t, o, out),
        Mode::Rest => extras::rest(size, t, o, out),
        Mode::Focus => extras::focus(size, t, o, out),
        Mode::Gyro => extras::gyro(size, t, o, out),
        Mode::Echo => extras::echo(size, t, o, out),
        Mode::Sonar => extras::sonar(size, t, o, out),
        Mode::Tail => tail::tail(size, t, o, out),
        Mode::Field | Mode::Cognition | Mode::Ripple => {
            extras::field(resolved.mode, size, t, o, out)
        }
        Mode::Cube => cube::cube(size, t, o, out),
    }
    out.finalize(o.get(opts::K::RMin, 0.3) as f32);
}

/// Draw one frame of `state` at `size` logical pixels, `clock` seconds into the animation (at speed 1; the state's own
/// speed is applied here), for a target with `scale` device pixels per logical pixel. Sub-pixel safe.
pub fn draw(state: ThinkingState, size: f32, clock: f32, scale: f32, out: &mut Linework) {
    let resolved = resolve(state, size);
    draw_resolved(&resolved, clock, scale, out);
}

/// [`draw`] for a preset resolved once (what a running orb does every frame).
pub fn draw_resolved(resolved: &Resolved, clock: f32, scale: f32, out: &mut Linework) {
    let t = if clock.is_finite() { clock as f64 } else { 0.0 };
    draw_mode(resolved, resolved.size as f64, t * resolved.speed, out);
    out.sub_pixel_safe(scale);
}

/// The Web look's figure on the CPU: the connecting state's constellation at its 128 px tuning drawn at `size` logical
/// pixels, `clock` seconds of mode time in, on the crate's integer hash with each packet faded at the ends of its run,
/// as the registry's Web look (`styles/web.wgsl`) draws it on the GPU; sub-pixel safe for `scale`.
pub fn draw_web_look(size: f32, clock: f32, scale: f32, out: &mut Linework) {
    let resolved = resolve(ThinkingState::Connecting, 128.0);
    let t = if clock.is_finite() { clock as f64 } else { 0.0 };
    out.clear();
    web::web_seeded(size as f64, t, &resolved.opts, web::Seed::House, out);
    out.finalize(resolved.opts.get(opts::K::RMin, 0.3) as f32);
    out.sub_pixel_safe(scale);
}

/// What a host does after a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Ask for another frame in [`frame_interval`] seconds.
    Frame,
    /// Ask for nothing: the frame shown stays (a still, or nothing at all).
    Rest,
}

/// Seconds between two frames while an orb moves.
pub fn frame_interval() -> f32 {
    1.0 / FRAMES_PER_SECOND
}

/// A running thinking orb: its state, its clock, the reused frame and whether it asks for frames.
///
/// [`ThinkingOrb::new`] is the ported orb ([`Stipple::Classic`]: upstream's frames, a cut between states);
/// [`ThinkingOrb::styled`] is ours: it eases between states, answers the turn's [`TurnState`] and folds away before it
/// rests. Either way a host paints [`ThinkingOrb::marks`].
#[derive(Clone, Debug)]
pub struct ThinkingOrb {
    resolved: Option<Resolved>,
    size: f32,
    clock: f32,
    reduce_motion: bool,
    frame: Linework,
    /// The scale the Reduce Motion still in `frame` was drawn at (none: no still drawn since the last change).
    still: Option<f32>,
    /// Frames drawn (the tests read it).
    draws: u64,
    look: Stipple,
    signals: TurnState,
    flow: turn::Flow,
    /// The leg being wagged out, through a hand-off.
    prev: Option<Resolved>,
    /// The last leg, while it folds away.
    leaving: Option<Resolved>,
    prev_frame: Linework,
    stage: Linework,
    field: matrix::Field,
    marks: Marks,
}

impl ThinkingOrb {
    /// An orb at `size` logical pixels showing nothing (at rest), in the classic look.
    pub fn new(size: f32) -> Self {
        Self::styled(size, Stipple::Classic)
    }

    /// An orb at `size` logical pixels showing nothing (at rest), drawn as `look`.
    pub fn styled(size: f32, look: Stipple) -> Self {
        Self {
            resolved: None,
            size,
            clock: 0.0,
            reduce_motion: false,
            frame: Linework::new(),
            still: None,
            draws: 0,
            look,
            signals: TurnState::default(),
            flow: turn::Flow::default(),
            prev: None,
            leaving: None,
            prev_frame: Linework::new(),
            stage: Linework::new(),
            field: matrix::Field::default(),
            marks: Marks::default(),
        }
    }

    pub fn look(&self) -> Stipple {
        self.look
    }

    /// Draw as `look` from the next tick (a change starts the new look from nothing: no hand-off between looks).
    pub fn set_look(&mut self, look: Stipple) {
        if look != self.look {
            self.look = look;
            self.still = None;
            self.prev = None;
            self.leaving = None;
            self.flow.rest();
            self.field.clear();
        }
    }

    /// What the turn is doing (a styled orb eases toward it; the classic look ignores it).
    pub fn set_signals(&mut self, signals: TurnState) {
        self.signals = signals;
    }

    /// Show `state` (the clock keeps running, so a change of state never jumps back), or nothing. A styled orb wags
    /// a new state in over the one shown and folds the last one away.
    pub fn set_state(&mut self, state: Option<ThinkingState>) {
        let same = match (&self.resolved, state) {
            (Some(r), Some(s)) => r.state == s,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        let next = state.map(|s| resolve(s, self.size));
        if self.look != Stipple::Classic && !self.reduce_motion {
            match (self.resolved.take(), &next) {
                (Some(old), Some(_)) => {
                    self.prev = Some(old);
                    self.leaving = None;
                    self.flow.begin_wag();
                }
                (Some(old), None) => self.leaving = Some(old),
                (None, Some(new)) => {
                    // back before the fold finished: the leg that was leaving is wagged out instead
                    if let Some(old) = self.leaving.take()
                        && self.flow.reveal > 0.0
                        && old.state != new.state
                    {
                        self.prev = Some(old);
                        self.flow.begin_wag();
                    }
                }
                (None, None) => {}
            }
        }
        self.resolved = next;
        self.still = None;
    }

    pub fn state(&self) -> Option<ThinkingState> {
        self.resolved.as_ref().map(|r| r.state)
    }

    pub fn set_reduce_motion(&mut self, reduce: bool) {
        if reduce != self.reduce_motion {
            self.still = None;
        }
        self.reduce_motion = reduce;
    }

    /// True while the orb asks for frames: a state is shown and motion is allowed (a styled orb also while its last
    /// leg folds away).
    pub fn animating(&self) -> bool {
        if self.reduce_motion {
            return false;
        }
        self.resolved.is_some()
            || (self.look != Stipple::Classic && (self.leaving.is_some() || self.field.live()))
    }

    /// The voice level a styled orb is drawn at now (eased: it rises fast and falls slowly).
    pub fn level(&self) -> f32 {
        self.flow.level
    }

    /// The hand-off in progress, if one is: how far (0..1) and which way the tail sweeps (+1 left to right).
    pub fn hand_off(&self) -> Option<(f32, f32)> {
        self.flow.wag.map(|w| (w.m, w.dir))
    }

    /// Advance the clock by `dt` seconds (clamped to 0.1, upstream's guard against a stalled host flinging the orb
    /// forward), draw the frame at `scale` device pixels per logical pixel and say whether to ask for another.
    pub fn tick(&mut self, dt: f32, scale: f32) -> Next {
        if self.look != Stipple::Classic {
            return self.tick_styled(dt, scale);
        }
        let Some(resolved) = &self.resolved else {
            self.frame.clear();
            self.marks.clear();
            return Next::Rest;
        };
        if self.reduce_motion {
            // the still is drawn once per state and scale; a host that ticks anyway pays nothing
            if self.still != Some(scale) {
                draw_resolved(resolved, STILL_CLOCK, scale, &mut self.frame);
                ink::plain(&self.frame, &mut self.marks);
                self.still = Some(scale);
                self.draws += 1;
            }
            return Next::Rest;
        }
        if dt.is_finite() && dt > 0.0 {
            self.clock += dt.min(0.1);
        }
        draw_resolved(resolved, self.clock, scale, &mut self.frame);
        ink::plain(&self.frame, &mut self.marks);
        self.draws += 1;
        Next::Frame
    }

    /// A styled orb's tick: the turn eased one step, the leg shown (and the leg leaving) set on the stage, the look
    /// drawn from it.
    fn tick_styled(&mut self, dt: f32, scale: f32) -> Next {
        let shown = self.resolved.is_some();
        let lattice = self.look == Stipple::Matrix;
        if self.reduce_motion {
            let Some(resolved) = &self.resolved else {
                self.rest_styled();
                return Next::Rest;
            };
            // one still a state and scale: nothing eases, a tool call's spark sits at one place
            if self.still != Some(scale) {
                draw_resolved(resolved, STILL_CLOCK, scale, &mut self.frame);
                let fx = stage::Fx::still(resolved.size, self.signals.tool);
                stage::compose(&self.frame, None, &fx, &mut self.stage);
                if lattice {
                    self.field.fit(resolved.size, scale);
                    self.field.clear();
                    self.field.splat(&self.stage);
                    self.field.step(0.0, true, 0.0);
                    self.field.emit(scale, 1.0, &mut self.marks);
                } else {
                    self.stage.sub_pixel_safe(scale);
                    ink::plain(&self.stage, &mut self.marks);
                }
                self.flow.rest();
                self.flow.reveal = 1.0;
                (self.prev, self.leaving) = (None, None);
                self.still = Some(scale);
                self.draws += 1;
            }
            return Next::Rest;
        }
        let dt = if dt.is_finite() && dt > 0.0 {
            dt.min(0.1)
        } else {
            0.0
        };
        self.flow.advance(dt, self.signals, shown);
        if self.flow.wag.is_none() {
            self.prev = None;
        }
        let out = shown || self.flow.reveal > 0.0;
        if !(out || (lattice && self.field.live())) {
            self.rest_styled();
            return Next::Rest;
        }
        self.clock += dt * self.flow.tempo();
        let drawn = if shown {
            self.resolved.as_ref()
        } else {
            self.leaving.as_ref()
        };
        match drawn.filter(|_| out) {
            Some(resolved) => {
                draw_resolved(resolved, self.clock, scale, &mut self.frame);
                let prev = self.prev.as_ref();
                if let Some(prev) = prev {
                    draw_resolved(prev, self.clock, scale, &mut self.prev_frame);
                }
                let fx = stage::Fx {
                    size: resolved.size,
                    wall: self.flow.wall,
                    breath: self.flow.breath(),
                    level: self.flow.level,
                    reveal: self.flow.reveal,
                    wag: self.flow.wag,
                    spark: self.flow.spark,
                    glow: self.flow.glow,
                };
                stage::compose(
                    &self.frame,
                    prev.map(|_| &self.prev_frame),
                    &fx,
                    &mut self.stage,
                );
                if lattice {
                    self.field.fit(resolved.size, scale);
                }
            }
            // the fold has run: the lattice's last light dies with nothing laid on it
            None => self.stage.clear(),
        }
        if lattice {
            self.field.splat(&self.stage);
            // with the fold run the afterglow dies at twice its pace: rest is not kept waiting
            let pace = if out { 1.0 } else { 2.0 };
            self.field.step(dt * pace, false, self.flow.level);
            if !out && !self.field.live() {
                // the last light died on this step: rest now, never an empty frame
                self.rest_styled();
                return Next::Rest;
            }
            self.field
                .emit(scale, turn::ease_out(self.flow.reveal), &mut self.marks);
        } else {
            self.stage.sub_pixel_safe(scale);
            ink::plain(&self.stage, &mut self.marks);
        }
        self.draws += 1;
        Next::Frame
    }

    /// A styled orb at rest: nothing drawn, nothing kept easing.
    fn rest_styled(&mut self) {
        self.frame.clear();
        self.stage.clear();
        self.marks.clear();
        self.field.clear();
        self.flow.rest();
        (self.prev, self.leaving) = (None, None);
    }

    /// The frame the last tick drew: the engine's geometry of the state shown, before a look.
    pub fn frame(&self) -> &Linework {
        &self.frame
    }

    /// What the last tick drew, as the orb's look leaves it: paint these ([`paint_marks`]).
    pub fn marks(&self) -> &Marks {
        &self.marks
    }
}

/// The substrate an orb is drawn on: dark ink on a light one, the ink mirrored (`1 - white`) on a dark one, so near
/// dots read bright on both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Substrate {
    Light,
    Dark,
}

impl Substrate {
    /// A dot's or a line's grey level and alpha, straight (not premultiplied), each in 0..=1.
    #[inline]
    pub fn ink(self, white: f32, a: f32) -> [f32; 2] {
        let w = white.clamp(0.0, 1.0);
        let grey = match self {
            Substrate::Light => w,
            Substrate::Dark => 1.0 - w,
        };
        [grey, a.clamp(0.0, 1.0)]
    }
}

/// What a frame is drawn through: a GPUI host's `paint_quad` and `paint_path` inside one `paint_layer`, or
/// [`raster::Canvas`]. Coordinates are logical pixels from the orb's top-left; `grey` and `alpha` are straight.
///
/// A GPUI host's painter, in its paint callback (one layer: the scene's ordering tree is touched once, not per dot):
///
/// ```ignore
/// struct Gpui<'a> { window: &'a mut Window, origin: Point<Pixels> }
/// impl Painter for Gpui<'_> {
///     fn line(&mut self, l: &Line, grey: f32, alpha: f32) {
///         let mut b = PathBuilder::stroke(px(l.w));
///         b.move_to(self.origin + point(px(l.x1), px(l.y1)));
///         b.line_to(self.origin + point(px(l.x2), px(l.y2)));
///         if let Ok(path) = b.build() { self.window.paint_path(path, opaque_grey(grey, alpha)); }
///     }
///     fn dot(&mut self, d: &Dot, grey: f32, alpha: f32) {
///         let at = self.origin + point(px(d.x - d.r), px(d.y - d.r));
///         let disc = Bounds { origin: at, size: size(px(d.r * 2.0), px(d.r * 2.0)) };
///         self.window.paint_quad(fill(disc, opaque_grey(grey, alpha)).corner_radii(px(d.r)));
///     }
/// }
/// window.paint_layer(bounds, |window| paint(orb.frame(), substrate, &mut Gpui { window, origin: bounds.origin }));
/// ```
pub trait Painter {
    fn line(&mut self, line: &Line, grey: f32, alpha: f32);
    fn dot(&mut self, dot: &Dot, grey: f32, alpha: f32);
}

/// The one painter: lines first, then the dots far to near, each in its ink. Marks under 0.02 alpha are skipped.
pub fn paint(frame: &Linework, substrate: Substrate, painter: &mut impl Painter) {
    for l in &frame.lines {
        let [grey, alpha] = substrate.ink(l.white, l.a);
        if alpha >= SKIP_ALPHA {
            painter.line(l, grey, alpha);
        }
    }
    for d in &frame.dots {
        let [grey, alpha] = substrate.ink(d.white, d.a);
        if alpha >= SKIP_ALPHA {
            painter.dot(d, grey, alpha);
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
#[path = "styled_tests.rs"]
mod styled_tests;

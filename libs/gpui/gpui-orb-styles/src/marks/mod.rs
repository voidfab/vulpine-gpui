//! Marks (a port, MIT): small glass status marks, after caustic (MIT, Copyright (c) 2026 Zakra Gaviria; notices
//! `libs/gpui/gpui-orb-styles/LICENSE-caustic`). A mark is a little glass object on a dark table that says what a voice
//! turn is doing: at rest it is a still picture, drawn once; thinking it sways and a light sweeps it; speaking it lifts
//! with the voice; done it hops and a glint runs up it.
//!
//! - [`Mark`] names caustic's nine forms; two are drawn so far ([`Mark::drawn`]: the ring and the gem).
//! - [`MarkState`] is what one frame of a mark reads: the four eased state weights (idle, thinking, speaking, done), the
//!   voice envelope, the pointer pose, and the clocks.
//! - [`MarkDriver`] eases the weights toward the state the host names ([`MarkPhase`]; the host maps its own turn states
//!   to these, so no vulpine type is here) and runs the clocks only while the mark is not at rest:
//!   [`MarkDriver::needs_frame`] is false once an idle mark's weights have settled (0 frames at rest), and always false
//!   under Reduce Motion, which draws each state's still.
//! - [`mark`] turns a form, a size and a state into what the host draws: [`MARK_STYLE`] (a style outside the orb
//!   registry, drawn by [`crate::render::StyleRenderer`] through its own unclipped entry, [`MARK_ENTRY`]) and its
//!   uniforms. [`Marks`] keeps, per slot id, the still a settled mark last drew, so a host redraws nothing until the
//!   picture would change.
//! - [`slots::MarkSlots`] (feature `wgpu`) draws any number of marks into a host's own frame, each at its size and
//!   place, running a mark's shader only when [`Marks`] says its picture changes.
//! - Under 36 px each form takes caustic's rest pose and framing and thinking is a calm 2.4 s swing that loops exactly.
//!
//! Changes from caustic: GLSL ES 3.0 to WGSL; its pose springs are the host's (the pose comes in as numbers); returning to
//! idle freezes the clocks where they are instead of resetting them to the form's still time (caustic springs across
//! that jump; holding the clocks has none to spring across); the integer-hash dither is left out.

use std::collections::HashMap;

use crate::{OrbStyle, ParamDef, Provenance, Uniforms};

/// The entry point a mark's shader ends with: the whole slot, unclipped.
pub const MARK_ENTRY: &str = "fs_mark";

/// How fast each state's clock runs (idle, thinking, speaking, done), caustic's `SPEED`.
const SPEED: [f32; 4] = [1.0, 2.6, 1.6, 0.6];
/// The weights' easing rate, per second.
const EASE: f32 = 7.5;
/// How long the done glint and hop play, seconds; past it the done clock reads as off.
const DONE_S: f32 = 1.3;
/// The done clock when not done.
const DONE_OFF: f32 = 99.0;
/// The longest step taken at once, so a stall resumes calmly.
const MAX_STEP: f32 = 0.05;

/// caustic's nine forms, in its order (the shader's form index).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    Ring,
    Grid,
    Gem,
    Twist,
    Slab,
    Arch,
    Tile,
    Stack,
    Fan,
}

impl Mark {
    pub const ALL: [Mark; 9] = [
        Mark::Ring,
        Mark::Grid,
        Mark::Gem,
        Mark::Twist,
        Mark::Slab,
        Mark::Arch,
        Mark::Tile,
        Mark::Stack,
        Mark::Fan,
    ];

    /// The shader's form index.
    pub fn index(self) -> u8 {
        Mark::ALL.iter().position(|m| *m == self).unwrap_or(0) as u8
    }

    pub fn word(self) -> &'static str {
        match self {
            Mark::Ring => "ring",
            Mark::Grid => "grid",
            Mark::Gem => "gem",
            Mark::Twist => "twist",
            Mark::Slab => "slab",
            Mark::Arch => "arch",
            Mark::Tile => "tile",
            Mark::Stack => "stack",
            Mark::Fan => "fan",
        }
    }

    /// Whether this form is drawn yet (the ring and the gem; the other seven join later).
    pub fn drawn(self) -> bool {
        matches!(self, Mark::Ring | Mark::Gem)
    }

    /// Its seed in `[0, 1)` (caustic's `seedOf`): where an idle mark's clock rests.
    pub fn seed(self) -> f32 {
        (f32::from(self.index()) * 0.618_034 + 0.137).fract()
    }

    /// The time a resting mark is drawn at (caustic's `stillTime`).
    pub fn still_time(self) -> f32 {
        2.2 + self.seed() * 7.0
    }
}

/// The state a host names for a mark (it maps its own turn states to these).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkPhase {
    Idle,
    Thinking,
    Speaking,
    Done,
}

impl MarkPhase {
    pub const ALL: [MarkPhase; 4] = [
        MarkPhase::Idle,
        MarkPhase::Thinking,
        MarkPhase::Speaking,
        MarkPhase::Done,
    ];

    fn slot(self) -> usize {
        match self {
            MarkPhase::Idle => 0,
            MarkPhase::Thinking => 1,
            MarkPhase::Speaking => 2,
            MarkPhase::Done => 3,
        }
    }

    pub fn word(self) -> &'static str {
        ["idle", "thinking", "speaking", "done"][self.slot()]
    }
}

/// What one frame of a mark reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MarkState {
    /// The eased state weights: idle, thinking, speaking, done (they sum to about 1).
    pub weights: [f32; 4],
    /// The voice envelope, 0..1, already scaled by the speaking weight.
    pub voice: f32,
    /// The pointer pose from the host's springs: yaw (rad), pitch (rad), lift (object units), press 0..1.
    pub pose: [f32; 4],
    /// The mark's clock, seconds (caustic's `uTime`).
    pub time: f32,
    /// The state clock, faster while thinking and speaking (caustic's `uPhase`).
    pub phase: f32,
    /// Seconds since done began ([`DONE_OFF`] when not done).
    pub done_t: f32,
}

impl MarkState {
    /// A state's still: its weight 1, the form's still time, a held voice while speaking, the glint's end when done
    /// (caustic's `stillParams`). Reduce Motion draws these, and they are what a picker or a list shows.
    pub fn still(which: Mark, phase: MarkPhase) -> MarkState {
        let mut weights = [0.0; 4];
        weights[phase.slot()] = 1.0;
        MarkState {
            weights,
            voice: if phase == MarkPhase::Speaking {
                0.7
            } else {
                0.0
            },
            pose: [0.0; 4],
            time: which.still_time(),
            phase: 0.0,
            done_t: if phase == MarkPhase::Done {
                1.6
            } else {
                DONE_OFF
            },
        }
    }
}

/// Eases one mark's weights toward the state the host names and runs its clocks while it is not at rest.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkDriver {
    which: Mark,
    target: MarkPhase,
    weights: [f32; 4],
    time: f32,
    phase: f32,
    clock: f32,
    done_at: Option<f32>,
    voice: f32,
    reduce_motion: bool,
}

impl MarkDriver {
    /// A mark at rest, idle.
    pub fn new(which: Mark) -> MarkDriver {
        MarkDriver {
            which,
            target: MarkPhase::Idle,
            weights: [1.0, 0.0, 0.0, 0.0],
            time: which.still_time(),
            phase: 0.0,
            clock: 0.0,
            done_at: None,
            voice: 0.0,
            reduce_motion: false,
        }
    }

    /// Reduce Motion: every state is its still, and no frame is asked for.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.reduce_motion = on;
    }

    /// The state the mark eases toward.
    pub fn set(&mut self, phase: MarkPhase) {
        if phase == self.target {
            return;
        }
        if phase == MarkPhase::Done {
            self.done_at = Some(self.clock);
        }
        self.target = phase;
    }

    pub fn target(&self) -> MarkPhase {
        self.target
    }

    /// `dt` seconds on, with the voice's level now (0..1; read while speaking).
    pub fn step(&mut self, dt: f32, voice: f32) {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MAX_STEP)
        } else {
            0.0
        };
        self.voice = if voice.is_finite() {
            voice.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.clock += dt;
        let k = 1.0 - (-dt * EASE).exp();
        let at = self.target.slot();
        for (i, w) in self.weights.iter_mut().enumerate() {
            let goal = if i == at { 1.0 } else { 0.0 };
            *w += (goal - *w) * k;
        }
        if (1.0 - self.weights[at]).abs() < 2e-4 {
            self.weights = [0.0; 4];
            self.weights[at] = 1.0;
        }
        if self.target != MarkPhase::Idle && !self.done_resting() {
            let w = self.weights;
            self.phase += dt * (w[1] * SPEED[1] + w[2] * SPEED[2] + w[3] * SPEED[3]);
            self.time += dt * (1.0 - w[0]);
        }
    }

    /// Whether the weights have reached the target state.
    pub fn settled(&self) -> bool {
        self.weights[self.target.slot()] == 1.0
    }

    /// A mark left in Done whose weights have settled and whose hop and glint have played out ([`DONE_S`]): it rests.
    fn done_resting(&self) -> bool {
        self.target == MarkPhase::Done
            && self.settled()
            && self.done_at.is_some_and(|at| self.clock - at > DONE_S)
    }

    /// Whether the host should ask for another frame: never under Reduce Motion, never for a settled idle mark, never
    /// for a mark left in Done once its hop and glint are over.
    pub fn needs_frame(&self) -> bool {
        !self.reduce_motion
            && !self.done_resting()
            && (self.target != MarkPhase::Idle || !self.settled())
    }

    /// What this frame of the mark reads, `pose` from the host's pointer springs.
    pub fn state(&self, pose: [f32; 4]) -> MarkState {
        if self.reduce_motion {
            return MarkState {
                pose,
                ..MarkState::still(self.which, self.target)
            };
        }
        let done_t = self
            .done_at
            .map(|at| self.clock - at)
            .filter(|t| *t <= DONE_S && self.target == MarkPhase::Done)
            .unwrap_or(DONE_OFF);
        MarkState {
            weights: self.weights,
            voice: self.voice * self.weights[2],
            pose,
            time: self.time,
            phase: self.phase,
            done_t,
        }
    }
}

/// The mark's schema, by place (the shader reads `P_<key>()`).
static PARAMS: [ParamDef; 16] = [
    ParamDef::new("icon", "Form", 0.0, 8.0, 1.0, 2.0),
    ParamDef::new("size", "Size, points", 8.0, 512.0, 1.0, 32.0),
    ParamDef::new("ss", "Samples per axis", 1.0, 4.0, 1.0, 1.0),
    ParamDef::new("idle", "Idle", 0.0, 1.0, 0.01, 1.0),
    ParamDef::new("think", "Thinking", 0.0, 1.0, 0.01, 0.0),
    ParamDef::new("talk", "Speaking", 0.0, 1.0, 0.01, 0.0),
    ParamDef::new("done", "Done", 0.0, 1.0, 0.01, 0.0),
    ParamDef::new("done_t", "Since done", 0.0, 99.0, 0.01, DONE_OFF),
    ParamDef::new("voice", "Voice", 0.0, 1.0, 0.01, 0.0),
    ParamDef::new("yaw", "Pointer yaw", -1.0, 1.0, 0.001, 0.0),
    ParamDef::new("pitch", "Pointer pitch", -1.0, 1.0, 0.001, 0.0),
    ParamDef::new("lift", "Pointer lift", -1.0, 1.0, 0.001, 0.0),
    ParamDef::new("press", "Press", 0.0, 1.0, 0.01, 0.0),
    ParamDef::new("sig", "Signature", 0.0, 1.0, 0.01, 0.0),
    ParamDef::new("lit", "Lit", 0.0, 1.0, 0.01, 0.0),
    ParamDef::new("sweep", "Light sweep", -1.0, 2.0, 0.001, -1.0),
];

/// Every mark as one style outside the orb registry: the form is a param. No picker, voice verb or remembered orb
/// style meets it ([`crate::find`] never does).
pub static MARK_STYLE: OrbStyle = OrbStyle {
    id: "mark/caustic",
    label: "Mark",
    name: "Mark",
    note: "a small glass status mark: idle, thinking, speaking, done",
    provenance: Provenance::Port("caustic"),
    labs: true,
    frag: include_str!("caustic.wgsl"),
    params: &PARAMS,
    colors: &[],
    presets: &[],
};

/// Whether `style` is the mark style.
pub fn of(style: &OrbStyle) -> bool {
    std::ptr::eq(style, &MARK_STYLE)
}

/// The entry point the mark's shader ends with: the whole slot, unclipped.
pub(crate) fn entry_wgsl() -> String {
    format!(
        "\n// The mark's entry point (generated): the whole slot, unclipped.\n@fragment\nfn {MARK_ENTRY}(v: OrbVOut) -> @location(0) vec4f {{\n    return orb(vec2f(v.pos.x, u.res.y - v.pos.y));\n}}\n"
    )
}

/// Samples per axis for a mark `size` points across (caustic's `ssFor`).
pub fn samples_for(size: f32) -> u32 {
    if size <= 40.0 {
        3
    } else if size <= 80.0 {
        2
    } else {
        1
    }
}

/// What the host draws for `which` at `size` points and `scale` pixels a point in `st`: [`MARK_STYLE`]'s uniforms
/// (`None` for a form not drawn yet). The target is `round(size × scale)` pixels square.
pub fn mark(which: Mark, size: f32, scale: f32, st: &MarkState) -> Option<Uniforms> {
    if !which.drawn() {
        return None;
    }
    let px = (size * scale).round().max(1.0);
    let mut u = Uniforms::default();
    u.set_resolution([px, px]);
    u.set_clocks(st.time, st.phase);
    let values = [
        f32::from(which.index()),
        size,
        samples_for(size) as f32,
        st.weights[0],
        st.weights[1],
        st.weights[2],
        st.weights[3],
        st.done_t,
        st.voice,
        st.pose[0],
        st.pose[1],
        st.pose[2],
        st.pose[3],
        0.0,
        0.0,
        -1.0,
    ];
    for (i, v) in values.into_iter().enumerate() {
        u.set_param(i, v);
    }
    Some(u)
}

/// What a slot draws this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkDraw {
    pub uniforms: Uniforms,
    /// Whether the slot's picture changes this frame: always while live, once per change at rest.
    pub redraw: bool,
}

/// Per slot id, the still a resting mark last drew (caustic draws an idle mark once): a host redraws a slot only when
/// [`MarkDraw::redraw`] says its picture would change.
#[derive(Debug, Default)]
pub struct Marks {
    held: HashMap<String, Vec<u32>>,
}

impl Marks {
    /// The mark in slot `id`: `live` is its driver's [`MarkDriver::needs_frame`].
    pub fn mark(
        &mut self,
        id: &str,
        which: Mark,
        size: f32,
        scale: f32,
        st: &MarkState,
        live: bool,
    ) -> Option<MarkDraw> {
        let uniforms = mark(which, size, scale, st)?;
        if live {
            self.held.remove(id);
            return Some(MarkDraw {
                uniforms,
                redraw: true,
            });
        }
        let key: Vec<u32> = uniforms
            .to_bytes()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b))
            .collect();
        let redraw = self.held.get(id) != Some(&key);
        if redraw {
            self.held.insert(id.to_string(), key);
        }
        Some(MarkDraw { uniforms, redraw })
    }

    /// Forgets a slot that is no longer shown.
    pub fn forget(&mut self, id: &str) {
        self.held.remove(id);
    }
}

/// The gem's and the ring's still in each state at 24 points 2x (48 px, straight alpha), packed from
/// `examples/mark_sheet.rs` (feature `stills`): for a host that shows a mark without a GPU of its own (the Admin's
/// Voice page). `None` for a form not packed.
#[cfg(feature = "stills")]
pub fn still_png(which: Mark, phase: MarkPhase) -> Option<&'static [u8]> {
    Some(match (which, phase) {
        (Mark::Gem, MarkPhase::Idle) => include_bytes!("../../stills/marks/gem-idle.png"),
        (Mark::Gem, MarkPhase::Thinking) => include_bytes!("../../stills/marks/gem-thinking.png"),
        (Mark::Gem, MarkPhase::Speaking) => include_bytes!("../../stills/marks/gem-speaking.png"),
        (Mark::Gem, MarkPhase::Done) => include_bytes!("../../stills/marks/gem-done.png"),
        (Mark::Ring, MarkPhase::Idle) => include_bytes!("../../stills/marks/ring-idle.png"),
        (Mark::Ring, MarkPhase::Thinking) => include_bytes!("../../stills/marks/ring-thinking.png"),
        (Mark::Ring, MarkPhase::Speaking) => include_bytes!("../../stills/marks/ring-speaking.png"),
        (Mark::Ring, MarkPhase::Done) => include_bytes!("../../stills/marks/ring-done.png"),
        _ => return None,
    })
}

/// The side of a packed mark still, pixels.
#[cfg(feature = "stills")]
pub const MARK_STILL_SIDE: u32 = 48;

// Any number of live marks in a host's own frame, each redrawn only when its picture changes.
#[cfg(feature = "wgpu")]
pub mod slots;

#[cfg(test)]
#[path = "../marks_tests.rs"]
mod tests;

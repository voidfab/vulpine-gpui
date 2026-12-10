//! Ambient backdrops behind the orb: slow, abstract scenes of light and colour that fill the orb's frame behind the
//! face, after design-language's ambient backdrops (uthree/design-language 0.4.0, `src/ambient`; Apache-2.0, the notice
//! is `libs/gpui/gpui-orb-styles/LICENSE-design-language`).
//!
//! - **Each scene is a style.** A [`Backdrop`] is an [`OrbStyle`] outside the orb registry (like [`crate::faces`]): a
//!   WGSL fragment on the prelude, assembled after `common.wgsl` (the scene's parameters, upstream's easing, noise,
//!   orbit and light), drawn by the one [`crate::render::StyleRenderer`] through its own generated entry point,
//!   [`BACKDROP_ENTRY`], which returns the whole frame, opaque. A host builds the renderer with
//!   `StyleRenderer::new_under` and draws it after the face, so the scene lands behind whatever the face left
//!   transparent. No orb picker, voice verb or remembered orb style meets a backdrop ([`crate::find`] never does).
//! - **The window-sway spring.** Moving or resizing the window leaves the scene behind for a moment and it swings back
//!   ([`Sway`], upstream's `sim.rs`), which each scene reads as parallax, nearer layers swinging further.
//! - **0 frames at rest.** The scene's clock drifts only while the host says the orb is active ([`BackdropIn::active`]:
//!   the face is not at rest); when it is not, the drift eases to a stop where the scene is (in a second and a half), and once the drift and the
//!   swing have settled [`BackdropFrame::settled`] is true and a host asks for no frame. Upstream drifts forever; a
//!   native window drawing nothing at rest is the house rule.
//! - **Reduce Motion** draws one still frame at the cycle's rest phase ([`REST`]) with no sway, settled at once.
//! - **Light and dark.** In a dark appearance the scene is light over the dark; in a light one, washes of colour over
//!   the light ground. Each scene brings its own palette for both ([`Backdrop::colors`]); a host may pass its own
//!   ([`BackdropColors`]).
//!
//! Three of upstream's ten scenes are here (Caustics, Aurora, Bloom); the others (Dunes, Solar, Galaxy, Jellyfish,
//! Shoal, Formation, Garden) join the same registry later. Upstream's pointer (the lens, the ripples, Aurora's
//! constellations) is left out: a backdrop behind the orb takes no pointer.

mod sway;

pub use sway::Sway;

use crate::{hex_rgb, ColorDef, OrbStyle, ParamDef, Provenance, Uniforms};

/// The cycle's phase drawn when motion is off (Reduce Motion), upstream's `REST`.
pub const REST: f32 = 0.12;

/// How quickly the drift eases in and out, per second (a second and a half to a stop).
const DRIFT_RATE: f32 = 4.0;

/// The longest gap between two frames taken as elapsed time.
const MAX_DT: f64 = 0.1;

/// The fragment entry point a backdrop is drawn through (the orbs' is the prelude's `fs`, a face's `fs_face`).
pub const BACKDROP_ENTRY: &str = "fs_backdrop";

/// The shared half every scene is assembled after (each scene's `frag` carries it; the tests hold them to it).
#[cfg(test)]
const COMMON: &str = include_str!("common.wgsl");

/// The schema every backdrop shares, by place: the cycle (0 to 1, the drive's own clock), the appearance, the sway.
static PARAMS: [ParamDef; 4] = [
    ParamDef::new("cycle", "Cycle", 0.0, 1.0, 0.001, REST),
    ParamDef::new("dark", "Dark", 0.0, 1.0, 1.0, 1.0),
    ParamDef::new("sway_x", "Sway across", -1.0, 1.0, 0.001, 0.0),
    ParamDef::new("sway_y", "Sway down", -1.0, 1.0, 0.001, 0.0),
];

/// The colours' keys, by place: the ground (lighter, deeper) and the four hues, warm end first.
pub const COLOR_KEYS: [&str; 6] = ["base", "deep", "hue_a", "hue_b", "hue_c", "hue_d"];

/// One ambient scene behind the orb.
#[derive(Debug, PartialEq)]
pub struct Backdrop {
    /// The registry's key (`caustics`); the style's id is `backdrop/<id>`.
    pub id: &'static str,
    /// The scene as a style: its fragment, the shared schema and its dark palette as the colours' defaults.
    pub style: OrbStyle,
    /// How long one cycle takes, seconds (upstream's period).
    pub period: f32,
    /// The ground in a light appearance, `[base, deep]` as `#rrggbb` (the hues are the same in both).
    pub light_ground: [&'static str; 2],
}

/// A backdrop's colours as display values (0 to 1): the ground and the four hues, warm end first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropColors {
    pub base: [f32; 3],
    pub deep: [f32; 3],
    pub hues: [[f32; 3]; 4],
}

impl Backdrop {
    /// The scene's own palette in a dark (`true`) or light appearance.
    pub fn colors(&self, dark: bool) -> BackdropColors {
        let at = |i: usize| {
            hex_rgb(self.style.colors[i].default).expect("a backdrop's colours are #rrggbb")
        };
        let ground = |i: usize| {
            if dark {
                at(i)
            } else {
                hex_rgb(self.light_ground[i]).expect("a backdrop's light ground is #rrggbb")
            }
        };
        BackdropColors {
            base: ground(0),
            deep: ground(1),
            hues: [at(2), at(3), at(4), at(5)],
        }
    }
}

macro_rules! backdrop {
    ($id:literal, $name:literal, $note:literal, $file:literal, $period:expr, [$base:literal, $deep:literal],
     [$a:literal, $b:literal, $c:literal, $d:literal], light: [$lbase:literal, $ldeep:literal]) => {
        Backdrop {
            id: $id,
            style: OrbStyle {
                id: concat!("backdrop/", $id),
                label: $name,
                name: $name,
                note: $note,
                provenance: Provenance::DesignLanguage($id),
                labs: true,
                frag: concat!(include_str!("common.wgsl"), "\n", include_str!($file)),
                params: &PARAMS,
                colors: &[
                    ColorDef::new("base", "Ground", $base),
                    ColorDef::new("deep", "Depth", $deep),
                    ColorDef::new("hue_a", "Warm", $a),
                    ColorDef::new("hue_b", "Second", $b),
                    ColorDef::new("hue_c", "Third", $c),
                    ColorDef::new("hue_d", "Cool", $d),
                ],
                presets: &[],
            },
            period: $period,
            light_ground: [$lbase, $ldeep],
        }
    };
}

/// Caustics: light through moving water, in a net of bright lines with coloured fringes over a deep floor.
pub static CAUSTICS: Backdrop = backdrop!(
    "caustics",
    "Caustics",
    "light through moving water, a net of bright lines with coloured fringes over a deep floor",
    "caustics.wgsl",
    32.0,
    ["#0f3a52", "#041019"],
    ["#ffe6a8", "#9ff7e0", "#4fd8ff", "#2a5bea"],
    light: ["#eaf6f8", "#b9d9e6"]
);

/// Aurora: curtains of light folding slowly over a night sky, mirrored in still water.
pub static AURORA: Backdrop = backdrop!(
    "aurora",
    "Aurora",
    "curtains of light folding slowly over a night sky, mirrored in still water",
    "aurora.wgsl",
    40.0,
    ["#1b2a44", "#050913"],
    ["#ffd38a", "#7cf0b0", "#b48cff", "#3fd2c7"],
    light: ["#eef2f7", "#c9d6ea"]
);

/// Bloom: great clouds of colour drifting and melting together under a frosted sheen.
pub static BLOOM: Backdrop = backdrop!(
    "bloom",
    "Bloom",
    "great clouds of colour drifting and melting together under a frosted sheen",
    "bloom.wgsl",
    36.0,
    ["#1a1530", "#07060f"],
    ["#ffb36b", "#ff6f91", "#9b6bff", "#3d7bff"],
    light: ["#f6f1ec", "#e3dbe8"]
);

/// Every backdrop, in the order a picker offers them (upstream's order).
pub static BACKDROPS: [&Backdrop; 3] = [&AURORA, &BLOOM, &CAUSTICS];

/// The backdrop with this id (`caustics`, or the style's `backdrop/caustics`).
pub fn find(id: &str) -> Option<&'static Backdrop> {
    BACKDROPS
        .iter()
        .copied()
        .find(|b| b.id == id || b.style.id == id)
}

/// The backdrop a person names: its plain name or its id, any case, surrounding space ignored.
pub fn find_named(word: &str) -> Option<&'static Backdrop> {
    let word = word.trim();
    BACKDROPS.iter().copied().find(|b| {
        b.style.name.eq_ignore_ascii_case(word)
            || b.id.eq_ignore_ascii_case(word)
            || b.style.id.eq_ignore_ascii_case(word)
    })
}

/// Every id, in order.
pub fn ids() -> impl Iterator<Item = &'static str> {
    BACKDROPS.iter().map(|b| b.id)
}

/// The backdrop `style` is, when it is one (by identity).
pub fn of(style: &OrbStyle) -> Option<&'static Backdrop> {
    BACKDROPS
        .iter()
        .copied()
        .find(|b| std::ptr::eq(&b.style, style))
}

/// The entry point a backdrop's shader ends with: the whole frame, opaque, unclipped.
pub(crate) fn entry_wgsl() -> String {
    format!(
        "\n// The backdrop's entry point (generated): the whole frame, unclipped.\n@fragment\nfn {BACKDROP_ENTRY}(v: OrbVOut) -> @location(0) vec4f {{\n    return orb(vec2f(v.pos.x, u.res.y - v.pos.y));\n}}\n"
    )
}

/// What a backdrop is drawn from this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropIn {
    /// A dark appearance (light over the dark) or a light one (washes of colour over the light).
    pub dark: bool,
    /// Where the window is on the screen, logical points, y down (the sway spring reads its moves).
    pub origin: [f32; 2],
    /// Whether the orb in front is active (its face not at rest): only then does the scene drift.
    pub active: bool,
    /// Reduce Motion: one still frame at [`REST`], no sway.
    pub reduced_motion: bool,
    /// The host's own palette; `None` is the scene's own for the appearance.
    pub colors: Option<BackdropColors>,
}

impl Default for BackdropIn {
    fn default() -> Self {
        BackdropIn {
            dark: true,
            origin: [0.0, 0.0],
            active: false,
            reduced_motion: false,
            colors: None,
        }
    }
}

/// One frame of a backdrop: its uniform block and whether it is at rest (a host asks for no frame for it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BackdropFrame {
    pub uniforms: Uniforms,
    pub settled: bool,
}

/// A backdrop's motion from frame to frame: its clock, the drift that runs it and the window's sway.
#[derive(Clone, Debug)]
pub struct BackdropDrive {
    backdrop: &'static Backdrop,
    /// The cycle's phase, 0 to 1.
    cycle: f32,
    /// How fast the clock runs, 0 (at rest) to 1 (the scene's own period).
    drift: f32,
    sway: Sway,
    last: Option<f64>,
}

impl BackdropDrive {
    /// A drive for `backdrop`, at rest at the cycle's rest phase.
    pub fn new(backdrop: &'static Backdrop) -> BackdropDrive {
        BackdropDrive {
            backdrop,
            cycle: REST,
            drift: 0.0,
            sway: Sway::default(),
            last: None,
        }
    }

    pub fn backdrop(&self) -> &'static Backdrop {
        self.backdrop
    }

    /// Shows another scene; the clock, the drift and the swing carry over.
    pub fn set_backdrop(&mut self, backdrop: &'static Backdrop) {
        self.backdrop = backdrop;
    }

    /// The cycle's phase, 0 to 1.
    pub fn cycle(&self) -> f32 {
        self.cycle
    }

    /// Lets go of the window's place and any swing, so the next step starts from where the window is: a window shown
    /// again somewhere else does not swing the scene for the distance it travelled while hidden.
    pub fn reset_sway(&mut self) {
        self.sway.reset();
    }

    /// One frame at `now` (seconds) for a target of `res` pixels at `scale` pixels a point.
    pub fn step(
        &mut self,
        input: &BackdropIn,
        now: f64,
        res: [f32; 2],
        scale: f32,
    ) -> BackdropFrame {
        let dt = self
            .last
            .map_or(0.0, |last| (now - last).clamp(0.0, MAX_DT) as f32);
        self.last = Some(now);
        let scale = scale.max(f32::EPSILON);
        let size = [res[0] / scale, res[1] / scale];
        let (cycle, sway, settled) = if input.reduced_motion {
            // The still is the rest phase, and the clock waits there: Reduce Motion turned off again drifts on from
            // the still a person saw, never from where the clock had got to before.
            self.sway.reset();
            self.drift = 0.0;
            self.cycle = REST;
            (REST, [0.0, 0.0], true)
        } else {
            self.sway.step(dt, input.origin, size);
            let target = if input.active { 1.0 } else { 0.0 };
            self.drift += (target - self.drift) * (1.0 - (-DRIFT_RATE * dt).exp());
            if (target - self.drift).abs() < 0.002 {
                self.drift = target;
            }
            self.cycle =
                (self.cycle + dt * self.drift / self.backdrop.period.max(1.0)).rem_euclid(1.0);
            let settled = self.drift == 0.0 && !self.sway.moving();
            (self.cycle, self.sway.offset(size), settled)
        };
        let mut uniforms = Uniforms::default();
        uniforms.set_resolution(res);
        uniforms.set_still(input.reduced_motion);
        for (i, value) in [cycle, if input.dark { 1.0 } else { 0.0 }, sway[0], sway[1]]
            .into_iter()
            .enumerate()
        {
            uniforms.set_param(i, value);
        }
        let colors = input
            .colors
            .unwrap_or_else(|| self.backdrop.colors(input.dark));
        for (i, rgb) in [colors.base, colors.deep]
            .into_iter()
            .chain(colors.hues)
            .enumerate()
        {
            uniforms.set_color(i, rgb);
        }
        BackdropFrame { uniforms, settled }
    }
}

/// The shared half's text (the tests hold every scene to it).
#[cfg(test)]
pub(crate) fn common_wgsl() -> &'static str {
    COMMON
}

#[cfg(test)]
#[path = "../backdrop_tests.rs"]
mod tests;

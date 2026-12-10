//! The generating look: a loader that becomes the picture. While a picture is on its way a card shows a pixel mosaic of
//! a slowly moving colour field; when the bytes arrive the mosaic is recoloured from the picture itself (its colours
//! matched to the field's slots by luminance rank, [`palette_from_image`]) and resolves into it: the picture fills in
//! through a mask read from the live field, its cells first as chunky blocks of the picture's own colour that drop out,
//! cell by cell, to the full picture. At the end the card is the picture, pixel for pixel, and asks for no frame.
//!
//! After img-fx (MIT, Copyright (c) 2026 Jakub Antalik; the notice is LICENSE-img-fx beside this crate): its colour
//! field and 26 effects ([`field`]), its mosaic (a cell size in points, so a large card gets more cells and not larger
//! ones), its presets (Chromium Flow, Nebula, Gradient Sweep, dark and light), its reveal (the mask from the live
//! field, the per-cell drop-out, the flicker on the edge) and its palette sampling. Re-derived for GPUI:
//!
//! - **CPU field, GPU quads.** img-fx's heavy pass was already one evaluation per cell; [`frame::Mosaic`] runs it on
//!   the CPU (a few hundred cells a frame) and a card draws each cell as two quads ([`view`]), so a card needs no
//!   shader, no device and no surface, and the same code draws on macOS, iOS and the web.
//! - **The reveal's orders are cellfx's** (vulpine_gpui_motion::cellfx): the field mask is `cellfx::alpha` with a cell's
//!   place at one minus its nearness to the preset's mask colour, the drop-out is a `cellfx::Spread::Shuffle` order,
//!   and Gradient Sweep's reveal is a `cellfx::Spread::Diagonal`. Every cell is off at progress 0 and the whole
//!   picture at 1 ([`frame::Mosaic::whole`]).
//! - **Rest.** A card asks for frames while it loads (10 a second, img-fx's cap) and while it resolves (30 a
//!   second), and none once the picture stands ([`Card::wake`]). Under Reduce Motion the mosaic is a still and the
//!   picture arrives by a plain fade.
//!
//! Plain data and GPUI only: no window type of any app, no vulpine type.

pub mod compose;
pub mod field;
pub mod frame;
pub mod palette;
pub mod presets;
pub mod view;

pub use frame::{Card, Mosaic, Phase};
pub use palette::{palette_from_image, Sampled};
pub use presets::Polarity;

/// A colour as GLSL holds it: three channels, 0 to 1 in the shader's own (sRGB-encoded) space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Rgb {
    pub const BLACK: Rgb = Rgb::new(0.0, 0.0, 0.0);

    pub const fn new(r: f32, g: f32, b: f32) -> Rgb {
        Rgb { r, g, b }
    }

    /// `0xRRGGBB`.
    pub const fn hex(rgb: u32) -> Rgb {
        Rgb::new(
            ((rgb >> 16) & 0xff) as f32 / 255.0,
            ((rgb >> 8) & 0xff) as f32 / 255.0,
            (rgb & 0xff) as f32 / 255.0,
        )
    }

    /// From 8-bit channels.
    pub fn from_u8(c: [u8; 3]) -> Rgb {
        Rgb::new(
            f32::from(c[0]) / 255.0,
            f32::from(c[1]) / 255.0,
            f32::from(c[2]) / 255.0,
        )
    }

    /// To 8-bit channels, clamped and rounded.
    pub fn to_u8(self) -> [u8; 3] {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        [q(self.r), q(self.g), q(self.b)]
    }

    /// Rec. 601 luma (img-fx's `0.299, 0.587, 0.114`).
    pub fn luma(self) -> f32 {
        0.299 * self.r + 0.587 * self.g + 0.114 * self.b
    }

    pub fn dot(self, o: Rgb) -> f32 {
        self.r * o.r + self.g * o.g + self.b * o.b
    }

    pub fn normalized(self) -> Rgb {
        let l = self.dot(self).sqrt();
        if l > 0.0 {
            self * (1.0 / l)
        } else {
            self
        }
    }

    /// `self` toward `o` by `t`.
    pub fn mix(self, o: Rgb, t: f32) -> Rgb {
        self + (o - self) * t
    }

    /// Each channel clamped into 0..1.
    pub fn clamped(self) -> Rgb {
        Rgb::new(
            self.r.clamp(0.0, 1.0),
            self.g.clamp(0.0, 1.0),
            self.b.clamp(0.0, 1.0),
        )
    }
}

impl std::ops::Add for Rgb {
    type Output = Rgb;
    fn add(self, o: Rgb) -> Rgb {
        Rgb::new(self.r + o.r, self.g + o.g, self.b + o.b)
    }
}

impl std::ops::Sub for Rgb {
    type Output = Rgb;
    fn sub(self, o: Rgb) -> Rgb {
        Rgb::new(self.r - o.r, self.g - o.g, self.b - o.b)
    }
}

impl std::ops::Mul<f32> for Rgb {
    type Output = Rgb;
    fn mul(self, k: f32) -> Rgb {
        Rgb::new(self.r * k, self.g * k, self.b * k)
    }
}

/// img-fx's 26 effects (its shader's `u_effect` branches, in their order). img-fx names three (Chromium Flow, Nebula,
/// Gradient Sweep); the other names are this port's, after what each draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Effect {
    SineDrift,
    Interference,
    DomainWarp,
    Ripple,
    Marble,
    AuroraBands,
    Blobs,
    GaussianGlow,
    Fluid,
    Caustics,
    Ribbons,
    Nebula,
    Folds,
    Lava,
    Vortex,
    Clouds,
    Curtains,
    Smoke,
    Metaballs,
    Spiral,
    Relief,
    Ridges,
    ChromiumFlow,
    Streaks,
    SevenInks,
    GradientSweep,
}

impl Effect {
    /// Every effect, in img-fx's index order.
    pub const ALL: [Effect; 26] = [
        Effect::SineDrift,
        Effect::Interference,
        Effect::DomainWarp,
        Effect::Ripple,
        Effect::Marble,
        Effect::AuroraBands,
        Effect::Blobs,
        Effect::GaussianGlow,
        Effect::Fluid,
        Effect::Caustics,
        Effect::Ribbons,
        Effect::Nebula,
        Effect::Folds,
        Effect::Lava,
        Effect::Vortex,
        Effect::Clouds,
        Effect::Curtains,
        Effect::Smoke,
        Effect::Metaballs,
        Effect::Spiral,
        Effect::Relief,
        Effect::Ridges,
        Effect::ChromiumFlow,
        Effect::Streaks,
        Effect::SevenInks,
        Effect::GradientSweep,
    ];

    /// img-fx's index (its shader's `u_effect`).
    pub fn index(self) -> usize {
        Effect::ALL.iter().position(|e| *e == self).unwrap_or(0)
    }

    /// The effect at img-fx's index, if there is one.
    pub fn from_index(index: usize) -> Option<Effect> {
        Effect::ALL.get(index).copied()
    }

    /// Its name, for a label or a still's file name.
    pub fn name(self) -> &'static str {
        match self {
            Effect::SineDrift => "Sine Drift",
            Effect::Interference => "Interference",
            Effect::DomainWarp => "Domain Warp",
            Effect::Ripple => "Ripple",
            Effect::Marble => "Marble",
            Effect::AuroraBands => "Aurora Bands",
            Effect::Blobs => "Blobs",
            Effect::GaussianGlow => "Gaussian Glow",
            Effect::Fluid => "Fluid",
            Effect::Caustics => "Caustics",
            Effect::Ribbons => "Ribbons",
            Effect::Nebula => "Nebula",
            Effect::Folds => "Folds",
            Effect::Lava => "Lava",
            Effect::Vortex => "Vortex",
            Effect::Clouds => "Clouds",
            Effect::Curtains => "Curtains",
            Effect::Smoke => "Smoke",
            Effect::Metaballs => "Metaballs",
            Effect::Spiral => "Spiral",
            Effect::Relief => "Relief",
            Effect::Ridges => "Ridges",
            Effect::ChromiumFlow => "Chromium Flow",
            Effect::Streaks => "Streaks",
            Effect::SevenInks => "Seven Inks",
            Effect::GradientSweep => "Gradient Sweep",
        }
    }

    /// Its name in lower case with dashes (a file name).
    pub fn slug(self) -> String {
        self.name().to_lowercase().replace(' ', "-")
    }
}

/// img-fx's easing keys (its tween table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ease {
    Linear,
    Smoothstep,
    OutCubic,
    OutQuint,
    InOutCubic,
    OutExpo,
    OutBack,
}

impl Ease {
    /// The curve at `t`, clamped into 0..1 first.
    pub fn at(self, t: f32) -> f32 {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        match self {
            Ease::Linear => t,
            Ease::Smoothstep => t * t * (3.0 - 2.0 * t),
            Ease::OutCubic => 1.0 - (1.0 - t).powi(3),
            Ease::OutQuint => 1.0 - (1.0 - t).powi(5),
            Ease::InOutCubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Ease::OutExpo => {
                if t >= 1.0 {
                    1.0
                } else {
                    1.0 - 2f32.powf(-10.0 * t)
                }
            }
            Ease::OutBack => {
                let c = 1.701_58;
                1.0 + (c + 1.0) * (t - 1.0).powi(3) + c * (t - 1.0).powi(2)
            }
        }
    }
}

/// Where the reveal's mask comes from (img-fx's `maskShape`, the shapes its presets use).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mask {
    /// The cells nearest palette slot `n` (0 to 4) in the live field go first (`shaderColorN`).
    FieldColor(usize),
    /// A band from the top-left corner to the bottom-right (`gradientSweep`).
    Sweep,
}

/// One preset in one theme: the field's parameters, the mosaic's and the reveal's (img-fx's preset mode).
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub effect: Effect,
    /// The field's seven palette slots (the effects read the first five, Seven Inks all seven).
    pub colors: [Rgb; 7],
    pub alphas: [f32; 7],
    /// The card's ground behind the mosaic.
    pub card_bg: Rgb,
    pub speed: f32,
    pub intensity: f32,
    pub scale: f32,
    /// The drift's angle, radians.
    pub direction: f32,
    pub softness: f32,
    pub distortion: f32,
    pub complexity: f32,
    pub shape: f32,
    /// Gradient Sweep's cell flicker, and the reveal edge's (0 for none).
    pub flicker: f32,
    pub vignette: f32,
    pub vig_opacity: f32,
    pub blur: f32,
    pub highlight: f32,
    pub shader_opacity: f32,
    pub sweep_ease: u8,
    /// The mosaic: cell size (0 to 1: `6 + 74 x` cells across a 320-point card), the gap, the cell's and the
    /// gap's opacity, the highlight's swell, the edge fade (points) and its strength.
    pub cell_size: f32,
    pub gap: f32,
    pub dot_opacity: f32,
    pub hl_scale: f32,
    pub fill_opacity: f32,
    pub edge_fade: f32,
    pub fade_str: f32,
    /// The reveal: the mask's seconds and curve, its source and edge softness; the drop-out's seconds and curve.
    pub reveal_secs: f32,
    pub reveal_ease: Ease,
    pub mask: Mask,
    pub mask_softness: f32,
    pub drop_secs: f32,
    pub drop_ease: Ease,
}

impl Params {
    /// The same preset drawing another effect (a showcase of every variant over one palette).
    pub fn with_effect(mut self, effect: Effect) -> Params {
        self.effect = effect;
        self
    }

    /// The same preset on another ground (a host's card colour): every slot that was the preset's own ground follows
    /// it, as img-fx's card-linked colours do, so the preset's dark or light cells stay the ground's.
    pub fn on_ground(mut self, ground: Rgb) -> Params {
        let old = self.card_bg.to_u8();
        for slot in &mut self.colors {
            if slot.to_u8() == old {
                *slot = ground;
            }
        }
        self.card_bg = ground;
        self
    }

    /// Seconds from the bytes' arrival until the picture stands alone.
    pub fn settle_secs(&self) -> f32 {
        self.reveal_secs.max(self.drop_secs).max(0.0)
    }
}

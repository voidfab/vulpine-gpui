//! img-fx's three presets, each dark and light (src/presets/: pixels-organic, pixels-mechanic, sweep-gradient), as
//! [`Params`]. The values are the preset files'; the direction is turned into radians.

use super::{Ease, Effect, Mask, Params, Rgb};

/// The card's theme, which picks a preset's mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Polarity {
    Dark,
    Light,
}

fn colors(hex: [u32; 7]) -> [Rgb; 7] {
    hex.map(Rgb::hex)
}

/// The fields every preset shares (img-fx's pixel mosaic, its reveal timings), dark.
fn base(effect: Effect, theme: Polarity) -> Params {
    let dark = theme == Polarity::Dark;
    Params {
        effect,
        colors: [Rgb::BLACK; 7],
        alphas: [1.0; 7],
        card_bg: Rgb::hex(if dark { 0x0f0f0f } else { 0xf5f5f5 }),
        speed: 0.3,
        intensity: if dark { 1.0 } else { 0.85 },
        scale: 1.0,
        direction: 0.0,
        softness: 0.76,
        distortion: 0.3,
        complexity: 0.2,
        shape: 0.52,
        flicker: 0.0,
        vignette: if dark { 0.26 } else { 0.0 },
        vig_opacity: if dark { 1.0 } else { 0.0 },
        blur: 1.0,
        highlight: 0.2,
        shader_opacity: 1.0,
        sweep_ease: 0,
        cell_size: 0.22,
        gap: 0.14,
        dot_opacity: 0.68,
        hl_scale: 0.8,
        fill_opacity: if dark { 0.44 } else { 0.18 },
        edge_fade: if dark { 24.0 } else { 20.0 },
        fade_str: 1.0,
        reveal_secs: 3.0,
        reveal_ease: Ease::OutCubic,
        mask: Mask::FieldColor(3),
        mask_softness: 0.5,
        drop_secs: 2.65,
        drop_ease: Ease::OutCubic,
    }
}

/// pixels-organic: Chromium Flow, organic chrome ridges (img-fx's default).
pub fn chromium_flow(theme: Polarity) -> Params {
    let mut p = base(Effect::ChromiumFlow, theme);
    match theme {
        Polarity::Dark => {
            p.colors = colors([
                0x0f0f0f, 0x4a4949, 0xb9b9b9, 0x0f0f0f, 0xd8d8d8, 0x0f0f0f, 0x2f2f2f,
            ]);
            p.highlight = 0.2;
        }
        Polarity::Light => {
            p.colors = colors([
                0xe3e3e3, 0xffffff, 0xf5f5f5, 0xf5f5f5, 0x080808, 0xf5f5f5, 0xf5f5f5,
            ]);
            p.direction = 25f32.to_radians();
            p.highlight = 0.7;
            p.drop_secs = 2.55;
        }
    }
    p
}

/// pixels-mechanic: Nebula, a structured, grid-locked mosaic.
pub fn nebula(theme: Polarity) -> Params {
    let mut p = base(Effect::Nebula, theme);
    p.flicker = 0.5;
    match theme {
        Polarity::Dark => {
            p.colors = colors([
                0x949494, 0x2d2d2d, 0x333333, 0x3a3a3a, 0x0b0b0b, 0x060606, 0x2f2f2f,
            ]);
            p.speed = 0.7;
            p.scale = 1.4;
            p.highlight = 0.32;
        }
        Polarity::Light => {
            p.colors = colors([
                0xe0e0e0, 0xfdfdfd, 0xf2f2f2, 0x0a0a0a, 0xdcdcdc, 0xf5f5f5, 0xf5f5f5,
            ]);
            p.direction = 25f32.to_radians();
            p.speed = 0.55;
            p.scale = 0.9;
            p.highlight = 0.92;
            p.mask = Mask::FieldColor(2);
            p.drop_secs = 2.6;
        }
    }
    p
}

/// sweep-gradient: a diagonal band sweeping top left to bottom right with a flicker per cell.
pub fn gradient_sweep(theme: Polarity) -> Params {
    let mut p = base(Effect::GradientSweep, theme);
    p.speed = 2.65;
    p.flicker = 0.5;
    p.sweep_ease = 1;
    p.mask = Mask::Sweep;
    match theme {
        Polarity::Dark => {
            p.colors = colors([
                0x0f0f0f, 0x0f0f0f, 0x282828, 0x3a3a3a, 0x525252, 0x0f0f0f, 0x0f0f0f,
            ]);
            p.highlight = 0.32;
        }
        Polarity::Light => {
            p.colors = colors([
                0xf5f5f5, 0xf5f5f5, 0xededed, 0xeaeaea, 0xd2d2d2, 0xf5f5f5, 0xf5f5f5,
            ]);
            p.highlight = 0.92;
            p.drop_secs = 2.6;
        }
    }
    p
}

/// The three presets by img-fx's names.
pub fn by_name(name: &str, theme: Polarity) -> Option<Params> {
    match name {
        "pixels-organic" | "chromium-flow" => Some(chromium_flow(theme)),
        "pixels-mechanic" | "nebula" => Some(nebula(theme)),
        "sweep-gradient" | "gradient-sweep" => Some(gradient_sweep(theme)),
        _ => None,
    }
}

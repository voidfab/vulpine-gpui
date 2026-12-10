//! beam-spec.json decoded (Libraries.dev border-beam's `BeamSpec.swift`, MIT, Copyright (c) 2026 Jakub Antalik): the
//! platform-neutral spec the web library generates, one spec for every host. Nothing visual is hard-coded beside it:
//! palettes, presets, stops, blurs and durations all come from here. The fields the beam draws (the rotate family,
//! `sm` and `md`) are typed; the rest of the file (line, pulse) decodes and is ignored.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::Deserialize;

/// The upstream spec, byte for byte (`packages/border-beam/spec/beam-spec.json`, spec 1.0.0 from border-beam 1.3.0).
pub const SPEC_JSON: &str = include_str!("../../fixtures/beam-spec.json");

/// The decoded spec (the families the beam draws).
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BeamSpec {
    pub spec_version: String,
    pub defaults: Defaults,
    pub size_presets: BTreeMap<String, SizeConfig>,
    pub size_theme_presets: BTreeMap<String, BTreeMap<String, ThemeColors>>,
    pub palettes: Palettes,
    pub rotate: Rotate,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Defaults {
    pub duration: Durations,
    pub hue_range: f32,
    pub brightness_fallback: f32,
    pub fade_in_seconds: f32,
    pub fade_out_seconds: f32,
    pub rotate_hue_shift_period: f32,
    pub mono_opacity_multiplier: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct Durations {
    pub line: f32,
    pub pulse: f32,
    pub rotate: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SizeConfig {
    pub border_radius: f32,
    pub border_width: f32,
    pub width: Option<f32>,
    pub height: Option<f32>,
}

/// One size's look on one theme: the three layers' opacities, the inset shadow (a CSS colour), saturation and
/// brightness (`None`: the spec's fallback).
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThemeColors {
    pub stroke_opacity: f32,
    pub inner_opacity: f32,
    pub bloom_opacity: f32,
    pub inner_shadow: String,
    pub saturation: f32,
    pub brightness: Option<f32>,
}

/// A CSS radial-gradient blob: its colour, its centre (`"x% y%"` of the element, may run outside) and its radii
/// (`"Wpx Hpx"`).
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct GradientBlob {
    pub color: String,
    pub pos: String,
    pub size: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct BorderPalette {
    pub border: Vec<GradientBlob>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SmallPalette {
    pub border: Vec<GradientBlob>,
    pub inner: Vec<GradientBlob>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Palettes {
    pub border: BTreeMap<String, BorderPalette>,
    pub small: BTreeMap<String, SmallPalette>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InnerGradientDerivation {
    pub size_scale: f32,
    pub alpha: f32,
    pub mono_alpha: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub struct InnerShadowBlur {
    pub md: f32,
    pub sm: f32,
}

/// The rotate family: conic stops as `[percent, alpha]` pairs (on white for dark, on black for light), the beam
/// window, the inner glow's derivation and edge fade, the inset shadow's blur and the bloom's.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Rotate {
    pub white_gradient_stops: BTreeMap<String, Vec<[f32; 2]>>,
    pub bloom_gradient_stops: BTreeMap<String, Vec<[f32; 2]>>,
    pub beam_mask_stops: Vec<[f32; 2]>,
    pub small_mask_stops: Vec<[f32; 2]>,
    pub inner_gradient_derivation: InnerGradientDerivation,
    pub inner_edge_mask_px: f32,
    pub inner_shadow_blur: InnerShadowBlur,
    pub bloom_blur_px: f32,
}

impl BeamSpec {
    /// A spec from its JSON text.
    pub fn from_json(text: &str) -> Result<BeamSpec, String> {
        serde_json::from_str(text).map_err(|e| format!("beam-spec.json: {e}"))
    }

    /// The bundled spec, decoded once.
    pub fn bundled() -> &'static BeamSpec {
        static SPEC: OnceLock<BeamSpec> = OnceLock::new();
        SPEC.get_or_init(|| {
            BeamSpec::from_json(SPEC_JSON).expect("the bundled beam-spec.json decodes")
        })
    }
}

/// A colour from the spec's CSS strings, straight (not premultiplied), 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CssColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl CssColor {
    pub const CLEAR: CssColor = CssColor {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };

    /// `"rgb(r, g, b)"`, `"rgba(r, g, b, a)"` or `"transparent"`; anything else is `None`.
    pub fn css(text: &str) -> Option<CssColor> {
        let s = text.trim();
        if s == "transparent" {
            return Some(CssColor::CLEAR);
        }
        let body = s
            .strip_prefix("rgba(")
            .or_else(|| s.strip_prefix("rgb("))?
            .strip_suffix(')')?;
        let nums: Vec<f32> = body
            .split(',')
            .map(|n| n.trim().parse::<f32>())
            .collect::<Result<_, _>>()
            .ok()?;
        if !(3..=4).contains(&nums.len()) {
            return None;
        }
        Some(CssColor {
            r: nums[0] / 255.0,
            g: nums[1] / 255.0,
            b: nums[2] / 255.0,
            a: nums.get(3).copied().unwrap_or(1.0),
        })
    }

    pub fn rgb(&self) -> [f32; 3] {
        [self.r, self.g, self.b]
    }
}

/// `"33% -7.4%"` as `[0.33, -0.074]`.
pub fn parse_percent_pair(text: &str) -> [f32; 2] {
    pair(text, "%").map(|v| v / 100.0)
}

/// `"70px 40px"` as `[70, 40]`.
pub fn parse_pixel_pair(text: &str) -> [f32; 2] {
    pair(text, "px")
}

/// Two numbers with a unit each, separated by a space; `[0, 0]` when the text is not that (as upstream's parsers).
fn pair(text: &str, unit: &str) -> [f32; 2] {
    let parts: Vec<&str> = text.split_whitespace().collect();
    let num = |s: &str| s.trim_end_matches(unit).parse::<f32>().unwrap_or(0.0);
    match parts.as_slice() {
        [a, b] => [num(a), num(b)],
        _ => [0.0; 2],
    }
}

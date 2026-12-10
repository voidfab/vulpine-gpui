//! Material dynamic color: HCT, tonal palettes and seed-generated schemes, the engine behind [`super::scheme`].
//!
//! Google's [material-color-utilities] at commit `bd811e4ca2ab94c4ce3cadc89c19b1820b9704b3` (Apache-2.0,
//! `LICENSE-material-color-utilities` beside the crate), as gpui-kit-material ported it to Rust (MIT, Copyright (c)
//! 2026 mizorewww, `LICENSE-gpui-kit-material` beside the crate). Each file keeps its notice and states that it was
//! modified. The kit's own seed scheme (its `Scheme` and theme types) is not taken: [`super::scheme`] is written here.
//!
//! Not ported upstream: the image quantizers and score (schemes start from a known seed), the watch platform and the CMF
//! variant, the deprecated `CorePalette` and `Scheme` classes, and multiple source colors.
//!
//! [material-color-utilities]: https://github.com/material-foundation/material-color-utilities

pub mod blend;
mod color;
pub mod contrast;
mod dislike;
mod hct;
mod palette;
mod scheme;
mod solver;
mod spec_2021;
mod spec_2025;
mod temperature;
pub mod utils;

pub(crate) use color::{foreground_tone, with_tone_memo};
pub use color::{ContrastCurve, DynamicRole};
pub use dislike::{fix_if_disliked, is_disliked};
pub use hct::{Cam16, Hct, ViewingConditions};
pub use palette::TonalPalette;
pub use scheme::{DynamicScheme, SpecVersion, Variant};
pub use temperature::{raw_temperature, TemperatureCache};

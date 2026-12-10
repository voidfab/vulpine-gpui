//! Cards drawn in GPUI on the native kit (the library half): what a card is made of and how it is lit, over plain look
//! tokens and plain numbers. No card format lives here: a host that draws a card format builds its frames and blocks
//! from these parts.
//!
//! - [`look`]: the panel looks (graphite, field kit, porcelain, and Fox), as tokens and a few shape flags;
//! - [`material`]: what a card or a button is made of (flat, glass, bevel, well, neumorphic, clay, chrome), static
//!   quads painted inside its bounds, chosen beside the look;
//! - [`paint`]: the painters a card's parts are drawn with (text runs, chips, dots, rects, rings, polylines, icons);
//! - [`glamour`]: the lit pictures a block's bars become where a host has a stage, and the parts they are made of (the
//!   stage, the arrival, the program, the value tween); [`lit`] builds them from a look and a block's numbers;
//!   [`staged`] is what they wear on a stage (the palette, the tiles' shape, the dress);
//! - [`beam`]: the border beam, a light travelling a card's border;
//! - [`motion`]: the card's entrance on libs/gpui/gpui-motion's stepper (frames only while a card moves);
//! - [`fonts`]: the wasm font map, the panel faces that can ship (Inter, JetBrains Mono) bundled and resolved by name,
//!   for a build where CoreText's SF is absent;
//! - [`format`], [`tone`], [`icons`]: numbers and units as words, the tones a look colors, a line icon's document.
//!
//! A sibling crate of libs/gpui/gpui-components, not a module in it: the kit is the toolkit layer every GPUI window
//! takes; the cards are a content renderer on it. It links the kit's GPUI (`vulpine_gpui_components::gpui`), never a second
//! copy.

pub use vulpine_gpui_components::gpui;

// The border beam, a light travelling a card's border, decoded from Libraries.dev border-beam's spec.
pub mod beam;
pub mod fonts;
pub mod format;
pub mod glamour;
pub mod icons;
pub mod lit;
pub mod look;
pub mod material;
pub mod motion;
pub mod paint;
// What a card's pictures wear on a glamour stage (the palette, the tiles' shape, the dress).
#[cfg(all(feature = "glamour", target_os = "macos"))]
pub mod staged;
pub mod tone;

pub use look::{CardLook, PanelLook};
pub use material::Material;
pub use motion::CardEntrance;

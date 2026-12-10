//! Glamour: the craft the forecast and the heatmap cards had to themselves in the conversation window, as parts any
//! card block and any window can wear.
//!
//! | part | what |
//! |---|---|
//! | the surface | one fragment program in GPUI's frame: the kit's `surface3d::program_frame` (a `Program`, a `Programmed` snapshot), under the chart and under [`shine`] |
//! | the choreography | the kit's `surface3d::arrival::Arrival`: arrive once when first seen, move once to a new body, rest at 0 frames, whole at once under Reduce Motion |
//! | [`stage`] | a window's pictures: one view per place, stepped by the card that draws it, the pointer's lift, the hooks a host counts frames with |
//! | [`picture`] and [`shine`] | the lit pictures (ribbon, rail, comet, gauge) as plain data, and the program that draws them: depth, light, a leading edge |
//! | [`tween`] | a value word counted from an old number to a new one while its picture moves |
//! | [`paint`] | a look's tokens as the lit pictures' colors |
//!
//! The block drawers ask for a picture through [`Spots`] ([`crate::blocks`]'s `_with` drawers): a host with a stage
//! answers with the picture's element, and a host without one (the card gallery, the web build, a window whose Shader
//! switch is off) answers nothing and the block paints its flat bar, as before.
//!
//! Library-shaped: no protocol type and no vulpine type in this module or under it; [`picture`] and [`tween`] are
//! std only and build everywhere, [`stage`] and [`shine`] need the kit's `surface3d` (feature `glamour`, macOS).

pub mod picture;
pub mod tween;

#[cfg(all(feature = "glamour", target_os = "macos"))]
pub mod shine;
#[cfg(all(feature = "glamour", target_os = "macos"))]
pub mod stage;

use crate::gpui::AnyElement;
use crate::look::PanelTokens;
use picture::{rgb, Paint, Picture};

/// A look's tokens as a lit picture's colors: it sits in the card's well.
pub fn paint(look: &PanelTokens) -> Paint {
    Paint {
        ground: rgb(look.well),
        track: rgb(look.mark_soft),
        hairline: rgb(look.hairline),
        ink: rgb(look.ink),
        quiet: rgb(look.quiet),
    }
}

/// A picture a block asked for, as placed by the host.
pub struct Spotted {
    /// The picture, filling its parent (the block gives it its node, its name and [`Picture::height`]).
    pub element: AnyElement,
    /// While the picture slides from a body it replaced: that body and how far the move has run (0..=1, eased), for
    /// the value words beside it ([`tween::value_tween`]).
    pub moved: Option<(Picture, f32)>,
}

/// Where a block's pictures come from: `slot` numbers a block's pictures (a comparison's rows, a stats block's
/// tiles; 0 for a block with one). `None`: the block paints its flat drawing.
pub trait Spots {
    fn spot(&self, slot: usize, picture: Picture) -> Option<Spotted>;
}

/// No pictures: every block paints its flat drawing.
pub struct Flat;

impl Spots for Flat {
    fn spot(&self, _: usize, _: Picture) -> Option<Spotted> {
        None
    }
}

impl<F: Fn(usize, Picture) -> Option<Spotted>> Spots for F {
    fn spot(&self, slot: usize, picture: Picture) -> Option<Spotted> {
        self(slot, picture)
    }
}

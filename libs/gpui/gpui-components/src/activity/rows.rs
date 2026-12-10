//! A fleet row: a glyph, the host's name and the activity's word, on the shared clock. A building block for a status
//! line (the caller names the host, picks the activity and passes the clock's step); the gallery's board draws it and
//! no window uses it yet (the Admin's herdr rows draw [`super::decor`] in rows of their own).

use gpui::{div, px, ElementId, ParentElement, Role, SharedString, Styled};

use super::cells::Activity;
use super::paint::{color, decor};
use crate::a11y::{labeled, Node};
use crate::theme::{self, ink, Tone};

/// The glyph's side in a row, in points.
pub const SIZE: f32 = 18.0;

/// A row: glyph, name, the activity's word in its hue. `Role::ListItem` named `name`, described by the word; the glyph
/// is decoration (no node), so the word is announced once.
pub fn row(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    activity: Activity,
    step: u64,
    reduced: bool,
) -> Node {
    row_sized(id, name, activity, step, reduced, 1.0)
}

/// How far a row may be scaled.
pub const SCALES: (f32, f32) = (0.5, 4.0);

/// The scale a row is drawn at for an asked `scale`: kept inside [`SCALES`], 1 for a number that is none.
pub fn row_scale(scale: f32) -> f32 {
    if scale.is_finite() {
        scale.clamp(SCALES.0, SCALES.1)
    } else {
        1.0
    }
}

/// [`row`] with every length (the glyph, the words, the gaps and the padding) times `scale`, for a host that draws
/// its page larger or smaller than the kit's point sizes (a scaled stage, a wall display). 1 is [`row`] exactly.
pub fn row_sized(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    activity: Activity,
    step: u64,
    reduced: bool,
    scale: f32,
) -> Node {
    let k = row_scale(scale);
    let name: SharedString = name.into();
    labeled(id, Role::ListItem, name.to_string())
        .description(activity.label())
        .flex()
        .flex_row()
        .items_center()
        .gap(px((theme::space::S + 4.0) * k))
        .px(px(16.0 * k))
        .py(px(6.0 * k))
        .text_size(px(theme::SIZE_SMALL * k))
        .child(decor(activity, step, reduced, SIZE * k))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(ink(Tone::Plain))
                .child(name),
        )
        .child(
            div()
                .flex_none()
                .text_color(color(activity))
                .child(activity.label()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rows_scale_stays_in_bounds_and_one_is_the_row_itself() {
        assert_eq!(row_scale(1.0), 1.0);
        assert_eq!(row_scale(1.5), 1.5);
        assert_eq!(row_scale(0.0), SCALES.0);
        assert_eq!(row_scale(99.0), SCALES.1);
        assert_eq!(row_scale(f32::NAN), 1.0, "a number that is none");
    }
}

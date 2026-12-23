//! A card's hover (or press, or focus) restyle patched in place when it changes paint only. A
//! card's style is split in two: [`CardPaint`] (colors, opacity, shadow, corner radius, a translation: what can change
//! without moving anything else) and [`CardLayout`] (sizes, padding, gaps, border width, type size: what moves the
//! cards around it). [`diff_paint`] compares the style before and after a state change: when only paint changed it
//! returns the [`PaintPatch`] to copy into the drawn card and no layout pass is needed; anything else returns `None`
//! and the card restyles in full. A state change restyles only the cards entering and leaving the state, up to
//! [`MAX_RESTYLED`] cards and [`MAX_DESCENDANTS`] descendants of each ([`scope`]); past either it is a full restyle.
//!
//! Only paint animates (it never moves layout), and [`mix_color`] keeps the opaque side's hue when one end of a fade
//! is fully transparent, so a fade to transparent never passes through gray. Pure data, no GPUI type beyond
//! `Rgba`. After browser-main's restyle (MIT OR Apache-2.0; crates/render/src/hover.rs:1-30, animate.rs:1-45),
//! re-derived; the engine stays out.

use crate::gpui::Rgba;

/// What a state change may repaint without a layout pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardPaint {
    pub background: Rgba,
    pub text: Rgba,
    pub border: Rgba,
    pub opacity: f32,
    /// Shadow blur and its alpha.
    pub shadow: (f32, f32),
    pub radius: f32,
    /// A translation (x, y), points: drawn moved, laid out in place.
    pub offset: (f32, f32),
}

/// What moves the cards around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardLayout {
    pub width: Option<f32>,
    pub height: Option<f32>,
    pub padding: f32,
    pub gap: f32,
    pub border_width: f32,
    pub text_size: f32,
}

/// A card's style in one state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardStyle {
    pub paint: CardPaint,
    pub layout: CardLayout,
}

/// The paint to copy into a drawn card: the new paint whole, and which parts changed (for a host that animates
/// them).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintPatch {
    pub paint: CardPaint,
    pub changed: Changed,
}

/// Which paint properties a patch changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changed {
    pub background: bool,
    pub text: bool,
    pub border: bool,
    pub opacity: bool,
    pub shadow: bool,
    pub radius: bool,
    pub offset: bool,
}

impl Changed {
    pub fn any(self) -> bool {
        self.background
            || self.text
            || self.border
            || self.opacity
            || self.shadow
            || self.radius
            || self.offset
    }
}

/// `Some(patch)` when `old` and `new` differ in paint only (no layout pass), `None` when layout changed (restyle in
/// full). Equal styles give a patch that changes nothing.
pub fn diff_paint(old: &CardStyle, new: &CardStyle) -> Option<PaintPatch> {
    if old.layout != new.layout {
        return None;
    }
    let (a, b) = (&old.paint, &new.paint);
    Some(PaintPatch {
        paint: *b,
        changed: Changed {
            background: a.background != b.background,
            text: a.text != b.text,
            border: a.border != b.border,
            opacity: a.opacity != b.opacity,
            shadow: a.shadow != b.shadow,
            radius: a.radius != b.radius,
            offset: a.offset != b.offset,
        },
    })
}

/// The most cards one state change restyles in place.
pub const MAX_RESTYLED: usize = 4000;
/// The most descendants a restyled card may have for the patch to stay in place.
pub const MAX_DESCENDANTS: usize = 400;

/// How a state change is restyled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestyleScope {
    /// Only the cards entering and leaving the state.
    Changed,
    /// Every card again.
    Full,
}

/// The scope of a state change: `entering` and `leaving` cards, the largest of them with `descendants`.
pub fn scope(entering: usize, leaving: usize, descendants: usize) -> RestyleScope {
    if entering + leaving > MAX_RESTYLED || descendants > MAX_DESCENDANTS {
        RestyleScope::Full
    } else {
        RestyleScope::Changed
    }
}

/// `a` to `b` at `t` (0..1). A fully transparent end takes the other end's color at zero alpha, so a fade to or
/// from transparent keeps the opaque side's hue.
pub fn mix_color(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let a = if a.a == 0.0 { Rgba { a: 0.0, ..b } } else { a };
    let b = if b.a == 0.0 { Rgba { a: 0.0, ..a } } else { b };
    let lerp = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: lerp(a.r, b.r),
        g: lerp(a.g, b.g),
        b: lerp(a.b, b.b),
        a: lerp(a.a, b.a),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba(r: f32, g: f32, b: f32, a: f32) -> Rgba {
        Rgba { r, g, b, a }
    }

    fn rest() -> CardStyle {
        CardStyle {
            paint: CardPaint {
                background: rgba(0.1, 0.1, 0.1, 1.0),
                text: rgba(0.9, 0.9, 0.9, 1.0),
                border: rgba(0.3, 0.3, 0.3, 1.0),
                opacity: 1.0,
                shadow: (0.0, 0.0),
                radius: 8.0,
                offset: (0.0, 0.0),
            },
            layout: CardLayout {
                width: Some(320.0),
                height: None,
                padding: 12.0,
                gap: 6.0,
                border_width: 1.0,
                text_size: 13.0,
            },
        }
    }

    #[test]
    fn a_hover_that_changes_only_a_colour_is_patched_in_place() {
        let mut hover = rest();
        hover.paint.background = rgba(0.2, 0.2, 0.2, 1.0);
        let patch = diff_paint(&rest(), &hover).expect("paint only: patched, no layout");
        assert!(patch.changed.background);
        assert!(!patch.changed.text && !patch.changed.offset);
        assert_eq!(patch.paint, hover.paint);
        // A lift and a shadow are paint too.
        hover.paint.offset = (0.0, -2.0);
        hover.paint.shadow = (12.0, 0.3);
        let lift = diff_paint(&rest(), &hover).unwrap();
        assert!(lift.changed.offset && lift.changed.shadow);
    }

    #[test]
    fn a_width_change_restyles_in_full() {
        let mut wider = rest();
        wider.layout.width = Some(340.0);
        assert_eq!(diff_paint(&rest(), &wider), None);
        let mut bolder = rest();
        bolder.layout.border_width = 2.0;
        assert_eq!(
            diff_paint(&rest(), &bolder),
            None,
            "a border width moves the content"
        );
    }

    #[test]
    fn equal_styles_patch_nothing() {
        let patch = diff_paint(&rest(), &rest()).unwrap();
        assert!(!patch.changed.any());
    }

    #[test]
    fn past_the_caps_a_change_restyles_everything() {
        assert_eq!(scope(1, 1, 30), RestyleScope::Changed);
        assert_eq!(scope(3000, 1000, 30), RestyleScope::Changed);
        assert_eq!(scope(3000, 1001, 30), RestyleScope::Full);
        assert_eq!(scope(1, 1, 401), RestyleScope::Full);
    }

    #[test]
    fn a_fade_to_transparent_keeps_the_hue() {
        let fox = rgba(1.0, 0.45, 0.1, 1.0);
        let clear = rgba(0.0, 0.0, 0.0, 0.0);
        let mid = mix_color(fox, clear, 0.5);
        assert_eq!(
            (mid.r, mid.g, mid.b),
            (1.0, 0.45, 0.1),
            "no grey on the way"
        );
        assert!((mid.a - 0.5).abs() < 1e-6);
        let back = mix_color(clear, fox, 0.25);
        assert_eq!((back.r, back.g, back.b), (1.0, 0.45, 0.1));
        let plain = mix_color(rgba(0.0, 0.0, 0.0, 1.0), rgba(1.0, 1.0, 1.0, 1.0), 0.5);
        assert_eq!(plain, rgba(0.5, 0.5, 0.5, 1.0));
    }

    #[test]
    fn a_patch_is_cheaper_than_a_restyle() {
        // Receipt: the decision itself, per state change (the layout pass it saves is the host's).
        let mut hover = rest();
        hover.paint.background = rgba(0.2, 0.2, 0.2, 1.0);
        let t = vulpine_gpui_components::frame_ask::time_per_call(10_000, || {
            std::hint::black_box(diff_paint(std::hint::black_box(&rest()), &hover));
        });
        println!(
            "receipt diff-paint: {:.1} ns a decision; paint-only hover: 0 layout passes (was 1)",
            t.as_secs_f64() * 1e9
        );
        assert!(t.as_micros() < 50);
    }
}

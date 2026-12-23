//! A one-of-N choice drawn as one joined strip, the chosen segment filled (Tools' on / deferred / off, Looks' token set
//! and appearance, Decision's lab / live, Events' severity), in place of a row of equal buttons that does not say which
//! one holds.
//!
//! `Role::RadioGroup` named by the caller; each segment a `Role::RadioButton` named by its label, the chosen one with
//! the value "selected". A press on another segment calls the caller's handler with its key; the chosen one takes no
//! press. Without the `goo` feature the fill moves with the next draw; with it the fill slides to the new choice as
//! liquid trailing a droplet and follows a drag along the strip, and at rest the strip draws as it always has
//! (`segmented_liquid.rs`). Library-shaped: keys and labels in, no app types.

use gpui::{
    px, ElementId, FontWeight, InteractiveElement, ParentElement, Rgba, Role, SharedString,
    StatefulInteractiveElement, Styled,
};

use crate::a11y::{labeled, Name, Node};
use crate::focus_ring::Ringed;
use crate::theme::{self, ink, rgb, Tone};

/// What a press on a segment tells the caller: its key (the dropdown's [`OnPick`]).
pub use crate::dropdown::OnPick;

/// The strip: `items` as `(key, label)`, `current` the chosen key (none chosen when it names no item).
pub fn segmented(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    items: &[(SharedString, SharedString)],
    current: &str,
    on_pick: OnPick,
) -> Node {
    segmented_with(id, name, items, current, on_pick, None)
}

/// [`segmented`] with the keyboard focus ring (`focus_ring`) on each segment in `ring`; none draws no ring.
pub fn segmented_with(
    id: impl Into<ElementId>,
    name: impl Into<Name>,
    items: &[(SharedString, SharedString)],
    current: &str,
    on_pick: OnPick,
    ring: Option<Rgba>,
) -> Node {
    let id: ElementId = id.into();
    let chosen_at = items.iter().position(|(key, _)| key.as_ref() == current);
    #[cfg(all(feature = "goo", target_os = "macos"))]
    let liquid_key = liquid::key(&id, items);
    // The chosen fill is drawn by the strip's own liquid view (at rest the same quad the segment drew).
    #[cfg(all(feature = "goo", target_os = "macos"))]
    liquid::observe(&liquid_key, chosen_at, items.len());
    let mut strip = labeled(id, Role::RadioGroup, name)
        .flex()
        .flex_row()
        .flex_none()
        .p(px(2.0))
        .gap(px(2.0))
        .rounded(px(theme::RADIUS - 2.0))
        .border_1()
        .border_color(rgb(theme::role::LINE))
        .bg(rgb(theme::role::SUNKEN));
    #[cfg(all(feature = "goo", target_os = "macos"))]
    {
        strip = strip
            .relative()
            .child(liquid::layer(liquid_key.clone(), rgb(theme::role::QUIET)));
    }
    for (i, (key, label)) in items.iter().enumerate() {
        let chosen = chosen_at == Some(i);
        let mut segment = labeled(("segment", i), Role::RadioButton, Name::from(label.clone()))
            .px(px(theme::space::M - 2.0))
            .py(px(3.0))
            .rounded(px(theme::RADIUS - 4.0))
            .text_size(px(theme::SIZE_SMALL))
            .whitespace_nowrap()
            .child(label.clone())
            .ringed(ring);
        #[cfg(all(feature = "goo", target_os = "macos"))]
        {
            segment = segment
                .relative()
                .child(liquid::probe(liquid_key.clone(), i));
        }
        if chosen {
            segment = segment
                .value("selected")
                .text_color(ink(Tone::Strong))
                .font_weight(FontWeight::SEMIBOLD);
            #[cfg(not(all(feature = "goo", target_os = "macos")))]
            {
                segment = segment.bg(rgb(theme::role::QUIET));
            }
        } else {
            let (key, on_pick) = (key.clone(), on_pick.clone());
            #[cfg(all(feature = "goo", target_os = "macos"))]
            let swallow = liquid_key.clone();
            segment = segment
                .text_color(rgb(theme::role::HINT))
                .cursor_pointer()
                .hover(|s| s.text_color(ink(Tone::Plain)))
                .on_click(move |_, window, cx| {
                    #[cfg(all(feature = "goo", target_os = "macos"))]
                    if liquid::swallow_click(&swallow) {
                        return;
                    }
                    on_pick(&key, window, cx)
                });
        }
        strip = strip.child(segment);
    }
    #[cfg(all(feature = "goo", target_os = "macos"))]
    {
        strip = liquid::wire(strip, liquid_key, items, on_pick);
    }
    strip
}

/// `strip` free to wrap: it shrinks to its box and runs its segments onto a further line rather than past the box's
/// edge (a strip that fits draws as it did; keyboard order is the items' order). With `goo` a drag follows the line it
/// was pressed on.
pub fn wrapping(strip: Node) -> Node {
    strip.flex_shrink_1().flex_wrap()
}

/// Animation frames the liquid strips have asked for, process-wide (only while an indicator moves).
#[cfg(all(feature = "goo", target_os = "macos"))]
pub fn liquid_frames_asked() -> usize {
    liquid::frames_asked()
}

/// Where the strip `id` of `items` last laid out each segment (window px; none before its first draw): what a gate or a
/// film needs to press and drag a segment.
#[cfg(all(feature = "goo", target_os = "macos"))]
pub fn liquid_segments(
    id: impl Into<ElementId>,
    items: &[(SharedString, SharedString)],
) -> Vec<Option<gpui::Bounds<gpui::Pixels>>> {
    liquid::segments(&liquid::key(&id.into(), items))
}

/// Center of the chosen segment after wrapping, in the picking window's coordinates.
#[cfg(all(feature = "goo", target_os = "macos"))]
pub fn segment_center(
    id: impl Into<ElementId>,
    items: &[(SharedString, SharedString)],
    picked: &SharedString,
    window: &gpui::Window,
) -> Option<(f32, f32)> {
    let index = items.iter().position(|(key, _)| key == picked)?;
    let p = liquid::segment_in(&liquid::key(&id.into(), items), index, window)?.center();
    Some((p.x.into(), p.y.into()))
}

#[cfg(all(feature = "goo", target_os = "macos"))]
#[path = "segmented_liquid.rs"]
mod liquid;

// The liquid strip's own state through a pick, headless.
#[cfg(all(test, feature = "goo", target_os = "macos"))]
#[path = "segmented_liquid_tests.rs"]
mod liquid_tests;

/// The chosen item's label, if `current` names one (what the strip says it holds).
pub fn chosen_label<'a>(
    items: &'a [(SharedString, SharedString)],
    current: &str,
) -> Option<&'a SharedString> {
    items
        .iter()
        .find(|(key, _)| key.as_ref() == current)
        .map(|(_, label)| label)
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::a11y::read_back;

    fn items() -> Vec<(SharedString, SharedString)> {
        vec![
            ("on".into(), "On".into()),
            ("deferred".into(), "Deferred".into()),
            ("off".into(), "Off".into()),
        ]
    }

    #[test]
    fn the_strip_is_a_named_radio_group_holding_one_choice() {
        let pick: OnPick = Rc::new(|_, _, _| {});
        let node = read_back(segmented("s", "Tool state", &items(), "off", pick)).expect("a node");
        assert_eq!(
            (node.role(), node.label()),
            (Role::RadioGroup, Some("Tool state"))
        );
        assert_eq!(
            chosen_label(&items(), "off").map(|l| l.as_ref()),
            Some("Off")
        );
        assert_eq!(chosen_label(&items(), "nope"), None);
    }
}

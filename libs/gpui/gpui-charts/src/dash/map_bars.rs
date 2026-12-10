//! The map's groups as bars of cells ([`Arrangement::Bars`](super::Arrangement::Bars)). Each group: its name and state,
//! one bar ([`crate::chart::shares`]) whose empty grid is what is free and whose runs of cells are the other holders,
//! each in a shade of its kind's tile hue (models in shades of the tiles' model hue, programs in shades of theirs, the
//! unnamed rest muted), and a legend of those holders in two columns. Pointing at a legend row calls the host's
//! [`OnFocus`](super::OnFocus); the host hands back the map with that focus and the other holders dim.

use gpui::{
    div, px, relative, AnyElement, InteractiveElement, IntoElement, ParentElement, Rgba,
    SharedString, StatefulInteractiveElement, Styled,
};

use super::chrome::{self, mono};
use super::{CardColors, Group, Kind, Map, Phase};
use crate::chart::fx::mix;
use crate::chart::shares::{seed, Portion, Shares};
use vulpine_gpui_looks::paint::PaintMode;

/// A group's bar height, px (its headroom for the sparks and five rows of cells).
pub const BAR_H: f32 = 52.0;

/// A kind's hues: its tile hue, a lighter shade and a deeper one (the bar draws a rim between two parts, so two
/// shades side by side still read as two holders).
fn hues(kind: Kind, ink: &CardColors) -> Vec<Rgba> {
    let base = kind.color(ink);
    match kind {
        Kind::Model | Kind::Process => {
            vec![base, mix(base, ink.white, 0.4), mix(base, ink.ground, 0.4)]
        }
        Kind::Rest | Kind::Free => vec![ink.muted],
    }
}

/// A group's parts, left to right, and its whole: the models, then the programs, then the unnamed rest, each in the
/// host's order; what is free is no part (it is the bar's empty grid) but counts in the whole. Each holder keeps a hue
/// of its kind picked by its key, the next free one of the kind when another holder before it took it, so a holder
/// mostly keeps its hue as others come and go (two of a kind that want the same hue can trade when the first leaves).
pub fn bar_parts(group: &Group, ink: &CardColors) -> (Vec<Portion>, f32) {
    let mut parts = Vec::new();
    for kind in [Kind::Model, Kind::Process, Kind::Rest] {
        let hues = hues(kind, ink);
        let mut taken = vec![false; hues.len()];
        for h in group.holders.iter().filter(|h| h.kind == kind) {
            let want = (seed(&h.key) % hues.len() as u64) as usize;
            let pick = (0..hues.len())
                .map(|i| (want + i) % hues.len())
                .find(|i| !taken[*i])
                .unwrap_or(want);
            taken[pick] = true;
            parts.push(Portion::new(h.key.clone(), h.value, hues[pick]));
        }
    }
    let total = group
        .holders
        .iter()
        .map(|h| h.value)
        .filter(|v| v.is_finite() && *v > 0.0)
        .sum();
    (parts, total)
}

/// The focus to draw and how far it has come: a new focus fades in on the "focus" cue; a cleared one fades back out
/// from the holder that had it.
fn focus_now(map: &Map, old: Option<&Map>, phase: &Phase) -> Option<(String, f32)> {
    let t = phase.get("focus");
    match (&map.focus, old.and_then(|o| o.focus.as_ref())) {
        (Some(key), _) => Some((key.clone(), t)),
        (None, Some(was)) => Some((was.clone(), 1.0 - t)),
        (None, None) => None,
    }
}

pub(super) fn draw(
    map: &Map,
    old: Option<&Map>,
    phase: &Phase,
    look: PaintMode,
    ink: &CardColors,
) -> AnyElement {
    let (reveal, shift) = (phase.get("scan"), phase.get("shift"));
    let focus = focus_now(map, old, phase);
    let mut body = div().flex().flex_col().gap(px(14.0)).child(chrome::header(
        &map.title,
        mono(map.subtitle.clone(), chrome::SMALL, ink.muted),
        ink,
    ));
    for group in &map.groups {
        let (now, total) = bar_parts(group, ink);
        let mut bar = Shares::new(now.clone(), total, ink.ground, ink.white).reveal(reveal);
        if let Some(before) = old
            .filter(|o| o.groups != map.groups)
            .and_then(|o| o.groups.iter().find(|g| g.key == group.key))
        {
            let (was, was_total) = bar_parts(before, ink);
            bar = bar.from(was, was_total, shift);
        }
        if let Some((key, t)) = &focus {
            bar = bar.focus(key.clone(), *t);
        }
        let mut legend = div().flex().flex_wrap().gap_y(px(4.0));
        for part in &now {
            let Some(holder) = group.holders.iter().find(|h| h.key == part.key) else {
                continue;
            };
            let lit = bar.light_of(&part.key);
            let text = mix(ink.dim, ink.text, lit);
            let mut row = div()
                .id(SharedString::from(format!(
                    "{}-{}-{}",
                    map.title, group.key, holder.key
                )))
                .w(relative(0.5))
                .pr(px(12.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().flex_none().size(px(7.0)).rounded(px(1.0)).bg(
                    vulpine_gpui_components::look::with_alpha(part.color, 0.35 + 0.65 * lit),
                ))
                .child(div().min_w_0().flex_1().truncate().child(mono(
                    holder.label.clone(),
                    chrome::SMALL,
                    text,
                )))
                .child(mono(holder.detail.clone(), chrome::SMALL, text).flex_none());
            if let Some(hook) = &map.on_focus {
                let (hook, key) = (hook.0.clone(), holder.key.clone());
                row = row.on_hover(move |over: &bool, window, cx| hook(&key, *over, window, cx));
            }
            legend = legend.child(row);
        }
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(10.0))
                        .child(mono(group.name.clone(), chrome::BODY, ink.text))
                        .child(div().min_w_0().truncate().child(mono(
                            group.detail.clone(),
                            chrome::SMALL,
                            ink.muted,
                        ))),
                )
                .child(chrome::slot(
                    format!("{}-{}", map.title, group.key),
                    format!("{}: what holds its memory", group.name),
                    group.says(ink),
                    BAR_H,
                    look,
                    bar,
                ))
                .child(legend),
        );
    }
    match &map.note {
        Some(note) => body
            .child(mono(note.clone(), chrome::SMALL, ink.muted))
            .into_any_element(),
        None => body.into_any_element(),
    }
}

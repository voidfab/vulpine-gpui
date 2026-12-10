//! The holder map card: groups (a machine, a pool), each a squarified treemap of what holds its capacity
//! ([`crate::chart::treemap`]), with a keyed 0.5 s reflow when the numbers change. Typed words and numbers in, nothing
//! about what a group or a holder is: the host names them.
//!
//! A holder is one of four kinds: a process, a model, the rest of what is in use that nothing names, and what is free.
//! Each group's box is its whole capacity, so what is free reads as the quiet tile and a full machine as a full box.
//! Motion: a change of any group's holders plays one `reflow` cue ([`REFLOW_S`], 0.5 s, settle): a holder in both
//! readings moves from where it was, a new one grows from its own centre, one that left shrinks into its own. The same
//! readings play nothing, and reduced motion lands every change at once (the card's [`MotionQueue`](super::MotionQueue)), so a
//! card at rest asks for no frame.
//!
//! The same map can draw each group as one bar of cells instead ([`Arrangement::Bars`], the chart in
//! [`crate::chart::shares`]): what is free is the bar's empty grid, every other holder a run of cells in its own hue,
//! with a legend of holders under it. A first reading scans in ([`SCAN_S`]), new numbers shift the bar ([`SHIFT_S`]; a
//! holder that shrank or left burns back in sparks), and pointing at a holder in the legend dims the others
//! ([`FOCUS_S`]). The tiles are as they were.

use std::fmt;
use std::rc::Rc;

use gpui::{
    div, px, AnyElement, App, IntoElement, ParentElement, Rgba, SharedString, Styled, Window,
};

use super::chrome::{self, mono};
use super::{ease, CardColors, Cue, DashBody, Phase};
use crate::chart::shares::{FOCUS_S, SCAN_S, SHIFT_S};
use crate::chart::treemap::{Item, Treemap, REFLOW_S};

#[path = "map_bars.rs"]
mod bars;
pub use bars::{bar_parts, BAR_H};
use vulpine_gpui_components::look::with_alpha;
use vulpine_gpui_looks::paint::PaintMode;

/// A group's chart height, px.
pub const GROUP_H: f32 = 132.0;

/// What a holder is: the card colors it by kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A program (the phosphor).
    Process,
    /// A loaded model (the cool series).
    Model,
    /// In use, and nothing names it.
    Rest,
    /// Not in use: the quiet tile.
    Free,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Holder {
    /// Identity across readings (the tile that moves).
    pub key: String,
    pub label: SharedString,
    /// Its size in words ("4.1 GB").
    pub detail: SharedString,
    /// Its area, in the group's one unit.
    pub value: f32,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// Identity across readings.
    pub key: String,
    pub name: SharedString,
    /// The group's state in words ("14.2 of 16 GB in use").
    pub detail: SharedString,
    pub holders: Vec<Holder>,
}

/// How the card draws each group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Arrangement {
    /// A treemap of tiles.
    #[default]
    Tiles,
    /// One bar of cells with a legend of holders.
    Bars,
}

/// What the host does when the pointer enters or leaves a holder's legend row (in [`Arrangement::Bars`]): the holder's key
/// and whether the pointer is over it ([`next_focus`] turns that into the focus to hand back). Not part of the
/// reading: two maps that differ only in their hook are the same map, so handing a fresh hook each frame plays nothing.
#[derive(Clone)]
pub struct OnFocus(pub Rc<FocusFn>);

/// The hook's call: a holder's key, whether the pointer is over its row, and the window.
pub type FocusFn = dyn Fn(&str, bool, &mut Window, &mut App);

impl PartialEq for OnFocus {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl fmt::Debug for OnFocus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OnFocus")
    }
}

/// The focus after the pointer enters (`over`) or leaves `key`'s row: entering focuses it; leaving clears it only if
/// it is still the focused one (leaving one row for the next can arrive after entering the next).
pub fn next_focus(current: Option<&str>, key: &str, over: bool) -> Option<String> {
    match (over, current) {
        (true, _) => Some(key.to_string()),
        (false, Some(now)) if now != key => Some(now.to_string()),
        (false, _) => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Map {
    pub title: SharedString,
    pub subtitle: SharedString,
    pub groups: Vec<Group>,
    /// One muted line under the legend (what the host could not show), if any.
    pub note: Option<SharedString>,
    /// Tiles or bars.
    pub arrangement: Arrangement,
    /// The holder (by key) the bars keep lit while the others dim, if any.
    pub focus: Option<String>,
    /// Called as the pointer enters or leaves a holder's legend row (bars only), if the host follows it.
    pub on_focus: Option<OnFocus>,
}

impl Kind {
    fn color(self, ink: &CardColors) -> Rgba {
        match self {
            Kind::Process => ink.lit,
            Kind::Model => ink.cool,
            Kind::Rest => ink.muted,
            Kind::Free => ink.dim,
        }
    }
}

impl Group {
    /// The group's tiles: named holders brighter the bigger they are, the unnamed rest dimmer, the free space quiet.
    pub fn items(&self, ink: &CardColors) -> Vec<Item> {
        let biggest = self
            .holders
            .iter()
            .filter(|h| h.kind != Kind::Free)
            .map(|h| h.value)
            .filter(|v| v.is_finite())
            .fold(0.0_f32, f32::max);
        self.holders
            .iter()
            .map(|h| {
                let share = if biggest > 0.0 && h.value.is_finite() {
                    (h.value / biggest).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let level = match h.kind {
                    Kind::Process | Kind::Model => 0.55 + 0.45 * share,
                    Kind::Rest => 0.4,
                    Kind::Free => 0.06,
                };
                let color = match h.kind {
                    Kind::Free => with_alpha(h.kind.color(ink), 0.9),
                    _ => h.kind.color(ink),
                };
                Item::new(h.key.clone(), h.label.to_string(), h.value, color)
                    .detail(h.detail.to_string())
                    .level(level)
            })
            .collect()
    }

    /// The group in words, for its chart's accessible node.
    pub fn says(&self, ink: &CardColors) -> String {
        let tiles = Treemap::new(self.items(ink), ink.text).says();
        format!("{}, {}. {tiles}", self.name, self.detail)
    }
}

impl DashBody for Map {
    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        560.0
    }

    /// A reading that lands while a reflow runs restarts it from the old reading: the tiles jump rather than retarget
    /// (readings are seconds apart, a reflow is 0.5 s).
    ///
    /// Bars: a first reading, or the switch from tiles, scans in; new numbers shift; a new focus alone fades the others.
    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        if self.arrangement == Arrangement::Bars {
            return match old {
                Some(o) if o.arrangement == Arrangement::Bars => {
                    let mut cues = Vec::new();
                    if o.groups != self.groups {
                        cues.push(Cue::new("shift", SHIFT_S, ease::SETTLE));
                    }
                    if o.focus != self.focus {
                        cues.push(Cue::new("focus", FOCUS_S, ease::OUT));
                    }
                    cues
                }
                _ => vec![Cue::new("scan", SCAN_S, ease::OUT)],
            };
        }
        if old.is_some_and(|o| o.groups == self.groups) {
            return Vec::new();
        }
        vec![Cue::new("reflow", REFLOW_S, ease::SETTLE)]
    }

    fn draw(
        &self,
        old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> AnyElement {
        if self.arrangement == Arrangement::Bars {
            return bars::draw(self, old, phase, look, ink);
        }
        let progress = phase.get("reflow");
        let mut body = div().flex().flex_col().gap(px(12.0)).child(chrome::header(
            &self.title,
            mono(self.subtitle.clone(), chrome::SMALL, ink.muted),
            ink,
        ));
        for group in &self.groups {
            let mut map = Treemap::new(group.items(ink), ink.text);
            if let Some(old) = old {
                // A group the old reading lacked grows whole; one it had moves tile by tile.
                let before = old
                    .groups
                    .iter()
                    .find(|g| g.key == group.key)
                    .map(|g| g.items(ink))
                    .unwrap_or_default();
                map = map.from(before, progress);
            }
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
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
                        format!("{}-{}", self.title, group.key),
                        format!("{}: what holds its memory", group.name),
                        group.says(ink),
                        GROUP_H,
                        look,
                        map,
                    )),
            );
        }
        let legend = div()
            .flex()
            .gap(px(14.0))
            .child(chrome::led("program", ink.lit))
            .child(chrome::led("model, projected", ink.cool))
            .child(chrome::led("in use, not named", ink.muted))
            .child(chrome::led("free", with_alpha(ink.muted, 0.5)));
        let body = body.child(legend);
        match &self.note {
            Some(note) => body
                .child(mono(note.clone(), chrome::SMALL, ink.muted))
                .into_any_element(),
            None => body.into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holder(key: &str, value: f32, kind: Kind) -> Holder {
        Holder {
            key: key.into(),
            label: key.into(),
            detail: format!("{value} MB").into(),
            value,
            kind,
        }
    }

    fn map(gateway: f32) -> Map {
        Map {
            title: "Memory map".into(),
            subtitle: "what holds it".into(),
            note: None,
            arrangement: Arrangement::Tiles,
            focus: None,
            on_focus: None,
            groups: vec![Group {
                key: "host-1".into(),
                name: "host 1".into(),
                detail: "6 of 16 GB in use".into(),
                holders: vec![
                    holder("gateway", gateway, Kind::Process),
                    holder("tts", 2600.0, Kind::Model),
                    holder("rest", 1200.0, Kind::Rest),
                    holder("free", 9000.0, Kind::Free),
                ],
            }],
        }
    }

    #[test]
    fn a_change_plays_one_half_second_reflow_and_the_same_readings_play_nothing() {
        let (a, b) = (map(1000.0), map(1500.0));
        let cues = b.cues(Some(&a));
        assert_eq!(cues.len(), 1);
        assert_eq!((cues[0].key, cues[0].duration), ("reflow", 0.5));
        assert!(a.cues(Some(&a)).is_empty());
        assert_eq!(a.cues(None).len(), 1);
    }

    #[test]
    fn holders_are_tiles_by_kind_and_the_free_space_is_the_quiet_one() {
        let ink = CardColors::PHOSPHOR;
        let items = map(1000.0).groups[0].items(&ink);
        let level = |k: &str| items.iter().find(|i| i.key == k).map(|i| i.level).unwrap();
        assert!(level("tts") > level("rest") && level("rest") > level("free"));
        assert_eq!(
            items.iter().find(|i| i.key == "tts").map(|i| i.color),
            Some(ink.cool)
        );
        let says = map(1000.0).groups[0].says(&ink);
        assert!(
            says.starts_with(
                "host 1, 6 of 16 GB in use. free 9000 MB, tts 2600 MB, rest 1200 MB, gateway 1000 MB"
            ),
            "{says}"
        );
    }

    fn bars(gateway: f32, focus: Option<&str>) -> Map {
        Map {
            arrangement: Arrangement::Bars,
            focus: focus.map(str::to_string),
            ..map(gateway)
        }
    }

    #[test]
    fn bars_scan_in_shift_on_new_numbers_and_fade_on_a_new_focus() {
        let keys = |cues: Vec<Cue>| cues.iter().map(|c| (c.key, c.duration)).collect::<Vec<_>>();
        let a = bars(1000.0, None);
        assert_eq!(keys(a.cues(None)), vec![("scan", SCAN_S)]);
        assert_eq!(
            keys(a.cues(Some(&map(1000.0)))),
            vec![("scan", SCAN_S)],
            "the switch from tiles scans in"
        );
        assert!(a.cues(Some(&a)).is_empty());
        assert_eq!(
            keys(bars(1500.0, None).cues(Some(&a))),
            vec![("shift", SHIFT_S)]
        );
        assert_eq!(
            keys(bars(1000.0, Some("tts")).cues(Some(&a))),
            vec![("focus", FOCUS_S)]
        );
        assert_eq!(
            keys(bars(1500.0, Some("tts")).cues(Some(&a))),
            vec![("shift", SHIFT_S), ("focus", FOCUS_S)]
        );
        // The tiles ignore the focus and play as they did.
        assert!(Map {
            focus: Some("tts".into()),
            ..map(1000.0)
        }
        .cues(Some(&map(1000.0)))
        .is_empty());
        assert!(
            map(1000.0).cues(Some(&a)).is_empty(),
            "the switch back to tiles plays nothing"
        );
    }

    #[test]
    fn a_fresh_hook_is_the_same_map() {
        let hook = || {
            Some(OnFocus(Rc::new(
                |_: &str, _: bool, _: &mut Window, _: &mut App| {},
            )))
        };
        let (a, b) = (
            Map {
                on_focus: hook(),
                ..bars(1000.0, None)
            },
            Map {
                on_focus: hook(),
                ..bars(1000.0, None)
            },
        );
        assert_eq!(a, b);
        assert!(b.cues(Some(&a)).is_empty());
    }

    #[test]
    fn leaving_a_row_clears_the_focus_only_if_it_is_still_that_row() {
        assert_eq!(next_focus(None, "tts", true), Some("tts".into()));
        assert_eq!(
            next_focus(Some("tts"), "gateway", true),
            Some("gateway".into())
        );
        assert_eq!(next_focus(Some("tts"), "tts", false), None);
        assert_eq!(
            next_focus(Some("gateway"), "tts", false),
            Some("gateway".into())
        );
        assert_eq!(next_focus(None, "tts", false), None);
    }

    #[test]
    fn bars_hold_every_named_holder_in_its_kinds_hues_and_leave_the_free_space_empty() {
        let ink = CardColors::PHOSPHOR;
        let mut g = map(1000.0).groups.remove(0);
        g.holders.insert(1, holder("llm", 4000.0, Kind::Model));
        g.holders.push(holder("glyph", 300.0, Kind::Process));
        g.holders.push(holder("stt", 900.0, Kind::Model));
        let (parts, total) = bar_parts(&g, &ink);
        let keys: Vec<&str> = parts.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, vec!["llm", "tts", "stt", "gateway", "glyph", "rest"]);
        assert_eq!(
            total,
            1000.0 + 4000.0 + 2600.0 + 1200.0 + 9000.0 + 300.0 + 900.0
        );
        let hue = |key: &str, parts: &[crate::chart::shares::Portion]| {
            parts.iter().find(|p| p.key == key).map(|p| p.color)
        };
        // Each kind in its own hues, no two of a kind alike while the kind has hues to spare.
        let models: Vec<Rgba> = ["llm", "tts", "stt"]
            .iter()
            .filter_map(|k| hue(k, &parts))
            .collect();
        // The models in shades of the tiles' model hue, the programs in shades of theirs, so a bar's hues read as the
        // tiles' kinds (no model in a program's warm hue).
        let shades = |c: Rgba| {
            [
                c,
                crate::chart::fx::mix(c, ink.white, 0.4),
                crate::chart::fx::mix(c, ink.ground, 0.4),
            ]
        };
        assert_eq!(Kind::Model.color(&ink), ink.cool);
        assert_eq!(Kind::Process.color(&ink), ink.lit);
        assert!(models.iter().all(|c| shades(ink.cool).contains(c)));
        assert!(models[0] != models[1] && models[1] != models[2] && models[0] != models[2]);
        let programs: Vec<Rgba> = ["gateway", "glyph"]
            .iter()
            .filter_map(|k| hue(k, &parts))
            .collect();
        assert!(programs.iter().all(|c| shades(ink.lit).contains(c)));
        assert_ne!(programs[0], programs[1]);
        assert_eq!(hue("rest", &parts), Some(ink.muted));
        // A holder keeps its hue when a holder of another kind leaves, and when its own hue was its own pick.
        let mut fewer = g.clone();
        fewer.holders.retain(|h| h.key != "glyph");
        let (after, _) = super::bar_parts(&fewer, &ink);
        for key in ["llm", "tts", "stt", "gateway"] {
            assert_eq!(hue(key, &after), hue(key, &parts), "{key} changed hue");
        }
    }
}

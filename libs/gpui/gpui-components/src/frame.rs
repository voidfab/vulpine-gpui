//! Three frames for a small floating panel, content-agnostic, so any panel (an avatar, a video, a stream, a 3D object
//! viewer) wears the same chrome and offers the same choice between them.
//!
//! - [`Housing::Glass`], the glass card (the default): a tinted card, one picker at its foot (a chip that opens the
//!   choices as a row in the same band; with [`Chrome::full`] that row always), the frame choice and the close at the
//!   top right while the pointer is over it or the keyboard is in it, an edge of light along the foot while live.
//! - [`Housing::Stage`], the open stage: no card; the content stands on the desktop over a contact shadow, and a pill
//!   with the picker, the frame choice and the close (with `full` those two stand in the top band) rises at the foot
//!   while the pointer is over it, the keyboard is in it or a status shows.
//! - [`Housing::Device`], the device: an ink chassis, a dot-matrix line naming what it shows (the kit's 5 x 7 dot font),
//!   keys for the choices (and with `full` an options row at its foot), a status light, the frame choice and the close
//!   as keys in its header; all always shown.
//!
//! Each frame has two fixed sizes, compact and full ([`Housing::size`]), one aspect, and a content rect
//! ([`Housing::content`]) that no control covers, so content drawn on a layer of its own (a Metal surface over the
//! window's drawing) never hides a control. The caller places its content there; the chrome draws the ground under it
//! and every control around it, the caller's status (a running camera's stop, say) included.
//!
//! Names: the picker is a `Role::RadioGroup` named by the caller, each choice a `Role::RadioButton` named by its own
//! name (the chosen one with the value "selected"); the glass card's chip is a button named like the group whose value
//! is the chosen label; the frame choice a button "Panel frame" whose value is the frame worn; the close a button
//! named by the caller. Every control is a tab stop wearing the focus ring (with [`Chrome::keyboard`] the focused one
//! wears it whatever the last input was), and a control hidden at rest stays in the tree, so the keyboard reaches it.
//!
//! Library-shaped: keys, labels, colors and callbacks in, GPUI elements out; no caller's types. Nothing animates
//! (0 frames at rest): a change of state is the caller's next draw.

use std::rc::Rc;

use gpui::{
    div, linear_color_stop, linear_gradient, point, prelude::FluentBuilder, px, AnyElement, App,
    BoxShadow, Div, FontWeight, HoverListenerMode, Hsla, InteractiveElement, IntoElement,
    ParentElement, Rgba, Role, SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::tooltip::Tooltip;

use crate::a11y::{labeled, Name, Node};
use crate::focus_ring::Ringed;

#[path = "frame_dots.rs"]
mod dots;
use dots::{dot_line, DOT_PITCH};
// The window moved by a drag on the frame and by the arrow keys.
#[path = "frame_mover.rs"]
mod mover;
pub use mover::{nudge_of, Mover, DRAG_THRESHOLD, NUDGE, NUDGE_FINE};

/// Which chrome a panel wears.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Housing {
    /// The glass card (the default).
    #[default]
    Glass,
    /// The open stage.
    Stage,
    /// The device.
    Device,
}

impl Housing {
    pub const ALL: [Housing; 3] = [Housing::Glass, Housing::Stage, Housing::Device];

    /// The word a setting or a flag stores.
    pub fn word(self) -> &'static str {
        match self {
            Housing::Glass => "glass",
            Housing::Stage => "stage",
            Housing::Device => "device",
        }
    }

    pub fn parse(word: &str) -> Option<Housing> {
        Housing::ALL.into_iter().find(|f| f.word() == word.trim())
    }

    /// What a person reads (the frame choice's value).
    pub fn label(self) -> &'static str {
        match self {
            Housing::Glass => "Glass card",
            Housing::Stage => "Open stage",
            Housing::Device => "Device",
        }
    }

    /// The frame the choice moves to next.
    pub fn next(self) -> Housing {
        match self {
            Housing::Glass => Housing::Stage,
            Housing::Stage => Housing::Device,
            Housing::Device => Housing::Glass,
        }
    }

    /// The panel's size in points: compact, or `full` (room for the full picker and the options row). One aspect per
    /// frame, whatever the picker holds.
    pub fn size(self, full: bool) -> (f32, f32) {
        match (self, full) {
            (Housing::Glass, false) => (300.0, 196.0),
            (Housing::Glass, true) => (420.0, 274.0),
            (Housing::Stage, false) => (260.0, 200.0),
            (Housing::Stage, true) => (420.0, 300.0),
            (Housing::Device, false) => (320.0, 222.0),
            (Housing::Device, true) => (420.0, 300.0),
        }
    }

    /// Where the content goes in a panel `width` x `height` (points from its top left); no control covers it.
    pub fn content(self, width: f32, height: f32, full: bool) -> Rect {
        let (top, foot, side) = match self {
            Housing::Glass => (
                if full { GLASS_TOP_FULL } else { GLASS_TOP },
                GLASS_FOOT,
                1.0,
            ),
            Housing::Stage => (if full { BAND } else { 0.0 }, BAND, 0.0),
            Housing::Device => (
                DEVICE_HEADER + 1.0,
                if full { DEVICE_KEYS_FULL } else { DEVICE_KEYS } + 1.0,
                DEVICE_INSET + 1.0,
            ),
        };
        Rect {
            x: side,
            y: top,
            w: (width - 2.0 * side).max(0.0),
            h: (height - top - foot).max(0.0),
        }
    }
}

/// The glass card's bands: the frame choice, the close and the status (and a full picker's options) on top, the
/// picker at the foot.
const GLASS_TOP: f32 = 36.0;
const GLASS_TOP_FULL: f32 = 44.0;
const GLASS_FOOT: f32 = 40.0;
/// The open stage's pill at the foot, and a full picker's options row on top.
const BAND: f32 = 40.0;
/// The device's header (the dot line, the status, the light, two keys), its screen's inset and its key rows.
const DEVICE_HEADER: f32 = 28.0;
const DEVICE_INSET: f32 = 8.0;
const DEVICE_KEYS: f32 = 34.0;
const DEVICE_KEYS_FULL: f32 = 66.0;

/// A rect in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    /// Whether the two rects share any area.
    pub fn meets(&self, other: &Rect) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }
}

/// What the content is doing, for the frame's light: at rest none; waking the dusk light; live the spark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlowMode {
    #[default]
    Rest,
    Waking,
    Live,
}

/// The desktop behind the panel (the system appearance): the glass card turns to ice on a light one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ground {
    #[default]
    Dark,
    Light,
}

impl Ground {
    /// The ground for a window appearance.
    pub fn of(appearance: gpui::WindowAppearance) -> Ground {
        match appearance {
            gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight => Ground::Light,
            _ => Ground::Dark,
        }
    }
}

/// The frames' colors (0xRRGGBB) and the device's key face: a blue and indigo body, the spark only while live, the
/// dusk light for waking. Every color a frame draws comes from here (or is white or black at an alpha).
#[derive(Clone, Debug, PartialEq)]
pub struct HousingColors {
    pub ink: u32,
    pub navy: u32,
    pub royal: u32,
    pub lift: u32,
    pub cyan: u32,
    pub ice: u32,
    pub spark: u32,
    /// The dusk light, start to end (indigo, magenta, rose).
    pub dusk: [u32; 3],
    /// The glass card's ground, top of the gradient: dark, light.
    pub glass: [u32; 2],
    /// The device: its chassis top, a key's face and edge, an unlit dot, the light while off.
    pub chassis: u32,
    pub key: u32,
    pub key_edge: u32,
    pub dot_off: u32,
    pub light_off: u32,
    /// The device's keys' face.
    pub mono: SharedString,
}

impl Default for HousingColors {
    fn default() -> Self {
        HousingColors {
            ink: 0x080a22,
            navy: 0x032566,
            royal: 0x0b3f94,
            lift: 0x2a5fd0,
            cyan: 0x28cefc,
            ice: 0xd7f2fc,
            spark: 0xff5a00,
            dusk: [0x663daf, 0xae39a5, 0xec3875],
            glass: [0x101746, 0xf6fbff],
            chassis: 0x121845,
            key: 0x111640,
            key_edge: 0x2b3878,
            dot_off: 0x2a3570,
            light_off: 0x24306e,
            mono: crate::theme::MONO.into(),
        }
    }
}

/// One choice in the picker: its key (handed back on a press), the short label it shows, the name it is announced
/// by (it starts with the label), what its tooltip says, and why it is off, when it is (then the tooltip says that).
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub key: SharedString,
    pub label: SharedString,
    pub name: SharedString,
    pub tip: Option<SharedString>,
    pub off: Option<SharedString>,
}

impl Pick {
    pub fn new(
        key: impl Into<SharedString>,
        label: impl Into<SharedString>,
        name: impl Into<SharedString>,
    ) -> Pick {
        Pick {
            key: key.into(),
            label: label.into(),
            name: name.into(),
            tip: None,
            off: None,
        }
    }

    /// The tooltip: why it is off, else what it shows.
    pub fn tooltip(&self) -> Option<SharedString> {
        self.off.clone().or_else(|| self.tip.clone())
    }
}

pub use crate::dropdown::OnPick;
pub use crate::touch::OnPress;
pub type OnFlag = Rc<dyn Fn(bool, &mut Window, &mut App)>;

/// Everything a frame draws from: the caller keeps the state (the pointer over it, the list open) and redraws.
pub struct Chrome {
    pub frame: Housing,
    pub width: f32,
    pub height: f32,
    /// The full picker (every choice as a segment or a key) and the options row, instead of the compact one.
    pub full: bool,
    pub ground: Ground,
    pub glow: GlowMode,
    /// The controls the frame hides at rest are shown: the pointer is over the panel or the keyboard is in it.
    pub shown: bool,
    /// The keyboard was brought in: the focused control wears the ring whatever the last input was.
    pub keyboard: bool,
    /// The glass card's chip shows its choices (its compact picker).
    pub list: bool,
    /// What the content shows, in words (the device's dot line, upper-cased there).
    pub title: SharedString,
    /// The picker's name (its group, and the glass card's chip).
    pub picker: SharedString,
    pub picks: Vec<Pick>,
    pub current: SharedString,
    /// The caller's own controls for what it shows (only with `full`), drawn in the options row (32 pt tall at most).
    pub options: Vec<AnyElement>,
    /// The caller's status controls, always shown and never over the content (a running camera's stop, say); the
    /// band holds a small control (20 pt tall at most).
    pub status: Vec<AnyElement>,
    /// The close button's name.
    pub close: SharedString,
    pub palette: HousingColors,
    pub on_pick: OnPick,
    pub on_close: OnPress,
    pub on_frame: OnPress,
    pub on_hover: OnFlag,
    pub on_list: OnFlag,
    /// The window moves by a press-and-drag on anything not a control and by the arrow keys; `None`: it stays.
    pub mover: Option<Mover>,
}

fn c(hex: u32, a: f32) -> Hsla {
    Rgba {
        a,
        ..gpui::rgb(hex)
    }
    .into()
}

fn glow(hex: u32, a: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow {
        color: c(hex, a),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    }
}

fn drop(a: f32, y: f32, blur: f32) -> BoxShadow {
    BoxShadow {
        color: c(0x000000, a),
        offset: point(px(0.0), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.0),
        inset: false,
    }
}

/// How a control is drawn: the glass card's and the stage's round chips, or the device's keys.
#[derive(Clone, Copy, PartialEq)]
enum Skin {
    Round,
    Key,
}

impl Chrome {
    /// The focus ring on `node`: the kit's (after a key press), and with [`Chrome::keyboard`] on any focus.
    fn ring(&self, node: Node) -> Node {
        let cyan = gpui::rgb(self.palette.cyan);
        let node = mover::hold(node.ringed(Some(cyan)), self.mover.as_ref());
        if !self.keyboard {
            return node;
        }
        node.focus(move |style| {
            style.shadow(vec![BoxShadow {
                color: cyan.into(),
                offset: point(px(0.0), px(0.0)),
                blur_radius: px(0.0),
                spread_radius: px(2.0),
                inset: true,
            }])
        })
    }

    /// A tooltip on `node` when there are words for one.
    fn tip(node: Node, words: Option<SharedString>) -> Node {
        match words {
            Some(words) => {
                node.tooltip(move |window, cx| Tooltip::new(words.to_string()).build(window, cx))
            }
            None => node,
        }
    }

    /// The chosen pick's label (the chip's value), or the current key when no pick holds it.
    pub fn current_label(&self) -> SharedString {
        self.picks
            .iter()
            .find(|p| p.key == self.current)
            .map_or(self.current.clone(), |p| p.label.clone())
    }

    fn small(&self, node: Node, fg: Hsla, bg: Hsla, skin: Skin) -> Node {
        let p = &self.palette;
        let node = self.ring(
            node.h(px(if skin == Skin::Key { 19.0 } else { 22.0 }))
                .min_w(px(22.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer(),
        );
        match skin {
            Skin::Round => node
                .px(px(7.0))
                .rounded(px(11.0))
                .bg(bg)
                .text_size(px(11.0))
                .text_color(fg),
            Skin::Key => node
                .px(px(6.0))
                .rounded(px(3.0))
                .bg(gpui::rgb(p.key))
                .border_1()
                .border_color(gpui::rgb(p.key_edge))
                .font_family(p.mono.clone())
                .text_size(px(9.0))
                .font_weight(FontWeight::BOLD)
                .text_color(c(p.ice, 0.75)),
        }
    }

    /// The frame choice: a button "Panel frame" whose value is the frame worn now.
    fn frame_button(&self, fg: Hsla, bg: Hsla, skin: Skin) -> Node {
        let on_frame = self.on_frame.clone();
        let next = self.frame.next().label().to_lowercase();
        let node = labeled("frame-choice", Role::Button, "Panel frame")
            .value(self.frame.label())
            .description(format!("Press for the {next}"));
        let node = Self::tip(
            node,
            Some(
                format!(
                    "Panel frame: glass card, open stage or device ({} now; press for the {next})",
                    self.frame.label().to_lowercase()
                )
                .into(),
            ),
        );
        self.small(node, fg, bg, skin)
            .on_click(move |_, window, cx| on_frame(window, cx))
            .child(if skin == Skin::Key { "FRAME" } else { "Frame" })
    }

    fn close_button(&self, fg: Hsla, bg: Hsla, skin: Skin) -> Node {
        let on_close = self.on_close.clone();
        let node = labeled("frame-close", Role::Button, Name::from(self.close.clone()));
        let node = Self::tip(node, Some(self.close.clone()));
        self.small(node, fg, bg, skin)
            .on_click(move |_, window, cx| on_close(window, cx))
            .child("×")
    }

    /// One choice of the picker: chosen, off (dimmed, its reason in the tooltip) or pressable.
    fn choice(&self, pick: &Pick, node: Node) -> Node {
        let node = Self::tip(node, pick.tooltip());
        if pick.key == self.current {
            node.value("selected")
        } else if let Some(why) = &pick.off {
            node.description(why.clone()).opacity(0.45)
        } else {
            let (key, on_pick, on_list) =
                (pick.key.clone(), self.on_pick.clone(), self.on_list.clone());
            node.cursor_pointer().on_click(move |_, window, cx| {
                on_pick(&key, window, cx);
                on_list(false, window, cx);
            })
        }
    }

    /// The picker as a row of segments (the device's: keys).
    fn segments(&self, fg: Hsla, skin: Skin) -> Node {
        let p = &self.palette;
        let mut row = labeled(
            "frame-picker",
            Role::RadioGroup,
            Name::from(self.picker.clone()),
        )
        .flex()
        .items_center()
        .gap(px(if skin == Skin::Key { 4.0 } else { 2.0 }));
        // a long row of round choices (the fox's nine looks) sits a little closer
        let pad = if skin == Skin::Round && self.picks.len() > 7 {
            5.5
        } else {
            7.0
        };
        for (i, pick) in self.picks.iter().enumerate() {
            let on = pick.key == self.current;
            let seg = self.ring(
                labeled(
                    ("frame-pick", i),
                    Role::RadioButton,
                    Name::from(pick.name.clone()),
                )
                .h(px(if skin == Skin::Key { 19.0 } else { 20.0 }))
                .px(px(pad))
                .flex()
                .items_center()
                .whitespace_nowrap(),
            );
            let seg = match skin {
                Skin::Key => seg
                    .rounded(px(3.0))
                    .bg(gpui::rgb(p.key))
                    .border_1()
                    .border_color(if on {
                        c(p.cyan, 0.75)
                    } else {
                        c(p.key_edge, 1.0)
                    })
                    .when(on, |el| el.shadow(vec![glow(p.cyan, 0.35, 6.0, 0.0)]))
                    .font_family(p.mono.clone())
                    .text_size(px(9.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if on { c(p.cyan, 1.0) } else { c(p.ice, 0.62) })
                    .child(pick.label.to_uppercase()),
                Skin::Round => seg
                    .rounded_full()
                    .text_size(px(11.0))
                    .when(on, |el| el.bg(gpui::rgb(p.royal)))
                    .text_color(if on {
                        c(0xffffff, 1.0)
                    } else {
                        fg.opacity(0.78)
                    })
                    .child(pick.label.clone()),
            };
            row = row.child(self.choice(pick, seg));
        }
        row
    }

    /// The stage's compact picker: a dot per choice (the chosen one long), then the chosen label.
    fn dots(&self) -> Node {
        let p = &self.palette;
        let mut row = labeled(
            "frame-picker",
            Role::RadioGroup,
            Name::from(self.picker.clone()),
        )
        .flex()
        .items_center()
        .gap(px(6.0));
        for (i, pick) in self.picks.iter().enumerate() {
            let on = pick.key == self.current;
            let dot = self.ring(
                labeled(
                    ("frame-pick", i),
                    Role::RadioButton,
                    Name::from(pick.name.clone()),
                )
                .w(px(if on { 18.0 } else { 8.0 }))
                .h(px(8.0))
                .rounded_full()
                .bg(if on { c(p.cyan, 1.0) } else { c(p.ice, 0.42) }),
            );
            row = row.child(self.choice(pick, dot));
        }
        row.child(
            div()
                .text_size(px(11.0))
                .text_color(c(p.ice, 0.95))
                .child(self.current_label()),
        )
    }

    /// The glass card's chip: a button named like the picker whose value is the chosen label; a press shows the
    /// choices.
    fn chip_button(&self, fg: Hsla, bg: Hsla) -> Node {
        let p = &self.palette;
        let open = self.list;
        let on_list = self.on_list.clone();
        let node = labeled("frame-chip", Role::Button, Name::from(self.picker.clone()))
            .value(self.current_label())
            .description(if open {
                "Close the choices"
            } else {
                "Show the choices"
            });
        self.ring(node)
            .flex()
            .items_center()
            .gap(px(6.0))
            .h(px(24.0))
            .px(px(10.0))
            .rounded_full()
            .bg(bg)
            .cursor_pointer()
            .on_click(move |_, window, cx| on_list(!open, window, cx))
            .child(
                div()
                    .w(px(6.0))
                    .h(px(6.0))
                    .rounded_full()
                    .bg(gpui::rgb(p.cyan)),
            )
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(fg)
                    .child(self.current_label()),
            )
            .child(
                div()
                    .text_size(px(9.0))
                    .text_color(fg.opacity(0.7))
                    .child(if open { "▴" } else { "▾" }),
            )
    }

    /// The frame drawn around `content` (the caller's elements, placed in [`Housing::content`]'s rect).
    pub fn render(self, content: Vec<AnyElement>) -> AnyElement {
        self.render_with_motion(content, false)
    }

    /// Also respect a host's own Reduce Motion override.
    pub fn render_with_motion(self, content: Vec<AnyElement>, reduce: bool) -> AnyElement {
        match self.frame {
            Housing::Glass => self.glass(content),
            Housing::Stage => self.stage(content),
            Housing::Device => self.device(content, reduce),
        }
    }

    fn root(&self) -> gpui::Stateful<Div> {
        let on_hover = self.on_hover.clone();
        let root = match &self.mover {
            Some(m) => mover::wire(
                labeled("frame", Role::Group, Name::from(m.name().clone()))
                    .description(m.description())
                    .into_element(),
                m,
            ),
            None => div().id("frame"),
        };
        root.relative()
            .w(px(self.width))
            .h(px(self.height))
            // a key press under a still pointer is no pointer leaving: the controls stay while the keyboard works
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_hover(move |over, window, cx| on_hover(*over, window, cx))
    }

    fn glass(mut self, content: Vec<AnyElement>) -> AnyElement {
        let p = self.palette.clone();
        let (w, h, r) = (self.width, self.height, 16.0);
        let light = self.ground == Ground::Light;
        let (fg, chip_bg, hair) = if light {
            (c(p.navy, 1.0), c(0xffffff, 0.78), c(p.navy, 0.16))
        } else {
            (c(p.ice, 1.0), c(p.ink, 0.62), c(0xffffff, 0.16))
        };
        let ground = if light {
            linear_gradient(
                180.0,
                linear_color_stop(c(p.glass[1], 0.9), 0.0),
                linear_color_stop(c(p.ice, 0.86), 1.0),
            )
        } else {
            linear_gradient(
                180.0,
                linear_color_stop(c(p.glass[0], 0.92), 0.0),
                linear_color_stop(c(p.ink, 0.9), 1.0),
            )
        };
        let mut shadows = vec![drop(if light { 0.22 } else { 0.45 }, 8.0, 26.0)];
        match self.glow {
            GlowMode::Live => shadows.push(glow(p.spark, 0.35, 22.0, 0.0)),
            GlowMode::Waking => shadows.push(glow(p.dusk[1], 0.30, 22.0, 0.0)),
            GlowMode::Rest => {}
        }
        let edge = (self.glow != GlowMode::Rest).then(|| {
            let live = self.glow == GlowMode::Live;
            div()
                .absolute()
                .bottom_0()
                .left(px(r))
                .w(px(w - 2.0 * r))
                .h(px(2.0))
                .rounded_full()
                .bg(if live {
                    linear_gradient(
                        90.0,
                        linear_color_stop(c(p.spark, 0.0), 0.0),
                        linear_color_stop(c(p.spark, 1.0), 0.5),
                    )
                } else {
                    linear_gradient(
                        90.0,
                        linear_color_stop(c(p.dusk[0], 1.0), 0.0),
                        linear_color_stop(c(p.dusk[2], 1.0), 1.0),
                    )
                })
                .shadow(vec![glow(
                    if live { p.spark } else { p.dusk[1] },
                    0.9,
                    10.0,
                    1.0,
                )])
        });
        let (shown, full) = (self.shown, self.full);
        // the chip opens the choices as a row in the foot band, never over the content
        let picker: AnyElement = if full || self.list {
            div()
                .p(px(3.0))
                .rounded_full()
                .bg(chip_bg)
                .child(self.segments(fg, Skin::Round))
                .into_any_element()
        } else {
            self.chip_button(fg, chip_bg).into_any_element()
        };
        let top = div()
            .absolute()
            .top(px(8.0))
            .right(px(8.0))
            .flex()
            .gap(px(6.0))
            .opacity(if shown { 1.0 } else { 0.0 })
            .child(self.frame_button(fg, chip_bg, Skin::Round))
            .child(self.close_button(fg, chip_bg, Skin::Round));
        let options = std::mem::take(&mut self.options);
        let status = std::mem::take(&mut self.status);
        self.root()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(r))
                    .bg(ground)
                    .shadow(shadows),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(r))
                    .border_1()
                    .border_color(hair),
            )
            .child(
                div()
                    .absolute()
                    .top(px(1.0))
                    .left(px(r))
                    .w(px(w - 2.0 * r))
                    .h(px(1.0))
                    .bg(c(0xffffff, if light { 0.6 } else { 0.22 })),
            )
            .children(content)
            // the picker first: the first tab stop the keyboard lands on
            .child(
                div()
                    .absolute()
                    .left(px(10.0))
                    .bottom(px(8.0))
                    .opacity(if shown || full { 1.0 } else { 0.6 })
                    .child(picker),
            )
            // the status always, then a full picker's options while shown, along the top band
            .child(
                div()
                    .absolute()
                    .top(px(if full { 6.0 } else { 7.0 }))
                    .left(px(8.0))
                    .flex()
                    .gap(px(4.0))
                    .children(status)
                    .child(
                        div()
                            .flex()
                            .gap(px(4.0))
                            .opacity(if shown { 1.0 } else { 0.0 })
                            .children(options),
                    ),
            )
            .child(top)
            .children(edge)
            .into_any_element()
    }

    fn stage(mut self, content: Vec<AnyElement>) -> AnyElement {
        let p = self.palette.clone();
        let (w, h) = (self.width, self.height);
        let rect = self.frame.content(w, h, self.full);
        let light = self.ground == Ground::Light;
        let (gc, ga) = match self.glow {
            GlowMode::Live => (p.spark, 0.85),
            GlowMode::Waking => (p.dusk[1], 0.7),
            GlowMode::Rest => (0x000000, if light { 0.32 } else { 0.8 }),
        };
        let foot_w = rect.w * 0.38;
        let floor = div()
            .absolute()
            .left(px(rect.x + (rect.w - foot_w) / 2.0))
            .top(px(rect.y + rect.h - 9.0))
            .w(px(foot_w))
            .h(px(6.0))
            .rounded_full()
            .bg(c(gc, ga * 0.45))
            .shadow(vec![glow(gc, ga * 0.85, 16.0, 2.0)]);
        let (shown, full) = (self.shown, self.full);
        let status = std::mem::take(&mut self.status);
        let pill_shown = shown || !status.is_empty();
        let fg = c(p.ice, 0.95);
        let picker: AnyElement = if full {
            self.segments(fg, Skin::Round).into_any_element()
        } else {
            self.dots().into_any_element()
        };
        let pill = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .h(px(30.0))
            .px(px(10.0))
            .rounded_full()
            .bg(c(p.ink, 0.82))
            .border_1()
            .border_color(c(0xffffff, 0.16))
            .shadow(vec![drop(0.35, 4.0, 14.0)])
            .child(picker);
        // A full picker's choices fill the pill (nine looks are about 400 pt), so the status, the frame choice and the
        // close stand in the top band, right of the options
        let wash = c(0xffffff, 0.08);
        let rule = div().w(px(1.0)).h(px(14.0)).bg(c(0xffffff, 0.2));
        let mut tail = status;
        tail.extend((!full).then(|| rule.into_any_element()));
        tail.push(self.frame_button(fg, wash, Skin::Round).into_any_element());
        tail.push(self.close_button(fg, wash, Skin::Round).into_any_element());
        let top = full.then(|| std::mem::take(&mut tail));
        let pill = pill.children(tail);
        let options = std::mem::take(&mut self.options);
        self.root()
            .child(floor)
            .children(content)
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(px(4.0))
                    .flex()
                    .justify_center()
                    .opacity(if pill_shown { 1.0 } else { 0.0 })
                    .child(pill),
            )
            .when(full, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(6.0))
                        .left(px(8.0))
                        .flex()
                        .gap(px(4.0))
                        .opacity(if shown { 1.0 } else { 0.0 })
                        .children(options),
                )
            })
            .children(top.map(|tail| {
                div()
                    .absolute()
                    .top(px(5.0))
                    .right(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .opacity(if pill_shown { 1.0 } else { 0.0 })
                    .children(tail)
            }))
            .into_any_element()
    }

    fn device(mut self, content: Vec<AnyElement>, reduce: bool) -> AnyElement {
        let p = self.palette.clone();
        let (w, h) = (self.width, self.height);
        let full = self.full;
        let keys_h = if full { DEVICE_KEYS_FULL } else { DEVICE_KEYS };
        let (sx, sy) = (DEVICE_INSET, DEVICE_HEADER);
        let (sw, sh) = (w - 2.0 * DEVICE_INSET, h - DEVICE_HEADER - keys_h);
        let mut shadows = vec![drop(0.5, 8.0, 24.0)];
        let (words, led): (Vec<(String, u32)>, Option<u32>) = {
            let title = (self.title.to_uppercase(), p.cyan);
            match self.glow {
                GlowMode::Live => {
                    shadows.push(glow(p.spark, 0.28, 18.0, 0.0));
                    (vec![("LIVE".into(), p.spark), title], Some(p.spark))
                }
                GlowMode::Waking => {
                    shadows.push(glow(p.dusk[1], 0.25, 18.0, 0.0));
                    (vec![("WAKE".into(), p.dusk[2]), title], Some(p.dusk[2]))
                }
                GlowMode::Rest => (vec![title], None),
            }
        };
        let status = std::mem::take(&mut self.status);
        // the dot line leaves room for the header's keys (and a status)
        let reserve = if status.is_empty() { 120.0 } else { 220.0 };
        let cols = ((w - reserve) / (6.0 * DOT_PITCH)).floor().max(4.0) as usize;
        let mut screen = div()
            .absolute()
            .left(px(sx))
            .top(px(sy))
            .w(px(sw))
            .h(px(sh))
            .rounded(px(6.0))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(gpui::rgb(p.navy), 0.0),
                linear_color_stop(gpui::rgb(p.ink), 1.0),
            ))
            .border_1()
            .border_color(c(p.lift, 0.45));
        // faint scanlines on the screen's ground (under the content)
        let mut y = 2.0;
        while y < sh - 1.0 {
            screen = screen.child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(y))
                    .w(px(sw))
                    .h(px(1.0))
                    .bg(c(0x000000, 0.12)),
            );
            y += 3.0;
        }
        let fg = c(p.ice, 0.75);
        let key_bg: Hsla = gpui::rgb(p.key).into();
        let header = div()
            .absolute()
            .top(px(5.0))
            .right(px(8.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .children(status)
            .child(
                labeled("frame-light", Role::Image, "Status light")
                    .description(match self.glow {
                        GlowMode::Live => "live",
                        GlowMode::Waking => "waking",
                        GlowMode::Rest => "at rest",
                    })
                    .w(px(8.0))
                    .h(px(8.0))
                    .rounded_full()
                    .bg(gpui::rgb(led.unwrap_or(p.light_off)))
                    .when_some(led, |el, led| el.shadow(vec![glow(led, 0.9, 8.0, 1.0)])),
            )
            .child(self.frame_button(fg, key_bg, Skin::Key))
            .child(self.close_button(fg, key_bg, Skin::Key));
        let keys = self.segments(fg, Skin::Key);
        let options = std::mem::take(&mut self.options);
        self.root()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(12.0))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(gpui::rgb(p.chassis), 0.0),
                        linear_color_stop(gpui::rgb(p.ink), 1.0),
                    ))
                    .border_1()
                    .border_color(gpui::rgb(p.royal))
                    .shadow(shadows),
            )
            .child(dot_line(&words, cols, p.dot_off, reduce))
            .child(screen)
            .children(content)
            // the keys first: the first tab stop the keyboard lands on
            .child(
                div()
                    .absolute()
                    .left(px(DEVICE_INSET))
                    .bottom(px(if full { 40.0 } else { 7.0 }))
                    .child(keys),
            )
            .child(header)
            .when(full, |el| {
                el.child(
                    div()
                        .absolute()
                        .left(px(DEVICE_INSET))
                        .bottom(px(4.0))
                        .flex()
                        .gap(px(4.0))
                        .children(options),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "frame_tests.rs"]
mod tests;

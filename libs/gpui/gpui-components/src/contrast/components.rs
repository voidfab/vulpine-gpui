//! High contrast for gpui-component's own controls: [`high`] takes gpui-component's palette ([`ThemeColor`], the one
//! its buttons, scrollbar and focus ring read) and the grounds a window draws them on, and lifts the words, edges and
//! marks to the floors of [`super`]: a button's words 4.5:1 over its fill, its edge 3:1 over the ground, a disabled
//! button's words 3:1, a link 7:1, the scrollbar's thumb and the focus ring 3:1. The fills (a button's ground, the
//! selected one's, the track) stay as they are, so quiet fills stay quiet; the hues stay, as in [`super::high`].
//!
//! [`drawn`] says what each control resolves to over a ground, as gpui-component 0.8.1 draws it
//! (`src/button/button.rs`: `ButtonVariant::normal`, `selected`, `disabled`, `outline_background`; `Theme::
//! input_background`; the Base scrollbar's track and thumb), each color composited to what reaches the screen. The
//! tests hold every control to its floors on both color sets, dark and light, from that table.
//!
//! Library-shaped: gpui-component's palette and plain colors in, the palette out; nothing here knows a window.

use gpui::{Hsla, Rgba};
use gpui_component::{Colorize, ThemeColor};

use super::{least, lift, DISABLED, LINES, MARKS, ON_FILL, WORDS};

/// A gpui-component control the kit's windows draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// A plain button (`Button::new`, the kit's `elements::button`).
    Button,
    /// The same, outlined (`.outline()`).
    Outlined,
    /// The same, chosen (`.selected(true)`).
    Selected,
    /// The same, grayed (`.disabled(true)`: "Apply" with nothing to send).
    Disabled,
    /// A success button (`.success()`).
    Success,
    /// A link button (`.link()`).
    Link,
    /// The scrollbar's thumb on its track.
    Scrollbar,
    /// The focus ring around a focused control.
    FocusRing,
}

impl Control {
    pub const ALL: [Control; 8] = [
        Control::Button,
        Control::Outlined,
        Control::Selected,
        Control::Disabled,
        Control::Success,
        Control::Link,
        Control::Scrollbar,
        Control::FocusRing,
    ];

    /// The floors in high contrast: its words over its fill, and its edge (the control's boundary, the thumb, the
    /// ring) over what is under it. `None`: the control has none to hold.
    pub fn floors(self) -> (Option<f64>, Option<f64>) {
        match self {
            Control::Button | Control::Outlined | Control::Selected => (Some(ON_FILL), Some(MARKS)),
            Control::Disabled => (Some(DISABLED), None),
            Control::Success => (Some(ON_FILL), None),
            Control::Link => (Some(WORDS), None),
            Control::Scrollbar | Control::FocusRing => (None, Some(MARKS)),
        }
    }
}

/// One control as it reaches the screen over a ground: its fill, its words over the fill and its edge (each
/// composited, opaque). The edge is measured over `under`: the ground, or the track for the scrollbar's thumb.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    pub fill: Rgba,
    pub words: Option<Rgba>,
    pub edge: Option<Rgba>,
    pub under: Rgba,
}

impl Drawn {
    /// The ratios the floors judge: words over the fill, the edge over what is under it.
    pub fn ratios(&self) -> (Option<f64>, Option<f64>) {
        (
            self.words.map(|w| crate::theme::contrast(w, self.fill)),
            self.edge.map(|e| crate::theme::contrast(e, self.under)),
        )
    }

    /// Whether it stands `control`'s floors.
    pub fn meets(&self, control: Control) -> bool {
        let (words, edge) = self.ratios();
        let (words_floor, edge_floor) = control.floors();
        words_floor.is_none_or(|f| words.is_some_and(|r| r >= f))
            && edge_floor.is_none_or(|f| edge.is_some_and(|r| r >= f))
    }
}

fn rgba(c: Hsla) -> Rgba {
    Rgba::from(c)
}

/// `top` composited over the opaque `under`.
fn over(top: Rgba, under: Rgba) -> Rgba {
    let a = top.a.clamp(0.0, 1.0);
    let mix = |t: f32, u: f32| t * a + u * (1.0 - a);
    Rgba {
        r: mix(top.r, under.r),
        g: mix(top.g, under.g),
        b: mix(top.b, under.b),
        a: 1.0,
    }
}

/// gpui-component's `Theme::input_background`: the input's ink at 30 % in a dark theme, the background in a light.
fn input_background(c: &ThemeColor, dark: bool) -> Hsla {
    if dark {
        c.input.mix_oklab(Hsla::transparent_black(), 0.3)
    } else {
        c.background
    }
}

/// What `control` resolves to over `ground` with palette `c` (`dark`: gpui-component's mode).
pub fn drawn(control: Control, c: &ThemeColor, dark: bool, ground: Rgba) -> Drawn {
    let on = |x: Hsla| over(rgba(x), ground);
    match control {
        Control::Button | Control::Selected | Control::Outlined => {
            let fill = match control {
                Control::Button => on(c.button),
                Control::Selected => on(c.button_active),
                _ => on(input_background(c, dark)),
            };
            Drawn {
                fill,
                words: Some(over(rgba(c.button_foreground), fill)),
                edge: Some(on(c.input)),
                under: ground,
            }
        }
        Control::Disabled => {
            let fill = on(input_background(c, dark).opacity(0.5));
            Drawn {
                fill,
                words: Some(over(rgba(c.muted_foreground.opacity(0.5)), fill)),
                edge: Some(on(c.input.opacity(0.5))),
                under: ground,
            }
        }
        Control::Success => {
            let fill = on(c.button_success);
            Drawn {
                fill,
                words: Some(over(rgba(c.button_success_foreground), fill)),
                edge: Some(on(c.button_success)),
                under: ground,
            }
        }
        Control::Link => Drawn {
            fill: ground,
            words: Some(on(c.link)),
            edge: None,
            under: ground,
        },
        Control::Scrollbar => {
            let track = on(c.scrollbar);
            Drawn {
                fill: track,
                words: None,
                edge: Some(over(rgba(c.scrollbar_thumb), track)),
                under: track,
            }
        }
        Control::FocusRing => Drawn {
            fill: ground,
            words: None,
            edge: Some(on(c.ring)),
            under: ground,
        },
    }
}

/// `ink` moved toward white or black (whichever stands further from `grounds`) in 64 even steps until `ok` holds;
/// as it is when it already does, the pole when no step does.
fn lift_until(ink: Rgba, grounds: &[Rgba], ok: impl Fn(Rgba) -> bool) -> Rgba {
    if ok(ink) {
        return ink;
    }
    let white = Rgba {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let black = Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    let pole = if least(white, grounds) >= least(black, grounds) {
        white
    } else {
        black
    };
    for step in 1..=64u16 {
        let t = f32::from(step) / 64.0;
        let at = Rgba {
            r: ((ink.r + (pole.r - ink.r) * t) * 255.0).round() / 255.0,
            g: ((ink.g + (pole.g - ink.g) * t) * 255.0).round() / 255.0,
            b: ((ink.b + (pole.b - ink.b) * t) * 255.0).round() / 255.0,
            a: 1.0,
        };
        if ok(at) {
            return at;
        }
    }
    pole
}

/// `colors` in high contrast over `grounds` (the window's page, sidebar and raised grounds; the first is the one a
/// translucent edge or ink is made opaque over). `dark` is gpui-component's mode.
pub fn high(colors: &mut ThemeColor, dark: bool, grounds: &[Rgba]) {
    let Some(&first) = grounds.first() else {
        return;
    };
    let solid = |x: Hsla| over(rgba(x), first);
    let set = |x: &mut Hsla, to: Rgba| *x = Hsla::from(to);

    // Words over the grounds, and the lines, edges and marks over them.
    let foreground = lift(solid(colors.foreground), grounds, WORDS);
    set(&mut colors.foreground, foreground);
    let link = lift(solid(colors.link), grounds, WORDS);
    for x in [
        &mut colors.link,
        &mut colors.link_hover,
        &mut colors.link_active,
    ] {
        set(x, link);
    }
    let input = lift(solid(colors.input), grounds, MARKS);
    set(&mut colors.input, input);
    let border = lift(solid(colors.border), grounds, LINES);
    set(&mut colors.border, border);
    let ring = lift(solid(colors.ring), grounds, MARKS);
    set(&mut colors.ring, ring);

    // The fills as each ground shows them (they are not moved).
    let fills = |fill: Hsla| grounds.iter().map(move |g| over(rgba(fill), *g));
    let quiet: Vec<Rgba> = fills(colors.button)
        .chain(fills(colors.button_active))
        .chain(fills(input_background(colors, dark)))
        .collect();
    let words = lift(solid(colors.button_foreground), &quiet, ON_FILL);
    set(&mut colors.button_foreground, words);
    let success: Vec<Rgba> = fills(colors.button_success).collect();
    let words = lift(solid(colors.button_success_foreground), &success, ON_FILL);
    set(&mut colors.button_success_foreground, words);

    // The scrollbar's thumb over its track on each ground.
    let tracks: Vec<Rgba> = fills(colors.scrollbar).collect();
    let thumb = lift(solid(colors.scrollbar_thumb), &tracks, MARKS);
    set(&mut colors.scrollbar_thumb, thumb);
    let thumb_hover = lift(solid(colors.scrollbar_thumb_hover), &tracks, MARKS);
    set(&mut colors.scrollbar_thumb_hover, thumb_hover);

    // Muted words: 7:1 over the grounds, and still 3:1 at the half strength a disabled control draws them in, over
    // its half-strength fill.
    let disabled: Vec<Rgba> = fills(input_background(colors, dark).opacity(0.5)).collect();
    let muted = lift_until(solid(colors.muted_foreground), grounds, |m| {
        least(m, grounds) >= WORDS
            && disabled.iter().all(|fill| {
                let half = Rgba { a: 0.5, ..m };
                crate::theme::contrast(over(half, *fill), *fill) >= DISABLED
            })
    });
    set(&mut colors.muted_foreground, muted);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{hex, Theme, LIGHT_TOKEN_FILES, TOKEN_FILES};

    /// Each shipped token file in high contrast: its name, its grounds and gpui-component's palette for its side.
    fn windows() -> Vec<(&'static str, Vec<Rgba>, bool)> {
        TOKEN_FILES
            .iter()
            .chain(LIGHT_TOKEN_FILES.iter())
            .map(|(name, _)| {
                let t = super::super::high(Theme::named(name).expect("a shipped file"));
                let grounds = vec![hex(&t.ui.ground), hex(&t.ui.sunken), hex(&t.ui.raised)];
                (*name, grounds, !t.is_light())
            })
            .collect()
    }

    fn palette(dark: bool) -> ThemeColor {
        if dark {
            *ThemeColor::dark()
        } else {
            *ThemeColor::light()
        }
    }

    /// Where `control` falls short of its floors, plain and in high contrast, over every ground of every file.
    fn short(control: Control) -> (Vec<String>, Vec<String>) {
        let (mut plain, mut lifted) = (Vec::new(), Vec::new());
        for (name, grounds, dark) in windows() {
            let before = palette(dark);
            let mut after = before;
            high(&mut after, dark, &grounds);
            for g in &grounds {
                let b = drawn(control, &before, dark, *g);
                if !b.meets(control) {
                    plain.push(format!("{name} {:?}", b.ratios()));
                }
                let a = drawn(control, &after, dark, *g);
                if !a.meets(control) {
                    lifted.push(format!("{name} {:?} {a:?}", a.ratios()));
                }
            }
        }
        (plain, lifted)
    }

    /// The control stands its floors on Fox and Slate, dark and light, over every ground in high contrast, and
    /// falls short somewhere without it (so the mode is what lifts it).
    fn lifted_by_the_mode(control: Control) {
        let (plain, lifted) = short(control);
        assert!(
            lifted.is_empty(),
            "{control:?} short in high contrast: {lifted:#?}"
        );
        assert!(
            !plain.is_empty(),
            "{control:?} already stands its floors without the mode"
        );
    }

    #[test]
    fn a_button_reads_and_shows_its_edge_in_high_contrast() {
        lifted_by_the_mode(Control::Button);
    }

    #[test]
    fn an_outlined_button_reads_and_shows_its_edge_in_high_contrast() {
        lifted_by_the_mode(Control::Outlined);
    }

    #[test]
    fn a_selected_button_reads_and_shows_its_edge_in_high_contrast() {
        lifted_by_the_mode(Control::Selected);
    }

    /// "Apply" with nothing to send: grayed, still read at 3:1.
    #[test]
    fn a_disabled_button_is_still_read_in_high_contrast() {
        lifted_by_the_mode(Control::Disabled);
    }

    #[test]
    fn a_success_button_reads_in_high_contrast() {
        lifted_by_the_mode(Control::Success);
    }

    /// gpui-component's own links already stand 7:1 on every shipped ground (none fails); the mode keeps them there.
    #[test]
    fn a_link_reads_in_high_contrast() {
        let (_, lifted) = short(Control::Link);
        assert!(
            lifted.is_empty(),
            "Link short in high contrast: {lifted:#?}"
        );
    }

    #[test]
    fn the_scrollbar_thumb_shows_on_its_track_in_high_contrast() {
        lifted_by_the_mode(Control::Scrollbar);
    }

    #[test]
    fn the_focus_ring_shows_in_high_contrast() {
        lifted_by_the_mode(Control::FocusRing);
    }

    /// The fills stay: a button's ground, the chosen one's, the success fill and the track are gpui-component's own,
    /// and lifting twice is lifting once.
    #[test]
    fn the_fills_stay_and_twice_is_once() {
        for (name, grounds, dark) in windows() {
            let before = palette(dark);
            let mut after = before;
            high(&mut after, dark, &grounds);
            assert_eq!(
                (
                    after.button,
                    after.button_active,
                    after.button_success,
                    after.scrollbar
                ),
                (
                    before.button,
                    before.button_active,
                    before.button_success,
                    before.scrollbar
                ),
                "{name}"
            );
            let mut again = after;
            high(&mut again, dark, &grounds);
            for control in Control::ALL {
                for g in &grounds {
                    assert_eq!(
                        drawn(control, &again, dark, *g).ratios(),
                        drawn(control, &after, dark, *g).ratios(),
                        "{name} {control:?}"
                    );
                }
            }
        }
    }
}

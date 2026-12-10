//! After reference #86 (one request blooming into many calls: a radial burst on a grid). The set's delight card.
//!
//! [`Fanout`]: a burst on a faint grid with corner marks (a ray per call: angle in call order, length its time, color
//! its family, the slow ones called out), a headline and a line of detail, and a stat row. Light: the core alone
//! carries a bloom; the called-out rays stay brighter as the rest settle. Motion: the rays bloom out of the core, short
//! ones first (`bloom`, 400 ms, out-expo), then the fresh light settles (`decay`, 300 ms, ease out, from 360 ms): rays
//! dim to their resting alpha and the core's halo draws in.

use gpui::{
    canvas, div, px, AnyElement, App, IntoElement, ParentElement, Rgba, SharedString, Styled,
    Window,
};

use super::chrome::{self, mono, slot, stats, Stat};
use super::{ease, CardColors, Cue, DashBody, Phase};
use crate::chart::burst::{Burst, Spoke};
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_components::theme;
use vulpine_gpui_looks::paint::PaintMode;

/// One call: its family (an index into the card's family colors), its time (ms) and whether it is called out.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub family: usize,
    pub ms: f32,
    pub loud: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fanout {
    pub title: SharedString,
    pub subtitle: SharedString,
    pub flag: Option<SharedString>,
    pub calls: Vec<Call>,
    /// The families' names, in the order of their colors.
    pub families: Vec<SharedString>,
    pub headline: SharedString,
    pub detail: SharedString,
    pub stats: Vec<Stat>,
}

impl Fanout {
    /// The rays, in call order round the core; length is the call's share of the slowest.
    pub fn rays(&self, colors: &[Rgba], loud: Rgba) -> Vec<Spoke> {
        let slowest = self.calls.iter().map(|c| c.ms).fold(1.0_f32, f32::max);
        let n = self.calls.len().max(1) as f32;
        self.calls
            .iter()
            .enumerate()
            .map(|(i, c)| Spoke {
                angle: i as f32 / n,
                // A square root, so the many quick calls still bloom when one slow call sets the scale.
                length: (c.ms / slowest).clamp(0.0, 1.0).sqrt(),
                color: if c.loud {
                    loud
                } else {
                    colors[c.family % colors.len().max(1)]
                },
                loud: c.loud,
            })
            .collect()
    }
}

/// A faint grid every 28 px with a cross at each corner's inset.
fn grid(color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window: &mut Window, cx: &mut App| {
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let mut shapes = Vec::new();
            let mut x = 14.0;
            while x < w {
                shapes.push(Figure::Rect {
                    x,
                    y: 0.0,
                    w: 1.0,
                    h,
                    color,
                    radius: 0.0,
                });
                x += 28.0;
            }
            let mut y = 14.0;
            while y < h {
                shapes.push(Figure::Rect {
                    x: 0.0,
                    y,
                    w,
                    h: 1.0,
                    color,
                    radius: 0.0,
                });
                y += 28.0;
            }
            let mark = with_alpha(color, (color.a * 3.0).min(1.0));
            for (cx_, cy_) in [
                (24.0, 24.0),
                (w - 24.0, 24.0),
                (24.0, h - 24.0),
                (w - 24.0, h - 24.0),
            ] {
                shapes.push(Figure::Rect {
                    x: cx_ - 5.0,
                    y: cy_,
                    w: 11.0,
                    h: 1.0,
                    color: mark,
                    radius: 0.0,
                });
                shapes.push(Figure::Rect {
                    x: cx_,
                    y: cy_ - 5.0,
                    w: 1.0,
                    h: 11.0,
                    color: mark,
                    radius: 0.0,
                });
            }
            look::paint(&shapes, origin, window, cx);
        },
    )
    .absolute()
    .inset_0()
}

impl Fanout {
    /// The slow or failed calls wear the ink's
    /// warning role, so a caption names the role ("the warning color"), never a hue.
    pub fn loud(ink: &CardColors) -> gpui::Rgba {
        ink.warn
    }
}

impl DashBody for Fanout {
    fn name(&self) -> SharedString {
        self.title.clone()
    }

    fn width(&self) -> f32 {
        440.0
    }

    fn cues(&self, old: Option<&Self>) -> Vec<Cue> {
        if old.is_some_and(|o| o.calls == self.calls) {
            return Vec::new();
        }
        vec![
            Cue::new("bloom", ease::SWEEP, ease::OUT_EXPO),
            Cue::new("decay", 0.30, ease::OUT).after(0.36),
        ]
    }

    fn draw(
        &self,
        _old: Option<&Self>,
        phase: &Phase,
        look: PaintMode,
        ink: &CardColors,
    ) -> AnyElement {
        let colors = [with_alpha(ink.text, 0.8), ink.cool, ink.violet, ink.pink];
        let burst = Burst::new(
            self.rays(&colors, Fanout::loud(ink)),
            Fanout::loud(ink),
            with_alpha(ink.muted, 0.6),
        )
        .bloom(phase.get("bloom"))
        .decay(phase.get("decay"))
        .fx(ink.light.core);
        let mut legend = div().flex().flex_wrap().gap(px(12.0));
        for (i, name) in self.families.iter().enumerate() {
            legend = legend.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().w(px(10.0)).h(px(2.0)).bg(colors[i % colors.len()]))
                    .child(mono(name.clone(), chrome::SMALL, ink.muted)),
            );
        }
        legend = legend.child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().w(px(10.0)).h(px(2.0)).bg(Fanout::loud(ink)))
                .child(mono("slow or failed", chrome::SMALL, Fanout::loud(ink))),
        );
        let says = format!("{}: {}", self.headline, self.detail);
        let status = self
            .flag
            .as_ref()
            .map(|f| mono(f.clone(), chrome::BODY, Fanout::loud(ink)))
            .unwrap_or_else(|| mono(self.subtitle.clone(), chrome::SMALL, ink.muted));
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(chrome::header(&self.title, status, ink))
            .child(mono(self.subtitle.clone(), chrome::SMALL, ink.muted))
            .child(
                div()
                    .relative()
                    .h(px(280.0))
                    .w_full()
                    .bg(with_alpha(ink.ground, 0.55))
                    .child(grid(with_alpha(ink.rule, 0.9)))
                    .child(slot(
                        format!("{}-burst", self.title),
                        format!("{} burst", self.title),
                        says,
                        280.0,
                        look,
                        burst,
                    )),
            )
            .child(legend)
            .child(
                div()
                    .text_size(px(15.0))
                    .font_family(theme::SANS)
                    .text_color(ink.text)
                    .child(self.headline.clone()),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .font_family(theme::SANS)
                    .text_color(ink.muted)
                    .child(self.detail.clone()),
            )
            .child(stats(&self.stats, ink))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dash::fixtures;

    #[test]
    fn rays_follow_the_calls_and_the_slowest_is_full_length() {
        let f = fixtures::fanout(0);
        let rays = f.rays(&[CardColors::PHOSPHOR.text], CardColors::PHOSPHOR.amber);
        assert_eq!(rays.len(), f.calls.len());
        assert!(rays.iter().any(|r| r.length == 1.0));
        assert_eq!(
            rays.iter().filter(|r| r.loud).count(),
            f.calls.iter().filter(|c| c.loud).count()
        );
        assert_eq!(f.cues(None).len(), 2);
        assert!(f.cues(Some(&f)).is_empty());
    }

    /// In every token file the slow or failed rays wear the warning role, the color the caption names, and no
    /// caption names a hue.
    #[test]
    fn slow_rays_wear_the_warning_role_the_caption_names() {
        use vulpine_gpui_components::theme::TokenSet;
        let f = fixtures::fanout(0);
        for set in TokenSet::ALL {
            for dark in [true, false] {
                let ink = CardColors::of(&set.theme(dark));
                for r in f.rays(&[ink.text], Fanout::loud(&ink)) {
                    if r.loud {
                        assert_eq!(r.color, ink.warn, "{set:?} dark={dark}");
                    }
                }
            }
        }
        let words = format!("{} {} {:?}", f.headline, f.detail, f.flag).to_lowercase();
        for hue in ["amber", "red", "orange", "yellow", "crimson"] {
            assert!(
                !words.split(|c: char| !c.is_alphabetic()).any(|w| w == hue),
                "{hue}: {words}"
            );
        }
    }
}

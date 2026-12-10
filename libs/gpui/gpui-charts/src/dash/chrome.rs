//! The cards' terminal chrome: a frame with corner brackets and a ruler down its left edge, a header (a title, a
//! hatched rule, a status), the hero figure (the one glowing number per card), chips, bracketed toggles, a stat row and
//! the chart slot. Words and colors in; nothing here knows a card's meaning.

use gpui::{
    canvas, div, px, App, Div, FontWeight, IntoElement, ParentElement, Rgba, Role, SharedString,
    Styled, Window,
};

use super::CardColors;
use crate::chart::fx::{glow, scanlines};
use crate::chart::{chart, Chart};
use vulpine_gpui_components::a11y::{labeled, Node};
use vulpine_gpui_components::continuous::Continuous as _;
use vulpine_gpui_components::look::{self, with_alpha, Figure};
use vulpine_gpui_components::theme;
use vulpine_gpui_looks::paint::PaintMode;

/// The words' sizes.
pub const TITLE: f32 = 13.0;
pub const SMALL: f32 = 11.0;
pub const BODY: f32 = 12.0;

/// Mono text.
pub fn mono(text: impl Into<SharedString>, size: f32, color: Rgba) -> Div {
    div()
        .font_family(theme::MONO)
        .text_size(px(size))
        .text_color(color)
        .child(text.into())
}

/// A card's frame: a region named `name`, `width` px wide (`None`: the width its host gives it), on the card ink,
/// corner brackets and a left ruler painted over it. `lift` (0..1, the hover) raises it 2 px and brightens the
/// brackets. With an `edge` in the ink the frame also wears the host's card border and corner radius, the brackets set
/// in by half the radius so they sit inside the rounded corners.
pub fn frame(name: SharedString, width: Option<f32>, lift: f32, ink: &CardColors) -> Node {
    let lift = lift.clamp(0.0, 1.0);
    let bracket = crate::chart::fx::mix(ink.frame, ink.lit, 0.45 * lift);
    let inset = if ink.edge.is_some() {
        0.75 + ink.radius * 0.5
    } else {
        0.75
    };
    let mut node = labeled(
        SharedString::from(format!("card-{name}")),
        Role::Region,
        name,
    )
    .relative()
    .top(px(-2.0 * lift));
    node = match width {
        Some(w) => node.w(px(w)),
        None => node.w_full().min_w_0(),
    };
    if let Some(edge) = ink.edge {
        node = node
            .border_1()
            .border_color(crate::chart::fx::mix(edge, ink.lit, 0.35 * lift))
            .continuous(px(ink.radius));
    }
    node.flex()
        .flex_col()
        .gap(px(12.0))
        .px(px(20.0))
        .py(px(16.0))
        .bg(ink.card)
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window: &mut Window, cx: &mut App| {
                    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                    look::paint(&brackets_at(w, h, bracket, inset), origin, window, cx);
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
}

/// Four corner brackets (12 px arms) and a ruler of short ticks down the left edge, every 9 px.
pub fn brackets(w: f32, h: f32, color: Rgba) -> Vec<Figure> {
    brackets_at(w, h, color, 0.75)
}

/// [`brackets`] set `inset` px in from the edges (inside a rounded card's corners).
pub fn brackets_at(w: f32, h: f32, color: Rgba, inset: f32) -> Vec<Figure> {
    let arm = 12.0;
    let line = |points: Vec<(f32, f32)>| Figure::Line {
        points,
        width: 1.5,
        color,
        dashed: false,
    };
    let (l, t, r, b) = (inset, inset, w - inset, h - inset);
    let mut out = vec![
        line(vec![(l, t + arm), (l, t), (l + arm, t)]),
        line(vec![(r - arm, t), (r, t), (r, t + arm)]),
        line(vec![(l, b - arm), (l, b), (l + arm, b)]),
        line(vec![(r - arm, b), (r, b), (r, b - arm)]),
    ];
    let quiet = with_alpha(color, 0.45);
    let mut y = arm + 9.0;
    let mut k = 0;
    while y < h - arm - 4.0 {
        let long = k % 5 == 0;
        out.push(Figure::Rect {
            x: 6.0,
            y,
            w: if long { 6.0 } else { 3.0 },
            h: 1.0,
            color: quiet,
            radius: 0.0,
        });
        y += 9.0;
        k += 1;
    }
    out
}

/// A rule of fine vertical hatches filling its row (the header's spacer).
pub fn hatch(color: Rgba) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window: &mut Window, cx: &mut App| {
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
            let mut shapes = Vec::new();
            let mut x = 0.0;
            while x < w {
                shapes.push(Figure::Rect {
                    x,
                    y: h * 0.25,
                    w: 1.0,
                    h: h * 0.5,
                    color,
                    radius: 0.0,
                });
                x += 3.0;
            }
            look::paint(&shapes, origin, window, cx);
        },
    )
    .flex_1()
    .h(px(10.0))
}

/// A header: the title, a hatched rule, then `status` on the right.
pub fn header(title: &str, status: impl IntoElement, ink: &CardColors) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .pb(px(10.0))
        .border_b_1()
        .border_color(ink.rule)
        .child(
            mono(title.to_uppercase(), TITLE, ink.text)
                .font_weight(FontWeight::BOLD)
                .flex_none(),
        )
        .child(hatch(with_alpha(ink.muted, 0.55)))
        // A status longer than the card has room for ends in an ellipsis instead of running past the frame.
        .child(div().min_w_0().truncate().child(status))
}

/// A lit status: a dot and a word.
pub fn led(word: impl Into<SharedString>, color: Rgba) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(div().size(px(7.0)).rounded(px(4.0)).bg(color))
        .child(mono(word, BODY, color))
}

/// A row of chips, one of them picked (a time window): bordered boxes, the picked one in a brighter border.
pub fn chips(options: &[&str], picked: usize, ink: &CardColors) -> Div {
    let mut row = div().flex().gap(px(6.0));
    for (i, word) in options.iter().enumerate() {
        let on = i == picked;
        row = row.child(
            div()
                .flex_1()
                .flex()
                .justify_center()
                .py(px(5.0))
                .border_1()
                .border_color(if on { ink.white } else { ink.rule })
                .child(mono(
                    word.to_string(),
                    SMALL,
                    if on { ink.white } else { ink.muted },
                )),
        );
    }
    row
}

/// A bracketed toggle: `[ ON ]` lit or `[ OFF ]` quiet, after its label.
pub fn toggle(label: &str, on: bool, ink: &CardColors) -> Div {
    div()
        .flex()
        .justify_between()
        .child(mono(label.to_uppercase(), BODY, ink.text))
        .child(mono(
            if on { "[ ON ]" } else { "[ OFF ]" },
            BODY,
            if on { ink.lit } else { ink.muted },
        ))
}

/// What a stat says: its label, its value, and whether it needs a look.
#[derive(Clone, Debug, PartialEq)]
pub struct Stat {
    pub label: SharedString,
    pub value: SharedString,
    pub warn: bool,
}

impl Stat {
    pub fn new(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Stat {
        Stat {
            label: label.into(),
            value: value.into(),
            warn: false,
        }
    }

    pub fn warn(mut self, warn: bool) -> Stat {
        self.warn = warn;
        self
    }
}

/// Stats side by side: a small label over its value.
pub fn stats(items: &[Stat], ink: &CardColors) -> Div {
    let mut row = div()
        .flex()
        .pt(px(10.0))
        .border_t_1()
        .border_color(ink.rule);
    for s in items {
        row = row.child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(mono(s.label.clone(), SMALL, ink.muted))
                .child(mono(
                    s.value.clone(),
                    15.0,
                    if s.warn { ink.warn } else { ink.text },
                )),
        );
    }
    row
}

/// How the hero figure carries its light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// The halo's strength (0: none).
    pub glow: f32,
    /// The raster's darkness over the halo (0: none).
    pub scan: f32,
    /// While the figure rolls, its trail's key and the card's clock (the GPU light keeps the old digits' glow as a
    /// phosphor would; painted, nothing is held).
    pub trail: Option<(u64, f64)>,
}

impl Light {
    /// The phosphor default: a soft halo with a faint raster through it.
    pub const PHOSPHOR: Light = Light {
        glow: 0.30,
        scan: 0.22,
        trail: None,
    };
    pub const NONE: Light = Light {
        glow: 0.0,
        scan: 0.0,
        trail: None,
    };

    /// Keep a trail while `cue` runs in `phase`, under the element named `id` (a card's title and its role).
    pub fn rolling(mut self, phase: &super::Phase, cue: &str, id: &str) -> Light {
        self.trail = phase.running(cue).then(|| (super::key(id), phase.now));
        self
    }
}

/// A figure's glyph skeletons where GPUI paints its glyphs: the line shaped as [`look::paint`] shapes it (its glyph
/// positions, its run's font, its own ascent and descent for the baseline), each glyph's ink box from the font (y up
/// from the baseline). Px from the text row's top-left.
#[cfg(target_os = "macos")]
pub(crate) fn figure_emitters(
    text: &str,
    size: f32,
    color: Rgba,
    window: &Window,
) -> Vec<vulpine_gpui_looks::light::Emitter> {
    use gpui::{SharedString, TextRun};
    let system = window.text_system();
    let run = TextRun {
        len: text.len(),
        font: gpui::font(theme::MONO),
        color: color.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = system.shape_line(SharedString::from(text.to_string()), px(size), &[run], None);
    let line_h = size * look::ASCII_LINE;
    let (ascent, descent) = (f32::from(line.ascent), f32::from(line.descent));
    let baseline = (line_h - ascent - descent) / 2.0 + ascent;
    let stroke = size * 0.09;
    let mut emitters = Vec::new();
    for run in &line.runs {
        for g in &run.glyphs {
            let Some(ch) = text.get(g.index..).and_then(|t| t.chars().next()) else {
                continue;
            };
            let Ok(b) = system.typographic_bounds(run.font_id, px(size), ch) else {
                continue;
            };
            let x = f32::from(g.position.x);
            let (x0, w) = (f32::from(b.origin.x), f32::from(b.size.width));
            let (up, h) = (f32::from(b.origin.y), f32::from(b.size.height));
            let ink = [x + x0, baseline - (up + h), x + x0 + w, baseline - up];
            emitters.extend(vulpine_gpui_looks::light::glyph::emit(
                ch, ink, stroke, color,
            ));
        }
    }
    emitters
}

/// The hero figure's GPU light: its glyphs' skeletons placed on the font's own ink boxes (the text system's metrics, so
/// the light sits where GPUI draws each glyph), under the figure kernel, the raster through it and the roll's trail.
/// Text px from the figure's top-left, as [`look::paint`] places a text row.
#[cfg(target_os = "macos")]
fn figure_light(
    text: &str,
    size: f32,
    color: Rgba,
    light: Light,
    window: &Window,
) -> vulpine_gpui_looks::light::Light {
    use vulpine_gpui_looks::light::{Bloom, Scanlines, Trail};
    let emitters = figure_emitters(text, size, color, window);
    let mut out =
        vulpine_gpui_looks::light::Light::new(emitters, Bloom::FIGURE.times(light.glow / 0.30));
    if light.scan > 0.0 {
        out = out.raster(Scanlines {
            depth: (light.scan * 2.0).min(0.9),
            ..Scanlines::CRT
        });
    }
    if let Some((key, now)) = light.trail {
        out = out.trail(Trail::FIGURE, key, now);
    }
    out
}

/// The hero figure: `value` big in `color`, then `unit` small and quiet. Its selective treatment is a halo of offset
/// copies and a 3 px raster through the halo only, so the glyph cores paint last and stay crisp. In a look other than
/// flat or CRT the halo is off (the look carries the texture there). With `ink.light.hero` on the GPU the halo and
/// raster are the GPU light layer's (the glyphs' blur under the cores, a trail while the figure rolls).
pub fn hero(
    value: impl Into<SharedString>,
    unit: impl Into<SharedString>,
    size: f32,
    color: Rgba,
    light: Light,
    look: PaintMode,
    ink: &CardColors,
) -> Div {
    let value: SharedString = value.into();
    let unit: SharedString = unit.into();
    let light = if matches!(look, PaintMode::Flat | PaintMode::Crt) {
        light
    } else {
        Light::NONE
    };
    let text_w = value.chars().count() as f32 * size * look::ASCII_ADVANCE;
    let line_h = size * look::ASCII_LINE;
    let unit_size = (size * 0.36).max(SMALL);
    let unit_x = text_w + size * 0.18;
    let muted = ink.muted;
    let gpu = light.glow > 0.0 && ink.light.hero.is_gpu();
    let figure = value.to_string();
    let small = unit.to_string();
    div()
        .w(px(unit_x
            + small.chars().count() as f32
                * unit_size
                * look::ASCII_ADVANCE
            + 4.0))
        .h(px(line_h))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window: &mut Window, cx: &mut App| {
                    let origin = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
                    let core = Figure::Text {
                        x: 0.0,
                        y: 0.0,
                        text: figure.clone(),
                        size,
                        color,
                    };
                    #[cfg(target_os = "macos")]
                    if gpu {
                        let figure_light = figure_light(&figure, size, color, light, window);
                        vulpine_gpui_components::light::paint(window, bounds, figure_light);
                    }
                    let mut shapes = Vec::new();
                    if light.glow > 0.0 && !gpu {
                        shapes.extend(glow(
                            std::slice::from_ref(&core),
                            size * 0.07,
                            light.glow,
                            f32::MAX,
                            f32::MAX,
                        ));
                    }
                    if light.scan > 0.0 && !gpu {
                        shapes.extend(scanlines(
                            0.0,
                            size * 0.22,
                            text_w,
                            size * 0.82,
                            3.0,
                            light.scan,
                        ));
                    }
                    shapes.push(core);
                    shapes.push(Figure::Text {
                        x: unit_x,
                        y: line_h - unit_size * look::ASCII_LINE - size * 0.1,
                        text: small.clone(),
                        size: unit_size,
                        color: muted,
                    });
                    look::paint(&shapes, origin, window, cx);
                },
            )
            .size_full(),
        )
}

/// A chart in a slot `h` px tall filling the width, named and saying its point.
pub fn slot(
    id: impl Into<SharedString>,
    name: impl Into<SharedString>,
    says: impl Into<String>,
    h: f32,
    look: PaintMode,
    chart_: impl Chart + 'static,
) -> Div {
    let id: SharedString = id.into();
    let name: SharedString = name.into();
    div()
        .h(px(h))
        .w_full()
        .child(chart(gpui::ElementId::Name(id), name, says, look, chart_).size_full())
}

/// A number rolled from `from` to `to` at `t` (0..1), for a counter.
pub fn roll(from: f32, to: f32, t: f32) -> f32 {
    if !(from.is_finite() && to.is_finite()) {
        return to;
    }
    from + (to - from) * t
}

// The figure's light sits on the glyphs GPUI paints (the ink's rows and columns in a headless capture).
#[cfg(all(test, target_os = "macos"))]
mod figure_tests {
    use gpui::{
        canvas, div, AppContext, Context, IntoElement, ParentElement, Render, Styled, Window,
    };

    use vulpine_gpui_components::look::{self, Figure};

    const SIZE: f32 = 40.0;
    const AT: (f32, f32) = (30.0, 20.0);

    /// The view the figure is painted in (named apart from the kit's `look::Figure` it paints).
    struct Digit;

    impl Render for Digit {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().bg(gpui::rgb(0x000000)).child(
                canvas(
                    |_, _, _| (),
                    |_, (), window, cx| {
                        let text = Figure::Text {
                            x: AT.0,
                            y: AT.1,
                            text: "8".into(),
                            size: SIZE,
                            color: gpui::rgb(0xffffff),
                        };
                        look::paint(&[text], (0.0, 0.0), window, cx);
                    },
                )
                .size_full(),
            )
        }
    }

    #[test]
    fn the_figures_light_sits_on_its_painted_glyphs() {
        // The gate without its `kit` feature (one copy of the kit in a workspace test run): the kit set up here.
        let mut gate = vulpine_gpui_gate::gate::Headless::with_init(vulpine_gpui_components::init);
        vulpine_gpui_components::presence::land_at_once(true);
        let handle = gate
            .open("figure", 120.0, 100.0, |_, cx| cx.new(|_| Digit))
            .expect("opens headless");
        let window = handle.into();
        let shot = gate.capture(window).expect("capture");
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for (x, y, p) in shot.enumerate_pixels() {
            if p.0[0] > 128 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
        let ink = [
            x0 as f32 / 2.0,
            y0 as f32 / 2.0,
            (x1 + 1) as f32 / 2.0,
            (y1 + 1) as f32 / 2.0,
        ];
        let emitters = gate
            .app()
            .update_window(window, |_, window, _| {
                super::figure_emitters("8", SIZE, gpui::rgb(0xffffff), window)
            })
            .expect("the window");
        let mut lit = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for e in &emitters {
            let [a, b, c, d] = e.extent();
            lit = [
                lit[0].min(a + AT.0),
                lit[1].min(b + AT.1),
                lit[2].max(c + AT.0),
                lit[3].max(d + AT.1),
            ];
        }
        eprintln!("figure: painted ink {ink:?}, skeleton {lit:?}");
        for k in 0..4 {
            assert!(
                (ink[k] - lit[k]).abs() <= 3.0,
                "edge {k}: ink {ink:?} skeleton {lit:?}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brackets_close_every_corner_and_the_ruler_stays_inside() {
        let shapes = brackets(300.0, 200.0, CardColors::PHOSPHOR.frame);
        assert!(shapes.len() > 4 + 10);
        crate::chart::fx::inside(&shapes, 300.0, 200.0).expect("inside");
    }

    #[test]
    fn a_counter_rolls_between_its_values() {
        assert_eq!(roll(10.0, 20.0, 0.0), 10.0);
        assert_eq!(roll(10.0, 20.0, 0.5), 15.0);
        assert_eq!(roll(10.0, 20.0, 1.0), 20.0);
        assert_eq!(roll(f32::NAN, 20.0, 0.2), 20.0);
    }
}

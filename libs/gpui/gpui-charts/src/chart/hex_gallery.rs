//! The hex charts' gallery, the page beside the chart gallery: the three hex meters, a hexbin of turn latency by hour
//! and the voice backdrop, in one look, at one moment of their motion. The numbers are fixtures made here from a seed
//! (nothing is read); the headless frames test draws it per look and per moment.

use gpui::{
    div, px, Context, Div, FontWeight, IntoElement, ParentElement, Render, Rgba, Role, Styled,
    Window,
};
use gpui_component::Selectable;

use super::hex_cells::hex_chart;
use super::hex_meter::{ink, HexMeter};
use super::hex_motion::{Ease, Tween};
use super::hexbin::{Axis, HexBin, SETTLE_MS, SWEEP_MS};
use crate::hex_voice::{Backdrop, Tune, VoiceInput, VoicePhase};
use vulpine_gpui_components::a11y::labeled;
use vulpine_gpui_components::elements::{button, toolbar};
use vulpine_gpui_components::theme;
use vulpine_gpui_looks::paint::PaintMode;

/// The meters: a name, the value they move from and the value they rest on.
pub const METERS: [(&str, f32, f32); 3] = [
    ("GPU", 0.30, 0.72),
    ("Turn budget", 0.80, 0.45),
    ("Disk", 0.55, 0.88),
];

/// SplitMix64: the fixture is the same on every run and every machine.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    fn normal(&mut self) -> f32 {
        let (a, b) = (self.unit().max(1e-6), self.unit());
        (-2.0 * a.ln()).sqrt() * (std::f32::consts::TAU * b).cos()
    }
}

/// `n` fixture turns, (hour of the day, ms to first audio): a household's day (a morning, a lunch and a long evening),
/// log-normal latency around 700 ms with a tool-call tail near 2.2 s, a little slower in the evening.
#[must_use]
pub fn sample_turns(seed: u64, n: usize) -> Vec<(f32, f32)> {
    let mut rng = Seeded(seed);
    let peaks = [(7.5, 1.2, 0.25), (12.5, 1.0, 0.15), (19.5, 2.2, 0.45)];
    (0..n)
        .map(|_| {
            let pick = rng.unit();
            let hour = if pick < 0.15 {
                rng.unit() * 24.0
            } else {
                let mut acc = 0.15;
                let mut hour = 19.5;
                for (centre, width, share) in peaks {
                    acc += share;
                    if pick < acc {
                        hour = centre + width * rng.normal();
                        break;
                    }
                }
                hour
            };
            let hour = hour.rem_euclid(24.0);
            let slow = if hour > 18.0 { 1.15 } else { 1.0 };
            let ms = if rng.unit() < 0.18 {
                2200.0 * (0.35 * rng.normal()).exp()
            } else {
                700.0 * (0.4 * rng.normal()).exp()
            } * slow;
            (hour, ms.clamp(160.0, 7900.0))
        })
        .collect()
}

/// The axes of turn latency by hour: the day across in 6-hour words, 150 ms to 8 s up on a log scale.
#[must_use]
pub fn latency_axes() -> (Axis, Axis) {
    let x = Axis::linear(0.0, 24.0)
        .ticks([0.0, 6.0, 12.0, 18.0, 24.0].map(|h| (h, format!("{h:02.0}:00"))));
    let y = Axis::log(150.0, 8000.0).ticks(
        [
            (200.0, "200 ms"),
            (500.0, "500 ms"),
            (1000.0, "1 s"),
            (2000.0, "2 s"),
            (5000.0, "5 s"),
        ]
        .map(|(v, w)| (v, w.to_string())),
    );
    (x, y)
}

/// A replayed speaking level at `t` seconds (0..1): five words of two to four syllables, each a smooth bump.
#[must_use]
pub fn sample_level(t: f32) -> f32 {
    const WORDS: [(f32, u32, f32); 5] = [
        (0.2, 3, 0.7),
        (0.9, 2, 0.95),
        (1.5, 4, 0.6),
        (2.4, 2, 1.0),
        (3.0, 3, 0.8),
    ];
    const SYLLABLE: f32 = 0.18;
    let mut level: f32 = 0.0;
    for (start, syllables, peak) in WORDS {
        for s in 0..syllables {
            let x = (t - start - s as f32 * SYLLABLE) / SYLLABLE;
            if (0.0..1.0).contains(&x) {
                let h = peak * (0.8 + 0.2 * ((s as f32 * 2.3).sin() + 1.0) / 2.0);
                level = level.max(h * (std::f32::consts::PI * x).sin().powi(2));
            }
        }
    }
    level
}

/// The backdrop after `t` seconds of the sample phrase at 60 frames a second on a `size` pane.
#[must_use]
pub fn sample_backdrop(t: f32, size: (f32, f32)) -> Backdrop {
    let mut b = Backdrop::new(Tune::DEFAULT);
    let frames = (t * 60.0).round() as usize;
    for i in 0..frames {
        let input = VoiceInput {
            phase: VoicePhase::Speaking,
            output: sample_level(i as f32 / 60.0),
            ..VoiceInput::default()
        };
        b.step(&input, 1.0 / 60.0, size);
    }
    b
}

/// The gallery: one look, one moment (ms into the meters' move and the hexbin's sweep; past both, at rest).
pub struct HexGallery {
    look: PaintMode,
    elapsed_ms: f32,
    /// The hexbin's two fixture days, made once (their clones share the bins).
    days: (HexBin, HexBin),
}

impl HexGallery {
    /// The gallery in `look`, `elapsed_ms` into its motion.
    #[must_use]
    pub fn new(look: PaintMode, elapsed_ms: f32) -> Self {
        let (x, y) = latency_axes();
        let days = (
            HexBin::points(sample_turns(2026_1108, 6000), x.clone(), y.clone()).cell(6.0),
            HexBin::points(sample_turns(2026_1109, 6000), x, y).cell(6.0),
        );
        HexGallery {
            look,
            elapsed_ms,
            days,
        }
    }

    /// The same gallery at another moment.
    pub fn set_elapsed(&mut self, elapsed_ms: f32) {
        self.elapsed_ms = elapsed_ms;
    }

    #[must_use]
    pub fn look(&self) -> PaintMode {
        self.look
    }
}

impl Default for HexGallery {
    fn default() -> Self {
        HexGallery::new(PaintMode::Flat, f32::INFINITY)
    }
}

const PAGE: u32 = 0x05070d;
const CARD: u32 = 0x0c1018;
const BORDER: u32 = 0x1d2433;
const TEXT: u32 = 0xe6edf7;
const MUTED: u32 = 0x8a97ad;

fn mono(text: impl Into<gpui::SharedString>, size: f32, color: Rgba) -> Div {
    div()
        .font_family(theme::MONO)
        .text_size(px(size))
        .text_color(color)
        .child(text.into())
}

fn card(id: &'static str, title: &'static str) -> vulpine_gpui_components::a11y::Node {
    labeled(id, Role::Region, title)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .p(px(14.0))
        .rounded(px(theme::RADIUS))
        .border_1()
        .border_color(theme::rgb(BORDER))
        .bg(theme::rgb(CARD))
        .child(
            div()
                .text_size(px(theme::SIZE_SMALL))
                .text_color(theme::rgb(MUTED))
                .child(title.to_uppercase()),
        )
}

impl Render for HexGallery {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (look, ms) = (self.look, self.elapsed_ms);
        let mut looks = toolbar("hex-looks", "Looks");
        for each in PaintMode::ALL {
            looks = looks.child(
                button(
                    ("hex-look", each as usize),
                    format!("Draw in {}", each.word()),
                    each.word(),
                )
                .outline()
                .selected(each == look)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.look = each;
                    cx.notify();
                })),
            );
        }

        let shapes = [
            HexMeter::spiral(3, 0.0),
            HexMeter::ring(2, 3, 0.0),
            HexMeter::bar(9, 3, 0.0),
        ];
        let mut meters = div().flex().gap(px(14.0));
        for (i, (meter, (name, from, to))) in shapes.into_iter().zip(METERS).enumerate() {
            let value = Tween::new(from, to).at(ms);
            let percent = format!("{:.0} %", value * 100.0);
            let color = if i == 2 && value > 0.85 {
                ink::ROSE
            } else {
                theme::rgb(TEXT)
            };
            meters = meters.child(
                card(
                    ["meter-spiral", "meter-ring", "meter-bar"][i],
                    ["Spiral meter", "Ring meter", "Honeycomb bar"][i],
                )
                .flex_1()
                .child(
                    div().h(px(110.0)).w_full().child(
                        hex_chart(
                            ("hex-meter", i),
                            name,
                            percent.clone(),
                            look,
                            meter.at(value),
                        )
                        .size_full(),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(mono(name, 12.0, theme::rgb(MUTED)))
                        .child(mono(percent, 18.0, color).font_weight(FontWeight::BOLD)),
                ),
            );
        }

        let (first, next) = (&self.days.0, &self.days.1);
        let sweep = (ms / SWEEP_MS).clamp(0.0, 1.0);
        // After the sweep, the next day's data arrives and settles.
        let bin = if ms <= SWEEP_MS || !ms.is_finite() {
            first.clone().sweep(sweep)
        } else {
            next.clone()
                .settle_from(first, ((ms - SWEEP_MS - 200.0) / SETTLE_MS).clamp(0.0, 1.0))
        };
        let hexbin = card("hexbin-card", "Turn latency by hour (fixture)")
            .child(mono(
                format!("6,000 fixture turns · commit to first audio · sweep {SWEEP_MS:.0} ms, settle {SETTLE_MS:.0} ms"),
                11.0,
                theme::rgb(MUTED),
            ))
            .child(
                div().h(px(160.0)).w_full().child(
                    hex_chart(
                        "hexbin",
                        "Turn latency by hour",
                        "most turns under a second, a slower evening",
                        look,
                        bin,
                    )
                    .size_full(),
                ),
            );

        let pane = (1180.0, 120.0);
        let at = if ms.is_finite() {
            1.2 + Ease::Linear.at(ms / 3000.0) * 1.6
        } else {
            2.6
        };
        let backdrop = sample_backdrop(at, pane);
        let level = backdrop.level();
        let voice = card("backdrop-card", "Voice backdrop")
            .child(mono(
                format!("replayed phrase at {at:.2} s · level {level:.2} · attack 120 ms, release 800 ms"),
                11.0,
                theme::rgb(MUTED),
            ))
            .child(
                div().h(px(pane.1)).w_full().child(
                    hex_chart("backdrop", "Voice backdrop", format!("level {level:.2}"), look, backdrop.frame())
                        .size_full(),
                ),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .p(px(theme::PAD))
            .bg(theme::rgb(PAGE))
            .font_family(theme::SANS)
            .text_size(px(theme::SIZE_BODY))
            .text_color(theme::rgb(TEXT))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_end()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(div().text_size(px(theme::SIZE_TITLE)).child("Hex charts"))
                            .child(mono(
                                format!("{} look · numbers and colors in", look.word()),
                                11.0,
                                theme::rgb(MUTED),
                            )),
                    )
                    .child(looks),
            )
            .child(meters)
            .child(hexbin)
            .child(voice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fixtures_are_seeded_and_in_range() {
        let a = sample_turns(7, 500);
        assert_eq!(a, sample_turns(7, 500));
        assert!(a
            .iter()
            .all(|(h, ms)| (0.0..24.0).contains(h) && (160.0..=7900.0).contains(ms)));
        let evening = a.iter().filter(|(h, _)| (17.0..22.0).contains(h)).count();
        let night = a.iter().filter(|(h, _)| (1.0..6.0).contains(h)).count();
        assert!(evening > 3 * night, "{evening} {night}");
        assert!((0..600)
            .map(|i| sample_level(i as f32 / 100.0))
            .all(|v| (0.0..=1.0).contains(&v)));
        assert!(sample_level(2.49) > 0.5 && sample_level(5.0) == 0.0);
    }

    #[test]
    fn the_sample_backdrop_is_speaking_and_lit() {
        let b = sample_backdrop(2.6, (600.0, 160.0));
        assert!(b.level() > 0.05 && !b.resting());
    }
}

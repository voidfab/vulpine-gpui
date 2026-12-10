//! A shader effect over any GPUI subtree: an avatar's terminal look, natively, with no WebKit. Three looks:
//! [`Ascii`] (Vigil's web pass, ported to Metal), [`Crt`] (curved glass, split channels, an aperture grille, scanlines,
//! a rolling band) and [`Dither`] (ordered or blue-noise dithering into a small OKLab palette, [`crate::dither`]'s
//! rules). The renderer patch draws the first two; Dither's Metal branch is the fork's next commit (until it lands a
//! Dither look draws plain, as any look does without the patched renderer), and inside a surface3d view the same look
//! is `surface3d::dither_pass`.
//!
//! ```ignore
//! // in a view: `effect: Effect`, `clock: Instant`
//! let uniforms = self.effect.frame(self.clock.elapsed().as_secs_f64(), window);
//! effect::over(uniforms, px(12.0)).w(px(420.0)).child(card)
//! ```
//!
//! How it draws: [`over`] is a rounded `overflow_hidden` container, which gpui-fast already gathers into a scene of
//! its own (a rounded clip group, drawn at its place in the window's draw order). Inside it, before the content,
//! [`paint_marks`] paints four sentinel quads that carry the look's sixteen values. The renderer patch
//! (a commit on the gpui-fast fork, gpui-fast-apple's feature `vulpine-effect`) finds them, and once the
//! group's content is drawn it copies the target under the group's bounds and draws the look over those bounds from
//! the copy. Siblings painted later and overlays land on top, unshaded. Nothing in GPUI's scene or element API
//! changes.
//!
//! Without the patched renderer (the published gpui-fast-apple, the default) the sentinels are quads at an alpha the
//! target rounds to nothing, with colors kept in range: the subtree draws plain. [`renderer_applies`] tells which
//! build this is (the kit's `effect-renderer` feature), so a labeled control can say why a look shows nothing.
//!
//! Motion: [`Effect`] keeps the look's mix, the CRT band and the played level on vulpine-gpui-motion's [`Stepper`]. A
//! look fades in and out, a CRT rolls one band down the glass when it comes on, the level springs; then everything
//! rests and [`Effect::frame`] asks GPUI for no frame (the gate's idle row: 0 frames at rest). Under Reduce Motion a
//! look appears and goes at once, no band rolls and the level is not followed: a still.
//!
//! What it does not do: the effect reads what the target holds under its bounds, so a translucent subtree's backdrop
//! is shaded with it (an opaque card's is hidden by the card); a look over a scroll layer's tiles is drawn per tile, so
//! a cell that straddles two tiles averages each half on its own; a native surface on the composition (surface3d's
//! CAMetalLayer, a web panel) is not in GPUI's frame, so no look reaches it.

use gpui::{
    canvas, div, px, quad, size, BorderStyle, Bounds, Div, Hsla, ParentElement, Pixels, Rgba,
    Styled, Window,
};
use vulpine_gpui_motion::{Easing, Stepper, Wake};

pub use crate::dither::Dither;

/// A sentinel's border-color hue (shader_effect.rs's `MAGIC`): no color GPUI builds has it.
pub const MAGIC: f32 = -4093.0;
/// Sentinel quads per effect, four values each.
pub const SLOTS: usize = 4;
/// A sentinel's background alpha: with its color in range, under half a step of an 8-bit target.
pub const SENTINEL_ALPHA: f32 = 1.0 / 1024.0;
/// The smallest corner radius [`over`] gives its container: gpui-fast gathers a subtree into a group only under a
/// rounded clip, and this one rounds nothing a pixel can show.
pub const MIN_RADIUS: f32 = 0.01;

/// Terminal cells: 5x5 glyphs with a blank row above and below, picked by each cell's average brightness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ascii {
    /// Cell size in px (4..64): bigger is chunkier letters.
    pub cell: f32,
    /// 0 is phosphor green, 1 the source's own color.
    pub tint: f32,
    /// The brightness curve, an exponent (0.25..4): above 1 is sparser.
    pub curve: f32,
    /// Scanline strength (0..1).
    pub scanlines: f32,
    /// A cell darker than this (after the curve) draws only the ground, so a dark card stays dark (0..1).
    pub threshold: f32,
    /// The terminal's ground.
    pub ground: Rgba,
}

impl Ascii {
    /// A fine terminal grid for large display type and pictures. Keep reading text outside [`over`]:
    /// ASCII is a reconstruction, not a tint that can preserve small source lettering.
    pub const TERMINAL: Ascii = Ascii {
        cell: 4.0,
        tint: 0.65,
        curve: 0.72,
        scanlines: 0.0,
        threshold: 0.08,
        ground: Rgba {
            r: 0.012,
            g: 0.016,
            b: 0.035,
            a: 1.0,
        },
    };

    /// Vigil's defaults (`DEFAULT_ASCII_UNIFORMS`), with a threshold for a dark UI: Vigil draws over a dark page and
    /// blanks only under 0.03; a slate card's own ground averages about 0.15 and would fill with dots.
    pub const VIGIL: Ascii = Ascii {
        cell: 10.0,
        tint: 0.0,
        curve: 0.9,
        scanlines: 0.35,
        threshold: 0.2,
        ground: Rgba {
            r: 0.02,
            g: 0.05,
            b: 0.03,
            a: 1.0,
        },
    };
}

/// A CRT: the picture bent on curved glass, its channels split, an aperture grille and scanlines, dark corners and a
/// bright band that rolls down once when the look comes on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crt {
    /// Scanline and grille strength (0..1).
    pub scanlines: f32,
    /// How far the glass bulges (0..1).
    pub curvature: f32,
    /// The red and blue channels' offset, in px (0..4).
    pub aberration: f32,
    /// How dark the corners go (0..1).
    pub vignette: f32,
    /// Highlight bloom and the one-shot rolling band's brightness (0..1).
    pub glow: f32,
    /// What shows outside the bent picture.
    pub ground: Rgba,
}

impl Crt {
    pub const DEFAULT: Crt = Crt {
        scanlines: 0.28,
        curvature: 0.12,
        aberration: 0.18,
        vignette: 0.16,
        glow: 0.25,
        ground: Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        },
    };
}

/// What a subtree looks like.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Look {
    Plain,
    Ascii(Ascii),
    Crt(Crt),
    Dither(Dither),
}

impl Look {
    /// The word a labeled control shows.
    pub fn word(&self) -> &'static str {
        match self {
            Look::Plain => "Plain",
            Look::Ascii(_) => "ASCII",
            Look::Crt(_) => "CRT",
            Look::Dither(_) => "Dither",
        }
    }

    fn kind(&self) -> u8 {
        match self {
            Look::Plain => 0,
            Look::Ascii(_) => 1,
            Look::Crt(_) => 2,
            Look::Dither(_) => 3,
        }
    }
}

/// Whether this build's renderer draws looks: the kit's `effect-renderer` feature, which a window turns on beside
/// gpui-fast-apple's `vulpine-effect` when it builds with the fork's shader-effect
/// commit. Without it a look draws nothing.
pub const fn renderer_applies() -> bool {
    cfg!(feature = "effect-renderer")
}

/// The sixteen values the renderer reads, each in 0..=1 (the protocol in the renderer patch's shader_effect.rs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Uniforms([f32; SLOTS * 4]);

impl Uniforms {
    /// A look at `mix` (0 plain .. 1 the look), with the played `level` (0..1) and the CRT band at `phase` (-1..2,
    /// the glass's top at 0 and its bottom at 1), at the window's `scale` (device px per px). `None` for
    /// [`Look::Plain`].
    pub fn new(look: &Look, mix: f32, level: f32, phase: f32, scale: f32) -> Option<Self> {
        let unit = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let mut v = [0f32; SLOTS * 4];
        v[0] = f32::from(look.kind()) / 4.0;
        v[1] = unit(mix);
        v[5] = unit(level);
        v[7] = unit((phase + 1.0) / 3.0);
        let ground = |v: &mut [f32], c: Rgba| {
            v[8] = unit(c.r);
            v[9] = unit(c.g);
            v[10] = unit(c.b);
        };
        match look {
            Look::Plain => return None,
            Look::Ascii(a) => {
                v[2] = unit(a.cell.clamp(4.0, 64.0) * scale / 64.0);
                v[3] = unit(a.tint);
                v[4] = unit(a.curve.clamp(0.25, 4.0) / 4.0);
                v[6] = unit(a.scanlines);
                ground(&mut v, a.ground);
                v[11] = unit(a.threshold);
            }
            Look::Crt(c) => {
                v[6] = unit(c.scanlines);
                ground(&mut v, c.ground);
                v[12] = unit(c.curvature);
                v[13] = unit(c.aberration.clamp(0.0, 4.0) * scale / 8.0);
                v[14] = unit(c.vignette);
                v[15] = unit(c.glow);
            }
            Look::Dither(d) => {
                // The cell in device px over 64, the pattern's code and the palette's place over 4, crisp text as 1,
                // the palette's ground (the renderer patch's Dither branch reads the same slots).
                v[2] = unit(d.cell_px(scale) / 64.0);
                v[3] = unit(d.pattern.code() as f32 / 4.0);
                let palette = crate::dither::InkSet::ALL
                    .iter()
                    .position(|p| *p == d.palette)
                    .unwrap_or(0);
                v[4] = unit(palette as f32 / 4.0);
                v[6] = if d.text == crate::dither::Text::Crisp {
                    1.0
                } else {
                    0.0
                };
                let g = d.palette.colors()[0];
                ground(
                    &mut v,
                    Rgba {
                        r: g[0],
                        g: g[1],
                        b: g[2],
                        a: 1.0,
                    },
                );
            }
        }
        Some(Self(v))
    }

    pub fn values(&self) -> [f32; SLOTS * 4] {
        self.0
    }

    /// Slot `slot`'s sentinel colors: (background, border). The background carries three values in its hue,
    /// saturation and lightness, the border the slot (its saturation) and the fourth value (its lightness).
    pub fn slot(&self, slot: usize) -> (Hsla, Hsla) {
        let v = &self.0[slot * 4..slot * 4 + 4];
        (
            Hsla {
                h: v[0],
                s: v[1],
                l: v[2],
                a: SENTINEL_ALPHA,
            },
            Hsla {
                h: MAGIC,
                s: slot as f32 / SLOTS as f32,
                l: v[3],
                a: 0.0,
            },
        )
    }

    /// The values a renderer reads back from four sentinels' colors (slot order does not matter); `None` when a
    /// slot is missing or a color is not a sentinel's. The renderer patch decodes the same way.
    pub fn read(sentinels: &[(Hsla, Hsla)]) -> Option<Self> {
        let mut v = [0f32; SLOTS * 4];
        let mut seen = [false; SLOTS];
        for (background, border) in sentinels {
            if border.h != MAGIC {
                continue;
            }
            let slot = (border.s * SLOTS as f32).round();
            if !(0.0..SLOTS as f32).contains(&slot) {
                continue;
            }
            let slot = slot as usize;
            v[slot * 4..slot * 4 + 4].copy_from_slice(&[
                background.h,
                background.s,
                background.l,
                border.l,
            ]);
            seen[slot] = true;
        }
        seen.iter().all(|s| *s).then_some(Self(v))
    }
}

/// Paints an effect's four sentinels into the group being painted: 1 px quads at the top left of the part of
/// `bounds` the content mask shows (a mark the mask hides is dropped by GPUI, and slot 0's mask is where the
/// renderer may draw). Call it inside a rounded `overflow_hidden` element, before its content ([`over`] does).
pub fn paint_marks(uniforms: &Uniforms, bounds: Bounds<Pixels>, window: &mut Window) {
    let visible = bounds.intersect(&window.content_mask().bounds);
    if visible.size.width <= px(0.0) || visible.size.height <= px(0.0) {
        return;
    }
    let mark = Bounds::new(visible.origin, size(px(1.0), px(1.0)));
    for slot in 0..SLOTS {
        let (background, border) = uniforms.slot(slot);
        window.paint_quad(quad(
            mark,
            px(0.0),
            background,
            px(0.0),
            border,
            BorderStyle::Solid,
        ));
    }
}

/// A container whose content draws with `uniforms`' look (`None`: plain): rounded by `radius` (at least
/// [`MIN_RADIUS`]) and clipping its content, so gpui-fast gathers it into a group the renderer can shade. Style it
/// and add children as any `div`; the marks are its first child, absolutely placed, taking no clicks and publishing
/// no accessibility node (the content's own nodes are unchanged: a screen reader reads the card, not the glyphs).
pub fn over(uniforms: Option<Uniforms>, radius: Pixels) -> Div {
    let container = div()
        .relative()
        .overflow_hidden()
        .rounded(radius.max(px(MIN_RADIUS)));
    let Some(uniforms) = uniforms else {
        return container;
    };
    container.child(
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| paint_marks(&uniforms, bounds, window),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Track {
    Mix,
    Phase,
    Level,
}

/// How long a look takes to come on, to go, and to hand over to another (seconds), and the CRT band's roll.
pub const FADE_IN: f64 = 0.32;
pub const FADE_OUT: f64 = 0.2;
pub const ROLL: f64 = 0.9;
/// Where the band rests: above the glass, out of sight.
const BAND_REST: f64 = -1.0;

/// A look and its motion: the mix, the CRT band and the played level on a [`Stepper`], at rest unless one moves.
#[derive(Clone, Debug)]
pub struct Effect {
    stepper: Stepper<Track>,
    shown: Look,
    next: Option<Look>,
}

impl Effect {
    /// `look` shown at once, at rest (no fade on the first frame); `reduce_motion` is the user's setting.
    pub fn new(look: Look, reduce_motion: bool) -> Self {
        let mut stepper = Stepper::new(reduce_motion);
        stepper.set(Track::Mix, if look == Look::Plain { 0.0 } else { 1.0 });
        stepper.set(Track::Phase, BAND_REST);
        stepper.set(Track::Level, 0.0);
        Self {
            stepper,
            shown: look,
            next: None,
        }
    }

    /// The look asked for last (the one shown, or the one waiting for the shown look to fade).
    pub fn look(&self) -> Look {
        self.next.unwrap_or(self.shown)
    }

    pub fn reduce_motion(&self) -> bool {
        self.stepper.reduce_motion()
    }

    /// Follow the user's setting while running: turning it on snaps everything to rest (a still).
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.stepper.set_reduce_motion(on);
        if on {
            self.settle_handover();
            self.stepper.set(Track::Phase, BAND_REST);
            self.stepper.set(Track::Level, 0.0);
        }
    }

    /// Ask for `look` at `now` (seconds): from plain it fades in (a CRT rolls its band once); to plain it fades out;
    /// to another kind the shown one fades out first; the same kind with other settings changes at once.
    pub fn set_look(&mut self, look: Look, now: f64) {
        self.stepper.step(now);
        if look == self.look() {
            return;
        }
        if look == Look::Plain {
            self.next = Some(Look::Plain);
            self.stepper
                .tween_to(Track::Mix, 0.0, FADE_OUT, Easing::EaseIn, now);
        } else if self.shown == Look::Plain || self.mix() <= 0.0 {
            self.next = None;
            self.come_on(look, now);
        } else if look.kind() == self.shown.kind() {
            self.next = None;
            self.shown = look;
            self.stepper
                .tween_to(Track::Mix, 1.0, FADE_IN, Easing::EaseOut, now);
        } else {
            self.next = Some(look);
            self.stepper
                .tween_to(Track::Mix, 0.0, FADE_OUT, Easing::EaseIn, now);
        }
        self.settle_handover();
    }

    /// The played level (0..1) the ASCII look brightens with, springing toward it; not followed under Reduce Motion.
    pub fn set_level(&mut self, level: f64, now: f64) {
        if self.stepper.reduce_motion() {
            return;
        }
        let level = if level.is_finite() {
            level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.stepper.spring_to(
            Track::Level,
            level,
            vulpine_gpui_motion::SpringConfig::from_response(0.12, 1.0),
            now,
        );
    }

    /// Advance to `now`; a fade that reached plain hands over to the look waiting for it. The answer is what the
    /// host does next: a frame while something moves, nothing at rest.
    pub fn step(&mut self, now: f64) -> Wake {
        self.stepper.step(now);
        if self.next.is_some() && !self.stepper.is_animating(&Track::Mix) {
            let next = self.next.take().unwrap_or(Look::Plain);
            if next == Look::Plain {
                self.shown = Look::Plain;
            } else {
                self.come_on(next, now);
            }
        }
        self.stepper.next_wake()
    }

    /// [`Effect::step`], then a frame asked of GPUI while the look moves, and the uniforms to draw this frame with at
    /// the window's scale (`None`: draw plain).
    pub fn frame(&mut self, now: f64, window: &mut Window) -> Option<Uniforms> {
        if self.step(now) == Wake::Frame {
            window.request_animation_frame();
        }
        self.uniforms(window.scale_factor())
    }

    /// What to draw with now, at `scale` device px per px; `None` while plain.
    pub fn uniforms(&self, scale: f32) -> Option<Uniforms> {
        let mix = self.mix();
        if mix <= 0.0 {
            return None;
        }
        Uniforms::new(
            &self.shown,
            mix as f32,
            self.value(Track::Level) as f32,
            self.value(Track::Phase) as f32,
            scale,
        )
    }

    /// True while a fade, a roll or the level moves.
    pub fn moving(&self) -> bool {
        self.stepper.needs_frame()
    }

    fn mix(&self) -> f64 {
        self.value(Track::Mix)
    }

    fn value(&self, track: Track) -> f64 {
        self.stepper.value(&track).unwrap_or(0.0)
    }

    fn come_on(&mut self, look: Look, now: f64) {
        self.shown = look;
        self.stepper
            .tween_to(Track::Mix, 1.0, FADE_IN, Easing::EaseOut, now);
        if matches!(look, Look::Crt(_)) && !self.stepper.reduce_motion() {
            // From just above the glass to just below it, where it rests out of sight.
            self.stepper.set(Track::Phase, -0.3);
            self.stepper
                .tween_to(Track::Phase, 1.3, ROLL, Easing::Linear, now);
        }
    }

    /// Under Reduce Motion a fade is already over when it is asked for: hand over at once.
    fn settle_handover(&mut self) {
        if !self.stepper.reduce_motion() {
            return;
        }
        if let Some(next) = self.next.take() {
            self.shown = next;
            let mix = if next == Look::Plain { 0.0 } else { 1.0 };
            self.stepper.set(Track::Mix, mix);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_slot(u: &Uniforms) -> Vec<(Hsla, Hsla)> {
        (0..SLOTS).map(|slot| u.slot(slot)).collect()
    }

    #[test]
    fn curated_looks_prioritize_structure_and_readability() {
        let ascii = Uniforms::new(&Look::Ascii(Ascii::TERMINAL), 1.0, 0.0, -1.0, 2.0)
            .unwrap()
            .values();
        assert_eq!(
            ascii[2] * 64.0,
            8.0,
            "fine cells survive a normal-size stage"
        );
        assert_eq!(ascii[6], 0.0, "ASCII structure is not CRT scanlines");
        // The presets' bounds hold at compile time (clippy's assertions_on_constants, first linted here).
        const {
            assert!(Ascii::TERMINAL.threshold < 0.1, "keep dim blue structure");
            assert!(
                Crt::DEFAULT.aberration < 0.25,
                "subpixel, not doubled lettering"
            );
            assert!(
                Crt::DEFAULT.curvature < 0.2,
                "keep edge content on the glass"
            );
            assert!(Crt::DEFAULT.scanlines < 0.35);
            assert!(Crt::DEFAULT.vignette < 0.2, "do not bury corner text");
        }
    }

    #[test]
    fn the_sixteen_values_round_trip_through_four_sentinels() {
        let u = Uniforms::new(&Look::Ascii(Ascii::VIGIL), 0.5, 0.25, 0.0, 2.0).unwrap();
        let mut slots = every_slot(&u);
        slots.reverse();
        assert_eq!(Uniforms::read(&slots), Some(u));
        let v = u.values();
        assert_eq!(v[0], 0.25, "kind 1");
        assert_eq!(v[2] * 64.0, 20.0, "10 px cells at 2x are 20 device px");
        assert_eq!(v[7] * 3.0 - 1.0, 0.0, "the phase");
        slots.pop();
        assert_eq!(Uniforms::read(&slots), None, "three slots are no effect");
    }

    #[test]
    fn every_sentinel_color_stays_in_range_at_an_alpha_an_8_bit_target_drops() {
        let wild = Look::Crt(Crt {
            scanlines: 9.0,
            curvature: -3.0,
            aberration: f32::NAN,
            vignette: f32::INFINITY,
            glow: 2.0,
            ground: Rgba {
                r: 5.0,
                g: -1.0,
                b: 0.5,
                a: 1.0,
            },
        });
        for look in [Look::Ascii(Ascii::VIGIL), Look::Crt(Crt::DEFAULT), wild] {
            let u = Uniforms::new(&look, 7.0, -2.0, 99.0, 3.0).unwrap();
            for v in u.values() {
                assert!((0.0..=1.0).contains(&v), "{look:?}: {v}");
            }
            for (background, border) in every_slot(&u) {
                let rgba = Rgba::from(background);
                for c in [rgba.r, rgba.g, rgba.b] {
                    assert!((0.0..=1.0).contains(&c));
                    // Premultiplied by the sentinel's alpha, under half a step of 255.
                    assert!(c * SENTINEL_ALPHA * 255.0 < 0.5);
                }
                assert_eq!(border.a, 0.0);
                assert_eq!(border.h, MAGIC);
            }
        }
        assert_eq!(Uniforms::new(&Look::Plain, 1.0, 0.0, 0.0, 2.0), None);
    }

    fn settle(effect: &mut Effect, from: f64) -> (f64, usize) {
        let mut now = from;
        let mut frames = 0;
        while effect.step(now) == Wake::Frame {
            frames += 1;
            now += 1.0 / 60.0;
            assert!(frames < 600, "never rests");
        }
        (now, frames)
    }

    #[test]
    fn a_look_fades_in_then_rests_and_asks_for_no_frame() {
        let mut effect = Effect::new(Look::Plain, false);
        assert_eq!(effect.step(0.0), Wake::Idle);
        assert_eq!(effect.uniforms(2.0), None);
        effect.set_look(Look::Ascii(Ascii::VIGIL), 0.0);
        assert_eq!(effect.step(0.1), Wake::Frame);
        let mid = effect.uniforms(2.0).unwrap().values()[1];
        assert!(mid > 0.0 && mid < 1.0, "half way: {mid}");
        let (now, frames) = settle(&mut effect, 0.1);
        assert!(frames > 5, "it moved over frames: {frames}");
        assert_eq!(effect.step(now + 10.0), Wake::Idle);
        assert_eq!(effect.uniforms(2.0).unwrap().values()[1], 1.0);
    }

    #[test]
    fn a_crt_rolls_its_band_once_and_another_kind_waits_for_the_fade() {
        let mut effect = Effect::new(Look::Ascii(Ascii::VIGIL), false);
        effect.set_look(Look::Crt(Crt::DEFAULT), 0.0);
        assert_eq!(effect.look(), Look::Crt(Crt::DEFAULT));
        effect.step(0.1);
        assert_eq!(
            effect.uniforms(1.0).unwrap().values()[0],
            0.25,
            "still ASCII, fading"
        );
        let (now, _) = settle(&mut effect, 0.1);
        let u = effect.uniforms(1.0).unwrap().values();
        assert_eq!(u[0], 0.5, "CRT");
        assert_eq!(u[1], 1.0);
        assert!(u[7] * 3.0 - 1.0 > 1.0, "the band rolled past the glass");
        assert_eq!(effect.step(now + 5.0), Wake::Idle);
        effect.set_look(Look::Plain, now + 5.0);
        let (now, _) = settle(&mut effect, now + 5.0);
        assert_eq!(effect.uniforms(1.0), None);
        assert_eq!(effect.step(now), Wake::Idle);
    }

    #[test]
    fn reduce_motion_makes_a_still() {
        let mut effect = Effect::new(Look::Plain, true);
        effect.set_look(Look::Crt(Crt::DEFAULT), 0.0);
        assert_eq!(effect.step(0.0), Wake::Idle, "on at once");
        let u = effect.uniforms(2.0).unwrap().values();
        assert_eq!((u[0], u[1]), (0.5, 1.0));
        assert_eq!(u[7] * 3.0 - 1.0, -1.0, "no band");
        effect.set_level(0.8, 0.0);
        assert_eq!(effect.step(0.1), Wake::Idle, "the level is not followed");
        effect.set_look(Look::Ascii(Ascii::VIGIL), 0.2);
        assert_eq!(effect.step(0.2), Wake::Idle);
        assert_eq!(effect.uniforms(2.0).unwrap().values()[0], 0.25);
        // Turned on mid-fade, everything snaps to rest.
        let mut effect = Effect::new(Look::Plain, false);
        effect.set_look(Look::Crt(Crt::DEFAULT), 0.0);
        effect.step(0.05);
        effect.set_reduce_motion(true);
        assert_eq!(effect.step(0.06), Wake::Idle);
        assert_eq!(effect.uniforms(1.0).unwrap().values()[1], 1.0);
    }

    #[test]
    fn a_dither_look_carries_its_cell_pattern_palette_and_text_in_range() {
        use crate::dither::{InkSet, Pattern, Text};
        let look = Look::Dither(
            Dither::new()
                .pattern(Pattern::BlueNoise)
                .palette(InkSet::Vivid)
                .cell(4.0),
        );
        assert_eq!(look.word(), "Dither");
        let u = Uniforms::new(&look, 1.0, 0.0, -1.0, 2.0).unwrap();
        let v = u.values();
        assert_eq!(v[0], 0.75, "kind 3");
        assert_eq!(v[2] * 64.0, 8.0, "4 pt cells at 2x");
        assert_eq!(v[3] * 4.0, 0.0, "blue noise");
        assert_eq!(v[4] * 4.0, 2.0, "the third palette");
        assert_eq!(v[6], 1.0, "crisp text");
        let mut slots = every_slot(&u);
        slots.rotate_left(1);
        assert_eq!(Uniforms::read(&slots), Some(u));
        let dithered = Look::Dither(Dither::new().text(Text::Dithered).cell(99.0));
        let v = Uniforms::new(&dithered, 1.0, 0.0, -1.0, 2.0)
            .unwrap()
            .values();
        assert_eq!(v[6], 0.0);
        assert!(v.iter().all(|x| (0.0..=1.0).contains(x)), "{v:?}");
    }

    #[test]
    fn the_level_springs_and_rests() {
        let mut effect = Effect::new(Look::Ascii(Ascii::VIGIL), false);
        effect.set_level(1.0, 0.0);
        assert_eq!(effect.step(0.02), Wake::Frame);
        let (now, _) = settle(&mut effect, 0.02);
        assert!((effect.uniforms(1.0).unwrap().values()[5] - 1.0).abs() < 1e-3);
        assert_eq!(effect.step(now + 1.0), Wake::Idle);
    }
}

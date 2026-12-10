//! The panel's animated mark, a small Lottie fox in a frosted badge in the header.
//!
//! The asset is [`FOX_MARK`] (`assets/fox-mark.json`, authored for this crate and shipped under its licence), or the
//! host's own ([`crate::ConvoPanel::with_mark`], or [`crate::ConvoPanel::load_mark`] off the main thread: a Lottie JSON
//! document within [`mark_limits`], read once and refused with its error). Its colours are
//! bound to the [`Tokens`] at load ([`tones`], vulpine-gpui-surface's palette remap), so the mark follows every look and light
//! and dark scheme; a new look recolours it again from the kept original.
//!
//! The phase picks a marker ([`play_for`], the avatar director's hook): `thinking` and `speaking` loop their spans
//! while the turn is in them; every other phase plays `idle` once (a blink and an ear) and rests on its last frame, so
//! a panel at rest asks for no frame. Reduce Motion shows the marker's first frame still.

use std::sync::Arc;

use gpui::Rgba;
use vulpine_gpui_surface::lottie::palette::{Recoloured, Rgb};
use vulpine_gpui_surface::vector::{mark_limits, Error, LoopMode, VectorPlayer};

use crate::look::Tokens;

/// The panel's own mark: a fox's head with `idle`, `thinking` and `speaking` markers (64 by 64, 4.5 s at 30 fps).
pub const FOX_MARK: &[u8] = include_bytes!("../assets/fox-mark.json");

/// What the mark plays in `phase`: a marker and how it repeats.
pub fn play_for(phase: &str) -> (&'static str, LoopMode) {
    match phase {
        "thinking" | "working" => ("thinking", LoopMode::Loop),
        "speaking" | "replying" => ("speaking", LoopMode::Loop),
        _ => ("idle", LoopMode::Once),
    }
}

fn rgb(c: Rgba) -> Rgb {
    [c.r, c.g, c.b]
}

fn mix(a: Rgba, b: Rgba, t: f32) -> Rgb {
    [
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
    ]
}

fn luma(c: Rgba) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

/// The look's tones the mark's colours bind to, in the asset's order: the darker of the page and the text (eyes,
/// nose), the lighter (the muzzle), the accent (the head) and the accent sunk toward the page (the ears). Ordered by
/// lightness, so a light look keeps dark eyes on a light muzzle as a dark one does.
pub fn tones(look: &Tokens) -> [Rgb; 4] {
    let k = &look.colors;
    let (dark, light) = if luma(k.page) <= luma(k.text) {
        (k.page, k.text)
    } else {
        (k.text, k.page)
    };
    [
        rgb(dark),
        rgb(light),
        rgb(k.job_running),
        mix(k.job_running, k.page, 0.45),
    ]
}

/// A mark's asset, kept as it came so each look recolours it from the original.
#[derive(Clone, Debug)]
pub struct MarkSource(Arc<Recoloured>);

impl MarkSource {
    /// Reads a Lottie JSON document within [`mark_limits`]' bytes (a dotLottie archive is not read: unpack its
    /// animation's JSON first).
    pub fn parse(data: &[u8]) -> Result<Self, Error> {
        Recoloured::parse(data, mark_limits().max_bytes)
            .map(|kept| MarkSource(Arc::new(kept)))
            .map_err(|e| Error::Invalid(e.to_string()))
    }

    /// The panel's own fox.
    pub fn fox() -> Self {
        // The asset is ours and is read by a test (`the_fox_mark_reads_and_names_its_markers`).
        Self::parse(FOX_MARK).unwrap_or_else(|_| unreachable!("the bundled mark is a Lottie"))
    }

    /// A player of the asset recoloured to `look`, playing what `phase` asks.
    pub fn player(&self, look: &Tokens, phase: &str) -> Result<VectorPlayer, Error> {
        let (marker, mode) = play_for(phase);
        Ok(
            VectorPlayer::from_lottie_value(&self.0.with_tones(&tones(look)), mark_limits())?
                .marker(marker)
                .play(mode),
        )
    }
}

/// The header's mark: the asset and, once the panel has drawn, the view that plays it (macOS and iOS; elsewhere the
/// header draws no mark).
pub(crate) struct MarkSlot {
    source: Option<MarkSource>,
    /// The source read for the current look (read once when the source or the look changes, never at draw time).
    player: Option<VectorPlayer>,
    manual: bool,
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    view: Option<gpui::Entity<vulpine_gpui_surface::vector::VectorView>>,
}

impl MarkSlot {
    /// The panel's own fox, read for `look`.
    pub(crate) fn fox(look: &Tokens) -> Self {
        let source = MarkSource::fox();
        let player = source.player(look, "idle").ok();
        MarkSlot {
            source: player.as_ref().map(|_| source),
            player,
            manual: false,
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            view: None,
        }
    }

    /// Puts a source read for `look` in the header (`None`: no mark); its error when the player refuses it, and then
    /// the header keeps what it had.
    pub(crate) fn set_source(
        &mut self,
        source: Option<MarkSource>,
        look: &Tokens,
    ) -> Result<(), Error> {
        let player = match &source {
            Some(s) => Some(s.player(look, "idle")?),
            None => None,
        };
        self.put(source, player);
        Ok(())
    }

    /// Puts a source and the player already read from it in the header.
    pub(crate) fn put(&mut self, source: Option<MarkSource>, player: Option<VectorPlayer>) {
        self.source = source;
        self.player = player;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            self.view = None;
        }
    }

    /// Takes the mark out of the header.
    pub(crate) fn clear(&mut self) {
        self.put(None, None);
    }

    pub(crate) fn manual_clock(&mut self) {
        self.manual = true;
    }

    /// Plays what `phase` asks, making the view on the first call.
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub(crate) fn sync(&mut self, phase: &str, cx: &mut gpui::App) {
        use gpui::AppContext;
        use vulpine_gpui_surface::vector::VectorView;
        let (marker, mode) = play_for(phase);
        match &self.view {
            Some(view) => {
                view.update(cx, |v, cx| {
                    v.play(Some(marker), Some(mode), cx);
                });
            }
            None => {
                let Some(mut player) = self.player.clone() else {
                    return;
                };
                player.set_play(Some(marker), Some(mode));
                let manual = self.manual;
                self.view = Some(cx.new(|_| {
                    let view = VectorView::new(player);
                    if manual {
                        view.with_manual_clock()
                    } else {
                        view
                    }
                }));
            }
        }
    }

    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    pub(crate) fn sync(&mut self, _phase: &str, _cx: &mut gpui::App) {}

    /// Recolours the mark to `look` from the kept original, read once here (the same document in other colours: a
    /// player that read it before reads it again; should it not, the mark keeps its colours).
    pub(crate) fn set_look(&mut self, look: &Tokens, phase: &str, cx: &mut gpui::App) {
        let Some(source) = &self.source else {
            return;
        };
        let Ok(player) = source.player(look, phase) else {
            return;
        };
        self.player = Some(player.clone());
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        if let Some(view) = &self.view {
            view.update(cx, |v, cx| v.set_player(player, cx));
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        let _ = (player, cx);
    }

    /// The view, once the panel has drawn.
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub(crate) fn view(&self) -> Option<gpui::Entity<vulpine_gpui_surface::vector::VectorView>> {
        self.view.clone()
    }

    /// The badge: the mark in a small frosted square (a translucent card ground under a hairline of the text ink).
    pub(crate) fn badge(&self, look: &Tokens) -> Option<gpui::AnyElement> {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            use gpui::{px, IntoElement, ParentElement, Role, Styled};
            let view = self.view.clone()?;
            let k = &look.colors;
            let glass = gpui::Rgba { a: 0.72, ..k.card };
            let edge = gpui::Rgba { a: 0.16, ..k.text };
            Some(
                crate::a11y::labeled("mark", Role::Image, "Assistant mark")
                    .flex_none()
                    .size(px(MARK_BADGE))
                    .p(px(3.0))
                    .rounded(px(9.0))
                    .bg(glass)
                    .border_1()
                    .border_color(edge)
                    .child(view)
                    .into_any_element(),
            )
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        {
            let _ = look;
            None
        }
    }
}

/// The badge's side, in points.
pub const MARK_BADGE: f32 = 30.0;

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_surface::lottie::palette::colours;

    #[test]
    fn the_fox_mark_reads_and_names_its_markers() {
        let p = MarkSource::fox()
            .player(&Tokens::slate(), "idle")
            .expect("the mark plays");
        for name in ["idle", "thinking", "speaking"] {
            assert!(p.has_marker(name), "{name}");
        }
        assert!(p.warnings().is_empty(), "{:?}", p.warnings());
        assert!(!p.draws(28.0, 28.0).is_empty());
    }

    #[test]
    fn the_mark_takes_the_looks_tones() {
        let source = MarkSource::fox();
        let look = Tokens::slate();
        let mut kept = (*source.0).clone();
        assert_eq!(
            colours(kept.original()).len(),
            4,
            "eyes, muzzle, head, ears"
        );
        assert_eq!(kept.set_tones(&tones(&look)), 4);
        assert_eq!(colours(&kept.document()), tones(&look).to_vec());
    }

    #[test]
    fn a_light_look_keeps_dark_eyes_on_a_light_muzzle() {
        let mut light = Tokens::slate();
        light.colors.page = gpui::rgb(0xf8fafc);
        light.colors.text = gpui::rgb(0x0f172a);
        let [eyes, muzzle, ..] = tones(&light);
        let [dark_eyes, dark_muzzle, ..] = tones(&Tokens::slate());
        assert!(eyes[0] < muzzle[0] && dark_eyes[0] < dark_muzzle[0]);
    }

    #[test]
    fn phases_pick_markers_and_only_the_turn_loops() {
        assert_eq!(play_for("thinking"), ("thinking", LoopMode::Loop));
        assert_eq!(play_for("speaking"), ("speaking", LoopMode::Loop));
        assert_eq!(play_for("idle"), ("idle", LoopMode::Once));
        assert_eq!(play_for("listening"), ("idle", LoopMode::Once));
        let mut p = MarkSource::fox()
            .player(&Tokens::slate(), "idle")
            .expect("plays");
        p.advance(2.0);
        assert!(!p.needs_frame(), "idle plays once and rests");
    }
}

//! A small animated mark beside a card's "Reading…", the host's own Lottie ([`set_reading_mark`]; the Admin installs
//! the conversation panel's fox).
//!
//! - **It moves only while the wait is young**, on the pending line's own steps: it draws the marker's time since the
//!   line's first draw and schedules nothing of its own, so the shimmer's one timer a step redraws both, and once the
//!   shimmer stalls (8 s) the mark rests on its first frame with it: 0 frames at rest.
//! - **Reduce Motion**, a host's [`crate::presence::hold_still`] and a pinned clock (a gate, a capture) hold the
//!   first frame, as they hold the line.
//! - **Its colours follow the active palette**: the asset's colours are bound at load to the palette's ground, strong
//!   ink, accent and the accent sunk toward the ground, and bound again from the kept original when the palette
//!   changes (vulpine-gpui-surface's Lottie palette remap).
//!
//! Library-shaped: the asset is the host's; without one the reading line draws as it did.

use std::cell::RefCell;

use gpui::{div, px, App, ElementId, IntoElement, ParentElement, SharedString, Styled, Window};
use std::sync::Arc;

use vulpine_gpui_surface::lottie::palette::{Recoloured, Rgb};
use vulpine_gpui_surface::vector::{
    mark_limits, vector_still, Error, LoopMode, Scene, VectorPlayer,
};

use crate::presence;
use crate::text_fx::Pending;
use crate::theme::{self, ink, rgb, Tone};

/// The mark's side, in points.
pub const MARK_SIDE: f32 = 14.0;

/// The marker the mark plays while a wait is young (the whole timeline when the asset has none).
pub const MARKER: &str = "thinking";

struct Installed {
    source: Recoloured,
    /// The player for the tones it was bound to; `None` when that import failed (kept, so it is not tried again
    /// every draw).
    cache: ([Rgb; 4], Option<VectorPlayer>),
}

thread_local! {
    static MARK: RefCell<Option<Installed>> = const { RefCell::new(None) };
}

fn import(source: &Recoloured, tones: &[Rgb; 4]) -> Result<VectorPlayer, Error> {
    Ok(
        VectorPlayer::from_lottie_value(&source.with_tones(tones), mark_limits())?
            .marker(MARKER)
            .play(LoopMode::Loop),
    )
}

/// Puts `lottie` (a Lottie JSON document within [`mark_limits`]: 512 KiB, 2,000 nodes, 50,000 path points, a minute)
/// beside every card's reading line on this thread, or takes the mark away (`None`). The document is read once, here,
/// in the active palette's tones; a document the player refuses is refused here and nothing is installed.
pub fn set_reading_mark(lottie: Option<&[u8]>) -> Result<(), Error> {
    let installed = match lottie {
        Some(data) => {
            let source = Recoloured::parse(data, mark_limits().max_bytes)
                .map_err(|e| Error::Invalid(e.to_string()))?;
            let tones = palette_tones();
            let player = import(&source, &tones)?;
            Some(Installed {
                source,
                cache: (tones, Some(player)),
            })
        }
        None => None,
    };
    MARK.with(|mark| *mark.borrow_mut() = installed);
    Ok(())
}

/// Whether a reading mark is installed on this thread.
pub fn has_reading_mark() -> bool {
    MARK.with(|mark| mark.borrow().is_some())
}

fn split(c: gpui::Rgba) -> Rgb {
    [c.r, c.g, c.b]
}

/// The active palette's tones the mark binds to: the darker and the lighter of the ground and the strong ink (so a
/// light palette keeps dark eyes on a light muzzle), the accent, the accent sunk toward the ground.
pub fn palette_tones() -> [Rgb; 4] {
    let ground = rgb(theme::role::GROUND);
    let strong = ink(Tone::Strong);
    let accent = ink(Tone::Accent);
    let sunk = |a: f32, b: f32| a + (b - a) * 0.45;
    let luma = |c: gpui::Rgba| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let (dark, light) = if luma(ground) <= luma(strong) {
        (ground, strong)
    } else {
        (strong, ground)
    };
    [
        split(dark),
        split(light),
        split(accent),
        [
            sunk(accent.r, ground.r),
            sunk(accent.g, ground.g),
            sunk(accent.b, ground.b),
        ],
    ]
}

/// The installed mark's scene in the active palette's tones and the time it shows `now_ms` into a wait first drawn
/// at `born_ms` (bound again only when the palette's tones changed; a failed bind is kept and not retried).
fn shown(now_ms: f64, born_ms: f64, still: bool) -> Option<(Arc<Scene>, f64)> {
    let tones = palette_tones();
    MARK.with(|mark| {
        let mut mark = mark.borrow_mut();
        let installed = mark.as_mut()?;
        if installed.cache.0 != tones {
            installed.cache = (tones, import(&installed.source, &tones).ok());
        }
        let player = installed.cache.1.as_ref()?;
        Some((
            player.scene().clone(),
            mark_time(player, now_ms, born_ms, still),
        ))
    })
}

/// The scene time the mark shows `now_ms` into a wait first drawn at `born_ms`: the marker's time while the wait is
/// young, its first frame once it stalls or when `still`.
pub fn mark_time(player: &VectorPlayer, now_ms: f64, born_ms: f64, still: bool) -> f64 {
    if !still && Pending::default().live(now_ms, born_ms) {
        player.time_after((now_ms - born_ms).max(0.0) / 1000.0)
    } else {
        player.time_reduced(true)
    }
}

struct Born(f64);

/// The installed mark for the wait keyed `id`, or `None` when no mark is installed.
pub(crate) fn reading_mark(
    id: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Option<gpui::AnyElement> {
    if !has_reading_mark() {
        return None;
    }
    let now = presence::clock_ms();
    let born = window
        .use_keyed_state(ElementId::NamedInteger(id.clone(), 0), cx, move |_, _| {
            Born(now)
        })
        .read(cx)
        .0;
    let still = crate::pending_line::held_still(cx);
    let (scene, time) = shown(now, born, still)?;
    Some(
        div()
            .flex_none()
            .size(px(MARK_SIDE))
            .child(vector_still(scene, time))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Lottie of one dot with a `speaking` marker from 0.5 s to 1 s (written here: the kit reads no other crate's files).
    const TWO_FILL: &[u8] = br#"{"v":"5.7.4","fr":30,"ip":0,"op":30,"w":64,"h":64,"layers":[{"ty":4,"ind":1,"ip":0,"op":30,"st":0,"ks":{},"shapes":[{"ty":"gr","it":[{"ty":"el","p":{"a":0,"k":[32,32]},"s":{"a":0,"k":[24,24]}},{"ty":"fl","c":{"a":0,"k":[0.2,0.4,0.9,1]},"o":{"a":0,"k":100}},{"ty":"tr"}]}]}],"markers":[{"tm":15,"cm":"speaking","dr":15}]}"#;

    fn player() -> VectorPlayer {
        VectorPlayer::from_lottie(TWO_FILL, mark_limits())
            .expect("the fixture")
            .marker("speaking")
            .play(LoopMode::Loop)
    }

    #[test]
    fn a_young_wait_moves_the_mark_and_a_stalled_one_holds_its_first_frame() {
        let p = player();
        let stall = Pending::default().stall_ms;
        assert!((mark_time(&p, 250.0, 0.0, false) - 0.75).abs() < 1e-9);
        assert_eq!(
            mark_time(&p, stall + 1.0, 0.0, false),
            0.5,
            "stalled: the marker's first frame"
        );
        assert_eq!(mark_time(&p, 250.0, 0.0, true), 0.5, "held still");
    }

    #[test]
    fn installing_takes_a_lottie_and_refuses_what_is_not() {
        assert!(set_reading_mark(Some(b"[]")).is_err());
        assert!(!has_reading_mark());
        set_reading_mark(Some(TWO_FILL)).expect("a Lottie");
        assert!(has_reading_mark());
        let marker = MARK.with(|m| {
            m.borrow()
                .as_ref()
                .and_then(|i| i.cache.1.as_ref())
                .and_then(|p| p.playing_marker().map(str::to_string))
        });
        assert_eq!(marker.as_deref(), Some(MARKER));
        assert!(shown(0.0, 0.0, true).is_some());
        set_reading_mark(None).expect("taken away");
        assert!(!has_reading_mark());
    }

    #[test]
    fn a_mark_the_player_refuses_is_refused_at_install_and_nothing_is_installed() {
        // an animated star from 5 to a billion points: over a mark's 50,000 path points
        let hostile = br#"{"v":"5.7.4","fr":30,"ip":0,"op":30,"w":64,"h":64,"layers":[{"ty":4,"ind":1,"ip":0,"op":30,"st":0,"ks":{},"shapes":[{"ty":"gr","it":[{"ty":"sr","sy":1,"d":1,"p":{"a":0,"k":[32,32]},"or":{"a":0,"k":20},"ir":{"a":0,"k":10},"os":{"a":0,"k":0},"is":{"a":0,"k":0},"r":{"a":0,"k":0},"pt":{"a":1,"k":[{"t":0,"s":[5]},{"t":30,"s":[1000000000]}]}},{"ty":"fl","c":{"a":0,"k":[1,0,0,1]},"o":{"a":0,"k":100}},{"ty":"tr"}]}]}]}"#;
        assert!(matches!(
            set_reading_mark(Some(hostile)),
            Err(Error::Limit { .. })
        ));
        assert!(!has_reading_mark());
        // over a mark's 512 KiB
        let mut big = TWO_FILL.to_vec();
        big.extend(std::iter::repeat_n(b' ', 600 * 1024));
        assert!(set_reading_mark(Some(&big)).is_err());
        assert!(!has_reading_mark());
    }
}

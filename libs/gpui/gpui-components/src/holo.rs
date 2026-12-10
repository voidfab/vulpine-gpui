//! The holo wash on a card (feature `holo`). When the state a host hands [`wash`] changes, a bloom of halftone dots in
//! the host's palette rises from the card's foot and covers it, the content veiled beneath in the card's own ground;
//! then it withdraws from the middle to a rim in the new state's ink, and the rim fades (`vulpine_gpui_motion::holo`).
//! It marks the moment a card changes, so a person sees what changed and where.
//!
//! - [`wash`]: wraps a card. Its layout is the card's own (the wrapper adds no box); the first state it sees is not a
//!   change, so a card that opens, or comes back into view, is drawn plain.
//! - **0 frames at rest.** It asks the next frame only while a wash is under way, never once it ends, and never while a
//!   gate or a capture holds the clock (`crate::presence::hold_clock`), which steps it itself.
//! - **Reduce Motion.** It honours `presence::lands_at_once` itself (macOS Reduce Motion, a host's `hold_still`, a
//!   gate's `land_at_once`): a change lands at once, with no dot and no frame asked; a wash under way stops.
//! - **Colours.** None of its own: the bloom runs the host's palette (its stops in order, there and back), the rim is
//!   mixed toward the host's rim ink (the new state's), the veil is the host's card ground.
//! - **Cost.** A frame paints at most [`MAX_DOTS`](vulpine_gpui_motion::holo::MAX_DOTS) dots (4,096 quads) and one veil, from one
//!   reused buffer; [`dots_painted`] counts them for the gates.
//!
//! Not [`crate::changed`]'s glow: that is one colour, a shadow round the box, fading over eight seconds from the
//! poll that brought an event (a subject that updated); this is a halftone over the card itself, for 1.4 s, when the
//! state the host hands it changes (a different answer).
//!
//! The reference (a private reference) was two dark cards changing state, each washed by a rainbow halftone that
//! withdrew to a dotted rim. Re-derived from watching it.

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{
    div, fill, point, px, size, AnyElement, App, Bounds, Element, ElementId, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, Rgba, SharedString, Window,
};
// The wash's numbers live in vulpine-gpui-motion (a lower layer): hosts name them there (`vulpine_gpui_motion::holo`); the kit
// re-exports nothing from below it.
use vulpine_gpui_motion::holo::{Bead, Holo, RUN_SECS};

use crate::presence;

static DOTS: AtomicUsize = AtomicUsize::new(0);
static CHANGES: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// One dot buffer for every wash on this thread (GPUI draws on one): the dots allocate nothing once it has grown
    /// (a frame still builds the wash's state key, a small string).
    static BUFFER: RefCell<Vec<Bead>> = const { RefCell::new(Vec::new()) };
}

/// The dots every wash has painted in this process, one quad each (a gate's cost check).
pub fn dots_painted() -> usize {
    DOTS.load(Ordering::Relaxed)
}

/// The changes of state every wash has seen in this process, washed or landed at once (a host's gate check).
pub fn changes_seen() -> usize {
    CHANGES.load(Ordering::Relaxed)
}

/// A card under a wash: the host's state, its palette, and the card itself.
pub struct Washed {
    id: SharedString,
    state: u64,
    palette: Vec<Rgba>,
    rim: Option<Rgba>,
    veil: Option<Rgba>,
    corner: f32,
    holo: Holo,
    child: Option<AnyElement>,
}

/// The card `child`, washed when `state` (any digest of what the card says) differs from the state it last drew with.
/// `id` names the card among its siblings (it keeps the last state and the wash's start); `palette` is the bloom's
/// colours, first to last (none: no dot is drawn, only the veil).
pub fn wash(
    id: impl Into<SharedString>,
    state: u64,
    palette: impl IntoIterator<Item = Rgba>,
    child: impl IntoElement,
) -> Washed {
    Washed {
        id: id.into(),
        state,
        palette: palette.into_iter().collect(),
        rim: None,
        veil: None,
        corner: 0.0,
        holo: Holo::CARD,
        child: Some(child.into_any_element()),
    }
}

impl Washed {
    /// The ink the rim settles in (the new state's); without one the rim keeps the palette.
    #[must_use]
    pub fn rim(mut self, ink: Rgba) -> Washed {
        self.rim = Some(ink);
        self
    }

    /// The card's ground, laid over its content while the bloom covers it; without one the content stays bare.
    #[must_use]
    pub fn veil(mut self, ground: Rgba) -> Washed {
        self.veil = Some(ground);
        self
    }

    /// The card's corner radius, in px: no dot or veil outside it.
    #[must_use]
    pub fn corner(mut self, radius: f32) -> Washed {
        self.corner = radius.max(0.0);
        self
    }

    /// Another wash than the reference's ([`Holo::CARD`]).
    #[must_use]
    pub fn holo(mut self, holo: Holo) -> Washed {
        self.holo = holo;
        self
    }

    /// A dot's colour: the palette at its hue, mixed toward the rim ink by its rim share, at its light.
    fn color(&self, dot: &Bead) -> Option<Rgba> {
        let stops = &self.palette;
        let base = match stops.len() {
            0 => return None,
            1 => stops[0],
            n => {
                let at = dot.hue.clamp(0.0, 1.0) * (n - 1) as f32;
                let i = (at.floor() as usize).min(n - 2);
                presence::blend(stops[i], stops[i + 1], at - i as f32)
            }
        };
        let ink = self
            .rim
            .map_or(base, |rim| presence::blend(base, rim, dot.rim));
        Some(Rgba {
            a: ink.a * dot.alpha,
            ..ink
        })
    }
}

/// What a wash keeps between frames: the state it last drew with, and when its wash started (none: at rest).
#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    state: Option<u64>,
    since: Option<f64>,
}

impl Element for Washed {
    /// The progress of the wash under way this frame (none: drawn plain).
    type RequestLayoutState = Option<f32>;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Option<f32>) {
        let seen = window.use_keyed_state(
            ElementId::Name(format!("{}-holo", self.id).into()),
            cx,
            |_, _| Seen::default(),
        );
        let now = presence::clock_secs();
        let still = presence::lands_at_once(cx);
        let state = self.state;
        let t = seen.update(cx, |seen, _| {
            match seen.state {
                // The first state is not a change: a card that opens is drawn plain.
                None => {}
                Some(last) if last != state => {
                    CHANGES.fetch_add(1, Ordering::Relaxed);
                    seen.since = (!still).then_some(now);
                }
                Some(_) => {}
            }
            seen.state = Some(state);
            if still {
                seen.since = None;
            }
            let t = seen
                .since
                .map(|since| ((now - since) / RUN_SECS).max(0.0) as f32);
            if t.is_some_and(|t| t >= 1.0) {
                seen.since = None;
            }
            t.filter(|t| *t < 1.0)
        });
        let child = self.child.get_or_insert_with(|| div().into_any_element());
        (child.request_layout(window, cx), t)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Option<f32>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(child) = self.child.as_mut() {
            child.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        t: &mut Option<f32>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(child) = self.child.as_mut() {
            child.paint(window, cx);
        }
        let Some(t) = *t else {
            return;
        };
        let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let veil = self.holo.frame(t).veil;
        if let Some(ground) = self.veil.filter(|_| veil > 0.0) {
            let ground = Rgba {
                a: ground.a * veil,
                ..ground
            };
            window.paint_quad(fill(bounds, ground).corner_radii(px(self.corner)));
        }
        let painted = BUFFER.with(|buffer| {
            let mut dots = buffer.borrow_mut();
            self.holo.dots((w, h), self.corner, t, &mut dots);
            let mut painted = 0;
            for dot in dots.iter() {
                let Some(color) = self.color(dot) else {
                    break;
                };
                let r = dot.radius;
                let at = point(
                    bounds.origin.x + px(dot.x - r),
                    bounds.origin.y + px(dot.y - r),
                );
                window.paint_quad(
                    fill(Bounds::new(at, size(px(2.0 * r), px(2.0 * r))), color)
                        .corner_radii(px(r)),
                );
                painted += 1;
            }
            painted
        });
        DOTS.fetch_add(painted, Ordering::Relaxed);
        if !presence::clock_held() {
            presence::ask_frame(window);
        }
    }
}

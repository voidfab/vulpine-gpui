//! Dust, a list row that leaves by coming apart (feature `dust`). A front crosses the row from its left edge; the row
//! is clipped behind it and the grains it shed (`vulpine_gpui_motion::dust`) drift right and fade as quads in the
//! host's ink; once the last grain is out the row's space closes and the rows below it rise into place.
//!
//! - [`dissolve`]: wraps a row at a progress (0 to 1) of its run. The host keeps the run's clock
//!   ([`Leaving`](vulpine_gpui_motion::dust::Leaving), on [`now`]) and draws the row through this until it has gone, then
//!   not at all.
//! - **0 frames at rest.** A row asks the next frame only while its run is under way, never at its end, and never
//!   while a gate or a capture holds the clock (`crate::presence::hold_clock`), which steps it itself.
//! - **Reduce Motion.** The dissolve honours `presence::lands_at_once` itself (macOS Reduce Motion, a gate's
//!   `land_at_once`): it draws its row as at the end of its run (gone, its space closed, no grain, no frame asked). A
//!   host should also let the row go at once (`Leaving::remove(.., still)`), so no dissolve is drawn at all.
//! - **The spill.** Grains drift up to `Dust::drift.0` (120 px) past the row's right edge, as the reference's blew off
//!   to the right; they are not clipped to the row. A host that wants them kept inside its list or card clips that
//!   (`overflow_hidden`), as the Admin's sample card does.
//! - **Cost.** A frame paints at most [`MAX_GRAINS`](vulpine_gpui_motion::dust::MAX_GRAINS) quads a row (900, 1,800
//!   triangles), into one reused buffer; [`quads_painted`] counts them for the gates.
//!
//! The reference (a private reference) was a dark list card whose row turned to specks that blew off to the right,
//! the rows below closing up and the header counting the rows to restore. Re-derived from watching it.

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{
    div, fill, point, px, size, AnyElement, App, Bounds, ContentMask, Element, ElementId, Entity,
    GlobalElementId, InspectorElementId, IntoElement, LayoutId, ParentElement, Pixels, Rgba,
    SharedString, Styled, Window,
};
// The dust's numbers live in vulpine-gpui-motion (a lower layer): hosts name them there (`vulpine_gpui_motion::dust`); the kit
// re-exports nothing from below it.
use vulpine_gpui_motion::dust::{Dust, Speck};

use crate::presence;

static QUADS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// One grain buffer for every dissolving row on this thread (GPUI draws on one): a frame allocates nothing.
    static GRAINS: RefCell<Vec<Speck>> = const { RefCell::new(Vec::new()) };
}

/// The grains every dissolving row has painted in this process, one quad each (a gate's cost check).
pub fn quads_painted() -> usize {
    QUADS.load(Ordering::Relaxed)
}

/// The restore button's words for `n` rows gone: none with nothing to restore, "Restore" for one, "Restore 3" for
/// three (a host may word its own; this is the reference's).
#[must_use]
pub fn restore_words(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some("Restore".to_string()),
        n => Some(format!("Restore {n}")),
    }
}

/// The runs' clock, in seconds: the kit's fades' clock, so one `presence::hold_clock` pins a capture's dust too.
pub fn now() -> f64 {
    presence::clock_secs()
}

/// A row on its way out: drawn behind its front, its grains over it, its space closing at the end.
pub struct Dissolve {
    key: SharedString,
    child: Option<AnyElement>,
    t: f32,
    ink: Rgba,
    dust: Dust,
}

/// The row `child` at progress `t` of its run (0: whole, 1: gone and its space closed), its grains in `ink`. `key`
/// names the row among its siblings (it keeps the row's height from before its space began to close).
///
/// The height is recorded only while the row is drawn whole or mid-dust (before `Dust::collapse` starts). A row first
/// drawn mid-close (a host that skipped the frames before) has no recorded height: it keeps its own height until its
/// run ends, then closes at once. A host that draws every frame of the run, as one keeping a
/// [`Leaving`](vulpine_gpui_motion::dust::Leaving) does, never meets this.
pub fn dissolve(
    key: impl Into<SharedString>,
    child: impl IntoElement,
    t: f32,
    ink: Rgba,
) -> Dissolve {
    Dissolve {
        key: key.into(),
        child: Some(child.into_any_element()),
        t: if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) },
        ink,
        dust: Dust::ROW,
    }
}

impl Dissolve {
    /// Another dust than the reference's ([`Dust::ROW`]).
    #[must_use]
    pub fn dust(mut self, dust: Dust) -> Dissolve {
        self.dust = dust;
        self
    }
}

/// The row's laid-out wrapper, and its height before its space began to close.
pub struct Laid {
    row: AnyElement,
    height: Entity<Option<f32>>,
}

impl Element for Dissolve {
    type RequestLayoutState = Laid;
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
    ) -> (LayoutId, Laid) {
        let height = window.use_keyed_state(
            ElementId::Name(format!("{}-dust-height", self.key).into()),
            cx,
            |_, _| None::<f32>,
        );
        // Reduce Motion (or a gate's land_at_once): the row is drawn as at the end of its run.
        if presence::lands_at_once(cx) {
            self.t = 1.0;
        }
        let frame = self.dust.frame(self.t);
        let child = self
            .child
            .take()
            .unwrap_or_else(|| div().into_any_element());
        let mut wrap = div()
            .w_full()
            .flex()
            .flex_col()
            .child(div().w_full().flex_shrink_0().child(child));
        // The space closes from the height the row had (kept while it was whole). A row first drawn mid-close has no
        // such height and keeps its own until its run ends, when it closes at once (documented on [`dissolve`]).
        if frame.height <= 0.0 {
            wrap = wrap.h(px(0.0)).overflow_hidden();
        } else if frame.height < 1.0
            && let Some(h) = *height.read(cx)
        {
            wrap = wrap.h(px(h * frame.height)).overflow_hidden();
        }
        let mut row = wrap.into_any_element();
        (row.request_layout(window, cx), Laid { row, height })
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid: &mut Laid,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.dust.frame(self.t).height >= 1.0 {
            let h = f32::from(bounds.size.height);
            laid.height.update(cx, |kept, _| *kept = Some(h));
        }
        laid.row.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        laid: &mut Laid,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let frame = self.dust.frame(self.t);
        let width = f32::from(bounds.size.width);
        // What is left of the row: right of the front.
        let left = bounds.origin.x + px(width * frame.hidden);
        let kept = Bounds::from_corners(point(left, bounds.origin.y), bounds.bottom_right());
        window.with_content_mask(Some(ContentMask { bounds: kept }), |window| {
            laid.row.paint(window, cx);
        });
        let tall = laid
            .height
            .read(cx)
            .unwrap_or_else(|| f32::from(bounds.size.height));
        let painted = GRAINS.with(|grains| {
            let mut grains = grains.borrow_mut();
            self.dust.grains((width, tall), self.t, &mut grains);
            for g in grains.iter() {
                let at = point(bounds.origin.x + px(g.x), bounds.origin.y + px(g.y));
                let color = Rgba {
                    a: self.ink.a * g.alpha,
                    ..self.ink
                };
                window.paint_quad(fill(Bounds::new(at, size(px(g.size), px(g.size))), color));
            }
            grains.len()
        });
        QUADS.fetch_add(painted, Ordering::Relaxed);
        if !self.dust.at_rest(self.t) && !presence::clock_held() {
            presence::ask_frame(window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::restore_words;

    #[test]
    fn the_restore_words_count_what_comes_back() {
        assert_eq!(restore_words(0), None);
        assert_eq!(restore_words(1).as_deref(), Some("Restore"));
        assert_eq!(restore_words(3).as_deref(), Some("Restore 3"));
    }
}

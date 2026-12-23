//! A web panel's level of detail. A web page in a window is a native view GPUI does not draw;
//! while a GPUI overlay or sheet sits over it the page cannot be seen, yet it would keep repainting (a chart's
//! animation, a live log) and keep its compositor busy, and its native view would sit on top of the overlay. [`Lod`]
//! lowers a covered panel to a still: on the first cover the host takes one snapshot of the page, shows it in the
//! page's place and pauses the page ([`LodStep::TakeStill`]); on the last uncover it shows the live page again and
//! drops the still ([`LodStep::Resume`]). Covers nest (a sheet over a menu over the panel): only the outermost pair
//! acts. While still, the panel asks no frame.
//!
//! [`covers`] says whether an overlay's box covers the panel's enough to count. Pure state, no WebKit and no GPUI:
//! the host owns the snapshot and the view.

/// What the panel draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelDetail {
    /// The live page.
    Live,
    /// A snapshot of it, the page paused.
    Still,
}

/// What the host must do after a cover or an uncover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LodStep {
    /// Nothing changes.
    None,
    /// Snapshot the page, draw the snapshot in its place, pause and hide the page.
    TakeStill,
    /// Show and resume the page, drop the snapshot.
    Resume,
}

/// A refresh while the live page animates, ms.
pub const LIVE_FRAME_MS: f64 = 1000.0 / 60.0;

/// A box in the window (points): x, y, width, height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The share of `panel` an overlay must hide to count as covering it.
pub const COVER_SHARE: f32 = 0.25;

/// Whether `overlay` hides at least [`COVER_SHARE`] of `panel` (a sliver at its edge does not count).
pub fn covers(panel: PanelBox, overlay: PanelBox) -> bool {
    let w = (panel.x + panel.w).min(overlay.x + overlay.w) - panel.x.max(overlay.x);
    let h = (panel.y + panel.h).min(overlay.y + overlay.h) - panel.y.max(overlay.y);
    let area = panel.w * panel.h;
    w > 0.0 && h > 0.0 && area > 0.0 && (w * h) / area >= COVER_SHARE
}

/// A web panel's level and its covers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lod {
    covers: u32,
    stills: u64,
}

impl Lod {
    pub fn new() -> Lod {
        Lod::default()
    }

    /// An overlay now covers the panel.
    pub fn cover(&mut self) -> LodStep {
        self.covers += 1;
        if self.covers == 1 {
            self.stills += 1;
            LodStep::TakeStill
        } else {
            LodStep::None
        }
    }

    /// An overlay that covered the panel went away (an uncover with no cover changes nothing).
    pub fn uncover(&mut self) -> LodStep {
        match self.covers {
            0 => LodStep::None,
            1 => {
                self.covers = 0;
                LodStep::Resume
            }
            _ => {
                self.covers -= 1;
                LodStep::None
            }
        }
    }

    pub fn level(&self) -> PanelDetail {
        if self.covers > 0 {
            PanelDetail::Still
        } else {
            PanelDetail::Live
        }
    }

    /// Whether the page may repaint: only while live.
    pub fn repaints(&self) -> bool {
        self.level() == PanelDetail::Live
    }

    /// Ms until the panel's next frame: a refresh while live and `animating`, none while still or at rest.
    pub fn next_frame(&self, animating: bool) -> Option<f64> {
        (self.repaints() && animating).then_some(LIVE_FRAME_MS)
    }

    /// Snapshots taken so far (one per outermost cover).
    pub fn stills_taken(&self) -> u64 {
        self.stills
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::frame_ask::frames_over;

    #[test]
    fn a_covered_panel_stops_repainting_and_resumes_when_uncovered() {
        let mut lod = Lod::new();
        assert!(lod.repaints());
        let live = frames_over(0.0, 1000.0, |_| lod.next_frame(true));
        assert!((59..=60).contains(&live), "{live}");
        assert_eq!(lod.cover(), LodStep::TakeStill);
        assert_eq!(lod.level(), PanelDetail::Still);
        assert!(!lod.repaints());
        assert_eq!(
            frames_over(0.0, 1000.0, |_| lod.next_frame(true)),
            0,
            "covered: no frame"
        );
        assert_eq!(lod.uncover(), LodStep::Resume);
        assert!(lod.repaints());
        assert_eq!(lod.stills_taken(), 1);
    }

    #[test]
    fn nested_covers_act_once() {
        let mut lod = Lod::new();
        assert_eq!(lod.cover(), LodStep::TakeStill);
        assert_eq!(lod.cover(), LodStep::None, "a sheet over the menu");
        assert_eq!(lod.uncover(), LodStep::None);
        assert_eq!(lod.level(), PanelDetail::Still);
        assert_eq!(lod.uncover(), LodStep::Resume);
        assert_eq!(lod.uncover(), LodStep::None, "a stray uncover");
        assert_eq!(lod.level(), PanelDetail::Live);
        assert_eq!(lod.stills_taken(), 1);
    }

    #[test]
    fn a_sliver_at_the_edge_does_not_cover() {
        let panel = PanelBox {
            x: 0.0,
            y: 0.0,
            w: 400.0,
            h: 300.0,
        };
        let sheet = PanelBox {
            x: 100.0,
            y: 0.0,
            w: 400.0,
            h: 300.0,
        };
        let sliver = PanelBox {
            x: 380.0,
            y: 0.0,
            w: 100.0,
            h: 300.0,
        };
        let apart = PanelBox {
            x: 500.0,
            y: 0.0,
            w: 10.0,
            h: 10.0,
        };
        assert!(covers(panel, sheet));
        assert!(!covers(panel, sliver));
        assert!(!covers(panel, apart));
    }
}

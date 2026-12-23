//! Scan: a surface that has just learned what it shows reads it once, where the hand can see. A hairline in a soft
//! band sweeps down the surface, eased in and out, with a bracket at each end, and the surface's own grains glint as
//! it passes: a share of them, picked by a hash so they never stripe, lift toward white on the line and settle back in
//! a short trail above it. It runs once per thing learned (a page read back, a feed loaded), never on a timer.
//!
//! - [`Scan::sweep`]: where the line is and how bright, a pure function of progress (0 to 1), none outside it; the
//!   line crosses the middle at half time and starts and ends just past the edges, so it enters and leaves unseen.
//! - [`Scan::stripes`]: the line's own marks at a sweep (the band, the hairline, the brackets), as boxes a host fills in
//!   its own colors.
//! - [`Scan::glints`]: the grains the line lights at a sweep, as squares a host paints. Any grain set: a picture's
//!   real pixels ([`crate::shatter::sample_rgba_cells`]) or its ink outlines ([`crate::shatter::sample_inks`]).
//! - [`Scan::progress`] and [`Scan::needs_frame`]: frames only while the line crosses, 0 frames at rest.
//!
//! Plain numbers, no toolkit and no colors beyond the grains' own. Our own design, first drawn on a page of live
//! cards and moved here so any host with grains can run it.

use crate::easing::smoothstep;
use crate::shatter::{hash01, Fleck};

/// How long a scan takes to cross, seconds.
pub const SCAN_SECS: f32 = 0.42;

/// A scan's shape: the surface's height and how the line and its glints look, all in the surface's own units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scan {
    /// The surface's height.
    pub height: f32,
    /// How long the line takes to cross, seconds.
    pub secs: f32,
    /// How far above the top the line starts, and below the bottom it ends.
    pub margin: f32,
    /// How far above the line a glint's trail reaches.
    pub band: f32,
    /// How far below the line a grain already catches it.
    pub lead: f32,
    /// The share of the grains that glint, 0 to 1.
    pub share: f32,
    /// How far a glint lifts toward white on the line, 0 to 1.
    pub lift: f32,
    /// Where in the run the line starts to fade, 0 to 1.
    pub fade_from: f32,
    /// Picks which grains glint.
    pub seed: u32,
}

/// The line at one moment: its place down the surface and its brightness (1 lit, 0 gone).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scanline {
    pub y: f32,
    pub fade: f32,
}

/// One of the line's marks, a box from its top-left corner, and how strongly a host fills it (its alpha, the fade
/// included).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stripe {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub kind: StripeKind,
    pub alpha: f32,
}

/// What a [`Stripe`] is, so a host colors it: the soft band round the line, the hairline, a bracket at an end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripeKind {
    Band,
    Line,
    Bracket,
}

/// A grain the line lights: a square centered on the grain, its side and its light (straight RGBA, alpha included).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glint {
    pub x: f32,
    pub y: f32,
    pub side: f32,
    pub rgba: [f32; 4],
}

impl Scan {
    /// A scan down a surface `height` tall, in [`SCAN_SECS`], with the magic page's band and glints.
    pub fn new(height: f32) -> Scan {
        Scan {
            height,
            secs: SCAN_SECS,
            margin: 20.0,
            band: 30.0,
            lead: 3.0,
            share: 0.5,
            lift: 0.6,
            fade_from: 0.8,
            seed: 0x5ca1,
        }
    }

    /// Progress (0 to 1) `elapsed` seconds after the scan began; past 1 once it has crossed.
    pub fn progress(&self, elapsed: f64) -> f32 {
        (elapsed / f64::from(self.secs.max(1e-3))) as f32
    }

    /// Whether the line is still crossing `elapsed` seconds after the scan began.
    pub fn needs_frame(&self, elapsed: f64) -> bool {
        (0.0..1.0).contains(&self.progress(elapsed))
    }

    /// The line at progress `p`: eased from just above the top to just below the bottom, fading over the run's last
    /// part. None before 0 and from 1 on.
    pub fn sweep(&self, p: f32) -> Option<Scanline> {
        if !(0.0..1.0).contains(&p) {
            return None;
        }
        Some(Scanline {
            y: smoothstep(0.0, 1.0, p) * (self.height + 2.0 * self.margin) - self.margin,
            fade: 1.0 - smoothstep(self.fade_from, 1.0, p),
        })
    }

    /// The line's marks across a surface `width` wide at `s`: the band, the hairline and a bracket (an arm along the
    /// line and a stem across it) at each end.
    pub fn stripes(&self, s: Scanline, width: f32) -> [Stripe; 6] {
        const ARM: f32 = 14.0;
        const STEM: f32 = 1.6;
        let stripe = |x: f32, y: f32, w: f32, h: f32, kind: StripeKind, a: f32| Stripe {
            x,
            y,
            w,
            h,
            kind,
            alpha: a * s.fade,
        };
        let y = s.y;
        [
            stripe(0.0, y - 10.0, width, 20.0, StripeKind::Band, 0.06),
            stripe(0.0, y - 0.6, width, 1.2, StripeKind::Line, 0.7),
            stripe(0.0, y - 0.8, ARM, 1.6, StripeKind::Bracket, 0.95),
            stripe(width - ARM, y - 0.8, ARM, 1.6, StripeKind::Bracket, 0.95),
            stripe(0.0, y - 7.0, STEM, 14.0, StripeKind::Bracket, 0.95),
            stripe(width - STEM, y - 7.0, STEM, 14.0, StripeKind::Bracket, 0.95),
        ]
    }

    /// The grains the line lights at `s`, appended to `out`: a grain from [`Scan::lead`] below the line to
    /// [`Scan::band`] above it, one in `1 / share` by a hash of its index, lifted toward white and largest on the line,
    /// smaller and dimmer up its trail.
    pub fn glints(&self, s: Scanline, grains: &[Fleck], out: &mut Vec<Glint>) {
        let band = self.band.max(1e-3);
        for (i, g) in grains.iter().enumerate() {
            // positive once the line has passed the grain
            let d = s.y - g.y;
            if !(-self.lead..band).contains(&d) || hash01(i as u32, self.seed) > self.share {
                continue;
            }
            let k = 1.0 - d.max(0.0) / band;
            let lift = self.lift * k;
            let up = |v: f32| v + (1.0 - v) * lift;
            out.push(Glint {
                x: g.x,
                y: g.y,
                side: 1.3 + 1.7 * k * k,
                rgba: [
                    up(g.rgba[0]),
                    up(g.rgba[1]),
                    up(g.rgba[2]),
                    (0.2 + 0.8 * k) * s.fade,
                ],
            });
        }
    }
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;

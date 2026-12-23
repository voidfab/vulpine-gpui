//! A binned strip: a long run of events by lane (what heard, what thought, what ran a tool) drawn as a few lanes of
//! at most [`MOST_BINS`] cells, a cell lit when any event of its lane fell in it. After smelt's trajectory overview
//! (Apache-2.0; crates/smelt-acp-view/src/acp_view/trajectory.rs, `TrajectoryOverview::from_events` and its cache key,
//! re-derived here; its notice is LICENSE-smelt): events keep their order, each lands in the bin `position * bins /
//! events`, and nothing is dropped, so a 4,000-event session still counts 4,000.
//!
//! - [`bin`]: events `(sequence, lane)` to a [`BinStrip`] of at most `max_bins` cells a lane;
//! - [`StripCache`]: rebuilds the strip only when its [`StripKey`] (the caller's revision and the event count) moved;
//! - [`BinStrip`] as a [`Chart`]: one row a lane, a lit cell in the lane's color, an unlit one as a faint track; an
//!   optional budget line (a share of the strip's width).
//!
//! A static chart: 0 frames at rest; the work is O(events) once a revision.
//!
//! Library-shaped: lane numbers and colors in, nothing about what a lane means, no vulpine type.

use gpui::Rgba;

use super::{fx, Chart};
use vulpine_gpui_components::look::{with_alpha, Figure};
use vulpine_gpui_looks::paint::PaintMode;

/// A strip never has more cells a lane than this (smelt's MAX_BINS).
pub const MOST_BINS: usize = 256;

/// One lane of a strip.
#[derive(Clone, Debug, PartialEq)]
pub struct BinLane {
    pub label: String,
    pub color: Rgba,
    pub bins: Vec<bool>,
}

/// A run of events binned into lanes.
#[derive(Clone, Debug, PartialEq)]
pub struct BinStrip {
    pub lanes: Vec<BinLane>,
    /// How many events were binned (every one is in some bin).
    pub events: usize,
    /// A line across every lane at this share of the width (a budget), and its color.
    pub mark: Option<(f32, Rgba)>,
    /// An unlit cell's color.
    pub track: Rgba,
}

/// Bins `events` (`(sequence, lane)`, the lane an index into `lanes`) into at most `max_bins` cells a lane (never more
/// than [`MOST_BINS`], never more than there are events): the events sorted by sequence (ties keep their order), the
/// `p`-th of `n` in bin `p * bins / n`. An event whose lane is not in `lanes` counts but lights nothing.
pub fn bin(events: &[(usize, usize)], lanes: &[(&str, Rgba)], max_bins: usize) -> BinStrip {
    let n = events.len();
    let bins = n.min(max_bins.min(MOST_BINS));
    let mut out: Vec<BinLane> = lanes
        .iter()
        .map(|(label, color)| BinLane {
            label: (*label).to_owned(),
            color: *color,
            bins: vec![false; bins],
        })
        .collect();
    if bins > 0 {
        let mut order: Vec<&(usize, usize)> = events.iter().collect();
        order.sort_by_key(|(seq, _)| *seq);
        for (p, (_, lane)) in order.into_iter().enumerate() {
            let b = (p * bins / n).min(bins - 1);
            if let Some(l) = out.get_mut(*lane) {
                l.bins[b] = true;
            }
        }
    }
    BinStrip {
        lanes: out,
        events: n,
        mark: None,
        track: Rgba {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.06,
        },
    }
}

impl BinStrip {
    /// A line across the lanes at `share` of the width.
    pub fn mark(mut self, share: f32, color: Rgba) -> BinStrip {
        self.mark = Some((share.clamp(0.0, 1.0), color));
        self
    }

    /// The color of an unlit cell.
    pub fn track(mut self, color: Rgba) -> BinStrip {
        self.track = color;
        self
    }

    /// How many cells a lane.
    pub fn bins(&self) -> usize {
        self.lanes.first().map_or(0, |l| l.bins.len())
    }

    /// The strip in words: "3 lanes, 4000 events in 256 bins".
    pub fn says(&self) -> String {
        format!(
            "{} lanes, {} events in {} bins",
            self.lanes.len(),
            self.events,
            self.bins()
        )
    }
}

impl Chart for BinStrip {
    fn shapes(&self, look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        let (rows, cols) = (self.lanes.len(), self.bins());
        if w <= 0.0 || h <= 0.0 || rows == 0 || cols == 0 {
            return Vec::new();
        }
        let row_h = h / rows as f32;
        let cell_w = w / cols as f32;
        let gap = (row_h * 0.22).min(4.0);
        let mut flat = Vec::new();
        for (r, lane) in self.lanes.iter().enumerate() {
            let y = r as f32 * row_h + gap / 2.0;
            let lh = (row_h - gap).max(1.0);
            flat.push(Figure::Rect {
                x: 0.0,
                y,
                w,
                h: lh,
                color: self.track,
                radius: 0.0,
            });
            // Runs of lit cells as one rect each, so a busy lane is a few shapes, not 256.
            let mut c = 0;
            while c < cols {
                if !lane.bins[c] {
                    c += 1;
                    continue;
                }
                let start = c;
                while c < cols && lane.bins[c] {
                    c += 1;
                }
                let x0 = start as f32 * cell_w;
                let x1 = (c as f32 * cell_w).min(w);
                flat.push(Figure::Rect {
                    x: x0,
                    y,
                    w: (x1 - x0).max(1.0).min(w - x0),
                    h: lh,
                    color: lane.color,
                    radius: 0.0,
                });
            }
        }
        if let Some((share, color)) = self.mark {
            let x = (share * w).clamp(0.0, w);
            flat.push(Figure::Line {
                points: vec![(x, 0.0), (x, h)],
                width: 1.0,
                color: with_alpha(color, color.a.max(0.8)),
                dashed: true,
            });
        }
        fx::relook(flat, look, w, h)
    }
}

/// What a strip was built from: the caller's revision counter and how many events it had. A strip is rebuilt only
/// when this moved (smelt's TrajectoryCacheKey, cut to what a chart needs).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StripKey {
    pub revision: u64,
    pub events: usize,
}

/// The last strip and the key it was built for.
#[derive(Clone, Debug, Default)]
pub struct StripCache {
    key: Option<StripKey>,
    strip: Option<BinStrip>,
    /// How many times it built (a test reads it).
    pub builds: usize,
}

impl StripCache {
    /// The strip for `key`, built by `build` only when `key` differs from the last one.
    pub fn get(&mut self, key: StripKey, build: impl FnOnce() -> BinStrip) -> &BinStrip {
        if self.key != Some(key) || self.strip.is_none() {
            self.strip = Some(build());
            self.key = Some(key);
            self.builds += 1;
        }
        self.strip.as_ref().expect("built above")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vulpine_gpui_components::theme::rgb;

    fn lanes() -> [(&'static str, Rgba); 3] {
        [
            ("heard", rgb(0x6ec1ff)),
            ("thought", rgb(0xff7a3d)),
            ("tools", rgb(0x9be27a)),
        ]
    }

    #[test]
    fn four_thousand_events_keep_their_count_in_at_most_256_bins() {
        let events: Vec<(usize, usize)> = (0..4_000).map(|i| (i, (i * 7 / 3) % 3)).collect();
        let strip = bin(&events, &lanes(), 1_000);
        assert_eq!(strip.events, 4_000, "every event counted");
        assert_eq!(strip.bins(), MOST_BINS, "capped at 256");
        for lane in &strip.lanes {
            assert_eq!(lane.bins.len(), MOST_BINS);
            assert!(lane.bins.iter().any(|b| *b), "{} lit somewhere", lane.label);
        }
        // Every event's bin is lit in its lane: none is dropped.
        for (p, (_, lane)) in events.iter().enumerate() {
            assert!(strip.lanes[*lane].bins[p * MOST_BINS / 4_000]);
        }
    }

    #[test]
    fn order_is_by_sequence_and_few_events_take_a_bin_each() {
        // Out of order in the slice; sequence puts the tool call last.
        let events = [(2, 2), (0, 0), (1, 1)];
        let strip = bin(&events, &lanes(), 256);
        assert_eq!(strip.bins(), 3, "no more bins than events");
        assert_eq!(strip.lanes[0].bins, vec![true, false, false]);
        assert_eq!(strip.lanes[1].bins, vec![false, true, false]);
        assert_eq!(strip.lanes[2].bins, vec![false, false, true]);
        let empty = bin(&[], &lanes(), 256);
        assert_eq!((empty.events, empty.bins()), (0, 0));
        assert!(empty.shapes(PaintMode::Flat, 100.0, 30.0).is_empty());
        // An unknown lane counts and lights nothing.
        let odd = bin(&[(0, 9)], &lanes(), 8);
        assert_eq!(odd.events, 1);
        assert!(odd.lanes.iter().all(|l| l.bins.iter().all(|b| !b)));
    }

    #[test]
    fn the_cache_rebuilds_only_when_the_session_moved() {
        let mut cache = StripCache::default();
        let events: Vec<(usize, usize)> = (0..50).map(|i| (i, i % 3)).collect();
        let key = StripKey {
            revision: 1,
            events: 50,
        };
        for _ in 0..5 {
            cache.get(key, || bin(&events, &lanes(), 64));
        }
        assert_eq!(cache.builds, 1);
        cache.get(
            StripKey {
                revision: 2,
                events: 51,
            },
            || bin(&events, &lanes(), 64),
        );
        assert_eq!(cache.builds, 2);
    }

    #[test]
    fn runs_paint_as_one_rect_and_stay_in_the_box() {
        let events: Vec<(usize, usize)> = (0..40).map(|i| (i, usize::from(i >= 20))).collect();
        let strip = bin(&events, &lanes()[..2], 40).mark(0.5, rgb(0xffffff));
        let shapes = strip.shapes(PaintMode::Flat, 200.0, 40.0);
        // Two tracks, one run each, one mark.
        assert_eq!(shapes.len(), 5, "{shapes:?}");
        for look in PaintMode::ALL {
            assert!(!strip.shapes(look, 200.0, 40.0).is_empty(), "{look:?}");
        }
        assert_eq!(strip.says(), "2 lanes, 40 events in 40 bins");
    }
}

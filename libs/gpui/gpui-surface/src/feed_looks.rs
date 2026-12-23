//! Feed looks: ways of seeing a video feed's frame. A look is a rule from one NV12 frame (a full-size luma plane and a
//! half-size plane of interleaved chroma pairs, full range) to another of the same size, written once as a pure CPU
//! function: [`HeatLook`] (false-color heat through a [`HeatRamp`], with the hot spot at the frame's maximum),
//! [`NightLook`] (a green ramp, a gain curve, seeded grain and a soft vignette), [`MonitorLook`] (line darkening and a
//! slow rolling bar) and [`EdgeLook`] (a gradient-magnitude threshold). [`LookSet::develop`] draws one look, or two
//! split side by side, into a frame the caller owns.
//!
//! Where it runs: on a feed's reader thread, through [`Looked`], a [`Decoder`] that hands each decoded frame through
//! the look a [`LookSwitch`] names into a pooled frame ([`Planes::blank`], a [`BlankPlanes`]), so the
//! window's thread still only hands its renderer a buffer. With no look picked, [`Looked`] passes the decoded frame on
//! and reads nothing of it.
//!
//! Every look is deterministic: its output is a function of the frame, its settings and a [`Moment`] (the frame's
//! time, number and a seed), never of what it drew before. The source frame is only read (a borrow, [`Yuv`]).
//!
//! No look names a palette library: a host that has one passes its colors in as plain data ([`HeatRamp::from_fn`]).
//! On macOS with feature `video-feed`, [`pixel`] runs the looks on the AVFoundation reader's NV12 pixel buffers.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use crate::video_feed::{Decoder, Footage, Timed};

#[cfg(all(target_os = "macos", feature = "video-feed"))]
pub mod pixel;

/// A borrowed NV12 frame: `y` holds `height` rows of `y_stride` bytes (the first `width` of each are luma), `uv` holds
/// `height.div_ceil(2)` rows of `uv_stride` bytes, each a run of (Cb, Cr) pairs, one pair per 2 x 2 block of luma.
#[derive(Clone, Copy, Debug)]
pub struct Yuv<'a> {
    pub width: usize,
    pub height: usize,
    pub y: &'a [u8],
    pub y_stride: usize,
    pub uv: &'a [u8],
    pub uv_stride: usize,
}

/// As [`Yuv`], written to.
#[derive(Debug)]
pub struct YuvMut<'a> {
    pub width: usize,
    pub height: usize,
    pub y: &'a mut [u8],
    pub y_stride: usize,
    pub uv: &'a mut [u8],
    pub uv_stride: usize,
}

impl Yuv<'_> {
    /// The luma at (x, y).
    pub fn luma(&self, x: usize, y: usize) -> u8 {
        self.y[y * self.y_stride + x]
    }

    /// The (Cb, Cr) pair of the block at chroma (cx, cy).
    pub fn chroma(&self, cx: usize, cy: usize) -> (u8, u8) {
        let at = cy * self.uv_stride + cx * 2;
        (self.uv[at], self.uv[at + 1])
    }
}

/// An NV12 frame held in memory, tightly packed (a test's frame, a CPU host's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nv12 {
    pub width: usize,
    pub height: usize,
    pub y: Vec<u8>,
    pub uv: Vec<u8>,
}

impl Nv12 {
    /// A black frame.
    pub fn new(width: usize, height: usize) -> Nv12 {
        Nv12 {
            width,
            height,
            y: vec![0; width * height],
            uv: vec![128; width.div_ceil(2) * 2 * height.div_ceil(2)],
        }
    }

    /// A gray frame, each luma `f(x, y)`.
    pub fn from_luma(width: usize, height: usize, mut f: impl FnMut(usize, usize) -> u8) -> Nv12 {
        let mut frame = Nv12::new(width, height);
        for y in 0..height {
            for x in 0..width {
                frame.y[y * width + x] = f(x, y);
            }
        }
        frame
    }

    pub fn view(&self) -> Yuv<'_> {
        Yuv {
            width: self.width,
            height: self.height,
            y: &self.y,
            y_stride: self.width,
            uv: &self.uv,
            uv_stride: self.width.div_ceil(2) * 2,
        }
    }

    pub fn view_mut(&mut self) -> YuvMut<'_> {
        let uv_stride = self.width.div_ceil(2) * 2;
        YuvMut {
            width: self.width,
            height: self.height,
            y: &mut self.y,
            y_stride: self.width,
            uv: &mut self.uv,
            uv_stride,
        }
    }

    /// The frame as straight RGBA (full-range BT.601, the matrix an NV12 renderer inverts): a still, a test.
    pub fn to_rgba(&self) -> Vec<u8> {
        let v = self.view();
        let mut out = vec![0u8; self.width * self.height * 4];
        for y in 0..self.height {
            for x in 0..self.width {
                let (cb, cr) = v.chroma(x / 2, y / 2);
                let at = (y * self.width + x) * 4;
                out[at..at + 4].copy_from_slice(&rgb_of(v.luma(x, y), cb, cr));
            }
        }
        out
    }
}

/// One full-range BT.601 YCbCr sample as RGBA.
pub fn rgb_of(y: u8, cb: u8, cr: u8) -> [u8; 4] {
    let (l, b, r) = (f32::from(y), f32::from(cb) - 128.0, f32::from(cr) - 128.0);
    let q = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    [
        q(l + 1.402 * r),
        q(l - 0.344_136 * b - 0.714_136 * r),
        q(l + 1.772 * b),
        255,
    ]
}

/// An sRGB color (0..1 each) as a full-range BT.601 (Y, Cb, Cr).
pub fn yuv_of(rgb: [f32; 3]) -> [u8; 3] {
    let [r, g, b] = rgb.map(|v| v.clamp(0.0, 1.0) * 255.0);
    let q = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    [
        q(0.299 * r + 0.587 * g + 0.114 * b),
        q(128.0 - 0.168_736 * r - 0.331_264 * g + 0.5 * b),
        q(128.0 + 0.5 * r - 0.418_688 * g - 0.081_312 * b),
    ]
}

/// When a frame is drawn: its time and number in the clip and the look's seed (the grain's).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moment {
    pub pts: f64,
    pub number: u64,
    pub seed: u64,
}

/// The heat look's hottest place: the center of the 2 x 2 block of the highest mean luma, frame pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HotSpot {
    pub x: f32,
    pub y: f32,
    /// The block's mean luma (0..255).
    pub level: u8,
}

/// What a look found while it drew (only the heat look finds anything: its hot spot).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LookMarks {
    pub hot: Option<HotSpot>,
}

/// The looks a feed offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LookKind {
    /// The picture as decoded.
    #[default]
    Plain,
    Heat,
    Night,
    Monitor,
    Edges,
}

impl LookKind {
    pub const ALL: [LookKind; 5] = [
        LookKind::Plain,
        LookKind::Heat,
        LookKind::Night,
        LookKind::Monitor,
        LookKind::Edges,
    ];

    /// The look's name for a button.
    pub fn word(self) -> &'static str {
        match self {
            LookKind::Plain => "PLAIN",
            LookKind::Heat => "THERMAL",
            LookKind::Night => "NIGHT",
            LookKind::Monitor => "MONITOR",
            LookKind::Edges => "EDGES",
        }
    }

    fn index(self) -> u8 {
        LookKind::ALL.iter().position(|k| *k == self).unwrap_or(0) as u8
    }

    fn from_index(i: u8) -> LookKind {
        LookKind::ALL
            .get(usize::from(i))
            .copied()
            .unwrap_or_default()
    }
}

/// Which look a frame is drawn in: `right` over the whole frame, or, with `at` above 0, `left` over the frame's left
/// `at` (0..1 of its width) and `right` over the rest: two looks side by side on one frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LookPick {
    pub left: LookKind,
    pub right: LookKind,
    pub at: f32,
}

impl LookPick {
    /// One look over the whole frame.
    pub fn one(kind: LookKind) -> LookPick {
        LookPick {
            left: kind,
            right: kind,
            at: 0.0,
        }
    }

    /// `left` up to `at` of the width, `right` after it.
    pub fn split(left: LookKind, right: LookKind, at: f32) -> LookPick {
        LookPick {
            left,
            right,
            at: if at.is_finite() {
                at.clamp(0.0, 1.0)
            } else {
                0.0
            },
        }
    }

    /// The looks and the column ranges they cover on a frame `width` wide (a split falls on an even column).
    pub fn spans(&self, width: usize) -> Vec<(LookKind, Range<usize>)> {
        let cut = (((self.at * width as f32) as usize) & !1).min(width);
        if cut == 0 || self.left == self.right && cut < width {
            return vec![(self.right, 0..width)];
        }
        if cut >= width {
            return vec![(self.left, 0..width)];
        }
        vec![(self.left, 0..cut), (self.right, cut..width)]
    }

    /// Whether no part of the frame has a look (the decoded picture is shown as it is).
    pub fn is_plain(&self) -> bool {
        let left = self.left == LookKind::Plain || self.at <= 0.0;
        let right = self.right == LookKind::Plain || self.at >= 1.0;
        left && right
    }
}

/// The look a feed's reader draws in, set from any thread (a window's button) and read per frame by the reader.
#[derive(Clone, Debug, Default)]
pub struct LookSwitch(Arc<AtomicU64>);

impl LookSwitch {
    pub fn new(pick: LookPick) -> LookSwitch {
        let switch = LookSwitch::default();
        switch.set(pick);
        switch
    }

    pub fn set(&self, pick: LookPick) {
        let at = (pick.at.clamp(0.0, 1.0) * 65535.0).round() as u64;
        let packed = u64::from(pick.left.index()) | u64::from(pick.right.index()) << 8 | at << 16;
        self.0.store(packed, Ordering::Release);
    }

    pub fn get(&self) -> LookPick {
        let packed = self.0.load(Ordering::Acquire);
        LookPick {
            left: LookKind::from_index((packed & 0xff) as u8),
            right: LookKind::from_index((packed >> 8 & 0xff) as u8),
            at: ((packed >> 16) & 0xffff) as f32 / 65535.0,
        }
    }
}

/// A look: one frame in, one frame of the same size out, with its settings as the implementor's fields.
pub trait FeedLook: Send + Sync {
    fn kind(&self) -> LookKind;

    /// Draws this look of `src`'s columns `cols` into the same columns of `dst` (a frame of `src`'s size), for the
    /// frame at `at`. Reads `src`, and never what `dst` held before (a pooled frame holds an old picture); a
    /// column range's ends are rounded down to even columns (one chroma pair covers two). What it found (the heat
    /// look's hot spot within `cols`).
    fn apply(
        &self,
        src: &Yuv<'_>,
        dst: &mut YuvMut<'_>,
        cols: Range<usize>,
        at: Moment,
    ) -> LookMarks;
}

/// A heat ramp: a color for each luma 0..255 (cold to hot), held as RGB for a legend and as YCbCr for the frame.
#[derive(Clone, Debug, PartialEq)]
pub struct HeatRamp {
    rgb: Vec<[u8; 3]>,
    yuv: Vec<[u8; 3]>,
}

/// The default ramp's stops (sRGB, evenly spaced, cold to hot): near black, indigo, magenta, red, orange, yellow,
/// white. Each is brighter than the one before, so the ramp is monotone in luma.
pub const HEAT_STOPS: [[f32; 3]; 7] = [
    [0.02, 0.02, 0.06],
    [0.20, 0.04, 0.38],
    [0.55, 0.07, 0.45],
    [0.85, 0.25, 0.15],
    [0.98, 0.60, 0.05],
    [1.00, 0.92, 0.45],
    [1.00, 1.00, 0.95],
];

impl Default for HeatRamp {
    fn default() -> Self {
        HeatRamp::from_stops(&HEAT_STOPS)
    }
}

impl HeatRamp {
    /// A ramp of `colour(t)` for t = 0..1 (sRGB, 0..1 each): a host's palette passed in as plain data.
    pub fn from_fn(colour: impl Fn(f32) -> [f32; 3]) -> HeatRamp {
        let mut rgb = Vec::with_capacity(256);
        let mut yuv = Vec::with_capacity(256);
        for i in 0..256u16 {
            let c = colour(f32::from(i) / 255.0).map(|v| {
                if v.is_finite() {
                    v.clamp(0.0, 1.0)
                } else {
                    0.0
                }
            });
            rgb.push(c.map(|v| (v * 255.0).round() as u8));
            yuv.push(yuv_of(c));
        }
        HeatRamp { rgb, yuv }
    }

    /// A ramp through evenly spaced `stops` (sRGB), straight lines between them.
    pub fn from_stops(stops: &[[f32; 3]]) -> HeatRamp {
        match stops {
            [] => HeatRamp::from_fn(|_| [0.0; 3]),
            [one] => HeatRamp::from_fn(|_| *one),
            _ => HeatRamp::from_fn(|t| {
                let x = t * (stops.len() - 1) as f32;
                let i = (x.floor() as usize).min(stops.len() - 2);
                let f = x - i as f32;
                let (a, b) = (stops[i], stops[i + 1]);
                [0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * f)
            }),
        }
    }

    /// The color of luma `l` as RGB (a legend).
    pub fn rgb(&self, l: u8) -> [u8; 3] {
        self.rgb[usize::from(l)]
    }

    /// The color of luma `l` as full-range (Y, Cb, Cr).
    pub fn yuv(&self, l: u8) -> [u8; 3] {
        self.yuv[usize::from(l)]
    }

    /// Whether the ramp's own luma never falls as the input luma rises (a hotter place never reads darker).
    pub fn is_monotone(&self) -> bool {
        self.yuv.windows(2).all(|w| w[1][0] >= w[0][0])
    }

    /// `n` colors from cold to hot (a legend bar).
    pub fn legend(&self, n: usize) -> Vec<[u8; 3]> {
        match n {
            0 => Vec::new(),
            1 => vec![self.rgb[255]],
            _ => (0..n)
                .map(|i| self.rgb[(i * 255 + (n - 1) / 2) / (n - 1)])
                .collect(),
        }
    }
}

/// False-color heat: each luma through the ramp (brighter reads hotter), and the hot spot at the frame's maximum. A
/// picture that is not a temperature picture wears it as a costume; a host labels it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeatLook {
    pub ramp: HeatRamp,
}

impl FeedLook for HeatLook {
    fn kind(&self) -> LookKind {
        LookKind::Heat
    }

    fn apply(
        &self,
        src: &Yuv<'_>,
        dst: &mut YuvMut<'_>,
        cols: Range<usize>,
        _at: Moment,
    ) -> LookMarks {
        let (x0, x1) = span(&cols, src.width);
        let (w, h) = (src.width, src.height);
        // the hottest block so far: (its mean luma x 4, its center doubled, its mean)
        let mut best: Option<(u32, usize, usize, u8)> = None;
        for by in 0..h.div_ceil(2) {
            let rows = [2 * by, (2 * by + 1).min(h - 1)];
            let rows = &rows[..if rows[0] == rows[1] { 1 } else { 2 }];
            for bx in x0 / 2..x1.div_ceil(2) {
                let xs = [2 * bx, (2 * bx + 1).min(w - 1)];
                let xs = &xs[..if xs[0] == xs[1] { 1 } else { 2 }];
                let mut sum = 0u32;
                for &ry in rows {
                    for &rx in xs {
                        let l = src.y[ry * src.y_stride + rx];
                        dst.y[ry * dst.y_stride + rx] = self.ramp.yuv[usize::from(l)][0];
                        sum += u32::from(l);
                    }
                }
                let n = (rows.len() * xs.len()) as u32;
                let mean = ((sum + n / 2) / n) as u8;
                let c = self.ramp.yuv[usize::from(mean)];
                let at = by * dst.uv_stride + bx * 2;
                dst.uv[at] = c[1];
                dst.uv[at + 1] = c[2];
                let score = sum * 4 / n;
                if best.is_none_or(|b| score > b.0) {
                    best = Some((
                        score,
                        xs[0] + xs[xs.len() - 1],
                        rows[0] + rows[rows.len() - 1],
                        mean,
                    ));
                }
            }
        }
        LookMarks {
            hot: best.map(|(_, x2, y2, level)| HotSpot {
                x: x2 as f32 / 2.0,
                y: y2 as f32 / 2.0,
                level,
            }),
        }
    }
}

/// Night vision: the luma lifted by a gain curve into a green phosphor, seeded grain over it and the corners dimmed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NightLook {
    /// How far the luma is lifted (1: not at all).
    pub gain: f32,
    /// The curve's power (under 1 lifts the shadows most).
    pub gamma: f32,
    /// Grain, as a share of full scale either way (0..1).
    pub grain: f32,
    /// How dark the corners go (0..1).
    pub vignette: f32,
    /// The phosphor's color (sRGB, 0..1).
    pub tint: [f32; 3],
}

impl Default for NightLook {
    fn default() -> Self {
        NightLook {
            gain: 1.6,
            gamma: 0.7,
            grain: 0.08,
            vignette: 0.55,
            tint: [0.35, 1.0, 0.45],
        }
    }
}

impl FeedLook for NightLook {
    fn kind(&self) -> LookKind {
        LookKind::Night
    }

    fn apply(
        &self,
        src: &Yuv<'_>,
        dst: &mut YuvMut<'_>,
        cols: Range<usize>,
        at: Moment,
    ) -> LookMarks {
        let (x0, x1) = span(&cols, src.width);
        let (w, h) = (src.width, src.height);
        let curve: Vec<f32> = (0..256u16)
            .map(|l| {
                ((f32::from(l) / 255.0).powf(self.gamma.max(0.01)) * self.gain).min(1.0) * 255.0
            })
            .collect();
        // the squared distance from the center along one side (0 at the middle, 1 at the edge)
        let edge = |i: usize, n: usize| {
            let u = (i as f32 + 0.5) / n as f32 * 2.0 - 1.0;
            u * u
        };
        let across: Vec<f32> = (x0..x1).map(|x| edge(x, w)).collect();
        let grain = self.grain * 255.0;
        let tint = yuv_of(self.tint);
        let salt = splitmix(at.seed ^ splitmix(at.number));
        for by in 0..h.div_ceil(2) {
            let rows = [2 * by, (2 * by + 1).min(h - 1)];
            for &ry in &rows[..if rows[0] == rows[1] { 1 } else { 2 }] {
                let down = edge(ry, h);
                for x in x0..x1 {
                    let l = src.y[ry * src.y_stride + x];
                    let v = 1.0 - self.vignette * 0.5 * (across[x - x0] + down);
                    let n = unit(splitmix(salt ^ (ry * w + x) as u64)) * grain;
                    dst.y[ry * dst.y_stride + x] =
                        ((curve[usize::from(l)] + n) * v).round().clamp(0.0, 255.0) as u8;
                }
            }
            for bx in x0 / 2..x1.div_ceil(2) {
                let (top, low) = (
                    2 * by * dst.y_stride,
                    (2 * by + 1).min(h - 1) * dst.y_stride,
                );
                let right = (2 * bx + 1).min(w - 1);
                let sum = [top + 2 * bx, top + right, low + 2 * bx, low + right]
                    .iter()
                    .map(|i| u32::from(dst.y[*i]))
                    .sum::<u32>();
                // the phosphor's color fades to gray in the dark, so black stays black
                let s = (sum as f32 / (4.0 * 255.0) * 1.6).min(1.0);
                let at = by * dst.uv_stride + bx * 2;
                dst.uv[at] = (128.0 + (f32::from(tint[1]) - 128.0) * s).round() as u8;
                dst.uv[at + 1] = (128.0 + (f32::from(tint[2]) - 128.0) * s).round() as u8;
            }
        }
        LookMarks::default()
    }
}

/// A monitor: dark lines across the picture and a slow bright bar rolling down it. The defaults are the CRT rule's
/// numbers: line darkening 0.28 and 200 lines (a broadcast feed's), the bar as bright as the CRT's glow (0.25) and a
/// roll five times the CRT band's 0.9 s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonitorLook {
    /// How dark a line's trough goes (0..1).
    pub line_dark: f32,
    /// Lines down the frame.
    pub lines: f32,
    /// The bar's height, a share of the frame's.
    pub bar_height: f32,
    /// How much the bar lifts the picture (0..1).
    pub bar_lift: f32,
    /// Seconds the bar takes to roll from above the top to below the bottom.
    pub roll_secs: f64,
}

impl Default for MonitorLook {
    fn default() -> Self {
        MonitorLook {
            line_dark: 0.28,
            lines: 200.0,
            bar_height: 0.14,
            bar_lift: 0.25,
            roll_secs: 4.5,
        }
    }
}

impl MonitorLook {
    /// The bar's center at `pts`, a share of the frame's height (it starts above the top and leaves below the bottom).
    pub fn bar_centre(&self, pts: f64) -> f32 {
        let roll = if self.roll_secs > 0.0 {
            self.roll_secs
        } else {
            1.0
        };
        let phase = (pts / roll).rem_euclid(1.0) as f32;
        -self.bar_height * 0.5 + phase * (1.0 + self.bar_height)
    }
}

impl FeedLook for MonitorLook {
    fn kind(&self) -> LookKind {
        LookKind::Monitor
    }

    fn apply(
        &self,
        src: &Yuv<'_>,
        dst: &mut YuvMut<'_>,
        cols: Range<usize>,
        at: Moment,
    ) -> LookMarks {
        let (x0, x1) = span(&cols, src.width);
        let h = src.height;
        let centre = self.bar_centre(at.pts);
        let half = (self.bar_height * 0.5).max(1.0e-3);
        for y in 0..h {
            let fy = (y as f32 + 0.5) / h as f32;
            let line = 1.0
                - self.line_dark * (0.5 + 0.5 * (std::f32::consts::TAU * fy * self.lines).cos());
            let d = (fy - centre) / half;
            let lift = if d.abs() < 1.0 {
                self.bar_lift * (1.0 - d * d).powi(2)
            } else {
                0.0
            };
            // past these every pixel is white already, so a setting off the scale cannot overflow the row's sum
            let mul = ((line * (1.0 + lift) * 256.0) as u32).min(65_536);
            let add = ((lift * 40.0) as u32).min(255);
            let (s, o) = (y * src.y_stride, y * dst.y_stride);
            for (out, l) in dst.y[o + x0..o + x1].iter_mut().zip(&src.y[s + x0..s + x1]) {
                *out = (((u32::from(*l) * mul) >> 8) + add).min(255) as u8;
            }
        }
        copy_chroma(src, dst, x0, x1);
        LookMarks::default()
    }
}

/// Edges only: where the luma's gradient (Sobel, |gx| + |gy|) reaches the threshold the pixel is drawn in ink, and
/// elsewhere the picture is kept dim.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeLook {
    /// The gradient an edge needs (0..2040).
    pub threshold: u16,
    /// The edges' color (sRGB, 0..1).
    pub ink: [f32; 3],
    /// How much of the picture shows between the edges (0..1).
    pub keep: f32,
}

impl Default for EdgeLook {
    fn default() -> Self {
        EdgeLook {
            threshold: 120,
            ink: [0.45, 0.95, 1.0],
            keep: 0.12,
        }
    }
}

impl FeedLook for EdgeLook {
    fn kind(&self) -> LookKind {
        LookKind::Edges
    }

    fn apply(
        &self,
        src: &Yuv<'_>,
        dst: &mut YuvMut<'_>,
        cols: Range<usize>,
        _at: Moment,
    ) -> LookMarks {
        let (x0, x1) = span(&cols, src.width);
        let (w, h) = (src.width, src.height);
        let ink = yuv_of(self.ink);
        let keep = (self.keep.clamp(0.0, 1.0) * 256.0) as u32;
        let threshold = i32::from(self.threshold);
        let span_w = x1 - x0;
        // which pixels of the block row's two rows are edges (the chroma of a block with one is the ink's)
        let mut hit = vec![false; 2 * span_w];
        let row = |r: usize| &src.y[r * src.y_stride..r * src.y_stride + w];
        for by in 0..h.div_ceil(2) {
            let rows = [2 * by, (2 * by + 1).min(h - 1)];
            for (k, &ry) in rows.iter().enumerate() {
                let (a, b, c) = (row(ry.saturating_sub(1)), row(ry), row((ry + 1).min(h - 1)));
                let o = ry * dst.y_stride;
                for x in x0..x1 {
                    let (xl, xr) = (x.saturating_sub(1), (x + 1).min(w - 1));
                    let p = |r: &[u8], i: usize| i32::from(r[i]);
                    let gx =
                        p(a, xr) + 2 * p(b, xr) + p(c, xr) - p(a, xl) - 2 * p(b, xl) - p(c, xl);
                    let gy = p(c, xl) + 2 * p(c, x) + p(c, xr) - p(a, xl) - 2 * p(a, x) - p(a, xr);
                    let edge = gx.abs() + gy.abs() >= threshold;
                    hit[k * span_w + x - x0] = edge;
                    dst.y[o + x] = if edge {
                        ink[0]
                    } else {
                        ((u32::from(b[x]) * keep) >> 8) as u8
                    };
                }
            }
            for bx in x0 / 2..x1.div_ceil(2) {
                let (lo, hi) = (2 * bx - x0, (2 * bx + 2).min(x1) - x0);
                let any = hit[lo..hi]
                    .iter()
                    .chain(&hit[span_w + lo..span_w + hi])
                    .any(|e| *e);
                let at = by * dst.uv_stride + bx * 2;
                (dst.uv[at], dst.uv[at + 1]) = if any { (ink[1], ink[2]) } else { (128, 128) };
            }
        }
        LookMarks::default()
    }
}

/// The four looks with their settings: what a feed's reader draws with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LookSet {
    pub heat: HeatLook,
    pub night: NightLook,
    pub monitor: MonitorLook,
    pub edges: EdgeLook,
}

impl LookSet {
    /// The look of `kind` (None for plain: the picture as it is).
    pub fn look(&self, kind: LookKind) -> Option<&dyn FeedLook> {
        match kind {
            LookKind::Plain => None,
            LookKind::Heat => Some(&self.heat),
            LookKind::Night => Some(&self.night),
            LookKind::Monitor => Some(&self.monitor),
            LookKind::Edges => Some(&self.edges),
        }
    }

    /// Draws `src` in `pick` into `dst` (a frame of `src`'s size): each look over its span, plain spans copied. Nothing
    /// is drawn when the sizes differ or a plane is shorter than its size and stride say.
    pub fn develop(
        &self,
        pick: LookPick,
        src: &Yuv<'_>,
        dst: &mut YuvMut<'_>,
        at: Moment,
    ) -> LookMarks {
        let mut marks = LookMarks::default();
        if !fits(src, dst) {
            return marks;
        }
        for (kind, cols) in pick.spans(src.width) {
            match self.look(kind) {
                None => {
                    let (x0, x1) = span(&cols, src.width);
                    for y in 0..src.height {
                        let (s, o) = (y * src.y_stride, y * dst.y_stride);
                        dst.y[o + x0..o + x1].copy_from_slice(&src.y[s + x0..s + x1]);
                    }
                    copy_chroma(src, dst, x0, x1);
                }
                Some(look) => {
                    let found = look.apply(src, dst, cols, at);
                    marks.hot = found.hot.or(marks.hot);
                }
            }
        }
        marks
    }
}

/// Whether both frames are of one size and hold every byte a look touches.
fn fits(src: &Yuv<'_>, dst: &YuvMut<'_>) -> bool {
    let (w, h) = (src.width, src.height);
    let holds = |plane: &[u8], stride: usize, wide: usize, rows: usize| {
        let last = rows.checked_sub(1).and_then(|r| r.checked_mul(stride));
        let end = last.and_then(|at| at.checked_add(wide));
        wide > 0 && stride >= wide && end.is_some_and(|end| plane.len() >= end)
    };
    let (cw, ch) = (w.div_ceil(2) * 2, h.div_ceil(2));
    (w, h) == (dst.width, dst.height)
        && holds(src.y, src.y_stride, w, h)
        && holds(dst.y, dst.y_stride, w, h)
        && holds(src.uv, src.uv_stride, cw, ch)
        && holds(dst.uv, dst.uv_stride, cw, ch)
}

/// A finished picture a look can read (an NV12 frame): an in-memory [`Nv12`], or (macOS) a pixel buffer. It may have
/// many holders, so it is never drawn into: a look draws into a [`BlankPlanes`], which has one.
pub trait Planes: Sized + Send + 'static {
    /// Where blank frames for a look's output come from (a pool of pixel buffers; nothing for [`Nv12`]).
    type Pool: Send + 'static;
    /// A frame still being drawn, which becomes one of these.
    type Blank: BlankPlanes<Frame = Self>;

    fn size(&self) -> (usize, usize);

    /// Lends the frame's planes to `f` (None: they could not be read).
    fn read<R>(&self, f: impl FnOnce(&Yuv<'_>) -> R) -> Option<R>;

    /// A frame of `width` x `height` to draw a look into, from `pool` (None: none could be had). What it holds is not
    /// defined: a pool hands old frames out again.
    fn blank(pool: &mut Self::Pool, width: usize, height: usize) -> Option<Self::Blank>;
}

/// A frame with one holder, to be drawn into and then finished. An implementor whose finished frames are shared must
/// not let one be made from a finished frame, nor be cloned.
pub trait BlankPlanes {
    /// What it is once drawn.
    type Frame;

    /// Lends the frame's planes to `f` to draw into (None: they could not be written).
    fn write<R>(&mut self, f: impl FnOnce(&mut YuvMut<'_>) -> R) -> Option<R>;

    /// The drawn frame, with no copy.
    fn done(self) -> Self::Frame;
}

impl Planes for Nv12 {
    type Pool = ();
    type Blank = Nv12;

    fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    fn read<R>(&self, f: impl FnOnce(&Yuv<'_>) -> R) -> Option<R> {
        Some(f(&self.view()))
    }

    fn blank(_: &mut (), width: usize, height: usize) -> Option<Nv12> {
        Some(Nv12::new(width, height))
    }
}

/// An [`Nv12`] owns its bytes, so it is its own blank frame.
impl BlankPlanes for Nv12 {
    type Frame = Nv12;

    fn write<R>(&mut self, f: impl FnOnce(&mut YuvMut<'_>) -> R) -> Option<R> {
        Some(f(&mut self.view_mut()))
    }

    fn done(self) -> Nv12 {
        self
    }
}

/// A decoded frame and its look: the picture as decoded, the looked one (None: plain, or the look could not be
/// drawn), the pick it was drawn in, what the look found and what it cost on the reader's thread.
#[derive(Clone, Debug)]
pub struct Developed<P> {
    pub plain: P,
    pub looked: Option<P>,
    pub pick: LookPick,
    pub marks: LookMarks,
    /// Milliseconds the look took (0 for plain).
    pub ms: f32,
}

impl<P> Developed<P> {
    /// The picture to show: the looked one, else the plain.
    pub fn shown(&self) -> &P {
        self.looked.as_ref().unwrap_or(&self.plain)
    }
}

/// A decoder whose frames come out in the look a [`LookSwitch`] names, drawn on the decoder's own thread (an
/// [`crate::video_feed::Ahead`]'s) into frames from `pool`. With plain picked a frame passes through untouched and
/// unread.
pub struct Looked<P: Planes> {
    inner: Box<dyn Decoder<Picture = P>>,
    looks: LookSet,
    switch: LookSwitch,
    seed: u64,
    pool: P::Pool,
}

impl<P: Planes> Looked<P> {
    pub fn new(
        inner: Box<dyn Decoder<Picture = P>>,
        looks: LookSet,
        switch: LookSwitch,
        seed: u64,
        pool: P::Pool,
    ) -> Looked<P> {
        Looked {
            inner,
            looks,
            switch,
            seed,
            pool,
        }
    }

    /// One frame in the switch's look now.
    pub fn develop(&mut self, frame: Timed<P>, fps: f32) -> Timed<Developed<P>> {
        let pick = self.switch.get();
        let Timed { pts, picture } = frame;
        let (w, h) = picture.size();
        // by its spans: a split too thin for a column of this frame is plain all over
        let plain = |(kind, _): &(LookKind, Range<usize>)| *kind == LookKind::Plain;
        if pick.is_plain() || pick.spans(w).iter().all(plain) {
            return Timed {
                pts,
                picture: Developed {
                    plain: picture,
                    looked: None,
                    pick,
                    marks: LookMarks::default(),
                    ms: 0.0,
                },
            };
        }
        let started = Instant::now();
        let at = Moment {
            pts,
            number: (pts * f64::from(fps)).round().max(0.0) as u64,
            seed: self.seed,
        };
        let mut marks = LookMarks::default();
        let looks = &self.looks;
        let looked = P::blank(&mut self.pool, w, h).and_then(|mut out| {
            marks = picture.read(|src| {
                out.write(|dst| fits(src, dst).then(|| looks.develop(pick, src, dst, at)))
            })???;
            Some(out.done())
        });
        Timed {
            pts,
            picture: Developed {
                plain: picture,
                looked,
                pick,
                marks,
                ms: started.elapsed().as_secs_f32() * 1000.0,
            },
        }
    }
}

impl<P: Planes> Decoder for Looked<P> {
    type Picture = Developed<P>;

    fn clip(&self) -> Footage {
        self.inner.clip()
    }

    fn next(&mut self) -> Option<Result<Timed<Developed<P>>, String>> {
        let fps = self.inner.clip().fps;
        Some(self.inner.next()?.map(|frame| self.develop(frame, fps)))
    }
}

/// `cols` clamped to a frame `width` wide, its ends rounded down to even columns (an odd frame's last column stays in).
fn span(cols: &Range<usize>, width: usize) -> (usize, usize) {
    let x0 = cols.start.min(width) & !1;
    let x1 = if cols.end >= width {
        width
    } else {
        cols.end & !1
    };
    (x0, x1.max(x0))
}

/// The chroma of luma columns `x0..x1` (`x0` even) copied as it is.
fn copy_chroma(src: &Yuv<'_>, dst: &mut YuvMut<'_>, x0: usize, x1: usize) {
    let (c0, c1) = (x0, x1.div_ceil(2) * 2);
    for cy in 0..src.height.div_ceil(2) {
        let (s, o) = (cy * src.uv_stride, cy * dst.uv_stride);
        dst.uv[o + c0..o + c1].copy_from_slice(&src.uv[s + c0..s + c1]);
    }
}

/// SplitMix64's mix: a seed and a place to 64 well-spread bits (the grain).
fn splitmix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// The top 24 bits of `h` as -1..1.
fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

#[cfg(test)]
#[path = "feed_looks_tests.rs"]
mod tests;

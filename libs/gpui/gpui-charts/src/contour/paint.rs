//! The contour's three looks, each a pure [`Chart`]: a [`StripView`] and two colors in, [`Figure`]s out.
//!
//! - [`Variant::Dots`]: an LED strip. Columns are slices of strip time; the pitch lights one LED per column, the level
//!   lights a Bayer-dithered halo around it (louder, thicker), an unvoiced sound a dithered floor. The dither's
//!   threshold is anchored to the column's strip time, so the grain moves with the voice and never crawls.
//! - [`Variant::Phosphor`]: a two-channel scope. The pitch is a beam whose older stretches fade on a phosphor's
//!   persistence and whose width follows the level; the level runs as a second, dimmer trace along the bottom; a
//!   dashed graticule at 100, 200 and 300 Hz and at whole strip seconds; the kit's CRT beam over it all.
//! - [`Variant::Ribbon`]: a band along the pitch in one colour (the caller's: a mood's, a theme's), as thick as the
//!   level, a light core along its middle, fading into the ground toward the left.
//!
//! What the samples carry is the caller's to say ([`Feed`]): with [`Feed::LevelOnly`] (a meter, no pitch tracker yet)
//! Dots draws the level alone as a mirrored envelope about the board's middle row, never a pitch it was not given; the
//! line looks draw no pitch line from a level-only feed.
//!
//! Calm by construction: nothing here changes with the level over the whole box. The level only moves geometry inside
//! the newest columns (a halo, a beam's width, the band's thickness) and the head marker, whose brightness is the
//! [`StripView::head`] envelope; the flash tests hold every look under WCAG's three flashes a second.

use gpui::Rgba;

use super::speech::{self, Board, ColumnOf, LevelForm};
use super::trace::{Placed, StripView};
use crate::chart::Chart;
use vulpine_gpui_components::look::Figure;
use vulpine_gpui_components::look::{crt_tuned, led, with_alpha, CrtTune, DotTune};
use vulpine_gpui_looks::dither::Pattern;
use vulpine_gpui_looks::paint::PaintMode;

/// Which look draws the contour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Variant {
    #[default]
    Dots,
    Phosphor,
    Ribbon,
}

impl Variant {
    pub const ALL: [Variant; 3] = [Variant::Dots, Variant::Phosphor, Variant::Ribbon];

    pub fn key(self) -> &'static str {
        match self {
            Variant::Dots => "dots",
            Variant::Phosphor => "phosphor",
            Variant::Ribbon => "ribbon",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Variant::Dots => "Dot matrix",
            Variant::Phosphor => "Phosphor",
            Variant::Ribbon => "Ribbon",
        }
    }

    /// The look in one line.
    pub fn blurb(self) -> &'static str {
        match self {
            Variant::Dots => "LEDs: pitch is the lit row, level a dithered halo",
            Variant::Phosphor => "A scope beam with persistence, level on a second trace",
            Variant::Ribbon => "A band in one colour, as thick as the level",
        }
    }

    /// The ink this look is drawn in by default (fox orange; phosphor green for the scope).
    pub fn default_ink(self) -> Rgba {
        match self {
            Variant::Dots | Variant::Ribbon => vulpine_gpui_components::theme::rgb(0xff7a3d),
            Variant::Phosphor => vulpine_gpui_components::theme::rgb(0x6dff9c),
        }
    }
}

/// What the samples carry: a pitch and a level, as a pitch tracker reports them, or the level alone, as a level meter
/// does. A level-only sample's missing pitch means "not measured", never "unvoiced", so Dots draws a level envelope
/// from it instead of an unvoiced floor, and no look draws a pitch it was not given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Feed {
    #[default]
    PitchAndLevel,
    LevelOnly,
}

/// One frame of the contour in a look, as a chart.
#[derive(Clone, Debug, PartialEq)]
pub struct ContourChart {
    pub frame: StripView,
    pub variant: Variant,
    pub ink: Rgba,
    pub ground: Rgba,
    /// What the samples carry.
    pub feed: Feed,
    /// The dot strip's LEDs (pitch, size, unlit alpha).
    pub dots: DotTune,
    /// How a level-only feed is drawn (its form, its board and how a column reads its levels).
    pub level: LevelLook,
}

/// A level-only dot strip's look ([`super::speech`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LevelLook {
    pub form: LevelForm,
    pub board: Board,
    pub columns: ColumnOf,
}

impl ContourChart {
    pub fn new(frame: StripView, variant: Variant, ink: Rgba, ground: Rgba) -> ContourChart {
        ContourChart {
            frame,
            variant,
            ink,
            ground,
            feed: Feed::PitchAndLevel,
            dots: DOTS,
            level: LevelLook::default(),
        }
    }

    /// A level-only feed's look.
    pub fn with_level(mut self, level: LevelLook) -> Self {
        self.level = level;
        self
    }

    pub fn with_feed(mut self, feed: Feed) -> Self {
        self.feed = feed;
        self
    }

    pub fn with_dots(mut self, dots: DotTune) -> Self {
        self.dots = dots;
        self
    }
}

impl Chart for ContourChart {
    /// The variant draws its own look; the kit's `look` is not applied over it.
    fn shapes(&self, _look: PaintMode, w: f32, h: f32) -> Vec<Figure> {
        if !(w >= 1.0 && h >= 1.0) {
            return Vec::new();
        }
        match self.variant {
            Variant::Dots => dots(self, w, h),
            Variant::Phosphor => phosphor(&self.frame, self.ink, w, h),
            Variant::Ribbon => ribbon(&self.frame, self.ink, self.ground, w, h),
        }
    }
}

/// `a` mixed toward `b` by `k` (0: `a`).
fn mix(a: Rgba, b: Rgba, k: f32) -> Rgba {
    let k = k.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * k,
        g: a.g + (b.g - a.g) * k,
        b: a.b + (b.b - a.b) * k,
        a: a.a + (b.a - a.a) * k,
    }
}

const WHITE: Rgba = Rgba {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 1.0,
};

/// Room kept right of the newest sample, px, so the head marker and its glow are not cut by the box.
const HEAD_ROOM: f32 = 8.0;

/// The x (px) of strip time `s` for the line looks: the strip ends [`HEAD_ROOM`] short of the box's right edge.
fn strip_x(frame: &StripView, s: f64, w: f32) -> f32 {
    let w = (w - HEAD_ROOM).max(1.0);
    frame.x(s, w).clamp(0.0, w)
}

/// The y (px) of `hz` in a box `h` tall with `pad` px kept clear above and below.
fn pitch_y(frame: &StripView, hz: f32, h: f32, pad: f32) -> f32 {
    let usable = (h - 2.0 * pad).max(1.0);
    pad + usable * (1.0 - frame.pitch_share(hz))
}

// ------------------------------------------------------------------------------------------------ dots

/// The dot strip's LED tune: the kit's dot matrix, a touch brighter unlit so the board reads as a board.
pub const DOTS: DotTune = DotTune {
    off: 0.11,
    ..DotTune::DEFAULT
};
/// The halo's alpha (of the ink) next to the lit row, and how many rows it reaches at full level.
const HALO_ALPHA: f32 = 0.42;
const HALO_ROWS: f32 = 4.0;
/// How much dimmer the halo is at its reach than next to the lit row (its depth).
const HALO_FALL: f32 = 0.35;
/// An unvoiced sound's floor: rows and alpha.
const FLOOR_ROWS: f32 = 3.0;
const FLOOR_ALPHA: f32 = 0.34;

/// One column of strip time: its loudest level, the sum and count of its levels (a level-only column reads their mean)
/// and its mean voiced pitch.
#[derive(Clone, Copy, Debug, Default)]
struct Column {
    level: f32,
    sum: f32,
    heard: u32,
    pitch_sum: f32,
    voiced: u32,
    newest: bool,
}

/// The dot strip's board in a box `w` by `h`: its columns and rows, and the top-left of its first LED cell (the board
/// centred in the box). `None` when fewer than two of either fit.
pub fn board_grid(tune: &DotTune, w: f32, h: f32) -> Option<(u32, u32, f32, f32)> {
    if tune.pitch.is_nan() || tune.pitch <= 0.0 {
        return None;
    }
    let cols = (w / tune.pitch).floor();
    let rows = (h / tune.pitch).floor();
    if !(cols >= 2.0 && rows >= 2.0) {
        return None;
    }
    let ox = (w - cols * tune.pitch) / 2.0;
    let oy = (h - rows * tune.pitch) / 2.0;
    Some((cols as u32, rows as u32, ox, oy))
}

/// One LED's light: its alpha (of the ink) and whether it carries the head's bloom.
fn dot_light(
    chart: &ContourChart,
    c: &Column,
    lit_row: Option<i64>,
    (r, rows): (i64, i64),
    threshold: f32,
    fade: f32,
) -> (f32, bool) {
    let off = chart.dots.off;
    if chart.feed == Feed::LevelOnly {
        // The level alone, drawn in the caller's form (super::speech): the column's mean (or the peak), the tip
        // dithered, and with a rule board no LED off the rule drawn unlit (alpha 0: not drawn at all).
        let look = chart.level;
        let level = match look.columns {
            ColumnOf::Mean if c.heard > 0 => c.sum / c.heard as f32,
            ColumnOf::Mean => 0.0,
            ColumnOf::Peak => c.level,
        };
        let (alpha, tip) = speech::light(look.form, level, (r, rows), threshold);
        if alpha > 0.0 {
            return ((alpha * fade).max(off), tip && c.newest);
        }
        return match look.board {
            Board::Full => (off, false),
            Board::Rule if speech::on_rule(look.form, r, rows) => (off, false),
            Board::Rule => (0.0, false),
        };
    }
    match lit_row {
        Some(row) if row == r => (fade, c.newest),
        Some(row) => {
            // The halo is fuller at mid levels (it read sparse): its density follows the level's square root and holds
            // near the lit row before it falls off (a cubic shoulder), so a voice at half level lights about half the
            // cells it reaches (0.52 on the board's rows, 0.38 with a square fall, 0.25 before).
            let d = (r - row).abs() as f32;
            let reach = 1.0 + HALO_ROWS * c.level;
            let k = d / (reach + 1.0);
            let density = c.level.max(0.0).sqrt() * (1.0 - k * k * k);
            if d <= reach && density > threshold {
                (HALO_ALPHA * (1.0 - HALO_FALL * k) * fade, false)
            } else {
                (off, false)
            }
        }
        None if c.level > 0.0 => {
            let density = c.level * (1.0 - r as f32 / FLOOR_ROWS).max(0.0);
            if density > threshold {
                (FLOOR_ALPHA * fade, false)
            } else {
                (off, false)
            }
        }
        None => (off, false),
    }
}

fn dots(chart: &ContourChart, w: f32, h: f32) -> Vec<Figure> {
    let (frame, ink, tune) = (&chart.frame, chart.ink, chart.dots);
    let Some((cols, rows, ox, oy)) = board_grid(&tune, w, h) else {
        return Vec::new();
    };
    let (cols, rows) = (cols as i64, rows as i64);
    // Columns are slices of strip time, anchored to the strip (column k holds s in k*dt .. (k+1)*dt), so the board
    // steps one column at a time and a column's grain is the same in every frame it is in.
    let dt = frame.tune.span / cols as f64;
    let last = (frame.end / dt).floor() as i64;
    let first = last - cols + 1;
    let mut columns = vec![Column::default(); cols as usize];
    for p in &frame.samples {
        let k = (p.s / dt).floor() as i64;
        if !(first..=last).contains(&k) {
            continue;
        }
        let c = &mut columns[(k - first) as usize];
        c.level = c.level.max(p.level);
        c.sum += p.level;
        c.heard += 1;
        if let Some(hz) = p.pitch_hz {
            c.pitch_sum += hz;
            c.voiced += 1;
        }
    }
    let newest = frame
        .latest()
        .map(|p| (p.s / dt).floor() as i64 - first)
        .filter(|i| (0..cols).contains(i));
    if let Some(i) = newest {
        columns[i as usize].newest = true;
    }
    let pattern = Pattern::Bayer8;
    let mut out = Vec::with_capacity((cols * rows) as usize + 4);
    for (j, c) in columns.iter().enumerate() {
        let k = first + j as i64;
        let gx = k.rem_euclid(1 << 16) as u32;
        let x = ox + (j as f32 + 0.5) * tune.pitch;
        // Older columns fade a little toward the left edge.
        let age = 1.0 - j as f32 / (cols - 1) as f32;
        let fade = 1.0 - 0.5 * age.powf(1.6);
        let lit_row = (chart.feed == Feed::PitchAndLevel && c.voiced > 0).then(|| {
            let hz = c.pitch_sum / c.voiced as f32;
            (frame.pitch_share(hz) * (rows - 1) as f32).round() as i64
        });
        for r in 0..rows {
            let y = oy + (rows - 1 - r) as f32 * tune.pitch + tune.pitch / 2.0;
            // A level-only envelope is mirrored about the middle, its grain too: a row and its mirror share a threshold.
            let grain_row =
                if chart.feed == Feed::LevelOnly && chart.level.form == LevelForm::Mirrored {
                    r.min(rows - 1 - r)
                } else {
                    r
                };
            let threshold = pattern.threshold(gx, grain_row as u32);
            let (alpha, bloom) = dot_light(chart, c, lit_row, (r, rows), threshold, fade);
            if bloom {
                // The head: its bloom follows the head envelope, its core stays full.
                out.push(Figure::Dot {
                    x,
                    y,
                    r: tune.radius * tune.bloom.0,
                    color: with_alpha(ink, ink.a * tune.bloom.1 * (0.4 + 1.6 * frame.head)),
                });
            }
            if alpha <= 0.0 {
                // A rule board draws no LED off its rule while it is dark.
                continue;
            }
            led(&tune, (x, y), ink, alpha.max(tune.off), false, &mut out);
        }
    }
    out
}

// ------------------------------------------------------------------------------------------------ phosphor

/// How long a phosphor stretch takes to fall to 1/e (s of strip time), and the dimmest it falls to.
const PERSIST: f64 = 1.3;
const PERSIST_FLOOR: f32 = 0.1;
/// Samples per beam stretch (each stretch is one line at one brightness).
const STRETCH: usize = 5;

fn persistence(frame: &StripView, s: f64) -> f32 {
    ((-(frame.end - s).max(0.0) / PERSIST).exp() as f32).max(PERSIST_FLOOR)
}

fn phosphor(frame: &StripView, ink: Rgba, w: f32, h: f32) -> Vec<Figure> {
    let mut shapes = Vec::new();
    let pad = 6.0;
    // The level channel takes the bottom fifth; the pitch the rest.
    let level_h = (h * 0.2).max(6.0);
    let pitch_h = h - level_h;
    let grid = with_alpha(ink, 0.16);
    for hz in [100.0, 200.0, 300.0] {
        let y = pitch_y(frame, hz, pitch_h, pad);
        shapes.push(Figure::Line {
            points: vec![(0.0, y), (w, y)],
            width: 1.0,
            color: grid,
            dashed: true,
        });
    }
    // A tick at every whole strip second: it moves with the voice.
    let mut s = frame.end.floor();
    while s > frame.end - frame.tune.span {
        let x = frame.x(s, w - HEAD_ROOM);
        if x > 0.5 && x < w - 0.5 {
            shapes.push(Figure::Line {
                points: vec![(x, 0.0), (x, h)],
                width: 1.0,
                color: with_alpha(ink, 0.1),
                dashed: true,
            });
        }
        s -= 1.0;
    }
    let base = h - 3.0;
    let to_level_y = |level: f32| base - (level_h - 6.0).max(1.0) * level.clamp(0.0, 1.0);
    // The level: one dim line per stretch, dropping to the base across a gap.
    let mut level_pts: Vec<(f32, f32, f64)> = Vec::new();
    let mut prev: Option<&Placed> = None;
    for p in &frame.samples {
        let x = strip_x(frame, p.s, w);
        if let Some(q) = prev
            && p.s - q.s > frame.tune.voice_gap
        {
            level_pts.push((strip_x(frame, q.s, w), base, q.s));
            level_pts.push((x, base, p.s));
        }
        level_pts.push((x, to_level_y(p.level), p.s));
        prev = Some(p);
    }
    for chunk in level_pts.windows(2).collect::<Vec<_>>().chunks(STRETCH) {
        let mut points: Vec<(f32, f32)> = chunk.iter().map(|w| (w[0].0, w[0].1)).collect();
        if let Some(last) = chunk.last() {
            points.push((last[1].0, last[1].1));
        }
        let s_end = chunk.last().map_or(frame.end, |w| w[1].2);
        shapes.push(Figure::Line {
            points,
            width: 1.0,
            color: with_alpha(ink, ink.a * 0.55 * persistence(frame, s_end)),
            dashed: false,
        });
    }
    // The pitch: stretches of the voiced runs, each as bright as its persistence, as wide as its level.
    for run in frame.runs() {
        let points: Vec<(f32, f32, f64, f32)> = run
            .iter()
            .filter_map(|p| {
                let hz = p.pitch_hz?;
                Some((
                    strip_x(frame, p.s, w),
                    pitch_y(frame, hz, pitch_h, pad),
                    p.s,
                    p.level,
                ))
            })
            .collect();
        if points.len() == 1 {
            let (x, y, s, _) = points[0];
            shapes.push(Figure::Dot {
                x,
                y,
                r: 1.2,
                color: with_alpha(ink, ink.a * persistence(frame, s)),
            });
            continue;
        }
        let mut i = 0;
        while i + 1 < points.len() {
            let j = (i + STRETCH).min(points.len() - 1);
            let stretch = &points[i..=j];
            let level = stretch.iter().map(|p| p.3).sum::<f32>() / stretch.len() as f32;
            shapes.push(Figure::Line {
                points: stretch.iter().map(|p| (p.0, p.1)).collect(),
                width: 1.1 + 1.5 * level.clamp(0.0, 1.0),
                color: with_alpha(
                    ink,
                    ink.a * persistence(frame, stretch[stretch.len() - 1].2),
                ),
                dashed: false,
            });
            i = j;
        }
    }
    // The beam's spot at the newest voiced sample.
    if let Some((p, hz)) = frame.latest().and_then(|p| p.pitch_hz.map(|hz| (p, hz))) {
        shapes.push(Figure::Dot {
            x: strip_x(frame, p.s, w),
            y: pitch_y(frame, hz, pitch_h, pad),
            r: 1.6 + 1.2 * frame.head,
            color: with_alpha(mix(ink, WHITE, 0.35), 0.35 + 0.65 * frame.head),
        });
    }
    // The phosphor raster on the empty glass, drawn here rather than by the CRT pass (which lays it only once a beam is
    // lit, so the glass would pop on with the first word).
    let tune = CrtTune {
        raster: 0.0,
        ..CrtTune::DEFAULT
    };
    let mut out = Vec::with_capacity(shapes.len() * 4 + (h / tune.pitch) as usize);
    let mut k = 0.0;
    while (k + 0.5) * tune.pitch < h {
        out.push(Figure::Rect {
            x: 0.0,
            y: (k + 0.5) * tune.pitch - 0.25,
            w,
            h: 0.5,
            color: with_alpha(ink, CrtTune::DEFAULT.raster),
            radius: 0.0,
        });
        k += 1.0;
    }
    // Every glow under every core: a stretch's halo painted over the stretch before it notches the beam.
    let mut cores = Vec::with_capacity(shapes.len());
    for shape in shapes {
        let mut beam = crt_tuned(&tune, vec![shape], w, h);
        if let Some(core) = beam.pop() {
            cores.push(core);
        }
        out.extend(beam);
    }
    out.extend(cores);
    out
}

// ------------------------------------------------------------------------------------------------ ribbon

/// The band's half thickness at no level and at full level, px.
const BAND: (f32, f32) = (1.4, 11.0);
/// How much of the box's width fades into the ground on the left, and how many strips draw the fade.
const FOG_SHARE: f32 = 0.42;
const FOG_STRIPS: usize = 14;

fn ribbon(frame: &StripView, ink: Rgba, ground: Rgba, w: f32, h: f32) -> Vec<Figure> {
    let mut out = Vec::new();
    let pad = BAND.1 + 2.0;
    let core = mix(ink, WHITE, 0.45);
    for run in frame.runs() {
        // The level smoothed over seven samples (70 ms), so the edge has no saw.
        let pts: Vec<(f32, f32, f32)> = run
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let hz = p.pitch_hz?;
                let lo = i.saturating_sub(3);
                let hi = (i + 3).min(run.len() - 1);
                let level =
                    run[lo..=hi].iter().map(|q| q.level).sum::<f32>() / (hi - lo + 1) as f32;
                Some((
                    strip_x(frame, p.s, w),
                    pitch_y(frame, hz, h, pad),
                    BAND.0 + (BAND.1 - BAND.0) * level.clamp(0.0, 1.0),
                ))
            })
            .collect();
        if pts.len() < 2 {
            if let Some(&(x, y, r)) = pts.first() {
                out.push(Figure::Dot {
                    x,
                    y,
                    r: r.min(BAND.1),
                    color: with_alpha(ink, ink.a * 0.85),
                });
            }
            continue;
        }
        let band = |k: f32| -> Vec<(f32, f32)> {
            let upper = pts.iter().map(|(x, y, r)| (*x, y - r * k));
            let lower = pts.iter().rev().map(|(x, y, r)| (*x, y + r * k));
            upper.chain(lower).collect()
        };
        out.push(Figure::Area {
            points: band(1.0),
            color: with_alpha(ink, ink.a * 0.82),
        });
        out.push(Figure::Area {
            points: band(0.3),
            color: with_alpha(core, 0.9),
        });
    }
    // The head: a dot at the newest voiced point, as big and bright as the envelope.
    if let Some((p, hz)) = frame.latest().and_then(|p| p.pitch_hz.map(|hz| (p, hz))) {
        let x = strip_x(frame, p.s, w);
        let y = pitch_y(frame, hz, h, pad);
        out.push(Figure::Dot {
            x,
            y,
            r: 2.0 + 3.0 * frame.head,
            color: with_alpha(core, 0.3 + 0.6 * frame.head),
        });
    }
    // The fade into the ground on the left: strips of the ground colour, densest at the edge.
    let fog_w = w * FOG_SHARE;
    let strip = fog_w / FOG_STRIPS as f32;
    for i in 0..FOG_STRIPS {
        let t = 1.0 - (i as f32 + 0.5) / FOG_STRIPS as f32;
        out.push(Figure::Rect {
            x: i as f32 * strip,
            y: 0.0,
            w: strip + 0.5,
            h,
            color: with_alpha(ground, 0.92 * t * t),
            radius: 0.0,
        });
    }
    out
}

//! Ours: what a thinking orb is drawn AS. The ported engine writes grey geometry; this is the layer over it: the looks
//! ([`Stipple`]), the marks a look leaves ([`Marks`]: discs, each with its depth ink and its heat), and the palette
//! that colours them ([`DepthColors`]: far, body, near and one hot accent, mixed in OkLab). A host paints them through
//! [`InkPainter`]; a colour may run past 0..1 (a Display P3 accent in extended sRGB), and a host on an 8-bit surface
//! clamps it.

use super::{Line, Linework, Substrate, MAX_SIZE, MIN_SIZE, SKIP_ALPHA};

/// How a thinking orb is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stipple {
    /// The ported orbs as upstream draws them: loose grey dots, a cut between states, no answer to the turn.
    Classic,
    /// Loose dots in the palette, with the turn's signals and the eased hand-offs.
    Loose,
    /// A dot-matrix panel: every dot sits on a fixed lattice and only grows, shrinks and fades in place, with a
    /// phosphor's afterglow. No dot ever moves, so nothing shimmers at any size.
    Matrix,
}

impl Stipple {
    pub const ALL: [Stipple; 3] = [Stipple::Matrix, Stipple::Loose, Stipple::Classic];

    /// The word a settings file holds.
    pub fn id(self) -> &'static str {
        match self {
            Stipple::Classic => "classic",
            Stipple::Loose => "loose",
            Stipple::Matrix => "matrix",
        }
    }

    /// The name a picker shows.
    pub fn name(self) -> &'static str {
        match self {
            Stipple::Classic => "Plain",
            Stipple::Loose => "Loose dots",
            Stipple::Matrix => "Dot matrix",
        }
    }

    pub fn from_id(id: &str) -> Option<Stipple> {
        Stipple::ALL.into_iter().find(|l| l.id() == id)
    }
}

/// One mark of a drawn orb, in logical pixels from the orb's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    /// The depth ink: 0 is nearest, 1 farthest (the engine's `white`).
    pub white: f32,
    /// How much of the state's live part this mark is (0..=1): the palette's accent.
    pub heat: f32,
    pub a: f32,
}

/// What a look left of one frame: edges first, then the marks in draw order. Reused across frames.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    pub marks: Vec<Mark>,
    pub lines: Vec<Line>,
}

impl Marks {
    pub fn clear(&mut self) {
        self.marks.clear();
        self.lines.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.marks.is_empty() && self.lines.is_empty()
    }
}

/// A frame's dots as loose discs (the classic and the loose looks).
pub(crate) fn plain(frame: &Linework, out: &mut Marks) {
    out.clear();
    out.lines.extend_from_slice(&frame.lines);
    out.marks.extend(frame.dots.iter().map(|d| Mark {
        x: d.x,
        y: d.y,
        r: d.r,
        white: d.white,
        heat: d.heat,
        a: d.a,
    }));
}

/// The colours an orb is drawn in on one ground, each straight sRGB-encoded (a channel may pass 0..1: a P3 twin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DepthColors {
    /// The far side of the orb.
    pub far: [f32; 3],
    /// Its middle.
    pub body: [f32; 3],
    /// The side nearest the eye.
    pub near: [f32; 3],
    /// The live part: what is working, sweeping, arriving.
    pub accent: [f32; 3],
}

impl DepthColors {
    /// A palette grown from one tint: the far side sinks toward the ground, the near side lifts off it.
    pub fn from_tint(tint: [f32; 3], accent: [f32; 3], substrate: Substrate) -> DepthColors {
        let [l, a, b] = to_lab(tint);
        let (far, near) = match substrate {
            Substrate::Dark => (
                [l * 0.5, a * 0.8, b * 0.8],
                [l + (1.0 - l) * 0.55, a * 0.55, b * 0.55],
            ),
            Substrate::Light => (
                [l + (1.0 - l) * 0.6, a * 0.5, b * 0.5],
                [l * 0.55, a * 0.9, b * 0.9],
            ),
        };
        DepthColors {
            far: from_lab(far),
            body: tint,
            near: from_lab(near),
            accent,
        }
    }

    /// Upstream's monochrome: black to white, mirrored on a light ground.
    pub fn grey(substrate: Substrate) -> DepthColors {
        let (far, near) = match substrate {
            Substrate::Dark => (0.0, 1.0),
            Substrate::Light => (1.0, 0.0),
        };
        DepthColors {
            far: [far; 3],
            body: [0.5; 3],
            near: [near; 3],
            accent: [near; 3],
        }
    }

    /// The colour of a mark at depth ink `white` and `heat`.
    pub fn color(&self, white: f32, heat: f32) -> [f32; 3] {
        Ramp::of(self).color(white, heat)
    }
}

/// A palette in OkLab, made once a paint.
struct Ramp {
    far: [f32; 3],
    body: [f32; 3],
    near: [f32; 3],
    accent: [f32; 3],
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

impl Ramp {
    fn of(p: &DepthColors) -> Ramp {
        Ramp {
            far: to_lab(p.far),
            body: to_lab(p.body),
            near: to_lab(p.near),
            accent: to_lab(p.accent),
        }
    }

    fn color(&self, white: f32, heat: f32) -> [f32; 3] {
        let white = if white.is_finite() { white } else { 1.0 };
        let depth = 1.0 - white.clamp(0.0, 1.0);
        let lab = if depth < 0.5 {
            mix(self.far, self.body, depth * 2.0)
        } else {
            mix(self.body, self.near, depth * 2.0 - 1.0)
        };
        let heat = if heat.is_finite() {
            heat.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if heat <= 0.0 {
            return from_lab(lab);
        }
        // the accent takes the mark over smoothly, and a near mark's accent is a touch lighter than a far one's
        let h = heat * heat * (3.0 - 2.0 * heat);
        let mut hot = self.accent;
        hot[0] *= 0.86 + 0.14 * depth;
        from_lab(mix(lab, hot, h))
    }
}

fn lin(c: f32) -> f32 {
    let a = c.abs();
    let l = if a <= 0.040_45 {
        a / 12.92
    } else {
        ((a + 0.055) / 1.055).powf(2.4)
    };
    l.copysign(c)
}

fn enc(l: f32) -> f32 {
    let a = l.abs();
    let c = if a <= 0.003_130_8 {
        a * 12.92
    } else {
        1.055 * a.powf(1.0 / 2.4) - 0.055
    };
    c.copysign(l)
}

/// sRGB-encoded (extended) to OkLab (Björn Ottosson's matrices).
#[allow(clippy::excessive_precision)]
fn to_lab(rgb: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(lin);
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    ]
}

#[allow(clippy::excessive_precision)]
fn from_lab([l, a, b]: [f32; 3]) -> [f32; 3] {
    let l_ = (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m_ = (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s_ = (l - 0.089_484_177_5 * a - 1.291_485_548_0 * b).powi(3);
    [
        4.076_741_662_1 * l_ - 3.307_711_591_3 * m_ + 0.230_969_929_2 * s_,
        -1.268_438_004_6 * l_ + 2.609_757_401_1 * m_ - 0.341_319_396_5 * s_,
        -0.004_196_086_3 * l_ - 0.703_418_614_7 * m_ + 1.707_614_701_0 * s_,
    ]
    .map(enc)
}

/// What marks are drawn through: a GPUI host's `paint_quad` and `paint_path` inside one `paint_layer`, or
/// [`super::raster::Canvas`]. Coordinates are logical pixels from the orb's top-left; `rgba` is straight.
pub trait InkPainter {
    fn disc(&mut self, x: f32, y: f32, r: f32, rgba: [f32; 4]);
    fn stroke(&mut self, line: &Line, rgba: [f32; 4]);
}

/// The one painter of marks: edges first, then the marks in their order, each in the palette's colour for its depth
/// and heat. Marks under 0.02 alpha are skipped.
pub fn paint_marks(marks: &Marks, palette: &DepthColors, painter: &mut impl InkPainter) {
    let ramp = Ramp::of(palette);
    for l in &marks.lines {
        if l.a >= SKIP_ALPHA {
            let [r, g, b] = ramp.color(l.white, 0.0);
            painter.stroke(l, [r, g, b, l.a.clamp(0.0, 1.0)]);
        }
    }
    for m in &marks.marks {
        if m.a >= SKIP_ALPHA {
            let [r, g, b] = ramp.color(m.white, m.heat);
            painter.disc(m.x, m.y, m.r, [r, g, b, m.a.clamp(0.0, 1.0)]);
        }
    }
}

/// How an orb is drawn in a box of any side: the size the orb itself is made at (a [`super::ThinkingOrb`]'s, never
/// past the engine's bounds) and how much larger its marks are drawn to fill the box. Up to [`MAX_SIZE`] an orb is
/// its own size and the zoom is 1; a larger box (a hero orb, a wall display) gets the largest orb drawn enlarged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrawScale {
    /// The side to make the orb at, logical pixels.
    pub size: f32,
    /// How much larger than `size` its marks are drawn.
    pub zoom: f32,
}

impl DrawScale {
    /// The scale for a box `side` logical pixels wide.
    pub fn for_side(side: f32) -> DrawScale {
        let side = if side.is_finite() { side } else { MIN_SIZE };
        let size = side.clamp(MIN_SIZE, MAX_SIZE);
        DrawScale {
            size,
            zoom: (side / size).max(1.0),
        }
    }

    /// The device pixels to one of the orb's logical pixels on a surface of `scale` (what
    /// [`super::ThinkingOrb::tick`] takes): the enlargement counts, so the sub-pixel floor and the lattice are kept
    /// at the size the marks land on.
    pub fn pixels(self, scale: f32) -> f32 {
        scale * self.zoom
    }
}

/// A painter that draws every mark `zoom` times larger about the orb's top-left corner: wrap a host's painter in it
/// to draw an orb past its own size ([`DrawScale`]).
pub struct Zoomed<'a, P: InkPainter> {
    pub painter: &'a mut P,
    pub zoom: f32,
}

impl<P: InkPainter> InkPainter for Zoomed<'_, P> {
    fn disc(&mut self, x: f32, y: f32, r: f32, rgba: [f32; 4]) {
        let z = self.zoom;
        self.painter.disc(x * z, y * z, r * z, rgba);
    }

    fn stroke(&mut self, line: &Line, rgba: [f32; 4]) {
        let z = self.zoom;
        let line = Line {
            x1: line.x1 * z,
            y1: line.y1 * z,
            x2: line.x2 * z,
            y2: line.y2 * z,
            w: line.w * z,
            ..*line
        };
        self.painter.stroke(&line, rgba);
    }
}

/// [`paint_marks`] with every mark drawn `zoom` times larger ([`Zoomed`]); a zoom of 1, or a number that is none,
/// is [`paint_marks`] exactly.
pub fn paint_marks_zoomed(
    marks: &Marks,
    palette: &DepthColors,
    zoom: f32,
    painter: &mut impl InkPainter,
) {
    if !zoom.is_finite() || zoom <= 0.0 || zoom == 1.0 {
        return paint_marks(marks, palette, painter);
    }
    paint_marks(marks, palette, &mut Zoomed { painter, zoom });
}

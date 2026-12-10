//! The lit pictures, as plain data: what a card block hands the glamour program to draw in place of a flat bar. No GPU
//! and no toolkit here: a [`Picture`] is numbers and colors, [`Picture::pack`] and [`uniform_floats`] lay it out for
//! the program ([`super::shine`]), and [`Picture::between`] slides one body to another of its shape.
//!
//! - [`Picture::Ribbon`]: the parts of a whole as lit segments on one line, the rest hatched (a breakdown).
//! - [`Picture::Rail`]: steps in order, each done, active, pending or quiet (a progress).
//! - [`Picture::Comet`]: one value's move from where it was to where it is, a trail between (a comparison's row).
//! - [`Picture::Gauge`]: a share of a whole as a lit fill with a glowing head (a meter).
//!
//! The next kinds below the forecast bar:
//!
//! - [`Picture::Beacons`]: a row of lamps over a horizon, one per item in its state's tone, the ones in trouble ringed
//!   (a status block's fleet at a glance).
//! - [`Picture::Node`]: one event's lamp on a vertical rail that glows where it has passed (a timeline's row).
//! - [`Picture::Beam`]: the NOW line as a lit beam a comet draws across the rail (a timeline's now).
//! - [`Picture::Share`]: a slim lit share bar under a row's words; it carries the row's own number so the word beside
//!   it counts while the bar moves (a list's row).
//!
//! Every length the program draws is in points; every position along a picture is a fraction of its width, so a row
//! of words beside it lines up. A picture's words are never in it.
//!
//! A picture is light over nothing, not a painted box. Its texture is [`Picture::bleed`] points bigger on every side
//! than its layout box, so its light runs past the box and dies by its own falloff; and a step that changes its look in
//! a move keeps the look it is leaving ([`Was`]) so the program fades one into the other instead of flipping at the
//! move's half.

/// A color as display bytes, 0..1 (`[r, g, b, 1]`).
pub type Rgb = [f32; 4];

/// A color from `0xRRGGBB`.
pub fn rgb(hex: u32) -> Rgb {
    let channel = |shift: u32| ((hex >> shift) & 0xff) as f32 / 255.0;
    [channel(16), channel(8), channel(0), 1.0]
}

/// The most parts a ribbon draws and the most steps a rail does.
pub const MAX_PARTS: usize = 12;
/// The most lamps a row of beacons draws (a status block's grid).
pub const MAX_LIGHTS: usize = 24;
/// Floats in the uniform block (nine vec4s).
pub const UNIFORM_FLOATS: usize = 36;

/// One part of a ribbon: its share of the picture's width (0..=1) and its color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub share: f32,
    pub tone: Rgb,
}

/// How a rail's step is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepLook {
    /// Not counted: a flat tile in the track's color.
    Quiet,
    /// To come: an outline.
    Pending,
    /// Running: hatched and glowing in its tone.
    Active,
    /// Settled (done, failed, warned): a lit tile in its tone.
    Lit,
    /// Settled in trouble (failed, warned): lit and ringed, a lamp that calls the eye.
    Alarm,
}

impl StepLook {
    fn code(self) -> f32 {
        match self {
            StepLook::Quiet => 0.0,
            StepLook::Pending => 1.0,
            StepLook::Active => 2.0,
            StepLook::Lit => 3.0,
            StepLook::Alarm => 4.0,
        }
    }
}

/// What a step is leaving while its picture moves: the look and tone it had, and how far the move has run (0..=1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Was {
    pub look: StepLook,
    pub tone: Rgb,
    pub t: f32,
}

/// One step of a rail.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub look: StepLook,
    pub tone: Rgb,
    /// In a move that changes the step, what it is leaving (`None`: at rest, or unchanged by the move).
    pub was: Option<Was>,
}

impl Step {
    /// A step at rest.
    pub fn new(look: StepLook, tone: Rgb) -> Step {
        Step {
            look,
            tone,
            was: None,
        }
    }

    /// The step's eight floats for the program: its look and tone, then the look (-1: none) and tone it is leaving.
    fn pack(&self) -> [f32; 8] {
        let [r, g, b, _] = self.tone;
        let (was, [wr, wg, wb, _]) = self
            .was
            .map_or((-1.0, self.tone), |was| (was.look.code(), was.tone));
        [self.look.code(), r, g, b, was, wr, wg, wb]
    }
}

/// A lit picture's body.
#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    /// The parts in order (at most [`MAX_PARTS`]), then the rest of a larger whole (its share, hatched).
    Ribbon { parts: Vec<Part>, rest: Option<f32> },
    /// The steps in order (at most [`MAX_PARTS`]).
    Rail { steps: Vec<Step> },
    /// A value that moved from `from` to `to` (each 0..=1 along the track), in `tone`.
    Comet { from: f32, to: f32, tone: Rgb },
    /// `value` (0..=1) of a whole, in `tone`.
    Gauge { value: f32, tone: Rgb },
    /// A lamp per item in order (at most [`MAX_LIGHTS`]), each by its look and tone.
    Beacons { lights: Vec<Step> },
    /// One event's lamp on a vertical rail; `above` and `below`: the rail runs in from the event before and on to the
    /// next. A lit or alarm lamp's rail glows (the time has passed it).
    Node {
        step: Step,
        above: bool,
        below: bool,
    },
    /// The NOW line across the picture in `tone`, from the rail at its left.
    Beam { tone: Rgb },
    /// `value` (0..=1) of a whole as a slim lit bar in `tone`; `figure`, the row's own number (never drawn), moves with
    /// it so a word beside it can count.
    Share {
        value: f32,
        tone: Rgb,
        figure: Option<f32>,
    },
}

/// A slid figure: both ends' numbers mixed, else the new one.
fn lerp_figure(a: Option<f32>, b: Option<f32>, t: f32) -> Option<f32> {
    match (a, b) {
        (Some(a), Some(b)) => Some(lerp(a, b, t)),
        (_, b) => b,
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
        1.0,
    ]
}

fn unit(v: f32) -> bool {
    v.is_finite() && (0.0..=1.0).contains(&v)
}

/// Steps slid `t` of the way: a step the move changes is the new one, carrying what it leaves ([`Was`]) for the program
/// to fade from; one it does not change is itself. (Before a look flipped at the move's half and the tones were mixed
/// in place: a pop, and red to green through olive.)
fn steps_between(a: &[Step], b: &[Step], t: f32) -> Vec<Step> {
    a.iter()
        .zip(b)
        .map(|(a, b)| {
            let same = a.look == b.look && a.tone == b.tone;
            Step {
                look: b.look,
                tone: b.tone,
                was: (!same).then_some(Was {
                    look: a.look,
                    tone: a.tone,
                    t,
                }),
            }
        })
        .collect()
}

/// How far the move that changes `steps` has run (1: none of them is in one).
fn steps_fade(steps: &[Step]) -> f32 {
    steps
        .iter()
        .find_map(|s| s.was.map(|was| was.t))
        .unwrap_or(1.0)
}

impl Picture {
    /// The picture's kind in a word.
    pub fn kind(&self) -> &'static str {
        match self {
            Picture::Ribbon { .. } => "ribbon",
            Picture::Rail { .. } => "rail",
            Picture::Comet { .. } => "comet",
            Picture::Gauge { .. } => "gauge",
            Picture::Beacons { .. } => "beacons",
            Picture::Node { .. } => "node",
            Picture::Beam { .. } => "beam",
            Picture::Share { .. } => "share",
        }
    }

    /// The picture's height, points: its mark, the floor that mirrors it, its ruler and the room its light spills into.
    pub fn height(&self) -> f32 {
        match self {
            Picture::Ribbon { .. } => 44.0,
            Picture::Rail { .. } => 32.0,
            Picture::Comet { .. } => 28.0,
            Picture::Gauge { .. } => 24.0,
            Picture::Beacons { .. } => 40.0,
            Picture::Node { .. } => 28.0,
            Picture::Beam { .. } => 18.0,
            Picture::Share { .. } => 12.0,
        }
    }

    /// The room the picture's light needs around its layout box, points on every side: the host draws the picture's
    /// texture that much bigger than the box ([`super::stage`]), and the program lets the light die inside it. Sized to
    /// each picture's farthest light (a comet's halo, a beacon's breath ring, a rail's running step).
    pub fn bleed(&self) -> f32 {
        match self {
            Picture::Ribbon { .. } => 14.0,
            Picture::Rail { .. } | Picture::Comet { .. } | Picture::Node { .. } => 16.0,
            Picture::Gauge { .. } | Picture::Beam { .. } => 12.0,
            Picture::Beacons { .. } => 18.0,
            Picture::Share { .. } => 10.0,
        }
    }

    fn mode(&self) -> f32 {
        match self {
            Picture::Ribbon { .. } => 0.0,
            Picture::Rail { .. } => 1.0,
            Picture::Comet { .. } => 2.0,
            Picture::Gauge { .. } => 3.0,
            Picture::Beacons { .. } => 4.0,
            Picture::Node { .. } => 5.0,
            Picture::Beam { .. } => 6.0,
            Picture::Share { .. } => 7.0,
        }
    }

    /// Why the program cannot draw the body, if it cannot.
    pub fn check(&self) -> Result<(), String> {
        match self {
            Picture::Ribbon { parts, rest } => {
                if parts.is_empty() || parts.len() > MAX_PARTS {
                    return Err(format!(
                        "a ribbon of {} parts (1..={MAX_PARTS})",
                        parts.len()
                    ));
                }
                let total: f32 = parts.iter().map(|p| p.share).sum::<f32>() + rest.unwrap_or(0.0);
                if !parts.iter().all(|p| unit(p.share))
                    || !rest.is_none_or(unit)
                    || !(total.is_finite() && total <= 1.001)
                {
                    return Err(format!("a ribbon whose shares come to {total}"));
                }
                Ok(())
            }
            Picture::Rail { steps } if steps.is_empty() || steps.len() > MAX_PARTS => {
                Err(format!("a rail of {} steps (1..={MAX_PARTS})", steps.len()))
            }
            Picture::Rail { .. } => Ok(()),
            Picture::Comet { from, to, .. } if !(unit(*from) && unit(*to)) => {
                Err(format!("a comet from {from} to {to} (each 0..=1)"))
            }
            Picture::Comet { .. } => Ok(()),
            Picture::Gauge { value, .. } if !unit(*value) => {
                Err(format!("a gauge at {value} (0..=1)"))
            }
            Picture::Gauge { .. } => Ok(()),
            Picture::Beacons { lights } if lights.is_empty() || lights.len() > MAX_LIGHTS => Err(
                format!("a row of {} beacons (1..={MAX_LIGHTS})", lights.len()),
            ),
            Picture::Beacons { .. } | Picture::Node { .. } | Picture::Beam { .. } => Ok(()),
            Picture::Share { value, figure, .. }
                if !unit(*value) || !figure.is_none_or(f32::is_finite) =>
            {
                Err(format!("a share at {value} with the figure {figure:?}"))
            }
            Picture::Share { .. } => Ok(()),
        }
    }

    /// The data buffer: a ribbon's parts as (share, r, g, b); a rail's steps, a row's lamps and a node's lamp as
    /// eight floats each ([`Step::pack`]: the look and tone, then the ones it is leaving); the others read only the
    /// uniform block.
    pub fn pack(&self) -> Vec<f32> {
        match self {
            Picture::Ribbon { parts, .. } => parts
                .iter()
                .flat_map(|p| [p.share, p.tone[0], p.tone[1], p.tone[2]])
                .collect(),
            Picture::Rail { steps } | Picture::Beacons { lights: steps } => {
                steps.iter().flat_map(Step::pack).collect()
            }
            Picture::Node { step, .. } => step.pack().to_vec(),
            Picture::Comet { .. }
            | Picture::Gauge { .. }
            | Picture::Beam { .. }
            | Picture::Share { .. } => Vec::new(),
        }
    }

    /// `self` moved `t` (0..=1, clamped) of the way to `to`, or `None` when the two do not share a shape (another
    /// kind, another count of parts or steps, a rest that comes or goes). `t` 0 is `self` and 1 is `to`, exactly. What
    /// is a state, not an amount (a step's look), is the old body's for the first half and the new body's after.
    pub fn between(&self, to: &Picture, t: f32) -> Option<Picture> {
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let mixed = match (self, to) {
            (Picture::Ribbon { parts: a, rest: ra }, Picture::Ribbon { parts: b, rest: rb })
                if a.len() == b.len() && ra.is_some() == rb.is_some() =>
            {
                Picture::Ribbon {
                    parts: a
                        .iter()
                        .zip(b)
                        .map(|(a, b)| Part {
                            share: lerp(a.share, b.share, t),
                            tone: lerp_rgb(a.tone, b.tone, t),
                        })
                        .collect(),
                    rest: ra.zip(*rb).map(|(a, b)| lerp(a, b, t)),
                }
            }
            (Picture::Rail { steps: a }, Picture::Rail { steps: b }) if a.len() == b.len() => {
                Picture::Rail {
                    steps: steps_between(a, b, t),
                }
            }
            (Picture::Beacons { lights: a }, Picture::Beacons { lights: b })
                if a.len() == b.len() =>
            {
                Picture::Beacons {
                    lights: steps_between(a, b, t),
                }
            }
            (
                Picture::Node { step: a, .. },
                Picture::Node {
                    step: b,
                    above,
                    below,
                },
            ) => Picture::Node {
                step: steps_between(&[*a], &[*b], t)[0],
                above: *above,
                below: *below,
            },
            (Picture::Beam { tone: a }, Picture::Beam { tone: b }) => Picture::Beam {
                tone: lerp_rgb(*a, *b, t),
            },
            (
                Picture::Share {
                    value: a,
                    tone: ca,
                    figure: fa,
                },
                Picture::Share {
                    value: b,
                    tone: cb,
                    figure: fb,
                },
            ) => Picture::Share {
                value: lerp(*a, *b, t),
                tone: lerp_rgb(*ca, *cb, t),
                figure: lerp_figure(*fa, *fb, t),
            },
            (
                Picture::Comet {
                    from: fa,
                    to: ta,
                    tone: ca,
                },
                Picture::Comet {
                    from: fb,
                    to: tb,
                    tone: cb,
                },
            ) => Picture::Comet {
                from: lerp(*fa, *fb, t),
                to: lerp(*ta, *tb, t),
                tone: lerp_rgb(*ca, *cb, t),
            },
            (Picture::Gauge { value: a, tone: ca }, Picture::Gauge { value: b, tone: cb }) => {
                Picture::Gauge {
                    value: lerp(*a, *b, t),
                    tone: lerp_rgb(*ca, *cb, t),
                }
            }
            _ => return None,
        };
        Some(if t <= 0.0 {
            self.clone()
        } else if t >= 1.0 {
            to.clone()
        } else {
            mixed
        })
    }
}

/// The colors a lit picture draws with beside its own tones: the card's look, never the program's choice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    /// The picture's ground (the card's well, so the picture sits in it and its light falls on it).
    pub ground: Rgb,
    /// An empty track, a quiet step.
    pub track: Rgb,
    /// A comet's line and its ticks, a gauge's notches.
    pub hairline: Rgb,
    /// The arrival's leading edge and the highlights.
    pub ink: Rgb,
    /// An outline: a step to come, where a comet began, a ribbon's rest.
    pub quiet: Rgb,
}

/// The bleed in whole device pixels at `scale` (the texture is the box and this much on every side).
pub fn bleed_px(picture: &Picture, scale: f32) -> f32 {
    (picture.bleed() * scale).round()
}

/// The uniform block for `picture` in a texture of `size` device pixels (the picture's box and its bleed on every
/// side) at `scale` device pixels per point, its arrival `intro` (0..=1) of the way in, the pointer at `pointer`
/// (points from the box's top left; `None`: not over it).
pub fn uniform_floats(
    picture: &Picture,
    paint: &Paint,
    size: [u32; 2],
    scale: f32,
    intro: f32,
    pointer: Option<[f32; 2]>,
) -> [f32; UNIFORM_FLOATS] {
    let count = match picture {
        Picture::Ribbon { parts, .. } => parts.len(),
        Picture::Rail { steps } | Picture::Beacons { lights: steps } => steps.len(),
        Picture::Node { .. } => 1,
        Picture::Comet { .. }
        | Picture::Gauge { .. }
        | Picture::Beam { .. }
        | Picture::Share { .. } => 0,
    } as f32;
    let flag = |on: bool| if on { 1.0 } else { 0.0 };
    let bleed = bleed_px(picture, scale);
    // how far a move that changes a step's look has run: the program fades the looks by it
    let fade = match picture {
        Picture::Rail { steps } | Picture::Beacons { lights: steps } => steps_fade(steps),
        Picture::Node { step, .. } => steps_fade(std::slice::from_ref(step)),
        _ => 1.0,
    };
    let ([c0, c1], tone) = match picture {
        Picture::Ribbon { rest, .. } => ([rest.unwrap_or(0.0), 0.0], paint.ink),
        Picture::Rail { .. } | Picture::Beacons { .. } => ([0.0; 2], paint.ink),
        Picture::Comet { from, to, tone } => ([*from, *to], *tone),
        Picture::Gauge { value, tone } | Picture::Share { value, tone, .. } => {
            ([*value, 0.0], *tone)
        }
        Picture::Node { step, above, below } => ([flag(*above), flag(*below)], step.tone),
        Picture::Beam { tone } => ([0.0; 2], *tone),
    };
    let c = [c0, c1, bleed, fade.clamp(0.0, 1.0)];
    // the box inside the texture
    let boxed = |side: u32| (side as f32 - 2.0 * bleed).max(1.0);
    let [px, py] = pointer.map_or([-1.0e4, -1.0e4], |[x, y]| [x * scale, y * scale]);
    let mut out = [0.0; UNIFORM_FLOATS];
    let rows: [[f32; 4]; 9] = [
        [boxed(size[0]), boxed(size[1]), intro.clamp(0.0, 1.0), scale],
        [picture.mode(), count, px, py],
        c,
        paint.ground,
        paint.track,
        paint.hairline,
        paint.ink,
        paint.quiet,
        tone,
    ];
    for (slot, row) in out.as_chunks_mut::<4>().0.iter_mut().zip(rows) {
        *slot = row;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = [1.0, 0.0, 0.0, 1.0];
    const BLUE: Rgb = [0.0, 0.0, 1.0, 1.0];

    fn ribbon(shares: &[f32], rest: Option<f32>) -> Picture {
        Picture::Ribbon {
            parts: shares
                .iter()
                .map(|&share| Part { share, tone: RED })
                .collect(),
            rest,
        }
    }

    #[test]
    fn a_ribbon_packs_a_share_and_a_color_per_part_and_checks_its_whole() {
        let picture = ribbon(&[0.5, 0.25], Some(0.25));
        assert_eq!(
            picture.pack(),
            vec![0.5, 1.0, 0.0, 0.0, 0.25, 1.0, 0.0, 0.0]
        );
        assert!(picture.check().is_ok());
        assert!(ribbon(&[0.7, 0.6], None).check().is_err(), "over the whole");
        assert!(ribbon(&[], None).check().is_err());
        assert!(ribbon(&[0.01; 13], None).check().is_err(), "13 parts");
        assert!(ribbon(&[f32::NAN], None).check().is_err());
    }

    #[test]
    fn the_uniform_block_carries_the_size_the_arrival_the_mode_and_the_pointer() {
        let paint = Paint {
            ground: rgb(0x131416),
            track: rgb(0x2d3035),
            hairline: rgb(0x25272b),
            ink: rgb(0xeceef1),
            quiet: rgb(0x9b9fa8),
        };
        let comet = Picture::Comet {
            from: 0.2,
            to: 0.7,
            tone: BLUE,
        };
        // the texture is the box (800 by 56 px) and the comet's bleed (16 pt, 32 px) on every side
        let u = uniform_floats(&comet, &paint, [864, 120], 2.0, 0.5, Some([10.0, 4.0]));
        assert_eq!(
            &u[0..4],
            &[800.0, 56.0, 0.5, 2.0],
            "the box, not the texture"
        );
        assert_eq!(
            &u[4..8],
            &[2.0, 0.0, 20.0, 8.0],
            "the pointer in device pixels"
        );
        assert_eq!(
            &u[8..12],
            &[0.2, 0.7, 32.0, 1.0],
            "from, to, the bleed px, at rest"
        );
        assert_eq!(&u[12..16], &paint.ground);
        assert_eq!(&u[32..36], &BLUE);
        let away = uniform_floats(&comet, &paint, [864, 120], 2.0, 7.0, None);
        assert!(away[6] < 0.0, "no pointer");
        assert_eq!(away[2], 1.0, "the arrival is clamped");
        assert!(comet.pack().is_empty());
    }

    #[test]
    fn a_body_slides_to_one_of_its_shape_and_is_exact_at_both_ends() {
        let (a, b) = (ribbon(&[0.2, 0.8], None), ribbon(&[0.6, 0.4], None));
        assert_eq!(a.between(&b, 0.0), Some(a.clone()));
        assert_eq!(a.between(&b, 1.0), Some(b.clone()));
        let Some(Picture::Ribbon { parts, .. }) = a.between(&b, 0.5) else {
            panic!("a ribbon");
        };
        assert!((parts[0].share - 0.4).abs() < 1e-6 && (parts[1].share - 0.6).abs() < 1e-6);
        assert_eq!(a.between(&ribbon(&[1.0], None), 0.5), None, "another count");
        assert_eq!(
            a.between(&ribbon(&[0.2, 0.3], Some(0.5)), 0.5),
            None,
            "a rest appears"
        );
        let gauge = |value| Picture::Gauge { value, tone: RED };
        assert_eq!(gauge(0.25).between(&gauge(0.75), 0.5), Some(gauge(0.5)));
        assert_eq!(gauge(0.2).between(&a, 0.5), None, "another kind");
    }

    /// A step that changes in a move is the new step carrying the one it leaves and how far the move has run, at every
    /// point of the move (before, the look flipped at the half: a pop in the films' frame 135).
    #[test]
    fn a_step_leaves_its_look_over_the_move() {
        let rail = |look, tone| Picture::Rail {
            steps: vec![Step::new(look, tone), Step::new(StepLook::Lit, RED)],
        };
        let (a, b) = (rail(StepLook::Active, RED), rail(StepLook::Lit, BLUE));
        for t in [0.1, 0.4, 0.6, 0.9] {
            let Some(Picture::Rail { steps }) = a.between(&b, t) else {
                panic!("a rail");
            };
            assert_eq!((steps[0].look, steps[0].tone), (StepLook::Lit, BLUE));
            assert_eq!(
                steps[0].was,
                Some(Was {
                    look: StepLook::Active,
                    tone: RED,
                    t
                }),
                "at {t}: what it leaves, and how far"
            );
            assert_eq!(steps[1], Step::new(StepLook::Lit, RED), "an unchanged step");
            let mid = Picture::Rail { steps };
            let u = uniform_floats(&mid, &paint(), [100, 100], 2.0, 1.0, None);
            assert_eq!(u[11], t, "the program fades the looks by the move");
            assert_eq!(
                mid.pack(),
                vec![
                    3.0, 0.0, 0.0, 1.0, 2.0, 1.0, 0.0,
                    0.0, // lit in blue, leaving active in red
                    3.0, 1.0, 0.0, 0.0, -1.0, 1.0, 0.0, 0.0, // unchanged: leaving nothing
                ]
            );
        }
        assert_eq!(a.between(&b, 0.0), Some(a.clone()), "exact at both ends");
        assert_eq!(a.between(&b, 1.0), Some(b.clone()));
        assert_eq!(a.height(), 32.0);
    }

    /// Every picture has room for its light around its box, in whole device pixels, and the program is told the box
    /// (not the texture) and the bleed.
    #[test]
    fn a_picture_has_room_for_its_light() {
        let lamp = Step::new(StepLook::Alarm, RED);
        let all = [
            ribbon(&[1.0], None),
            Picture::Rail { steps: vec![lamp] },
            Picture::Comet {
                from: 0.0,
                to: 1.0,
                tone: RED,
            },
            Picture::Gauge {
                value: 0.5,
                tone: RED,
            },
            Picture::Beacons { lights: vec![lamp] },
            Picture::Node {
                step: lamp,
                above: true,
                below: true,
            },
            Picture::Beam { tone: RED },
            Picture::Share {
                value: 0.5,
                tone: RED,
                figure: None,
            },
        ];
        for picture in all {
            let bleed = picture.bleed();
            assert!(
                (8.0..=20.0).contains(&bleed),
                "{}: {bleed} pt",
                picture.kind()
            );
            for scale in [1.0, 2.0, 3.0] {
                let px = bleed_px(&picture, scale);
                assert_eq!(px, (bleed * scale).round());
                let (w, h) = (300.0 * scale, picture.height() * scale);
                let size = [(w + 2.0 * px) as u32, (h + 2.0 * px) as u32];
                let u = uniform_floats(&picture, &paint(), size, scale, 1.0, None);
                assert_eq!(&u[0..2], &[w, h], "{}: the box", picture.kind());
                assert_eq!(u[10], px, "{}: the bleed", picture.kind());
                assert_eq!(u[11], 1.0, "{}: at rest", picture.kind());
            }
        }
        // a beacon's breath ring (to 21.5 pt from a center 15 pt under the top) fits its bleed
        let row = Picture::Beacons { lights: vec![lamp] };
        assert!(15.0 + row.bleed() > 7.5 * 1.15 + 3.5 + 10.0 + 1.0);
    }

    fn paint() -> Paint {
        Paint {
            ground: rgb(0x131416),
            track: rgb(0x2d3035),
            hairline: rgb(0x25272b),
            ink: rgb(0xeceef1),
            quiet: rgb(0x9b9fa8),
        }
    }

    /// A row of beacons packs a look and a color per lamp (trouble is its own look) and holds a status grid.
    #[test]
    fn beacons_pack_a_lamp_each_and_hold_a_whole_status_grid() {
        let lamp = |look| Step::new(look, RED);
        let row = Picture::Beacons {
            lights: vec![lamp(StepLook::Lit), lamp(StepLook::Alarm)],
        };
        assert_eq!(
            row.pack(),
            vec![
                3.0, 1.0, 0.0, 0.0, -1.0, 1.0, 0.0, 0.0, // lit
                4.0, 1.0, 0.0, 0.0, -1.0, 1.0, 0.0, 0.0, // alarm
            ]
        );
        assert!(row.check().is_ok());
        let full = Picture::Beacons {
            lights: vec![lamp(StepLook::Lit); MAX_LIGHTS],
        };
        assert!(full.check().is_ok(), "24 items, the grid's most");
        let over = Picture::Beacons {
            lights: vec![lamp(StepLook::Lit); MAX_LIGHTS + 1],
        };
        assert!(over.check().is_err());
        let u = uniform_floats(&row, &paint(), [872, 152], 2.0, 1.0, None);
        assert_eq!(&u[4..6], &[4.0, 2.0], "the mode and the lamps");
        assert_eq!(
            row.between(&full, 0.5),
            None,
            "another count arrives afresh"
        );
    }

    /// A node says which way its rail runs, and keeps the new body's rail while its lamp slides.
    #[test]
    fn a_node_carries_its_rail_and_its_lamp() {
        let node = |look, above, below| Picture::Node {
            step: Step::new(look, BLUE),
            above,
            below,
        };
        let first = node(StepLook::Lit, false, true);
        let u = uniform_floats(&first, &paint(), [92, 120], 2.0, 1.0, None);
        assert_eq!(&u[0..2], &[28.0, 56.0], "the box inside its 16 pt bleed");
        assert_eq!(&u[8..10], &[0.0, 1.0], "no rail above, the rail on below");
        assert_eq!(&u[32..36], &BLUE, "the lamp's tone");
        assert_eq!(first.pack(), vec![3.0, 0.0, 0.0, 1.0, -1.0, 0.0, 0.0, 1.0]);
        let later = node(StepLook::Active, true, true);
        let Some(Picture::Node { step, above, .. }) = first.between(&later, 0.3) else {
            panic!("a node");
        };
        assert_eq!((step.look, above), (StepLook::Active, true));
        assert_eq!(
            step.was.map(|was| (was.look, was.t)),
            Some((StepLook::Lit, 0.3)),
            "the lamp it leaves, for the program to fade from"
        );
        assert_eq!(first.height(), 28.0);
    }

    /// A share carries its row's number so the word beside it counts while the bar slides.
    #[test]
    fn a_share_slides_its_value_and_its_figure_together() {
        let share = |value, figure| Picture::Share {
            value,
            tone: RED,
            figure,
        };
        let Some(Picture::Share { value, figure, .. }) =
            share(0.2, Some(100.0)).between(&share(0.6, Some(300.0)), 0.5)
        else {
            panic!("a share");
        };
        assert!((value - 0.4).abs() < 1e-6);
        assert_eq!(figure, Some(200.0));
        assert_eq!(
            share(0.25, None).between(&share(0.75, Some(300.0)), 0.5),
            Some(share(0.5, Some(300.0))),
            "no old number: the new one"
        );
        assert!(share(0.5, Some(f32::NAN)).check().is_err());
        assert!(share(1.5, None).check().is_err());
        assert!(share(0.5, None).pack().is_empty());
        let beam = Picture::Beam { tone: RED };
        assert_eq!((beam.kind(), beam.height()), ("beam", 18.0));
    }
}

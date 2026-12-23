//! Names that dodge each other. Each name has eight seats round its point (above it first, then the corners, the sides
//! and below). It takes the first seat that is clear, keeps it for as long as it still fits, and only when it is pushed
//! slides round its point to another; with none left it fades out where it stood, and fades back in once there is room.
//!
//! What a name keeps is its seat, so a pan moves every name with its point and none hops. A seat is taken with
//! [`LABEL_GAP`] px clear round it and held down to [`HOLD_GAP`], so a name at the edge of fitting does not flicker.
//! Where a name sits therefore depends on where it sat: the same views in the same order give the same places, and a
//! view held still gives the same places for as long as it is held.

use super::{
    in_rank_order, overlap, zoom_alpha, Camera, NamePlate, Place, WorldBox, LABEL_GAP, P2,
};

/// The seats round a point: 0 above it, then clockwise.
pub const LABEL_SEATS: usize = 8;
/// The order a name tries them in: the four nearest its point (above it, the sides, below), then the corners.
const PREFERENCE: [u8; LABEL_SEATS] = [0, 2, 6, 4, 1, 7, 3, 5];
/// Lines under a box weigh by so many px: seats that cover about as much are chosen between by how near they are.
const LINE_STEP: f32 = 8.0;
/// Each seat's direction, in half boxes.
const COMPASS: [[f32; 2]; LABEL_SEATS] = [
    [0.0, -1.0],
    [1.0, -1.0],
    [1.0, 0.0],
    [1.0, 1.0],
    [0.0, 1.0],
    [-1.0, 1.0],
    [-1.0, 0.0],
    [-1.0, -1.0],
];
/// Seconds a slide to the next seat takes (half as long again for each seat more).
pub const DODGE_SECS: f64 = 0.24;
/// Seconds a name takes to fade out of a lost place, or into a new one.
pub const NAME_FADE_SECS: f64 = 0.22;
/// Px a seated name keeps clear round it: less than it needs to sit down, so it is not up and down at the edge.
pub const HOLD_GAP: f32 = 2.0;
/// Boxes looked at a seat along a slide.
const SLIDE_LOOKS: f32 = 4.0;

/// A box names stay clear of, screen px (x, y, w, h). A name of a lower rank number than `rank` may sit on it when it
/// finds no other place; every other name keeps off it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelKeepOut {
    pub rect: [f32; 4],
    pub rank: u8,
}

impl LabelKeepOut {
    /// Boxes strung along a line (a leader), `half` px to each side of it, so names keep off the line and not off the
    /// whole rectangle round it.
    pub fn along(line: &[[f32; 2]], half: f32, rank: u8) -> Vec<LabelKeepOut> {
        let half = half.max(0.5);
        line.windows(2)
            .flat_map(|w| {
                let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
                let n = (dx.hypot(dy) / (2.0 * half)).ceil().clamp(1.0, 256.0) as usize;
                (0..=n).map(move |k| {
                    let u = k as f32 / n as f32;
                    LabelKeepOut {
                        rect: [
                            w[0][0] + dx * u - half,
                            w[0][1] + dy * u - half,
                            2.0 * half,
                            2.0 * half,
                        ],
                        rank,
                    }
                })
            })
            .collect()
    }
}

/// One name's seat and how it is drawn.
#[derive(Clone, Copy, Debug)]
struct Held {
    seat: u8,
    /// The slide to the seat: from this turn (0..8, whole numbers are seats), this far round, from this time.
    from: f32,
    by: f32,
    moved: f64,
    /// It has a place. How far it had faded in when that last changed, and when.
    seated: bool,
    level: f32,
    since: f64,
}

impl Held {
    const AWAY: Held = Held {
        seat: 0,
        from: 0.0,
        by: 0.0,
        moved: f64::NEG_INFINITY,
        seated: false,
        level: 0.0,
        since: f64::NEG_INFINITY,
    };

    fn slide_secs(&self) -> f64 {
        DODGE_SECS * (1.0 + 0.5 * f64::from((self.by.abs() - 1.0).max(0.0)))
    }

    fn sliding(&self, t: f64) -> bool {
        self.by != 0.0 && t - self.moved < self.slide_secs()
    }

    fn turn(&self, t: f64) -> f32 {
        if self.by == 0.0 {
            return self.from;
        }
        if !self.sliding(t) {
            return f32::from(self.seat);
        }
        let u = ((t - self.moved) / self.slide_secs()).clamp(0.0, 1.0) as f32;
        (self.from + self.by * u * u * (3.0 - 2.0 * u)).rem_euclid(LABEL_SEATS as f32)
    }

    fn level(&self, t: f64) -> f32 {
        let u = ((t - self.since) / NAME_FADE_SECS).clamp(0.0, 1.0) as f32;
        if self.seated {
            (self.level + u).min(1.0)
        } else {
            (self.level - u).max(0.0)
        }
    }

    fn fading(&self, t: f64) -> bool {
        let level = self.level(t);
        if self.seated {
            level < 1.0
        } else {
            level > 0.0
        }
    }

    /// Loses its place at `t`: it stays where it is drawn and fades.
    fn leave(&mut self, t: f64) {
        self.from = self.turn(t);
        self.by = 0.0;
        self.level = self.level(t);
        self.since = t;
        self.seated = false;
    }

    /// Sits down in `seat` at `t`, fading in from wherever its last fade had got to.
    fn sit(&mut self, seat: u8, t: f64) {
        self.level = self.level(t);
        self.since = t;
        self.seated = true;
        self.seat = seat;
        self.from = f32::from(seat);
        self.by = 0.0;
    }

    /// Slides round to `seat` from `t`, the shorter way.
    fn slide(&mut self, seat: u8, t: f64) {
        self.from = self.turn(t);
        self.by = shorter(self.from, f32::from(seat));
        self.moved = t;
        self.seat = seat;
    }
}

/// The way round from turn `a` to turn `b`, -4..4.
fn shorter(a: f32, b: f32) -> f32 {
    let n = LABEL_SEATS as f32;
    let d = (b - a).rem_euclid(n);
    if d > n * 0.5 {
        d - n
    } else {
        d
    }
}

/// The box of a name `size` px round the point `at`, at `turn`: its middle runs along a rectangle that keeps the box
/// just clear of the point all the way round.
pub(super) fn seat_box(at: [f32; 2], size: [f32; 2], turn: f32) -> [f32; 4] {
    let i = turn.floor();
    let f = turn - i;
    let (a, b) = (
        COMPASS[i as usize % LABEL_SEATS],
        COMPASS[(i as usize + 1) % LABEL_SEATS],
    );
    let half = [size[0] * 0.5, size[1] * 0.5];
    let mid = |k: usize| at[k] + (a[k] + (b[k] - a[k]) * f) * (half[k] + LABEL_GAP);
    [mid(0) - half[0], mid(1) - half[1], size[0], size[1]]
}

fn on_screen(cam: &Camera, p: P2) -> [f32; 2] {
    cam.to_screen(p).map(|v| v as f32)
}

fn inside(cam: &Camera, r: [f32; 4]) -> bool {
    r[0] >= 0.0
        && r[1] >= 0.0
        && r[0] + r[2] <= cam.size[0] as f32
        && r[1] + r[3] <= cam.size[1] as f32
}

/// The boxes a name passes through from turn `from`, `by` round.
fn sweep(at: [f32; 2], size: [f32; 2], from: f32, by: f32) -> impl Iterator<Item = [f32; 4]> {
    let n = (by.abs() * SLIDE_LOOKS).ceil().max(1.0);
    (0..=n as usize).map(move |k| {
        seat_box(
            at,
            size,
            (from + by * k as f32 / n).rem_euclid(LABEL_SEATS as f32),
        )
    })
}

/// A seated name that has not been looked at yet this step.
struct Waiting {
    place: usize,
    rank: u8,
    rect: [f32; 4],
}

/// The names' seats, kept from frame to frame. [`LabelDodger::step`] seats them for a camera, then
/// [`LabelDodger::plates`] says how they are drawn.
#[derive(Clone, Debug, Default)]
pub struct LabelDodger {
    held: Vec<Held>,
}

impl LabelDodger {
    pub fn new() -> LabelDodger {
        LabelDodger::default()
    }

    /// Whether any view has been seated yet (the first one is seated at once, nothing fading in).
    pub fn started(&self) -> bool {
        !self.held.is_empty()
    }

    /// Seats the names of `places` in view of `cam` at `t` (seconds on the caller's clock), at most `max` of them,
    /// clear of each other and of `keep_out`. They are looked at in rank order; one that must move takes the seat
    /// nearest round from its own that no seated name holds, and turns out a seated name only of a lower rank.
    pub fn step(
        &mut self,
        cam: &Camera,
        places: &[Place],
        keep_out: &[LabelKeepOut],
        max: usize,
        t: f64,
    ) {
        self.step_over(cam, places, keep_out, |_| 0.0, max, t);
    }

    /// [`LabelDodger::step`] over lines a name would rather not lie on: `under` says how many px of them a box covers
    /// ([`DetailLevels::length_under`](super::DetailLevels::length_under) measures a map's own). Of the seats that are
    /// clear a name takes the one that covers least, then the one nearest its point. It never costs a name its place.
    pub fn step_over(
        &mut self,
        cam: &Camera,
        places: &[Place],
        keep_out: &[LabelKeepOut],
        under: impl Fn([f32; 4]) -> f32,
        max: usize,
        t: f64,
    ) {
        let weight = |r: [f32; 4]| (under(r) / LINE_STEP).ceil() as u32;
        let first = self.held.len() != places.len();
        if first {
            self.held = vec![Held::AWAY; places.len()];
        }
        let view = WorldBox::new([0.0; 2], cam.size);
        let mut order = in_rank_order(cam, places);
        order.retain(|&i| view.contains(cam.to_screen(places[i].at)));
        let mut waiting: Vec<Waiting> = order
            .iter()
            .filter(|&&i| self.held[i].seated)
            .map(|&i| Waiting {
                place: i,
                rank: places[i].rank,
                rect: seat_box(
                    on_screen(cam, places[i].at),
                    places[i].size_px,
                    f32::from(self.held[i].seat),
                ),
            })
            .filter(|w| inside(cam, w.rect))
            .collect();
        let mut taken: Vec<[f32; 4]> = Vec::new();
        // the boxes the slides under way pass through
        let mut passed: Vec<[f32; 4]> = Vec::new();
        let mut seated = vec![false; places.len()];
        let mut arrived: Vec<usize> = Vec::new();
        for i in order {
            if taken.len() >= max {
                break;
            }
            waiting.retain(|w| w.place != i);
            let (at, size, rank) = (
                on_screen(cam, places[i].at),
                places[i].size_px,
                places[i].rank,
            );
            let held = &mut self.held[i];
            // clear of the names placed before it and of what its rank may never cover
            let firm = |r: [f32; 4], gap: f32| {
                !taken.iter().any(|q| overlap(*q, r, gap))
                    && !keep_out
                        .iter()
                        .any(|k| k.rank <= rank && overlap(k.rect, r, gap))
            };
            let mut fits = false;
            if held.seated {
                let kept = seat_box(at, size, f32::from(held.seat));
                fits = inside(cam, kept) && firm(kept, HOLD_GAP);
                // on a line it looks for a seat clear of any, but stays if there is none
                let inner = [
                    kept[0] + HOLD_GAP,
                    kept[1] + HOLD_GAP,
                    kept[2] - 2.0 * HOLD_GAP,
                    kept[3] - 2.0 * HOLD_GAP,
                ];
                if fits && (held.sliding(t) || weight(inner) == 0) {
                    if held.sliding(t) {
                        let from = held.turn(t);
                        let by = shorter(from, f32::from(held.seat));
                        passed.extend(sweep(at, size, from, by));
                    }
                    taken.push(kept);
                    seated[i] = true;
                    continue;
                }
            }
            // `polite`: also clear of every seated name still to be looked at and of all of `keep_out`
            let clear = |seat: u8, polite: bool| {
                let r = seat_box(at, size, f32::from(seat));
                inside(cam, r)
                    && firm(r, LABEL_GAP)
                    && !passed.iter().any(|q| overlap(*q, r, 0.0))
                    && !waiting
                        .iter()
                        .any(|w| (polite || w.rank <= rank) && overlap(w.rect, r, LABEL_GAP))
                    && !(polite && keep_out.iter().any(|k| overlap(k.rect, r, LABEL_GAP)))
            };
            let mut seats = PREFERENCE.to_vec();
            if held.seated {
                // the nearest seat round first
                let from = held.turn(t);
                seats.sort_by(|a, b| {
                    let far = |s: u8| shorter(from, f32::from(s)).abs();
                    far(*a).total_cmp(&far(*b))
                });
            } else if held.fading(t) {
                // still fading out: only the seat it is drawn in would not make it jump
                seats.retain(|s| f32::from(*s) == held.from);
            }
            // the clear seat that covers least of the lines, the first of equals
            let best = |polite: bool| {
                seats
                    .iter()
                    .filter(|s| clear(**s, polite))
                    .map(|s| (weight(seat_box(at, size, f32::from(*s))), *s))
                    .min_by_key(|(w, _)| *w)
            };
            let found = if fits {
                best(true).filter(|(w, _)| *w == 0)
            } else {
                best(true).or_else(|| best(false))
            };
            let stay = |taken: &mut Vec<[f32; 4]>, seated: &mut Vec<bool>, seat: u8| {
                taken.push(seat_box(at, size, f32::from(seat)));
                seated[i] = true;
            };
            let Some((_, seat)) = found else {
                if fits {
                    stay(&mut taken, &mut seated, held.seat);
                }
                continue;
            };
            if held.seated {
                let from = held.turn(t);
                let by = shorter(from, f32::from(seat));
                let path: Vec<[f32; 4]> = sweep(at, size, from, by).collect();
                let free = path
                    .iter()
                    .all(|r| firm(*r, 0.0) && !waiting.iter().any(|w| overlap(w.rect, *r, 0.0)));
                if !free && fits {
                    stay(&mut taken, &mut seated, held.seat);
                    continue;
                }
                if !free {
                    // it cannot get there without crossing a name: it fades out here and comes back there
                    continue;
                }
                held.slide(seat, t);
                passed.extend(path);
            } else {
                held.sit(seat, t);
                if first {
                    held.level = 1.0;
                }
                arrived.push(i);
            }
            taken.push(seat_box(at, size, f32::from(seat)));
            seated[i] = true;
        }
        for (held, seated) in self.held.iter_mut().zip(seated) {
            if held.seated && !seated {
                held.leave(t);
            }
        }
        // a name that sits down where another is still fading out waits for it to have gone
        let ghosts: Vec<([f32; 4], f64)> = self
            .held
            .iter()
            .zip(places)
            .filter(|(h, _)| !h.seated && h.fading(t))
            .map(|(h, p)| {
                (
                    seat_box(on_screen(cam, p.at), p.size_px, h.from),
                    h.since + f64::from(h.level) * NAME_FADE_SECS,
                )
            })
            .collect();
        for i in arrived {
            let held = &mut self.held[i];
            if held.level > 0.0 {
                continue;
            }
            let r = seat_box(
                on_screen(cam, places[i].at),
                places[i].size_px,
                f32::from(held.seat),
            );
            held.since = ghosts
                .iter()
                .filter(|(g, _)| overlap(*g, r, 0.0))
                .fold(held.since, |s, (_, gone)| s.max(*gone));
        }
    }

    /// The names as drawn at `t` for `cam` (the one last stepped to): those fading out first, then the seated ones. At
    /// `f64::INFINITY` they are as they will come to rest.
    pub fn plates(&self, cam: &Camera, places: &[Place], t: f64) -> Vec<NamePlate> {
        let mut out: Vec<NamePlate> = self
            .held
            .iter()
            .zip(places)
            .enumerate()
            .filter(|(_, (h, _))| h.seated || h.fading(t))
            .map(|(i, (h, p))| {
                let at = on_screen(cam, p.at);
                let u = h.level(t);
                NamePlate {
                    place: i as u32,
                    at,
                    rect: seat_box(at, p.size_px, h.turn(t)),
                    alpha: zoom_alpha(cam, p) * u * u * (3.0 - 2.0 * u),
                    leaving: !h.seated,
                }
            })
            .collect();
        out.sort_by_key(|n| !n.leaving);
        out
    }

    /// A name slides or fades at `t`.
    pub fn needs_frame(&self, t: f64) -> bool {
        self.held.iter().any(|h| h.sliding(t) || h.fading(t))
    }
}

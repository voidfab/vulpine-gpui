//! Track plot: moving points on a plain plot with range rings and a slow sweep, each dragging a tag on a leader line
//! and a fading trail. A host feeds each track's position as it learns it ([`TrackPlot::update`]), says when one is
//! lost ([`TrackPlot::lose`]) and asks for the marks to draw at a time ([`TrackPlot::marks`]):
//!
//! - **Rings** draw round from the top on [`TrackPlot::draw_rings`], inner first.
//! - **Sweep**: a line turning round the center once a [`PlotSpec::sweep_secs`]; a blip it has just passed glows and
//!   cools until it comes round again. [`TrackPlot::pause_sweep`] holds it where it is.
//! - **Blip**: a track's point, at its latest position.
//! - **Trail**: the positions it held, fading by phosphor persistence ([`PlotSpec::persistence`] kept per 60 Hz frame,
//!   the rule of a CRT's ghost), so a moving track draws a tail and a still one settles to its blip.
//! - **Lock**: a new track draws in with four square brackets closing on it, holds, and lets go.
//! - **Last known**: a lost track drops to a dashed line along the path it last held, with a hollow mark where it was
//!   last seen, fading out over [`PlotSpec::lost_secs`]; then it is gone and asks for nothing.
//! - **Tags** come from [`crate::callout`]: two columns that never overlap, callout's own band keeping a tag on its
//!   side. Within a column each tag holds a slot (one tag's height and callout's gap) and leaves it only once its point
//!   is a slot away and a free slot lies nearer the point, never past it by more than a slot; so a tag never moves for
//!   a neighbor (two points that cross, or a point that joins or leaves the column, move no other tag), and a point
//!   that wobbles inside [`PlotSpec::tag_band`] (a backlash) moves nothing.
//!
//! - **View**: a host whose points move under it (a map that pans and zooms) keeps its tracks in its own units and
//!   says how they reach the screen ([`TrackPlot::set_view`], `screen = at * scale + offset`): every mark and the tags'
//!   layout come out projected, so brackets, dashes and tags keep their size in screen units while the trails stay
//!   where the tracks were. The identity view, the default, is the plain plot.
//!
//! Nothing asks for a frame once the rings have drawn, every lock has let go, every trail has faded and every lost
//! track has gone, except the sweep while it turns ([`TrackPlot::asks`] says who is asking). Plain numbers in the
//! host's units, no toolkit and no colors; the marks are a pure function of the plot's state and the time. Our own
//! design.

use std::collections::VecDeque;
use std::f32::consts::TAU;

use crate::callout::{self, CalloutSpec, PlacedTag, Side, TaggedPoint};
use crate::easing::smoothstep;

/// The most slots a tag column is cut into: a column with more holds none, and keeps callout's stack.
const SLOTS_MAX: f32 = 10_000.0;

/// The plot's geometry and timings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlotSpec {
    /// The plot's center and its outer ring's radius, host units.
    pub centre: (f32, f32),
    pub radius: f32,
    /// How many range rings, evenly spaced out to `radius`.
    pub rings: usize,
    /// How long the rings take to draw, seconds (each ring a share of it, inner first).
    pub ring_secs: f64,
    /// One turn of the sweep, seconds.
    pub sweep_secs: f64,
    /// How long a blip glows after the sweep passes it: the sweep's angle past the blip at which the glow has cooled
    /// to a third, radians.
    pub glow_angle: f32,
    /// The share of a trail's light kept per 60 Hz frame (a phosphor's persistence, as gpui-looks' ghost).
    pub persistence: f32,
    /// The most positions a trail keeps.
    pub trail_len: usize,
    /// A lock: its brackets close in over `lock_secs`, hold `lock_hold`, then fade over `lock_fade` (seconds).
    pub lock_secs: f64,
    pub lock_hold: f64,
    pub lock_fade: f64,
    /// A lock's bracket box: its half size closed, and how much larger it starts.
    pub lock_half: f32,
    pub lock_open: f32,
    /// How long a lost track's last-known line takes to fade, seconds.
    pub lost_secs: f64,
    /// The last-known line's dash and gap, host units.
    pub dash: (f32, f32),
    /// How far a point moves from where its tag last settled before the tag follows it, host units.
    pub tag_band: f32,
    /// How much the sweep slows over a pinned track (0 not at all, under 1: at 0.75 it crosses the track at a
    /// quarter of its speed and makes the time up on the far side, one turn still taking `sweep_secs`), and how long
    /// that slowing takes to come on or go off, seconds.
    pub pin_dwell: f32,
    pub pin_ease: f64,
    /// The pinned track's card, docked at the foot of its tag column: its width and height.
    pub dock: (f32, f32),
    /// A fix farther than this from the last one, screen units, is a jump: the trail breaks there and starts a new run
    /// (infinite: only a jump the host flags, [`TrackPlot::jump`], breaks it).
    pub gap: f32,
    /// The dotted lead ahead of a moving track.
    pub lead: LeadSpec,
    /// How long the ring round a lost track's last fix widens, seconds (0: no ring, and a lost track goes once its
    /// line has faded), and the farthest it reaches, host units.
    pub search_secs: f64,
    pub search_max: f32,
}

impl PlotSpec {
    /// A plot round `centre` out to `radius`: four rings drawn in 1.2 s, a 6 s sweep with a glow over a quarter turn,
    /// a long radar phosphor's trail (0.93 a frame, about 1.6 s), a lock of 0.45 + 0.8 + 0.35 s, a last-known line
    /// that fades over 2.4 s in 6 / 4 dashes, a 6-unit tag band, and a pin that slows the sweep to a quarter over its
    /// track (easing on in 0.6 s) and docks a 150 x 76 card. No gap rule, no lead and no search ring: a host asks for
    /// those.
    pub fn new(centre: (f32, f32), radius: f32) -> PlotSpec {
        PlotSpec {
            centre,
            radius,
            rings: 4,
            ring_secs: 1.2,
            sweep_secs: 6.0,
            glow_angle: TAU / 4.0,
            persistence: 0.93,
            trail_len: 48,
            lock_secs: 0.45,
            lock_hold: 0.8,
            lock_fade: 0.35,
            lock_half: 9.0,
            lock_open: 2.2,
            lost_secs: 2.4,
            dash: (6.0, 4.0),
            tag_band: 6.0,
            pin_dwell: 0.75,
            pin_ease: 0.6,
            dock: (150.0, 76.0),
            gap: f32::INFINITY,
            lead: LeadSpec::OFF,
            search_secs: 0.0,
            search_max: 0.0,
        }
    }

    /// How long after a track last moved its trail can still show: until persistence has faded a full light under
    /// 1/1020 (a quarter of an 8-bit step), seconds.
    pub fn trail_secs(&self) -> f64 {
        let p = self.persistence.clamp(0.0, 0.999);
        if p <= 0.0 {
            return 0.0;
        }
        f64::from((1.0f32 / 1020.0).ln() / p.ln()) / 60.0
    }

    /// The light left of a trail point `age` seconds old.
    pub fn trail_alpha(&self, age: f64) -> f32 {
        let p = self.persistence.clamp(0.0, 0.999);
        let a = p.powf((age.max(0.0) * 60.0) as f32);
        if a < 1.0 / 1020.0 {
            0.0
        } else {
            a
        }
    }

    fn lock_end(&self) -> f64 {
        self.lock_secs + self.lock_hold + self.lock_fade
    }
}

/// One track's state.
#[derive(Clone, Debug)]
struct Track {
    id: u32,
    /// Its positions with their times, oldest first, and whether each starts a new run (a jump); the last is where it is.
    trail: VecDeque<(f64, (f32, f32), bool)>,
    born: f64,
    /// When it last moved.
    moved: f64,
    lost: Option<f64>,
    /// Its tag's size, the height its tag last settled at, and the slot its tag holds in its column.
    tag: (f32, f32),
    held_y: f32,
    slot: Option<(Side, usize)>,
    /// How fast it went when it was lost, host units a second.
    lost_speed: f32,
}

impl Track {
    fn at(&self) -> (f32, f32) {
        self.trail.back().map(|p| p.1).unwrap_or((0.0, 0.0))
    }
}

/// The sweep's clock: its phase turns evenly, and the angle drawn is the phase slowed over a pinned track.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sweep {
    /// The phase at `since`, and whether it turns from there.
    phase: f32,
    since: f64,
    running: bool,
}

/// How much the sweep slows, and over which bearing: each eased from its `from` to its `to` over the spec's `pin_ease`
/// from `t0` (the bearing the short way round), so a pin, an unpin or a step to another track never jumps the sweep.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dwell {
    from: f32,
    to: f32,
    t0: f64,
    b_from: f32,
    b_to: f32,
}

/// Who asks for a frame at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asks {
    pub rings: bool,
    pub sweep: bool,
    /// How many tracks (a lock, a fading trail, a fading last-known line).
    pub tracks: usize,
}

impl Asks {
    pub fn any(&self) -> bool {
        self.rings || self.sweep || self.tracks > 0
    }
}

/// How the host's units reach the screen: `screen = at * scale + offset`, computed in f64 so a map's far zoom keeps
/// its marks on the pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlotView {
    pub scale: f64,
    pub offset: (f64, f64),
}

impl PlotView {
    /// The plain plot: host units are screen units.
    pub const IDENTITY: PlotView = PlotView {
        scale: 1.0,
        offset: (0.0, 0.0),
    };

    pub const fn new(scale: f64, offset: (f64, f64)) -> PlotView {
        PlotView { scale, offset }
    }

    /// A point in host units, on the screen.
    pub fn show(&self, at: (f32, f32)) -> (f32, f32) {
        (
            (f64::from(at.0) * self.scale + self.offset.0) as f32,
            (f64::from(at.1) * self.scale + self.offset.1) as f32,
        )
    }
}

impl Default for PlotView {
    fn default() -> PlotView {
        PlotView::IDENTITY
    }
}

/// A range ring, drawn round from the top by `upto` of a turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RangeRing {
    pub radius: f32,
    pub upto: f32,
}

/// The sweep line at `angle` (radians clockwise from up, screen y down), from the center to the outer ring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepMark {
    pub angle: f32,
    pub tip: (f32, f32),
}

/// A track's point: `glow` 1 just as the sweep passes, cooling toward 0; `alpha` its strength (a lost one fades).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blip {
    pub id: u32,
    pub at: (f32, f32),
    pub glow: f32,
    pub alpha: f32,
}

/// One run of a track's trail: its positions oldest first, each with its light. A track that jumped has several, one a
/// run, and nothing joins them.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackTrail {
    pub id: u32,
    pub points: Vec<((f32, f32), f32)>,
}

/// Four square brackets round `at`: each corner's arm `arm` long, at `half` from the center.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lock {
    pub id: u32,
    pub at: (f32, f32),
    pub half: f32,
    pub arm: f32,
    pub alpha: f32,
}

impl Lock {
    /// The brackets as line segments: two per corner, eight in all.
    pub fn segments(&self) -> [[(f32, f32); 2]; 8] {
        let (x, y, h, a) = (self.at.0, self.at.1, self.half, self.arm);
        let corner = |sx: f32, sy: f32| {
            let c = (x + sx * h, y + sy * h);
            [[c, (c.0 - sx * a, c.1)], [c, (c.0, c.1 - sy * a)]]
        };
        let [a0, a1] = corner(-1.0, -1.0);
        let [b0, b1] = corner(1.0, -1.0);
        let [c0, c1] = corner(1.0, 1.0);
        let [d0, d1] = corner(-1.0, 1.0);
        [a0, a1, b0, b1, c0, c1, d0, d1]
    }
}

/// A lost track: dashes along the path it last held, the place it was last seen, and how much is left of it.
#[derive(Clone, Debug, PartialEq)]
pub struct LastKnown {
    pub id: u32,
    pub dashes: Vec<[(f32, f32); 2]>,
    pub at: (f32, f32),
    pub alpha: f32,
}

/// One track's tag: callout's box and leader (the leader starts at the blip exactly), and its strength.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tag {
    pub id: u32,
    pub placed: PlacedTag,
}

/// Everything to draw at one time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlotMarks {
    pub rings: Vec<RangeRing>,
    pub sweep: Option<SweepMark>,
    pub trails: Vec<TrackTrail>,
    pub blips: Vec<Blip>,
    pub locks: Vec<Lock>,
    pub lost: Vec<LastKnown>,
    pub leads: Vec<LeadLine>,
    pub searches: Vec<SearchRing>,
    pub tags: Vec<Tag>,
}

/// The plot: its spec, its tracks, its sweep, which track is picked and the tags' last layout.
#[derive(Clone, Debug)]
pub struct TrackPlot {
    pub spec: PlotSpec,
    pub tags: CalloutSpec,
    tracks: Vec<Track>,
    sweep: Sweep,
    rings_from: Option<f64>,
    picked: Option<u32>,
    sides: Vec<(u32, Side)>,
    placed: Vec<Tag>,
    pinned: Option<u32>,
    dwell: Dwell,
    /// The tracks a box locked, each with when.
    locked: Vec<(u32, f64)>,
    /// How the host's units reach the screen.
    view: PlotView,
}

impl TrackPlot {
    /// An empty plot with its rings drawn and its sweep turning from up at `now`.
    pub fn new(spec: PlotSpec, tags: CalloutSpec, now: f64) -> TrackPlot {
        TrackPlot {
            spec,
            tags,
            tracks: Vec::new(),
            sweep: Sweep {
                phase: 0.0,
                since: now,
                running: true,
            },
            rings_from: None,
            picked: None,
            sides: Vec::new(),
            placed: Vec::new(),
            pinned: None,
            dwell: Dwell {
                from: 0.0,
                to: 0.0,
                t0: now,
                b_from: 0.0,
                b_to: 0.0,
            },
            locked: Vec::new(),
            view: PlotView::IDENTITY,
        }
    }

    /// Says how the host's units reach the screen from now on; the tags are laid out again in screen units.
    pub fn set_view(&mut self, view: PlotView) {
        if view != self.view {
            self.view = view;
            self.relayout();
        }
    }

    /// How the host's units reach the screen.
    pub fn view(&self) -> PlotView {
        self.view
    }

    /// A track's point on the screen.
    fn shown(&self, t: &Track) -> (f32, f32) {
        self.view.show(t.at())
    }

    /// The rings draw again from `now`.
    pub fn draw_rings(&mut self, now: f64) {
        self.rings_from = Some(now);
    }

    /// The sweep's angle at `now`, radians clockwise from up in 0..TAU: its even phase, slowed over a pinned track's
    /// bearing `b` by the dwell `a` (`b + x - a sin x` with `x` the phase past `b`: `1 - a` of its speed over the
    /// track, `1 + a` opposite it, one turn a turn).
    pub fn sweep_angle(&self, now: f64) -> f32 {
        let phase = self.sweep_phase(now);
        let a = self.dwell_at(now);
        if a <= 0.0 {
            return phase;
        }
        let b = self.dwell_bearing(now);
        let x = (phase - b).rem_euclid(TAU);
        (b + x - a * x.sin()).rem_euclid(TAU)
    }

    fn sweep_phase(&self, now: f64) -> f32 {
        let s = &self.sweep;
        let turned = if s.running {
            ((now - s.since).max(0.0) / self.spec.sweep_secs.max(1e-3)) as f32 * TAU
        } else {
            0.0
        };
        (s.phase + turned).rem_euclid(TAU)
    }

    /// How far the dwell's ease has come at `now`, 0..1.
    fn dwell_u(&self, now: f64) -> f32 {
        let t = (now - self.dwell.t0) / self.spec.pin_ease.max(1e-3);
        smoothstep(0.0, 1.0, t.clamp(0.0, 1.0) as f32)
    }

    /// The dwell at `now`, eased.
    fn dwell_at(&self, now: f64) -> f32 {
        let d = &self.dwell;
        d.from + (d.to - d.from) * self.dwell_u(now)
    }

    /// The bearing the sweep slows over at `now`, eased the short way round.
    fn dwell_bearing(&self, now: f64) -> f32 {
        let d = &self.dwell;
        let delta =
            (d.b_to - d.b_from + std::f32::consts::PI).rem_euclid(TAU) - std::f32::consts::PI;
        (d.b_from + delta * self.dwell_u(now)).rem_euclid(TAU)
    }

    /// Whether the dwell is still easing at `now`.
    fn dwell_easing(&self, now: f64) -> bool {
        let d = &self.dwell;
        (d.from != d.to || d.b_from != d.b_to) && now - d.t0 < self.spec.pin_ease
    }

    /// Holds the sweep where it is.
    pub fn pause_sweep(&mut self, now: f64) {
        let phase = self.sweep_phase(now);
        self.sweep = Sweep {
            phase,
            since: now,
            running: false,
        };
    }

    /// Turns the sweep on from where it is.
    pub fn resume_sweep(&mut self, now: f64) {
        let phase = self.sweep_phase(now);
        self.sweep = Sweep {
            phase,
            since: now,
            running: true,
        };
    }

    pub fn sweep_running(&self) -> bool {
        self.sweep.running
    }

    /// Track `id` is at `at` at `now`, its tag `tag` in size: a new id draws in with a lock. A lost id comes back as
    /// new.
    pub fn update(&mut self, id: u32, at: (f32, f32), tag: (f32, f32), now: f64) {
        self.put(id, at, tag, now, false);
    }

    /// A fix: `jumped` (or a fix past the spec's gap) starts a new run of the trail.
    fn put(&mut self, id: u32, at: (f32, f32), tag: (f32, f32), now: f64, jumped: bool) {
        let (gap, scale) = (f64::from(self.spec.gap), self.view.scale);
        let len = self.spec.trail_len.max(1);
        match self
            .tracks
            .iter_mut()
            .find(|t| t.id == id && t.lost.is_none())
        {
            Some(t) => {
                // a still track adds nothing: its trail fades from the last time it moved
                let from = t.at();
                if from != at {
                    let far = f64::from((at.0 - from.0).hypot(at.1 - from.1)) * scale;
                    t.moved = now;
                    t.trail.push_back((now, at, jumped || far > gap));
                    while t.trail.len() > len {
                        t.trail.pop_front();
                    }
                }
                t.tag = tag;
            }
            None => {
                self.tracks.retain(|t| t.id != id);
                self.locked.retain(|(l, _)| *l != id);
                self.tracks.push(Track {
                    id,
                    trail: VecDeque::from([(now, at, true)]),
                    born: now,
                    moved: now,
                    lost: None,
                    tag,
                    held_y: at.1,
                    slot: None,
                    lost_speed: 0.0,
                });
            }
        }
        if self.pinned == Some(id) {
            self.dwell.b_to = self.bearing(at);
        }
        self.relayout();
    }

    /// Track `id` is lost at `now`: it drops to its last-known line (and, with [`PlotSpec::search_secs`], its ring).
    pub fn lose(&mut self, id: u32, now: f64) {
        let speed = self.velocity(id, now).map_or(0.0, |v| v.0.hypot(v.1));
        if let Some(t) = self
            .tracks
            .iter_mut()
            .find(|t| t.id == id && t.lost.is_none())
        {
            t.lost = Some(now);
            t.lost_speed = speed;
        }
        if self.picked == Some(id) {
            self.picked = None;
        }
        self.locked.retain(|(l, _)| *l != id);
        if self.pinned == Some(id) {
            self.pin(None, now);
        }
    }

    /// Picks track `id` (its brackets stay on), or none.
    pub fn pick(&mut self, id: Option<u32>) {
        self.picked = id.filter(|i| self.tracks.iter().any(|t| t.id == *i && t.lost.is_none()));
    }

    pub fn picked(&self) -> Option<u32> {
        self.picked
    }

    /// The tracks shown, lost ones included until they have gone: ids in the order they came.
    pub fn ids(&self) -> Vec<u32> {
        self.tracks.iter().map(|t| t.id).collect()
    }

    /// Where track `id` is (its last position), if it is shown.
    pub fn position(&self, id: u32) -> Option<(f32, f32)> {
        self.tracks.iter().find(|t| t.id == id).map(Track::at)
    }

    /// Forgets the lost tracks that have faded by `now` (none while a search ring stands for them); whether any went.
    pub fn step(&mut self, now: f64) -> bool {
        let lost_secs = self.spec.lost_secs;
        let searched = self.spec.searches();
        let before = self.tracks.len();
        self.tracks
            .retain(|t| searched || t.lost.is_none_or(|l| now - l < lost_secs));
        let gone = self.tracks.len() != before;
        if gone {
            let tracks = &self.tracks;
            self.locked
                .retain(|(l, _)| tracks.iter().any(|t| t.id == *l));
            self.relayout();
        }
        gone
    }

    /// Who asks for a frame at `now`.
    pub fn asks(&self, now: f64) -> Asks {
        let s = &self.spec;
        let rings = self.rings_from.is_some_and(|t| now - t < s.ring_secs);
        let trail_secs = s.trail_secs().max(s.lead.settle());
        let lost_secs = s.lost_secs.max(s.search_secs);
        let tracks = self
            .tracks
            .iter()
            .filter(|t| match t.lost {
                Some(l) => now - l < lost_secs,
                None => {
                    now - t.born < s.lock_end()
                        || (t.trail.len() > 1 && now - t.moved < trail_secs)
                        || self.box_lock_closing(t.id, now)
                }
            })
            .count();
        Asks {
            rings,
            sweep: self.sweep.running || self.dwell_easing(now),
            tracks,
        }
    }

    /// Whether anything on the plot moves at `now`.
    pub fn needs_frame(&self, now: f64) -> bool {
        self.asks(now).any()
    }

    /// The tags as last laid out (they move only when a track does).
    pub fn tags(&self) -> &[Tag] {
        &self.placed
    }

    /// Lays the tags out again: each point's tag at the height it holds (the backlash), callout's columns and its band
    /// for the sides, and the leader started at the point itself.
    fn relayout(&mut self) {
        let band = self.spec.tag_band.max(0.0);
        let view = self.view;
        for t in &mut self.tracks {
            let y = view.show(t.at()).1;
            if y > t.held_y + band {
                t.held_y = y - band;
            } else if y < t.held_y - band {
                t.held_y = y + band;
            }
        }
        let anchors: Vec<TaggedPoint> = self
            .tracks
            .iter()
            .map(|t| TaggedPoint {
                at: (self.shown(t).0, t.held_y),
                facing: 1.0,
                size: t.tag,
            })
            .collect();
        let prev: Vec<Side> = self
            .tracks
            .iter()
            .map(|t| {
                self.sides
                    .iter()
                    .find(|(id, _)| *id == t.id)
                    .map(|(_, s)| *s)
                    .unwrap_or(if self.shown(t).0 < self.spec.centre.0 {
                        Side::Left
                    } else {
                        Side::Right
                    })
            })
            .collect();
        let spec = self.tag_spec();
        let mut placed = callout::layout(&spec, &anchors, &prev);
        self.hold_slots(&spec, &anchors, &mut placed);
        self.sides = self
            .tracks
            .iter()
            .zip(&placed)
            .map(|(t, p)| (t.id, p.side))
            .collect();
        self.placed = self
            .tracks
            .iter()
            .zip(placed)
            .map(|(t, mut p)| {
                p.leader[0] = view.show(t.at());
                Tag {
                    id: t.id,
                    placed: p,
                }
            })
            .collect();
    }

    /// Puts each tag in the slot of its column it holds, or the free slot it moves to: a tag leaves its slot only when
    /// its point is a slot away and a free slot lies nearer the point by half a slot and within a slot of it; a tag new
    /// to its column takes the free slot nearest its point. A column with more tags than slots keeps callout's stack.
    fn hold_slots(
        &mut self,
        spec: &CalloutSpec,
        anchors: &[TaggedPoint],
        placed: &mut [PlacedTag],
    ) {
        let spec = *spec;
        let top = spec.frame.y + spec.margin;
        let room = spec.frame.h - 2.0 * spec.margin;
        let pitch = anchors.iter().map(|a| a.size.1).fold(0.0f32, f32::max) + spec.gap;
        if pitch <= 0.0 {
            return;
        }
        let slots = ((room + spec.gap) / pitch).floor().max(0.0);
        if slots > SLOTS_MAX {
            return;
        }
        let slots = slots as usize;
        let off = |i: usize, j: usize| {
            (top + j as f32 * pitch + anchors[i].size.1 * 0.5 - anchors[i].at.1).abs()
        };
        for side in [Side::Left, Side::Right] {
            let column: Vec<usize> = (0..placed.len())
                .filter(|&i| placed[i].side == side)
                .collect();
            if column.len() > slots {
                for &i in &column {
                    self.tracks[i].slot = None;
                }
                continue;
            }
            let mut taken = vec![false; slots];
            let mut held: Vec<Option<usize>> = vec![None; placed.len()];
            for &i in &column {
                match self.tracks[i].slot {
                    Some((s, j)) if s == side && j < slots && !taken[j] => {
                        taken[j] = true;
                        held[i] = Some(j);
                    }
                    _ => self.tracks[i].slot = None,
                }
            }
            // the tags new to the column first, then the held ones farthest from their points
            let mut movers: Vec<usize> = column
                .iter()
                .copied()
                .filter(|&i| held[i].is_none_or(|j| off(i, j) > pitch))
                .collect();
            let away = |i: usize| held[i].map_or(f32::INFINITY, |j| off(i, j));
            movers.sort_by(|&a, &b| away(b).total_cmp(&away(a)).then(a.cmp(&b)));
            for i in movers {
                let Some(j) = (0..slots)
                    .filter(|&j| !taken[j])
                    .min_by(|&a, &b| off(i, a).total_cmp(&off(i, b)).then(a.cmp(&b)))
                else {
                    continue;
                };
                if let Some(cur) = held[i] {
                    if off(i, j) > pitch || off(i, j) >= off(i, cur) - pitch * 0.5 {
                        continue;
                    }
                    taken[cur] = false;
                }
                taken[j] = true;
                held[i] = Some(j);
                self.tracks[i].slot = Some((side, j));
            }
            for &i in &column {
                if let Some(j) = held[i] {
                    let p = &mut placed[i];
                    p.tag.y = top + j as f32 * pitch;
                    p.leader = callout::leader(&spec, anchors[i].at, &p.tag, side);
                }
            }
        }
    }

    /// Everything to draw at `now`.
    pub fn marks(&self, now: f64) -> PlotMarks {
        let s = &self.spec;
        let mut m = PlotMarks::default();
        let n = s.rings.max(1);
        for i in 0..s.rings {
            let upto = match self.rings_from {
                Some(t0) => {
                    let share = s.ring_secs / n as f64;
                    let t = (now - t0 - share * 0.6 * i as f64) / (share * 1.6);
                    smoothstep(0.0, 1.0, t.clamp(0.0, 1.0) as f32)
                }
                None => 1.0,
            };
            m.rings.push(RangeRing {
                radius: s.radius * (i + 1) as f32 / n as f32,
                upto,
            });
        }
        let angle = self.sweep_angle(now);
        m.sweep = Some(SweepMark {
            angle,
            tip: (
                s.centre.0 + s.radius * angle.sin(),
                s.centre.1 - s.radius * angle.cos(),
            ),
        });
        let sight = self.sight();
        for t in &self.tracks {
            let at = self.shown(t);
            match t.lost {
                Some(l) => {
                    m.searches.extend(self.search(t, l, now));
                    let alpha = s.lost_light(now - l);
                    if alpha <= 0.0 {
                        continue;
                    }
                    let path: Vec<_> = t.trail.iter().copied().collect();
                    let dashes = runs(&path)
                        .flat_map(|run| {
                            let run: Vec<_> = run.iter().map(|p| self.view.show(p.1)).collect();
                            dashes_in(&run, s.dash.0, s.dash.1, Some(sight))
                        })
                        .collect();
                    m.lost.push(LastKnown {
                        id: t.id,
                        dashes,
                        at,
                        alpha,
                    });
                }
                None => {
                    let path: Vec<_> = t.trail.iter().copied().collect();
                    for run in runs(&path) {
                        let points: Vec<((f32, f32), f32)> = run
                            .iter()
                            .map(|(when, p, _)| (self.view.show(*p), s.trail_alpha(now - when)))
                            .filter(|(_, a)| *a > 0.0)
                            .collect();
                        if points.len() > 1 {
                            m.trails.push(TrackTrail { id: t.id, points });
                        }
                    }
                    m.leads.extend(self.lead(t, now));
                    m.blips.push(Blip {
                        id: t.id,
                        at,
                        glow: self.glow(at, angle),
                        alpha: 1.0,
                    });
                    if let Some(lock) = self.lock(t, now) {
                        m.locks.push(lock);
                    }
                }
            }
        }
        m.tags = self
            .placed
            .iter()
            .filter_map(|tag| {
                let t = self.tracks.iter().find(|t| t.id == tag.id)?;
                let alpha = match t.lost {
                    Some(l) => {
                        let left = s.lost_light(now - l);
                        // a searched track keeps its tag, dimmed, beside its ring
                        if s.searches() {
                            SEARCHED + (1.0 - SEARCHED) * left
                        } else {
                            left
                        }
                    }
                    None => 1.0,
                };
                (alpha > 0.0).then(|| {
                    let mut tag = *tag;
                    tag.placed.alpha *= alpha;
                    tag
                })
            })
            .collect();
        m
    }

    /// The glow of a blip at `at` with the sweep at `angle`: 1 as the sweep crosses it, cooling as the sweep turns on.
    fn glow(&self, at: (f32, f32), angle: f32) -> f32 {
        let (dx, dy) = (at.0 - self.spec.centre.0, at.1 - self.spec.centre.1);
        let bearing = dx.atan2(-dy).rem_euclid(TAU);
        let past = (angle - bearing).rem_euclid(TAU);
        (-past / self.spec.glow_angle.max(1e-3) * 1.0986).exp()
    }

    /// A track's brackets at `now`: closing in, holding, fading; a picked track's hold.
    fn lock(&self, t: &Track, now: f64) -> Option<Lock> {
        let s = &self.spec;
        let age = now - t.born;
        let boxed = self
            .locked
            .iter()
            .find(|(l, _)| *l == t.id)
            .map(|(_, at)| *at);
        let (close, alpha) = if let Some(at) = boxed.filter(|_| self.picked != Some(t.id)) {
            // a box's lock closes in from when the box was drawn, then holds still
            (
                smoothstep(
                    0.0,
                    1.0,
                    ((now - at) / s.lock_secs.max(1e-3)).clamp(0.0, 1.0) as f32,
                ),
                1.0,
            )
        } else if self.picked == Some(t.id) {
            (
                smoothstep(
                    0.0,
                    1.0,
                    (age / s.lock_secs.max(1e-3)).clamp(0.0, 1.0) as f32,
                ),
                1.0,
            )
        } else if age < s.lock_secs {
            let c = smoothstep(0.0, 1.0, (age / s.lock_secs.max(1e-3)) as f32);
            // a blink as it closes
            (
                c,
                if (age * 12.0) as i64 % 2 == 0 {
                    1.0
                } else {
                    0.45
                },
            )
        } else if age < s.lock_secs + s.lock_hold {
            (1.0, 1.0)
        } else if age < s.lock_end() {
            let f = ((age - s.lock_secs - s.lock_hold) / s.lock_fade.max(1e-3)) as f32;
            (1.0, 1.0 - smoothstep(0.0, 1.0, f))
        } else {
            return None;
        };
        let half = s.lock_half * (1.0 + (s.lock_open - 1.0) * (1.0 - close));
        Some(Lock {
            id: t.id,
            at: self.shown(t),
            half,
            arm: half * 0.45,
            alpha,
        })
    }
}

#[path = "track_plot_pin.rs"]
mod pin;
pub use pin::{drag_box, Dock};

#[path = "track_plot_lead.rs"]
mod lead;
pub use lead::{dashes, fitted_velocity, LeadLine, LeadSpec, SearchRing};
use lead::{dashes_in, runs, SEARCHED};

#[cfg(test)]
#[path = "track_plot_tests.rs"]
mod tests;

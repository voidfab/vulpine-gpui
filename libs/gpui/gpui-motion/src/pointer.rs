//! A [`GhostPointer`] points without interacting. Separately, the pointer membrane
//! bulges a ring toward the cursor while its far side stays put. After
//! voice-ring's `bendFrame` (Libraries.dev, packages/voice-ring/src/engine/bend.ts; MIT, Copyright (c) 2026 Jakub
//! Antalik; the notice is `LICENSE-voice-ring` beside this crate).
//!
//! A pure warp of points already placed: every point near the pointer is drawn toward it, up to [`PULL`] of the way at
//! full amount, falling off as a gaussian [`WIDTH`] of the ring's radius wide. [`reach`] says how much a pointer bends
//! the ring by how far outside it the pointer is. A ring, a wireframe or a dent shares this seam:
//! `membrane(point, pointer, radius, amount)` is the offset to add to `point`. Nothing draws it yet: the Aura orb look
//! does not bend toward the cursor, because the orb's uniform block carries no pointer. Reduce Motion: a host passes
//! `amount` 0 (no bend), so nothing moves under the cursor.

/// The furthest a point is drawn toward the pointer, as a share of the way, at full amount.
pub const PULL: f32 = 0.9;
/// The gaussian's width, as a share of the ring's radius (a little narrower than the ring).
pub const WIDTH: f32 = 0.7;

/// The offset that bends `point` toward `pointer` (both in the same units as `radius`, the ring's rest radius), at
/// `amount` 0 (none) .. 1 (full); add it to the point.
pub fn membrane(point: [f32; 2], pointer: [f32; 2], radius: f32, amount: f32) -> [f32; 2] {
    let (dx, dy) = (pointer[0] - point[0], pointer[1] - point[1]);
    let s2 = (radius * WIDTH).powi(2).max(f32::MIN_POSITIVE);
    let w = PULL * amount.clamp(0.0, 1.0) * (-(dx * dx + dy * dy) / s2).exp();
    [dx * w, dy * w]
}

/// How much a pointer `rim` outside the ring (negative inside) bends it, 0..1: nothing beyond 0.8 radii out, all of
/// it from 0.2 radii out and inside, linear between.
pub fn reach(rim: f32, radius: f32) -> f32 {
    let r = radius.max(f32::MIN_POSITIVE);
    ((0.8 * r - rim) / (0.6 * r)).clamp(0.0, 1.0)
}

// Adapted to Rust from realtime-voice-component's useGhostCursor.ts,
// Copyright 2026 OpenAI. See NOTICE.txt and LICENSE-APACHE. Unlike the original
// there are no operations, callbacks or timers: sample on the host's clock.
use crate::{easing::smoothstep, Wake};
use std::time::Duration;

/// Aim at a measured control, not at screen coordinates supplied by a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Control,
    Field,
}

impl TargetKind {
    /// Logical [left, top, width, height]. Empty or invalid targets disappear.
    pub fn aim(self, [x, y, w, h]: [f32; 4]) -> Option<[f32; 2]> {
        let inset = match self {
            Self::Control => w * 0.5,
            Self::Field => (w * 0.18).min(28.),
        };
        let point = [x + inset, y + h * 0.5];
        (w > 0. && h > 0. && w.is_finite() && point.into_iter().all(f32::is_finite))
            .then_some(point)
    }
}

/// Single destination travel time. The shorter batch clock never affects it.
pub fn travel(from: [f32; 2], to: [f32; 2]) -> Duration {
    flight(from, to, false)
}

fn flight(from: [f32; 2], to: [f32; 2], fast: bool) -> Duration {
    let (base, rate, max) = if fast {
        (130., 0.12, 220.)
    } else {
        (320., 0.18, 560.)
    };
    let d = (from[0] - to[0]).hypot(from[1] - to[1]);
    Duration::from_millis((base + d * rate).min(max).round() as u64)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlightStage {
    Travel,
    Arrived,
    Error,
    #[default]
    Hidden,
}

/// A single paint, including a short wake on the same curve as the tip.
/// `index` is the destination in the batch. A timed wake is **absolute**
/// seconds on the same clock as `sample`, never a request to poll.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerSample {
    pub phase: FlightStage,
    pub point: [f32; 2],
    pub tail: [f32; 2],
    pub index: usize,
    pub pulse: f32,
    pub wake: Wake,
}

impl PointerSample {
    const HIDDEN: Self = Self {
        phase: FlightStage::Hidden,
        point: [0.; 2],
        tail: [0.; 2],
        index: 0,
        pulse: 0.,
        wake: Wake::Idle,
    };
}

#[derive(Debug)]
struct Hop {
    from: [f32; 2],
    to: [f32; 2],
    start: Duration,
    arrival: Duration,
    pulse_end: Duration,
    index: usize,
}

impl Hop {
    fn at(&self, now: Duration) -> [f32; 2] {
        if now >= self.arrival {
            return self.to;
        }
        let t = smoothstep(
            0.,
            1.,
            now.saturating_sub(self.start)
                .div_duration_f32(self.arrival - self.start),
        );
        let dx = self.to[0] - self.from[0];
        let dy = self.to[1] - self.from[1];
        // A shallow bow, capped at 24 points even across a wide display.
        let bend = 4. * t * (1. - t) * (24. / dx.hypot(dy).max(300.));
        [
            self.from[0] + t * dx - bend * dy,
            self.from[1] + t * dy + bend * dx,
        ]
    }
}

/// A seekable route. A new request splices at the painted position. The
/// caller owns the target identities and cancels when a target unmounts.
#[derive(Debug, Default)]
pub struct GhostPointer {
    hops: Vec<Hop>,
    hide: Duration,
    error: bool,
}

impl GhostPointer {
    pub fn go(&mut self, now: Duration, origin: [f32; 2], to: [f32; 2], reduced: bool) {
        self.plan(now, origin, &[to], reduced, false);
    }

    pub fn batch(&mut self, now: Duration, origin: [f32; 2], stops: &[[f32; 2]], reduced: bool) {
        self.plan(now, origin, stops, reduced, true);
    }

    fn plan(
        &mut self,
        now: Duration,
        origin: [f32; 2],
        stops: &[[f32; 2]],
        reduced: bool,
        fast: bool,
    ) {
        let current = self.sample(now);
        let mut from = if current.phase == FlightStage::Hidden {
            origin
        } else {
            current.point
        };
        self.hops.clear();
        self.error = false;
        let mut start = now;
        for (index, &to) in stops.iter().enumerate() {
            if !from.into_iter().chain(to).all(f32::is_finite) {
                self.hops.clear();
                return;
            }
            if reduced && index + 1 < stops.len() {
                continue;
            }
            let arrival = if reduced {
                start
            } else {
                start.saturating_add(flight(from, to, fast))
            };
            let pulse_end = if reduced {
                arrival
            } else {
                arrival.saturating_add(Duration::from_millis(if fast { 80 } else { 180 }))
            };
            self.hops.push(Hop {
                from,
                to,
                start,
                arrival,
                pulse_end,
                index,
            });
            start = pulse_end;
            from = to;
        }
        self.hide = start.saturating_add(Duration::from_millis(if fast && !reduced {
            200
        } else {
            260 + 5000
        }));
    }

    /// Cancel the remainder and signal failure where the tip actually is.
    pub fn fail(&mut self, now: Duration, reduced: bool) {
        let at = self.sample(now);
        if at.phase == FlightStage::Hidden {
            return;
        }
        self.hops.clear();
        let pulse_end = if reduced {
            now
        } else {
            now.saturating_add(Duration::from_millis(180))
        };
        self.hops.push(Hop {
            from: at.point,
            to: at.point,
            start: now,
            arrival: now,
            pulse_end,
            index: at.index,
        });
        self.error = true;
        self.hide = pulse_end.saturating_add(Duration::from_secs(5));
    }

    pub fn sample(&self, now: Duration) -> PointerSample {
        let count = self.hops.partition_point(|h| h.start <= now);
        if count == 0 || now >= self.hide {
            return PointerSample::HIDDEN;
        }
        let hop = &self.hops[count - 1];
        let phase = if self.error {
            FlightStage::Error
        } else if now < hop.arrival {
            FlightStage::Travel
        } else {
            FlightStage::Arrived
        };
        let point = hop.at(now);
        let tail = if phase == FlightStage::Travel {
            hop.at(now.saturating_sub(Duration::from_millis(48)))
        } else {
            point
        };
        let pulse = if now >= hop.arrival && now < hop.pulse_end {
            let t = (now - hop.arrival).div_duration_f32(hop.pulse_end - hop.arrival);
            (std::f32::consts::PI * t).sin()
        } else {
            0.
        };
        let wake = if now < hop.pulse_end {
            Wake::Frame
        } else {
            Wake::At(self.hide.as_secs_f64())
        };
        PointerSample {
            phase,
            point,
            tail,
            index: hop.index,
            pulse,
            wake,
        }
    }
}

#[cfg(test)]
#[path = "pointer_tests.rs"]
mod tests;

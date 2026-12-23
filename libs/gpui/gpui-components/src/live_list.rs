//! live_list: the painter for a list whose rows change while it is on screen. A row just written takes a wash that
//! fades over a second or so (new, changed, changed up, changed down, each in its own colour); a row that left stays,
//! faded, where it stood until its fade ends. Library-shaped: a row's light is a number and a kind in, a colour and an
//! opacity out; the keyed store that says which row is lit lives in the host (the Admin's is after gpui-kit-grid, and
//! carries its notice).
//!
//! - **One timer a tick, never a frame loop.** While anything is lit the host asks [`keep_awake`] for the store's next
//!   deadline: one timer, then one draw. Every lit row steps on the same ticks, so a burst of rows costs one draw a tick.
//! - **0 frames at rest.** With nothing lit the host passes None and no wake is asked ([`wakes_asked`] counts the asks).
//! - **Reduce Motion** is the host's to apply to its store (a store that is still lights nothing); [`lands_at_once`]
//!   says whether the window wants that, and a held clock ([`crate::presence::hold_clock`]) schedules no timer, so a
//!   gate's window comes to rest and a capture steps the clock itself.

use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{App, ElementId, Rgba, Styled, Window};

use crate::presence;

#[path = "rank_ticket.rs"]
mod ticket;
pub use ticket::RankTicket;

/// Presentation of one keyed row, in units of the row pitch. A host retains
/// this alongside the row, not the index, including during its departure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seat {
    from: f32,
    to: f32,
    start: u64,
    born: Option<u64>,
    departing: Option<u64>,
}

impl Seat {
    /// Time between leaving a slot and landing in the next one.
    pub const TRAVEL_MS: u64 = 320;

    pub fn settled(index: usize) -> Self {
        Self {
            from: index as f32,
            to: index as f32,
            start: 0,
            born: None,
            departing: None,
        }
    }

    pub fn arriving(index: usize, now: u64) -> Self {
        Self {
            born: Some(now),
            ..Self::settled(index)
        }
    }

    /// Change destinations without resetting the visible position.
    pub fn move_to(&mut self, index: usize, now: u64) {
        if self.to != index as f32 {
            self.from = self.pose(now).slot;
            self.start = now;
            self.to = index as f32;
        }
    }

    pub fn depart(&mut self, now: u64) {
        self.departing.get_or_insert(now);
    }

    pub fn pose(&self, now: u64) -> RowPose {
        let ease = |at: u64, span: f32| {
            let t = (now.saturating_sub(at) as f32 / span).min(1.);
            t * t * (3. - 2. * t)
        };
        let travel = ease(self.start, Self::TRAVEL_MS as f32);
        let enter = self.born.map_or(1., |at| ease(at, 340.));
        let exit = self.departing.map_or(0., |at| ease(at, 360.));
        let d = self.to - self.from;
        RowPose {
            slot: self.from + d * travel,
            offset: 0.46 * (1. - enter) - 1.5 * exit
                + 0.42 * d.clamp(-1., 1.) * 4. * travel * (1. - travel),
            alpha: enter * (1. - exit),
            moving: (travel < 1. && d != 0.)
                || enter < 1.
                || (self.departing.is_some() && exit < 1.),
        }
    }
}

/// `slot` is the vertical position, `offset` the horizontal shift, both in row pitches.
pub struct RowPose {
    pub slot: f32,
    pub offset: f32,
    pub alpha: f32,
    pub moving: bool,
}

static WAKES: AtomicUsize = AtomicUsize::new(0);

/// The wakes lists have asked for in this process, a timer or not (a gate counts them across draws at rest).
pub fn wakes_asked() -> usize {
    WAKES.load(Ordering::Relaxed)
}

/// Whether this window wants motion landed at once (Reduce Motion, or a gate's [`presence::land_at_once`]).
pub fn lands_at_once(cx: &App) -> bool {
    presence::lands_at_once(cx)
}

/// The list's clock, in milliseconds: the kit's age clock ([`presence::clock_secs`], on the wall, so a row lit before an
/// idle window reads its true age; [`presence::hold_clock`] pins it for a gate or a capture).
pub fn clock_ms() -> u64 {
    (presence::clock_secs() * 1000.0) as u64
}

/// What a lit row's change was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Inserted,
    Changed,
    Up,
    Down,
}

/// A lit row: how bright (1.0 just written, falling) and what happened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub intensity: f32,
    pub kind: Kind,
}

/// The wash of each kind at full intensity (its own alpha is its strength).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Washes {
    pub inserted: Rgba,
    pub changed: Rgba,
    pub up: Rgba,
    pub down: Rgba,
}

impl Washes {
    /// The wash of a mark: its kind's colour, the alpha scaled by the intensity.
    pub fn wash(&self, mark: Mark) -> Rgba {
        let base = match mark.kind {
            Kind::Inserted => self.inserted,
            Kind::Changed => self.changed,
            Kind::Up => self.up,
            Kind::Down => self.down,
        };
        Rgba {
            a: base.a * mark.intensity.clamp(0.0, 1.0),
            ..base
        }
    }
}

/// How a row is drawn this frame: its wash, and its opacity (below 1 while it fades out).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowFx {
    pub wash: Option<Rgba>,
    pub opacity: f32,
}

impl RowFx {
    /// A row at rest.
    pub const NONE: RowFx = RowFx {
        wash: None,
        opacity: 1.0,
    };

    /// A lit row.
    pub fn lit(mark: Mark, palette: &Washes) -> RowFx {
        RowFx {
            wash: Some(palette.wash(mark)),
            opacity: 1.0,
        }
    }

    /// A row that left, at its fade's intensity (1.0 just removed): it dims to a ghost and goes.
    pub fn fading(intensity: f32) -> RowFx {
        RowFx {
            wash: None,
            opacity: intensity.clamp(0.0, 1.0) * 0.8,
        }
    }

    pub fn is_none(&self) -> bool {
        self.wash.is_none() && self.opacity >= 1.0
    }

    /// The row's element dimmed as this says, its wash left to the caller (a row whose ground a hover tint owns).
    pub fn dim<T: Styled>(self, row: T) -> T {
        if self.opacity < 1.0 {
            row.opacity(self.opacity)
        } else {
            row
        }
    }

    /// The row's element, washed and dimmed as this says.
    pub fn apply<T: Styled>(self, row: T) -> T {
        let row = match self.wash {
            Some(wash) => row.bg(wash),
            None => row,
        };
        if self.opacity < 1.0 {
            row.opacity(self.opacity)
        } else {
            row
        }
    }
}

/// Asks one more draw of this window in `wait_ms` (the store's next deadline), once: the list `id` keeps one timer
/// at a time. None asks nothing (every row is at rest), and a held clock asks nothing.
pub fn keep_awake(id: &str, wait_ms: Option<u64>, window: &mut Window, cx: &mut App) {
    let Some(wait) = wait_ms else { return };
    let life = window.use_keyed_state(
        ElementId::Name(format!("{id}-live-wake").into()),
        cx,
        |_, _| false,
    );
    // Every ask for a wake is counted, whether or not a timer is scheduled for it (one already pending, or a held clock
    // that a gate or capture steps itself): a list at rest never asks, so the count stays put.
    WAKES.fetch_add(1, Ordering::Relaxed);
    if *life.read(cx) || presence::clock_held() {
        return;
    }
    life.update(cx, |ticking, _| *ticking = true);
    let life = life.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(wait.max(1)))
            .await;
        life.update(cx, |ticking, cx| {
            *ticking = false;
            cx.notify();
        })
        .ok();
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::rgb;

    fn palette() -> Washes {
        let with = |hex, a| Rgba { a, ..rgb(hex) };
        Washes {
            inserted: with(0x6366f1, 0.5),
            changed: with(0xfcd34d, 0.4),
            up: with(0x6ee7b7, 0.4),
            down: with(0xfda4af, 0.4),
        }
    }

    #[test]
    fn a_wash_is_its_kinds_colour_at_the_intensity() {
        let p = palette();
        let whole = p.wash(Mark {
            intensity: 1.0,
            kind: Kind::Up,
        });
        assert_eq!(
            (whole.r, whole.g, whole.b, whole.a),
            (p.up.r, p.up.g, p.up.b, 0.4)
        );
        let half = p.wash(Mark {
            intensity: 0.5,
            kind: Kind::Inserted,
        });
        assert_eq!(half.a, 0.25);
        assert_eq!(half.r, p.inserted.r);
        // Past the ends it is clamped, never a negative alpha.
        let over = p.wash(Mark {
            intensity: -3.0,
            kind: Kind::Down,
        });
        assert_eq!(over.a, 0.0);
    }

    #[test]
    fn a_row_at_rest_has_no_effect_and_a_fading_one_dims() {
        assert!(RowFx::NONE.is_none());
        assert!(RowFx::fading(1.0).opacity < 1.0);
        assert!(RowFx::fading(0.25).opacity < RowFx::fading(1.0).opacity);
        assert!(RowFx::fading(0.0).opacity >= 0.0);
        assert!(!RowFx::lit(
            Mark {
                intensity: 1.0,
                kind: Kind::Changed
            },
            &palette()
        )
        .is_none());
    }
}
